use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::order::RecordClass::{self, *};
use crate::schema::MarkKind;
use crate::Diagnostic;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub(crate) fn check(
    fields: &mut Map<String, Value>,
    owner: RecordClass,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    use crate::NoteKind::{self, Pitched, Rest, Unpitched};
    let note = NoteKind::of(
        fields
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    if fields.contains_key("fingering") && note != Pitched {
        return Err(Diagnostic::error(
            INVALID_FINGERING,
            &child(path, "fingering"),
            "Fingering requires a pitched head",
        ));
    }
    let Some(marks) = fields.get_mut("marks").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    let path = child(path, "marks");
    let mut seen = BTreeSet::new();
    for (i, mark) in marks.iter().enumerate() {
        let tag = name(mark);
        let at = &child(&path, i);
        if !seen.insert(tag) {
            return Err(Diagnostic::error(INVALID_MARK, at, "Repeated mark kind"));
        }
        let per_head = tag.per_head();
        if owner == Head && !per_head || matches!(owner, Chord | GraceChord) && per_head {
            return Err(Diagnostic::error(
                INVALID_MARK,
                at,
                "Mark must be attached at its declared chord or head level",
            ));
        }
        let invalid = match (owner, note, tag) {
            (Barline, _, MarkKind::Fermata)
            | (_, Rest, MarkKind::Fermata | MarkKind::BreathMark | MarkKind::Caesura) => None,
            (Barline, _, _) => Some(INVALID_MARK_TARGET),
            (_, Rest | Unpitched, MarkKind::LetRing) => Some(INVALID_LET_RING_TARGET),
            (_, Rest | Unpitched, MarkKind::String) => Some(INVALID_TECHNICAL_MARK_TARGET),
            (_, Rest, _) if per_head && tag.is_ornament() => Some(INVALID_ORNAMENT_TARGET),
            (_, Rest, _) if per_head => Some(INVALID_TECHNICAL_MARK_TARGET),
            (_, Rest, _) => Some(INVALID_NOTATION_ARTICULATION),
            _ => None,
        };
        if let Some(code) = invalid {
            return Err(Diagnostic::error(
                code,
                at,
                "Mark does not apply to this target",
            ));
        }
    }
    let rank = |mark: &Value| name(mark).rank();
    if !marks.iter().map(rank).is_sorted() {
        ctx.notice("record_order", &path);
        let mut order: Vec<_> = (0..marks.len()).collect();
        order.sort_by_cached_key(|&index| rank(&marks[index]));
        ctx.original_fields.reorder(&path, &order);
        let mut original = std::mem::take(marks);
        marks.extend(order.into_iter().map(|index| original[index].take()));
    }
    Ok(())
}

fn name(mark: &Value) -> MarkKind {
    mark.as_str()
        .or_else(|| mark.as_object()?.keys().next().map(String::as_str))
        .and_then(|name| name.parse().ok())
        .expect("validated mark")
}
