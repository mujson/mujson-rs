//! XML source restrictions that cannot be expressed as a MuJSON record check.
use crate::codes::*;
use crate::xml::{at, child, elements, hidden, Result};
use roxmltree::{Node, NodeId};
use std::collections::{BTreeSet, HashMap};

pub(crate) fn check(root: Node<'_, '_>) -> Result<()> {
    let mut chord_articulations = HashMap::new();
    for node in root.descendants().filter(Node::is_element) {
        let parent = node.parent_element().map(|p| p.tag_name().name());
        let tag = node.tag_name().name();
        let raw = node.text().unwrap_or("").trim();
        if tag == "sound" && child(node, "play").is_some() {
            check_sound_play(node)?;
        }
        let unsupported = match (tag, parent) {
            ("pluck", Some("technical")) => Some((
                UNSUPPORTED_MUSICXML_GUITAR_TECHNIQUE,
                "MuJSON cannot print this plucking fingering. Write the fingering as text or \
                 remove it",
            )),
            ("scordatura", Some("direction-type")) | ("bend" | "open", Some("technical")) => {
                Some((
                    UNSUPPORTED_MUSICXML_GUITAR_TECHNIQUE,
                    "MuJSON cannot record this string technique. Write it as text or remove it",
                ))
            }
            ("accordion-registration", Some("direction-type")) => Some((
                UNSUPPORTED_MUSICXML_ACCORDION_REGISTRATION,
                "MuJSON cannot print accordion register signs",
            )),
            ("alter" | "key-alter", Some("pitch" | "key"))
                if raw.parse::<f64>().is_ok_and(|value| value.fract() != 0.0) =>
            {
                Some((
                    UNSUPPORTED_MUSICXML_MICROTONE,
                    "This alteration is a fraction of a semitone. MuJSON can write only whole \
                     semitones",
                ))
            }
            ("measure-repeat" | "beat-repeat" | "slash", Some("measure-style")) => Some((
                UNSUPPORTED_MUSICXML_MEASURE_STYLE,
                "MuJSON cannot print measure repeats, beat repeats or slash notation. Write out \
                 the notes",
            )),
            _ => None,
        };
        let mut private_text = raw.chars().filter(|&ch| {
            mujson_core::interop::is_private_use(ch)
                && !(tag == "text"
                    && parent == Some("lyric")
                    && matches!(ch, '\u{e550}' | '\u{e551}' | '\u{e552}'))
        });
        if matches!(
            tag,
            "words"
                | "symbol"
                | "credit-words"
                | "display-text"
                | "other-dynamics"
                | "part-name"
                | "part-abbreviation"
                | "text"
                | "rehearsal"
        ) && private_text.clone().next().is_some()
        {
            let font = crate::score::word_attribute(node, "font-family")
                .and_then(|family| family.split(',').next())
                .map(|family| family.trim().trim_matches(['\'', '"']));
            let known = matches!(
                font,
                Some(
                    "Bravura"
                        | "Bravura Text"
                        | "Petaluma"
                        | "Petaluma Text"
                        | "Leland"
                        | "Leland Text"
                        | "MScore Text"
                        | "MuseJazz"
                        | "MuseJazz Text"
                        | "Finale Maestro"
                        | "Finale Broadway"
                        | "Gootville"
                        | "Gootville Text"
                        | "Sebastian"
                )
            );
            if !known {
                return Err(at(
                    node,
                    UNKNOWN_MUSICXML_PRIVATE_USE_FONT,
                    "This text has characters of a music font, but its font is unknown or is not a \
                     SMuFL font, so it is not known which signs they are",
                ));
            }
            if private_text.any(|ch| mujson_core::interop::printed_glyph_at(ch).is_none()) {
                return Err(at(
                    node,
                    UNSUPPORTED_MUSICXML_SMUFL_GLYPH,
                    "The music font uses a symbol MuJSON does not recognize. Use a standard music \
                     sign or ordinary text",
                ));
            }
        }
        if let Some((code, message)) = unsupported {
            return Err(at(node, code, message));
        }
        if node.attribute("print-object") == Some("no")
            && !supports_hidden(node, tag, &mut chord_articulations)
        {
            let in_hidden_note = node
                .ancestors()
                .skip(1)
                .any(|ancestor| ancestor.has_tag_name("note") && hidden(ancestor));
            if !in_hidden_note {
                return Err(at(
                    node,
                    UNSUPPORTED_MUSICXML_PRINT_OBJECT,
                    format!(
                        "This {} is hidden and MuJSON cannot hide it. Make it visible or remove it",
                        tag.replace('-', " ")
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn check_sound_play(sound: Node<'_, '_>) -> Result<()> {
    let invalid = |node: Node<'_, '_>| {
        let element = node.tag_name().name();
        at(
            node,
            INVALID_MUSICXML_SOUND,
            format!(
                "The playback instructions or the direction containing them have an unexpected \
                 <{element}>, a sign out of order or a missing or invalid value"
            ),
        )
    };
    if let Some(direction) = sound
        .parent_element()
        .filter(|row| row.has_tag_name("direction"))
    {
        let mut last = 0;
        for node in elements(direction) {
            let rank = match node.tag_name().name() {
                "direction-type" => 0,
                "offset" => 1,
                "level" => 2,
                "voice" => 3,
                "staff" => 4,
                "sound" => 5,
                _ => return Err(invalid(node)),
            };
            if rank < last {
                return Err(invalid(node));
            }
            last = rank;
        }
    }
    let mut offset = false;
    for row in elements(sound) {
        if offset {
            return Err(invalid(row));
        }
        offset = row.has_tag_name("offset");
        if row.has_tag_name("play") {
            for item in elements(row) {
                let raw = item.text().unwrap_or("");
                let valid = match item.tag_name().name() {
                    "ipa" => true,
                    "other-play" => item.has_attribute("type"),
                    "mute" => matches!(
                        raw,
                        "on" | "off"
                            | "straight"
                            | "cup"
                            | "harmon-no-stem"
                            | "harmon-stem"
                            | "bucket"
                            | "plunger"
                            | "hat"
                            | "solotone"
                            | "practice"
                            | "stop-mute"
                            | "stop-hand"
                            | "echo"
                            | "palm"
                    ),
                    "semi-pitched" => matches!(
                        raw,
                        "high" | "medium-high" | "medium" | "medium-low" | "low" | "very-low"
                    ),
                    _ => false,
                };
                if !valid || elements(item).next().is_some() {
                    return Err(invalid(item));
                }
            }
        }
    }
    Ok(())
}

type ChordArticulations<'a> = HashMap<NodeId, Option<std::rc::Rc<BTreeSet<&'a str>>>>;

fn supports_hidden<'a>(node: Node<'a, '_>, tag: &str, cache: &mut ChordArticulations<'a>) -> bool {
    match tag {
        "note"
        | "stem"
        | "notehead"
        | "beam"
        | "dot"
        | "rest"
        | "type"
        | "voice"
        | "grace"
        | "credit-words"
        | "credit-symbol"
        | "display-text"
        | "accidental-text"
        | "text"
        | "other-dynamics"
        | "accidental"
        | "lyric"
        | "time"
        | "key"
        | "clef"
        | "staff-details"
        | "tuplet"
        | "metronome"
        | "harmony"
        | "dynamics"
        | "ending"
        | "part-name"
        | "part-abbreviation"
        | "part-name-display"
        | "part-abbreviation-display"
        | "pedal"
        | "words"
        | "symbol"
        | "rehearsal"
        | "other-direction" => true,
        "segno" | "coda" => node
            .parent_element()
            .and_then(|row| row.parent_element())
            .and_then(|row| child(row, "sound"))
            .is_some_and(|sound| sound.has_attribute(tag)),
        "direction" => elements(node)
            .filter(|row| row.has_tag_name("direction-type"))
            .flat_map(elements)
            .all(|row| {
                matches!(
                    row.tag_name().name(),
                    "pedal"
                        | "words"
                        | "symbol"
                        | "rehearsal"
                        | "other-direction"
                        | "dynamics"
                        | "metronome"
                )
            }),
        "notations" => {
            let mut rows = elements(node).peekable();
            (rows.peek().is_some() && rows.all(|row| row.has_tag_name("tuplet")))
                || hidden_chord_copy(node, cache)
        }
        _ => false,
    }
}

fn hidden_chord_copy<'a>(notations: Node<'a, '_>, cache: &mut ChordArticulations<'a>) -> bool {
    let Some(note) = notations.parent().filter(|n| n.has_tag_name("note")) else {
        return false;
    };
    if !cache.contains_key(&note.id()) {
        let is_chord = |n: Node<'_, '_>| n.children().any(|c| c.has_tag_name("chord"));
        // The chord: the head without <chord/> and the following heads with it.
        let mut first = note;
        while is_chord(first) {
            match first
                .prev_sibling_element()
                .filter(|n| n.has_tag_name("note"))
            {
                Some(prev) => first = prev,
                None => break,
            }
        }
        let mut heads = vec![first];
        let mut next = first.next_sibling_element();
        while let Some(n) = next.filter(|n| n.has_tag_name("note") && is_chord(*n)) {
            heads.push(n);
            next = n.next_sibling_element();
        }
        let printed = heads
            .iter()
            .flat_map(|h| h.children())
            .filter(|c| c.has_tag_name("notations") && !hidden(*c))
            .flat_map(|c| c.children().filter(|a| a.has_tag_name("articulations")))
            .flat_map(|a| a.children().filter(Node::is_element))
            .map(|a| a.tag_name().name())
            .collect::<BTreeSet<_>>();
        let printed = (!is_chord(first)).then(|| std::rc::Rc::new(printed));
        for head in heads {
            cache.insert(head.id(), printed.clone());
        }
    }
    let Some(printed) = &cache[&note.id()] else {
        return false;
    };
    let mut groups = notations.children().filter(Node::is_element).peekable();
    groups.peek().is_some()
        && groups.all(|g| {
            g.has_tag_name("articulations")
                && g.children()
                    .filter(Node::is_element)
                    .all(|a| printed.contains(a.tag_name().name()))
        })
}
