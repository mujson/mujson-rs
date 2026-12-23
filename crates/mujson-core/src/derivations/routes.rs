use super::*;
use crate::routes::{items, Edge, Repeat, RouteCut};
use crate::semantic::lyrics::{Passes, Rounds};
use crate::semantic::Head;
use crate::{CutSide, WrittenPosition};
use std::collections::BTreeSet;

fn address(input: &Inputs<'_>, repeat: &Repeat) -> [DerivationAddress; 2] {
    [input.measure(repeat.first), input.measure(repeat.last)]
}

fn repeat_address(input: &Inputs<'_>, i: usize) -> DerivationAddress {
    let repeat = &input.routes.repeats[i];
    let path = if input.routes.strophic == Some(i) {
        format!("/music/measures/{}", repeat.first)
    } else {
        repeat.pointer.clone()
    };
    input.address_as(
        &path,
        (input.routes.strophic == Some(i)).then_some(DerivationSubpart::StrophicRepeat),
    )
}

fn ending_address(input: &Inputs<'_>, repeat: &Repeat, index: usize) -> DerivationAddress {
    input.address(&format!("{}/endings/{index}", repeat.pointer))
}

fn cut_value(input: &Inputs<'_>, at: RouteCut) -> Value {
    json!({"measure_id": input.measure(at.measure), "offset": at.offset})
}

pub(super) fn route_play_order(input: &Inputs<'_>) -> Values {
    let model = input.routes;
    let measure = |i| input.measure(i);
    let repeat_id = |i| repeat_address(input, i);
    let jump_id = |i: usize| {
        let jump = &model.jumps[i];
        input.address(&jump.pointer)
    };
    let cut = |at| cut_value(input, at);
    let plan = model.printed();
    let visits: Vec<_> = plan
        .visits
        .iter()
        .enumerate()
        .map(|(i, v)| {
            json!([
                measure(v.measure),
                i + 1,
                v.ordinal,
                v.navigation_round,
                v.repeats
                    .iter()
                    .map(|pass| (repeat_id(pass.repeat), pass.counted))
                    .collect::<Vec<_>>(),
                v.repeats
                    .iter()
                    .map(|pass| pass.printed)
                    .collect::<Vec<_>>(),
                v.navigation_jump.map(jump_id),
                fraction(v.from),
                fraction(v.to)
            ])
        })
        .collect();
    let jumps: Vec<_> = plan
        .transitions
        .iter()
        .map(|t| {
            let (id, edge) = match t.edge {
                Edge::Jump(i) => (jump_id(i), if t.to.is_some() { "jump" } else { "stop" }),
                Edge::RepeatBack(i) => (repeat_id(i), "repeat"),
                Edge::EndingSkip { repeat, ending } => (
                    ending_address(input, &model.repeats[repeat], ending),
                    "ending",
                ),
            };
            json!([
                id,
                cut(t.from),
                t.to.map(cut),
                t.printed_pass,
                t.counted_pass,
                t.arrival,
                edge
            ])
        })
        .collect();
    let end = plan.transitions.last().and_then(|t| match (t.edge, t.to) {
        (Edge::Jump(i), None) => Some(jump_id(i)),
        _ => None,
    });
    vec![prediction(input.address(""), json!([visits, jumps, end]))]
}

fn repeats<'a>(input: &Inputs<'a>) -> impl Iterator<Item = (usize, &'a Repeat)> {
    let model = input.routes;
    model
        .repeats
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != model.strophic)
}

pub(super) fn repeat_rounds(input: &Inputs<'_>) -> Values {
    repeats(input)
        .map(|(i, repeat)| prediction(repeat_address(input, i), json!(repeat.rounds)))
        .collect()
}

pub(super) fn repeat_print_start(input: &Inputs<'_>) -> Values {
    repeats(input)
        .map(|(i, repeat)| {
            prediction(
                repeat_address(input, i),
                json!(crate::default_repeat_print_start(repeat.first)),
            )
        })
        .collect()
}

pub(super) fn repeat_returns(input: &Inputs<'_>) -> Values {
    repeats(input)
        .map(|(i, repeat)| {
            prediction(
                repeat_address(input, i),
                json!(repeat
                    .return_measures()
                    .map(|m| input.measure(m))
                    .collect::<Vec<_>>()),
            )
        })
        .collect()
}

pub(super) fn ending_line_end(input: &Inputs<'_>) -> Values {
    let returns: BTreeSet<_> = input
        .routes
        .repeats()
        .iter()
        .flat_map(Repeat::return_measures)
        .collect();
    repeats(input)
        .flat_map(|(_, repeat)| {
            repeat
                .endings
                .iter()
                .enumerate()
                .map(move |(j, ending)| (repeat, j, ending))
        })
        .map(|(repeat, j, ending)| {
            let heavy = input.document.music.measures[ending.last]
                .barlines
                .iter()
                .flatten()
                .any(|bar| {
                    bar.at.as_deref().is_none_or(|at| at == "end")
                        && matches!(
                            bar.style,
                            Some(
                                BarlineKind::LightLight
                                    | BarlineKind::LightHeavy
                                    | BarlineKind::HeavyLight
                                    | BarlineKind::HeavyHeavy
                            )
                        )
                });
            prediction(
                ending_address(input, repeat, j),
                json!(if heavy || returns.contains(&ending.last) {
                    "down"
                } else {
                    "none"
                }),
            )
        })
        .collect()
}

pub(super) fn strophic_repeat(input: &Inputs<'_>) -> Values {
    let model = input.routes;
    vec![prediction(
        input.address(""),
        json!(model.strophic.map(|i| {
            let repeat = &model.repeats[i];
            (address(input, repeat), repeat.rounds)
        })),
    )]
}

/// The default passes of each syllable; "every pass" gives the passes, in its
/// place, on which the printed reading reaches its note.
pub(super) fn lyric_round(input: &Inputs<'_>) -> Values {
    let (index, model) = (input.index(), input.routes);
    let rounds = Rounds::new(input.document, index, model.containing());
    let mut values = Vec::new();
    for (part, i, line) in input.document.lyric_records() {
        let path = crate::input::child(&crate::input::child("/lyrics", part), i);
        for (word, syllable, row) in line.syllables() {
            let note = Head::named(index, &row.note_id).expect("checked syllable");
            let passes = match rounds.default(part, i, note) {
                Passes::Every => {
                    let at = note.cut();
                    let owner = model.owner_of(None, at, index);
                    model.printed().reachable_passes(at, owner, true)
                }
                Passes::Only(passes) => passes,
            };
            emit(
                &mut values,
                input.address(&format!("{path}/words/{word}/{syllable}")),
                passes,
            );
        }
    }
    values
}

fn pass_sets(
    input: &Inputs<'_>,
    mut predict: impl FnMut(Option<&[String; 2]>, RouteCut, bool) -> Value,
) -> Values {
    let index = input.index();
    let mut values = Vec::new();
    let mut pass_set = |name, of, at, onset| emit(&mut values, name, predict(of, at, onset));
    for (measure, _, item) in items(index) {
        pass_set(
            input.address(&item.pointer),
            input.rhythm(item).passes().1,
            RouteCut {
                measure,
                offset: item.onset,
            },
            true,
        );
    }
    for (measure, bar) in input.document.music.measures.iter().enumerate() {
        for row in bar.directions.iter().flat_map(Directions::records) {
            let path = format!(
                "/music/measures/{measure}/directions/{}/{}",
                row.kind, row.row
            );
            pass_set(
                input.address(&path),
                row.of,
                index.cut_in_measure(measure, row.at),
                false,
            );
        }
    }
    for (i, row) in input
        .document
        .music
        .spans
        .iter()
        .flat_map(|spans| spans.hairpin.iter().flatten())
        .enumerate()
    {
        let path = crate::input::child("/music/spans/hairpin", i);
        pass_set(
            input.address(&path),
            row.of.as_ref(),
            index.cut(&row.from).unwrap().into(),
            false,
        );
    }
    for (i, row) in input.document.music.omissions.iter().flatten().enumerate() {
        let path = crate::input::child("/music/omissions", i);
        let (at, of) = match row {
            Omission::Range(row) => (index.cut(&row.from), row.of.as_ref()),
            Omission::Heads(row) => (
                row.heads
                    .iter()
                    .filter_map(|name| index.written_position(name))
                    .min(),
                row.of.as_ref(),
            ),
        };
        if let Some(at) = at {
            // An omission counts its passes at the incoming side of its start.
            let at = RouteCut::from(at).incoming(index);
            pass_set(input.address(&path), of, at, true);
        }
    }
    values
}

pub(super) fn pass_set_of(input: &Inputs<'_>) -> Values {
    let model = input.routes;
    // The repeat whose passes an omitted `of` counts: the innermost repeat at
    // the anchor, a derived strophic repeat included. Only a written repeat
    // can be written as `of`.
    pass_sets(input, |_, at, _| {
        let owner = model.containing_repeats(at.measure).last().copied();
        json!(owner.map(|i| address(input, &model.repeats[i])))
    })
}

pub(super) fn pass_set_times(input: &Inputs<'_>) -> Values {
    let model = input.routes;
    pass_sets(input, |of, at, onset| {
        json!(model
            .printed()
            .reachable_passes(at, model.owner_of(of, at, input.index()), onset))
    })
}

fn ossias<'a>(input: &Inputs<'a>) -> impl Iterator<Item = &'a crate::Ossia> {
    input.routes.ossias().groups().iter()
}

pub(super) fn ossia_range(input: &Inputs<'_>) -> Values {
    let cut =
        |at: RouteCut| json!({"measure": input.measure(at.measure), "offset": fraction(at.offset)});
    ossias(input)
        .map(|ossia| {
            prediction(
                input.address(&ossia.pointer),
                json!([cut(ossia.from), cut(ossia.to)]),
            )
        })
        .collect()
}

pub(super) fn ossia_main_voices(input: &Inputs<'_>) -> Values {
    ossias(input)
        .map(|ossia| {
            prediction(
                input.address(&ossia.pointer),
                json!(ossia.default_main_voices()),
            )
        })
        .collect()
}

pub(super) fn ossia_staff_context(input: &Inputs<'_>) -> Values {
    let model = input.routes.ossias();
    let mut values = Vec::new();
    for ossia in ossias(input) {
        for (i, staff) in ossia.staves.iter().enumerate() {
            let Some(staff) = staff.id.as_deref() else {
                continue;
            };
            for (end, at) in [(false, ossia.from), (true, ossia.to)] {
                let position = WrittenPosition::from(at).with_side(CutSide::Main);
                if let Some(context) = model.staff_context(staff, position, input.index()) {
                    let Value::Array(mut context) = crate::ossia::context_value(context) else {
                        unreachable!()
                    };
                    context.insert(0, cut_value(input, at));
                    emit(
                        &mut values,
                        input.address_as(
                            &format!("{}/staves/{i}", ossia.pointer),
                            Some(DerivationSubpart::OssiaBoundary { end }),
                        ),
                        context,
                    );
                }
            }
        }
    }
    values
}
