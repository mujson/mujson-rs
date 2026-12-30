//! Interpret standard dynamics, named glyphs and surrounding words from either reader.
use mujson_core::{
    dynamic_glyphs, dynamic_symbols, printed_glyph, PrintRun, PrintedGlyph, PrintedText,
};

pub(crate) enum Run<'a> {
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

/// A single music-font letter can start an ordinary word (s + morz.).
/// Only join it to adjacent letters when the complete marking has already
/// failed the dynamic-name test. Leave complete signs and emphasis intact.
pub(crate) fn printed_words(text: &PrintedText) -> String {
    let mut out = PrintedText::default();
    for (i, run) in text.runs().iter().enumerate() {
        let next = text.runs().get(i + 1);
        if let (
            PrintRun::Glyph(g),
            Some(PrintRun::Text {
                text: rest,
                emphasis,
            }),
        ) = (run, next)
        {
            if let Some(letter) = dynamic_glyph_letters(g)
                .filter(|s| s.len() == 1 && rest.starts_with(char::is_alphabetic))
            {
                out.push_text(letter, *emphasis);
                continue;
            }
        }
        out.push_run(run);
    }
    out.tidy().to_string()
}

/// In a score text run the dynamic font can spell a single value with
/// several adjacent letter glyphs, immediately followed by an italic word.
/// Keep the font boundary even if the typesetter put no space there.
pub(crate) fn score_text(text: &PrintedText) -> (Option<&'static str>, Option<String>) {
    let mut runs = Vec::new();
    let mut rest = text.runs();
    while let Some((first, tail)) = rest.split_first() {
        let mut letters = String::new();
        let mut count = 0;
        for piece in rest {
            let PrintRun::Glyph(g) = piece else { break };
            let Some(name) = dynamic_glyph_letters(g) else {
                break;
            };
            letters.push_str(name);
            count += 1;
        }
        if let Some(name) = value(&letters) {
            runs.push(Run::Standard(name));
            rest = &rest[count..];
        } else {
            let mut custom = PrintedText::default();
            if count == 0 {
                custom.push_run(first);
                rest = tail;
            } else {
                for piece in &rest[..count] {
                    custom.push_run(piece);
                }
                rest = &rest[count..];
            }
            runs.push(Run::Custom(custom));
        }
    }
    interpret(&runs)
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
pub(crate) fn interpret(runs: &[Run<'_>]) -> (Option<&'static str>, Option<String>) {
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

/// Only a lasting level rules out another simultaneous level. A transient
/// attack can accompany the level to which the sound settles.
pub(crate) fn sustained(value: &str) -> bool {
    matches!(
        value,
        "pppppp"
            | "ppppp"
            | "pppp"
            | "ppp"
            | "pp"
            | "p"
            | "mp"
            | "mf"
            | "f"
            | "ff"
            | "fff"
            | "ffff"
            | "fffff"
            | "ffffff"
            | "n"
    )
}

/// Separate a part into staff claims only when all its staves have signs
/// for the same passes and the printed sets disagree.
pub(crate) fn separate_staffs<'a, I: Iterator<Item = &'a str>>(
    count: usize,
    lanes: impl ExactSizeIterator<Item = I>,
    mut passes: impl Iterator<Item = &'a Option<Vec<u32>>>,
) -> bool {
    if count < 2 || lanes.len() != count {
        return false;
    }
    let Some(first) = passes.next() else {
        return false;
    };
    if !passes.all(|v| v == first) {
        return false;
    }
    let mut ink = lanes.map(|rows| rows.collect::<std::collections::BTreeSet<_>>());
    let initial = ink.next().expect("two or more staves");
    ink.any(|other| other != initial)
}
