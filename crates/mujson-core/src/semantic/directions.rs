use crate::codes::*;
use crate::decode::{Context, Result, Wire};
use crate::order::string;
use crate::path::Path;
use crate::printed_text::{
    dynamic_mismatch, ending_text_mismatch, route_text_mismatch, PrintedText,
};
use crate::{message, Fault, RouteModel};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
type Fields = Map<String, Value>;

pub(crate) fn inscription(
    kind: crate::schema::RecordClass,
    fields: &mut Fields,
    path: &Path,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let text = string(fields, "text").map(|text| PrintedText::parse(text).expect("checked text"));
    let returns = fields.contains_key("return_to");
    let automatic = if kind == crate::schema::RecordClass::Dynamic {
        fields.contains_key("value")
    } else {
        fields.contains_key("bpm") || fields.contains_key("equals")
    };
    if kind == crate::schema::RecordClass::Tempo {
        for field in ["beat", "equals"] {
            let dots = |s: &str| s.len() - s.trim_end_matches('.').len();
            if let Some(value) = string(fields, field).filter(|value| dots(value) > 2) {
                let message = format!(
                    "The note value {} has {} dots. In a metronome mark it has at most 2.",
                    message::quote(value),
                    dots(value)
                );
                ctx.report(Fault::new(
                    INVALID_SCORE_TEMPO_POINT,
                    path.field(field),
                    message,
                ));
            }
        }
    }
    let code = if kind == crate::schema::RecordClass::Dynamic {
        INVALID_DIRECTION
    } else {
        INVALID_SCORE_TEMPO_POINT
    };
    let dynamic = kind == crate::schema::RecordClass::Dynamic;
    let contradiction = if returns && automatic {
        Some(if dynamic {
            "A dynamic has either \"value\" or \"return_to\", and this one has both."
        } else {
            "A tempo with \"return_to\" takes its speed from the tempo it names. It cannot have \
             \"bpm\" or \"equals\"."
        })
    } else if returns && text.is_none() {
        Some("\"text\" is missing. A return needs the printed words, such as \"a tempo\".")
    } else if !returns && !automatic && dynamic {
        Some("This dynamic has no \"value\", such as \"mf\", and no \"return_to\". It needs one of them.")
    } else if !returns && !automatic && text.is_none() {
        Some("This tempo is empty. It needs \"bpm\", \"equals\" or \"text\".")
    } else if !dynamic && fields.contains_key("bpm") && fields.contains_key("equals") {
        Some("A metronome mark has either \"bpm\" or \"equals\", and this one has both.")
    } else if !dynamic && fields.contains_key("beat") && !automatic {
        Some("\"beat\" is the note value that \"bpm\" or \"equals\" measures, and neither is written.")
    } else {
        None
    };
    if let Some(message) = contradiction {
        return Err(Fault::new(code, path, message));
    }
    if let Some(text) = text {
        let text_path = path.field("text");
        if text.has_auto() && !automatic {
            let why = if dynamic {
                "a dynamic without \"value\" has none"
            } else {
                "a tempo without \"bpm\" or \"equals\" has none"
            };
            return Err(crate::scalar::no_default_text(&text_path, why));
        }
        if text.is_auto() {
            fields.shift_remove("text");
            crate::scalar::default_text(&text_path, ctx);
        } else if kind == crate::schema::RecordClass::Tempo && automatic && !text.has_auto() {
            return Err(Fault::new(
                code,
                &text_path,
                "This tempo has a metronome mark, and its text does not show it. Write \"${auto}\" in the \
                 text where the mark is printed.",
            ));
        }
    }
    Ok(())
}

pub(crate) fn figure(fields: &mut Fields, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
    if fields.is_empty() {
        return Err(Fault::new(
            INVALID_FIGURED_BASS,
            path,
            format!(
                "This figure is empty. Write at least one of {}.",
                message::join(
                    crate::schema::Figure::FIELDS
                        .iter()
                        .map(|field| message::quote(field)),
                    "and"
                )
            ),
        ));
    }
    let prefix = string(fields, "prefix").unwrap_or_default();
    let suffix = string(fields, "suffix").unwrap_or_default();
    let left = prefix.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let right = suffix.len()
        - suffix
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    if left != prefix.len() || right != 0 {
        let number = format!(
            "{}{}{}",
            &prefix[left..],
            string(fields, "number").unwrap_or_default(),
            &suffix[..right]
        );
        let prefix = prefix[..left].to_owned();
        let suffix = suffix[right..].to_owned();
        for (key, value) in [("prefix", prefix), ("number", number), ("suffix", suffix)] {
            if value.is_empty() {
                fields.shift_remove(key);
            } else {
                fields.insert(key.into(), Value::String(value));
            }
        }
        ctx.notice(
            "equivalent_spelling",
            path,
            format_args!(
                "Digits next to the number belong to it. The canonical form writes them in \
                 \"number\" and not in \"prefix\" or \"suffix\"."
            ),
        );
    }
    Ok(())
}

/// Compare printed texts with the values of their records (canonical, Section 5.3).
/// Runs once, on the canonical text and value, so that a document and its
/// canonical form give the same notices.
pub(crate) fn compare_texts(document: &crate::Document, ctx: &mut Context<'_>) {
    use crate::schema::Ending;
    const KIND: &str = "printed_text_value_mismatch";
    let routes = document.music.routes.as_ref();
    for (i, row) in routes
        .iter()
        .flat_map(|r| r.repeat.iter().flatten())
        .enumerate()
    {
        for (j, ending) in row.endings.iter().flatten().enumerate() {
            let Ending::Counted(ending) = ending else {
                continue;
            };
            if ending
                .text
                .as_ref()
                .is_some_and(|text| ending_text_mismatch(text, &ending.times))
            {
                ctx.measure = Some(ending.measures[0].clone());
                ctx.notice(
                    KIND,
                    format!("/music/routes/repeat/{i}/endings/{j}/text"),
                    format_args!(
                        "The printed text {} names other passes than \"times\": this ending is \
                         played on {}.",
                        message::quote(ending.text.as_deref().unwrap_or_default()),
                        message::passes(ending.times.iter().copied())
                    ),
                );
                ctx.measure = None;
            }
        }
    }
    for (i, row) in routes
        .iter()
        .flat_map(|r| r.jump.iter().flatten())
        .enumerate()
    {
        if row
            .text
            .as_ref()
            .is_some_and(|text| route_text_mismatch(text, &row.to))
        {
            let to = match &row.to {
                crate::schema::JumpDestination::Boundary(crate::schema::ScoreBoundary::Start) => {
                    "to the start"
                }
                crate::schema::JumpDestination::Boundary(crate::schema::ScoreBoundary::End) => {
                    "to the end"
                }
                crate::schema::JumpDestination::Target(_) => "to a target",
            };
            ctx.notice(
                KIND,
                format!("/music/routes/jump/{i}/text"),
                format_args!(
                    "The printed text {} is the usual one of another jump. This one goes {to}.",
                    message::quote(row.text.as_deref().unwrap_or_default())
                ),
            );
        }
    }
    for (m, bar) in document.music.measures.iter().enumerate() {
        let Some(directions) = &bar.directions else {
            continue;
        };
        ctx.measure.clone_from(&bar.id);
        for (i, row) in directions.dynamic.iter().flatten().enumerate() {
            let mismatch = row.text.as_deref().zip(row.value.as_deref());
            if mismatch.is_some_and(|(text, value)| {
                PrintedText::parse(text).is_ok_and(|text| dynamic_mismatch(&text, value))
            }) {
                ctx.notice(
                    KIND,
                    format!("/music/measures/{m}/directions/dynamic/{i}/text"),
                    format_args!(
                        "The printed text {} shows another dynamic than the value {}.",
                        message::quote(row.text.as_deref().unwrap_or_default()),
                        message::quote(row.value.as_deref().unwrap_or_default())
                    ),
                );
            }
        }
        for (i, row) in directions.harmony.iter().flatten().enumerate() {
            if row
                .text
                .as_ref()
                .is_some_and(|text| harmony_mismatch(text, &row.value))
            {
                ctx.notice(
                    KIND,
                    format!("/music/measures/{m}/directions/harmony/{i}/text"),
                    format_args!(
                        "The printed text {} reads as another chord than the value {}.",
                        message::quote(row.text.as_deref().unwrap_or_default()),
                        message::quote(&row.value)
                    ),
                );
            }
        }
    }
    ctx.measure = None;
}

fn harmony_mismatch(text: &str, value: &str) -> bool {
    use crate::harmony::ChordSymbol;
    use crate::printed_text::PrintRun;
    // One bracket pair around the whole text is appearance, not part of the
    // symbol; an unnamed chord keeps it in the text.
    let mut label = PrintedText::parse(text).expect("checked text");
    label.take_brackets();
    let mut characters = String::new();
    for run in label.runs() {
        match run {
            PrintRun::Text { text, .. } => characters.push_str(text),
            PrintRun::Glyph(glyph) => characters.push(glyph.codepoint),
            PrintRun::Auto => return false,
        }
    }
    ChordSymbol::parse(&characters).is_some_and(|chord| Some(chord) != ChordSymbol::parse(value))
}

pub(crate) fn returns(document: &crate::Document, routes: &RouteModel, ctx: &mut Context<'_>) {
    let index = &ctx.index;
    let mut states = BTreeMap::new();
    for bar in &document.music.measures {
        for row in bar
            .directions
            .iter()
            .flat_map(crate::schema::Directions::records)
        {
            if let Some(id) = row.id {
                states.insert(id, row);
            }
        }
    }
    for (measure, bar) in document.music.measures.iter().enumerate() {
        for row in bar
            .directions
            .iter()
            .flat_map(crate::schema::Directions::records)
        {
            let Some(target) = row.return_to else {
                continue;
            };
            let (kind, i) = (row.kind, row.row);
            let name = index.name(target).expect("checked state reference");
            let previous = &states[target];
            let from: crate::RouteCut = index
                .written_position(target)
                .expect("indexed direction")
                .into();
            let at = index.cut_in_measure(measure, row.at);
            let earlier = from < at || from == at && name.place.position().unwrap() < i;
            let from_passes = previous.times.unwrap_or_default();
            let to_passes = row.times.unwrap_or_default();
            let from_owner = routes.owner_of(previous.of, from, index);
            let to_owner = routes.owner_of(row.of, at, index);
            let available = earlier
                && previous.scope == row.scope
                && routes.views(index).any(|view| {
                    let found = view.route.occurrences_to(from.measure).find(|&(_, visit)| {
                        visit.reaches(from, false)
                            && (from_passes.is_empty()
                                || visit
                                    .printed_pass(from_owner)
                                    .is_some_and(|pass| from_passes.contains(&pass)))
                    });
                    found.is_some_and(|(source, _)| {
                        let mut visits = view
                            .route
                            .occurrences_to(measure)
                            .filter(|&(_, visit)| {
                                visit.reaches(at, false)
                                    && (to_passes.is_empty()
                                        || visit
                                            .printed_pass(to_owner)
                                            .is_some_and(|pass| to_passes.contains(&pass)))
                            })
                            .peekable();
                        visits.peek().is_none() || visits.any(|(dest, _)| source <= dest)
                    })
                });
            if !available {
                let target = message::quote(target);
                let message = if !earlier {
                    format!("{target} does not stand before this return. A return goes to an earlier {}.", name.kind.noun())
                } else if previous.scope != row.scope {
                    format!("{target} has another \"scope\" than this return. The two must have the same.")
                } else {
                    format!("On no way through the score is {target} played before this return.")
                };
                let error = Fault::new(
                    INVALID_STATE_RETURN,
                    format!("/music/measures/{measure}/directions/{kind}/{i}/return_to"),
                    message,
                );
                ctx.diagnostics
                    .push(error.with_related(name.place.clone(), format!("{target} is here")));
            }
        }
    }
}
