//! The traversal of core, Section 11.4: a deterministic state machine over the cuts
//! of the written score. [`State`] holds every state variable; at each cut
//! [`Topology::walk_with_passes`] applies the first of these steps that
//! applies: end, ending skip, (arrival,) jump, repeat return, forward.
use super::{topology::Topology, *};
use crate::codes::*;

/// The route choices a reading takes away from their defaults: the optional
/// cuts it takes and the round counts it chooses for optional and open repeats.
#[derive(Clone, Debug, Default)]
pub(super) struct Switches {
    pub(super) jumps: BTreeSet<usize>,
    pub(super) repeats: BTreeMap<usize, u32>,
}

/// The state variables of one repeat (core, Section 11.4).
#[derive(Clone, Default)]
struct RepeatState {
    /// Whether the traversal is inside a run of its passes. An active repeat
    /// contains `at`.
    active: bool,
    /// While active: the number of passes of this run.
    passes: u32,
    /// While active: the current printed pass. In a repeat passed once at its
    /// last printed round it is greater than `passes`.
    pass: u32,
    /// The passes begun so far over all runs.
    counted: u32,
    /// Whether a visit has been made in it.
    traversed: bool,
    /// Whether runs that start from now on have a single pass. Only returns
    /// change it.
    once: bool,
}

/// The state variables of the traversal (core, Section 11.4). The last two serve
/// the output only.
struct State {
    /// The cut the traversal has reached.
    at: RouteCut,
    /// For every cut, the number of arrivals at it.
    arrivals: BTreeMap<RouteCut, u32>,
    /// 1, plus one for each return jump taken.
    navigation_round: u32,
    repeats: Vec<RepeatState>,
    /// The visit under way, if any.
    visit: Option<Visit>,
    /// For every measure, the number of visits to it begun so far.
    begun: Vec<u32>,
}

pub(super) struct WalkBudget<'a> {
    remaining: usize,
    heads: Option<&'a [usize]>,
}

impl<'a> WalkBudget<'a> {
    pub(super) fn new(heads: Option<&'a [usize]>) -> Self {
        Self {
            remaining: PROOF_BUDGET,
            heads,
        }
    }

    fn charge(&mut self, amount: usize, at: RouteCut) -> Result<()> {
        self.remaining = self.remaining.checked_sub(amount).ok_or_else(|| {
            Fault::new(
                RESOURCE_LIMIT,
                crate::input::child("/music/measures", at.measure),
                "With its repeats and choices the music is longer here than this program can follow.",
            )
        })?;
        Ok(())
    }
}

impl Topology {
    pub(super) fn walk(&self, index: &Index, switches: &Switches) -> Result<Reading> {
        self.walk_with_passes(
            index,
            switches,
            &BTreeMap::new(),
            &mut WalkBudget::new(None),
        )
    }

    /// The entry values of a repeat: its number of passes and its pass.
    fn entry(&self, state: &State, switches: &Switches, i: usize) -> (u32, u32) {
        let (repeat, row) = (&self.repeats[i], &state.repeats[i]);
        if row.active {
            return (row.passes, row.pass);
        }
        let passes = if row.once {
            1
        } else {
            switches.repeats.get(&i).copied().unwrap_or(repeat.rounds)
        };
        let last = passes == 1
            && match repeat.kind {
                RepeatKind::Fixed => true,
                RepeatKind::Optional => !repeat.endings.is_empty(),
                RepeatKind::Open => false,
            };
        (passes, if last { repeat.rounds } else { 1 })
    }

    /// Step 2: the outermost repeat with an ending that begins at this cut and
    /// is not taken on the repeat's entry pass, as (repeat, ending).
    fn skipped_ending(&self, state: &State, switches: &Switches) -> Option<(usize, usize)> {
        if state.at.offset != Rational::ZERO {
            return None;
        }
        self.containing[state.at.measure].iter().find_map(|&i| {
            let repeat = &self.repeats[i];
            let ending = repeat
                .endings
                .binary_search_by_key(&state.at.measure, |ending| ending.first)
                .ok()?;
            let (passes, pass) = self.entry(state, switches, i);
            // An open repeat's endings have the pseudo-passes 1 (again) and 2
            // (exit); see `topology::repeat`.
            let selector = match repeat.kind {
                RepeatKind::Open => 1 + u32::from(pass >= passes),
                _ => pass,
            };
            (!repeat.endings[ending].times.contains(&selector)).then_some((i, ending))
        })
    }

    /// Step 5: the innermost active repeat that returns at this cut, the end
    /// of a measure, with a pass left.
    fn returning_repeat(&self, state: &State, index: &Index) -> Option<usize> {
        let measure = state.at.measure;
        if state.at.offset != index.measures()[measure].length {
            return None;
        }
        self.containing[measure].iter().rev().copied().find(|&i| {
            let (repeat, row) = (&self.repeats[i], &state.repeats[i]);
            row.active
                && row.pass < row.passes
                && match repeat.kind {
                    _ if repeat.endings.is_empty() => measure == repeat.last,
                    RepeatKind::Open => measure == repeat.endings[0].last,
                    _ => repeat
                        .endings
                        .iter()
                        .any(|e| e.last == measure && e.times.contains(&row.pass)),
                }
        })
    }

    /// Step 2: the traversal goes on at the start of the measure `to`.
    fn skip_ending(&self, state: &mut State, to: usize) {
        for (repeat, row) in self.repeats.iter().zip(&mut state.repeats) {
            row.active &= repeat.last >= to;
        }
    }

    /// The effect of step 4 on the state, except the new cut.
    fn take_jump(&self, state: &mut State, i: usize) {
        let jump = &self.jumps[i];
        let at = state.at;
        if jump.returns {
            state.navigation_round += 1;
            let to = jump.to.expect("return destination");
            for (repeat, row) in self.repeats.iter().zip(&mut state.repeats) {
                if row.traversed && RouteCut::start(repeat.first) < at && to.measure <= repeat.last
                {
                    row.once = !jump.con_replica;
                }
            }
        }
        for (repeat, row) in self.repeats.iter().zip(&mut state.repeats) {
            let measures = repeat.first..=repeat.last;
            row.active &= !jump.returns
                && measures.contains(&at.measure)
                && jump.to.is_some_and(|to| measures.contains(&to.measure));
        }
    }

    /// The effect of step 5 on the state, except the new cut.
    fn take_return(&self, state: &mut State, i: usize) {
        let returning = &self.repeats[i];
        for (repeat, row) in self.repeats.iter().zip(&mut state.repeats).skip(i + 1) {
            if returning.first <= repeat.first && repeat.last <= returning.last {
                row.active = false;
            }
        }
        state.repeats[i].pass += 1;
        state.repeats[i].counted += 1;
    }

    /// Walk one combination of route choices. `selectors` replaces the arrival
    /// numbers of source jumps by counted passes; only importers use it.
    pub(super) fn walk_with_passes(
        &self,
        index: &Index,
        switches: &Switches,
        selectors: &BTreeMap<usize, Numbers>,
        budget: &mut WalkBudget<'_>,
    ) -> Result<Reading> {
        budget.charge(
            1 + index.measures().len() + self.jumps.len() + 2 * self.repeats.len(),
            RouteCut::default(),
        )?;
        let mut reading = Reading {
            jump_arrivals: vec![Numbers::new(); self.jumps.len()],
            by_measure: vec![vec![]; index.measures().len()],
            ..Reading::default()
        };
        let mut state = State {
            at: RouteCut::default(),
            arrivals: BTreeMap::new(),
            navigation_round: 1,
            repeats: vec![RepeatState::default(); self.repeats.len()],
            visit: None,
            begun: vec![0; index.measures().len()],
        };
        // The return taken last, which visits report besides their round.
        let mut navigation_jump = None;
        for _ in 0..MAX_ROUTE_VISITS * 8 + 7 {
            // 1. End.
            let at = state.at;
            let Some(bar) = index.measures().get(at.measure) else {
                return Ok(reading);
            };
            let owners = &self.containing[at.measure];
            let innermost = owners.last().map(|&i| {
                let row = &state.repeats[i];
                let counted = row.counted + u32::from(!row.active);
                (self.entry(&state, switches, i).1, counted)
            });
            let (printed, counted) =
                innermost.unwrap_or((state.navigation_round, state.navigation_round));
            // 2. Ending skip: not an arrival.
            let skip = self.skipped_ending(&state, switches);
            // 3. Arrival.
            if !state.arrivals.contains_key(&at) {
                budget.charge(1, at)?;
            }
            let arrivals = state.arrivals.entry(at).or_default();
            let number = *arrivals + 1;
            // The control that fires, and where it continues.
            let edge = if let Some((repeat, ending)) = skip {
                let to = self.repeats[repeat].endings[ending].last + 1;
                self.skip_ending(&mut state, to);
                Some((
                    Edge::EndingSkip { repeat, ending },
                    Some(RouteCut::start(to)),
                ))
            } else {
                *arrivals = number;
                let returning = self.returning_repeat(&state, index);
                let jump = self.jump_at(
                    at,
                    |i, jump| {
                        selectors.get(&i).map_or_else(
                            || jump.times.contains(&number),
                            |passes| passes.contains(&counted),
                        )
                    },
                    switches,
                    returning.is_some(),
                    !selectors.is_empty(),
                )?;
                if self.controls.contains_key(&at) {
                    budget.charge(1, at)?;
                    reading
                        .cut_arrivals
                        .entry(at)
                        .or_default()
                        .push((number, counted));
                }
                if let Some(i) = jump {
                    // 4. Jump.
                    budget.charge(1, at)?;
                    reading.jump_arrivals[i].insert(number);
                    self.take_jump(&mut state, i);
                    if self.jumps[i].returns {
                        navigation_jump = Some(i);
                    }
                    Some((Edge::Jump(i), self.jumps[i].to))
                } else {
                    // 5. Repeat return.
                    returning.map(|i| {
                        self.take_return(&mut state, i);
                        (
                            Edge::RepeatBack(i),
                            Some(RouteCut::start(self.repeats[i].first)),
                        )
                    })
                }
            };
            if let Some((edge, to)) = edge {
                budget.charge(1, at)?;
                reading.visit(&mut state);
                reading.record(Transition {
                    edge,
                    from: at,
                    to: to.filter(|to| to.measure < index.measures().len()),
                    arrival: number,
                    printed_pass: printed,
                    counted_pass: counted,
                    after_visit: reading.visits.len(),
                });
                let Some(to) = to else {
                    return Ok(reading);
                };
                state.at = to;
                continue;
            }
            // 6. Forward, to the next measure or to the next route cut.
            if at.offset == bar.length {
                state.at = RouteCut::start(at.measure + 1);
                reading.visit(&mut state);
                for &i in owners {
                    state.repeats[i].active &= self.repeats[i].last > at.measure;
                }
                continue;
            }
            let cuts = &self.cuts[at.measure];
            let next = cuts[cuts.partition_point(|&offset| offset <= at.offset)];
            state.at.offset = next;
            if let Some(visit) = &mut state.visit {
                // Every repeat around the measure is active already.
                visit.to = next;
                continue;
            }
            if reading.visits.len() == MAX_ROUTE_VISITS {
                return Err(too_long(at));
            }
            let heads = budget.heads.map_or(0, |counts| counts[at.measure]);
            budget.charge(2 + owners.len() + heads, at)?;
            let mut repeats = Vec::with_capacity(owners.len());
            for &i in owners {
                let (passes, pass) = self.entry(&state, switches, i);
                let row = &mut state.repeats[i];
                if !row.active {
                    (row.passes, row.pass) = (passes, pass);
                    row.counted += 1;
                    row.active = true;
                }
                row.traversed = true;
                repeats.push(RepeatPass {
                    repeat: i,
                    counted: row.counted,
                    printed: row.pass,
                });
            }
            state.begun[at.measure] += 1;
            state.visit = Some(Visit {
                measure: at.measure,
                ordinal: state.begun[at.measure],
                navigation_round: state.navigation_round,
                navigation_jump,
                repeats,
                from: at.offset,
                to: next,
            });
        }
        Err(too_long(state.at))
    }

    /// Step 4: the first jump in written order whose arrival numbers match and
    /// that the reading takes.
    fn jump_at(
        &self,
        at: RouteCut,
        matches: impl Fn(usize, &Jump) -> bool,
        switches: &Switches,
        returning: bool,
        exclusive: bool,
    ) -> Result<Option<usize>> {
        let matching: Vec<usize> = self
            .controls
            .get(&at)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&i| matches(i, &self.jumps[i]))
            .collect();
        // Choices, Section 2.4: on an arrival that an optional cut matches, taken or
        // not, no other jump at the cut matches and no repeat returns there.
        if let Some(&i) = matching
            .iter()
            .find(|&&i| self.jumps[i].optional && (matching.len() > 1 || returning))
        {
            return Err(Fault::new(
                COMPETING_OPTIONAL_CUT,
                &self.jumps[i].pointer,
                "Another jump or the end of a repeat is at the same place as this optional cut, on the \
                 same pass.",
            ));
        }
        if exclusive && matching.len() > 1 {
            return Err(Fault::new(
                crate::interop::COMPETING_JUMPS,
                &self.jumps[matching[0]].pointer,
                "Several jumps leave from this place on the same pass.",
            ));
        }
        Ok(matching
            .into_iter()
            .find(|&i| !self.jumps[i].optional || switches.jumps.contains(&i)))
    }
}

impl Reading {
    /// The visit under way, if any, is complete.
    fn visit(&mut self, state: &mut State) {
        if let Some(visit) = state.visit.take() {
            self.by_measure[visit.measure].push(self.visits.len());
            self.visits.push(visit);
        }
    }

    fn record(&mut self, transition: Transition) {
        if !matches!(transition.edge, Edge::EndingSkip { .. }) {
            let i = self.transitions.len();
            self.departures
                .entry(transition.from)
                .and_modify(|bounds| bounds.1 = i)
                .or_insert((i, i));
        }
        self.transitions.push(transition);
    }
}

fn too_long(at: RouteCut) -> Fault {
    Fault::new(
        RESOURCE_LIMIT,
        crate::input::child("/music/measures", at.measure),
        "With its repeats and jumps the music is longer than this program can follow.",
    )
}
