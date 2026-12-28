//! Read the ordered standard signs and custom text of a MusicXML dynamic.
use super::*;
use mujson_core::codes::*;
use mujson_core::{
    dynamic_glyphs, dynamic_symbols, printed_glyph, Emphasis, PrintRun, PrintedGlyph, PrintedText,
};

enum Run<'a> {
    Standard(&'a str),
    Custom(PrintedText),
    Glyph(PrintedGlyph),
}

fn glyphs(value: &str) -> Option<PrintedText> {
    let mut result = PrintedText::default();
    for &name in dynamic_glyphs(value)? {
        result.push_glyph(printed_glyph(name).expect("standard dynamic glyph"));
    }
    Some(result)
}

fn dynamic_glyph_letters(glyph: &PrintedGlyph) -> Option<&'static str> {
    match glyph.name {
        "dynamicSforzando" => Some("s"),
        "dynamicZ" => Some("z"),
        "dynamicMezzo" => Some("m"),
        "dynamicRinforzando" => Some("r"),
        name => dynamic_symbols()
            .iter()
            .find_map(|&(value, glyphs)| (glyphs == [name]).then_some(value)),
    }
}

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
                presentation::append(&mut text, raw, notation::text_emphasis(mark));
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

/// The smallest printed piece of a dynamics container. `letters` are the
/// dynamic letters it spells: a standard element, an alphabetic character
/// of custom text or a dynamic glyph.
struct Piece {
    letters: Option<String>,
    print: Vec<PrintRun>,
    element: bool,
}

/// A dynamic name read from a word of pieces.
struct Sign {
    value: &'static str,
    pieces: std::ops::Range<usize>,
    /// A spelled-out word (`rinf.`) prints as written, not as the glyphs.
    spelled: bool,
}

/// `named`: whether glyphs named by `smufl` spell their letters.
fn pieces(runs: &[Run<'_>], named: bool) -> Vec<Piece> {
    let mut out = Vec::new();
    for run in runs {
        match run {
            Run::Standard(name) => out.push(Piece {
                letters: Some((*name).into()),
                print: glyphs(name).expect("dynamic value").runs().to_vec(),
                element: true,
            }),
            Run::Glyph(glyph) => out.push(Piece {
                letters: dynamic_glyph_letters(glyph)
                    .filter(|_| named)
                    .map(Into::into),
                print: vec![PrintRun::Glyph(*glyph)],
                element: false,
            }),
            Run::Custom(text) => {
                for run in text.runs() {
                    match run {
                        PrintRun::Text { text, emphasis } => {
                            for c in text.chars() {
                                out.push(Piece {
                                    letters: c.is_alphabetic().then(|| c.into()),
                                    print: vec![PrintRun::Text {
                                        text: c.into(),
                                        emphasis: *emphasis,
                                    }],
                                    element: false,
                                });
                            }
                        }
                        PrintRun::Glyph(glyph) => out.push(Piece {
                            letters: dynamic_glyph_letters(glyph).map(Into::into),
                            print: vec![run.clone()],
                            element: false,
                        }),
                        PrintRun::Auto => unreachable!("custom text has no placeholder"),
                    }
                }
            }
        }
    }
    out
}

fn value(name: &str) -> Option<&'static str> {
    dynamic_symbols()
        .iter()
        .find_map(|&(value, _)| (value == name).then_some(value))
}

/// The names of one word: adjacent letters and glyphs with no blank or other
/// character between them. A word that spells a name is that name, unless it
/// joins two standard elements: those state two dynamics.
/// Otherwise each standard element and each run of glyphs printing a name
/// stays one.
fn signs_of(word: std::ops::Range<usize>, pieces: &[Piece], out: &mut Vec<Sign>) {
    let spelling: String = pieces[word.clone()]
        .iter()
        .filter_map(|piece| piece.letters.as_deref())
        .collect();
    let elements = pieces[word.clone()]
        .iter()
        .filter(|piece| piece.element)
        .count();
    if let Some(value) = value(&spelling).filter(|_| elements < 2) {
        out.push(Sign {
            value,
            pieces: word,
            spelled: false,
        });
        return;
    }
    if matches!(spelling.to_lowercase().as_str(), "rinf" | "rinforz") {
        out.push(Sign {
            value: "rf",
            pieces: word,
            spelled: true,
        });
        return;
    }
    let mut index = word.start;
    while index < word.end {
        if pieces[index].element {
            let name = pieces[index].letters.as_deref().expect("element letters");
            out.push(Sign {
                value: value(name).expect("dynamic value"),
                pieces: index..index + 1,
                spelled: false,
            });
            index += 1;
            continue;
        }
        let sequence: Vec<_> = pieces[index..word.end]
            .iter()
            .take_while(|piece| matches!(piece.print.as_slice(), [PrintRun::Glyph(_)]))
            .map(|piece| piece.print[0].clone())
            .collect();
        let sign = dynamic_symbols()
            .iter()
            .map(|&(value, _)| (value, glyphs(value).expect("known dynamic")))
            .filter(|(_, print)| sequence.starts_with(print.runs()))
            .max_by_key(|(_, print)| print.runs().len());
        if let Some((value, print)) = sign {
            let length = print.runs().len();
            out.push(Sign {
                value,
                pieces: index..index + length,
                spelled: false,
            });
            index += length;
        } else {
            index += 1;
        }
    }
}

/// One dynamic name is the value of a dynamic and the rest its text. Any
/// other content is ordinary printed text.
fn interpret(runs: &[Run<'_>]) -> (Option<&'static str>, Option<String>) {
    let read = |named| {
        let pieces = pieces(runs, named);
        let mut signs = Vec::new();
        let mut start = 0;
        for end in 0..=pieces.len() {
            if pieces.get(end).is_none_or(|piece| piece.letters.is_none()) {
                if start < end {
                    signs_of(start..end, &pieces, &mut signs);
                }
                start = end + 1;
            }
        }
        (pieces, signs)
    };
    let (pieces, signs) = match read(false) {
        (_, signs) if signs.is_empty() => read(true),
        read => read,
    };
    let one = signs.len() == 1;
    let mut text = PrintedText::default();
    let mut index = 0;
    for sign in &signs {
        for piece in &pieces[index..sign.pieces.start] {
            piece.print.iter().for_each(|run| text.push_run(run));
        }
        if sign.spelled {
            for piece in &pieces[sign.pieces.clone()] {
                piece.print.iter().for_each(|run| text.push_run(run));
            }
        } else if one {
            text.push_run(&PrintRun::Auto);
        } else {
            for run in glyphs(sign.value).expect("dynamic value").runs() {
                text.push_run(run);
            }
        }
        index = sign.pieces.end;
    }
    for piece in &pieces[index..] {
        piece.print.iter().for_each(|run| text.push_run(run));
    }
    let text = text.tidy();
    let text = (!text.is_auto() && !text.is_empty()).then(|| text.to_string());
    (
        if let [sign] = signs.as_slice() {
            Some(sign.value)
        } else {
            None
        },
        text,
    )
}
