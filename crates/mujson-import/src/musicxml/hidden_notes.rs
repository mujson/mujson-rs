//! Identify playback copies and decide which hidden notes and signs to print.
//! Compare only with notes printed in the file, never with notes the option reveals.
use super::*;
use crate::common::playback::{self, Action, Sound};
use crate::{HiddenNotes, ImportError};

use crate::common::notices::REPORT_LIMIT;

/// Whether this is a sounding note, neither a cue nor a rest.
fn sounding(note: Xml<'_, '_>) -> bool {
    note.has_tag_name("note") && child(note, "cue").is_none() && child(note, "rest").is_none()
}

/// After preparation every remaining hidden sounding note has been left out.
pub(super) fn was_removed(note: Xml<'_, '_>) -> bool {
    candidate(note)
}

/// Which notes need a decision before voices are read.
fn candidate(note: Xml<'_, '_>) -> bool {
    sounding(note) && xml::hidden(note)
}

fn stemmed_head(note: Xml<'_, '_>) -> bool {
    sounding(note)
        && !xml::hidden(note)
        && child(note, "grace").is_none()
        && value(note, "notehead") == Some("none")
        && child(note, "stem").is_some_and(|stem| {
            !xml::hidden(stem)
                && matches!(stem.text().map(str::trim), Some("up" | "down" | "double"))
        })
}

fn needs_review(note: Xml<'_, '_>) -> bool {
    candidate(note) || stemmed_head(note)
}

pub(super) type Event<'a, 'i> = crate::common::playback::Event<'a, Xml<'a, 'i>, &'a str>;
fn ornament(note: Xml<'_, '_>) -> bool {
    notation::notations(note).flat_map(elements).any(|sign| {
        matches!(
            sign.tag_name().name(),
            "trill-mark"
                | "turn"
                | "inverted-turn"
                | "delayed-turn"
                | "delayed-inverted-turn"
                | "vertical-turn"
                | "inverted-vertical-turn"
                | "shake"
                | "mordent"
                | "inverted-mordent"
                | "schleifer"
                | "wavy-line"
        ) && !xml::hidden(sign)
    })
}

/// Read sounding times before moving any signs.
fn events<'a, 'i>(
    bar: Xml<'a, 'i>,
    divisions: &mut u32,
    tabs: &tablature::Tablatures,
) -> Result<Vec<Event<'a, 'i>>> {
    let mut rows = Vec::new();
    let rounded = rounding::prove(bar, *divisions, None, &mut Vec::new());
    let durations = rhythm::Durations(&rounded);
    let mut cursor = Rational::ZERO;
    let mut start = cursor;
    let mut voice = "1";
    for node in elements(bar) {
        match node.tag_name().name() {
            "attributes" => {
                if let Some(length) = number(node, "divisions", INVALID_MUSICXML_DIVISIONS)? {
                    *divisions = length;
                }
            }
            "backup" | "forward" => {
                let length = durations.of(node, *divisions)?;
                cursor = if node.has_tag_name("backup") {
                    xml::sub(node, cursor, length)?.max(Rational::ZERO)
                } else {
                    xml::add(node, cursor, length)?
                };
            }
            "note" => {
                let grace = child(node, "grace").is_some();
                let duration = if grace {
                    Rational::ZERO
                } else {
                    durations.of(node, *divisions)?
                };
                if child(node, "chord").is_none() {
                    start = cursor;
                    cursor = xml::add(node, start, duration)?;
                    voice = "1";
                }
                voice = value(node, "voice").unwrap_or(voice);
                if !sounding(node) {
                    continue;
                }
                let mut head = None;
                let staff = context::staff_number(node, value(node, "staff"))?;
                let sound = if let Some(pitch) = child(node, "pitch") {
                    let (spelling, pitch) = context::concert_pitch(pitch, (0, 0))?;
                    head = Some((usize::from(staff), spelling));
                    Sound::Pitch(pitch.midi())
                } else {
                    let unpitched = child(node, "unpitched").unwrap_or(node);
                    if let Some(id) =
                        child(node, "instrument").and_then(|instrument| instrument.attribute("id"))
                    {
                        Sound::Instrument(id)
                    } else {
                        Sound::Drum(
                            value(unpitched, "display-step"),
                            value(unpitched, "display-octave"),
                            value(node, "notehead").unwrap_or("normal"),
                        )
                    }
                };
                let printed = !xml::hidden(node)
                    && value(node, "notehead") != Some("none")
                    && !tabs.shows_another(staff);
                rows.push(Event {
                    note: node,
                    head,
                    printed_stem: stemmed_head(node) && !tabs.shows_another(staff),
                    sound,
                    start,
                    end: xml::add(node, start, duration)?,
                    voice,
                    grace,
                    printed,
                    tremolo: None,
                    tie_start: tie(node, "start"),
                    tie_stop: tie(node, "stop"),
                    playback: true,
                    ornament: ornament(node),
                });
            }
            _ => {}
        }
    }
    Ok(rows)
}

/// Both playback and printed ties can indicate sustained sound.
fn tie(note: Xml<'_, '_>, kind: &str) -> bool {
    children(note, "tie")
        .chain(notation::notations(note).filter(|mark| mark.has_tag_name("tied")))
        .any(|tie| tie.attribute("type") == Some(kind))
}

fn tremolos(note: Xml<'_, '_>) -> Vec<(String, bool)> {
    notation::notations(note)
        .flat_map(|group| children(group, "tremolo"))
        .filter(|mark| !xml::hidden(*mark))
        .filter_map(|mark| {
            Some((
                mark.attribute("number").unwrap_or("1").to_owned(),
                match mark.attribute("type")? {
                    "start" => true,
                    "stop" => false,
                    _ => return None,
                },
            ))
        })
        .collect()
}

#[derive(Default)]
struct Decisions {
    notices: Vec<Diagnostic>,
    errors: Vec<Diagnostic>,
    omitted: usize,
    erase: Vec<std::ops::Range<usize>>,
    insert: BTreeMap<usize, String>,
    lost: BTreeSet<usize>,
}

impl Decisions {
    /// The voice reader should see the sign on exactly one note.
    /// Do not guess a lyric verse or combine conflicting marks.
    fn transfer(&mut self, mark: Xml<'_, '_>, destination: Xml<'_, '_>) -> bool {
        let tag = mark.tag_name().name();
        if mark.has_attribute("id") || xml::locally_hidden(mark) {
            return false;
        }
        let sound = tag == "tie";
        let existing = if sound {
            children(destination, "tie").any(|tie| tie.attribute("type") == mark.attribute("type"))
        } else {
            notation::notations(destination).any(|sign| {
                sign.has_tag_name(tag) && sign.attribute("type") == mark.attribute("type")
            })
        };
        if existing {
            return false;
        }
        let Some(last) = destination.last_child() else {
            return false;
        };
        let raw = &mark.document().input_text()[mark.range()];
        // XML normalizes physical line breaks in attributes to spaces.
        // Preserve line breaks in character data as references without
        // adding source lines at the destination.
        let mut in_tag = false;
        let mut quote = None;
        let mut one_line = String::new();
        for character in raw.replace("\r\n", "\n").chars() {
            match character {
                '<' => in_tag = true,
                '>' if quote.is_none() => in_tag = false,
                '\'' | '"' if in_tag && quote.is_none() => quote = Some(character),
                _ if quote == Some(character) => quote = None,
                '\r' | '\n' => {
                    one_line.push_str(if in_tag { " " } else { "&#10;" });
                    continue;
                }
                _ => {}
            }
            one_line.push(character);
        }
        let raw = one_line.as_str();
        let extra = self.insert.entry(last.range().end).or_default();
        if sound {
            extra.push_str(raw)
        } else {
            extra.push_str(&format!("<notations>{raw}</notations>"))
        }
        true
    }

    /// Leave out a sign and remember it so its other end can be left out too.
    fn remove_mark(&mut self, mark: Xml<'_, '_>, site: &str) {
        self.lost.insert(mark.range().start);
        self.erase.push(mark.range());
        let what = std::iter::once(mark)
            .chain(elements(mark))
            .map(|sign| sign.tag_name().name().replace('-', " "))
            .collect::<Vec<_>>()
            .join("/");
        self.notices.push(xml::notice(
            mark,
            HIDDEN_NOTE_MARK_DROPPED,
            format!("Left out {what} at {site}"),
        ));
    }

    /// Leave out a playback copy and treat any other hidden note as the option says.
    fn decide(
        &mut self,
        row: &Event<'_, '_>,
        targets: Targets<'_, '_>,
        action: Action,
        site: &str,
    ) {
        let note = row.note;
        match action {
            Action::Copy | Action::Silent => self.drop_note(
                row,
                targets,
                "the printed music already accounts for its sound",
                site,
            ),
            Action::Refuse => {
                if self.errors.len() < REPORT_LIMIT {
                    let reason = format!(
                        "This hidden note can sound and has no printed match ({site}). \
                         Use hidden_notes (--hidden-notes) to leave it out (drop) or print it (show)"
                    );
                    self.errors
                        .extend(at(note, HIDDEN_NON_CUE_NOTE, reason).diagnostics);
                } else {
                    self.omitted += 1;
                }
            }
            Action::Show => {
                for attr in note.attributes().filter(|attribute| {
                    attribute.name() == "print-object"
                        || attribute.name() == "color"
                            && attribute.value().len() == 9
                            && attribute.value().starts_with("#00")
                }) {
                    self.erase.push(attr.range());
                }
                self.notices.push(xml::notice(
                    note,
                    HIDDEN_NOTE_SHOWN,
                    format!("Printed the hidden note at {site}"),
                ));
            }
            Action::Drop => {
                self.drop_note(row, targets, "you chose to leave out hidden notes", site)
            }
        }
    }

    /// Preserve the rhythm and move a sign only when its new note is clear.
    fn drop_note(
        &mut self,
        row: &Event<'_, '_>,
        targets: Targets<'_, '_>,
        reason: &str,
        site: &str,
    ) {
        let note = row.note;
        self.notices.push(xml::notice(
            note,
            HIDDEN_NOTE_REMOVED,
            format!("Left out the hidden note at {site} because {reason}"),
        ));
        for lyric in children(note, "lyric") {
            self.notices.push(xml::notice(
                lyric,
                HIDDEN_NOTE_MARK_DROPPED,
                format!(
                    "Left out the lyric '{}' of the hidden note at {site}. Moving it might change \
                     the words of another note",
                    lyric
                        .descendants()
                        .filter(|node| node.is_text())
                        .filter_map(|node| node.text())
                        .collect::<String>()
                ),
            ));
        }
        let Targets {
            same: destination,
            local,
            voice_remains,
        } = targets;
        for sign in children(note, "tie").chain(notation::notations(note)) {
            let tag = sign.tag_name().name();
            if tag == "tuplet" {
                if !voice_remains {
                    self.notices.push(xml::notice(
                        sign,
                        HIDDEN_NOTE_MARK_DROPPED,
                        format!("Left out the tuplet sign at {site} but kept its timing"),
                    ));
                }
                continue;
            }
            let target = match tag {
                "fermata" | "slur" | "dynamics" => destination.or(local),
                "tie" | "tied" => destination.filter(|event| event.end == row.end),
                _ => destination,
            };
            if let Some(target) = target.filter(|event| self.transfer(sign, event.note)) {
                self.notices.push(xml::notice(
                    target.note,
                    HIDDEN_NOTE_MARK_MOVED,
                    format!(
                        "Moved the {} from {site} to a printed note",
                        tag.replace('-', " ")
                    ),
                ));
                self.erase.push(sign.range());
            } else {
                self.remove_mark(sign, site);
            }
        }
    }

    /// The edited source if it changed, and the notices, or the refusals of the whole score.
    fn revise(self, root: Xml<'_, '_>) -> Result<(Option<String>, Vec<Diagnostic>)> {
        if !self.errors.is_empty() {
            return Err(ImportError {
                diagnostics: self.errors,
                omitted: self.omitted,
            });
        }
        if self.erase.is_empty() && self.insert.is_empty() {
            return Ok((None, self.notices));
        }
        // Mask whole XML ranges without shifting the remaining signs.
        let mut bytes = root.document().input_text().as_bytes().to_vec();
        for span in self.erase {
            for byte in &mut bytes[span] {
                if !matches!(*byte, b'\r' | b'\n') {
                    *byte = b' ';
                }
            }
        }
        let masked = String::from_utf8(bytes).expect("whole XML ranges");
        let mut text = String::with_capacity(masked.len());
        let mut from = 0;
        for (offset, marks) in self.insert {
            text.push_str(&masked[from..offset]);
            text.push_str(&marks);
            from = offset;
        }
        text.push_str(&masked[from..]);
        Ok((Some(text), self.notices))
    }
}

/// Remove unprinted ink before testing playback copies, comparing heads or choosing sides.
/// A sound tie lives outside notations. Tuplet boundaries still describe the rhythm.
pub(crate) fn omit_signs(root: Xml<'_, '_>) -> Result<(Option<String>, Vec<Diagnostic>)> {
    let mut plan = Decisions::default();
    let mut removed = BTreeMap::new();
    let mut counts = BTreeMap::new();
    let mut spans: BTreeMap<_, (Xml<'_, '_>, bool)> = BTreeMap::new();
    for group in root
        .descendants()
        .filter(|row| row.has_tag_name("notations"))
    {
        let Some(note) = group
            .parent_element()
            .filter(|row| row.has_tag_name("note"))
        else {
            continue;
        };
        let part = note
            .ancestors()
            .find(|row| row.has_tag_name("part"))
            .and_then(|row| row.attribute("id"))
            .unwrap_or("?");
        let signs = elements(group).flat_map(|row| {
            let container = matches!(
                row.tag_name().name(),
                "technical" | "ornaments" | "articulations" | "dynamics"
            );
            (!container)
                .then_some(row)
                .into_iter()
                .chain(elements(row).filter(move |_| container))
        });
        for sign in signs {
            let tag = sign.tag_name().name();
            if tag == "tuplet" {
                continue;
            }
            // One end of a printed line can stand on a hidden note. `prepare` reads those.
            let hidden = xml::stated_print(note, sign) == Some(false);
            let mut omit = hidden;
            if matches!(
                tag,
                "slur"
                    | "tied"
                    | "wavy-line"
                    | "glissando"
                    | "slide"
                    | "hammer-on"
                    | "pull-off"
                    | "tremolo"
            ) && matches!(sign.attribute("type"), Some("start" | "stop"))
            {
                // Ties in a chord often all use number 1. Match the written pitch.
                let pitch = child(note, "pitch").filter(|_| tag == "tied");
                let key = (
                    part,
                    tag,
                    sign.attribute("number").unwrap_or("1"),
                    pitch.map(|row| {
                        (
                            value(note, "voice"),
                            value(row, "step"),
                            value(row, "alter"),
                            value(row, "octave"),
                        )
                    }),
                );

                // A stop may precede its start in a different voice.
                if let Some((other, was_hidden)) = spans
                    .remove(&key)
                    .filter(|(other, _)| sign.attribute("type") != other.attribute("type"))
                {
                    if hidden && !was_hidden {
                        removed.insert(other.range().start, other);
                    }
                    omit |= was_hidden;
                } else {
                    spans.insert(key, (sign, omit));
                }
            }
            if omit {
                removed.insert(sign.range().start, sign);
            }
            if hidden {
                let (_, count) = counts.entry((part, tag)).or_insert((sign, 0usize));
                *count += 1;
            }
        }
    }
    // Empty wrappers would still distinguish otherwise identical chord heads.
    let mut wrappers = BTreeMap::new();
    for sign in removed.values() {
        for parent in sign
            .ancestors()
            .skip(1)
            .take_while(|row| !row.has_tag_name("note"))
        {
            wrappers.insert(parent.range().start, parent);
        }
    }
    for (offset, group) in wrappers.into_iter().rev() {
        if elements(group).all(|row| removed.contains_key(&row.range().start)) {
            for row in elements(group) {
                removed.remove(&row.range().start);
            }
            removed.insert(offset, group);
        }
    }
    plan.erase.extend(removed.values().map(|row| row.range()));
    for ((part, tag), (sign, count)) in counts {
        plan.notices.push(xml::notice(
            sign,
            IGNORED_HIDDEN_NOTATION,
            format!("Left out the hidden {tag} signs in part {part} ({count})"),
        ));
    }
    common::notices::shorten(root, &mut plan.notices);
    plan.revise(root)
}

/// A mark may move to one printed note only. Ambiguity is permanent,
/// so no later note at the same onset can restore a unique destination.
#[derive(Default)]
struct Destinations<'a> {
    local: BTreeMap<(Rational, bool, &'a str), Option<usize>>,
    remaining: BTreeSet<&'a str>,
}

impl<'a> Destinations<'a> {
    fn collect(rows: &[Event<'a, '_>]) -> Self {
        let mut d = Self::default();
        for (i, row) in rows.iter().enumerate() {
            if !candidate(row.note) {
                d.remaining.insert(row.voice);
            }
            if row.printed {
                d.local
                    .entry((
                        row.start,
                        row.grace,
                        value(row.note, "staff").unwrap_or("1"),
                    ))
                    .and_modify(|p| *p = None)
                    .or_insert(Some(i));
            }
        }
        d
    }
}

#[derive(Clone, Copy)]
struct Targets<'a, 'i> {
    same: Option<&'a Event<'a, 'i>>,
    local: Option<&'a Event<'a, 'i>>,
    voice_remains: bool,
}

/// Decide what to print before reading any voice.
pub(crate) fn prepare(
    root: Xml<'_, '_>,
    mode: HiddenNotes,
    shared: &mut BTreeMap<usize, crate::common::playback::HeadLook>,
) -> Result<(Option<String>, Vec<Diagnostic>)> {
    if !root.descendants().any(needs_review) {
        return Ok((None, Vec::new()));
    }
    let mut plan = Decisions::default();
    for (part, cells) in ScoreSource::read(root)?.parts {
        if !cells
            .iter()
            .any(|(_, bar)| elements(*bar).any(needs_review))
        {
            continue;
        }
        let name = value(part, "part-name")
            .filter(|text| !text.is_empty())
            .or_else(|| part.attribute("id"))
            .unwrap_or("?");
        let tabs = tablature::Tablatures::read(&cells, &mut Output::default())?;
        let mut divisions = 0;

        // Keep pairs across measures so a sign is erased only if its partner is gone.
        let mut pairs = OpenMarks::new();
        for (header, bar) in cells {
            // The part cursor still needs division changes in measures without notes.
            let mut rows = events(bar, &mut divisions, &tabs)?;
            let review = playback::prepare(&mut rows, tremolos);
            for &(i, j) in &review.pairs {
                let note = rows[i].note;
                let head = child(note, "notehead").expect("a suppressed head");
                plan.erase.push(head.range());
                shared.insert(
                    note.range().start,
                    notation::shared_look(&rows[i], &rows[j])?,
                );
            }
            let positions = Destinations::collect(&rows);
            for row in rows.iter().filter(|row| candidate(row.note)) {
                let site = describe(row, header, name)?;
                let unique = |idx: &Option<usize>| idx.map(|j| &rows[j]);
                let targets = Targets {
                    same: review
                        .printed
                        .get(&(row.start, row.grace, row.sound))
                        .and_then(unique),
                    local: positions
                        .local
                        .get(&(
                            row.start,
                            row.grace,
                            value(row.note, "staff").unwrap_or("1"),
                        ))
                        .and_then(unique),
                    voice_remains: positions.remaining.contains(row.voice),
                };
                plan.decide(row, targets, review.decide(row, mode), &site);
            }
            drop_unpaired_marks(&mut plan, &mut pairs, &rows, name);
        }
    }
    common::notices::shorten(root, &mut plan.notices);
    // Masking leaves byte positions intact. Only transferred signs before
    // the note shift its address when the voice reader reparses the part.
    if !plan.insert.is_empty() && !shared.is_empty() {
        let mut edits = plan.insert.iter().peekable();
        let mut shift = 0;
        for (start, look) in std::mem::take(shared) {
            while let Some((_, marks)) = edits.next_if(|(at, _)| **at <= start) {
                shift += marks.len();
            }
            shared.insert(start + shift, look);
        }
    }
    plan.revise(root)
}

/// Name the measure, part and sound even if the file has no line breaks.
fn describe(row: &Event<'_, '_>, header: Xml<'_, '_>, name: &str) -> Result<String> {
    let note = row.note;
    let pitch = match row.sound {
        Sound::Pitch(_) => context::pitch(child(note, "pitch").expect("pitched event"), (0, 0))?,
        Sound::Instrument(id) => format!("unpitched instrument {id}"),
        Sound::Kit(_, (_, pitch)) => format!("drum key {pitch}"),
        Sound::Drum(step, octave, head) => format!(
            "unpitched {}{} {head}",
            step.unwrap_or("?"),
            octave.unwrap_or("")
        ),
    };
    Ok(format!(
        "measure {}, part {name}, {pitch}",
        header.attribute("number").unwrap_or("?")
    ))
}

type OpenMarks<'a, 'i> =
    BTreeMap<(&'a str, &'a str, Option<(Sound<'a>, &'a str)>), (Xml<'a, 'i>, bool)>;

/// A sign that crosses a barline may lose its other end in a later measure.
fn drop_unpaired_marks<'a, 'i>(
    plan: &mut Decisions,
    pairs: &mut OpenMarks<'a, 'i>,
    rows: &[Event<'a, 'i>],
    name: &str,
) {
    for row in rows {
        let note = row.note;
        for mark in children(note, "tie")
            .chain(notation::notations(note))
            .filter(|sign| {
                matches!(
                    sign.tag_name().name(),
                    "tie" | "tied" | "slur" | "glissando" | "slide"
                )
            })
        {
            let tag = mark.tag_name().name();
            let key = (
                tag,
                mark.attribute("number").unwrap_or("1"),
                (tag == "tie" || tag == "tied").then_some((row.sound, row.voice)),
            );
            let dropped = plan.lost.contains(&mark.range().start);
            match mark.attribute("type") {
                Some("start") => {
                    pairs.insert(key, (mark, dropped));
                }
                Some("stop") => {
                    if let Some((start, lost)) = pairs.remove(&key) {
                        if dropped != lost {
                            let other = if dropped { start } else { mark };
                            plan.erase.push(other.range());
                            let reason = format!(
                                "Left out the {tag} in part {name} because the note at the other \
                                 end was left out"
                            );
                            plan.notices
                                .push(xml::notice(other, HIDDEN_NOTE_MARK_DROPPED, reason));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
