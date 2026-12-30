//! Read the ordered standard signs and custom text of a MusicXML dynamic.
use super::*;
use mujson_core::codes::*;
use mujson_core::{dynamic_glyphs, printed_glyph, Emphasis, PrintedText};

use crate::common::dynamics::{interpret, Run};

pub(super) fn read(
    node: Xml<'_, '_>,
    out: &mut Vec<Diagnostic>,
) -> Result<(Option<String>, Option<String>)> {
    let marks: Vec<_> = elements(node).filter(|mark| !xml::hidden(*mark)).collect();
    if marks.len() < elements(node).count() {
        out.push(xml::notice(
            node,
            MUSICXML_PRINTED_BLANK_RUN,
            "Left out unprinted dynamic text",
        ));
        if marks.is_empty() {
            return Ok((None, None));
        }
    }
    let mut runs = Vec::new();
    for &mark in &marks {
        let custom = mark.has_tag_name("other-dynamics");
        let glyph = mark.attribute("smufl");
        let raw = mark.text().unwrap_or("");
        let (open, close) = if marks.len() > 1 && (!custom || !raw.is_empty() || glyph.is_some()) {
            match (mark.attribute("parentheses"), mark.attribute("bracket")) {
                (Some("yes"), Some("yes")) => {
                    return Err(at(
                        mark,
                        INVALID_MUSICXML_APPEARANCE,
                        "Choose brackets or parentheses for this dynamic marking, not both",
                    ));
                }
                (Some("yes"), _) => ("(", ")"),
                (_, Some("yes")) => ("[", "]"),
                _ => ("", ""),
            }
        } else {
            ("", "")
        };
        let literal = |raw| {
            let mut text = PrintedText::default();
            text.push_text(raw, Emphasis::Plain);
            Run::Custom(text)
        };
        if !open.is_empty() {
            runs.push(literal(open));
        }
        let name = mark.tag_name().name();
        if custom {
            if let Some(name) = glyph {
                let glyph = printed_glyph(name).ok_or_else(|| {
                    at(
                        mark,
                        UNKNOWN_PRINTED_GLYPH,
                        format!(
                            "MuJSON does not recognize the music symbol {name:?}. Check its SMuFL \
                         name"
                        ),
                    )
                })?;
                if !raw.trim().is_empty() {
                    let mut notice = xml::notice(
                        mark,
                        MUSICXML_PRINTED_RUN_STYLE_LOSS,
                        "This dynamic marking gives both text and the name of a music symbol. \
                         Used the symbol",
                    );
                    notice.severity = mujson_core::Severity::Warning;
                    out.push(notice);
                }
                runs.push(Run::Glyph(glyph));
            } else {
                let mut text = PrintedText::default();
                common::pages::append(&mut text, raw, notation::text_emphasis(mark));
                runs.push(Run::Custom(text));
            }
        } else if dynamic_glyphs(name).is_some() {
            runs.push(Run::Standard(name));
        } else {
            return Err(at(
                mark,
                INVALID_MUSICXML_DYNAMICS,
                "Check the spelling of this dynamic mark",
            ));
        }
        if !close.is_empty() {
            runs.push(literal(close));
        }
    }
    if runs.is_empty()
        || runs
            .iter()
            .all(|run| matches!(run, Run::Custom(text) if text.is_empty()))
    {
        return Err(at(
            node,
            INVALID_MUSICXML_DYNAMICS,
            "Add a dynamic mark or leave out the empty group",
        ));
    }
    let (value, text) = interpret(&runs);
    let loss = match (value, text.as_ref()) {
        (None, None) => Some((
            MUSICXML_PRINTED_BLANK_RUN,
            "Left out a dynamic marking with no text",
        )),
        (None, Some(_)) => Some((
            MUSICXML_DYNAMIC_AS_TEXT,
            "Read dynamics that are not one sign as ordinary printed text",
        )),
        (Some(_), Some(_)) => Some((
            MUSICXML_DYNAMIC_TEXT_RETAINED,
            "Kept the standard dynamic value and its custom text",
        )),
        _ => None,
    };
    if let Some((code, message)) = loss {
        out.push(xml::notice(node, code, message));
    }
    Ok((value.map(str::to_owned), text))
}

pub(super) fn font<'a>(node: Xml<'a, '_>, text_only: bool) -> Result<Option<Font>> {
    let runs: Vec<_> = elements(node).filter(|mark| !xml::hidden(*mark)).collect();
    if !runs.iter().any(|run| run.has_tag_name("other-dynamics")) {
        return Ok(None);
    }
    let size_at = |run: Xml<'a, '_>| {
        run.attribute("font-size")
            .or_else(|| node.attribute("font-size"))
            .or_else(|| {
                (run.has_tag_name("other-dynamics")
                    && !node.ancestors().any(|parent| {
                        parent.has_tag_name("direction") && parent.has_attribute("font-size")
                    }))
                .then(|| word_attribute(run, "font-size"))
                .flatten()
            })
    };
    let inherited = size_at(runs[0])
        .filter(|first| runs.iter().all(|&row| size_at(row) == Some(*first)))
        .map(|raw| presentation::font_size(node, raw))
        .transpose()?;
    let local = presentation::font(node, false)?;
    let size = inherited.or_else(|| local.and_then(|font| font.size));
    Ok((text_only || size.is_some()).then(|| Font {
        style: text_only.then(|| "italic".into()),
        weight: None,
        size,
    }))
}
