//! Read, check, derive and write MuJSON scores.
//!
//! MuJSON is a JSON format for printed music: a `.mujson` score file holds the
//! written content of a score (parts, staves, voices, measures, notes, marks,
//! directions, spans, routes, lyrics) and the author's explicit presentation
//! choices. Values the file does not write are derived by a declared rule set
//! (`"derivation_rules": "standard/1"`). This crate implements format version
//! [`FORMAT_VERSION`] and the 61 rules of `standard/1`.
//!
//! # What the crate does
//!
//! - [`read`] parses UTF-8 JSON bytes, decodes every record, applies all checks
//!   of the format and returns a checked, immutable [`Score`] together with the
//!   non-fatal [`Notice`]s, or a [`Refusal`] listing the reasons the file is not
//!   a valid score.
//! - [`check`] and [`check_with_notices`] apply the same checks to a
//!   [`Document`] built by a program (for example an importer).
//! - [`Score::derive`] evaluates one [`DerivationRule`] and returns the derived
//!   value at every written address it applies to.
//! - [`write`](fn@write) produces the canonical bytes of a score: one fixed
//!   field order, one spelling per value, and values equal to their fixed
//!   defaults omitted. Writing is idempotent: reading the canonical bytes and
//!   writing again gives the same bytes.
//! - [`Score::routes`] and [`Score::readings`] expose the route model: the
//!   printed reading through repeats, endings and jumps, and the finite
//!   alternatives (optional repeats and jumps, omissions, ossia).
//!
//! # What it does not do
//!
//! The crate performs no file or device I/O, starts no threads and keeps no
//! mutable global state (a few lookup tables are built lazily on first use).
//! It does not import other formats (see the `mujson-import` crate for MusicXML),
//! does not engrave or lay out pages, does not play or interpret music, and does
//! not read the separate performance or accompaniment files that refer to a
//! score. A [`Score`] cannot be edited: change the [`Document`] and check it
//! again.
//!
//! # Example
//!
//! ```
//! use mujson_core::{read, write, DerivationRule};
//!
//! let bytes = br#"{
//!   "format_version": 0,
//!   "derivation_rules": "standard/1",
//!   "music": {
//!     "parts": [{"id": "p", "staves": [{"id": "s"}], "voices": [{"id": "v", "staff": "s"}]}],
//!     "measures": [
//!       {"id": "m1", "time": "3/4", "voices": {"v": [{"note": "G4", "type": "2", "dots": 1}]}},
//!       {"id": "m2", "voices": {"v": [{"note": "A4", "type": "2", "dots": 1}]}}
//!     ]
//!   }
//! }"#;
//!
//! let read = read(bytes).expect("a valid score");
//! assert!(read.notices.is_empty());
//!
//! // The measure numbers are not written; standard/1 derives them.
//! let numbers = read.score.derive(DerivationRule::MeasureNumber);
//! assert_eq!(numbers[1].address.pointer, "/music/measures/1");
//! assert_eq!(numbers[1].value, 2);
//!
//! // The canonical writer reproduces canonical input byte for byte.
//! let canonical = write(&read.score);
//! assert_eq!(write(&mujson_core::read(&canonical).unwrap().score), canonical);
//! ```
//!
//! # Diagnostics and notices
//!
//! Every finding has a stable, machine-readable `code` (an upper-case
//! identifier listed in [`codes`]), a [`Severity`] and an [RFC 6901] JSON
//! pointer. The message text is for people and may change between versions;
//! programs should match on the code. The file `CODES.md` in the crate's
//! directory lists every code with its severity, its condition and the section
//! of the MuJSON specification that states the rule. The codes belong to this
//! implementation; the specification states its rules without codes.
//!
//! - A [`Refusal`] is returned when the input is not a valid score. It holds at
//!   least one [`Diagnostic`] of severity [`Severity::Error`]. Nothing is
//!   repaired or guessed: a refused input yields no score.
//! - A [`Notice`] accompanies an accepted score. Severity
//!   [`Severity::Info`] marks a writing that is valid but not canonical (code
//!   `NONCANONICAL_INPUT`; its `kind` says what the canonical writer
//!   changes, for example `field_order`, `record_order`, `equivalent_spelling`
//!   or `fixed_default`). Severity [`Severity::Warning`] marks content that is
//!   accepted but may not mean what the author intended, for example
//!   `UNKNOWN_DERIVATION_RULES` for a rule set other than `standard/1` or
//!   `unspecified`.
//!
//! Pointers of diagnostics and notices refer to the input as written (for
//! [`check`], to the document passed in), so they stay valid when the canonical
//! writer reorders records. The empty pointer
//! denotes the whole document. Addresses of derived values
//! ([`DerivationAddress`]) instead refer to the canonical document returned by
//! [`Score::document`].
//!
//! ## JSON shapes
//!
//! [`Diagnostic`], [`Notice`], [`Prediction`] and [`DerivationAddress`]
//! implement `serde::Serialize`; the `mujson-check` program prints exactly these
//! shapes. A diagnostic serializes as
//!
//! ```json
//! {"code": "INVALID_JSON", "severity": "error", "pointer": "",
//!  "message": "EOF while parsing an object at line 1 column 21",
//!  "origin": {"kind": "mujson"}, "location": [1, 21]}
//! ```
//!
//! - `severity` is `"error"`, `"warning"` or `"info"`.
//! - `origin.kind` is `"mujson"` (the input bytes), `"imported_mujson"` (a
//!   document built by an importer), `"music_xml"`, `"mxl"` (with
//!   `"member"`: the archive member name or `null`) or `"file"` (reading the
//!   file failed).
//! - `location` is present only when a one-based `[line, column]` is known.
//! - `category` is present only for resource limits and is then
//!   `"ResourceLimit"`.
//!
//! A notice serializes as
//!
//! ```json
//! {"code": "NONCANONICAL_INPUT", "severity": "info", "kind": "fixed_default",
//!  "pointer": "/music/routes/repeat/0/rounds", "measure": null, "event": null}
//! ```
//!
//! where `measure` and `event` are the written IDs of the enclosing measure
//! and event, or `null`. A derived value serializes as
//! `{"address": {"pointer": "/music/measures/1", "name": "m2"}, "value": 2}`;
//! see [`DerivationAddress`] and [`DerivationSubpart`] for the address fields.
//!
//! # Resource limits
//!
//! Input is bounded so that hostile files fail with a diagnostic instead of
//! exhausting memory or time: at most [`MAX_DOCUMENT_BYTES`] (64 MiB) of input,
//! JSON nesting depth 128, 16,384 measures, [`MAX_ROUTE_VISITS`] measure visits
//! per reading, and bounded work for route proofs, lyric assignment and tie
//! connections. Exceeding one of these refuses the input with code
//! `RESOURCE_LIMIT` and category `"ResourceLimit"`; these are capacities of
//! this implementation, not rules of the format. So are integers beyond 32
//! bits where the format sets no bound, and musical time and tempi beyond the exact rational
//! range of this implementation. Size limits that the format sets (4096 bytes
//! per printed text in its canonical spelling, 4 MiB per metadata
//! string, tuplets nested at most 4 deep, the limits of a time signature) are
//! refused with the code of the record, like any other invalid value.
//!
//! [RFC 6901]: https://www.rfc-editor.org/rfc/rfc6901
#![warn(missing_docs)]
use crate::codes::*;
mod appearance;
mod authored;
mod budget;
mod canonical;
pub mod codes;
mod decode;
mod derivations;
mod harmony;
mod index;
mod input;
#[doc(hidden)]
pub mod interop;
mod layout;
mod names;
mod order;
mod ossia;
mod printed_text;
mod routes;
mod scalar;
pub mod schema;
mod semantic;
mod smufl_glyphs;
mod text;
pub use text::blank as blank_printed_text;

pub use derivations::default_page_text_area;
pub use derivations::ornament_pattern_rank;
pub use derivations::{
    DerivationAddress, DerivationRule, DerivationSubpart, Prediction, UnknownDerivationRule,
    DERIVATION_RULES,
};
pub use index::MeasureNumbering;
pub(crate) use index::{
    BeatGrid, CutSide, GraceAttachment, HeadIndex, ItemIndex, ItemKind, MeasureIndex, VoiceIndex,
    WrittenPosition,
};
pub use names::valid as valid_record_name;
pub(crate) use names::{Index, RecordKind};
pub use ossia::{
    fifths_key, Ossia, OssiaClef, OssiaKind, OssiaModel, OssiaStaff, OssiaStaffContext,
    Transposition,
};
pub use printed_text::{
    dynamic_glyphs, dynamic_symbols, is_private_use, printed_glyph, printed_glyph_at, Emphasis,
    PrintRun, PrintedGlyph, PrintedText,
};
pub use routes::{
    default_repeat_print_start, ChoiceKind, ChoicePoint, Edge, Ending, Jump, JumpArrival, Reading,
    ReadingView, Repeat, RepeatKind, RepeatPass, RouteCut, RouteModel, RouteSwitch, RoutedTieGap,
    Transition, Visit, DEFAULT_REPEAT_ROUNDS, MAX_CHOICE_COMBINATIONS, MAX_ROUTE_VISITS,
};
pub use scalar::{
    accidental_spelling, is_pitch_step, representative_head, written_value_beam_levels,
    written_value_duration, Cut, Meter, MeterTerm, NoteKind, Pitch, Rational,
};
pub use schema::Document;
use serde::Serialize;

/// The format version this crate reads and writes (`format_version` in the file): 0, a draft
/// (core, Section 4.1).
///
/// The reader accepts only this version.
pub const FORMAT_VERSION: u32 = 0;
/// The largest input, in bytes, accepted by [`read`].
pub const MAX_DOCUMENT_BYTES: usize = 64 * 1024 * 1024;

/// How serious a [`Diagnostic`] or [`Notice`] is. Serialized in lower case.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The input is refused (`"error"`).
    Error,
    /// The input is accepted, but its meaning may differ from the author's
    /// intent (`"warning"`).
    Warning,
    /// The input is accepted; the finding is informational, such as a
    /// non-canonical writing (`"info"`).
    Info,
}

/// Which input a [`Diagnostic`] describes, and so what its pointer and location refer to.
///
/// Serialized as an object tagged by `kind`, for example `{"kind": "mujson"}` or
/// `{"kind": "mxl", "member": "score.xml"}`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiagnosticOrigin {
    /// The MuJSON input bytes (`"mujson"`).
    #[default]
    Mujson,
    /// The MuJSON document built by an importer (`"imported_mujson"`).
    ImportedMujson,
    /// A MusicXML text; the location is a line and column in it (`"music_xml"`).
    MusicXml,
    /// A compressed MusicXML (MXL) archive (`"mxl"`).
    Mxl {
        /// The archive member the finding is in, or `None` for the archive itself.
        member: Option<String>,
    },
    /// Reading the input file failed (`"file"`).
    File,
}

/// A class of diagnostics that programs may want to treat alike.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum DiagnosticCategory {
    /// The input exceeds a size or work limit (`"ResourceLimit"`).
    ResourceLimit,
}

/// One finding about an input.
///
/// See the [crate documentation](crate#json-shapes) for the serialized shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    /// Stable machine-readable code, one of the constants in [`codes`] (or in the
    /// importer's code list for importer findings).
    pub code: &'static str,
    /// How serious the finding is.
    pub severity: Severity,
    /// RFC 6901 pointer for MuJSON input or the program-built document.
    /// The empty string denotes the document.
    pub pointer: String,
    /// Explanation for people. Not stable; match on [`Diagnostic::code`] instead.
    pub message: String,
    /// One-based line and column when available.
    pub location: Option<(usize, usize)>,
    /// The input the pointer and location refer to.
    pub origin: DiagnosticOrigin,
}

impl Serialize for Diagnostic {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct(
            "Diagnostic",
            5 + usize::from(self.location.is_some()) + usize::from(self.category().is_some()),
        )?;
        state.serialize_field("code", self.code)?;
        state.serialize_field("severity", &self.severity)?;
        state.serialize_field("pointer", &self.pointer)?;
        state.serialize_field("message", &self.message)?;
        state.serialize_field("origin", &self.origin)?;
        if let Some(location) = self.location {
            state.serialize_field("location", &location)?;
        }
        if let Some(category) = self.category() {
            state.serialize_field("category", &category)?;
        }
        state.end()
    }
}

impl Diagnostic {
    /// The category of the code, if it has one. Serialized as the optional `category` field.
    ///
    /// A code whose name ends in `RESOURCE_LIMIT` reports input beyond a
    /// capacity of the program (`RESOURCE_LIMIT` here, and the codes other
    /// programs such as importers define for their own budgets); it has the
    /// category [`DiagnosticCategory::ResourceLimit`].
    pub fn category(&self) -> Option<DiagnosticCategory> {
        self.code
            .ends_with(RESOURCE_LIMIT)
            .then_some(DiagnosticCategory::ResourceLimit)
    }

    pub(crate) fn error(code: &'static str, pointer: &str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            pointer: pointer.into(),
            message: message.into(),
            location: None,
            origin: DiagnosticOrigin::Mujson,
        }
    }
}

/// A non-fatal finding about an accepted score.
///
/// See the [crate documentation](crate#diagnostics-and-notices) for the codes and
/// the serialized shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Notice {
    /// Stable machine-readable code, one of the constants in [`codes`].
    pub code: &'static str,
    /// [`Severity::Info`] or [`Severity::Warning`]; never [`Severity::Error`].
    pub severity: Severity,
    /// A stable lower-case refinement of the code, such as `field_order` or
    /// `equivalent_spelling` for `NONCANONICAL_INPUT`.
    pub kind: &'static str,
    /// RFC 6901 pointer into the input, including the field or sub-part when applicable.
    pub pointer: String,
    /// The written measure name, when the measure has one.
    pub measure: Option<String>,
    /// The written name of the affected event, when available.
    pub event: Option<String>,
}

/// The reasons an input is not a valid score.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Refusal {
    /// At least one diagnostic of severity [`Severity::Error`], in the order found.
    pub diagnostics: Vec<Diagnostic>,
}

impl From<Diagnostic> for Refusal {
    fn from(diagnostic: Diagnostic) -> Self {
        Self {
            diagnostics: vec![diagnostic],
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, diagnostic) in self.diagnostics.iter().enumerate() {
            if i != 0 {
                writeln!(f)?;
            }
            write!(
                f,
                "{} {} {}",
                diagnostic.code, diagnostic.pointer, diagnostic.message
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for Refusal {}

/// An accepted score and the notices found while reading or checking it.
///
/// The input was canonical when [`write()`] gives back its bytes. Notices tell about
/// most other writings, but not about white space between tokens.
#[derive(Debug)]
pub struct Read {
    /// The checked score.
    pub score: Score,
    /// Non-fatal findings, in the order found.
    pub notices: Vec<Notice>,
}

/// A checked, immutable score: the canonical [`Document`] with its index and route model.
///
/// Obtained from [`read`], [`check`] or [`check_with_notices`]. Use
/// [`Score::derive`] for derived values and [`write`](fn@write) for canonical bytes.
#[derive(Debug)]
pub struct Score {
    document: Document,
    index: Index,
    routes: RouteModel,
    lyric_extents: semantic::lyrics::Extents,
    derivations: std::sync::OnceLock<derivations::Cache>,
}

impl Score {
    /// First realized sounding ties whose release and continuation times differ.
    pub fn tie_gaps(&self) -> impl Iterator<Item = RoutedTieGap<'_>> {
        let name = |id| {
            let head = crate::semantic::Head::indexed(&self.index, id);
            self.document
                .head_at(&head.head.pointer)
                .and_then(|row| row.id)
                .expect("checked tie names its heads")
        };
        self.routes.tie_gaps.iter().map(move |gap| RoutedTieGap {
            from: name(gap.from),
            to: name(gap.to),
            release: gap.release,
            continuation: gap.continuation,
        })
    }

    /// The checked document in canonical form (records in canonical order,
    /// fixed defaults removed). Derivation addresses point into this document.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Consume the score and return its canonical document, for example to edit
    /// it and [`check`] it again.
    pub fn into_document(self) -> Document {
        self.document
    }

    pub(crate) fn index(&self) -> &Index {
        &self.index
    }

    /// The route model: repeats, jumps, the printed reading and the choice points.
    pub fn routes(&self) -> &RouteModel {
        &self.routes
    }

    /// The checked readings (choices, Section 1.2 of the specification): every
    /// combination of all choice points, the printed reading first.
    pub fn readings(&self) -> impl Iterator<Item = ReadingView<'_>> {
        self.routes.views(&self.index)
    }
}

/// Read and check a MuJSON score from its file bytes.
///
/// The bytes must be UTF-8 JSON of at most [`MAX_DOCUMENT_BYTES`] bytes.
/// Non-canonical but unambiguous writings are accepted and reported as
/// [`Severity::Info`] notices; anything ambiguous or invalid is refused.
///
/// # Errors
///
/// Returns a [`Refusal`] when the bytes are not a valid score of format
/// [`FORMAT_VERSION`].
pub fn read(bytes: &[u8]) -> Result<Read, Refusal> {
    admit(bytes, true, MAX_DOCUMENT_BYTES)
}

fn admit(bytes: &[u8], authored_bytes: bool, budget: usize) -> Result<Read, Refusal> {
    if bytes.len() > budget {
        return Err(
            Diagnostic::error(RESOURCE_LIMIT, "", "Document exceeds the byte budget").into(),
        );
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| Diagnostic::error(INVALID_ENCODING, "", error.to_string()))?;
    let (value, mut source) = input::Source::parse(text)?;
    source.authored_bytes = authored_bytes;
    decode::document(value, source, budget)
}

/// Check a document built by a program and return the score, discarding notices.
///
/// # Errors
///
/// Returns a [`Refusal`] when the document is not a valid score.
pub fn check(document: Document) -> Result<Score, Refusal> {
    Ok(check_with_notices(document)?.score)
}

/// Check a document built by a program and return the score with its notices.
///
/// Unlike [`read`], this reports no `NONCANONICAL_INPUT` notices: a
/// program-built document has no written field or record order to compare.
///
/// # Errors
///
/// Returns a [`Refusal`] when the document is not a valid score.
pub fn check_with_notices(document: Document) -> Result<Read, Refusal> {
    authored::check(document, MAX_DOCUMENT_BYTES)
}

/// Write a score in canonical form: UTF-8 JSON in the format's field order and
/// line layout, with fixed defaults omitted.
///
/// The output is a function of the score alone; reading it back and writing
/// again returns the same bytes.
pub fn write(score: &Score) -> Vec<u8> {
    layout::write(&score.document)
        .expect("checked MuJSON records always serialize")
        .into_bytes()
}

/// Validate a chord symbol and return its canonical value spelling.
pub fn canonical_harmony(value: &str) -> Option<String> {
    harmony::ChordSymbol::parse(value).map(|symbol| symbol.to_string())
}

/// Lower a written inversion to its spelled bass. An explicit bass takes precedence.
pub fn harmony_with_inversion(value: &str, inversion: usize) -> Option<String> {
    let harmony::ChordSymbol::Chord(mut chord) = harmony::ChordSymbol::parse(value)? else {
        return None;
    };
    chord.invert(inversion)?;
    Some(harmony::ChordSymbol::Chord(chord).to_string())
}

#[cfg(test)]
mod json_schema;
#[cfg(test)]
mod tests;
