//! Record checks and normalization that do not need the written index.
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::path::{Moved, Path};
use crate::printed_text::PrintedText;
use crate::{message, Fault};
use serde_json::{Map, Value};

type Fields = Map<String, Value>;

pub(crate) fn string<'a>(fields: &'a Fields, key: &str) -> Option<&'a str> {
    fields.get(key).and_then(Value::as_str)
}

use crate::schema::RecordClass::{self, *};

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

pub(crate) fn required_content(kind: RecordClass, fields: &Fields, path: &Path) -> Result<()> {
    let note = string(fields, "note").map(crate::NoteKind::of);
    if kind == Head && note == Some(crate::NoteKind::Rest) {
        let message = "A rest cannot be a head of a chord.";
        return Err(Fault::new(INVALID_CHORD, path, message));
    }
    Ok(())
}

/// The checks between the fields of one record. Explicit fixed defaults have
/// been removed by the field rules: they are accepted wherever the record may
/// stand (core, Section 3.2), so no check here can refuse one.
pub(crate) fn record(
    kind: RecordClass,
    fields: &mut Fields,
    path: &Path,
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
        ctx.report(Fault::new(
            code,
            path.field("of"),
            "\"of\" names the repeat whose passes \"times\" counts, and there is no \"times\". \
             Write \"times\", or leave \"of\" out.",
        ));
    }
    crate::semantic::marks::check(fields, kind, path, ctx);
    match kind {
        Repeat => {
            let measures = fields["measures"].as_array().expect("checked range");
            ctx.repeats.insert(std::array::from_fn(|i| {
                measures[i].as_str().expect("checked name").into()
            }));
        }
        Instrument => {
            let position = fields["position"].as_i64().expect("checked position");
            let notehead = string(fields, "notehead").and_then(|shape| shape.parse().ok());
            let instrument = crate::index::InstrumentIndex {
                position: position as i8,
                notehead: notehead.unwrap_or(crate::schema::NoteheadShape::Normal),
            };
            let name = string(fields, "id").expect("checked name").to_owned();
            ctx.index.instruments.insert(name, instrument);
        }
        Jump => jump_text(fields, path, ctx)?,
        Staff if fields.contains_key("lines") && fields.contains_key("tablature") => {
            return Err(Fault::new(
                INVALID_TABLATURE,
                path.field("lines"),
                "A tablature has a line for each string. Leave \"lines\" out.",
            ));
        }
        OssiaStyle
            if string(fields, "side").and_then(|side| side.parse().ok())
                == Some(crate::schema::OssiaSide::SameStaff) =>
        {
            let own = ["print_clef", "print_key", "barline_link"];
            if let Some(field) = own.iter().find(|&&field| fields.contains_key(field)) {
                let message = format!(
                    "An ossia with \"side\": \"same_staff\" is printed on the staff of its host and \
                     cannot have {}.",
                    message::quote(field)
                );
                return Err(Fault::new(INVALID_OSSIA_TARGET, path, message));
            }
        }
        Dynamic | Tempo => crate::semantic::directions::inscription(kind, fields, path, ctx)?,
        Clef => {
            if string(fields, "name").and_then(|clef| clef.parse().ok())
                == Some(crate::schema::ClefKind::Percussion)
                && fields.contains_key("octave")
            {
                return Err(Fault::new(
                    INVALID_CONTEXT,
                    path.field("octave"),
                    "A percussion clef has no pitches and cannot have \"octave\".",
                ));
            }
        }
        FiguredBass => {
            let count = fields["figures"].as_array().map_or(0, Vec::len);
            if !(1..=64).contains(&count) {
                let message = format!(
                    "This figured bass has {}. It must have 1 to 64.",
                    message::count(count, "figure", "figures")
                );
                return Err(Fault::new(INVALID_FIGURED_BASS, path, message));
            }
        }
        Figure => crate::semantic::directions::figure(fields, path, ctx)?,
        Chord | GraceChord | GraceNote | Note
            if string(fields, "type").and_then(|kind| kind.parse().ok())
                == Some(crate::schema::WrittenValue::Measure)
                && string(fields, "note").map(crate::NoteKind::of)
                    != Some(crate::NoteKind::Rest) =>
        {
            let pointer = if fields.contains_key("chord") {
                path.field("chord").entry(0)
            } else {
                path.field("type")
            };
            return Err(Fault::new(
                INVALID_REST_NOTATION,
                &pointer,
                "Only a rest can have the value \"measure\". Write the value of the note, such as \"4\" for a \
                 quarter note.",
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
        ctx.notice(
            "zero_position_offset",
            path.field("at"),
            format_args!("\"at\" is 0, the start of the measure. It can be left out."),
        );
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
    path: &Path,
    ctx: &mut Context<'_>,
) -> Result<Option<Path>> {
    let Some(heads) = fields.get("chord").and_then(Value::as_array) else {
        return Ok(None);
    };
    if heads.len() != 1 {
        return Ok(None);
    }
    let head_path = path.field("chord").entry(0);
    let mut head = heads[0].clone();
    let head = crate::decode::object(&mut head, &head_path)?;
    use crate::{decode::Wire, schema};
    // What is reported here is taken away, so that the note is not refused for it again.
    crate::decode::unknown_fields::<schema::Chord>(fields, path, ctx);
    fields.retain(|key, _| schema::Chord::FIELDS.contains(&key.as_str()));
    crate::decode::unknown_fields::<schema::Head>(head, &head_path, ctx);
    head.retain(|key, _| schema::Head::FIELDS.contains(&key.as_str()));
    required_content(Head, head, &head_path)?;
    for (fields, path) in [(&*fields, path), (&*head, &head_path)] {
        if let Some(marks) = fields.get("marks").filter(|marks| !marks.is_array()) {
            return Err(crate::decode::wrong_type(
                &path.field("marks"),
                marks,
                "a list",
            ));
        }
    }
    let mut normalized = Fields::new();
    let mut moved = Vec::new();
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
        "string",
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
                    moved.push(Moved {
                        field: key,
                        from_entry: Some(left.len()),
                        written: head_path.field(key),
                    });
                    for i in 0..right.len() {
                        ctx.original_fields.moved(
                            &path.field(key).entry(left.len() + i),
                            head_path.field(key).entry(i),
                        );
                    }
                    left.extend(right);
                    Value::Array(left)
                });
                Some(combined.expect("lists of marks"))
            }
            _ => {
                if let Some(value) = head.shift_remove(key) {
                    let written = head_path.field(key);
                    ctx.original_fields.moved(&path.field(key), written.clone());
                    moved.push(Moved {
                        field: key,
                        from_entry: None,
                        written,
                    });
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
    let note = path.with_moved(moved);
    fields.shift_remove("chord");
    normalized.extend(std::mem::take(fields));
    let event = std::mem::replace(&mut ctx.event, string(&normalized, "id").map(str::to_owned));
    ctx.notice(
        "singleton_list",
        path,
        format_args!("This chord has one head. The canonical form writes it as a note."),
    );
    ctx.event = event;
    *fields = normalized;
    Ok(Some(note))
}

fn jump_text(fields: &mut Fields, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
    let default = string(fields, "to").and_then(crate::printed_text::jump_label);
    let text = string(fields, "text");
    if text.is_none() && (default.is_none() || fields.contains_key("optional")) {
        return Err(Fault::new(
            INVALID_ROUTE,
            path.field("text"),
            "\"text\" is missing. Only a jump to the start or the end that is not optional has a \
             default text.",
        ));
    }
    let text = text.map(|text| PrintedText::parse(text).expect("checked text"));
    if default.is_none() && text.as_ref().is_some_and(PrintedText::has_auto) {
        return Err(crate::scalar::no_default_text(
            path.field("text"),
            "a jump to a target has none",
        ));
    }
    if text.is_some_and(|text| text.is_auto()) && fields.get("optional") != Some(&Value::Bool(true))
    {
        fields.shift_remove("text");
        crate::scalar::default_text(path.field("text"), ctx);
    }
    Ok(())
}
