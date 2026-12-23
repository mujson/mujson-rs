//! Record checks and normalization that do not need the written index.
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::printed_text::PrintedText;
use crate::Diagnostic;
use serde_json::{Map, Value};

type Fields = Map<String, Value>;

pub(crate) fn string<'a>(fields: &'a Fields, key: &str) -> Option<&'a str> {
    fields.get(key).and_then(Value::as_str)
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum RecordClass {
    Appearance,
    Barline,
    Chord,
    Clef,
    CountedEnding,
    Document,
    Dynamic,
    Figure,
    FiguredBass,
    GlobalStyle,
    GraceChord,
    GraceNote,
    Hairpin,
    Harmony,
    Head,
    Jump,
    LyricLine,
    MarkStyle,
    Measure,
    Music,
    Note,
    OmissionHeads,
    OmissionRange,
    OssiaStyle,
    PartStyle,
    Rehearsal,
    Repeat,
    Syllable,
    Tempo,
    TextDirection,
    Ordinary,
}
use RecordClass::*;

pub(crate) enum Location {
    Measure(Option<String>),
    Event(Option<String>),
    Unchanged,
}

pub(crate) fn enter(kind: RecordClass, fields: &Fields, ctx: &mut Context<'_>) -> Location {
    match kind {
        Measure => Location::Measure(std::mem::replace(
            &mut ctx.measure,
            string(fields, "id").map(str::to_owned),
        )),
        Note | GraceNote | Head => Location::Event(std::mem::replace(
            &mut ctx.event,
            string(fields, "id").map(str::to_owned),
        )),
        Chord | GraceChord => {
            let name = fields
                .get("chord")
                .and_then(Value::as_array)
                .and_then(|heads| heads.first())
                .and_then(|head| head.get("id"))
                .and_then(Value::as_str);
            Location::Event(std::mem::replace(&mut ctx.event, name.map(str::to_owned)))
        }
        _ => Location::Unchanged,
    }
}

pub(crate) fn leave(location: Location, ctx: &mut Context<'_>) {
    match location {
        Location::Measure(value) => ctx.measure = value,
        Location::Event(value) => ctx.event = value,
        Location::Unchanged => {}
    }
}

pub(crate) fn required_content(kind: RecordClass, fields: &Fields, path: &str) -> Result<()> {
    let missing = match kind {
        Head if string(fields, "note")
            .is_some_and(|note| crate::NoteKind::of(note) != crate::NoteKind::Pitched) =>
        {
            Some((INVALID_CHORD, "A chord requires pitched heads"))
        }
        _ => None,
    };
    if let Some((code, message)) = missing {
        return Err(Diagnostic::error(code, path, message));
    }
    Ok(())
}

/// The checks between the fields of one record. Explicit fixed defaults have
/// been removed by the field rules: they are accepted wherever the record may
/// stand (core, Section 3.2), so no check here can refuse one.
pub(crate) fn record(
    kind: RecordClass,
    fields: &mut Fields,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    remove_empty_tables(kind, fields);
    if fields.contains_key("of")
        && !fields.contains_key("times")
        && matches!(
            kind,
            Note | Chord
                | Rehearsal
                | Harmony
                | FiguredBass
                | Dynamic
                | TextDirection
                | Tempo
                | Hairpin
                | OmissionRange
                | OmissionHeads
                | LyricLine
        )
    {
        let code = match kind {
            Note | Chord => INVALID_NOTE_REPEAT_OWNER,
            LyricLine => INVALID_LYRIC_TIMES,
            Hairpin => INVALID_HAIRPIN_TIMES,
            OmissionRange | OmissionHeads => INVALID_CHOICE,
            _ => INVALID_DIRECTION_PASSES,
        };
        return Err(Diagnostic::error(
            code,
            &child(path, "of"),
            "An explicit repeat owner requires times",
        ));
    }
    crate::semantic::marks::check(fields, kind, path, ctx)?;
    match kind {
        Repeat => {
            let measures = fields["measures"].as_array().expect("checked range");
            ctx.repeats.insert(std::array::from_fn(|i| {
                measures[i].as_str().expect("checked name").into()
            }));
        }
        Jump => jump_text(fields, path, ctx)?,
        OssiaStyle
            if string(fields, "side").and_then(|side| side.parse().ok())
                == Some(crate::schema::OssiaSide::SameStaff)
                && ["print_clef", "print_key", "barline_link"]
                    .iter()
                    .any(|field| fields.contains_key(*field)) =>
        {
            return Err(Diagnostic::error(
                INVALID_OSSIA_TARGET,
                path,
                "A same-staff ossia uses the host's signatures and barlines",
            ));
        }
        Dynamic | Tempo => crate::semantic::directions::inscription(kind, fields, path, ctx)?,
        Clef => {
            if string(fields, "name").and_then(|clef| clef.parse().ok())
                == Some(crate::schema::ClefKind::Percussion)
                && fields.contains_key("octave")
            {
                return Err(Diagnostic::error(
                    INVALID_CONTEXT,
                    &child(path, "octave"),
                    "Percussion clef cannot carry an octave displacement",
                ));
            }
        }
        FiguredBass
            if !fields["figures"]
                .as_array()
                .is_some_and(|figures| (1..=64).contains(&figures.len())) =>
        {
            return Err(Diagnostic::error(
                INVALID_FIGURED_BASS,
                path,
                "Expected 1 to 64 figures",
            ));
        }
        Figure => crate::semantic::directions::figure(fields, path, ctx)?,
        Chord | GraceChord | GraceNote | Note
            if string(fields, "type").and_then(|kind| kind.parse().ok())
                == Some(crate::schema::WrittenValue::Measure)
                && string(fields, "note").map(crate::NoteKind::of)
                    != Some(crate::NoteKind::Rest) =>
        {
            let pointer = if fields.contains_key("chord") {
                child(&child(path, "chord"), 0)
            } else {
                child(path, "type")
            };
            return Err(Diagnostic::error(
                INVALID_REST_NOTATION,
                &pointer,
                "Only a measured rest has a measure value",
            ));
        }
        _ => {}
    }
    if matches!(
        kind,
        Rehearsal | Harmony | FiguredBass | Dynamic | TextDirection | Tempo
    ) && string(fields, "at") == Some("0")
    {
        fields.shift_remove("at");
        ctx.notice("zero_position_offset", &child(path, "at"));
    }
    Ok(())
}

fn remove_empty_tables(kind: RecordClass, fields: &mut Fields) {
    let keys: &[&str] = match kind {
        Document => &["metadata", "appearance", "lyrics"],
        Music => &["routes", "spans"],
        Measure => &["context", "voices", "directions"],
        Appearance => &["global"],
        GlobalStyle | PartStyle => &["harmony_style"],
        _ => &[],
    };
    for key in keys {
        if fields
            .get(*key)
            .and_then(Value::as_object)
            .is_some_and(Map::is_empty)
        {
            // A container made empty by its child notices contributes no second notice.
            fields.shift_remove(*key);
        }
    }
}

pub(crate) fn idless(row: &Value) -> Vec<u8> {
    fn without_ids(row: &Value) -> Value {
        match row {
            Value::Object(fields) => Value::Object(
                fields
                    .iter()
                    .filter(|(key, _)| *key != "id")
                    .map(|(key, value)| (key.clone(), without_ids(value)))
                    .collect(),
            ),
            Value::Array(rows) => Value::Array(rows.iter().map(without_ids).collect()),
            scalar => scalar.clone(),
        }
    }
    serde_json::to_vec(&without_ids(row)).expect("JSON values serialize")
}

pub(crate) fn singleton_chord(
    fields: &mut Fields,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<bool> {
    let Some(heads) = fields.get("chord").and_then(Value::as_array) else {
        return Ok(false);
    };
    if heads.len() != 1 {
        return Ok(false);
    }
    let mut head = heads[0].as_object().cloned().ok_or_else(|| {
        crate::decode::invalid(&child(&child(path, "chord"), 0), "Expected a chord head")
    })?;
    let head_path = child(&child(path, "chord"), 0);
    use crate::{decode::Wire, schema};
    crate::decode::validate_keys(fields, schema::Chord::FIELDS, path)?;
    crate::decode::validate_keys(&head, schema::Head::FIELDS, &head_path)?;
    required_content(Head, &head, &head_path)?;
    let mut normalized = Fields::new();
    for key in [
        "id",
        "staff",
        "note",
        "type",
        "dots",
        "times",
        "of",
        "cue",
        "marks",
        "fingering",
        "graces",
        "tail_graces",
    ] {
        let value = match key {
            "marks" if fields.contains_key(key) && head.contains_key(key) => {
                let left = fields
                    .shift_remove(key)
                    .and_then(|list| list.as_array().cloned());
                let right = head
                    .shift_remove(key)
                    .and_then(|list| list.as_array().cloned());
                let combined = left.zip(right).map(|(mut left, right)| {
                    for i in 0..right.len() {
                        ctx.original_fields.moved(
                            &child(&child(path, key), left.len() + i),
                            &child(&child(&head_path, key), i),
                        );
                    }
                    left.extend(right);
                    Value::Array(left)
                });
                Some(combined.ok_or_else(|| {
                    crate::decode::invalid(&child(path, key), "Expected marks arrays")
                })?)
            }
            _ => {
                if let Some(value) = head.shift_remove(key) {
                    ctx.original_fields
                        .moved(&child(path, key), &child(&head_path, key));
                    Some(value)
                } else {
                    fields.shift_remove(key)
                }
            }
        };
        if let Some(value) = value {
            normalized.insert(key.into(), value);
        }
    }
    fields.shift_remove("chord");
    normalized.extend(std::mem::take(fields));
    let event = std::mem::replace(&mut ctx.event, string(&normalized, "id").map(str::to_owned));
    ctx.notice("singleton_list", path);
    ctx.event = event;
    *fields = normalized;
    Ok(true)
}

fn jump_text(fields: &mut Fields, path: &str, ctx: &mut Context<'_>) -> Result<()> {
    let default = match fields.get("to").and_then(Value::as_str) {
        Some("start") => Some("D.C."),
        Some("end") => Some("Fine"),
        _ => None,
    };
    let text = string(fields, "text");
    if text.is_none() && (default.is_none() || fields.contains_key("optional")) {
        return Err(Diagnostic::error(
            INVALID_ROUTE,
            &child(path, "text"),
            "This jump requires explicit printed text",
        ));
    }
    let text = text.map(|text| PrintedText::parse(text).expect("checked text"));
    if default.is_none() && text.as_ref().is_some_and(PrintedText::has_auto) {
        return Err(Diagnostic::error(
            PRINTED_TEXT_AUTO_UNAVAILABLE,
            &child(path, "text"),
            "This jump has no default inscription",
        ));
    }
    if text.is_some_and(|text| text.is_auto()) && fields.get("optional") != Some(&Value::Bool(true))
    {
        fields.shift_remove("text");
        ctx.notice("equivalent_spelling", &child(path, "text"));
    }
    Ok(())
}
