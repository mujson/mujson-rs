use super::*;
use crate::derivations::notation::{self, has_stem};
use crate::path::Place;
use crate::scalar::beam_levels;
use crate::schema::AppearanceRow::*;
use crate::schema::{StemDirection, WrittenValue};
use crate::semantic::Head;
use crate::{message, ItemKind, RecordKind};

pub(super) fn check(
    styles: &[Row<'_>],
    input: &Inputs<'_>,
    index: &Index,
    notices: &mut crate::budget::Findings<(String, String)>,
    defaults: &mut Vec<(String, DefaultField)>,
    errors: &mut Vec<Fault>,
) {
    let mut stems = BTreeSet::new();
    let mut shared = BTreeSet::new();
    let mut beam_choices = BTreeMap::new();
    let tuplets: BTreeMap<_, _> = if styles.iter().any(|row| matches!(row.style, TupletStyle(_))) {
        notation::tuplets(input)
            .filter_map(|tuplet| Some(((input.id_at(&tuplet.head.pointer)?, tuplet.depth), tuplet)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let before = errors.len();
    let mut check = |row: &Row<'_>| -> Result<()> {
        if let SharedStemStyle(style) = row.style {
            let [a, b] = style
                .items
                .each_ref()
                .map(|name| Head::named(index, name).unwrap());
            let staff = notation::printed_staff(input, a.head);
            let eligible = |head: Head<'_>| {
                head.item.grace.is_none()
                    && head.head.kind != RecordKind::Rest
                    && is_representative(head)
                    && input.rhythm(head.item).written_type().is_some_and(has_stem)
                    && head
                        .item
                        .heads
                        .iter()
                        .all(|head| notation::printed_staff(input, head) == staff)
            };
            let first = a.head.position;
            let second = b.head.position;
            row.require(
                eligible(a)
                    && eligible(b)
                    && a.voice.name != b.voice.name
                    && first.measure == second.measure
                    && first.offset == second.offset,
                INVALID_SHARED_STEM,
                "items",
                "These two items cannot share a stem. They must begin at the same time, in two voices and on one staff, and both need a stem.",
            )?;
            row.require(
                [a, b]
                    .iter()
                    .all(|head| !input.notation().beam_prints(head.head)),
                INVALID_SHARED_STEM,
                "items",
                "One of these items is under a beam. Only items without a beam can share a stem.",
            )?;
            for head in [a, b] {
                row.require(
                    shared.insert(head.item.pointer.as_str()),
                    INVALID_SHARED_STEM,
                    "items",
                    "One of these items already shares its stem. It can do so with one other item.",
                )?;
            }
            return Ok(());
        }
        let Some(head) = Head::named(index, row.of) else {
            return Ok(());
        };
        let item = input.rhythm(head.item);
        let kind = item.written_type().expect("checked rhythmic head");
        let levels = if kind == WrittenValue::Measure {
            0
        } else {
            beam_levels(kind)
        };
        let rest = head.head.kind == RecordKind::Rest;
        if matches!(row.style, StemStyle(_) | BeamStyle(_) | HookStyle(_)) {
            row.require(
                notation::is_portion_carrier(head.item, head.head),
                REF,
                "of",
                "A row for a stem, beam or hook must name the lowest note of the chord on its staff.",
            )?;
        }
        let mut missing = false;
        match row.style {
            StemStyle(style) => {
                let dir = style.direction;
                if (matches!(dir, Some(StemDirection::Up | StemDirection::Down))
                    && (rest || !has_stem(kind)))
                    || dir == Some(StemDirection::None) && head.item.grace.is_some()
                {
                    return Err(row.error(
                        UNSUPPORTED_NOTATION_AUTO_SCOPE,
                        "direction",
                        if head.item.grace.is_some() && dir == Some(StemDirection::None) {
                            "The stem of a grace note cannot be left out."
                        } else {
                            "This item has no stem, so it has no direction \"up\" or \"down\"."
                        },
                    ));
                }
                let unit = (head.item.pointer.as_str(), head.head.position.staff);
                if !stems.insert(unit) {
                    return Err(row.error(
                        CONFLICTING_CHORD_APPEARANCE,
                        "",
                        "Another row already describes the stem of this chord.",
                    ));
                }
                missing = if dir == Some(StemDirection::None)
                    && style.size.is_none()
                    && style.color.is_none()
                {
                    rest || !has_stem(kind)
                } else {
                    !input.notation().stem_prints(head.head)
                };
            }
            BeamStyle(_) | HookStyle(_) => {
                let (choice, level) = match row.style {
                    BeamStyle(style) => (style.depth.map(BeamChoice::Depth), 0),
                    HookStyle(style) => (style.side.map(BeamChoice::Side), style.level),
                    _ => unreachable!(),
                };
                if choice == Some(BeamChoice::Depth(0))
                    && head.item.grace.is_some()
                    && head.head.position.grace == Some(0)
                {
                    let i = row.at.rsplit('/').next().unwrap().parse().unwrap();
                    defaults.push((row.at.clone(), DefaultField::BeamDepth(i)));
                }
                let admitted = match row.style {
                    HookStyle(_) => level <= levels,
                    BeamStyle(style) => style.depth.is_none_or(|depth| {
                        rest && kind != WrittenValue::Measure
                            || head.item.grace.is_some() && depth == 0
                            || levels > 0 && depth <= levels
                    }),
                    _ => unreachable!(),
                };
                let field = |beam, hook| match row.style {
                    BeamStyle(_) => beam,
                    _ => hook,
                };
                row.require(
                    admitted,
                    UNSUPPORTED_NOTATION_BEAM_SCOPE,
                    field("depth", "level"),
                    format!(
                        "The value {} has {}, and this row asks for more.",
                        message::quote(kind.as_str()),
                        message::count(levels as usize, "beam", "beams")
                    ),
                )?;
                if let Some(choice) = choice {
                    let key = (head.item.pointer.as_str(), row.style.table(), level);
                    let (other, at) = beam_choices.entry(key).or_insert((choice, row.at.clone()));
                    if *other != choice {
                        let error = row.error(
                            CONFLICTING_CHORD_APPEARANCE,
                            field("depth", "side"),
                            "Another row for the same chord says something else here.",
                        );
                        return Err(error.with_related(&*at, "the other row"));
                    }
                }
                match row.style {
                    BeamStyle(style) => {
                        missing = !input.notation().beam_prints(head.head) && style.depth.is_none()
                    }
                    HookStyle(style) => {
                        if let Some(side) = &style.side {
                            if !input
                                .notation()
                                .permits_hook(&head.head.pointer, level, *side)
                            {
                                return Err(row.error(
                                    INVALID_NOTATION_BEAM,
                                    "side",
                                    "A partial beam can point to this side only if the note there is under the same beam and has no beam at this level.",
                                ));
                            }
                        } else {
                            missing = !input.notation().hook(&head.head.pointer, level);
                        }
                    }
                    _ => unreachable!(),
                }
            }
            CrossStaffBeamStyle(_) => row.require(
                input.notation().cross_staff_beam_starts(head.head),
                REF,
                "of",
                "This row must name the first note of a beam between two staves.",
            )?,
            DotStyle(_) => missing = item.dots() == 0,
            TupletStyle(style) => {
                let key = (row.of, style.depth as usize);
                let tuplet = tuplets.get(&key).ok_or_else(|| {
                    row.error(
                        REF,
                        "depth",
                        "This note is not the first of a tuplet at this depth. The row must name the first note of the tuplet.",
                    )
                })?;
                let text_hidden = style.text.as_deref() == Some("");
                let bracket = style
                    .print_bracket
                    .unwrap_or_else(|| tuplet.default_bracket(input));
                let number_style =
                    style.number.is_some() || style.font.is_some() || style.enclosure.is_some();
                let graphic_style =
                    style.color.is_some() || style.size.is_some() || style.placement.is_some();
                missing = text_hidden && number_style
                    || !bracket && (style.bracket_shape.is_some() || text_hidden && graphic_style);
            }
            _ => {}
        }
        if missing {
            notices.push((row.at.clone(), row.of.to_owned()));
        }
        Ok(())
    };
    errors.extend(styles.iter().filter_map(|row| check(row).err()));
    if errors.len() != before {
        return;
    }
    for (item, _) in stems {
        if shared.contains(item) {
            let row = styles
                .iter()
                .find(|row| {
                    matches!(row.style, StemStyle(_))
                        && Head::named(index, row.of).is_some_and(|head| head.item.pointer == item)
                })
                .unwrap();
            errors.push(row.error(
                INVALID_SHARED_STEM,
                "of",
                "This item shares its stem with another one. Describe the stem in \"shared_stem\".",
            ));
            return;
        }
    }
    if styles.iter().any(|row| {
        matches!(
            row.style,
            BeamStyle(_) | HookStyle(_) | SharedStemStyle(_) | CrossStaffBeamStyle(_)
        )
    }) {
        let faults = input.notation().check_beams().map_err(|mut error| {
            // A join that is too deep is written in the row of its head.
            let row = styles.iter().find(|row| {
                matches!(row.style, BeamStyle(style) if style.depth.is_some())
                    && error.code == INVALID_NOTATION_BEAM
                    && Head::named(index, row.of)
                        .is_some_and(|h| Place::from(&h.head.pointer) == error.place)
            });
            if let Some(row) = row {
                error.place = child(&row.at, "depth").into();
            }
            error
        });
        errors.extend(faults.err());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BeamChoice {
    Depth(u32),
    Side(crate::schema::HookSide),
}

fn is_representative(head: Head<'_>) -> bool {
    head.item.kind != ItemKind::Chord || head.item.representative == head.head.position.head
}
