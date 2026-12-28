//! Printed alternatives are advisory evidence. They never assign playback.
use crate::codes::*;
use crate::xml::{child, children, hidden, notice, value};
use mujson_core::{Diagnostic, Score};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

fn lexical_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn names_alternative(text: &str) -> bool {
    let words = lexical_words(text);
    words
        .iter()
        .any(|word| matches!(word.as_str(), "ossia" | "facilité" | "facilite"))
        || words
            .windows(2)
            .any(|pair| matches!(pair[0].as_str(), "più" | "piu") && pair[1] == "facile")
        || words.windows(3).any(|pair| {
            pair[0] == "verse"
                && pair[1].parse::<u32>().is_ok_and(|n| n > 0)
                && pair[2] == "cutaway"
        })
}

fn pass_words(text: &str) -> bool {
    let words = lexical_words(text);
    let digits = |number: &str| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    let ordinal = |word: &str| {
        matches!(
            word,
            "first" | "second" | "third" | "fourth" | "last" | "both" | "each" | "every" | "all"
        ) || ["st", "nd", "rd", "th"]
            .iter()
            .any(|suffix| word.strip_suffix(suffix).is_some_and(digits))
    };
    words.iter().any(|word| {
        word == "tacet"
            || word
                .strip_prefix('x')
                .or_else(|| word.strip_suffix('x'))
                .is_some_and(digits)
    }) || words.windows(2).any(|pair| {
        let (left, right) = (pair[0].as_str(), pair[1].as_str());
        matches!(right, "time" | "times") && ordinal(left)
            || matches!(
                (left, right),
                ("on" | "each" | "every", "repeat")
                    | ("repeat", "only")
                    | ("prima" | "seconda" | "terza", "volta")
                    | ("alla", "seconda")
                    | ("mit" | "ohne", "wiederholung")
                    | ("sans" | "avec", "reprise")
                    | (
                        "erstes" | "ersten" | "zweites" | "zweiten" | "drittes" | "letztes",
                        "mal"
                    )
                    | (
                        "première"
                            | "premiere"
                            | "seconde"
                            | "deuxième"
                            | "dernière"
                            | "2e"
                            | "1re",
                        "fois"
                    )
            )
    })
}

fn printed_verse<'a>(note: Node<'a, '_>, row: Node<'a, '_>) -> Option<&'a str> {
    crate::xml::printed_lyric(note, row).then(|| row.attribute("number").unwrap_or("1"))
}

pub(crate) fn small(note: Node<'_, '_>) -> bool {
    child(note, "notehead")
        .and_then(|row| row.attribute("size"))
        .or_else(|| child(note, "type").and_then(|row| row.attribute("size")))
        .or_else(|| note.attribute("size"))
        .map_or_else(
            || child(note, "cue").is_some(),
            |size| matches!(size, "cue" | "grace-cue"),
        )
}

fn sung_part(score: &Score) -> Option<usize> {
    let doc = score.document();
    let lyrics = &doc.lyrics.as_ref()?.0;
    let mut sung = doc.music.parts.iter().enumerate().filter(|(_, part)| {
        part.staves.len() == 1
            && part
                .id
                .as_ref()
                .is_some_and(|id| lyrics.iter().any(|(name, _)| id == name))
    });
    let (part, _) = sung.next().filter(|_| sung.next().is_none())?;
    Some(part)
}

struct Candidate<'a, 'i> {
    source: Node<'a, 'i>,
    evidence: u8,
    variant: bool,
}

pub(super) fn review(
    root: Node<'_, '_>,
    score: Option<&Score>,
    source_overlaps: &BTreeMap<usize, BTreeSet<usize>>,
    out: &mut Vec<Diagnostic>,
) {
    const OVERLAP: u8 = 1;
    const SUBSET: u8 = 2;
    const SMALL: u8 = 4;
    let sung = score.and_then(sung_part);
    let mut places = BTreeMap::<_, Candidate<'_, '_>>::new();
    let mut indices = BTreeMap::<_, usize>::new();
    let ids = root
        .descendants()
        .filter(|node| node.has_tag_name("score-part"))
        .filter_map(|node| node.attribute("id"))
        .collect::<Vec<_>>();
    for measure in root
        .descendants()
        .filter(|node| node.has_tag_name("measure"))
    {
        let mut parts = children(measure, "part").peekable();
        let partwise = parts.peek().is_none();
        for cell in std::iter::once(measure).filter(|_| partwise).chain(parts) {
            let part = cell
                .ancestors()
                .find(|row| row.has_tag_name("part"))
                .and_then(|row| row.attribute("id"))
                .unwrap_or("");
            let part = ids.iter().position(|&id| id == part).unwrap_or_default();
            let next = indices.entry(part).or_default();
            let bar = *next;
            *next += 1;
            let mut shown = BTreeMap::new();
            let mut verses = BTreeMap::<_, BTreeMap<_, BTreeSet<_>>>::new();
            let mut small_lyrics = BTreeSet::new();
            for note in children(cell, "note") {
                let labels = children(note, "lyric")
                    .filter_map(|row| printed_verse(note, row))
                    .collect::<Vec<_>>();
                if labels.is_empty() {
                    continue;
                }
                let staff = value(note, "staff").unwrap_or("1");
                verses
                    .entry(staff)
                    .or_default()
                    .entry(value(note, "voice").unwrap_or("1"))
                    .or_default()
                    .extend(labels);
                if small(note) {
                    small_lyrics.insert(staff);
                }
            }
            if let Some(sung) = sung {
                if part == sung
                    && source_overlaps
                        .get(&part)
                        .is_some_and(|bars| bars.contains(&bar))
                {
                    shown.insert("1", (measure, OVERLAP));
                }
            } else {
                for (&staff, rows) in &verses {
                    let subset = rows.values().any(|small| {
                        rows.values()
                            .any(|full| small.len() < full.len() && small.is_subset(full))
                    });
                    let evidence =
                        u8::from(subset) * SUBSET + u8::from(small_lyrics.contains(staff)) * SMALL;
                    if evidence != 0 {
                        shown.insert(staff, (measure, evidence));
                    }
                }
            }
            for direction in children(cell, "direction") {
                for words in children(direction, "direction-type")
                    .flat_map(|row| children(row, "words"))
                    .filter(|&row| !hidden(row))
                {
                    let text = words.text().unwrap_or("").trim();
                    if names_alternative(text) {
                        shown
                            .entry(value(direction, "staff").unwrap_or("1"))
                            .and_modify(|candidate| candidate.0 = words)
                            .or_insert((words, 0));
                    }
                    if pass_words(text) {
                        out.push(notice(
                            words,
                            MUSICXML_PASS_TEXT_REVIEW,
                            "Check which measures the printed pass number applies to",
                        ));
                    }
                }
            }
            for (staff, (source, evidence)) in shown {
                let labels = verses
                    .get(staff)
                    .into_iter()
                    .flat_map(|rows| rows.values().flatten())
                    .collect::<BTreeSet<_>>();
                let variant = labels.len() > 1 || evidence & (SUBSET | SMALL) != 0;
                places.insert(
                    (part, staff, bar),
                    Candidate {
                        source,
                        evidence,
                        variant,
                    },
                );
            }
        }
    }
    let mut previous = None;
    for ((part, staff, bar), row) in places {
        let consecutive = row.evidence != 0
            && bar.checked_sub(1).is_some_and(|earlier| {
                previous == Some((part, staff, earlier, row.evidence, row.variant))
            });
        if !consecutive {
            let code = if row.variant {
                MUSICXML_PASS_VARIANT_CANDIDATE
            } else {
                MUSICXML_OSSIA_CANDIDATE
            };
            out.push(notice(
                row.source,
                code,
                "These signs may indicate an alternative passage or a change on another pass. \
                 Kept the music as written for review",
            ));
        }
        previous = Some((part, staff, bar, row.evidence, row.variant));
    }
    for declaration in root
        .descendants()
        .filter(|node| node.has_tag_name("score-part"))
    {
        for label in declaration
            .children()
            .filter(|node| matches!(node.tag_name().name(), "part-name" | "part-abbreviation"))
        {
            if label.text().is_some_and(names_alternative) {
                out.push(notice(
                    label,
                    MUSICXML_OSSIA_CANDIDATE,
                    "This part name may indicate an alternative passage. Kept the name as written",
                ));
            }
        }
    }
}
