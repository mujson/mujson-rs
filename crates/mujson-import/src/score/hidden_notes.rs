//! Identify playback copies and decide which hidden notes and signs to print.
//! Compare only with notes printed in the file, never with notes the option reveals.
use super::*;
use crate::{HiddenNotes, ImportError};

/// Locations shown for refusals and for each notice code. Count all further findings.
const REPORT_LIMIT: usize = 32;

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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sound<'a> {
    Pitch(i32),
    Instrument(&'a str),
    Drum(Option<&'a str>, Option<&'a str>, &'a str),
}

struct Event<'a, 'i> {
    note: Xml<'a, 'i>,
    sound: Sound<'a>,
    start: Rational,
    end: Rational,
    grace: bool,
    voice: &'a str,
    printed: bool,
    tremolo: Option<(Rational, Rational)>,
}

impl Event<'_, '_> {
    /// Whether the printed music already accounts for this sound.
    fn copy_of(&self, printed_note: &Self) -> bool {
        if !self.grace
            && self.sound == printed_note.sound
            && printed_note
                .tremolo
                .is_some_and(|(start, end)| start <= self.start && self.end <= end)
        {
            return true;
        }
        if self.grace != printed_note.grace
            || printed_note.start > self.start
            || printed_note.end < self.end
        {
            return false;
        }
        if self.grace {
            return self.start == printed_note.start && self.sound == printed_note.sound;
        }
        // This also covers a rolled chord. Each printed head supplies
        // exactly its own pitch, never the intervening scale degrees.
        if self.sound == printed_note.sound {
            return true;
        }
        let (Sound::Pitch(hidden), Sound::Pitch(printed)) = (self.sound, printed_note.sound) else {
            return false;
        };
        hidden.abs_diff(printed) <= 4
            && notation::notations(printed_note.note)
                .flat_map(elements)
                .any(|sign| {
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
                let sound = if let Some(pitch) = child(node, "pitch") {
                    Sound::Pitch(context::concert_pitch(pitch, (0, 0))?.1.midi())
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
                let staff = context::staff_number(node, value(node, "staff"))?;
                let printed = !xml::hidden(node)
                    && value(node, "notehead") != Some("none")
                    && !tabs.shows_another(staff);
                rows.push(Event {
                    note: node,
                    sound,
                    start,
                    end: xml::add(node, start, duration)?,
                    voice,
                    grace,
                    printed,
                    tremolo: None,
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

/// Either printed pitch can sound throughout a two-note tremolo.
/// Keep the note times for ties, ornaments and placing signs.
fn pair_tremolos(rows: &mut [Event<'_, '_>]) {
    let mut starts = BTreeMap::new();
    for index in 0..rows.len() {
        let Event {
            note,
            voice,
            printed,
            grace,
            ..
        } = rows[index];
        if !printed || grace {
            continue;
        }
        for mark in notation::notations(note)
            .flat_map(|group| children(group, "tremolo"))
            .filter(|mark| !xml::hidden(*mark))
        {
            let key = (voice, mark.attribute("number").unwrap_or("1"));
            match mark.attribute("type") {
                Some("start") => {
                    starts.insert(key, index);
                }
                Some("stop") => {
                    if let Some(first) = starts.remove(&key) {
                        let span = Some((rows[first].start, rows[index].end));
                        rows[first].tremolo = span;
                        rows[index].tremolo = span;
                    }
                }
                _ => {}
            }
        }
    }
}

/// A printed tie can account for several shorter playback notes.
fn extend_ties(rows: &mut [Event<'_, '_>]) {
    let mut stops = BTreeMap::new();
    for row in rows
        .iter_mut()
        .filter(|event| event.printed && !event.grace)
        .rev()
    {
        if tie(row.note, "start") {
            if let Some(&end) = stops.get(&(row.voice, row.sound, row.end)) {
                row.end = end;
            }
        }
        if tie(row.note, "stop") {
            stops.insert((row.voice, row.sound, row.start), row.end);
        }
    }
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
        rows: &[Event<'_, '_>],
        mode: HiddenNotes,
        site: &str,
    ) {
        let note = row.note;
        if rows.iter().any(|other| other.printed && row.copy_of(other)) {
            self.drop_note(
                row,
                rows,
                "the printed music already accounts for its sound",
                site,
            );
            return;
        }
        match mode {
            HiddenNotes::Refuse => {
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
            HiddenNotes::Show => {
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
            HiddenNotes::Drop => {
                self.drop_note(row, rows, "you chose to leave out hidden notes", site)
            }
        }
    }

    /// Preserve the rhythm and move a sign only when its new note is clear.
    fn drop_note(&mut self, row: &Event<'_, '_>, rows: &[Event<'_, '_>], reason: &str, site: &str) {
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
        let same_time = |event: &&Event<'_, '_>| {
            event.printed && event.start == row.start && event.grace == row.grace
        };
        let mut matching = rows
            .iter()
            .filter(same_time)
            .filter(|event| event.sound == row.sound);
        let destination = matching.next().filter(|_| matching.next().is_none());
        let mut staff = rows.iter().filter(same_time).filter(|event| {
            value(note, "staff").unwrap_or("1") == value(event.note, "staff").unwrap_or("1")
        });
        let local = staff.next().filter(|_| staff.next().is_none());
        for sign in children(note, "tie").chain(notation::notations(note)) {
            let tag = sign.tag_name().name();
            if tag == "tuplet" {
                if rows
                    .iter()
                    .all(|event| event.voice != row.voice || candidate(event.note))
                {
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

/// Decide what to print before reading any voice.
pub(crate) fn prepare(
    root: Xml<'_, '_>,
    mode: HiddenNotes,
) -> Result<(Option<String>, Vec<Diagnostic>)> {
    if !root.descendants().any(candidate) {
        return Ok((None, Vec::new()));
    }
    let mut plan = Decisions::default();
    for (part, cells) in ScoreSource::read(root)?.parts {
        if !cells.iter().any(|(_, bar)| elements(*bar).any(candidate)) {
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
            rows.sort_by_key(|event| event.start);
            pair_tremolos(&mut rows);
            extend_ties(&mut rows);
            for row in rows.iter().filter(|row| candidate(row.note)) {
                let site = describe(row, header, name)?;
                plan.decide(row, &rows, mode, &site);
            }
            drop_unpaired_marks(&mut plan, &mut pairs, &rows, name);
        }
    }
    shorten(root, &mut plan.notices);
    plan.revise(root)
}

/// Name the measure, part and sound even if the file has no line breaks.
fn describe(row: &Event<'_, '_>, header: Xml<'_, '_>, name: &str) -> Result<String> {
    let note = row.note;
    let pitch = match row.sound {
        Sound::Pitch(_) => context::pitch(child(note, "pitch").expect("pitched event"), (0, 0))?,
        Sound::Instrument(id) => format!("unpitched instrument {id}"),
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

/// Keep the first locations for each code and count the rest.
fn shorten(root: Xml<'_, '_>, notices: &mut Vec<Diagnostic>) {
    let mut counts = BTreeMap::new();
    notices.retain(|notice| {
        let count = counts.entry(notice.code).or_insert(0);
        *count += 1;
        *count <= REPORT_LIMIT
    });
    for (code, count) in counts {
        if count > REPORT_LIMIT {
            notices.push(xml::notice(
                root,
                code,
                format!(
                    "{} more occurrences of {code} ({count} in all)",
                    count - REPORT_LIMIT
                ),
            ));
        }
    }
}
