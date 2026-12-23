use super::*;
use crate::{index::HeadId, routes::HeadVisit};
use std::collections::BTreeSet;

type Slots = BTreeMap<i16, Option<i32>>;
type Region = (usize, usize, Rational, [i32; 7]);
type Bucket = (Rational, CutSide);

struct Fact<'a> {
    voice: &'a VoiceIndex,
    item: &'a ItemIndex,
    head: &'a HeadIndex,
    display: Pitch,
    cue: bool,
    region: Region,
}

impl Fact<'_> {
    fn key_alter(&self) -> i32 {
        self.region.3[self.display.step()]
    }

    fn matches(&self, front: &Fact<'_>) -> bool {
        front.head.position.part == self.head.position.part
            && front.head.pitch == self.head.pitch
            && front.display == self.display
    }
}

fn facts<'a>(input: &Inputs<'a>) -> Vec<Fact<'a>> {
    let mut bars = BTreeMap::<_, Vec<_>>::new();
    for (m, bar) in input.document.music.measures.iter().enumerate() {
        for row in bar.barlines.iter().flatten() {
            let Some(offset) = row.at.as_deref().and_then(|at| at.parse::<Rational>().ok()) else {
                continue;
            };
            if offset <= Rational::ZERO || offset >= input.index().measures()[m].length {
                continue;
            }
            bars.entry(m)
                .or_default()
                .push((offset, row.scope.as_deref()));
        }
    }
    input
        .heads()
        .filter_map(|(voice, item, head)| {
            let pitch = &input.pitches().heads[head.pointer.as_str()];
            let display = pitch.displayed?;
            let at = head.position;
            let staff = at.staff?;
            let part = at.part.and_then(|part| input.part_name(part));
            let staff_name = input.staff(staff);
            let boundary = bars
                .get(&at.measure)
                .into_iter()
                .flatten()
                .filter(|&&(cut, scope)| {
                    (scope.is_none() || scope == part || scope == staff_name)
                        && (cut < at.offset || cut == at.offset && at.side != CutSide::Left)
                })
                .map(|&(cut, _)| cut)
                .max()
                .unwrap_or(Rational::ZERO);
            let mut key = [0; 7];
            for pitch in pitch.context.key.iter().flatten() {
                if let Some((step, alter)) = crate::scalar::pitch_class(pitch) {
                    key[step] = alter;
                }
            }
            let epoch = input.routes.ossias().key_epoch(
                staff_name.unwrap_or_default(),
                cut_only(at),
                input.index(),
            );
            let boundary = boundary.max(epoch);
            Some(Fact {
                voice,
                item,
                head,
                display,
                cue: head.cue,
                region: (at.measure, staff, boundary, key),
            })
        })
        .collect()
}

fn merge(slot: &mut Option<i32>, alter: Option<i32>) {
    if *slot != alter {
        *slot = None;
    }
}

fn bucket<'a>(
    heads: &[(HeadVisit, &Fact<'a>)],
    state: &mut Slots,
    mut inherit: impl FnMut(HeadVisit, &Fact<'a>) -> (bool, bool),
    required: &mut BTreeMap<HeadId, bool>,
) -> Slots {
    let mut alterations = Slots::new();
    let mut updates = Slots::new();
    let mut printed = BTreeSet::new();
    for (_, fact) in heads.iter().filter(|(_, fact)| !fact.cue) {
        let pitch = fact.display;
        alterations
            .entry(pitch.diatonic)
            .and_modify(|slot| merge(slot, Some(pitch.alter)))
            .or_insert(Some(pitch.alter));
    }
    for (instance, fact) in heads {
        let (inherited, same_region) = inherit(*instance, fact);
        let pitch = fact.display;
        let prior = state
            .get(&pitch.diatonic)
            .copied()
            .unwrap_or(Some(fact.key_alter()));
        let conflict = alterations.get(&pitch.diatonic) == Some(&None);
        let needs = (conflict || !inherited && prior != Some(pitch.alter)) && printed.insert(pitch);
        required
            .entry(instance.1)
            .and_modify(|old| *old |= needs)
            .or_insert(needs);
        if !fact.cue && (!inherited || same_region) {
            updates
                .entry(pitch.diatonic)
                .and_modify(|slot| merge(slot, Some(pitch.alter)))
                .or_insert(Some(pitch.alter));
        }
    }
    state.extend(updates.iter().map(|(&slot, &alter)| (slot, alter)));
    updates
}

fn walk<'a>(
    heads: &[(HeadVisit, &Fact<'a>)],
    mut inherit: impl FnMut(HeadVisit, &Fact<'a>) -> (bool, bool),
    required: &mut BTreeMap<HeadId, bool>,
) {
    type Groups<'a, 'b> = BTreeMap<(Region, Bucket), Vec<(HeadVisit, &'b Fact<'a>)>>;
    let mut groups = Groups::new();
    for &(instance, fact) in heads {
        let at = fact.head.position;
        groups
            .entry((fact.region, (at.offset, at.side)))
            .or_default()
            .push((instance, fact));
    }
    let mut states = BTreeMap::<_, Slots>::new();
    for ((region, (_, side)), mut heads) in groups {
        heads.sort_unstable_by_key(|(_, fact)| {
            (
                fact.head.position.voice,
                fact.head.grace_order,
                fact.head.position.head,
            )
        });
        let state = states.entry(region).or_default();
        if side == CutSide::Main {
            bucket(&heads, state, &mut inherit, required);
            continue;
        }
        // Each list reads the same entry state. Within a list the units read
        // sequentially; only each list's final change to a slot is merged.
        let mut changes = Slots::new();
        for list in heads
            .chunk_by(|(_, a), (_, b)| a.voice.name == b.voice.name && a.item.grace == b.item.grace)
        {
            let mut local = state.clone();
            let mut touched = Slots::new();
            for chord in list.chunk_by(|(_, a), (_, b)| a.item.pointer == b.item.pointer) {
                touched.extend(bucket(chord, &mut local, &mut inherit, required));
            }
            for (slot, alter) in touched {
                changes
                    .entry(slot)
                    .and_modify(|prior| merge(prior, alter))
                    .or_insert(alter);
            }
        }
        state.extend(changes);
    }
}

fn inherit(
    fact: &Fact<'_>,
    fronts: impl Iterator<Item = HeadId>,
    by_id: &BTreeMap<HeadId, &Fact<'_>>,
    written: bool,
) -> (bool, bool) {
    let mut matched = false;
    for front in fronts.filter_map(|id| by_id.get(&id)) {
        if (!written || front.head.position < fact.head.position) && fact.matches(front) {
            matched = true;
            // A qualifying predecessor on the receiving staff in the same
            // region lets the continuation update the staff state.
            if front.region == fact.region {
                return (true, true);
            }
        }
    }
    (matched, false)
}

pub(crate) fn requirements<'a>(input: &Inputs<'a>) -> Vec<(&'a str, i32, bool)> {
    let facts = facts(input);
    let mut by_measure = BTreeMap::<_, Vec<_>>::new();
    let mut by_id = BTreeMap::new();
    for fact in &facts {
        by_measure
            .entry(fact.head.position.measure)
            .or_default()
            .push(fact);
        by_id.insert(fact.head.id, fact);
    }
    let mut written_ties = BTreeMap::<_, Vec<_>>::new();
    for row in input
        .document
        .music
        .spans
        .iter()
        .flat_map(|spans| spans.tie.iter().flatten())
    {
        let from = crate::semantic::Head::named(input.index(), &row.from);
        let to = crate::semantic::Head::named(input.index(), &row.to);
        if let Some((from, to)) = from.zip(to) {
            written_ties
                .entry(to.head.id)
                .or_default()
                .push(from.head.id);
        }
    }
    let written: Vec<_> = facts.iter().map(|fact| ((0, fact.head.id), fact)).collect();
    let mut defaults = BTreeMap::new();
    walk(
        &written,
        |(_, name), fact| {
            inherit(
                fact,
                written_ties.get(&name).into_iter().flatten().copied(),
                &by_id,
                true,
            )
        },
        &mut defaults,
    );
    let mut required = BTreeMap::new();
    let routes = input.routes;
    if routes.has_alternate_content() {
        for (i, reading) in input.routes.views(input.index()).enumerate() {
            let edges = routes.tie_edges.get(i);
            let mut segment = Vec::new();
            let mut prior = None::<&crate::Visit>;
            let mut flush = |segment: &mut Vec<_>| {
                walk(
                    segment,
                    |target, fact| {
                        inherit(
                            fact,
                            edges
                                .and_then(|edges| edges.get(&target))
                                .into_iter()
                                .flatten()
                                .map(|&(_, head)| head),
                            &by_id,
                            false,
                        )
                    },
                    &mut required,
                );
                segment.clear();
            };
            for (v, visit) in reading.route.visits.iter().enumerate() {
                if prior.is_some_and(|last| last.measure != visit.measure || last.to > visit.from) {
                    flush(&mut segment);
                }
                prior = Some(visit);
                for fact in by_measure.get(&visit.measure).into_iter().flatten() {
                    if reading.selects(v + 1, visit, fact.voice, fact.item, fact.head) {
                        segment.push(((v + 1, fact.head.id), *fact));
                    }
                }
            }
            flush(&mut segment);
        }
    }
    facts
        .iter()
        .map(|fact| {
            let key = fact.head.pointer.as_str();
            let shows = required.get(&fact.head.id).copied().unwrap_or_else(|| {
                defaults[&fact.head.id]
                    || routes.has_alternate_content() && {
                        fact.display.alter != fact.key_alter()
                            || by_measure[&fact.region.0].iter().any(|prior| {
                                prior.region == fact.region
                                    && prior.display.diatonic == fact.display.diatonic
                                    && prior.display.alter != fact.display.alter
                                    && (
                                        prior.head.position.offset,
                                        prior.head.position.side,
                                        prior.head.grace_order,
                                    ) < (
                                        fact.head.position.offset,
                                        fact.head.position.side,
                                        fact.head.grace_order,
                                    )
                            })
                    }
            });
            (key, fact.display.alter, shows)
        })
        .collect()
}

pub(crate) fn accidental_display(input: &Inputs<'_>) -> Values {
    requirements(input)
        .into_iter()
        .map(|(key, alter, shows)| {
            prediction(
                input.address(key),
                if shows {
                    json!({"alter": alter})
                } else {
                    json!({"hidden": true})
                },
            )
        })
        .collect()
}
