//! Schema traversal, source notices and deferred reference resolution.
use crate::budget::Findings;
use crate::codes::*;
use crate::input::{child, OriginalPaths, Source};
use crate::names::{self, Index, Owner, RecordKind, Reference, Target};
use crate::{schema::Document, Diagnostic, Notice, Read, Refusal, Score, Severity, FORMAT_VERSION};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Result<T> = std::result::Result<T, Diagnostic>;

pub(crate) fn document(
    mut value: Value,
    source: Source<'_>,
    budget: usize,
) -> std::result::Result<Read, Refusal> {
    let mut ctx = Context::new(source);
    if let Some(version) = value.get("format_version").and_then(Value::as_u64) {
        if version != u64::from(FORMAT_VERSION) {
            return Err(Diagnostic::error(
                UNSUPPORTED_VERSION,
                "/format_version",
                format!("Unsupported format version {version}"),
            )
            .into());
        }
    }
    Document::process(&mut value, "", &mut ctx).map_err(|error| ctx.source_error(error))?;
    if let Some(appearance) = value["appearance"].as_object() {
        ctx.appearance_order.extend(appearance.keys().cloned());
    }
    let document = serde_json::from_value(value).map_err(|error| invalid("", error.to_string()))?;
    finish(document, ctx, budget)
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
    ctx.check_references()
        .map_err(|error| ctx.source_error(error))?;
    for (empty, path) in [
        (document.music.parts.is_empty(), "/music/parts"),
        (document.music.measures.is_empty(), "/music/measures"),
    ] {
        if empty {
            let message = "At least one Part and measure are needed";
            return Err(Diagnostic::error(INVALID_SCORE, path, message).into());
        }
    }
    crate::index::build(&mut document.music, &mut ctx)?;
    let (routes, lyric_extents) = crate::canonical::finish(&mut document, &mut ctx)
        .map_err(|error| ctx.source_error(error))?;
    ctx.resolve_findings();
    let diagnostics = ctx.diagnostics.finish()?;
    if !diagnostics.is_empty() {
        return Err(Refusal { diagnostics });
    }
    if crate::layout::size(&document).map_err(|error| invalid("", error.to_string()))? > budget {
        return Err(Diagnostic::error(
            RESOURCE_LIMIT,
            "",
            "Canonical document exceeds the byte budget",
        )
        .into());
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
    pub(crate) diagnostics: Findings<Diagnostic>,
    resolved_findings: usize,
    pub(crate) notices: Findings<Notice>,
    field_orders: BTreeSet<std::any::TypeId>,
    pub(crate) repeat_field_orders: BTreeMap<String, Vec<String>>,
    pub(crate) measure: Option<String>,
    pub(crate) event: Option<String>,
    pub(crate) part: Option<usize>,
    pub(crate) grace: bool,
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
            relative_defaults: None,
        }
    }

    /// Collects what the records of a checked document hold.
    pub(crate) fn read_again(&mut self, mut document: Value) {
        Document::process(&mut document, "", self).expect("a checked document");
    }

    pub(crate) fn relative_default(&mut self, path: &str, rules: &'static [crate::DerivationRule]) {
        if let Some(fields) = &mut self.relative_defaults {
            fields.push((path.into(), rules));
        }
    }

    pub(crate) fn check_references(&self) -> Result<()> {
        for reference in &self.references {
            reference.check(&self.index)?;
        }
        for range in &self.ranges {
            range.check(&self.index, &self.repeats)?;
        }
        Ok(())
    }

    pub(crate) fn notice(&mut self, kind: &'static str, path: &str) {
        self.notice_original(kind, &self.source_pointer(path));
    }

    pub(crate) fn source_pointer(&self, pointer: &str) -> String {
        self.original
            .resolve_with_fields(&self.original_fields, pointer)
    }

    pub(crate) fn source_error(&self, mut error: Diagnostic) -> Diagnostic {
        error.pointer = self.source_pointer(&error.pointer);
        error
    }

    pub(crate) fn reorder_records(&mut self, path: &str, order: &[usize]) {
        self.resolve_findings();
        self.original.reorder(path, order);
    }

    fn resolve_findings(&mut self) {
        // Pending diagnostics refer to the current slots. Pin them before
        // shuffling rows, and finish any remaining diagnostics at admission.
        for error in self.diagnostics.iter_mut().skip(self.resolved_findings) {
            error.pointer = self
                .original
                .resolve_with_fields(&self.original_fields, &error.pointer);
        }
        self.resolved_findings = self.diagnostics.len();
    }

    pub(crate) fn notice_original(&mut self, kind: &'static str, path: &str) {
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
        self.notices.push(Notice {
            code,
            severity: if kind == "unknown_derivation_rules" {
                Severity::Warning
            } else {
                Severity::Info
            },
            kind,
            pointer: path.into(),
            measure: self.measure.clone(),
            event: self.event.clone(),
        });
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

    pub(crate) fn reference(&mut self, name: &str, path: &str, target: Target, owner: Owner) {
        self.references.push(Reference {
            name: name.into(),
            pointer: path.into(),
            target,
            owner,
        });
    }
}

pub(crate) trait Wire: DeserializeOwned + serde::Serialize {
    const FIELDS: &'static [&'static str] = &[];
    const OPTIONAL: bool = false;

    fn compact_len(&self) -> usize {
        // Used for small wire unions whose representation is defined by serde.
        let mut bytes = CompactBytes(0);
        serde_json::to_writer(&mut bytes, self).expect("record is serializable");
        bytes.0
    }

    fn has_field(&self, _field: &str) -> bool {
        false
    }

    fn process(value: &mut Value, path: &str, ctx: &mut Context<'_>) -> Result<()>;

    fn process_field(
        value: &mut Value,
        path: &str,
        ctx: &mut Context<'_>,
        _: Option<&'static str>,
    ) -> Result<()> {
        Self::process(value, path, ctx)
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

    fn compact_len(&self) -> usize {
        self.as_ref().map_or(4, Wire::compact_len)
    }

    fn process(value: &mut Value, path: &str, ctx: &mut Context<'_>) -> Result<()> {
        T::process(value, path, ctx)
    }
    fn process_field(
        value: &mut Value,
        path: &str,
        ctx: &mut Context<'_>,
        vocabulary: Option<&'static str>,
    ) -> Result<()> {
        T::process_field(value, path, ctx, vocabulary)
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn compact_len(&self) -> usize {
        list_len(self)
    }

    fn process(value: &mut Value, path: &str, ctx: &mut Context<'_>) -> Result<()> {
        for (index, item) in value
            .as_array_mut()
            .ok_or_else(|| invalid(path, "Expected an array"))?
            .iter_mut()
            .enumerate()
        {
            T::process(item, &child(path, index), ctx)?;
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

    fn process(value: &mut Value, path: &str, ctx: &mut Context<'_>) -> Result<()> {
        if value.as_array().is_none_or(|items| items.len() != N) {
            return Err(invalid(
                path,
                format!("Expected an array with {N} elements"),
            ));
        }
        Vec::<T>::process(value, path, ctx)
    }
}

macro_rules! primitive {
    ($($type:ty => $access:ident),* $(,)?) => {$(
        impl Wire for $type {
            fn process(value: &mut Value, path: &str, _: &mut Context<'_>) -> Result<()> {
                value.$access().ok_or_else(|| invalid(path, concat!("Expected ", stringify!($type))))?;
                Ok(())
            }
        }
    )*};
}
primitive!(bool => as_bool, serde_json::Number => as_number);
impl Wire for String {
    fn compact_len(&self) -> usize {
        quoted_len(self)
    }
    fn process(value: &mut Value, path: &str, _: &mut Context<'_>) -> Result<()> {
        value
            .as_str()
            .ok_or_else(|| invalid(path, "Expected String"))?;
        Ok(())
    }
}

/// `-0` is a spelling of the integer 0.
fn negative_zero(path: &str, ctx: &mut Context<'_>) {
    if ctx.source.numbers.get(path) == Some(&"-0") {
        ctx.notice("equivalent_spelling", path);
    }
}

macro_rules! integer {
    ($($type:ty => $access:ident),* $(,)?) => {$(
        impl Wire for $type {
            fn process(value: &mut Value, path: &str, ctx: &mut Context<'_>) -> Result<()> {
                value.$access().and_then(|n| <$type>::try_from(n).ok())
                    .ok_or_else(|| invalid(path, concat!("Expected an integer in the range of ", stringify!($type))))?;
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
            fn process(value: &mut Value, path: &str, ctx: &mut Context<'_>) -> Result<()> {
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
                    Diagnostic::error(
                        RESOURCE_LIMIT,
                        path,
                        concat!(
                            "Integer exceeds the ",
                            stringify!($type),
                            " capacity of this reader"
                        ),
                    )
                } else {
                    invalid(
                        path,
                        concat!("Expected an integer in the range of ", stringify!($type)),
                    )
                })
            }
        }
    };
}
capacity_integer!(u32, false);
capacity_integer!(i32, true);

pub(crate) fn invalid(path: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(INVALID_JSON, path, message)
}

pub(crate) fn object<'a>(value: &'a mut Value, path: &str) -> Result<&'a mut Map<String, Value>> {
    value
        .as_object_mut()
        .ok_or_else(|| invalid(path, "Expected an object"))
}

pub(crate) fn validate_keys(
    fields: &Map<String, Value>,
    keys: &[&str],
    path: &str,
) -> Result<Option<Vec<String>>> {
    let mut previous = None;
    let mut out_of_order = false;
    for key in fields.keys() {
        let rank = keys
            .iter()
            .position(|known| known == key)
            .ok_or_else(|| invalid(&child(path, key), format!("Unknown field {key:?}")))?;
        out_of_order |= previous.replace(rank).is_some_and(|earlier| earlier > rank);
    }
    Ok(out_of_order.then(|| fields.keys().cloned().collect()))
}

pub(crate) fn field_order<T: Wire + 'static>(
    fields: &mut Map<String, Value>,
    original: Option<Vec<String>>,
    kind: crate::order::RecordClass,
    path: &str,
    ctx: &mut Context<'_>,
) {
    use crate::order::RecordClass;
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
    let original = original.or_else(|| {
        let ranks: Vec<_> = fields
            .keys()
            .filter_map(|key| keys.iter().position(|known| known == key))
            .collect();
        (!ranks.is_sorted()).then(|| fields.keys().cloned().collect())
    });
    if kind == RecordClass::Repeat {
        if let Some(original) = original {
            ctx.repeat_field_orders.insert(path.into(), original);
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
    path: &str,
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
        ctx.notice("field_order", path);
    }
}

pub(crate) fn declare(
    fields: &Map<String, Value>,
    kind: Option<RecordKind>,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let Some((kind, name)) = kind.zip(fields.get("id").and_then(Value::as_str)) else {
        return Ok(());
    };
    if !names::valid(name) {
        return Err(Diagnostic::error(
            INVALID_ID,
            &child(path, "id"),
            "Invalid record name",
        ));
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

pub(crate) fn field<T: Wire>(
    fields: &mut Map<String, Value>,
    key: &str,
    rules: &[crate::scalar::Rule],
    parent: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let path = child(parent, key);
    let Some(value) = fields.get_mut(key) else {
        if let Some(code) = rules.iter().find_map(|rule| match rule {
            crate::scalar::Rule::Required(code) => Some(*code),
            _ => None,
        }) {
            return Err(Diagnostic::error(
                code,
                &path,
                format!("Missing required field {key}"),
            ));
        }
        return if T::OPTIONAL {
            Ok(())
        } else {
            Err(invalid(&path, "Missing required field"))
        };
    };
    let vocabulary = rules.iter().find_map(|rule| match rule {
        crate::scalar::Rule::Vocabulary(code) => Some(*code),
        _ => None,
    });
    if let Err(error) = T::process_field(value, &path, ctx, vocabulary) {
        // A field whose format range is bounded reports an out-of-range
        // integer as a format error, not as capacity.
        let bounded = rules.iter().find_map(|rule| match rule {
            crate::scalar::Rule::Int(_, high, code) if *high < i64::from(u32::MAX) => Some(*code),
            _ => None,
        });
        return Err(match bounded {
            Some(code) if error.code == RESOURCE_LIMIT => {
                Diagnostic::error(code, &path, "Integer is outside the permitted range")
            }
            _ => error,
        });
    }
    let mut omit = false;
    for rule in rules {
        omit |= rule.apply(value, &path, ctx)?;
    }
    if omit {
        fields.shift_remove(key);
    }
    Ok(())
}
