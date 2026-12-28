//! Lines that a source writes with letters: dashes typed after a word, and the
//! syllables of one word spread over several texts. They stay texts; a notice
//! names each place for a person to decide.
use crate::codes::*;
use crate::xml::{hidden, notice, value};
use mujson_core::Diagnostic;
use roxmltree::Node;
use std::collections::BTreeMap;

/// Words of a gradual change that prints divide into syllables.
const DIVIDED: [&str; 17] = [
    "accelerando",
    "allargando",
    "appassionato",
    "calando",
    "crescendo",
    "decrescendo",
    "diminuendo",
    "mancando",
    "morendo",
    "perdendo",
    "perdendosi",
    "rallentando",
    "rinforzando",
    "ritardando",
    "ritenuto",
    "smorzando",
    "stringendo",
];

#[derive(Default)]
struct Text {
    /// Words without their points, each with whether a dash, dots or a wide
    /// blank divides it from the word before it.
    words: Vec<(String, bool)>,
    strokes: usize,
    /// Dashes after a word that stand apart from letters on one side.
    trailing: usize,
    /// Only words, points, blanks and dashes on one printed line.
    plain: bool,
    /// Typed like a sung text: an underscore line or a hyphen between letters.
    sung: bool,
}

fn dash(c: char) -> bool {
    matches!(
        c,
        '-' | '_' | '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2212}'
    )
}

fn read(text: &str) -> Text {
    let mut result = Text {
        plain: !text.trim().contains(['\n', '\r']),
        ..Default::default()
    };
    let chars: Vec<_> = text.trim().chars().collect();
    let at = |index: usize| chars.get(index).copied();
    let mut index = 0;
    let mut divided = false;
    while let Some(c) = at(index) {
        let start = index;
        let same = |test: &dyn Fn(char) -> bool| {
            start + chars[start..].iter().take_while(|c| test(**c)).count()
        };
        if c.is_alphanumeric() {
            index = same(&char::is_alphanumeric);
            let word: String = chars[start..index].iter().collect();
            result.plain &= word.chars().any(char::is_alphabetic);
            result.words.push((word.to_lowercase(), divided));
            divided = false;
        } else if dash(c) {
            index = same(&dash);
            let before = start.checked_sub(1).and_then(at);
            let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
            result.sung |= letter(before) && (letter(at(index)) || c == '_' && index - start > 1);
            result.strokes += index - start;
            if !result.words.is_empty() {
                result.trailing += index - start;
            }
            divided = true;
        } else if c == '.' {
            index = same(&|c| c == '.');
            divided |= index - start > 2;
            // Four dots or more are a dotted line; three are an ellipsis.
            if index - start > 3 {
                result.strokes += index - start;
                if !result.words.is_empty() {
                    result.trailing += index - start;
                }
            }
        } else if c.is_whitespace() {
            index = same(&char::is_whitespace);
            divided |= index - start > 1;
        } else {
            result.plain = false;
            index += 1;
        }
    }
    result
}

impl Text {
    fn typed_line(&self) -> bool {
        self.plain && !self.sung && (1..=4).contains(&self.words.len()) && self.trailing > 1
    }

    fn dashes(&self) -> bool {
        self.plain && self.words.is_empty() && self.strokes > 0
    }
}

struct Row<'a, 'i> {
    node: Node<'a, 'i>,
    measure: usize,
    bar: &'a str,
    shown: String,
    text: Text,
    /// The source has a real line here.
    lined: bool,
}

/// The last text of a divided word that starts in the first text.
fn divided_word(rows: &[Row<'_, '_>]) -> Option<usize> {
    // Unfinished spellings, each with whether it already has two pieces.
    let mut open: Vec<(String, bool)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if !row.text.plain || index > 0 && row.text.words.is_empty() && !row.text.dashes() {
            return None;
        }
        for (word_index, (word, divided)) in row.text.words.iter().enumerate() {
            let divided = *divided || word_index == 0;
            open = open
                .into_iter()
                .filter(|_| divided && word.len() > 1)
                .map(|(spelling, _)| (spelling + word, true))
                .chain((index == 0).then(|| (word.clone(), false)))
                .filter(|(spelling, _)| {
                    DIVIDED
                        .iter()
                        .any(|whole| whole.starts_with(spelling.as_str()))
                })
                .collect();
            if open
                .iter()
                .any(|(spelling, pieces)| *pieces && DIVIDED.contains(&spelling.as_str()))
            {
                return Some(index);
            }
        }
        if open.is_empty() {
            return None;
        }
    }
    None
}

/// The end (exclusive) of the typed line that starts with the first text.
fn typed_line(rows: &[Row<'_, '_>]) -> Option<usize> {
    let near = |index: usize| {
        rows.get(index)
            .filter(|row| row.measure <= rows[index - 1].measure + 1 && !row.lined)
    };
    let first = &rows[0];
    if first.lined {
        return None;
    }
    let mut end = 1;
    let mut strokes = first.text.trailing;
    while let Some(row) = near(end) {
        if row.text.dashes() {
            strokes += row.text.strokes;
        } else if !(first.text.typed_line() && row.text.typed_line()) {
            break;
        }
        end += 1;
    }
    let word = first.text.plain
        && !first.text.sung
        && (1..=4).contains(&first.text.words.len())
        && first
            .text
            .words
            .iter()
            .any(|(word, _)| word.chars().count() > 1);
    (first.text.typed_line() || word && end > 1 && strokes > 1).then_some(end)
}

pub(crate) fn review(root: Node<'_, '_>) -> Vec<Diagnostic> {
    let mut places = BTreeMap::<(&str, &str), Vec<Row<'_, '_>>>::new();
    for (index, measure) in root
        .children()
        .flat_map(|part| part.children())
        .filter(|node| node.has_tag_name("measure"))
        .enumerate()
    {
        let part = measure
            .parent()
            .and_then(|part| part.attribute("id"))
            .unwrap_or("?");
        for direction in measure.children().filter(|n| n.has_tag_name("direction")) {
            let shapes = || {
                direction
                    .children()
                    .filter(|node| node.has_tag_name("direction-type"))
                    .flat_map(|node| node.children().filter(Node::is_element))
            };
            // Words, and the words a dynamics container prints.
            let shown: String = shapes()
                .flat_map(|node| {
                    let words = node.has_tag_name("words").then_some(node);
                    let dynamics = node
                        .has_tag_name("dynamics")
                        .then(|| node.children().filter(|n| n.has_tag_name("other-dynamics")))
                        .into_iter()
                        .flatten()
                        .filter(move |_| !hidden(node));
                    words.into_iter().chain(dynamics)
                })
                .filter(|node| !hidden(*node))
                .filter_map(|node| node.text())
                .collect();
            if shown.trim().is_empty() {
                continue;
            }
            let staff = value(direction, "staff").unwrap_or("1");
            places.entry((part, staff)).or_default().push(Row {
                node: direction,
                measure: index,
                bar: measure.attribute("number").unwrap_or("?"),
                text: read(&shown),
                shown: shown.split_whitespace().collect::<Vec<_>>().join(" "),
                lined: shapes().any(|node| {
                    matches!(node.tag_name().name(), "dashes" | "bracket")
                        && node.attribute("type") == Some("start")
                }),
            });
        }
    }
    let mut notices = Vec::new();
    for ((part, staff), rows) in places {
        let mut start = 0;
        while start < rows.len() {
            let rest = &rows[start..];
            let word = divided_word(rest).map(|last| {
                // Dashes typed after the last syllable still belong to it.
                let after = rest[last + 1..].iter().take_while(|row| row.text.dashes());
                last + 1 + after.count()
            });
            let Some(count) = word.max(typed_line(rest)) else {
                start += 1;
                continue;
            };
            let run = &rest[..count];
            let (from, to) = (run[0].bar, run[count - 1].bar);
            let bars = if from == to {
                format!("Bar {from}")
            } else {
                format!("Bars {from}–{to}")
            };
            let texts: Vec<_> = run.iter().map(|row| format!("{:?}", row.shown)).collect();
            notices.push(notice(
                run[0].node,
                MUSICXML_LINE_CANDIDATE,
                format!(
                    "{bars}, Part {part}, staff {staff}: possibly one line written with letters: \
                     {}",
                    texts.join(", ")
                ),
            ));
            start += count;
        }
    }
    notices
}
