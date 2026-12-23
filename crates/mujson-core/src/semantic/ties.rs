use super::{lyrics, spans::Tremolos, Head, VisitClock};
use crate::budget::Findings;
use crate::codes::*;
use crate::decode::Result;
use crate::index::{time, HeadId};
use crate::input::child;
use crate::routes::{HeadVisit, RouteCut, TieGap, TiePredecessors};
use crate::{Diagnostic, Index, Rational, Reading, ReadingView, RecordKind, RouteModel};

use std::collections::{BTreeMap, BTreeSet};

type Key = (usize, i32);
type Attack = (Rational, i64);
pub(super) type Edges = BTreeMap<HeadVisit, Vec<HeadVisit>>;

struct Tie<'a> {
    from: Head<'a>,
    to: Head<'a>,
    from_name: &'a str,
    pointer: String,
    cue: bool,
    key: Key,
    conditioned: bool,
}

fn physical_key(head: Head<'_>) -> Option<Key> {
    Some((head.head.position.part?, head.head.pitch?.midi()))
}

struct Sound {
    instance: HeadVisit,
    voice: usize,
    first: Attack,
    last: Attack,
    end: Rational,
}

#[derive(Default)]
struct Attacks {
    instances: BTreeMap<HeadId, Vec<Sound>>,
    keys: BTreeMap<Key, Vec<(Attack, HeadVisit)>>,
    coverage: BTreeMap<usize, Vec<(Rational, Rational)>>,
    rests: BTreeMap<usize, Vec<Attack>>,
}

impl Attacks {
    fn new(
        index: &Index,
        reading: &ReadingView<'_>,
        clock: &VisitClock,
        tremolos: &Tremolos,
        endpoints: &BTreeSet<HeadId>,
    ) -> Result<Self> {
        let mut attacks = Self::default();
        let mut charge = 0usize;
        for (i, visit) in reading.route.visits.iter().enumerate() {
            let occurrence = i + 1;
            for voice in &index.measures()[visit.measure].voices {
                let voice_id = index.rank(&voice.name);
                for item in &voice.items {
                    for head in &item.heads {
                        let head = Head { voice, item, head };
                        if head.head.cue || !head.selected(reading, occurrence) {
                            continue;
                        }
                        let start = clock.at(occurrence, item.onset)?;
                        let release = clock.at(occurrence, item.end.min(visit.to))?;
                        let first = (start, head.head.grace_order);
                        if head.head.kind == RecordKind::Rest {
                            attacks.rests.entry(voice_id).or_default().push(first);
                        }
                        let Some(key) = physical_key(head) else {
                            continue;
                        };
                        let instance = (occurrence, head.head.id);
                        let group = attacks.keys.entry(key).or_default();
                        let mut first = first;
                        let mut last = first;
                        let mut end = release;
                        if let Some(pattern) = tremolos.get(&item.pointer) {
                            let host_offset = if pattern.member == 0 {
                                start
                            } else {
                                time(start.checked_sub(item.duration), &item.pointer)?
                            };
                            for stroke in
                                (pattern.member..pattern.count).step_by(pattern.stride as usize)
                            {
                                let offset = time(
                                    pattern
                                        .step
                                        .checked_mul(Rational::new(i64::from(stroke), 1).unwrap()),
                                    &item.pointer,
                                )?;
                                let at = time(host_offset.checked_add(offset), &item.pointer)?;
                                last = (at, 0);
                                end = time(at.checked_add(pattern.step), &item.pointer)?;
                                let initial = stroke == pattern.member;
                                if initial {
                                    first = last;
                                }
                                group.push((last, instance));
                                attacks
                                    .coverage
                                    .entry(voice_id)
                                    .or_default()
                                    .push((at, end));
                                charge += 1;
                            }
                        } else {
                            group.push((first, instance));
                            attacks
                                .coverage
                                .entry(voice_id)
                                .or_default()
                                .push((start, release));
                            charge += 1;
                        }
                        if charge > 4_194_304 {
                            return Err(Diagnostic::error(
                                RESOURCE_LIMIT,
                                "/music/spans/tie",
                                "Tie attacks exceed the reading budget",
                            ));
                        }
                        if endpoints.contains(&instance.1) {
                            attacks
                                .instances
                                .entry(instance.1)
                                .or_default()
                                .push(Sound {
                                    instance,
                                    voice: voice_id,
                                    first,
                                    last,
                                    end,
                                });
                        }
                    }
                }
            }
        }
        for group in attacks.keys.values_mut() {
            group.sort_unstable();
        }
        for group in attacks.rests.values_mut() {
            group.sort_unstable();
        }
        for group in attacks.instances.values_mut() {
            group.sort_by_key(|head| head.first);
        }
        for intervals in attacks.coverage.values_mut() {
            intervals.sort_unstable();
            let mut merged: Vec<(Rational, Rational)> = Vec::new();
            for interval in std::mem::take(intervals) {
                if let Some(last) = merged.last_mut().filter(|last| last.1 >= interval.0) {
                    last.1 = last.1.max(interval.1);
                } else {
                    merged.push(interval);
                }
            }
            *intervals = merged;
        }
        Ok(attacks)
    }

    // One key-hold law for measured and grace heads. The attack of a
    // second end that is tied is not a new strike. A later onset cannot bridge a rest or gap.
    fn connects(
        &self,
        route: &Reading,
        key: Key,
        a: &Sound,
        b: &Sound,
        incoming: &BTreeSet<(Attack, HeadVisit)>,
    ) -> bool {
        if a.last >= b.first {
            return false;
        }
        if a.end > b.first.0 {
            return true;
        }
        let release = if a.end == a.last.0 {
            a.last
        } else {
            (a.end, i64::MIN)
        };
        let group = &self.keys[&key];
        let first = group.partition_point(|(at, _)| *at < release);
        if group[first..]
            .iter()
            .take_while(|(at, _)| *at < b.first)
            .any(|(at, instance)| {
                !(*instance == a.instance && *at == a.last) && !incoming.contains(&(*at, *instance))
            })
        {
            return false;
        }
        if let Some(rests) = self.rests.get(&a.voice) {
            let first = rests.partition_point(|at| *at < release);
            if rests.get(first).is_some_and(|at| *at < b.first) {
                return false;
            }
        }
        if a.end == b.first.0 {
            return true;
        }
        // Other notes bridge a gap only within one stretch of the reading, so
        // across a route transition a tie joins at the shared boundary.
        if route.stretch(a.instance.0) != route.stretch(b.instance.0) {
            return false;
        }
        self.coverage.get(&a.voice).is_some_and(|intervals| {
            let i = intervals.partition_point(|&(_, end)| end <= a.end);
            intervals
                .get(i)
                .is_some_and(|&(start, end)| start <= a.end && end >= b.first.0)
        })
    }
}

pub(super) struct TieReadingResult {
    pub notices: Vec<(String, usize, String)>,
    pub connections: Vec<TiePredecessors>,
    pub gaps: Vec<TieGap>,
}

// Bound retained copies even when multiple choices reuse the same Visit list.
const MAX_RETAINED_CONNECTIONS: usize = 262_144;

fn retain_reading(
    edges: &Edges,
    cue_edges: &Edges,
    remaining_edges: &mut usize,
) -> Result<TiePredecessors> {
    let mut incoming = TiePredecessors::new();
    for (&from, ends) in edges.iter().chain(cue_edges) {
        for &to in ends {
            *remaining_edges = remaining_edges.checked_sub(1).ok_or_else(|| {
                Diagnostic::error(
                    RESOURCE_LIMIT,
                    "/music/spans/tie",
                    "Retained tie connections exceed the reading budget",
                )
            })?;
            incoming.entry(to).or_default().push(from);
        }
    }
    Ok(incoming)
}

pub(super) fn validate_readings(
    document: &crate::Document,
    routes: &RouteModel,
    tremolos: &Tremolos,
    lyrics: &[lyrics::Line<'_>],
    index: &Index,
    out: &mut Findings<Diagnostic>,
) -> Result<TieReadingResult> {
    let conditional = routes.has_alternate_content();
    let conditioned = |head: Head<'_>| {
        routes.has_item_passes(head.host())
            || routes
                .ossias()
                .voice_choice(&head.voice.name, head.cut(), index)
                .is_some()
    };
    let mut ties = Vec::new();
    let mut endpoints = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut diagnostics = Findings::default();
    for (i, row) in document
        .music
        .spans
        .iter()
        .flat_map(|spans| spans.tie.iter().flatten())
        .enumerate()
    {
        let pointer = child("/music/spans/tie", i);
        let from_name = row.from.as_str();
        let to_name = row.to.as_str();
        let from = Head::named(index, from_name).expect("checked tie head");
        let to = Head::named(index, to_name).expect("checked tie head");
        let cue = from.head.cue && to.head.cue;
        let key = physical_key(from).unwrap();
        if !seen.insert((from_name, to_name)) {
            // Written twice: refused with the doubles of every other table.
            continue;
        }
        if from.head.id == to.head.id {
            diagnostics.push(Diagnostic::error(
                INVALID_TIE,
                &pointer,
                "A tie joins two different heads",
            ));
            continue;
        }
        let compatible = physical_key(to) == Some(key) && from.head.cue == to.head.cue;
        if !compatible {
            diagnostics.push(printed_error(&pointer));
            if !cue {
                diagnostics.push(sound_error(&pointer, conditional));
            }
            continue;
        }
        endpoints.extend([from.head.id, to.head.id]);
        ties.push(Tie {
            from,
            to,
            from_name,
            pointer,
            cue,
            key,
            conditioned: conditioned(from) || conditioned(to),
        });
    }
    let mut reading_edges = Vec::new();
    let mut remaining_edges = MAX_RETAINED_CONNECTIONS;
    let mut gaps = Vec::new();
    let mut realized = vec![false; ties.len()];
    let mut printed = vec![false; ties.len()];
    let mut performed = BTreeSet::new();
    let mut fragments = lyrics::Fragments::new();
    if !ties.is_empty() || !lyrics.is_empty() {
        for reading in routes.views(index) {
            let clock = VisitClock::new(reading.route)?;
            let sound = if ties.iter().any(|tie| !tie.cue) {
                Attacks::new(index, &reading, &clock, tremolos, &endpoints)?
            } else {
                Attacks::default()
            };
            let mut edges = Edges::new();
            let mut cue_edges = Edges::new();
            let mut predecessors = BTreeSet::new();
            let mut candidates = Vec::new();
            for (i, tie) in ties.iter().enumerate() {
                let from = tie.from;
                let to = tie.to;
                let end = RouteCut {
                    measure: from.cut().measure,
                    offset: from.item.end,
                };
                let adjacent = (from.cut(), from.head.grace_order)
                    < (to.cut(), to.head.grace_order)
                    && end.joined(index) == to.cut().joined(index);
                printed[i] |= adjacent;
                if tie.cue {
                    for head in [from, to] {
                        let mut visits = reading.route.occurrences_to(head.cut().measure);
                        if visits.any(|(i, _)| head.selected(&reading, i)) {
                            performed.insert(head.head.id);
                        }
                    }
                    for (a, b) in cue_connections(tie, &reading, &clock)? {
                        realized[i] = true;
                        cue_edges.entry(a).or_default().push(b);
                    }
                    continue;
                }
                let left = sound
                    .instances
                    .get(&from.head.id)
                    .map_or(&[][..], Vec::as_slice);
                let right = sound
                    .instances
                    .get(&to.head.id)
                    .map_or(&[][..], Vec::as_slice);
                if !left.is_empty() {
                    performed.insert(from.head.id);
                }
                if !right.is_empty() {
                    performed.insert(to.head.id);
                }
                candidates.extend(right.iter().map(|b| (b.first, i, left, b)));
            }
            candidates.sort_by_key(|&(at, i, _, _)| (at, i));
            let mut connections = BTreeMap::<_, (usize, bool)>::new();
            for (_, i, left, b) in candidates {
                let tie = &ties[i];
                let prior = left.partition_point(|a| a.first < b.first);
                let found = left[..prior]
                    .iter()
                    .rev()
                    .find(|a| sound.connects(reading.route, tie.key, a, b, &predecessors));
                if let Some(a) = found {
                    if !realized[i] && a.end != b.first.0 {
                        gaps.push(TieGap {
                            from: tie.from.head.id,
                            to: tie.to.head.id,
                            release: a.end,
                            continuation: b.first.0,
                        });
                    }
                    realized[i] = true;
                    printed[i] = true;
                    predecessors.insert((b.first, b.instance));
                    edges.entry(a.instance).or_default().push(b.instance);
                    for (incoming, instance) in [(false, a.instance), (true, b.instance)] {
                        let count = connections.entry((instance, incoming)).or_default();
                        count.0 += 1;
                        count.1 |= tie.conditioned;
                    }
                }
            }
            for ((instance, _), (count, conditioned)) in connections {
                if count > 1 && conditioned {
                    diagnostics.push(Diagnostic::error(
                        TIE_TIMES_AMBIGUOUS,
                        &Head::indexed(index, instance.1).head.pointer,
                        format!("Competing tie endpoints on visit {}", instance.0),
                    ));
                }
            }
            if conditional {
                reading_edges.push(retain_reading(&edges, &cue_edges, &mut remaining_edges)?);
            }
            lyrics::check_reading(
                routes,
                index,
                &reading,
                &clock,
                lyrics,
                &mut fragments,
                &mut diagnostics,
            )?;
        }
    }
    let mut notices = Findings::default();
    for (i, tie) in ties.iter().enumerate() {
        let decoration = tie.from.head.position.staff == tie.to.head.position.staff
            && routes.ossias().voice_is_decoration(&tie.from.voice.name);
        let unrealized_pass = [tie.from, tie.to]
            .into_iter()
            .any(|head| routes.has_item_passes(head.host()) && !performed.contains(&head.head.id));
        if !printed[i] && !realized[i] && !unrealized_pass {
            diagnostics.push(printed_error(&tie.pointer));
        }
        if !realized[i] && !tie.cue && !decoration {
            if unrealized_pass {
                notices.push((
                    tie.pointer.clone(),
                    tie.from.cut().measure,
                    tie.from_name.to_owned(),
                ));
            } else {
                diagnostics.push(sound_error(&tie.pointer, conditional));
            }
        }
    }
    out.append(diagnostics);
    Ok(TieReadingResult {
        notices: notices.finish()?,
        connections: reading_edges,
        gaps,
    })
}

fn printed_error(path: &str) -> Diagnostic {
    Diagnostic::error(INVALID_PRINTED_TIE, path,
        "Printed ties require same-key pitched heads connected at a written boundary or along a route")
}

fn sound_error(path: &str, conditional: bool) -> Diagnostic {
    Diagnostic::error(
        if conditional {
            TIE_TIMES_NO_CONNECTION
        } else {
            INVALID_TIE
        },
        path,
        "The tie never connects its two heads in a reading",
    )
}

fn cue_connections(
    tie: &Tie<'_>,
    reading: &ReadingView<'_>,
    clock: &VisitClock,
) -> Result<Vec<(HeadVisit, HeadVisit)>> {
    let a = tie.from;
    let b = tie.to;
    let mut ends = BTreeSet::new();
    for (i, visit) in reading.route.occurrences_to(a.cut().measure) {
        if a.selected(reading, i) {
            let end = clock.at(i, a.item.end.min(visit.to))?;
            ends.insert((end, i, a.head.grace_order));
        }
    }
    let mut edges = Vec::new();
    for (i, _) in reading.route.occurrences_to(b.cut().measure) {
        if b.selected(reading, i) {
            let start = clock.at(i, b.item.onset)?;
            if let Some(&(_, from, _)) = ends
                .range((start, 0, i64::MIN)..(start, i, b.head.grace_order))
                .next_back()
            {
                edges.push(((from, a.head.id), (i, b.head.id)));
            }
        }
    }
    Ok(edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_connection_budget_accumulates_across_shared_route_readings() {
        let edges = Edges::from([((0, HeadId(0)), vec![(1, HeadId(1))])]);
        let cue_edges = Edges::from([((1, HeadId(0)), vec![(2, HeadId(1))])]);
        let mut budget = 3;
        let first = retain_reading(&edges, &cue_edges, &mut budget).unwrap();
        assert_eq!(first[&(1, HeadId(1))], [(0, HeadId(0))]);
        assert_eq!(first[&(2, HeadId(1))], [(1, HeadId(0))]);
        assert_eq!(budget, 1);
        let error = retain_reading(&edges, &cue_edges, &mut budget).unwrap_err();
        assert_eq!(error.code, RESOURCE_LIMIT);
        assert_eq!(error.pointer, "/music/spans/tie");
    }
}
