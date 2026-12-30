//! Repeat regions, counted endings and printed jumps. Source nodes locate
//! diagnostics. The route decisions use positions, labels and pass sets.
use super::*;
use crate::common::words::Navigation;
use mujson_core::codes::*;

pub(crate) const UNPRINTED_ENDING: &str = "No part prints this ending";

pub(crate) struct Plan<'a> {
    pub wrong_pass: &'static str,
    pub last_pass: &'static str,
    pub exit_code: &'static str,
    pub exit_help: &'static str,
    pub measures: &'a mut Vec<Measure>,
    pub appearance: &'a mut Appearance,
    pub origins: &'a mut source::Origins,
    pub notices: &'a mut Vec<Diagnostic>,
}
pub(crate) struct Control<'a, 'i> {
    pub(crate) pos: Position,
    pub(crate) node: Xml<'a, 'i>,
    pub(crate) ink: Option<Xml<'a, 'i>>,
    pub(crate) kind: Navigation,
    pub(crate) value: &'a str,
    pub(crate) inscription: Option<String>,
    pub(crate) passes: Option<Vec<u32>>,
    pub(crate) display_staff: Option<String>,
    pub(crate) ordinal: usize,
    pub(crate) source_id: Option<&'a str>,
}

impl<'a> Control<'a, '_> {
    fn name(&self, measures: &[Measure], names: &names::SourceNames<'_>) -> String {
        if let Some(id) = self.source_id {
            return id.into();
        }
        let measure = measures[self.pos.bar]
            .id
            .clone()
            .unwrap_or_else(|| measure_name(self.pos.bar, names));
        names.generated(format!(
            "route-{measure}-{}-{}",
            self.kind.spelling(),
            self.ordinal
        ))
    }
}
pub(crate) struct EndingClaim<'a, 'i> {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) times: Vec<u32>,
    pub(crate) source: Xml<'a, 'i>,
    pub(crate) finish: Option<Xml<'a, 'i>>,
}

pub(crate) struct Section<'a, 'i> {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) rounds: u32,
    pub(crate) counted: bool,
    pub(crate) source: Xml<'a, 'i>,
    pub(crate) print_start: bool,
    pub(crate) replaced: bool,
    pub(crate) endings: Vec<EndingClaim<'a, 'i>>,
}

pub(crate) fn resolve(
    controls: &[Control<'_, '_>],
    lengths: &[Rational],
    names: &names::SourceNames<'_>,
    out: &mut Plan<'_>,
    mut routes: Routes,
    style: impl Fn(&Control<'_, '_>, String) -> Result<Option<RouteSignStyle>>,
) -> Result<Option<Routes>> {
    let mut targets = BTreeMap::<_, Vec<_>>::new();
    let mut referenced = BTreeSet::new();
    let jumps: Vec<_> = controls.iter().filter(|row| !row.kind.target()).collect();
    let returns: Vec<_> = jumps
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            matches!(row.kind, Navigation::DaCapo | Navigation::DalSegno).then_some(index)
        })
        .collect();
    for row in controls.iter().filter(|row| row.kind.target()) {
        targets.entry((row.kind, row.value)).or_default().push(row);
    }
    for row in &jumps {
        let (to, text) = match row.kind {
            Navigation::DaCapo => (
                JumpDestination::Boundary(ScoreBoundary::Start),
                row.inscription.clone(),
            ),
            Navigation::Fine => (
                JumpDestination::Boundary(ScoreBoundary::End),
                row.inscription.clone(),
            ),
            Navigation::DalSegno | Navigation::ToCoda => {
                let kind = if row.kind == Navigation::DalSegno {
                    Navigation::Segno
                } else {
                    Navigation::Coda
                };
                let mut matching = targets
                    .get(&(kind, row.value))
                    .into_iter()
                    .flatten()
                    .filter(|target| {
                        if kind == Navigation::Segno {
                            target.pos < row.pos
                        } else {
                            target.pos > row.pos
                        }
                    });
                let refuse = |count| {
                    let side = if kind == Navigation::Segno {
                        "before"
                    } else {
                        "after"
                    };
                    at(
                        row.node,
                        ROUTE_TARGET_MISSING,
                        format!(
                            "This jump names {:?}. Found {count} matching {} sign in the playback \
                             instructions {side} it",
                            row.value,
                            kind.spelling()
                        ),
                    )
                };
                let target = matching.next().ok_or_else(|| refuse("no"))?;
                if matching.next().is_some() {
                    return Err(refuse("more than one"));
                }
                referenced.insert(target.ordinal);
                (
                    JumpDestination::Target(JumpTarget {
                        target: target.name(out.measures, names),
                    }),
                    row.inscription.clone(),
                )
            }
            _ => unreachable!("only jumps"),
        };
        let times = None;
        let at = address(row.pos, lengths, out.measures, names);
        let style = style(row, row.name(out.measures, names))?;
        let id = style
            .as_ref()
            .map(|style| style.of.clone())
            .or_else(|| row.source_id.map(str::to_owned))
            .or_else(|| {
                row.display_staff
                    .as_ref()
                    .map(|_| row.name(out.measures, names))
            });
        if let Some(staff) = &row.display_staff {
            push(
                &mut out.appearance.display_staff,
                DisplayStaff {
                    of: id.clone().expect("staff override names a route sign"),
                    staff: staff.clone(),
                },
            );
        }
        if let Some(style) = style {
            push(&mut out.appearance.route_sign, style);
        }
        out.origins.push(
            &mut routes.jump,
            "/music/routes/jump",
            Jump {
                id,
                to,
                optional: None,
                at,
                text,
                times,
                replica: None,
            },
            |row| row.id.as_deref(),
            row.node,
        );
    }
    for row in controls.iter().filter(|row| row.kind.target()) {
        let at = address(row.pos, lengths, out.measures, names);
        let style = style(row, row.name(out.measures, names))?;
        let id = style
            .as_ref()
            .map(|style| style.of.clone())
            .or_else(|| row.source_id.map(str::to_owned))
            .or_else(|| {
                (referenced.contains(&row.ordinal) || row.display_staff.is_some())
                    .then(|| row.name(out.measures, names))
            });
        if let Some(staff) = &row.display_staff {
            push(
                &mut out.appearance.display_staff,
                DisplayStaff {
                    of: id.clone().expect("staff override names a route target"),
                    staff: staff.clone(),
                },
            );
        }
        if let Some(style) = style {
            push(&mut out.appearance.route_sign, style);
        }
        out.origins.push(
            &mut routes.target,
            "/music/routes/target",
            RouteTarget {
                id,
                at,
                text: row.inscription.clone(),
            },
            |row| row.id.as_deref(),
            row.node,
        );
    }
    prove_exits(&jumps, &returns, lengths, out, &mut routes)?;
    Ok((routes != Routes::default()).then_some(routes))
}

/// Finds the arrivals at which the jumps without explicit pass numbers are taken.
///
/// A D.C. or D.S. where a repeat goes back is taken after the last pass. A Fine or To Coda is
/// taken at the first arrival after the return it belongs to: the one whose words name it, or
/// else the only one that names no other exit.
fn prove_exits(
    jumps: &[&Control<'_, '_>],
    returns: &[usize],
    lengths: &[Rational],
    out: &mut Plan<'_>,
    routes: &mut Routes,
) -> Result<()> {
    let exits: Vec<_> = jumps
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.passes.is_none() && matches!(row.kind, Navigation::Fine | Navigation::ToCoda)
        })
        .collect();
    let selectors: BTreeMap<usize, BTreeSet<u32>> = jumps
        .iter()
        .enumerate()
        .filter_map(|(i, row)| Some((i, row.passes.as_ref()?.iter().copied().collect())))
        .collect();
    let mut waiting = BTreeSet::new();
    for &index in returns.iter().filter(|&&i| jumps[i].passes.is_none()) {
        let row = jumps[index];
        if row.pos.at != lengths[row.pos.bar] {
            continue;
        }
        match goes_back(routes, out.measures, row.pos.bar) {
            None => {}
            Some(true) => {
                waiting.insert(index);
            }
            Some(false) => out.notices.push(xml::notice(
                row.node,
                JUMP_AMID_REPEATS,
                "A repeat goes back where this jump stands, and which of the two comes first is \
                 not certain; the jump is taken on the first arrival",
            )),
        }
    }
    if exits.is_empty() && selectors.is_empty() && waiting.is_empty() {
        return Ok(());
    }
    let measures = &out.measures;
    let origins = &out.origins;
    let read = |routes: &Routes| {
        if selectors.is_empty() {
            mujson_core::interop::authored_reading(measures, routes)
                .map_err(|diagnostic| origins.source_error(diagnostic, jumps[0].node))
        } else {
            source_pass_reading(jumps, measures, routes, &selectors, origins, out.exit_code)
        }
    };
    let set = |routes: &mut Routes, index: usize, times: Option<Vec<u32>>| {
        routes.jump.as_mut().expect("route rules")[index].times = times;
    };
    let taken = |arrival: u32| (arrival != 1).then(|| vec![arrival]);
    let arrivals_at = |reading: &mujson_core::Reading, row: &Control<'_, '_>| {
        let cut = mujson_core::RouteCut {
            measure: row.pos.bar,
            offset: row.pos.at,
        };
        let visits = reading.visits_to(cut.measure).filter(|visit| {
            if cut.offset == Rational::ZERO {
                visit.from == cut.offset
            } else {
                visit.to == cut.offset
            }
        });
        visits
            .map(|visit| visit.navigation_jump)
            .zip(reading.arrivals_at(cut).iter().map(|&(arrival, _)| arrival))
            .collect::<Vec<_>>()
    };
    let owner = |exit: Navigation| {
        let names = |index: usize, exit: Navigation| {
            let text = jumps[index].inscription.as_deref().unwrap_or("");
            let letters = text.to_lowercase().replace(['.', ' '], "");
            letters.contains(if exit == Navigation::Fine {
                "alfine"
            } else {
                "alcoda"
            })
        };
        let other = if exit == Navigation::Fine {
            Navigation::ToCoda
        } else {
            Navigation::Fine
        };
        let named = returns.iter().copied().filter(|&i| names(i, exit));
        let named: Vec<_> = named.collect();
        let open = returns.iter().copied().filter(|&i| !names(i, other));
        let candidates = if named.is_empty() {
            open.collect()
        } else {
            named
        };
        <[usize; 1]>::try_from(candidates).ok().map(|[index]| index)
    };
    // Settle the returns in their order, each with the exits that belong to it.
    let never = Some(vec![u32::MAX]);
    let mut settled = routes.clone();
    for index in exits
        .iter()
        .map(|&(index, _)| index)
        .chain(waiting.iter().copied())
    {
        set(&mut settled, index, never.clone());
    }
    for &index in returns {
        if waiting.contains(&index) {
            let reading = read(&settled)?;
            let last = arrivals_at(&reading, jumps[index]).last().copied();
            if let Some((_, arrival)) = last {
                set(&mut settled, index, taken(arrival));
                out.notices.push(xml::notice(
                    jumps[index].node,
                    JUMP_AFTER_LAST_PASS,
                    out.last_pass,
                ));
            } else {
                set(&mut settled, index, None);
            }
        }
        for &(exit, row) in &exits {
            if owner(row.kind) != Some(index) {
                continue;
            }
            let arrivals = arrivals_at(&read(&settled)?, row);
            let arrival = arrivals.iter().find(|(jump, _)| *jump == Some(index));
            let &(_, arrival) = arrival.ok_or_else(|| unproved(out, row, returns))?;
            set(&mut settled, exit, taken(arrival));
        }
    }
    for &(exit, row) in &exits {
        if owner(row.kind).is_some() {
            continue;
        }
        let arrivals = arrivals_at(&read(&settled)?, row);
        let natural_end = row.pos.bar + 1 == lengths.len() && row.pos.at == lengths[row.pos.bar];
        let arrival = match row.kind {
            Navigation::Fine if natural_end => arrivals.last(),
            Navigation::ToCoda if returns.is_empty() => arrivals.get(1),
            _ => None,
        };
        let &(_, arrival) = arrival.ok_or_else(|| unproved(out, row, returns))?;
        set(&mut settled, exit, taken(arrival));
    }
    let reading = read(&settled)?;
    let is_taken = |index: usize| {
        let mut edges = reading.transitions().iter();
        edges.any(|edge| edge.edge == mujson_core::Edge::Jump(index))
    };
    if let Some((_, row)) = exits.iter().find(|&&(index, _)| !is_taken(index)) {
        return Err(unproved(out, row, returns));
    }
    if !selectors.is_empty() {
        let arrivals_by_jump: BTreeMap<_, _> = reading
            .jump_arrivals()
            .map(|row| (row.pointer, row.arrivals))
            .collect();
        for (&index, passes) in &selectors {
            let taken: BTreeSet<_> = reading
                .transitions()
                .iter()
                .filter_map(|edge| {
                    (edge.edge == mujson_core::Edge::Jump(index)).then_some(edge.counted_pass)
                })
                .collect();
            if &taken != passes {
                return Err(at(jumps[index].node, out.exit_code, out.wrong_pass));
            }
            let pointer = format!("/music/routes/jump/{index}");
            let arrivals: Vec<_> = arrivals_by_jump[pointer.as_str()].iter().copied().collect();
            set(&mut settled, index, (arrivals != [1]).then_some(arrivals));
        }
    }
    *routes = settled;
    Ok(())
}

/// Whether a repeat goes back at the end of the measure: `Some(true)` when its last pass goes on
/// from there too, `Some(false)` when that is not so or another repeat surrounds it.
fn goes_back(routes: &Routes, measures: &[Measure], bar: usize) -> Option<bool> {
    let index = |name: &String| {
        measures
            .iter()
            .position(|row| row.id.as_ref() == Some(name))
    };
    let around: Vec<_> = routes
        .repeat
        .iter()
        .flatten()
        .filter(|repeat| {
            index(&repeat.measures[0]) <= Some(bar) && Some(bar) <= index(&repeat.measures[1])
        })
        .collect();
    let mut last_pass = false;
    let back = around.iter().any(|repeat| match &repeat.endings {
        None => {
            last_pass = index(&repeat.measures[1]) == Some(bar);
            last_pass && repeat.rounds != Some(Rounds::Fixed(1))
        }
        Some(endings) => endings[..endings.len().saturating_sub(1)]
            .iter()
            .any(|ending| {
                let Ending::Counted(ending) = ending else {
                    return false;
                };
                index(&ending.measures[1]) == Some(bar)
            }),
    });
    back.then_some(last_pass && around.len() == 1)
}

fn unproved(out: &Plan<'_>, row: &Control<'_, '_>, returns: &[usize]) -> crate::ImportError {
    let sign = if row.kind == Navigation::Fine {
        "Fine"
    } else {
        "To Coda"
    };
    let reason = if returns.is_empty() {
        "no D.C. or D.S. with playback instructions leads back to it"
    } else {
        "it is not certain to which D.C. or D.S. it belongs"
    };
    at(
        row.node,
        out.exit_code,
        format!(
            "It is unclear when to follow {sign} because {reason}. {}",
            out.exit_help
        ),
    )
}

fn source_pass_reading(
    jumps: &[&Control<'_, '_>],
    measures: &[Measure],
    routes: &Routes,
    selectors: &BTreeMap<usize, BTreeSet<u32>>,
    origins: &super::source::Origins,
    code: &'static str,
) -> Result<mujson_core::Reading> {
    mujson_core::interop::authored_pass_reading(measures, routes, selectors).map_err(|diagnostic| {
        if diagnostic.code == mujson_core::interop::COMPETING_JUMPS
            || diagnostic.code == RESOURCE_LIMIT
        {
            let index = diagnostic
                .pointer
                .strip_prefix("/music/routes/jump/")
                .and_then(|index| index.parse::<usize>().ok())
                .filter(|&i| i < jumps.len())
                .or_else(|| selectors.keys().next().copied())
                .expect("nonempty selectors");
            let code = if diagnostic.code == RESOURCE_LIMIT {
                XML_RESOURCE_LIMIT
            } else {
                code
            };
            at(jumps[index].node, code, diagnostic.message)
        } else {
            origins.source_error(diagnostic, jumps[0].node)
        }
    })
}

pub(crate) fn align(repeat_error: &'static str, ranges: &mut [Section<'_, '_>]) -> Result<()> {
    // A following backward repeat with no explicit start begins after the
    // preceding region, including that region's final ending.
    let mut previous_end = None;
    for section in ranges.iter_mut().filter(|section| !section.replaced) {
        if let Some(end) = previous_end.filter(|end| !section.print_start && *end >= section.start)
        {
            section.start = end + 1;
            if section.start > section.end {
                return Err(at(
                    section.source,
                    repeat_error,
                    "No measure remains after the preceding ending",
                ));
            }
        }
        previous_end = Some(section.end);
    }
    Ok(())
}

pub(crate) fn attach_endings<'a, 'i>(
    source_number: fn(Xml<'_, '_>, usize) -> String,
    mut closed: Vec<EndingClaim<'a, 'i>>,
    ranges: &mut [Section<'a, 'i>],
) -> Result<()> {
    closed.sort_by_key(|ending| ending.start);
    let mut groups = Vec::<Vec<EndingClaim<'a, 'i>>>::new();
    for ending in closed {
        if let Some(group) = groups.last_mut().filter(|group| {
            !ending.times.contains(&1)
                && group
                    .last()
                    .is_some_and(|last| last.end + 1 == ending.start)
        }) {
            group.push(ending);
        } else {
            groups.push(vec![ending]);
        }
    }
    for group in groups {
        let first = &group[0];
        let count = group
            .iter()
            .flat_map(|ending| ending.times.iter().copied())
            .max()
            .expect("nonempty ending times");
        let owner = ranges
            .iter()
            .position(|region| {
                !region.replaced
                    && region.endings.is_empty()
                    && region.start <= first.start
                    && group.iter().any(|ending| region.end == ending.end)
            })
            .ok_or_else(|| {
                let later = ranges
                    .iter()
                    .filter(|region| region.start <= first.start && region.end > first.end)
                    .min_by_key(|region| region.end);
                let (start, end) = (
                    source_number(first.source, first.start),
                    source_number(first.source, first.end),
                );
                let message = match later {
                    Some(region) => format!(
                        "The bracket of this ending stops with measure {end}, but the repeat goes back \
                         only after measure {} (line {}). It is not certain whether the measures between \
                         them belong to the ending; end the bracket at the repeat sign, or move the sign",
                        source_number(first.source, region.end),
                        xml::location(region.source).0
                    ),
                    None => format!(
                        "No repeat sign ends with this ending, in measure {start} to {end}, so it is not \
                         known when it is played"
                    ),
                };
                at(first.source, UNSUPPORTED_ENDING_WITHOUT_REPEAT, message)
            })?;
        for ending in &group {
            let mut backs = ranges
                .iter()
                .enumerate()
                .filter(|(_, range)| !range.replaced && range.end == ending.end);
            let back = backs.next();
            if ending.times.iter().any(|pass| *pass < count) != back.is_some()
                || backs.next().is_some()
            {
                let reason = if group.len() == 1 && ending.times.contains(&1) {
                    "MuJSON needs an ending for every pass, and no ending for the last pass follows \
                     this one"
                } else if back.is_some() {
                    "The repeat goes back after the last ending. Check which ending should play \
                     on the next pass"
                } else {
                    "No repeat sign goes back after this ending, although another pass follows it"
                };
                return Err(at(ending.source, INVALID_ROUTE_ENDING, reason));
            }
            if let Some((index, back)) = back {
                if back.counted && back.rounds != count || index != owner && back.print_start {
                    return Err(at(
                        ending.source,
                        INVALID_ROUTE_ENDING,
                        "The passes of this ending do not fit the repeat count, or another \
                         repeat starts between these endings",
                    ));
                }
                if index != owner {
                    ranges[index].replaced = true;
                }
            }
        }
        ranges[owner].end = group.last().expect("nonempty group").end;
        ranges[owner].endings = group;
    }
    Ok(())
}

pub(crate) fn emit_repeat(
    region: Section<'_, '_>,
    routes: &mut Routes,
    out: &mut Plan<'_>,
    names: &names::SourceNames<'_>,
    wings: Option<String>,
    print: impl Fn(&EndingClaim<'_, '_>, &str, &mut Appearance) -> Result<Option<String>>,
) -> Result<()> {
    let measures = [region.start, region.end].map(|index| {
        out.measures[index]
            .id
            .get_or_insert_with(|| measure_name(index, names))
            .clone()
    });
    let mut endings = Vec::new();
    for ending in region.endings {
        let node = ending.source;
        let measures = [ending.start, ending.end].map(|index| {
            out.measures[index]
                .id
                .get_or_insert_with(|| measure_name(index, names))
                .clone()
        });
        let text = print(&ending, &measures[0], out.appearance)?;
        out.origins.record(
            format!(
                "/music/routes/repeat/{}/endings/{}",
                routes.repeat.as_ref().map_or(0, Vec::len),
                endings.len()
            ),
            None,
            node,
        );
        endings.push(Ending::Counted(CountedEnding {
            measures,
            text,
            times: ending.times,
        }));
    }
    let rounds = (endings.is_empty() && region.rounds != mujson_core::DEFAULT_REPEAT_ROUNDS)
        .then_some(Rounds::Fixed(region.rounds));
    let derived_start = mujson_core::interop::default_repeat_print_start(region.start);
    if region.print_start != derived_start || wings.is_some() {
        push(
            &mut out.appearance.repeat,
            RepeatStyle {
                of: measures[0].clone(),
                end: measures[1].clone(),
                print_start: (region.print_start != derived_start).then_some(region.print_start),
                repeat_wings: wings,
                color: None,
                size: None,
            },
        );
    }
    out.origins.push(
        &mut routes.repeat,
        "/music/routes/repeat",
        Repeat {
            id: None,
            measures,
            signs: None,
            rounds,
            endings: (!endings.is_empty()).then_some(endings),
        },
        |_| None,
        region.source,
    );
    Ok(())
}

pub(crate) fn address(
    pos: Position,
    lengths: &[Rational],
    measures: &mut [Measure],
    names: &names::SourceNames<'_>,
) -> String {
    if lengths.get(pos.bar) == Some(&pos.at) {
        let id = measures[pos.bar]
            .id
            .get_or_insert_with(|| measure_name(pos.bar, names));
        format!("{id}@end")
    } else {
        pos.address(measures, names)
    }
}
