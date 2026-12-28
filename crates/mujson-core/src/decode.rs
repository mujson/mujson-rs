//! The way from the JSON value of a file to a checked score, and what it reports.
//!
//! The checks run in stages. A stage goes through all its records and reports each error it finds;
//! the next one can then rely on what it checked.
//!
//! 1. The records: the fields, values and names that stand in each record (this module and
//!    [`crate::schema`]).
//! 2. The names: every reference leads to a record of a permitted kind ([`crate::names`]).
//! 3. The time: the length of each measure and what its voices hold ([`crate::index`]).
//! 4. The relations: spans, directions, lyrics, ossias, routes, choices and appearance, in the
//!    order of [`crate::canonical::finish`].
//!
//! An error must not bring others with it: a name is not unknown because its record is broken, and
//! a voice with a broken item has no wrong length. So the names and the time of a file with errors
//! are checked only in the parts that no error touches ([`crate::partial`]). They depend on few
//! other records, and which ones is easy to say. A relation can depend on nearly everything:
//! whether a tie connects follows from the repeats, the choices and the notes between. The
//! relations are therefore checked only in a file without errors in the first three stages, and
//! there in steps, each of which needs those before. The price is that some errors are reported
//! only when others have been repaired.
//!
//! A valid file goes the same way as before the first error of an invalid one: messages are made,
//! similar names looked for and places in the text found only when there is something to report.
use crate::budget::Findings;
use crate::codes::*;
use crate::input::Source;
use crate::names::{self, Doubtful, Index, Kinds, Owner, RecordKind, Reference, Target};
use crate::path::{OriginalPaths, Path, Place};
use crate::scalar::Rule;
use crate::{
    message, partial, schema::Document, Fault, Notice, Read, Refusal, Related, Score, Severity,
    FORMAT_VERSION,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) type Result<T> = std::result::Result<T, Fault>;

/// The errors are in the [`Context`], and what comes next cannot rely on this part of the score.
#[derive(Debug)]
pub(crate) struct Refused;

pub(crate) fn document(
    mut value: Value,
    source: Source<'_>,
    budget: usize,
) -> std::result::Result<Read, Refusal> {
    let mut ctx = Context::new(source);
    if let Some(version) = value.get("format_version").and_then(Value::as_u64) {
        if version != u64::from(FORMAT_VERSION) {
            ctx.report(other_version(version));
            return Err(ctx.refusal());
        }
    }
    let result = Document::process(&mut value, &Path::default(), &mut ctx);
    ctx.attempt(result);
    if ctx.refuses() {
        partial::check(value, &mut ctx);
        return Err(ctx.refusal());
    }
    if let Some(appearance) = value["appearance"].as_object() {
        ctx.appearance_order.extend(appearance.keys().cloned());
    }
    let document = serde_json::from_value(value)
        .map_err(|error| invalid(&Path::default(), error.to_string()))?;
    finish(document, ctx, budget)
}

pub(crate) fn other_version(version: impl std::fmt::Display) -> Fault {
    let message = format!(
        "The file has format version {version}. This program reads version {FORMAT_VERSION} only."
    );
    Fault::new(
        UNSUPPORTED_VERSION,
        Path::default().field("format_version"),
        message,
    )
}

pub(crate) fn finish(
    document: Document,
    ctx: Context<'_>,
    budget: usize,
) -> std::result::Result<Read, Refusal> {
    finish_with_paths(document, ctx, budget).map(|(read, _)| read)
}

pub(crate) fn finish_with_paths(
    mut document: Document,
    mut ctx: Context<'_>,
    budget: usize,
) -> std::result::Result<(Read, crate::interop::SourcePaths), Refusal> {
    // Without parts or measures every name is missing.
    ctx.check_content([
        document.music.parts.is_empty(),
        document.music.measures.is_empty(),
    ]);
    if ctx.refuses() {
        return Err(ctx.refusal());
    }
    ctx.check_references();
    if ctx.refuses() {
        let music = serde_json::to_value(&document.music).expect("records serialize");
        partial::check_measures(&music, &mut ctx);
        return Err(ctx.refusal());
    }
    crate::index::build(&mut document.music, &mut ctx);
    if ctx.refuses() {
        return Err(ctx.refusal());
    }
    let finished = crate::canonical::finish(&mut document, &mut ctx);
    let (routes, lyric_extents) = match finished {
        Ok(finished) if !ctx.refuses() => finished,
        _ => return Err(ctx.refusal()),
    };
    if crate::layout::size(&document)
        .map_err(|error| invalid(&Path::default(), error.to_string()))?
        > budget
    {
        return Err(crate::input::too_long(budget).into());
    }
    let read = Read {
        score: Score {
            document,
            index: ctx.index,
            routes,
            lyric_extents,
            derivations: Default::default(),
        },
        notices: ctx.notices.finish()?,
    };
    Ok((
        read,
        crate::interop::SourcePaths {
            records: ctx.original,
            fields: ctx.original_fields,
        },
    ))
}

pub(crate) struct Context<'a> {
    pub(crate) source: Source<'a>,
    pub(crate) original: OriginalPaths,
    pub(crate) original_fields: OriginalPaths,
    pub(crate) index: Index,
    pub(crate) references: Vec<Reference>,
    pub(crate) ranges: Vec<names::RangeReference>,
    pub(crate) repeats: BTreeSet<[String; 2]>,
    pub(crate) appearance_order: Vec<String>,
    pub(crate) cuts: Vec<(String, &'static str, bool)>,
    pub(crate) diagnostics: Findings<Fault>,
    resolved_findings: usize,
    pub(crate) notices: Findings<Notice>,
    field_orders: BTreeSet<std::any::TypeId>,
    pub(crate) repeat_field_orders: BTreeMap<String, Vec<String>>,
    pub(crate) measure: Option<String>,
    pub(crate) event: Option<String>,
    pub(crate) part: Option<usize>,
    pub(crate) grace: bool,
    /// The names that the errors so far leave in doubt.
    pub(crate) doubtful: Doubtful,
    /// In a file with errors, the measures whose length is not known.
    pub(crate) unsound_measures: BTreeSet<usize>,
    /// The written fields with a relative default and the rules that give it (none where the
    /// specification states it without a rule),
    /// when they are asked for.
    pub(crate) relative_defaults: Option<Vec<RelativeDefault>>,
}

pub(crate) type RelativeDefault = (String, &'static [crate::DerivationRule]);

impl<'a> Context<'a> {
    pub(crate) fn new(source: Source<'a>) -> Self {
        Self {
            source,
            original: OriginalPaths::default(),
            original_fields: OriginalPaths::default(),
            index: Index::default(),
            references: Vec::new(),
            ranges: Vec::new(),
            repeats: BTreeSet::new(),
            appearance_order: Vec::new(),
            cuts: Vec::new(),
            diagnostics: Findings::default(),
            resolved_findings: 0,
            notices: Findings::default(),
            field_orders: BTreeSet::new(),
            repeat_field_orders: BTreeMap::new(),
            measure: None,
            event: None,
            part: None,
            grace: false,
            doubtful: Doubtful::default(),
            unsound_measures: BTreeSet::new(),
            relative_defaults: None,
        }
    }

    /// Collects what the records of a checked document hold.
    pub(crate) fn read_again(&mut self, mut document: Value) {
        Document::process(&mut document, &Path::default(), self).expect("a checked document");
        assert!(!self.refuses(), "a checked document");
    }

    pub(crate) fn relative_default(
        &mut self,
        path: &Path,
        rules: &'static [crate::DerivationRule],
    ) {
        if let Some(fields) = &mut self.relative_defaults {
            fields.push((path.to_string(), rules));
        }
    }

    /// Checks every reference that no earlier error can have spoilt.
    pub(crate) fn check_references(&mut self) {
        let sound_repeats = !self.diagnostics.iter().any(|error| {
            let path = error.place.path();
            let steps = path.steps();
            let key = |i: usize| steps.get(i).and_then(|step| step.text());
            key(0) == Some("music") && (steps.len() == 1 || key(1) == Some("routes"))
        });
        for reference in std::mem::take(&mut self.references) {
            if self.refuses() && reference.uncertain(&self.index, &self.doubtful) {
                continue;
            }
            let result = reference.check(&self.index);
            self.attempt(result);
        }
        for range in std::mem::take(&mut self.ranges) {
            let result = range.check(&self.index, sound_repeats.then_some(&self.repeats));
            self.attempt(result);
        }
    }

    /// Reports a score without parts or measures.
    pub(crate) fn check_content(&mut self, empty: [bool; 2]) {
        for (empty, (list, what)) in empty
            .into_iter()
            .zip([("parts", "part"), ("measures", "measure")])
        {
            if empty {
                let message = format!("The score has no {what}. It needs at least one.");
                self.report(Fault::new(
                    INVALID_SCORE,
                    Path::default().field("music").field(list),
                    message,
                ));
            }
        }
    }

    /// Whether there is an error so far.
    pub(crate) fn refuses(&self) -> bool {
        !self.diagnostics.is_empty()
    }

    /// The number of errors so far. A check that relies on others compares it with an earlier one.
    pub(crate) fn errors(&self) -> usize {
        self.diagnostics.found()
    }

    /// Reports an error whose pointers are the present addresses of the records.
    pub(crate) fn report(&mut self, error: Fault) {
        self.resolve_findings();
        let error = self.source_error(error);
        self.report_written(error);
    }

    /// Reports an error whose places are those of the input as written.
    pub(crate) fn report_written(&mut self, error: Fault) {
        self.resolve_findings();
        self.diagnostics.push(error);
        self.resolved_findings = self.diagnostics.len();
    }

    /// The value of a check, or none after its error has been reported.
    pub(crate) fn attempt<T>(&mut self, result: Result<T>) -> Option<T> {
        result.map_err(|error| self.report(error)).ok()
    }

    /// [`Context::attempt`] for a value that should be or hold records.
    pub(crate) fn attempt_records<T: Wire>(
        &mut self,
        result: Result<()>,
        value: &Value,
        path: &Path,
    ) {
        if result.is_err() {
            self.doubt::<T>(value, path);
        }
        self.attempt(result);
    }

    /// The part that a record at this place belongs to.
    pub(crate) fn part_of(&self, path: &Path) -> Option<usize> {
        path.part().or(self.part)
    }

    /// Takes note of the names in a value that was not read to its end.
    fn doubt<T: Wire>(&mut self, value: &Value, path: &Path) {
        let part = self.part_of(path);
        if holds_records(value) {
            self.doubtful.records(value, T::KINDS, part);
        } else {
            self.doubtful.lose(T::KINDS, part);
        }
    }

    /// The first error so far, for a caller that shows one.
    pub(crate) fn first_error(&mut self) -> Result<()> {
        self.resolve_findings();
        self.diagnostics.iter().next().cloned().map_or(Ok(()), Err)
    }

    /// Ends a step whose results the next one needs.
    pub(crate) fn sound(&self) -> std::result::Result<(), Refused> {
        if self.refuses() {
            Err(Refused)
        } else {
            Ok(())
        }
    }

    pub(crate) fn refusal(&mut self) -> Refusal {
        self.resolve_findings();
        let errors = std::mem::take(&mut self.diagnostics);
        Fault::select(errors, self.source.text, &self.index)
    }

    /// Reports another writing than the canonical one, or a finding about the content.
    pub(crate) fn notice(
        &mut self,
        kind: &'static str,
        place: impl Into<Place>,
        message: std::fmt::Arguments<'_>,
    ) {
        self.notice_with(kind, place, message, None);
    }

    /// The same with a related place, whose pointer is a present address.
    pub(crate) fn notice_with(
        &mut self,
        kind: &'static str,
        place: impl Into<Place>,
        message: std::fmt::Arguments<'_>,
        related: Option<(&str, &str)>,
    ) {
        let written = |place| written(&self.original, &self.original_fields, &place);
        let place = written(place.into());
        let related = related.map(|(pointer, text)| (written(pointer.into()), text));
        self.notice_written(kind, place, message, related);
    }

    /// The same with places in the input as written.
    pub(crate) fn notice_written(
        &mut self,
        kind: &'static str,
        place: Place,
        message: std::fmt::Arguments<'_>,
        related: Option<(Place, &str)>,
    ) {
        let code = match kind {
            "unknown_derivation_rules" => UNKNOWN_DERIVATION_RULES,
            "printed_text_value_mismatch" => PRINTED_TEXT_VALUE_MISMATCH,
            "unreferenced_barline" => UNREFERENCED_END_BARLINE,
            "unprinted_component" => UNPRINTED_COMPONENT,
            _ => NONCANONICAL_INPUT,
        };
        if code == NONCANONICAL_INPUT && !self.source.authored_bytes {
            return;
        }
        let names = [&self.measure, &self.event].into_iter().flatten();
        let length = place.length()
            + related.as_ref().map_or(0, |(place, _)| place.length())
            + names.map(String::len).sum::<usize>();
        self.notices.push_with(length, || Notice {
            code,
            severity: if kind == "unknown_derivation_rules" {
                Severity::Warning
            } else {
                Severity::Info
            },
            kind,
            pointer: place.to_string(),
            measure: self.measure.clone(),
            event: self.event.clone(),
            message: message.to_string(),
            location: None,
            related: related
                .iter()
                .map(|(place, text)| Related::new(place.to_string(), *text))
                .collect(),
        });
    }

    pub(crate) fn source_pointer(&self, pointer: &str) -> String {
        self.original
            .resolve_with_fields(&self.original_fields, pointer)
    }

    fn source_error(&self, mut error: Fault) -> Fault {
        for place in error.places_mut() {
            *place = written(&self.original, &self.original_fields, place);
        }
        error
    }

    pub(crate) fn reorder_records(&mut self, path: &str, order: &[usize]) {
        self.resolve_findings();
        self.original.reorder(&Place::from(path).path(), order);
    }

    fn resolve_findings(&mut self) {
        // Pending diagnostics refer to the current slots. Pin them before
        // shuffling rows, and finish any remaining diagnostics at admission.
        for error in self.diagnostics.iter_mut().skip(self.resolved_findings) {
            for place in error.places_mut() {
                *place = written(&self.original, &self.original_fields, place);
            }
        }
        self.resolved_findings = self.diagnostics.len();
    }

    pub(crate) fn locate_appearance_notices(&mut self, appearance: &crate::schema::Appearance) {
        for notice in self.notices.iter_mut() {
            if notice.kind == "unprinted_component" {
                continue;
            }
            let Some(path) = notice.pointer.strip_prefix("/appearance/") else {
                continue;
            };
            let mut pieces = path.split('/');
            let Some((table, row)) = pieces.next().zip(pieces.next()) else {
                continue;
            };
            let Some(row) = row.parse::<usize>().ok() else {
                continue;
            };
            let Some(target) = appearance.row(table, row).and_then(|row| row.of()) else {
                continue;
            };
            if let Some(at) = self.index.written_position(target) {
                notice
                    .measure
                    .clone_from(&self.index.measures()[at.measure].name);
                if at.head.is_some() {
                    notice.event = Some(target.into());
                }
            }
        }
    }

    /// A reference to a record of the same part.
    pub(crate) fn reference_in_part(&mut self, name: &str, path: &Path, target: Target) {
        let part = path.part().or(self.part);
        let owner = part.map(Owner::Part).unwrap_or_default();
        self.reference(name, path, target, owner);
    }

    pub(crate) fn reference(&mut self, name: &str, path: &Path, target: Target, owner: Owner) {
        self.references.push(Reference {
            name: name.into(),
            path: path.clone(),
            target,
            owner,
        });
    }
}

pub(crate) trait Wire: DeserializeOwned + serde::Serialize {
    const FIELDS: &'static [&'static str] = &[];
    const OPTIONAL: bool = false;
    /// The kinds that the record itself can have.
    const OWN: Kinds = Kinds::NONE;
    /// The kinds of the records with names that the value is or holds.
    const KINDS: Kinds = Kinds::NONE;
    /// The words of a vocabulary.
    const WORDS: &'static [&'static str] = &[];

    fn compact_len(&self) -> usize {
        // Used for small wire unions whose representation is defined by serde.
        let mut bytes = CompactBytes(0);
        serde_json::to_writer(&mut bytes, self).expect("record is serializable");
        bytes.0
    }

    fn has_field(&self, _field: &str) -> bool {
        false
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()>;

    fn process_field(
        value: &mut Value,
        path: &Path,
        ctx: &mut Context<'_>,
        _: Option<&'static str>,
    ) -> Result<()> {
        Self::process(value, path, ctx)
    }
}

/// Whether a value that is not as it should be can still be read as records with names.
fn holds_records(value: &Value) -> bool {
    match value {
        Value::Object(fields) => !fields.is_empty(),
        Value::Array(rows) => rows.iter().any(Value::is_object),
        _ => false,
    }
}

struct CompactBytes(usize);

impl std::io::Write for CompactBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn quoted_len(text: &str) -> usize {
    text.bytes().fold(2usize, |length, byte| {
        length.saturating_add(match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 8 | 12 => 2,
            0..=31 => 6,
            _ => 1,
        })
    })
}

pub(crate) fn object_len(fields: impl IntoIterator<Item = (usize, usize)>) -> usize {
    let mut length = 2usize;
    for (i, (key, value)) in fields.into_iter().enumerate() {
        length = length
            .saturating_add(key)
            .saturating_add(value)
            .saturating_add(1 + usize::from(i != 0));
    }
    length
}

fn list_len<T: Wire>(items: &[T]) -> usize {
    items
        .iter()
        .fold(2 + items.len().saturating_sub(1), |size, item| {
            size.saturating_add(item.compact_len())
        })
}

impl<T: Wire> Wire for Option<T> {
    const OPTIONAL: bool = true;
    const KINDS: Kinds = T::KINDS;

    fn compact_len(&self) -> usize {
        self.as_ref().map_or(4, Wire::compact_len)
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        T::process(value, path, ctx)
    }
    fn process_field(
        value: &mut Value,
        path: &Path,
        ctx: &mut Context<'_>,
        vocabulary: Option<&'static str>,
    ) -> Result<()> {
        T::process_field(value, path, ctx, vocabulary)
    }
}

impl<T: Wire> Wire for Vec<T> {
    const KINDS: Kinds = T::KINDS;

    fn compact_len(&self) -> usize {
        list_len(self)
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        if !value.is_array() {
            return Err(wrong_type(path, value, "a list"));
        }
        for (index, item) in value.as_array_mut().into_iter().flatten().enumerate() {
            let path = path.entry(index);
            let result = T::process(item, &path, ctx);
            ctx.attempt_records::<T>(result, item, &path);
        }
        Ok(())
    }
}

impl<T: Wire, const N: usize> Wire for [T; N]
where
    [T; N]: DeserializeOwned + serde::Serialize,
{
    fn compact_len(&self) -> usize {
        list_len(self)
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        match value.as_array() {
            None => {
                let expected = format!("a list of {N} entries");
                return Err(wrong_type(path, value, &expected));
            }
            Some(items) if items.len() != N => {
                let message = format!(
                    "{} has {}. It must have {N}.",
                    message::field(path),
                    message::count(items.len(), "entry", "entries")
                );
                return Err(invalid(path, message));
            }
            _ => {}
        }
        Vec::<T>::process(value, path, ctx)
    }
}

macro_rules! primitive {
    ($($type:ty => $access:ident, $expected:literal);* $(;)?) => {$(
        impl Wire for $type {
            fn process(value: &mut Value, path: &Path, _: &mut Context<'_>) -> Result<()> {
                value.$access().ok_or_else(|| wrong_type(path, value, $expected))?;
                Ok(())
            }
        }
    )*};
}
primitive!(bool => as_bool, "true or false"; serde_json::Number => as_number, "a number");
impl Wire for String {
    fn compact_len(&self) -> usize {
        quoted_len(self)
    }
    fn process(value: &mut Value, path: &Path, _: &mut Context<'_>) -> Result<()> {
        value
            .as_str()
            .ok_or_else(|| wrong_type(path, value, "a string"))?;
        Ok(())
    }
}

/// `-0` is a spelling of the integer 0.
fn negative_zero(path: &Path, ctx: &mut Context<'_>) {
    if ctx.source.numbers.get(path) == Some(&"-0") {
        ctx.notice(
            "equivalent_spelling",
            path,
            format_args!("The number is written \"-0\". The canonical form writes 0."),
        );
    }
}

macro_rules! integer {
    ($($type:ty => $access:ident),* $(,)?) => {$(
        impl Wire for $type {
            fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
                value.$access().and_then(|n| <$type>::try_from(n).ok())
                    .ok_or_else(|| wrong_integer(path, value, i64::from(<$type>::MIN), i64::from(<$type>::MAX)))?;
                negative_zero(path, ctx);
                Ok(())
            }
        }
    )*};
}
integer!(u8 => as_u64, u16 => as_u64, i8 => as_i64);

// Numbers without a bound in the format are stored in 32 bits; an integer
// beyond them exceeds the capacity of this reader.
macro_rules! capacity_integer {
    ($type:ty, $signed:literal) => {
        impl Wire for $type {
            fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
                if value
                    .as_i64()
                    .and_then(|n| <$type>::try_from(n).ok())
                    .is_some()
                {
                    negative_zero(path, ctx);
                    return Ok(());
                }
                let written = value.to_string();
                let raw = ctx.source.numbers.get(path).copied().unwrap_or(&written);
                let digits = if $signed {
                    raw.strip_prefix('-').unwrap_or(raw)
                } else {
                    raw
                };
                let integer = value.is_number()
                    && !digits.is_empty()
                    && digits.bytes().all(|b| b.is_ascii_digit());
                Err(if integer {
                    let raw: String = raw.chars().take(40).collect();
                    let message = format!(
                        "The number {raw} is beyond the range that this program can hold, {} to {}.",
                        <$type>::MIN,
                        <$type>::MAX
                    );
                    Fault::new(RESOURCE_LIMIT, path, message)
                } else {
                    let least = if $signed { i64::MIN } else { 0 };
                    wrong_integer(path, value, least, i64::MAX)
                })
            }
        }
    };
}
capacity_integer!(u32, false);
capacity_integer!(i32, true);

/// The place in the input as written of a place in the records as they are now.
fn written(records: &OriginalPaths, fields: &OriginalPaths, place: &Place) -> Place {
    match place {
        Place::Path(path) => path.written().into(),
        Place::Pointer(pointer) => records.resolve_with_fields(fields, pointer).into(),
    }
}

pub(crate) fn invalid(path: &Path, message: impl Into<String>) -> Fault {
    Fault::new(INVALID_JSON, path, message)
}

/// A value of another JSON type than the field has.
pub(crate) fn wrong_type(path: &Path, value: &Value, expected: &str) -> Fault {
    let (field, found) = (message::field(path), message::value(value));
    invalid(path, format!("{field} is {found}. It must be {expected}."))
}

fn wrong_integer(path: &Path, value: &Value, low: i64, high: i64) -> Fault {
    wrong_type(path, value, &format!("a whole number{}", range(low, high)))
}

/// ` from 0 to 8`, ` of 1 or more`, or nothing where only this implementation has a bound.
pub(crate) fn range(low: i64, high: i64) -> String {
    if high < i64::from(u32::MAX) {
        format!(" from {low} to {high}")
    } else if low >= 0 {
        format!(" of {low} or more")
    } else {
        String::new()
    }
}

pub(crate) fn object<'a>(value: &'a mut Value, path: &Path) -> Result<&'a mut Map<String, Value>> {
    if !value.is_object() {
        return Err(wrong_type(path, value, "an object"));
    }
    Ok(value.as_object_mut().expect("checked object"))
}

/// Reports each field that the record does not have. It can be one that the record has, by a wrong
/// name.
pub(crate) fn unknown_fields<T: Wire>(
    fields: &Map<String, Value>,
    path: &Path,
    ctx: &mut Context<'_>,
) {
    let part = ctx.part_of(path);
    let keys = T::FIELDS;
    let missing = keys.iter().copied();
    let missing: Arc<[_]> = missing
        .filter(|&known| !fields.contains_key(known))
        .collect();
    let id = match (T::OWN.is_empty(), fields.contains_key("id")) {
        // Such a record has no name; it can stand in the place of one that has.
        (true, _) => T::KINDS,
        (false, false) => T::OWN,
        (false, true) => Kinds::NONE,
    };
    for (key, value) in fields {
        if keys.contains(&key.as_str()) {
            continue;
        }
        if !T::OWN.is_empty() || key == "id" {
            ctx.doubtful.name(value, id, part);
        }
        ctx.doubtful.records(value, T::KINDS, part);
        let message = format!("This record has no field {}.", message::quote(key));
        let (key, missing) = (key.clone(), missing.clone());
        let error = invalid(&path.key(key.as_str()), message);
        ctx.report(error.with_advice(move |_, search| {
            let known = message::choices(keys, &key, search);
            let hint = message::nearest_hint(&key, &missing, search);
            format!(" Its fields are {known}.{hint}")
        }));
    }
}

/// The error of a record that needs exactly one of some fields, which say what it is.
pub(crate) fn one_of(
    code: &'static str,
    fields: &Map<String, Value>,
    words: &'static [&'static str],
    what: &str,
    path: &Path,
) -> Fault {
    let quoted =
        |words: &[&str], last| message::join(words.iter().map(|word| message::quote(word)), last);
    let found: Vec<_> = words
        .iter()
        .copied()
        .filter(|&word| fields.contains_key(word))
        .collect();
    if found.is_empty() {
        let message = format!(
            "This {what} has none of the fields {}. It needs one of them.",
            quoted(words, "and")
        );
        let keys: Vec<_> = fields.keys().cloned().collect();
        Fault::new(code, path, message).with_advice(move |_, search| {
            let mut near = keys
                .iter()
                .filter_map(|key| search.nearest(key, words.iter().copied()));
            near.next().map_or_else(String::new, message::hint)
        })
    } else {
        let message = format!(
            "This {what} has the fields {}. It must have only one of them.",
            quoted(&found, "and")
        );
        Fault::new(code, path, message)
    }
}

/// The keys as written, when they are not in the order of the record. Its unknown fields are
/// reported before.
pub(crate) fn written_order(fields: &Map<String, Value>, keys: &[&str]) -> Option<Vec<String>> {
    let ranks = fields
        .keys()
        .filter_map(|key| keys.iter().position(|known| known == key));
    (!ranks.is_sorted()).then(|| fields.keys().cloned().collect())
}

pub(crate) fn field_order<T: Wire + 'static>(
    fields: &mut Map<String, Value>,
    original: Option<Vec<String>>,
    kind: crate::schema::RecordClass,
    path: &Path,
    ctx: &mut Context<'_>,
) {
    use crate::schema::RecordClass;
    let keys = T::FIELDS;
    let mut specialized = Vec::new();
    let keys = if kind == RecordClass::MarkStyle
        && fields["mark"].as_str().and_then(|mark| mark.parse().ok())
            == Some(crate::schema::MarkKind::Fermata)
    {
        specialized.extend(keys.iter().copied().filter(|&key| key != "placement"));
        specialized.insert(crate::schema::FERMATA_PLACEMENT_POSITION, "placement");
        specialized.as_slice()
    } else {
        keys
    };
    // The written order is compared with the sequence of this very record,
    // which for a fermata row differs from the generic one (canonical, Section 6).
    let original = original.or_else(|| written_order(fields, keys));
    if kind == RecordClass::Repeat {
        if let Some(original) = original {
            ctx.repeat_field_orders.insert(path.to_string(), original);
        }
    } else {
        report_field_order::<T>(|key| fields.contains_key(key), keys, original, path, ctx);
    }
    if !keys
        .iter()
        .filter_map(|key| fields.keys().position(|actual| actual == key))
        .is_sorted()
    {
        let mut raw = std::mem::take(fields);
        for key in keys {
            if let Some((key, value)) = raw.shift_remove_entry(*key) {
                fields.insert(key, value);
            }
        }
        // Unions can normalize their shape before reaching the record.
        fields.extend(raw);
    }
}

pub(crate) fn report_field_order<T: 'static>(
    present: impl Fn(&str) -> bool,
    keys: &[&str],
    original: Option<Vec<String>>,
    path: impl Into<Place>,
    ctx: &mut Context<'_>,
) {
    if original.is_some_and(|original| {
        !keys
            .iter()
            .filter(|key| present(key))
            .filter_map(|key| original.iter().position(|actual| actual == key))
            .is_sorted()
    }) && ctx.field_orders.insert(std::any::TypeId::of::<T>())
    {
        let order = keys.iter().filter(|key| present(key));
        let order = message::join(order.map(|key| message::quote(key)), "and");
        ctx.notice(
            "field_order",
            path,
            format_args!(
                "The fields of this record are not in the canonical order: {order}. This is \
                 reported once for each kind of record."
            ),
        );
    }
}

pub(crate) fn declare(
    fields: &Map<String, Value>,
    kind: Option<RecordKind>,
    path: &Path,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let Some((kind, id)) = kind.zip(fields.get("id")) else {
        return Ok(());
    };
    let Some(name) = id.as_str() else {
        // The error is that of the field.
        return Ok(());
    };
    if let Some(why) = names::fault(name) {
        return Err(Fault::new(INVALID_ID, path.field("id"), why));
    }
    let kind = if kind == RecordKind::Note {
        crate::NoteKind::of(
            fields
                .get("note")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )
        .record_kind(ctx.grace)
    } else {
        kind
    };
    ctx.index.insert(name, kind, path, ctx.part)
}

/// After an error in a record: its fields say which kind it has, and its name may be another one.
pub(crate) fn doubt_record<T: Wire>(
    fields: &Map<String, Value>,
    declared: bool,
    path: &Path,
    ctx: &mut Context<'_>,
) {
    let part = ctx.part_of(path);
    if let Some(id) = fields.get("id") {
        ctx.doubtful.name(id, T::OWN, part);
        if !declared || !id.is_string() {
            ctx.doubtful.lose(T::OWN, part);
        }
        // Of two records with one name, either can be the one that should have another.
        let first = id.as_str().filter(|_| !declared);
        if let Some(first) = first.and_then(|name| ctx.index.name(name)) {
            ctx.doubtful.lose(Kinds::of(first.kind), first.part);
        }
    }
}

/// A field in the table of its record.
pub(crate) struct Field {
    pub(crate) name: &'static str,
    /// The description, which the JSON Schema has too.
    pub(crate) about: &'static str,
}

pub(crate) fn field<T: Wire>(
    fields: &mut Map<String, Value>,
    field: &Field,
    rules: &[Rule],
    parent: &Path,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let key = field.name;
    let Some(value) = fields.get_mut(key) else {
        let code = rules.iter().find_map(|rule| match rule {
            Rule::Required(code) => Some(*code),
            _ => None,
        });
        if code.is_none() && T::OPTIONAL {
            return Ok(());
        }
        let what = match T::WORDS {
            [] => format!("It is required here: {}", message::clause(field.about)),
            words => format!(
                "Allowed: {}",
                message::choices(words, "", &mut Default::default())
            ),
        };
        let message = format!("{} is missing. {what}.", message::quote(key));
        // Of all records only an instrument needs a name.
        let lost = match key {
            "id" => Kinds::of(RecordKind::Instrument),
            _ => T::KINDS,
        };
        ctx.doubtful.lose(lost, ctx.part_of(parent));
        return Err(Fault::new(
            code.unwrap_or(INVALID_JSON),
            parent.field(key),
            message,
        ));
    };
    let path = parent.field(key);
    let vocabulary = rules.iter().find_map(|rule| match rule {
        Rule::Vocabulary(code) => Some(*code),
        _ => None,
    });
    let before = ctx.errors();
    let result = T::process_field(value, &path, ctx, vocabulary);
    if result.is_err() {
        ctx.doubt::<T>(value, &path);
    }
    result.map_err(|error| {
        // What the type cannot hold is also outside the range of the field, which the message
        // gives. It is an error of the format, and not of the capacity, where the format bounds
        // the field.
        match rules.iter().find_map(|rule| match rule {
            Rule::Int(low, high, code) => Some((*low, *high, *code)),
            _ => None,
        }) {
            Some((low, high, code)) if error.code != RESOURCE_LIMIT || high < u32::MAX.into() => {
                let code = if error.code == RESOURCE_LIMIT {
                    code
                } else {
                    error.code
                };
                crate::scalar::outside(code, &path, value, low, high)
            }
            _ => error,
        }
    })?;
    if ctx.errors() != before {
        return Ok(());
    }
    let mut omit = false;
    for rule in rules {
        let applied = rule.apply(value, &path, ctx);
        if applied.is_err() {
            ctx.doubt::<T>(value, &path);
        }
        omit |= applied?;
    }
    if omit {
        fields.shift_remove(key);
    }
    Ok(())
}
