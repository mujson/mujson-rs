use super::*;
use crate::codes::*;
use crate::schema::{self, JumpDestination, Rounds, ScoreBoundary, VariableRounds};
use crate::{input::child, message, ItemKind};

pub(super) struct Topology {
    pub(super) repeats: Vec<Repeat>,
    pub(super) jumps: Vec<Jump>,
    pub(super) containing: Vec<Vec<usize>>,
    pub(super) controls: BTreeMap<RouteCut, Vec<usize>>,
    pub(super) cuts: Vec<Vec<Rational>>,
    pub(super) strophic: Option<usize>,
}

impl Topology {
    /// The errors of single records are reported together; those that compare the repeats come
    /// after them.
    pub(super) fn build(
        document: &crate::Document,
        index: &Index,
    ) -> std::result::Result<Self, Vec<Fault>> {
        let mut errors = Vec::new();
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
        let mut repeats = Vec::new();
        for (i, row) in authored_repeats.iter().enumerate() {
            match repeat(index, i, row, pins) {
                Ok(repeat) => repeats.push(repeat),
                Err(error) => errors.push(error),
            }
        }
        let derived = super::passes::strophic(document, index).map_err(|error| vec![error])?;
        let mut strophic = None;
        if let Some(repeat) = derived {
            strophic = Some(repeats.len());
            repeats.push(repeat);
        }
        let count = repeats.iter().map(|r| r.endings.len() + 1).sum::<usize>()
            + authored_targets.len()
            + authored_jumps.len();
        if count > 16_384 * 8 || index.measures().len() > 16_384 {
            return Err(vec![Fault::new(
                RESOURCE_LIMIT,
                "",
                "The score has more measures, repeats or jumps than this program can follow: up to \
                 16384 measures.",
            )]);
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
                let this = index.describe_range(repeat.first, repeat.last);
                let around = index.describe_range(parent.first, parent.last);
                let mut error = |message| {
                    let error =
                        Fault::new(INVALID_REPEAT, child(&repeat.pointer, "measures"), message);
                    errors.push(error.with_related(
                        child(&parent.pointer, "measures"),
                        format!("the repeat of {around}"),
                    ));
                };
                if [repeat.first, repeat.last] == [parent.first, parent.last] {
                    error(format!("This repeat of {this} is there twice."));
                    continue;
                }
                if repeat.last > parent.last {
                    error(format!(
                        "This repeat of {this} crosses the one of {around}. One repeat must lie inside \
                         the other, or after it."
                    ));
                    continue;
                }
                // The repeats further out hold the parent in one part, and
                // so this one too.
                if parent.endings.iter().any(|ending| {
                    let apart = repeat.last < ending.first || ending.last < repeat.first;
                    let inside = ending.first <= repeat.first && repeat.last <= ending.last;
                    !apart && !inside
                }) {
                    error(format!(
                        "This repeat of {this} crosses the start or the end of an ending of the repeat \
                         around it."
                    ));
                    continue;
                }
            }
            stack.push(i);
            memberships += repeat.last - repeat.first + 1;
            if memberships > PROOF_BUDGET {
                let message =
                    "The repeats inside one another are more than this program can follow.";
                return Err(vec![Fault::new(RESOURCE_LIMIT, &repeat.pointer, message)]);
            }
            for owners in &mut containing[repeat.first..=repeat.last] {
                owners.push(i);
            }
        }

        let mut targets = BTreeMap::new();
        for (i, row) in authored_targets.iter().enumerate() {
            let at = index.cut(&row.at).expect("checked route cut").into();
            errors.extend(check_cut(index, at, &child("/music/routes/target", i)));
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
            errors.extend(check_cut(index, from, &pointer));
            let to = match &row.to {
                JumpDestination::Boundary(ScoreBoundary::Start) => Some(RouteCut::default()),
                JumpDestination::Boundary(ScoreBoundary::End) => None,
                JumpDestination::Target(target) => Some(targets[target.target.as_str()]),
            };
            let returns = to.is_some_and(|to| to <= from);
            let optional = row.optional == Some(true);
            let con_replica = row.replica == Some(crate::schema::RepeatReplica::Con);
            let wrong = if optional && returns {
                Some("This jump is optional and goes back. An optional jump is a cut and goes forward.")
            } else if optional && row.text.is_none() {
                Some("\"text\" is missing. An optional jump needs a printed text, which tells the player.")
            } else if con_replica && !returns {
                Some(
                    "This jump goes forward and has \"replica\": \"con\". Only a jump back can play the \
                     repeats again.",
                )
            } else {
                None
            };
            if let Some(message) = wrong {
                let code = if optional {
                    INVALID_CHOICE
                } else {
                    INVALID_ROUTE
                };
                errors.push(Fault::new(code, &pointer, message));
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
        if !errors.is_empty() {
            return Err(errors);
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

fn check_cut(index: &Index, at: RouteCut, pointer: &str) -> Option<Fault> {
    let bar = &index.measures()[at.measure];
    let items = bar.voices.iter().flat_map(|voice| &voice.items);
    let crossing = items.into_iter().find(|item| {
        item.onset < at.offset
            && at.offset < item.end
            && (item.kind == ItemKind::Tuplet
                || item.heads.iter().any(|head| head.kind != RecordKind::Rest))
    })?;
    let message = format!(
        "This place, {} after the start of {}, is in the middle of a note, chord or tuplet. A jump \
         can only leave or arrive between two items.",
        message::quarters(at.offset),
        index.describe(at.measure)
    );
    let error = Fault::new(CROSSED_ROUTE_CUT, pointer, message);
    Some(error.with_related(&crossing.pointer, "crosses this place"))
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
                let message = if kind == RepeatKind::Open {
                    "This repeat is open. Its endings have \"when\" and not \"times\"."
                } else {
                    "This repeat is not open. Its endings have \"times\" and not \"when\"."
                };
                return Err(Fault::new(
                    INVALID_ROUTE_ENDING,
                    child(&endings_path, i),
                    message,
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
        let here = index.describe_range(ending.first, ending.last);
        let mut other = None;
        let message = if ending.first < first || ending.last > last {
            Some(format!(
                "This ending, {here}, is not inside its repeat, {}.",
                index.describe_range(first, last)
            ))
        } else if let Some(prior) = previous.filter(|prior| prior + 1 != ending.first) {
            Some(format!(
                "This ending, {here}, must begin right after the one before it, which ends with {}.",
                index.describe(prior)
            ))
        } else {
            let twice = ending.times.iter().find(|&&pass| !covered.insert(pass));
            twice.map(|pass| {
                let taken = endings
                    .iter()
                    .find(|(_, ending)| ending.times.contains(pass));
                other = taken.map(|(j, _)| child(&endings_path, j));
                format!("Pass {pass} already has another ending of this repeat.")
            })
        };
        if let Some(message) = message {
            let mut error = Fault::new(INVALID_ROUTE_ENDING, child(&endings_path, i), message);
            if let Some(other) = other {
                error = error.with_related(other, "the other ending");
            }
            return Err(error);
        }
        previous = Some(ending.last);
    }
    let endings: Vec<_> = endings.into_iter().map(|(_, ending)| ending).collect();
    let explicit = match row.rounds {
        Some(Rounds::Fixed(count)) => Some(count),
        _ => None,
    };
    let implied = covered.last().copied();
    if let Some((explicit, implied)) = explicit
        .zip(implied)
        .filter(|(explicit, implied)| explicit != implied)
    {
        let message = format!(
            "\"rounds\" is {explicit}, and the endings go up to pass {implied}. The two must agree."
        );
        return Err(Fault::new(
            INVALID_ROUTE,
            child(&pointer, "rounds"),
            message,
        ));
    }
    let rounds = explicit.or(implied).unwrap_or(DEFAULT_REPEAT_ROUNDS);
    if let Some(end) = previous.filter(|&end| end != last) {
        let message = format!(
            "The last ending ends with {}, and the repeat with {}. The two must end together.",
            index.describe(end),
            index.describe(last)
        );
        return Err(Fault::new(INVALID_ROUTE_ENDING, &endings_path, message));
    }
    if !endings.is_empty() && covered.len() as u64 != u64::from(rounds) {
        let missing = (1..=rounds).filter(|pass| !covered.contains(pass)).take(7);
        let message = format!(
            "The repeat is played {rounds} times, and no ending is for {}.",
            message::passes(missing)
        );
        return Err(Fault::new(INVALID_ROUTE_ENDING, &endings_path, message));
    }
    if kind == RepeatKind::Optional && rounds != DEFAULT_REPEAT_ROUNDS
        || kind == RepeatKind::Open
            && !endings.is_empty()
            && (endings.len() != 2 || endings[0].times != Numbers::from([1]))
    {
        return Err(Fault::new(
            INVALID_ROUTE_ENDING,
            &endings_path,
            if kind == RepeatKind::Open {
                "An open repeat has no endings or two: first the one for \"again\", then the one for \
                 leaving it."
            } else {
                "An optional repeat is played once or twice. Its endings are for passes 1 and 2."
            },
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
