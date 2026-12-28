//! Structural checks that compare item positions with written staff state.
use super::{local, WrittenPosition, ZERO};
use crate::codes::*;
use crate::decode::Context;
use crate::index::ItemIndex;
use crate::schema::Music;
use crate::{input::child, message, Fault, RecordKind};
use std::collections::{BTreeMap, BTreeSet};

type Changes = BTreeMap<usize, BTreeMap<WrittenPosition, bool>>;

fn effective(rows: &Changes, owner: usize, at: WrittenPosition) -> Option<bool> {
    rows.get(&owner)?
        .range(..=at)
        .next_back()
        .map(|(_, value)| *value)
}

pub(super) fn check(music: &Music, ctx: &mut Context<'_>) {
    let mut clefs = Changes::new();
    let rows = &music.measures;
    let mut staves = BTreeMap::new();
    // The staves without the five lines that a clef for pitches needs.
    let mut other_lines = BTreeSet::new();
    for (part, row) in music.parts.iter().enumerate() {
        for (ordinal, staff) in row.staves.iter().enumerate() {
            if let Some(name) = staff.id.as_deref() {
                let pointer = child(&child(&child("/music/parts", part), "staves"), ordinal);
                staves.insert(ctx.index.rank(name), (ordinal, pointer));
                if staff.lines.is_some_and(|lines| lines != 5) {
                    other_lines.insert(name);
                }
            }
        }
        for staff in row.ossia.iter().flatten().flat_map(|ossia| &ossia.staves) {
            if other_lines.contains(staff.host.as_str()) {
                other_lines.extend(staff.id.as_deref());
            }
        }
    }
    for (measure, row) in rows.iter().enumerate() {
        let Some(context) = &row.context else {
            continue;
        };
        for (i, clef) in context.clef.iter().flatten().enumerate() {
            let at = ctx
                .index
                .local_position(measure, clef.at.as_deref(), ZERO)
                .expect("checked context cut");
            let staff = ctx.index.rank(&clef.staff);
            let at = local::clef_position(at, clef.at.as_deref(), clef.after_graces);
            let percussion = clef.name == crate::schema::ClefKind::Percussion;
            if !percussion && other_lines.contains(clef.staff.as_str()) {
                ctx.report(Fault::new(
                    INVALID_CONTEXT,
                    format!("/music/measures/{measure}/context/clef/{i}"),
                    "A clef for pitches needs a staff of five lines, and this one has another number.",
                ));
            }
            clefs.entry(staff).or_default().insert(at, percussion);
        }
        for (i, key) in context.key.iter().flatten().enumerate() {
            let Some(name) = key.scope.as_deref() else {
                continue;
            };
            let staff = ctx.index.rank(name);
            let at = ctx
                .index
                .local_position(measure, key.at.as_deref(), ZERO)
                .expect("checked context cut");
            if effective(&clefs, staff, at) == Some(true) {
                let path = if measure == 0 && at.offset == crate::Rational::ZERO {
                    staves.get(&staff).map(|(_, path)| path.clone())
                } else {
                    None
                }
                .unwrap_or_else(|| {
                    child(
                        &child(&child(&child("/music/measures", measure), "context"), "key"),
                        i,
                    )
                });
                let message = format!(
                    "Staff {} has a percussion clef at this place and cannot have a key signature.",
                    message::quote(name)
                );
                let key = format!("/music/measures/{measure}/context/key/{i}");
                let mut error = Fault::new(PERCUSSION_HAS_KEY, &path, message);
                if key != path {
                    error = error.with_related(key, "the key signature");
                }
                ctx.report(error);
            }
        }
    }
    let mut seen = BTreeSet::new();
    for measure in &ctx.index.measures {
        for voice in &measure.voices {
            let mut members = BTreeMap::<usize, Vec<&ItemIndex>>::new();
            for item in &voice.items {
                if item.grace.is_none() && !item.heads.is_empty() {
                    for &parent in &item.tuplets {
                        members.entry(parent).or_default().push(item);
                    }
                }
            }
            // The clefs of a tuplet with this error are part of it.
            let mut faulty = BTreeSet::new();
            for (&tuplet, items) in &members {
                if let Some(message) = tuplet_scope(items, &staves) {
                    let path = &voice.items[tuplet].pointer;
                    let error = Fault::new(UNSUPPORTED_TUPLET_SCOPE, path, message);
                    ctx.diagnostics.push(error);
                    faulty.insert(tuplet);
                }
            }
            for item in &voice.items {
                for head in &item.heads {
                    let at = head.position;
                    let staff = at.staff.unwrap();
                    let unpitched = head.pitch.is_none();
                    if head.kind == RecordKind::Rest
                        || item.tuplets.iter().any(|tuplet| faulty.contains(tuplet))
                    {
                        continue;
                    }
                    if let Some(percussion) = effective(&clefs, staff, at) {
                        if percussion != unpitched && seen.insert((staff, unpitched)) {
                            let code = if unpitched {
                                INVALID_UNPITCHED_STAFF
                            } else {
                                INVALID_PERCUSSION_STAFF
                            };
                            let path = staves
                                .get(&staff)
                                .map_or_else(|| item.pointer.as_str(), |(_, path)| path);
                            let message = if unpitched {
                                "This staff has an unpitched note under a clef for pitches. It needs \
                                 the clef \"percussion\" there."
                            } else {
                                "This staff has a pitched note under a percussion clef. It needs a \
                                 clef for pitches there."
                            };
                            let error = Fault::new(code, path, message);
                            ctx.diagnostics
                                .push(error.with_related(&head.pointer, "the first such note"));
                        }
                    }
                }
            }
        }
    }
}

/// Why the format does not support a tuplet on several staves.
fn tuplet_scope(
    items: &[&ItemIndex],
    declarations: &BTreeMap<usize, (usize, String)>,
) -> Option<&'static str> {
    let staves: BTreeSet<_> = items
        .iter()
        .flat_map(|item| &item.heads)
        .map(|head| head.position.staff.unwrap())
        .collect();
    if staves.len() < 2 {
        return None;
    }
    let ordinals: Vec<_> = staves
        .iter()
        .filter_map(|staff| declarations.get(staff).map(|row| row.0))
        .collect();
    if staves.len() != 2 || !matches!(ordinals.as_slice(), [left, right] if *right == *left + 1) {
        return Some(
            "This tuplet has notes on several staves. They must be two staves next to each other \
             that are no ossia.",
        );
    }
    for item in items {
        let first = item.heads[0].position.staff.unwrap();
        if item
            .heads
            .iter()
            .any(|head| head.position.staff != Some(first))
        {
            return Some(
                "This tuplet has notes on two staves. Each chord in it must be on one staff.",
            );
        }
    }
    None
}
