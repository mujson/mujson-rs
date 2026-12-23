use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::order::string;
use crate::printed_text::{
    dynamic_mismatch, ending_text_mismatch, route_text_mismatch, PrintedText,
};
use crate::{Diagnostic, RouteModel};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
type Fields = Map<String, Value>;

pub(crate) fn inscription(
    kind: crate::order::RecordClass,
    fields: &mut Fields,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let text = string(fields, "text").map(|text| PrintedText::parse(text).expect("checked text"));
    let returns = fields.contains_key("return_to");
    let automatic = if kind == crate::order::RecordClass::Dynamic {
        fields.contains_key("value")
    } else {
        fields.contains_key("bpm") || fields.contains_key("equals")
    };
    if kind == crate::order::RecordClass::Tempo {
        for field in ["beat", "equals"] {
            if string(fields, field).is_some_and(|s| s.len() - s.trim_end_matches('.').len() > 2) {
                return Err(Diagnostic::error(
                    INVALID_SCORE_TEMPO_POINT,
                    &child(path, field),
                    "A metronome beat admits at most two augmentation dots",
                ));
            }
        }
    }
    let code = if kind == crate::order::RecordClass::Dynamic {
        INVALID_DIRECTION
    } else {
        INVALID_SCORE_TEMPO_POINT
    };
    if returns && (automatic || text.is_none())
        || !returns && !automatic && (text.is_none() || kind == crate::order::RecordClass::Dynamic)
        || kind == crate::order::RecordClass::Tempo
            && fields.contains_key("bpm")
            && fields.contains_key("equals")
        || kind == crate::order::RecordClass::Tempo && fields.contains_key("beat") && !automatic
    {
        return Err(Diagnostic::error(
            code,
            path,
            "Contradictory value, return, beat or text fields",
        ));
    }
    if let Some(text) = text {
        let text_path = child(path, "text");
        if text.has_auto() && !automatic {
            return Err(Diagnostic::error(
                PRINTED_TEXT_AUTO_UNAVAILABLE,
                &text_path,
                "This direction has no default for ${auto}",
            ));
        }
        if text.is_auto() {
            fields.shift_remove("text");
            ctx.notice("equivalent_spelling", &text_path);
        } else if kind == crate::order::RecordClass::Tempo && automatic && !text.has_auto() {
            return Err(Diagnostic::error(
                code,
                &text_path,
                "A metronome inscription must include ${auto}",
            ));
        }
    }
    Ok(())
}

pub(crate) fn figure(fields: &mut Fields, path: &str, ctx: &mut Context<'_>) -> Result<()> {
    if fields.is_empty() {
        return Err(Diagnostic::error(
            INVALID_FIGURED_BASS,
            path,
            "A figure requires an inscription or extender",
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
        ctx.notice("equivalent_spelling", path);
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
                ctx.notice(KIND, &format!("/music/routes/repeat/{i}/endings/{j}/text"));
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
            ctx.notice(KIND, &format!("/music/routes/jump/{i}/text"));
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
                    &format!("/music/measures/{m}/directions/dynamic/{i}/text"),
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
                    &format!("/music/measures/{m}/directions/harmony/{i}/text"),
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
            let earlier = from < at
                || from == at
                    && name
                        .pointer
                        .rsplit('/')
                        .next()
                        .unwrap()
                        .parse::<usize>()
                        .unwrap()
                        < i;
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
                ctx.diagnostics.push(Diagnostic::error(
                    INVALID_STATE_RETURN,
                    &format!("/music/measures/{measure}/directions/{kind}/{i}/return_to"),
                    "Return requires an earlier reachable state directive in the same scope",
                ));
            }
        }
    }
}
