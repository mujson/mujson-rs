use super::*;
use crate::derivations::notation::{self, has_stem};
use crate::scalar::beam_levels;
use crate::schema::AppearanceRow::*;
use crate::schema::{StemDirection, WrittenValue};
use crate::semantic::Head;
use crate::{ItemKind, RecordKind};

pub(super) fn check(
    styles: &[Row<'_>],
    input: &Inputs<'_>,
    index: &Index,
    notices: &mut crate::budget::Findings<(String, String)>,
    defaults: &mut Vec<(String, DefaultField)>,
) -> Result<()> {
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
    for row in styles {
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
                "A shared stem needs simultaneous stemmed items in different voices on one staff",
            )?;
            row.require(
                [a, b]
                    .iter()
                    .all(|head| !input.notation().beam_prints(head.head)),
                INVALID_SHARED_STEM,
                "items",
                "A shared stem cannot belong to a primary beam",
            )?;
            for head in [a, b] {
                row.require(
                    shared.insert(head.item.pointer.as_str()),
                    INVALID_SHARED_STEM,
                    "items",
                    "An item can share only one stem",
                )?;
            }
            continue;
        }
        let Some(head) = Head::named(index, row.of) else {
            continue;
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
                "A stem, beam or hook row names the lowest head of its item on that staff",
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
                        "This notation does not admit the selected stem direction",
                    ));
                }
                let unit = (head.item.pointer.as_str(), head.head.position.staff);
                if !stems.insert(unit) {
                    return Err(row.error(
                        CONFLICTING_CHORD_APPEARANCE,
                        "",
                        "A written stem has more than one choice",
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
                    "A beam choice needs a short onset with enough written flags",
                )?;
                if let Some(choice) = choice {
                    let key = (head.item.pointer.as_str(), row.style.table(), level);
                    row.require(
                        *beam_choices.entry(key).or_insert(choice) == choice,
                        CONFLICTING_CHORD_APPEARANCE,
                        field("depth", "side"),
                        "Chord beam choices disagree",
                    )?;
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
                                    "A partial beam needs a level that no neighbour shares and a beam to the neighbour on its side",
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
                "A cross-staff beam style requires the first onset of a cross-staff primary beam",
            )?,
            DotStyle(_) => missing = item.dots() == 0,
            TupletStyle(style) => {
                let key = (row.of, style.depth as usize);
                let tuplet = tuplets.get(&key).ok_or_else(|| {
                    row.error(
                        REF,
                        "depth",
                        "A tuplet appearance must name the first retained item of its layer",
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
            return Err(row.error(
                INVALID_SHARED_STEM,
                "of",
                "A shared stem already owns this item's stem address",
            ));
        }
    }
    if styles.iter().any(|row| {
        matches!(
            row.style,
            BeamStyle(_) | HookStyle(_) | SharedStemStyle(_) | CrossStaffBeamStyle(_)
        )
    }) {
        input.notation().check_beams().map_err(|error| {
            // A join that is too deep is written in the row of its head.
            let row = styles.iter().find(|row| {
                matches!(row.style, BeamStyle(style) if style.depth.is_some())
                    && error.code == INVALID_NOTATION_BEAM
                    && Head::named(index, row.of).is_some_and(|h| h.head.pointer == error.pointer)
            });
            let pointer = row.map(|row| child(&row.at, "depth"));
            Diagnostic {
                pointer: pointer.unwrap_or_else(|| error.pointer.clone()),
                ..error
            }
        })?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BeamChoice {
    Depth(u32),
    Side(crate::schema::HookSide),
}

fn is_representative(head: Head<'_>) -> bool {
    head.item.kind != ItemKind::Chord || head.item.representative == head.head.position.head
}
