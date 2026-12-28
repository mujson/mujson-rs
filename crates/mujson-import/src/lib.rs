//! Import MusicXML into checked MuJSON scores.
//!
//! This crate converts a MusicXML score (uncompressed `.musicxml`/`.xml` or a
//! compressed `.mxl` archive) into a MuJSON score checked by `mujson-core`. It
//! keeps the source's written content and the presentation values the source
//! chose to write, and reports what it had to interpret. The option
//! [`ImportOptions::drop_derived`] leaves out the values that the MuJSON rules
//! give anyway.
//!
//! # Scope
//!
//! - Input: MusicXML 1.0 to 4.0, `score-partwise` or `score-timewise`, UTF-8,
//!   without XML namespaces and without a DTD internal subset; MXL archives
//!   with stored or deflated members.
//! - Output: a checked [`mujson_core::Score`]; write it with
//!   [`mujson_core::write`].
//! - The importer never guesses. A source that is not valid MusicXML is refused;
//!   valid MusicXML that uses a feature MuJSON or this importer does not support
//!   is refused with a code starting with `UNSUPPORTED_`. Where the source is
//!   valid but needs an interpretation (a missing voice, a defaulted staff), the
//!   importer takes the documented default and reports it as a notice.
//! - Not in scope: other formats (MEI, MIDI, ABC), exporting MusicXML, layout
//!   details that MuJSON leaves to renderers (page and system breaks, exact
//!   positions), and playback data (sounds, MIDI instruments, performance
//!   timing).
//!
//! # Example
//!
//! ```
//! let source = r#"<score-partwise version="4.0">
//!   <part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
//!   <part id="P1"><measure number="1">
//!     <attributes><divisions>1</divisions>
//!       <time><beats>4</beats><beat-type>4</beat-type></time>
//!       <clef><sign>G</sign><line>2</line></clef></attributes>
//!     <note><pitch><step>C</step><octave>5</octave></pitch>
//!       <duration>4</duration><type>whole</type></note>
//!   </measure></part>
//! </score-partwise>"#;
//!
//! let imported = mujson_import::import_musicxml_bytes(source.as_bytes()).expect("importable");
//! for notice in &imported.source_notices {
//!     println!("{} {}", notice.code, notice.message);
//! }
//! let bytes = mujson_core::write(&imported.score);
//! assert!(bytes.starts_with(b"{\n  \"format_version\": 0,"));
//! ```
//!
//! # Diagnostics
//!
//! Findings use [`mujson_core::Diagnostic`] and [`mujson_core::Notice`] (see
//! the `mujson-core` documentation for their fields and JSON shapes):
//!
//! - [`ImportError`] (the `Err` case) lists the reasons the source was refused
//!   (severity `Error`), followed by any source notices and review hints found
//!   before the refusal. `pointer` always leads into the MuJSON document that the
//!   importer made, or is empty; `location` is a one-based line and column in the
//!   source that `origin` names, `music_xml` or `mxl` with the archive member. A
//!   finding has both when both are known. One whose place in the source is not
//!   known has origin `imported_mujson` and no location. Related places are the
//!   same.
//!   [`ImportError::code`] returns the first code, which decides the
//!   command-line exit status.
//! - [`Imported::source_notices`] are `Info` or `Warning` diagnostics about the
//!   source: the defaults taken, content omitted by an import option, and places
//!   a person may want to review. Their codes are listed in [`codes`]; the
//!   file `CODES.md` in the crate's directory gives the severity and condition
//!   of each.
//! - [`Imported::core_notices`] are the notices `mujson-core` reported while
//!   checking the built document.
//!
//! # Resource limits
//!
//! The source may have at most [`MAX_XML_BYTES`] (64 MiB) of XML, 4,000,000 XML
//! nodes and nesting depth 128. An MXL archive may have at most 64 MiB in total,
//! 4096 members, a container description of 256 KiB, and a score member of at
//! most 64 MiB uncompressed. A score may have at most 256 parts, 256 staves per
//! part, 16,384 measures and 262,144 notes. Exceeding a limit refuses the source
//! with `XML_RESOURCE_LIMIT`, `MXL_RESOURCE_LIMIT` or `RESOURCE_LIMIT`.
#![warn(missing_docs)]
use crate::codes::*;
use mujson_core::codes::*;
mod admission;
pub mod codes;
mod container;
mod declaration;
mod notices;
mod options;
mod score;
mod xml;

use mujson_core::{Diagnostic, Notice, Refusal, Score};
pub use options::{
    AnalysisLabels, HiddenNotes, ImportOptions, PageTextsFromMetadata, SourceWithoutBeams,
    VoiceHomeStaff,
};

/// The largest MusicXML text, or MXL archive, accepted, in bytes.
pub const MAX_XML_BYTES: usize = mujson_core::MAX_DOCUMENT_BYTES;

/// A successfully imported score and the notices produced on the way.
#[derive(Debug)]
#[non_exhaustive]
pub struct Imported {
    /// The checked MuJSON score.
    pub score: Score,
    /// Findings about the MusicXML source (severity `Info` or `Warning`), in source order.
    pub source_notices: Vec<Diagnostic>,
    /// Notices of `mujson-core` about `score`; their pointers lead into it.
    pub core_notices: Vec<Notice>,
    /// How many written values [`ImportOptions::drop_derived`] left out of the score.
    pub dropped_values: usize,
}

/// The reasons a source was refused.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ImportError {
    /// The refusal first (severity `Error`), followed by any source notices and
    /// review hints found before it.
    pub diagnostics: Vec<Diagnostic>,
    /// The number of further errors of the made score that were left out, as in
    /// [`mujson_core::Refusal::omitted`].
    pub omitted: usize,
}

impl From<Diagnostic> for ImportError {
    fn from(diagnostic: Diagnostic) -> Self {
        Self {
            diagnostics: vec![diagnostic],
            omitted: 0,
        }
    }
}

impl ImportError {
    /// The code of the first diagnostic (`INVALID_SCORE` if there is none).
    pub fn code(&self) -> &'static str {
        self.diagnostics
            .first()
            .map_or(INVALID_SCORE, |row| row.code)
    }
}

impl From<Refusal> for ImportError {
    fn from(mut refusal: Refusal) -> Self {
        for diagnostic in &mut refusal.diagnostics {
            if diagnostic.origin == mujson_core::DiagnosticOrigin::Mujson {
                diagnostic.origin = mujson_core::DiagnosticOrigin::ImportedMujson;
            }
        }
        Self {
            diagnostics: refusal.diagnostics,
            omitted: refusal.omitted,
        }
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, row) in self.diagnostics.iter().enumerate() {
            if i != 0 {
                writeln!(out)?;
            }
            write!(out, "{}: {}", row.code, row.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ImportError {}

/// Import UTF-8 MusicXML or an MXL archive with the default [`ImportOptions`].
///
/// Bytes starting with `PK` are read as an MXL archive, anything else as
/// MusicXML text.
///
/// # Errors
///
/// Returns an [`ImportError`] when the source is invalid, unsupported or too large.
pub fn import_musicxml_bytes(bytes: &[u8]) -> Result<Imported, ImportError> {
    import_musicxml_bytes_with_options(bytes, ImportOptions::default())
}

/// Import UTF-8 MusicXML or an MXL archive with the given options.
///
/// # Errors
///
/// Returns an [`ImportError`] when the source is invalid, unsupported or too large.
pub fn import_musicxml_bytes_with_options(
    bytes: &[u8],
    options: ImportOptions,
) -> Result<Imported, ImportError> {
    if bytes.starts_with(b"PK") {
        let (name, data) = container::rootfile(bytes).map_err(|mut error| {
            for diagnostic in &mut error.diagnostics {
                diagnostic.origin = mujson_core::DiagnosticOrigin::Mxl { member: None };
            }
            error
        })?;
        let locate = |diagnostic: &mut Diagnostic| {
            if diagnostic.origin == mujson_core::DiagnosticOrigin::MusicXml {
                diagnostic.origin = mujson_core::DiagnosticOrigin::Mxl {
                    member: Some(name.clone()),
                };
            }
        };
        return import_text(&data, options)
            .map(|mut imported| {
                imported.source_notices.iter_mut().for_each(locate);
                imported
            })
            .map_err(|mut error| {
                error.diagnostics.iter_mut().for_each(locate);
                error
            });
    }
    if bytes.len() > MAX_XML_BYTES {
        return Err(xml::failure(
            XML_RESOURCE_LIMIT,
            None,
            "This MusicXML file is too large to import",
        ));
    }
    import_text(bytes, options)
}

fn import_text(bytes: &[u8], options: ImportOptions) -> Result<Imported, ImportError> {
    let source = std::str::from_utf8(bytes)
        .map_err(|error| xml::failure(INVALID_UTF8, None, error.to_string()))?;
    let (parsed, declared_version) = xml::parse(source)?;
    let root = parsed.root_element();
    admission::check(root).map_err(|mut error| {
        notices::refused_source(root, &mut error, Vec::new());
        error
    })?;
    // A sign may move to a voice that comes first in the file. Reparse the
    // edited text so the voice reader sees the sign once, on the printed note.
    // The edits preserve line breaks so findings still point to the source lines.
    let (revised, hidden_notices) = score::hidden_notes::prepare(root, options.hidden_notes)?;
    let revised = revised.as_deref().map(xml::parse).transpose()?;
    let root = revised.as_ref().map_or(root, |(doc, _)| doc.root_element());
    let score::BuiltScore {
        document,
        notices: mut source_notices,
        mut origins,
        accidentals,
        names,
        direction_y,
        ornament_sources,
        source_overlaps,
        multi_rest_claims,
    } = score::build(root, options).map_err(|mut error| {
        notices::refused_source(root, &mut error, hidden_notices.clone());
        error
    })?;
    source_notices.extend(hidden_notices);
    if declared_version.is_some_and(|version| root.attribute("version") != Some(version)) {
        let mut notice = xml::notice(
            root,
            MUSICXML_VERSION_MISMATCH,
            "The MusicXML version on the DOCTYPE line differs from the one on the score. Kept the \
             version on the score",
        );
        notice.severity = mujson_core::Severity::Warning;
        notice.location = None;
        source_notices.push(notice);
    }
    let read = origins
        .check(document, root)
        .and_then(|read| accidentals.apply(read, &names, &mut source_notices, &mut origins, root))
        .and_then(|read| {
            score::apply_appearance_order(read, &direction_y, &ornament_sources, &mut origins, root)
        });
    let score = match read {
        Ok(read) => read.score,
        Err(mut error) => {
            notices::refused_source(root, &mut error, source_notices);
            return Err(error);
        }
    };
    notices::printed_reviews(root, &score, &source_overlaps, &mut source_notices);
    notices::routed_ties(&score, &origins, &mut source_notices);
    notices::short_measures(&score, &mut source_notices);
    notices::strophic_repeat(&score, &origins, root, &mut source_notices);
    notices::multi_rests::report(&score, &multi_rest_claims, &mut source_notices);
    let (score, dropped_values) = if options.drop_derived {
        score::drop_derived(&score, &names)
    } else {
        (score, 0)
    };
    // The notices point into the score as it is written.
    let mujson_core::Read { score, notices, .. } =
        mujson_core::check_with_notices(score.document().clone()).expect("a checked score");
    Ok(Imported {
        score,
        dropped_values,
        source_notices,
        core_notices: notices,
    })
}
