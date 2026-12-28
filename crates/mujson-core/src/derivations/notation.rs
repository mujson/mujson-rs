mod beams;
mod beat_groups;
mod curves;
mod marks;

use super::*;
use crate::{GraceAttachment, ItemKind, RecordKind, WrittenPosition};
use std::collections::BTreeSet;

pub(super) use beams::{beam_grouping, beam_hooks};
pub(super) use curves::{
    dot_placement, overlap_voice_rank, slur_placement, tie_placement, tie_start_visible,
    voice_rank, voice_side,
};
pub use marks::ornament_pattern_rank;
pub(crate) use marks::ornament_stack_groups;
pub(crate) use marks::{mark_placement, mark_sides};
pub(super) use marks::{mark_stacks, trill_side};

use schema::StemDirection as Stem;

impl Stem {
    fn side(self) -> Option<Placement> {
        match self {
            Self::Up => Some(Placement::Above),
            Self::Down => Some(Placement::Below),
            Self::None => None,
        }
    }

    fn opposite(self) -> Placement {
        match self {
            Self::Down => Placement::Above,
            _ => Placement::Below,
        }
    }
}

type Heights = Option<(i16, i16)>;
type StaffKey = (usize, usize);
type Activity = BTreeMap<usize, Vec<(Rational, Rational)>>;

fn active(times: &[(Rational, Rational)], start: Rational, end: Rational) -> bool {
    let i = times.partition_point(|&(_, finish)| finish <= start);
    times.get(i).is_some_and(|&(at, _)| at < end)
}

/// The active hosts keep their declaration order. Ossia heights are compared
/// over the ossia, but only the hosts present in this interval take a place.
fn ordered_voices(
    activity: &Activity,
    guests: Option<&BTreeMap<usize, usize>>,
    tops: &BTreeMap<(usize, usize), curves::Tops>,
    staff: usize,
    start: Rational,
    end: Rational,
) -> Vec<usize> {
    let mut voices = Vec::new();
    let mut active_guests = Vec::new();
    for (&voice, times) in activity {
        if !active(times, start, end) {
            continue;
        }
        if let Some(&group) = guests.and_then(|rows| rows.get(&voice)) {
            active_guests.push((voice, group));
        } else {
            voices.push(voice);
        }
    }
    if active_guests.is_empty() {
        return voices;
    }
    let hosts = voices.clone();
    for (guest, ossia) in active_guests {
        let tops = &tops[&(ossia, staff)];
        let above = |host: usize| curves::outranks(tops, guest, host);
        let above_all = tops.contains_key(&guest)
            && hosts
                .iter()
                .all(|&host| !tops.contains_key(&host) || above(host));
        let below = hosts.iter().find(|&&host| above_all || above(host));
        let place = below.and_then(|below| voices.iter().position(|voice| voice == below));
        voices.insert(place.unwrap_or(voices.len()), guest);
    }
    voices
}

/// The extreme rule for heads on a staff (presentation, Section 8.5).
fn extreme_direction(input: &Inputs<'_>, staff: usize, heights: Heights) -> Stem {
    if input.tablatures().own(staff).is_some() {
        return Stem::Up;
    }
    let middle = input.middle(staff);
    let (low, high) = heights.map_or((middle, middle), |(low, high)| (low.into(), high.into()));
    let up = if low == high {
        low < middle
    } else {
        (low - middle).abs() > (high - middle).abs()
    };
    if up {
        Stem::Up
    } else {
        Stem::Down
    }
}

fn heights(pitches: impl Iterator<Item = i16>) -> Heights {
    pitches.fold(None, |bounds, value| {
        Some(bounds.map_or((value, value), |(low, high): (i16, i16)| {
            (low.min(value), high.max(value))
        }))
    })
}

#[derive(Debug)]
pub(crate) struct Notation {
    beams: beams::Beams,
    /// Carrier, printed staff and voices active over the item or primary beam.
    ranks: Vec<(String, usize, Vec<usize>)>,
    dots_below: BTreeSet<String>,
    stems: BTreeMap<String, Stem>,
    defaults: BTreeMap<String, Stem>,
    shared: BTreeMap<String, Stem>,
    shared_rules: Vec<(String, Stem)>,
    overlap: curves::Overlap,
    graces: curves::GraceHeads,
}

pub(crate) fn has_stem(kind: WrittenValue) -> bool {
    !matches!(
        kind,
        WrittenValue::Maxima | WrittenValue::Long | WrittenValue::Breve | WrittenValue::Whole
    )
}

fn written_staff(head: &HeadIndex) -> usize {
    head.position.staff.expect("indexed staff")
}

pub(crate) fn printed_staff(input: &Inputs<'_>, head: &HeadIndex) -> usize {
    let staff = written_staff(head);
    let Some(name) = input.staff(staff) else {
        return staff;
    };
    let ossias = input.routes.ossias();
    let Some(group) = ossias.group_for_staff(name) else {
        return staff;
    };
    let ossia = &ossias.groups()[group];
    if ossia.id.as_deref().is_some_and(|id| {
        input
            .named_styles::<OssiaStyle>(id)
            .any(|(_, row)| row.side == Some(OssiaSide::SameStaff))
    }) {
        input.index().rank(ossias.playing_staff(name))
    } else {
        staff
    }
}

fn written_stem(input: &Inputs<'_>, heads: &[&HeadIndex]) -> Option<Stem> {
    heads
        .iter()
        .find_map(|head| input.addressed_style::<StemStyle>(&head.pointer)?.direction)
}

fn forced_stem(input: &Inputs<'_>, position: WrittenPosition) -> Option<Stem> {
    let part = position.part.and_then(|i| input.part_name(i));
    match input.part_property(part, |row| row.stem_policy, |row| row.stem_policy) {
        Some(StemPolicy::ForceUp) => Some(Stem::Up),
        Some(StemPolicy::ForceDown) => Some(Stem::Down),
        _ => None,
    }
}

/// The carrier of a staff portion of an item: the head with the lowest
/// spelling among its heads on that staff, the first written among equals.
/// It carries the stem, beam and hooks of the portion.
pub(crate) fn portion_carrier<'a>(heads: &[&'a HeadIndex]) -> &'a HeadIndex {
    heads[crate::scalar::representative_head(heads.iter().map(|head| head.level))
        .expect("a staff portion has heads")]
}

/// Whether `head` is the carrier of its staff portion of `item`.
pub(crate) fn is_portion_carrier(item: &ItemIndex, head: &HeadIndex) -> bool {
    staff_heads(item)
        .get(&written_staff(head))
        .is_some_and(|heads| std::ptr::eq(portion_carrier(heads), head))
}

fn staff_heads(item: &ItemIndex) -> BTreeMap<usize, Vec<&HeadIndex>> {
    let mut staves = BTreeMap::<_, Vec<_>>::new();
    for head in &item.heads {
        staves.entry(written_staff(head)).or_default().push(head);
    }
    staves
}

impl Notation {
    pub(super) fn new(input: &Inputs<'_>) -> Self {
        let pitches = input.pitches();
        let height = |head: &HeadIndex| {
            pitches
                .heads
                .get(head.pointer.as_str())
                .and_then(|row| row.height)
        };
        let mut activity = BTreeMap::<StaffKey, Activity>::new();
        let mut overlap = curves::Overlap::new();
        let mut graces = curves::GraceHeads::new();
        // The ossia voices printed on the staff of their host, with their ossia.
        let mut guests = BTreeMap::<StaffKey, BTreeMap<_, _>>::new();
        for (_, item, head) in input.heads() {
            let at = head.position;
            let staff = printed_staff(input, head);
            let level = pitches.heads[head.pointer.as_str()].level;
            if item.grace.is_some() {
                graces
                    .entry((at.measure, staff))
                    .or_default()
                    .push((at, level));
                continue;
            }
            let rank = at.voice.unwrap();
            let lane = (at.part.unwrap(), staff);
            if staff != written_staff(head) {
                let own = input.staff(written_staff(head));
                let ossia = own.and_then(|name| input.routes.ossias().group_for_staff(name));
                guests
                    .entry(lane)
                    .or_default()
                    .insert(rank, ossia.expect("a staff printed on its host"));
            }
            let bar = input.index().measures()[at.measure].start;
            let times = activity.entry(lane).or_default().entry(rank).or_default();
            let start = bar.checked_add(item.onset).expect("checked onset");
            let end = bar.checked_add(item.end).expect("checked end");
            times.push((start, end));
            if head.kind != RecordKind::Rest {
                overlap
                    .entry((at.measure, staff))
                    .or_default()
                    .push(curves::OverlapHead {
                        start: item.onset,
                        end: item.end,
                        voice: rank,
                        level,
                    });
            }
        }
        for times in activity.values_mut().flat_map(|staff| staff.values_mut()) {
            times.sort_unstable();
            times.dedup();
        }
        for heads in overlap.values_mut() {
            heads.sort_by_key(|head| (head.start, head.end));
        }
        // Over the range of its ossia, an ossia voice that outranks every host
        // voice with notes stands before all host voices; otherwise before the
        // first that it outranks, or else after them all.
        let mut tops = BTreeMap::new();
        for (lane, guests) in &guests {
            for &ossia in guests.values() {
                tops.entry((ossia, lane.1)).or_insert_with(|| {
                    let ossia = &input.routes.ossias().groups()[ossia];
                    let range = curves::Interval {
                        from: ossia.from,
                        to: ossia.to,
                        through_end: false,
                        graces: None,
                    };
                    curves::tops(input.index(), &overlap, &graces, lane.1, range)
                });
            }
        }

        let mut shared = BTreeMap::new();
        let mut shared_defaults = BTreeMap::new();
        let mut shared_rules = Vec::new();
        for row in input
            .document
            .appearance
            .iter()
            .flat_map(|appearance| appearance.shared_stem.iter().flatten())
        {
            let names = &row.items;
            let mut members = Vec::new();
            for name in names {
                if let Some((_, item, _)) = named_head(input.index(), name) {
                    members.extend(&item.heads);
                }
            }
            let Some(first) = members.first() else {
                continue;
            };
            let default = forced_stem(input, first.position).unwrap_or_else(|| {
                extreme_direction(
                    input,
                    written_staff(first),
                    heights(members.iter().filter_map(|head| height(head))),
                )
            });
            let stem = row.direction.unwrap_or(default);
            shared.extend(members.iter().map(|head| (head.pointer.clone(), stem)));
            shared_defaults.extend(members.iter().map(|head| (head.pointer.clone(), default)));
            shared_rules.push((names[0].clone(), default));
        }
        let beams = beams::Beams::new(input, &shared);
        let mut voice_ranks = Vec::new();
        let mut dots_below = BTreeSet::new();
        let mut stems = BTreeMap::new();
        let mut defaults = BTreeMap::new();
        for (voice, item) in input.items() {
            let kind = input.rhythm(item).written_type();
            for (staff, heads) in staff_heads(item) {
                let first = heads[0];
                let key = first.pointer.as_str();
                let at = first.position;
                let explicit = written_stem(input, &heads);
                let lane = (
                    at.part.expect("an indexed part"),
                    printed_staff(input, first),
                );
                let main = match item.grace {
                    Some(GraceAttachment::Before(host) | GraceAttachment::After(host)) => {
                        &voice.items[host]
                    }
                    None => item,
                };
                let bar = input.index().measures()[at.measure].start;
                let onset = bar.checked_add(main.onset).expect("checked onset");
                let finish = bar.checked_add(main.end).expect("checked end");
                let (start, end) = beams
                    .components
                    .get(key)
                    .filter(|_| item.grace.is_none())
                    .map_or((onset, finish), |beam| (beam.start, beam.end));
                let own = at.voice.expect("an indexed voice");
                let present = activity.get(&lane).map(|events| {
                    ordered_voices(events, guests.get(&lane), &tops, lane.1, start, end)
                });
                let others = present
                    .as_ref()
                    .is_some_and(|voices| voices.iter().any(|voice| *voice != own));
                // A grace on another staff than its host has no rank there.
                let order = present.filter(|order| order.contains(&own));
                let ranks = order.as_deref();
                let extreme = || {
                    extreme_direction(
                        input,
                        staff,
                        beams
                            .extremes
                            .get(key)
                            .copied()
                            .or_else(|| heights(heads.iter().filter_map(|head| height(head)))),
                    )
                };
                let default = if let Some(&shared) = shared_defaults.get(key) {
                    shared
                } else if first.kind == RecordKind::Rest || !kind.is_some_and(has_stem) {
                    Stem::None
                } else if let Some(force) = forced_stem(input, at) {
                    force
                } else if let Some(up) = beams.cross_stem(key, staff) {
                    if up {
                        Stem::Up
                    } else {
                        Stem::Down
                    }
                } else if let Some(ranks) = ranks.filter(|ranks| ranks.len() > 1) {
                    if at.voice == ranks.first().copied() {
                        Stem::Up
                    } else {
                        Stem::Down
                    }
                } else if ranks.is_some_and(|ranks| ranks.len() == 1)
                    && matches!(item.grace, Some(GraceAttachment::Before(host)) if voice.items[host].heads.iter().any(|head| printed_staff(input,head) == lane.1))
                {
                    Stem::Up
                } else {
                    extreme()
                };
                let actual = shared.get(key).copied().or(explicit).unwrap_or(default);
                let first = ranks.is_some_and(|voices| voices.first() == Some(&own));
                if input.rhythm(item).dots() > 0
                    && others
                    && (actual == Stem::Down || (actual == Stem::None && !first))
                {
                    dots_below.extend(heads.iter().map(|head| head.pointer.clone()));
                }
                if let Some(order) = order {
                    voice_ranks.push((portion_carrier(&heads).pointer.clone(), lane.1, order));
                }
                for head in heads {
                    defaults.insert(head.pointer.clone(), default);
                    stems.insert(head.pointer.clone(), actual);
                }
            }
        }
        Self {
            beams,
            ranks: voice_ranks,
            dots_below,
            stems,
            defaults,
            shared,
            shared_rules,
            overlap,
            graces,
        }
    }

    pub(crate) fn stem_prints(&self, head: &HeadIndex) -> bool {
        self.stem(head) != Stem::None
    }

    pub(crate) fn beam_prints(&self, head: &HeadIndex) -> bool {
        self.beams.components.contains_key(head.pointer.as_str())
    }

    pub(crate) fn cross_staff_beam_starts(&self, head: &HeadIndex) -> bool {
        self.beams.cross_starts(head)
    }

    pub(crate) fn check_beams(&self) -> crate::decode::Result<()> {
        self.beams.diagnostic.clone().map_or(Ok(()), Err)
    }

    pub(crate) fn hook(&self, target: &str, level: u32) -> bool {
        self.beams.has_hook(target, level)
    }

    pub(crate) fn permits_hook(&self, target: &str, level: u32, side: HookSide) -> bool {
        self.beams.permits_hook(target, level, side)
    }

    fn stem(&self, head: &HeadIndex) -> Stem {
        self.stems
            .get(head.pointer.as_str())
            .copied()
            .unwrap_or(Stem::None)
    }
}

fn named_head<'a>(
    index: &'a Index,
    name: &str,
) -> Option<(&'a VoiceIndex, &'a ItemIndex, &'a HeadIndex)> {
    let at = index.written_position(name)?;
    let voice = index.measures()[at.measure]
        .voices
        .iter()
        .find(|voice| Some(index.rank(&voice.name)) == at.voice)?;
    let item = voice.items.get(at.item?)?;
    Some((voice, item, item.heads.get(at.head?)?))
}

pub(super) fn stem_direction(input: &Inputs<'_>) -> Values {
    let mut result = Vec::new();
    for (_, item) in input.items() {
        if input
            .rhythm(item)
            .written_type()
            .is_none_or(|kind| !has_stem(kind))
        {
            continue;
        }
        for heads in staff_heads(item).into_values() {
            let head = portion_carrier(&heads);
            if head.kind != RecordKind::Rest {
                emit(
                    &mut result,
                    input.address(&head.pointer),
                    input.notation().defaults[head.pointer.as_str()].as_str(),
                );
            }
        }
    }
    result
}

pub(super) fn shared_stem_direction(input: &Inputs<'_>) -> Values {
    input
        .notation()
        .shared_rules
        .iter()
        .map(|(owner, stem)| prediction(input.named_address(owner), json!(stem.as_str())))
        .collect()
}

pub(crate) struct Tuplet<'a> {
    item: &'a ItemIndex,
    pub(crate) head: &'a HeadIndex,
    members: &'a [ItemIndex],
    pub(crate) depth: usize,
}

impl Tuplet<'_> {
    pub(super) fn address(&self, input: &Inputs<'_>) -> DerivationAddress {
        input.address_as(
            &self.item.pointer,
            Some(DerivationSubpart::Tuplet { depth: self.depth }),
        )
    }

    fn items(&self) -> impl Iterator<Item = &ItemIndex> + Clone {
        self.members
            .iter()
            .filter(|item| item.grace.is_none() && item.kind != ItemKind::Tuplet)
    }
}

pub(crate) fn tuplets<'a>(input: &Inputs<'a>) -> impl Iterator<Item = Tuplet<'a>> {
    input.voices().flat_map(|(_, voice)| {
        voice.items.iter().enumerate().filter_map(|(i, item)| {
            if item.kind != ItemKind::Tuplet {
                return None;
            }
            let members = &voice.items[i + 1..];
            let end = members
                .iter()
                .take_while(|item| item.tuplets.contains(&i))
                .count();
            let members = &members[..end];
            let head = members
                .iter()
                .filter(|item| item.grace.is_none())
                .find_map(|item| item.representative.and_then(|at| item.heads.get(at)))?;
            Some(Tuplet {
                item,
                head,
                members,
                depth: item.tuplets.len() + 1,
            })
        })
    })
}

impl Tuplet<'_> {
    pub(crate) fn default_bracket(&self, input: &Inputs<'_>) -> bool {
        let bar = input.index().measures()[self.head.position.measure].start;
        let start = bar.checked_add(self.item.onset).expect("checked onset");
        let end = bar.checked_add(self.item.end).expect("checked end");
        let beams = &input.notation().beams;
        let mut heads = self.items().flat_map(|item| &item.heads);
        !heads
            .next()
            .and_then(|head| beams.components.get(head.pointer.as_str()))
            .is_some_and(|component| {
                component.members == heads.clone().count() + 1
                    && component.start == start
                    && component.end == end
                    && heads
                        .all(|head| beams.components.get(head.pointer.as_str()) == Some(component))
            })
    }
}

pub(super) fn tuplet_bracket(input: &Inputs<'_>) -> Values {
    tuplets(input)
        .map(|tuplet| prediction(tuplet.address(input), json!(tuplet.default_bracket(input))))
        .collect()
}

pub(super) fn tuplet_placement(input: &Inputs<'_>) -> Values {
    tuplets(input)
        .map(|tuplet| {
            let mut stems = tuplet
                .items()
                .flat_map(|item| &item.heads)
                .map(|head| input.notation().stem(head))
                .filter(|&stem| stem != Stem::None);
            let part = &input.document.music.parts[tuplet.head.position.part.unwrap()];
            let below = !super::presentation::single_staff_with_lyrics(input, part)
                && stems.next() == Some(Stem::Down)
                && stems.all(|stem| stem == Stem::Down);
            prediction(
                tuplet.address(input),
                json!(if below {
                    Placement::Below
                } else {
                    Placement::Above
                }),
            )
        })
        .collect()
}

pub(crate) fn shared_head_groups<'a>(
    input: &'a Inputs<'_>,
) -> impl Iterator<Item = (&'a str, Vec<&'a str>)> {
    let mut result = Vec::new();
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (_, item, head) in input.heads() {
        if item.grace.is_some() || head.kind == RecordKind::Rest {
            continue;
        }
        let level = input.pitches().heads[head.pointer.as_str()].level;
        let kind = input.rhythm(item).written_type().unwrap();
        let style = input.addressed_style::<NoteheadStyle>(&head.pointer);
        let event = input.addressed_style::<EventStyle>(&head.pointer);
        let size = style
            .and_then(|row| row.size)
            .or_else(|| event.and_then(|row| row.size))
            .unwrap_or(if head.cue {
                NotationSize::Cue
            } else {
                NotationSize::Full
            });
        let shape = style
            .and_then(|row| row.shape)
            .unwrap_or_else(|| basic::notehead(input, input.head(item, head).note));
        let staff = written_staff(head);
        let tablature = input.tablatures().own(staff);
        let fret = tablature.and_then(|tablature| tablature.fret(head));
        let notehead = tablature.is_none().then(|| {
            let family = match kind {
                WrittenValue::Whole
                | WrittenValue::Breve
                | WrittenValue::Long
                | WrittenValue::Maxima => kind.as_str(),
                _ => "ordinary",
            };
            let filled = style
                .and_then(|row| row.filled)
                .unwrap_or_else(|| basic::filled(kind));
            // Heads share by the glyph they print: an explicit default glyph
            // prints the same as no override.
            let printed = style
                .and_then(|row| row.smufl.as_deref())
                .or_else(|| crate::appearance::notehead_glyph(kind, shape, filled));
            (family, filled, printed)
        });
        let look = (shape.as_str(), size.as_str(), notehead, fret);
        let at = head.position;
        groups
            .entry((at.measure, at.offset, staff, level, look))
            .or_default()
            .push((at, head.pointer.as_str()));
    }
    for mut group in groups.into_values() {
        group.sort_unstable_by_key(|(at, _)| *at);
        let voices: BTreeSet<_> = group.iter().map(|(at, _)| at.voice).collect();
        let joined: Vec<_> = if voices.len() > 1 {
            group.iter().map(|(_, pointer)| *pointer).collect()
        } else {
            Vec::new()
        };
        for (_, name) in group {
            result.push((name, joined.clone()));
        }
    }
    result.into_iter()
}

pub(crate) fn shared_notehead(input: &Inputs<'_>) -> Values {
    shared_head_groups(input)
        .map(|(pointer, group)| {
            let group: Vec<_> = group
                .into_iter()
                .map(|pointer| input.address(pointer))
                .collect();
            prediction(input.address(pointer), json!(group))
        })
        .collect()
}
