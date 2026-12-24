use crate::codes::*;
use crate::decode::Context;
use crate::order::RecordClass::{self, *};
use crate::path::Path;
use crate::schema::MarkKind;
use crate::{message, Fault};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub(crate) fn check(
    fields: &mut Map<String, Value>,
    owner: RecordClass,
    path: &Path,
    ctx: &mut Context<'_>,
) {
    use crate::NoteKind::{self, Pitched};
    let note = NoteKind::of(
        fields
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    if fields.contains_key("fingering") && note != Pitched {
        let message = format!(
            "{} cannot have a fingering. Only a pitched note has one.",
            noun(note)
        );
        ctx.report(Fault::new(
            INVALID_FINGERING,
            path.field("fingering"),
            message,
        ));
    }
    let Some(marks) = fields.get_mut("marks").and_then(Value::as_array_mut) else {
        return;
    };
    let path = path.field("marks");
    let mut seen = BTreeMap::new();
    for (i, mark) in marks.iter().enumerate() {
        let tag = name(mark);
        let written = message::quote(tag.as_str());
        let at = &path.entry(i);
        if let Some(&first) = seen.get(&tag) {
            let message = format!("The mark {written} is in this list twice.");
            let error = Fault::new(INVALID_MARK, at, message);
            ctx.report(error.with_related(path.entry(first), "first written here"));
            continue;
        }
        seen.insert(tag, i);
        let per_head = tag.per_head();
        if owner == Head && !per_head {
            let message = format!(
                "The mark {written} belongs to the whole chord. Write it in the \"marks\" of the \
                 chord and not of a head."
            );
            ctx.report(Fault::new(INVALID_MARK, at, message));
        } else if matches!(owner, Chord | GraceChord) && per_head {
            let message = format!(
                "The mark {written} belongs to one head of a chord. Write it in the \"marks\" of \
                 that head and not of the chord."
            );
            ctx.report(Fault::new(INVALID_MARK, at, message));
        } else if let Some(code) = refused(owner, note, tag) {
            let owner_noun = if owner == Barline {
                "A barline"
            } else {
                noun(note)
            };
            let allowed = MarkKind::WORDS.iter().copied().filter(|word| {
                word.parse()
                    .is_ok_and(|other| refused(owner, note, other).is_none())
            });
            let allowed: Vec<_> = allowed.map(message::quote).collect();
            let allowed = if allowed.len() <= 4 {
                format!(" Allowed: {}.", message::join(allowed, "and"))
            } else {
                String::new()
            };
            let message = format!("{owner_noun} cannot have the mark {written}.{allowed}");
            ctx.report(Fault::new(code, at, message));
        }
    }
    let rank = |mark: &Value| name(mark).rank();
    if !marks.iter().map(rank).is_sorted() {
        ctx.notice(
            "record_order",
            &path,
            format_args!("The canonical form writes these marks in another order."),
        );
        let mut order: Vec<_> = (0..marks.len()).collect();
        order.sort_by_cached_key(|&index| rank(&marks[index]));
        ctx.original_fields.reorder(&path, &order);
        let mut original = std::mem::take(marks);
        marks.extend(order.into_iter().map(|index| original[index].take()));
    }
}

fn noun(note: crate::NoteKind) -> &'static str {
    match note {
        crate::NoteKind::Pitched => "A pitched note",
        crate::NoteKind::Rest => "A rest",
        crate::NoteKind::Unpitched => "An unpitched note",
    }
}

/// The code that refuses a mark on this kind of record.
fn refused(owner: RecordClass, note: crate::NoteKind, tag: MarkKind) -> Option<&'static str> {
    use crate::NoteKind::{Rest, Unpitched};
    let per_head = tag.per_head();
    match (owner, note, tag) {
        (Barline, _, MarkKind::Fermata)
        | (_, Rest, MarkKind::Fermata | MarkKind::BreathMark | MarkKind::Caesura) => None,
        (Barline, _, _) => Some(INVALID_MARK_TARGET),
        (_, Rest | Unpitched, MarkKind::LetRing) => Some(INVALID_LET_RING_TARGET),
        (_, Rest | Unpitched, MarkKind::String) => Some(INVALID_TECHNICAL_MARK_TARGET),
        (_, Rest, _) if per_head && tag.is_ornament() => Some(INVALID_ORNAMENT_TARGET),
        (_, Rest, _) if per_head => Some(INVALID_TECHNICAL_MARK_TARGET),
        (_, Rest, _) => Some(INVALID_NOTATION_ARTICULATION),
        _ => None,
    }
}

fn name(mark: &Value) -> MarkKind {
    mark.as_str()
        .or_else(|| mark.as_object()?.keys().next().map(String::as_str))
        .and_then(|name| name.parse().ok())
        .expect("validated mark")
}
