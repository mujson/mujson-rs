use super::*;
use crate::codes::*;
use crate::schema::MarkKind::{
    self, Fermata, InvertedMordent, InvertedTurn, LetRing, Mordent, OtherArticulation, Trill, Turn,
};
use std::borrow::Cow;

pub(super) struct Mark<'a> {
    pub(super) kind: MarkKind,
    pub(super) item: Option<&'a ItemIndex>,
    pub(super) head: Option<&'a HeadIndex>,
    owner: Cow<'a, str>,
    entry: Option<usize>,
}

impl Mark<'_> {
    pub(super) fn address(&self, input: &Inputs<'_>, side: Option<Placement>) -> DerivationAddress {
        input.address_as(
            &self.owner,
            Some(DerivationSubpart::Mark {
                mark: self.kind,
                entry: self.entry,
                side,
            }),
        )
    }

    fn explicit(&self, input: &Inputs<'_>) -> Option<MarkPin> {
        let owner = input.id_at(&self.owner)?;
        if let Some(entry) = self.entry {
            input
                .named_styles::<OtherArticulationStyle>(owner)
                .find(|(_, row)| row.entry as usize == entry)
                .map(|(i, row)| (OtherArticulationStyle::TABLE, i, row.placement, row.order))
        } else {
            input
                .named_styles::<MarkStyle>(owner)
                .find(|(_, row)| row.mark == self.kind)
                .map(|(i, row)| mark_pin(i, row))
        }
    }

    fn default_side(&self, input: &Inputs<'_>) -> Placement {
        if let Some(side) = self.kind.constant_side() {
            return side;
        }
        let (Some(item), Some(head)) = (self.item, self.head) else {
            return Placement::Above;
        };
        let notation = input.notation();
        if let Some(stem) = notation.shared.get(head.pointer.as_str()) {
            return stem.opposite();
        }
        let stem = notation.stem(head);
        super::curves::side(super::curves::note_overlap(input, item, head), stem).unwrap_or(
            if stem == Stem::None {
                Placement::Above
            } else {
                stem.opposite()
            },
        )
    }

    fn rank(&self) -> usize {
        self.kind.rank()
    }
}

type MarkPin = (&'static str, usize, Option<Placement>, Option<u32>);

fn mark_pin(i: usize, row: &MarkStyle) -> MarkPin {
    (MarkStyle::TABLE, i, row.placement, row.order)
}

fn from_row<'a>(
    marks: &'a [schema::Mark],
    owner: Cow<'a, str>,
    item: Option<&'a ItemIndex>,
    head: Option<&'a HeadIndex>,
) -> impl Iterator<Item = Mark<'a>> {
    marks.iter().flat_map(move |mark| {
        let kind = mark.kind();
        let entries = mark.articulation_entries().unwrap_or(1);
        let owner = owner.clone();
        (0..entries).map(move |i| Mark {
            kind,
            item,
            head,
            owner: owner.clone(),
            entry: (kind == OtherArticulation).then_some(i + 1),
        })
    })
}

pub(super) fn marks<'a, 'score>(
    input: &'a Inputs<'score>,
) -> impl Iterator<Item = Mark<'a>> + use<'a, 'score> {
    // Chord marks of measured and grace chords are attached to the
    // representative head.
    let items = input.items().flat_map(move |(_, item)| {
        let chord = (item.kind == ItemKind::Chord).then(|| {
            let at = item.representative;
            let head = at.and_then(|i| item.heads.get(i)).expect("chord head");
            from_row(
                input.rhythm(item).marks(),
                Cow::Borrowed(&head.pointer),
                Some(item),
                Some(head),
            )
        });
        chord
            .into_iter()
            .flatten()
            .chain(item.heads.iter().flat_map(move |head| {
                from_row(
                    input.head(item, head).marks,
                    Cow::Borrowed(&head.pointer),
                    Some(item),
                    Some(head),
                )
            }))
    });
    let bars = input
        .document
        .music
        .measures
        .iter()
        .enumerate()
        .flat_map(|(m, bar)| {
            bar.barlines
                .iter()
                .flatten()
                .enumerate()
                .flat_map(move |(i, row)| {
                    from_row(
                        row.marks.as_deref().unwrap_or_default(),
                        Cow::Owned(format!("/music/measures/{m}/barlines/{i}")),
                        None,
                        None,
                    )
                })
        });
    items.chain(bars)
}

pub(in crate::derivations) fn trill_side(
    input: &Inputs<'_>,
    cut: crate::RouteCut,
    staff: usize,
) -> Option<Placement> {
    let bar = &input.index().measures()[cut.measure];
    bar.voices
        .iter()
        .flat_map(|voice| &voice.items)
        .filter(|item| {
            item.onset == cut.offset && !matches!(item.grace, Some(GraceAttachment::After(_)))
        })
        .flat_map(|item| {
            let attached = (item.kind == ItemKind::Chord)
                .then(|| {
                    item.representative
                        .map(|i| (item, &item.heads[i], item.pointer.as_str()))
                })
                .flatten();
            attached.into_iter().chain(
                item.heads
                    .iter()
                    .map(move |head| (item, head, head.pointer.as_str())),
            )
        })
        .filter(|(_, head, _)| printed_staff(input, head) == staff)
        .flat_map(|(item, head, pointer)| {
            from_row(
                if pointer == item.pointer && item.kind == ItemKind::Chord {
                    input.rhythm(item).marks()
                } else {
                    input.head(item, head).marks
                },
                Cow::Borrowed(&head.pointer),
                Some(item),
                Some(head),
            )
        })
        .filter(|mark| mark.kind == Trill)
        .min_by_key(|mark| mark.head.map(|head| head.position))
        .map(|mark| {
            mark.explicit(input)
                .and_then(|(_, _, placement, _)| placement)
                .unwrap_or_else(|| mark.default_side(input))
        })
}

pub(crate) fn mark_sides<'a>(input: &'a Inputs<'_>) -> BTreeMap<(&'a str, MarkKind), Placement> {
    marks(input)
        .filter_map(|mark| {
            Some((
                (input.id_at(&mark.owner)?, mark.kind),
                mark.default_side(input),
            ))
        })
        .collect()
}

pub(crate) fn mark_placement(input: &Inputs<'_>) -> Values {
    marks(input)
        .filter(|mark| mark.kind != LetRing)
        .map(|mark| prediction(mark.address(input, None), json!(mark.default_side(input))))
        .collect()
}

struct Entry {
    address: DerivationAddress,
    ornament: Option<(String, MarkKind)>,
    position: Option<WrittenPosition>,
    /// By the kind of the mark; fingerings come before the first technical mark, string numbers
    /// after the last.
    rank: (usize, i8),
    pin: Option<usize>,
    style_path: Option<String>,
    side: Placement,
}

fn stack_groups(input: &Inputs<'_>) -> BTreeMap<(String, Placement), Vec<Entry>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for mark in marks(input).filter(|mark| mark.kind != LetRing) {
        let unit = mark
            .item
            .and_then(|item| item.representative.and_then(|i| item.heads.get(i)))
            .map_or(mark.owner.as_ref(), |head| head.pointer.as_str());
        let mut styles = Vec::new();
        if mark.kind == Fermata {
            styles.extend(
                input
                    .named_styles::<MarkStyle>(input.id_at(&mark.owner).unwrap_or_default())
                    .filter(|(_, row)| row.mark == Fermata)
                    .map(|(i, row)| mark_pin(i, row)),
            );
        }
        if styles.is_empty() {
            styles.extend(mark.explicit(input));
        }
        if styles.is_empty() {
            styles.push(("", 0, None, None));
        }
        for (table, position, placement, order) in styles {
            let side = placement.unwrap_or_else(|| mark.default_side(input));
            let pin = order.map(|rank| rank as usize);
            let style_path = pin.map(|_| format!("/appearance/{table}/{position}/order"));
            groups
                .entry((unit.to_owned(), side))
                .or_default()
                .push(Entry {
                    address: mark.address(input, Some(side)),
                    ornament: ornament_rank(mark.kind)
                        .and_then(|_| Some((input.id_at(&mark.owner)?.to_owned(), mark.kind))),
                    rank: (mark.rank(), 0),
                    position: mark.head.map(|head| head.position),
                    pin,
                    style_path,
                    side,
                });
        }
    }

    for (_, item, head) in input.heads() {
        let name = input.id_at(&head.pointer).unwrap_or_default();
        let unit = item
            .representative
            .map_or(head.pointer.as_str(), |i| item.heads[i].pointer.as_str());
        let entry = |side, subpart, rank| Entry {
            address: input.address_as(&head.pointer, Some(subpart)),
            ornament: None,
            rank,
            pin: None,
            style_path: None,
            position: Some(head.position),
            side,
        };
        let string = input.named_style::<StringStyle>(name);
        let printed = string.and_then(|row| row.print);
        if printed.or(basic::prints_string(input, head)) == Some(true) {
            let side = string.and_then(|row| row.placement);
            let side = side.unwrap_or(Placement::Above);
            let rank = (MarkKind::Harmonic.rank(), 1);
            groups
                .entry((unit.to_owned(), side))
                .or_default()
                .push(entry(side, DerivationSubpart::String, rank));
        }
        let fingers = input.head(item, head).fingering.unwrap_or_default();
        let mut sides = BTreeSet::new();
        for (i, _) in fingers.split_whitespace().enumerate() {
            let style = input
                .named_styles::<FingeringStyle>(name)
                .find(|(_, row)| row.entry as usize == i + 1);
            let side = style
                .and_then(|(_, row)| row.placement)
                .unwrap_or(Placement::Above);
            if sides.insert(side) {
                let rank = (MarkKind::UpBow.rank(), -1);
                groups
                    .entry((unit.to_owned(), side))
                    .or_default()
                    .push(entry(side, DerivationSubpart::Fingering { side }, rank));
            }
        }
    }
    for group in groups.values_mut() {
        group.sort_by_key(|row| (row.rank, row.position));
    }
    groups
}

/// Default relative order of the finite ornament patterns whose source order matters.
pub fn ornament_pattern_rank(kind: &str) -> Option<usize> {
    ornament_rank(kind.parse().ok()?)
}

fn ornament_rank(kind: MarkKind) -> Option<usize> {
    matches!(
        kind,
        Trill | Turn | InvertedTurn | Mordent | InvertedMordent
    )
    .then(|| kind.rank())
}

pub(crate) fn ornament_stack_groups(input: &Inputs<'_>) -> Vec<crate::interop::OrnamentStack> {
    stack_groups(input)
        .into_values()
        .filter(|group| group.len() > 1)
        .map(|group| {
            group
                .into_iter()
                .map(|row| {
                    row.ornament
                        .map(|(owner, kind)| (owner, kind.as_str().into()))
                })
                .collect()
        })
        .collect()
}

pub(in crate::derivations) fn mark_stacks(
    input: &Inputs<'_>,
    faults: &mut Vec<crate::Fault>,
) -> Values {
    let mut result = Vec::new();
    for ((unit, _), group) in stack_groups(input) {
        let pins: Vec<_> = group.iter().map(|row| row.pin).collect();
        let (ranks, invalid) = super::presentation::ranks(&pins);
        for (i, reason) in invalid {
            faults.push(crate::Fault::new(
                INVALID_MARK_ORDER,
                group[i].style_path.as_deref().unwrap(),
                reason,
            ));
        }
        for (row, rank) in group.into_iter().zip(ranks) {
            emit(
                &mut result,
                row.address,
                (input.address(&unit), row.side.display_name(), rank + 1),
            );
        }
    }
    result
}
