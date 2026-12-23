use super::*;
use crate::Pitch;
use crate::{CutSide, Reading, RouteCut};
use std::cmp::Reverse;

#[derive(Debug)]
pub(super) struct OverlapHead {
    pub(super) start: Rational,
    pub(super) end: Rational,
    pub(super) voice: usize,
    pub(super) pitch: Option<Pitch>,
}

/// The rank of a voice, from 1, and the number of voices ranked with it.
type Rank = (usize, usize);
/// The main heads other than rests by measure and printed staff.
pub(super) type Overlap = BTreeMap<(usize, usize), Vec<OverlapHead>>;
/// The highest written pitch of each voice with heads in an interval.
pub(super) type Tops = BTreeMap<usize, Option<Pitch>>;
pub(super) type GraceHeads = BTreeMap<(usize, usize), Vec<(WrittenPosition, Option<Pitch>)>>;

#[derive(Clone, Copy)]
pub(super) struct Interval {
    pub(super) from: RouteCut,
    pub(super) to: RouteCut,
    pub(super) through_end: bool,
    pub(super) graces: Option<(WrittenPosition, WrittenPosition)>,
}

pub(super) fn tops(
    index: &crate::Index,
    overlap: &Overlap,
    grace_heads: &GraceHeads,
    staff: usize,
    interval: Interval,
) -> Tops {
    let Interval {
        from,
        to,
        through_end,
        graces,
    } = interval;
    let mut voices = Tops::new();
    if from > to {
        return voices;
    }
    for m in from.measure..=to.measure {
        let start = if m == from.measure {
            from.offset
        } else {
            Rational::ZERO
        };
        let end = if m == to.measure {
            to.offset
        } else {
            index.measures()[m].length
        };
        if let Some((first, last)) = graces {
            for &(at, pitch) in grace_heads.get(&(m, staff)).into_iter().flatten() {
                if phase_key(first) <= phase_key(at)
                    && phase_key(at) <= phase_key(last)
                    && (at.voice != first.voice || grace_key(first) <= grace_key(at))
                    && (at.voice != last.voice || grace_key(at) <= grace_key(last))
                {
                    let top = voices.entry(at.voice.unwrap()).or_default();
                    *top = (*top).max(pitch);
                }
            }
        }
        let heads = overlap.get(&(m, staff)).map_or(&[][..], Vec::as_slice);
        let boundary =
            heads.partition_point(|head| head.start < end || head.start == end && through_end);
        for head in &heads[..boundary] {
            if start < head.end {
                let top = voices.entry(head.voice).or_default();
                *top = (*top).max(head.pitch);
            }
        }
    }
    voices
}

/// Whether `voice` ranks above `other`: by its higher top, among equal ones by
/// its earlier declaration. Voices without heads in the interval have no rank.
pub(super) fn outranks(tops: &Tops, voice: usize, other: usize) -> bool {
    let key = |voice| tops.get(&voice).map(|top| (top, Reverse(voice)));
    key(voice)
        .zip(key(other))
        .is_some_and(|(voice, other)| voice > other)
}

fn rank_at(input: &Inputs<'_>, staff: usize, voice: usize, interval: Interval) -> Option<Rank> {
    let notation = input.notation();
    let tops = tops(
        input.index(),
        &notation.overlap,
        &notation.graces,
        staff,
        interval,
    );
    tops.get(&voice)?;
    let above = tops.keys().filter(|&&other| outranks(&tops, other, voice));
    Some((above.count() + 1, tops.len()))
}

fn phase_key(at: WrittenPosition) -> (RouteCut, CutSide) {
    (at.into(), at.side)
}

fn grace_key(at: WrittenPosition) -> ((RouteCut, CutSide), Option<usize>) {
    (phase_key(at), at.grace)
}

pub(super) fn note_overlap(input: &Inputs<'_>, item: &ItemIndex, head: &HeadIndex) -> Option<Rank> {
    let at = head.position;
    if item.grace.is_some() {
        return None;
    }
    rank_at(
        input,
        printed_staff(input, head),
        at.voice?,
        Interval {
            from: at.into(),
            to: RouteCut {
                measure: at.measure,
                offset: item.end,
            },
            through_end: false,
            graces: None,
        },
    )
}

pub(super) fn side(rank: Option<Rank>, stem: Stem) -> Option<Placement> {
    let (rank, count) = rank?;
    if count < 2 {
        None
    } else if rank == 1 {
        Some(Placement::Above)
    } else if rank == count {
        Some(Placement::Below)
    } else {
        stem.side()
    }
}

pub(in crate::derivations) fn voice_rank(input: &Inputs<'_>) -> Values {
    let voices: BTreeMap<_, _> = input
        .index()
        .names()
        .filter(|(_, row)| row.kind == RecordKind::Voice)
        .map(|(name, row)| (row.ordinal, name))
        .collect();
    let mut result = Vec::new();
    for (&(measure, _, staff), ranks) in &input.notation().lanes {
        for (i, voice) in ranks.iter().enumerate() {
            emit(
                &mut result,
                input.address_as(
                    &format!("/music/measures/{measure}"),
                    Some(DerivationSubpart::Voice {
                        staff: input.staff(staff).map(str::to_owned),
                        voice: voices[voice].to_owned(),
                    }),
                ),
                (i + 1, ranks.len()),
            );
        }
    }
    result
}

fn target_ranks(input: &Inputs<'_>, value: impl Fn(Option<Rank>, Stem) -> Value) -> Values {
    let mut result = Vec::new();
    let marks: BTreeSet<_> = super::marks::marks(input)
        .filter_map(|row| row.head.map(|head| head.pointer.as_str()))
        .collect();
    for (_, item, head) in input.heads() {
        if input.rhythm(item).dots() > 0 || marks.contains(head.pointer.as_str()) {
            emit(
                &mut result,
                input.address(&head.pointer),
                value(note_overlap(input, item, head), input.notation().stem(head)),
            );
        }
    }
    for curve in curves(input) {
        if let Some(rank) = curve.rank(input) {
            emit(
                &mut result,
                curve.address(input),
                value(Some(rank), input.notation().stem(curve.first)),
            );
        }
    }
    result
}

pub(in crate::derivations) fn overlap_voice_rank(input: &Inputs<'_>) -> Values {
    target_ranks(input, |rank, _| json!(rank))
}

pub(in crate::derivations) fn voice_side(input: &Inputs<'_>) -> Values {
    target_ranks(input, |rank, stem| {
        json!(side(rank, stem).map(Placement::display_name))
    })
}

pub(in crate::derivations) fn dot_placement(input: &Inputs<'_>) -> Values {
    let mut result = Vec::new();
    for (_, item, head) in input.heads() {
        if head.kind == RecordKind::Rest || input.rhythm(item).dots() == 0 {
            continue;
        }
        let name = input.address(&head.pointer);
        let prediction = input.pitches().heads[head.pointer.as_str()]
            .height
            .map(|height| {
                if height.rem_euclid(2) != 0 {
                    return "same_space";
                }
                if let Some(stem) = input.notation().shared.get(head.pointer.as_str()) {
                    return stem.side().unwrap_or(Placement::Above).as_str();
                }
                side(note_overlap(input, item, head), input.notation().stem(head))
                    .unwrap_or(Placement::Above)
                    .as_str()
            });
        emit(&mut result, name, prediction);
    }
    result
}

struct Curve<'a> {
    pointer: String,
    kind: IndicationKind,
    voice: &'a VoiceIndex,
    item: &'a ItemIndex,
    first: &'a HeadIndex,
    last_item: &'a ItemIndex,
    last: &'a HeadIndex,
    start: WrittenPosition,
    end: WrittenPosition,
}

fn curves<'a, 'score>(
    input: &'a Inputs<'score>,
) -> impl Iterator<Item = Curve<'a>> + use<'a, 'score> {
    input.document.music.spans.iter().flat_map(move |spans| {
        let tie = spans
            .tie
            .iter()
            .flatten()
            .map(|row| (IndicationKind::Tie, row.from.as_str(), row.to.as_str()));
        let slur = spans
            .slur
            .iter()
            .flatten()
            .map(|row| (IndicationKind::Slur, row.from.as_str(), row.to.as_str()));
        let hammer = spans
            .hammer_on
            .iter()
            .flatten()
            .map(|row| (IndicationKind::HammerOn, row.from.as_str(), row.to.as_str()));
        let pull = spans
            .pull_off
            .iter()
            .flatten()
            .map(|row| (IndicationKind::PullOff, row.from.as_str(), row.to.as_str()));
        [
            tie.enumerate().collect::<Vec<_>>(),
            slur.enumerate().collect(),
            hammer.enumerate().collect(),
            pull.enumerate().collect(),
        ]
        .into_iter()
        .flatten()
        .filter_map(move |(i, (kind, from, to))| {
            let start = input.index().note_point(from)?;
            let end = input.index().note_point(to)?;
            let (voice, item, first) =
                named_head(input.index(), from.strip_suffix("@end").unwrap_or(from))?;
            let end_name = to.strip_suffix("@end").unwrap_or(to);
            let (_, last_item, last) = named_head(input.index(), end_name)?;
            Some(Curve {
                pointer: format!("/music/spans/{kind}/{i}"),
                kind,
                voice,
                item,
                first,
                last_item,
                last,
                start,
                end,
            })
        })
    })
}

impl Curve<'_> {
    fn address(&self, input: &Inputs<'_>) -> DerivationAddress {
        input.address(&self.pointer)
    }

    fn rank(&self, input: &Inputs<'_>) -> Option<Rank> {
        let staff = input
            .addressed_style::<DisplayStaff>(&self.pointer)
            .map(|row| row.staff.as_str())
            .map_or_else(
                || printed_staff(input, self.first),
                |staff| input.index().rank(staff),
            );
        let part = input
            .staff(staff)
            .and_then(|name| input.index().name(name))
            .and_then(|entry| entry.pointer.strip_prefix("/music/parts/"))
            .and_then(|path| path.split('/').next()?.parse().ok());
        let mut anchors = [
            Some(self.first),
            (self.kind != IndicationKind::Tie).then_some(self.last),
        ]
        .into_iter()
        .flatten()
        .filter(|head| head.position.part == part);
        let voice = anchors.next()?.position.voice?;
        if anchors.any(|head| head.position.voice != Some(voice)) {
            return None;
        }
        if self.start > self.end {
            return None;
        }
        let from = RouteCut::from(self.start);
        let mut end = RouteCut::from(self.end);
        let mut through_end = self.end.side >= CutSide::Main;
        if self.item.grace.is_none() {
            let first_end = RouteCut {
                measure: from.measure,
                offset: self.item.end,
            };
            if first_end > end {
                end = first_end;
                through_end = false;
            }
        }
        rank_at(
            input,
            staff,
            voice,
            Interval {
                from,
                to: end,
                through_end,
                graces: self
                    .item
                    .grace
                    .zip(self.last_item.grace)
                    .map(|_| (self.start, self.end)),
            },
        )
    }

    fn side(&self, input: &Inputs<'_>) -> Option<Placement> {
        side(self.rank(input), input.notation().stem(self.first))
    }
}

fn stem_or_position(input: &Inputs<'_>, item: &ItemIndex, head: &HeadIndex) -> Stem {
    let stem = input.notation().stem(head);
    if stem != Stem::None {
        return stem;
    }
    extreme_direction(heights(
        item.heads
            .iter()
            .filter_map(|head| input.pitches().heads[head.pointer.as_str()].height),
    ))
}

fn tie_side(input: &Inputs<'_>, item: &ItemIndex, head: &HeadIndex) -> Placement {
    let mut members: Vec<_> = item.heads.iter().collect();
    members.sort_by_key(|head| {
        let pitch = &input.pitches().heads[head.pointer.as_str()];
        Reverse((pitch.height, pitch.written))
    });
    let count = members.len();
    let i = members
        .iter()
        .position(|member| member.pointer == head.pointer)
        .unwrap();
    if count % 2 == 1 && i == count / 2 {
        stem_or_position(input, item, head).opposite()
    } else if i * 2 < count {
        Placement::Above
    } else {
        Placement::Below
    }
}

pub(in crate::derivations) fn tie_placement(input: &Inputs<'_>) -> Values {
    let mut result = Vec::new();
    for curve in curves(input).filter(|curve| curve.kind == IndicationKind::Tie) {
        let side = curve
            .side(input)
            .unwrap_or_else(|| tie_side(input, curve.item, curve.first));
        emit(&mut result, curve.address(input), side);
    }
    for mark in super::marks::marks(input).filter(|mark| mark.kind == MarkKind::LetRing) {
        if let (Some(item), Some(head)) = (mark.item, mark.head) {
            let side = side(note_overlap(input, item, head), input.notation().stem(head))
                .unwrap_or_else(|| tie_side(input, item, head));
            emit(&mut result, mark.address(input, None), side);
        }
    }
    result
}

fn slur_side(input: &Inputs<'_>, curve: &Curve<'_>) -> Placement {
    let stem = stem_or_position(input, curve.item, curve.first);
    if curve.item.grace.is_some() && curve.last_item.grace.is_none() {
        return stem.opposite();
    }
    if stem_or_position(input, curve.last_item, curve.last) != stem {
        return Placement::Above;
    }
    if curve.first.position.voice == curve.last.position.voice && curve.start <= curve.end {
        for m in curve.start.measure..=curve.end.measure {
            let Some(voice) = input.index().measures()[m].voice(&curve.voice.name) else {
                continue;
            };
            for item in &voice.items {
                if item.grace.is_some()
                    && !(curve.item.grace.is_some() && curve.last_item.grace.is_some())
                {
                    continue;
                }
                for head in &item.heads {
                    let at = grace_key(head.position);
                    if head.kind != RecordKind::Rest
                        && grace_key(curve.start) <= at
                        && at <= grace_key(curve.end)
                        && stem_or_position(input, item, head) != stem
                    {
                        return Placement::Above;
                    }
                }
            }
        }
    }
    stem.opposite()
}

pub(in crate::derivations) fn slur_placement(input: &Inputs<'_>) -> Values {
    curves(input)
        .filter(|curve| curve.kind != IndicationKind::Tie)
        .map(|curve| {
            let side = curve
                .side(input)
                .unwrap_or_else(|| slur_side(input, &curve));
            prediction(curve.address(input), json!(side))
        })
        .collect()
}

fn route_path(reading: &Reading, curve: &Curve<'_>) -> Option<bool> {
    let mut found = false;
    for (a, visit) in reading.occurrences_to(curve.start.measure) {
        if !visit.reaches(curve.start.into(), curve.start.side != crate::CutSide::Left) {
            continue;
        }
        for (b, visit) in reading.occurrences_to(curve.end.measure) {
            if b < a
                || b == a && curve.end < curve.start
                || !visit.reaches(curve.end.into(), curve.end.side != crate::CutSide::Left)
            {
                continue;
            }
            let jumped = reading
                .transitions
                .iter()
                .any(|edge| a <= edge.after_visit && edge.after_visit < b);
            if !jumped {
                return Some(false);
            }
            found = true;
        }
    }
    found.then_some(true)
}

pub(in crate::derivations) fn tie_start_visible(input: &Inputs<'_>) -> Values {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    let routes = input.routes;
    for curve in curves(input).filter(|curve| curve.kind == IndicationKind::Tie) {
        groups
            .entry(curve.first.pointer.as_str())
            .or_default()
            .push(curve);
    }
    let mut result = Vec::new();
    for mut ties in groups.into_values() {
        ties.sort_by_key(|curve| curve.end);
        if ties.len() == 1 {
            emit(&mut result, ties[0].address(input), true);
            continue;
        }
        let staves: BTreeSet<_> = ties
            .iter()
            .filter_map(|curve| input.staff(written_staff(curve.last)))
            .collect();
        let eligible = |curve: &Curve<'_>| {
            let Some(staff) = input.staff(written_staff(curve.last)) else {
                return true;
            };
            let host = routes.ossias().playing_staff(staff);
            staff == host || !staves.contains(host)
        };
        let jumps: Vec<_> = ties
            .iter()
            .map(|curve| {
                let mut paths = routes
                    .views(input.index())
                    .filter_map(|view| route_path(view.route, curve));
                paths
                    .next()
                    .is_some_and(|first| first && paths.all(|jump| jump))
            })
            .collect();
        let continuous = ties
            .iter()
            .zip(&jumps)
            .any(|(curve, &jump)| !jump && eligible(curve));
        let mut first = true;
        for (curve, jump) in ties.iter().zip(jumps) {
            let eligible = eligible(curve);
            emit(
                &mut result,
                curve.address(input),
                eligible && (!jump || !continuous && first),
            );
            first &= !eligible;
        }
    }
    result
}
