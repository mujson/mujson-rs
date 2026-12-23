use super::*;
use crate::codes::*;
use crate::schema::{self, JumpDestination, Rounds, ScoreBoundary, VariableRounds};
use crate::{input::child, ItemKind};

pub(super) struct Topology {
    pub(super) repeats: Vec<Repeat>,
    pub(super) jumps: Vec<Jump>,
    pub(super) containing: Vec<Vec<usize>>,
    pub(super) controls: BTreeMap<RouteCut, Vec<usize>>,
    pub(super) cuts: Vec<Vec<Rational>>,
    pub(super) strophic: Option<usize>,
}

impl Topology {
    pub(super) fn build(document: &crate::Document, index: &Index) -> Result<Self> {
        let routes = document.music.routes.as_ref();
        let authored_repeats = routes
            .and_then(|rows| rows.repeat.as_deref())
            .unwrap_or_default();
        let authored_targets = routes
            .and_then(|rows| rows.target.as_deref())
            .unwrap_or_default();
        let authored_jumps = routes
            .and_then(|rows| rows.jump.as_deref())
            .unwrap_or_default();
        let pins = document
            .appearance
            .as_ref()
            .and_then(|row| row.repeat.as_deref())
            .unwrap_or_default();
        let mut repeats = authored_repeats
            .iter()
            .enumerate()
            .map(|(i, row)| repeat(index, i, row, pins))
            .collect::<Result<Vec<_>>>()?;
        let derived = super::passes::strophic(document, index)?;
        let mut strophic = None;
        if let Some(repeat) = derived {
            strophic = Some(repeats.len());
            repeats.push(repeat);
        }
        let count = repeats.iter().map(|r| r.endings.len() + 1).sum::<usize>()
            + authored_targets.len()
            + authored_jumps.len();
        if count > 16_384 * 8 || index.measures().len() > 16_384 {
            return Err(Diagnostic::error(
                RESOURCE_LIMIT,
                "",
                "Route topology exceeds measure capacity",
            ));
        }
        repeats.sort_by_key(|r| (r.first, std::cmp::Reverse(r.last)));
        let mut containing = vec![vec![]; index.measures().len()];
        let mut stack: Vec<usize> = Vec::new();
        let mut memberships = 0usize;
        for (i, repeat) in repeats.iter().enumerate() {
            while stack
                .last()
                .is_some_and(|&j| repeats[j].last < repeat.first)
            {
                stack.pop();
            }
            if let Some(parent) = stack.last().map(|&j| &repeats[j]) {
                if repeat.last > parent.last
                    || [repeat.first, repeat.last] == [parent.first, parent.last]
                {
                    return Err(Diagnostic::error(
                        INVALID_REPEAT,
                        &child(&repeat.pointer, "measures"),
                        "Repeat intervals cross or duplicate each other",
                    ));
                }
                // The repeats further out hold the parent in one part, and
                // so this one too.
                if parent.endings.iter().any(|ending| {
                    let apart = repeat.last < ending.first || ending.last < repeat.first;
                    let inside = ending.first <= repeat.first && repeat.last <= ending.last;
                    !apart && !inside
                }) {
                    return Err(Diagnostic::error(
                        INVALID_REPEAT,
                        &child(&repeat.pointer, "measures"),
                        "A repeat crosses an ending boundary of the repeat around it",
                    ));
                }
            }
            stack.push(i);
            memberships += repeat.last - repeat.first + 1;
            if memberships > PROOF_BUDGET {
                return Err(Diagnostic::error(
                    RESOURCE_LIMIT,
                    &repeat.pointer,
                    "Repeat membership exceeds configured capacity",
                ));
            }
            for owners in &mut containing[repeat.first..=repeat.last] {
                owners.push(i);
            }
        }

        let mut targets = BTreeMap::new();
        for (i, row) in authored_targets.iter().enumerate() {
            let at = index.cut(&row.at).expect("checked route cut").into();
            check_cut(index, at, &child("/music/routes/target", i))?;
            if let Some(id) = row.id.as_deref() {
                targets.insert(id, at);
            }
        }
        let mut cuts: Vec<_> = index
            .measures()
            .iter()
            .map(|bar| vec![Rational::ZERO, bar.length])
            .collect();
        let mut controls = BTreeMap::<_, Vec<_>>::new();
        let mut jumps = Vec::new();
        for (i, row) in authored_jumps.iter().enumerate() {
            let pointer = child("/music/routes/jump", i);
            let from = index.cut(&row.at).expect("checked route cut").into();
            check_cut(index, from, &pointer)?;
            let to = match &row.to {
                JumpDestination::Boundary(ScoreBoundary::Start) => Some(RouteCut::default()),
                JumpDestination::Boundary(ScoreBoundary::End) => None,
                JumpDestination::Target(target) => Some(targets[target.target.as_str()]),
            };
            let returns = to.is_some_and(|to| to <= from);
            let optional = row.optional == Some(true);
            let con_replica = row.replica == Some(crate::schema::RepeatReplica::Con);
            if optional && (returns || row.text.is_none() || con_replica) {
                return Err(Diagnostic::error(INVALID_CHOICE, &pointer,
                    "An optional jump requires printed text and a forward destination without replaying repeats"));
            }
            if !returns && con_replica {
                return Err(Diagnostic::error(
                    INVALID_ROUTE,
                    &pointer,
                    "Only a backward jump may replay repeats",
                ));
            }
            if let Some(to) = to {
                cuts[to.measure].push(to.offset);
            }
            cuts[from.measure].push(from.offset);
            controls.entry(from).or_default().push(i);
            jumps.push(Jump {
                id: row.id.clone(),
                from,
                to,
                optional,
                con_replica,
                returns,
                pointer,
                times: row.times.as_deref().map_or_else(
                    || Numbers::from([1]),
                    |times| times.iter().copied().collect(),
                ),
            });
        }
        for cuts in &mut cuts {
            cuts.sort_unstable();
            cuts.dedup();
        }
        Ok(Self {
            repeats,
            jumps,
            containing,
            controls,
            cuts,
            strophic,
        })
    }

    pub(super) fn choices(&self, index: &Index) -> Vec<ChoicePoint> {
        let last = RouteCut::end(index, index.measures().len() - 1);
        self.jumps
            .iter()
            .enumerate()
            .filter(|(_, row)| row.optional)
            .map(|(i, row)| ChoicePoint {
                id: row.id.clone(),
                kind: ChoiceKind::OptionalJump(i),
                from: row.from,
                to: row.to.unwrap_or(last),
                times: Some(row.times.clone()),
                repeat: None,
                pointer: row.pointer.clone(),
            })
            .chain(
                self.repeats
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.kind != RepeatKind::Fixed)
                    .map(|(i, row)| {
                        let [from, to] = row.range(index);
                        ChoicePoint {
                            id: row.id.clone(),
                            kind: if row.kind == RepeatKind::Open {
                                ChoiceKind::OpenRepeat(i)
                            } else {
                                ChoiceKind::OptionalRepeat(i)
                            },
                            from,
                            to,
                            times: None,
                            repeat: Some(i),
                            pointer: row.pointer.clone(),
                        }
                    }),
            )
            .collect()
    }
}

fn check_cut(index: &Index, at: RouteCut, pointer: &str) -> Result<()> {
    for item in index.measures()[at.measure]
        .voices
        .iter()
        .flat_map(|voice| &voice.items)
    {
        if item.onset < at.offset
            && at.offset < item.end
            && (item.kind == ItemKind::Tuplet
                || item.heads.iter().any(|head| head.kind != RecordKind::Rest))
        {
            return Err(Diagnostic::error(
                CROSSED_ROUTE_CUT,
                pointer,
                "A note, chord or tuplet crosses the route cut",
            ));
        }
    }
    Ok(())
}

fn repeat(
    index: &Index,
    i: usize,
    row: &schema::Repeat,
    pins: &[schema::RepeatStyle],
) -> Result<Repeat> {
    let pointer = child("/music/routes/repeat", i);
    let [first, last] = index.measure_range(&row.measures);
    let kind = match row.rounds {
        Some(Rounds::Variable(VariableRounds::Optional)) => RepeatKind::Optional,
        Some(Rounds::Variable(VariableRounds::Open)) => RepeatKind::Open,
        _ => RepeatKind::Fixed,
    };
    let endings_path = child(&pointer, "endings");
    let mut endings = Vec::new();
    for (i, ending) in row.endings.iter().flatten().enumerate() {
        let (measures, times) = match (kind, ending) {
            (RepeatKind::Open, schema::Ending::Open(row)) => (
                &row.measures,
                Numbers::from([if row.when == crate::schema::EndingWhen::Again {
                    1
                } else {
                    2
                }]),
            ),
            (RepeatKind::Open, _) | (_, schema::Ending::Open(_)) => {
                return Err(Diagnostic::error(
                    INVALID_ROUTE_ENDING,
                    &child(&endings_path, i),
                    "Ending selector does not match repeat kind",
                ));
            }
            (_, schema::Ending::Counted(row)) => {
                (&row.measures, row.times.iter().copied().collect())
            }
        };
        let [first, last] = index.measure_range(measures);
        endings.push((i, Ending { first, last, times }));
    }
    endings.sort_by_key(|(_, ending)| ending.first);
    let mut covered = Numbers::new();
    let mut previous = None;
    for (i, ending) in &endings {
        if ending.first < first
            || ending.last > last
            || previous.is_some_and(|prior| prior + 1 != ending.first)
            || !ending.times.iter().all(|n| covered.insert(*n))
        {
            return Err(Diagnostic::error(
                INVALID_ROUTE_ENDING,
                &child(&endings_path, i),
                "Ending group must be contiguous with disjoint pass sets",
            ));
        }
        previous = Some(ending.last);
    }
    let endings: Vec<_> = endings.into_iter().map(|(_, ending)| ending).collect();
    let explicit = match row.rounds {
        Some(Rounds::Fixed(count)) => Some(count),
        _ => None,
    };
    let implied = covered.last().copied();
    if explicit
        .zip(implied)
        .is_some_and(|(explicit, implied)| explicit != implied)
    {
        return Err(Diagnostic::error(
            INVALID_ROUTE,
            &child(&pointer, "rounds"),
            "Repeat rounds contradict the ending times",
        ));
    }
    let rounds = explicit.or(implied).unwrap_or(DEFAULT_REPEAT_ROUNDS);
    if previous.is_some_and(|end| end != last) {
        return Err(Diagnostic::error(
            INVALID_ROUTE_ENDING,
            &endings_path,
            "The last ending must end at the repeat end",
        ));
    }
    if !endings.is_empty() && covered.len() as u64 != u64::from(rounds) {
        return Err(Diagnostic::error(
            INVALID_ROUTE_ENDING,
            &endings_path,
            "Ending numbers must cover every repeat pass",
        ));
    }
    if kind == RepeatKind::Optional && rounds != DEFAULT_REPEAT_ROUNDS
        || kind == RepeatKind::Open
            && !endings.is_empty()
            && (endings.len() != 2 || endings[0].times != Numbers::from([1]))
    {
        return Err(Diagnostic::error(
            INVALID_ROUTE_ENDING,
            &endings_path,
            "Invalid endings for variable repeat",
        ));
    }
    let print_start = pins
        .iter()
        .find(|pin| pin.of == row.measures[0] && pin.end == row.measures[1])
        .and_then(|pin| pin.print_start)
        .unwrap_or_else(|| default_repeat_print_start(first));
    Ok(Repeat {
        first,
        last,
        rounds,
        kind,
        endings,
        print_start,
        id: row.id.clone(),
        pointer,
    })
}
