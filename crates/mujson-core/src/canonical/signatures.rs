//! Structural checks that compare item positions with written staff state.
use super::{local, WrittenPosition, ZERO};
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::index::ItemIndex;
use crate::schema::Music;
use crate::{input::child, Diagnostic, RecordKind};
use std::collections::{BTreeMap, BTreeSet};

type Changes = BTreeMap<usize, BTreeMap<WrittenPosition, bool>>;

fn effective(rows: &Changes, owner: usize, at: WrittenPosition) -> Option<bool> {
    rows.get(&owner)?
        .range(..=at)
        .next_back()
        .map(|(_, value)| *value)
}

pub(super) fn check(music: &Music, ctx: &mut Context<'_>) -> Result<()> {
    let mut clefs = Changes::new();
    let mut transposes = Changes::new();
    let rows = &music.measures;
    let mut staves = BTreeMap::new();
    for (part, row) in music.parts.iter().enumerate() {
        for (ordinal, staff) in row.staves.iter().enumerate() {
            if let Some(name) = staff.id.as_deref() {
                let pointer = child(&child(&child("/music/parts", part), "staves"), ordinal);
                staves.insert(ctx.index.rank(name), (ordinal, pointer));
            }
        }
    }
    for (measure, row) in rows.iter().enumerate() {
        let Some(context) = &row.context else {
            continue;
        };
        for clef in context.clef.iter().flatten() {
            let at = ctx
                .index
                .local_position(measure, clef.at.as_deref(), ZERO)
                .expect("checked context cut");
            let staff = ctx.index.rank(&clef.staff);
            let at = local::clef_position(at, clef.at.as_deref(), clef.after_graces);
            clefs
                .entry(staff)
                .or_default()
                .insert(at, clef.name == crate::schema::ClefKind::Percussion);
        }
        for transpose in context.transpose.iter().flatten() {
            let at = ctx
                .index
                .local_position(measure, transpose.at.as_deref(), ZERO)
                .expect("checked context cut");
            let part = ctx.index.name(&transpose.part).unwrap().part.unwrap();
            transposes
                .entry(part)
                .or_default()
                .insert(at, transpose.transpose != "+P1");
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
                return Err(Diagnostic::error(
                    PERCUSSION_HAS_KEY,
                    &path,
                    "A percussion clef cannot carry a staff key signature",
                ));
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
                for head in &item.heads {
                    let at = head.position;
                    let staff = at.staff.unwrap();
                    let unpitched = head.kind == RecordKind::Unpitched;
                    if unpitched && effective(&transposes, at.part.unwrap(), at) == Some(true) {
                        ctx.diagnostics.push(Diagnostic::error(
                            UNPITCHED_HAS_TRANSPOSE,
                            item.pointer.as_str(),
                            "Unpitched notes cannot use part transposition",
                        ));
                    }
                    if head.kind == RecordKind::Rest {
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
                            ctx.diagnostics.push(Diagnostic::error(
                                code,
                                path,
                                "The clef and rhythmic head require the same pitch kind",
                            ));
                        }
                    }
                }
            }
            for (&tuplet, items) in &members {
                tuplet_scope(&voice.items[tuplet].pointer, items, &clefs, &staves)?;
            }
        }
    }
    Ok(())
}

fn tuplet_scope(
    path: &str,
    items: &[&ItemIndex],
    clefs: &Changes,
    declarations: &BTreeMap<usize, (usize, String)>,
) -> Result<()> {
    let staves: BTreeSet<_> = items
        .iter()
        .flat_map(|item| &item.heads)
        .map(|head| head.position.staff.unwrap())
        .collect();
    if staves.len() < 2 {
        return Ok(());
    }
    let invalid = |message| Diagnostic::error(UNSUPPORTED_TUPLET_SCOPE, path, message);
    let ordinals: Vec<_> = staves
        .iter()
        .filter_map(|staff| declarations.get(staff).map(|row| row.0))
        .collect();
    if staves.len() != 2 || !matches!(ordinals.as_slice(), [left, right] if *right == *left + 1) {
        return Err(invalid(
            "Cross-staff tuplets require two adjacent main staves",
        ));
    }
    for item in items {
        let first = item.heads[0].position.staff.unwrap();
        if item.heads.iter().any(|head| {
            let at = head.position;
            at.staff != Some(first)
                || head.kind == RecordKind::Unpitched
                || effective(clefs, first, at) != Some(false)
        }) {
            return Err(invalid(
                "Cross-staff tuplets require complete note or rest onsets on pitched staves",
            ));
        }
    }
    Ok(())
}
