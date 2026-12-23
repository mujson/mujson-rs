use super::{
    topology::Topology,
    walk::{Switches, WalkBudget},
    *,
};
use crate::codes::*;
use crate::{input::child, schema, Document, ItemKind, Rational};

#[derive(Debug)]
pub(crate) struct Omission {
    pub(super) id: Option<String>,
    pub(super) pointer: String,
    pub(super) from: RouteCut,
    to: RouteCut,
    pub(super) times: Option<Numbers>,
    pub(super) repeat: Option<usize>,
    pub(super) heads: BTreeSet<crate::index::HeadId>,
}

impl Omission {
    pub(super) fn choice(&self, ordinal: usize) -> ChoicePoint {
        ChoicePoint {
            id: self.id.clone(),
            pointer: self.pointer.clone(),
            kind: ChoiceKind::Omission(ordinal),
            from: self.from,
            to: self.to,
            times: self.times.clone(),
            repeat: self.repeat,
        }
    }
}

pub(super) fn omissions(
    document: &Document,
    repeats: &[Repeat],
    ctx: &Context<'_>,
) -> Result<Vec<Omission>> {
    let music = &document.music;
    let index = &ctx.index;
    let mut result = Vec::new();
    for (i, row) in music.omissions.iter().flatten().enumerate() {
        let pointer = child("/music/omissions", i);
        let invalid = |message| Diagnostic::error(INVALID_CHOICE, &pointer, message);
        let mut heads = BTreeSet::new();
        let mut first = None::<RouteCut>;
        let mut last = None::<RouteCut>;
        let mut voices = BTreeSet::new();
        let (id, times, of, signs) = if let schema::Omission::Range(row) = row {
            let from = RouteCut::from(index.cut(&row.from).unwrap());
            let to = RouteCut::from(index.cut(&row.to).unwrap());
            let (start, end) = (from.joined(index), to.joined(index));
            let selected: BTreeSet<_> = row.voices.iter().map(String::as_str).collect();
            if selected.len() != row.voices.len()
                || selected.iter().any(|name| {
                    let staff = voice_staff(document, index, name);
                    index.name(staff).unwrap().kind != RecordKind::Staff
                })
            {
                return Err(invalid(
                    "An omission range requires distinct ordinary voices",
                ));
            }
            if start >= end {
                return Err(invalid("An omission requires positive duration"));
            }
            if selected.len() > 1
                && [from, to].iter().any(|at| {
                    at.offset != Rational::ZERO && at.offset != index.measures()[at.measure].length
                })
            {
                return Err(invalid(
                    "A multi-voice omission requires measure boundaries",
                ));
            }
            for measure in from.measure..=to.measure {
                for voice in &index.measures()[measure].voices {
                    if !selected.contains(voice.name.as_str()) {
                        continue;
                    }
                    for item in &voice.items {
                        if item.grace.is_some() || item.kind == ItemKind::Space {
                            continue;
                        }
                        let a = RouteCut {
                            measure,
                            offset: item.onset,
                        }
                        .joined(index);
                        let b = RouteCut {
                            measure,
                            offset: item.end,
                        }
                        .joined(index);
                        if [start, end].into_iter().any(|cut| a < cut && cut < b) {
                            return Err(invalid("The range would split a measured item or tuplet"));
                        }
                        if start <= a && a < end {
                            for head in &item.heads {
                                if sounding(head.kind, head.cue) {
                                    heads.insert(head.id);
                                }
                            }
                        }
                    }
                    voices.insert(voice.name.as_str());
                }
            }
            first = Some(from);
            last = Some(to);
            (&row.id, &row.times, &row.of, &row.signs)
        } else if let schema::Omission::Heads(row) = row {
            for name in &row.heads {
                let entry = index.name(name).unwrap();
                let Some(at) = index.written_position(name) else {
                    return Err(invalid("Expected a measured head"));
                };
                let head = document.head_at(&entry.pointer).expect("indexed head");
                let indexed = crate::semantic::Head::named(index, name).expect("indexed head");
                if at.grace.is_some()
                    || !sounding(entry.kind, head.cue)
                    || index.names().any(|(_, staff)| {
                        staff.kind == RecordKind::OssiaStaff && Some(staff.ordinal) == at.staff
                    })
                    || !heads.insert(indexed.head.id)
                {
                    return Err(invalid(
                        "Expected distinct sounding heads of an ordinary voice",
                    ));
                }
                let voice = index.measures()[at.measure]
                    .voices
                    .iter()
                    .find(|voice| Some(index.rank(&voice.name)) == at.voice)
                    .unwrap();
                if index.names().any(|(_, staff)| {
                    staff.kind == RecordKind::OssiaStaff && staff.ordinal == voice.staff
                }) {
                    return Err(invalid("Omission heads must belong to an ordinary voice"));
                }
                voices.insert(voice.name.as_str());
                let (a, b) = (
                    RouteCut::from(at),
                    RouteCut::from(index.written_end(name).unwrap()),
                );
                first = Some(first.map_or(a, |first| first.min(a)));
                last = Some(last.map_or(b, |last| last.max(b)));
            }
            if voices.len() != 1 {
                return Err(invalid("Omission heads must belong to a single voice"));
            }
            (&row.id, &row.times, &row.of, &row.signs)
        } else {
            unreachable!("omission record kind");
        };
        let (Some(from), Some(to)) = (first, last) else {
            return Err(invalid("Missing omission range"));
        };
        if heads.is_empty() {
            return Err(invalid("An omission requires at least one sounding head"));
        }
        for tremolo in music
            .spans
            .iter()
            .flat_map(|spans| spans.tremolo.iter().flatten())
        {
            let Some(to) = tremolo.to.as_deref() else {
                continue;
            };
            let from = tremolo.from.as_str();
            let omitted = [from, to].map(|name| {
                crate::semantic::Head::named(index, name)
                    .is_some_and(|head| head.item.heads.iter().any(|head| heads.contains(&head.id)))
            });
            if omitted[0] != omitted[1] {
                return Err(invalid("An omission cannot split a measured tremolo"));
            }
        }
        let repeat = if let Some(of) = of {
            let [a, b] = index.measure_range(of);
            Some(
                repeats
                    .iter()
                    .position(|repeat| {
                        [repeat.first, repeat.last] == [a, b]
                            && repeat.range(index)[0].joined(index) <= from.joined(index)
                            && to.joined(index) <= repeat.range(index)[1].joined(index)
                    })
                    .ok_or_else(|| {
                        invalid("The selected repeat must contain the entire omission")
                    })?,
            )
        } else {
            repeats.iter().rposition(|repeat| {
                (repeat.first..=repeat.last).contains(&from.incoming(index).measure)
            })
        };
        let signs = signs.as_deref().unwrap_or_default();
        if signs.is_empty() {
            for head in &heads {
                let indexed = crate::semantic::Head::indexed(index, *head);
                let name = document
                    .head_at(&indexed.head.pointer)
                    .and_then(|row| row.id);
                let appearance = document.appearance.as_ref();
                let head_pin = name.and_then(|name| {
                    appearance?
                        .notehead
                        .as_ref()?
                        .iter()
                        .find(|pin| pin.of == name)
                });
                let size = head_pin.and_then(|row| row.size).or_else(|| {
                    let name = name?;
                    appearance?
                        .event
                        .as_ref()?
                        .iter()
                        .find(|row| row.of == name)?
                        .size
                });
                let size = matches!(
                    size,
                    Some(crate::schema::NotationSize::Cue | crate::schema::NotationSize::GraceCue)
                );
                let brackets = head_pin.is_some_and(|pin| pin.bracketed.is_some());
                if !size && !brackets {
                    return Err(invalid(
                        "An omission without signs needs explicit small or bracketed heads",
                    ));
                }
            }
        } else {
            check_signs(document, index, signs, from, to, &pointer, |scope| {
                let entry = index.name(scope);
                voices.iter().any(|voice| {
                    let owner = index.name(voice).unwrap();
                    entry.is_some_and(|entry| {
                        entry.part == owner.part
                            && match entry.kind {
                                RecordKind::Voice => *voice == scope,
                                RecordKind::Staff => voice_staff(document, index, voice) == scope,
                                _ => true,
                            }
                    })
                })
            })?;
        }
        result.push(Omission {
            id: id.clone(),
            pointer,
            from,
            to,
            times: times.as_ref().map(|times| times.iter().copied().collect()),
            repeat,
            heads,
        });
    }
    Ok(result)
}

fn voice_staff<'a>(document: &'a Document, index: &Index, name: &str) -> &'a str {
    let owner = index.name(name).expect("checked voice");
    document.music.parts[owner.part.unwrap()]
        .voices
        .iter()
        .find(|row| row.id.as_deref() == Some(name))
        .expect("declared voice")
        .staff
        .as_str()
}

fn sounding(kind: RecordKind, cue: bool) -> bool {
    matches!(kind, RecordKind::Note | RecordKind::Unpitched) && !cue
}

fn check_signs(
    document: &Document,
    index: &Index,
    signs: &[String],
    from: RouteCut,
    to: RouteCut,
    pointer: &str,
    permits: impl Fn(&str) -> bool,
) -> Result<()> {
    for name in signs {
        let sign = index.name(name).unwrap();
        let ordinal = sign
            .pointer
            .rsplit('/')
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let (a, b, scope) = if sign.kind == RecordKind::Text {
            let measure: usize = sign.pointer.split('/').nth(3).unwrap().parse().unwrap();
            let row = &document.music.measures[measure]
                .directions
                .as_ref()
                .unwrap()
                .text
                .as_ref()
                .unwrap()[ordinal];
            let at = index.cut_in_measure(measure, row.at.as_deref());
            (at, at, Some(row.staff.as_str()))
        } else {
            let row = &document
                .music
                .spans
                .as_ref()
                .unwrap()
                .line
                .as_ref()
                .unwrap()[ordinal];
            (
                index.cut(&row.from).unwrap().into(),
                index.cut(&row.to).unwrap().into(),
                row.scope.as_deref(),
            )
        };
        if a.joined(index) > to.joined(index)
            || b.joined(index) < from.joined(index) && a.measure + 1 < from.measure
            || scope.is_some_and(|scope| !permits(scope))
        {
            return Err(Diagnostic::error(
                INVALID_CHOICE,
                pointer,
                "Signs must be associated with this choice",
            ));
        }
    }
    Ok(())
}

impl Topology {
    pub(super) fn validate_choices(
        &self,
        document: &Document,
        points: &[ChoicePoint],
        ctx: &mut Context<'_>,
    ) -> Result<()> {
        let index = &ctx.index;
        let mut last_end = None;
        let mut non_ossia_end = None;
        for point in points {
            let from = point.from.joined(index);
            let to = point.to.joined(index);
            let ossia = matches!(point.kind, ChoiceKind::Ossia(_));
            let previous = if ossia { non_ossia_end } else { last_end };
            if previous.is_some_and(|end| from < end) {
                let error = Diagnostic::error(
                    INVALID_CHOICE,
                    &point.pointer,
                    "The choice overlaps another choice",
                );
                ctx.diagnostics.push(error);
                return Ok(());
            }
            last_end = last_end.max(Some(to));
            if !ossia {
                non_ossia_end = non_ossia_end.max(Some(to));
            }
        }
        for point in points {
            let invalid = |code, message| Diagnostic::error(code, &point.pointer, message);
            match point.kind {
                ChoiceKind::OptionalJump(i) => {
                    let interior = |at| point.from < at && at < point.to;
                    if point.from.joined(index) >= point.to.joined(index) {
                        return Err(invalid(
                            INVALID_CHOICE,
                            "An optional cut requires positive written duration",
                        ));
                    }
                    let cuts = [point.from, point.to];
                    if cuts.iter().any(|cut| {
                        index.measures()[cut.measure]
                            .voices
                            .iter()
                            .flat_map(|voice| &voice.items)
                            .any(|item| {
                                item.onset < cut.offset
                                    && cut.offset < item.end
                                    && item.kind != ItemKind::Space
                            })
                    }) || document
                        .music
                        .spans
                        .iter()
                        .flat_map(|spans| spans.tremolo.iter().flatten())
                        .any(|row| {
                            let Some(to) = row.to.as_deref() else {
                                return false;
                            };
                            let (Some(a), Some(b), Some(c), Some(d)) = (
                                index.written_position(&row.from),
                                index.written_position(to),
                                index.written_end(&row.from),
                                index.written_end(to),
                            ) else {
                                return false;
                            };
                            let bounds = [
                                RouteCut::from(a.min(b)).joined(index),
                                RouteCut::from(c.max(d)).joined(index),
                            ];
                            cuts.iter().any(|cut| {
                                bounds[0] < cut.joined(index) && cut.joined(index) < bounds[1]
                            })
                        })
                    {
                        return Err(invalid(
                            CHOICE_SPLITS_ITEM,
                            "An optional cut splits a measured item or tremolo",
                        ));
                    }
                    if self.repeats.iter().any(|repeat| {
                        repeat.range(index).into_iter().any(interior)
                            || repeat.endings.iter().any(|ending| {
                                [
                                    RouteCut::start(ending.first),
                                    RouteCut::end(index, ending.last),
                                ]
                                .into_iter()
                                .any(interior)
                            })
                    }) || self
                        .jumps
                        .iter()
                        .enumerate()
                        .any(|(j, jump)| i != j && interior(jump.from))
                    {
                        return Err(invalid(
                            CHOICE_CROSSES_ROUTE,
                            "The optional cut crosses a route boundary",
                        ));
                    }
                }
                ChoiceKind::OpenRepeat(i) => {
                    let repeat = &self.repeats[i];
                    if repeat
                        .endings
                        .first()
                        .is_some_and(|ending| ending.first == repeat.first)
                    {
                        return Err(invalid(
                            EMPTY_LOOP_BODY,
                            "An open repeat requires a positive common body",
                        ));
                    }
                    if self.repeats.iter().enumerate().any(|(j, repeat)| {
                        j != i
                            && repeat.first <= point.to.measure
                            && point.from.measure <= repeat.last
                    }) {
                        return Err(invalid(
                            NESTED_OPEN_REPEAT,
                            "An open repeat cannot overlap another repeat",
                        ));
                    }
                    // No jump leaves from, arrives at or passes over any cut
                    // of the repeat, its start and end included: the repeat
                    // is entered once, at its start, by moving forward.
                    if self.jumps.iter().any(|jump| {
                        let to = jump
                            .to
                            .unwrap_or_else(|| RouteCut::end(index, index.measures().len() - 1));
                        jump.from.min(to) <= point.to && point.from <= jump.from.max(to)
                    }) {
                        return Err(invalid(
                            OPEN_REPEAT_NAVIGATION,
                            "Route control enters, leaves or bypasses the open repeat",
                        ));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The checked readings (choices, Section 1.2): every combination of all choice
    /// points. Returns the routes of the combinations of route choices other
    /// than the printed one, and every combination of content choices (the
    /// defaults first). The number of combinations is checked against
    /// [`MAX_CHOICE_COMBINATIONS`] before any reading is walked.
    pub(super) fn combinations(
        &self,
        document: &Document,
        model: &RouteModel,
        ctx: &mut Context<'_>,
    ) -> Result<(Vec<SwitchedRoute>, Vec<Vec<ChoiceKind>>)> {
        if !ctx.diagnostics.is_empty() || model.choices.is_empty() {
            return Ok((vec![], vec![vec![]]));
        }
        let index = &ctx.index;
        let limit = |point: &ChoicePoint| {
            Diagnostic::error(
                RESOURCE_LIMIT,
                &point.pointer,
                "The choice points have more combinations than can be checked",
            )
        };
        // The options of each choice point; `None` is its default.
        let mut options = Vec::new();
        let mut content = Vec::new();
        let mut combinations = 1usize;
        for point in &model.choices {
            let switches: Vec<Option<u32>> = match point.kind {
                ChoiceKind::OptionalJump(_) | ChoiceKind::Ossia(_) | ChoiceKind::Omission(_) => {
                    vec![None, Some(0)]
                }
                ChoiceKind::OptionalRepeat(_) => vec![None, Some(1)],
                ChoiceKind::OpenRepeat(i) => {
                    let maximum = largest_comparison(document, index, point, self, i);
                    // The counts up to M + 3 stand for every count (choices, Section 4).
                    let saturated = maximum
                        .checked_add(3)
                        .filter(|&n| n as usize <= MAX_CHOICE_COMBINATIONS)
                        .ok_or_else(|| limit(point))?;
                    std::iter::once(None)
                        .chain((1..=saturated).filter(|&n| n != 2).map(Some))
                        .collect()
                }
            };
            combinations = combinations
                .checked_mul(switches.len())
                .filter(|&n| n <= MAX_CHOICE_COMBINATIONS)
                .ok_or_else(|| limit(point))?;
            if point.changes_route() {
                options.push((point.kind, switches));
            } else {
                content.push(point.kind);
            }
        }
        let heads = index
            .measures()
            .iter()
            .map(|bar| {
                bar.voices
                    .iter()
                    .flat_map(|v| &v.items)
                    .map(|item| item.heads.len())
                    .sum::<usize>()
                    .max(1)
            })
            .collect::<Vec<_>>();
        if combinations.saturating_mul(heads.iter().sum()) > PROOF_BUDGET {
            return Err(Diagnostic::error(
                RESOURCE_LIMIT,
                &model.choices[0].pointer,
                "The checked readings exceed the expanded validation budget",
            ));
        }
        let routes = options
            .iter()
            .map(|(_, values)| values.len())
            .product::<usize>();
        let mut budget = WalkBudget::new(Some(&heads));
        let mut alternatives = Vec::with_capacity(routes - 1);
        for combination in 1..routes {
            let mut rest = combination;
            let mut switches = Switches::default();
            let mut taken = Vec::new();
            for (kind, values) in &options {
                let value = values[rest % values.len()];
                rest /= values.len();
                let Some(value) = value else { continue };
                match *kind {
                    ChoiceKind::OptionalJump(i) => {
                        switches.jumps.insert(i);
                    }
                    ChoiceKind::OptionalRepeat(i) | ChoiceKind::OpenRepeat(i) => {
                        switches.repeats.insert(i, value);
                    }
                    _ => unreachable!("route choice"),
                }
                taken.push(RouteSwitch {
                    kind: *kind,
                    rounds: (!matches!(kind, ChoiceKind::OptionalJump(_))).then_some(value),
                });
            }
            let reading = self.walk_with_passes(index, &switches, &BTreeMap::new(), &mut budget)?;
            alternatives.push((taken, reading));
        }
        // Content combinations by binary counting; bit k switches `content[k]`.
        let subsets = (0..1usize << content.len())
            .map(|bits| {
                content
                    .iter()
                    .enumerate()
                    .filter(|&(k, _)| bits >> k & 1 == 1)
                    .map(|(_, &kind)| kind)
                    .collect()
            })
            .collect();
        Ok((alternatives, subsets))
    }
}

pub(super) fn check_repeat_signs(
    document: &Document,
    ctx: &mut Context<'_>,
    point: &ChoicePoint,
) -> Result<()> {
    let ordinal = point
        .pointer
        .rsplit('/')
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let signs = document
        .music
        .routes
        .as_ref()
        .unwrap()
        .repeat
        .as_ref()
        .unwrap()[ordinal]
        .signs
        .as_deref()
        .unwrap_or_default();
    if signs.is_empty() {
        return Err(Diagnostic::error(
            INVALID_CHOICE,
            &point.pointer,
            "Variable repeats require printed signs",
        ));
    }
    if let Err(error) = check_signs(
        document,
        &ctx.index,
        signs,
        point.from,
        point.to,
        &point.pointer,
        |_| true,
    ) {
        ctx.diagnostics.push(error);
    }
    Ok(())
}

/// *M* of choices, Section 1.1: the largest pass number written in a `times` whose
/// anchor lies in the open repeat and that counts the passes of this repeat.
/// Omissions need no mention: one inside the repeat overlaps it and is refused.
fn largest_comparison(
    document: &Document,
    index: &Index,
    point: &ChoicePoint,
    topology: &Topology,
    repeat: usize,
) -> u32 {
    let repeat = &topology.repeats[repeat];
    let mut largest = 0;
    let mut consider =
        |times: Option<&[u32]>, of: Option<&[String; 2]>, at: RouteCut, default: u32| {
            if point.from <= at
                && at <= point.to
                && of.is_none_or(|of| index.measure_range(of) == [repeat.first, repeat.last])
            {
                largest = largest.max(
                    times
                        .and_then(|times| times.last().copied())
                        .unwrap_or(default),
                );
            }
        };
    for (measure, _, item) in super::items(index) {
        let (times, of) = document.rhythm_at(&item.pointer).unwrap().passes();
        consider(
            times,
            of,
            RouteCut {
                measure,
                offset: item.onset,
            },
            0,
        );
    }
    for (measure, bar) in document.music.measures.iter().enumerate() {
        for row in bar.directions.iter().flat_map(schema::Directions::records) {
            consider(row.times, row.of, index.cut_in_measure(measure, row.at), 0);
        }
    }
    for row in document
        .music
        .spans
        .iter()
        .flat_map(|spans| spans.hairpin.iter().flatten())
    {
        consider(
            row.times.as_deref(),
            row.of.as_ref(),
            index.cut(&row.from).unwrap().into(),
            0,
        );
    }
    let rounds = crate::semantic::lyrics::Rounds::new(document, index, &topology.containing);
    for (part, i, line) in document.lyric_records() {
        for head in crate::semantic::lyrics::singable(line, index) {
            let pass = rounds.of(part, i, head).largest();
            consider(None, line.of.as_ref(), head.cut(), pass);
        }
    }
    largest
}
