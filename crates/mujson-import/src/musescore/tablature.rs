//! A tablature prints either its own rhythm or a second view of a whole staff.
use super::*;
use common::tablature::{host, order, pairs, Attack, Note, PARTIAL};
use cursor::{Cursor, Kind};
use mujson_core::codes::INVALID_STRING_NUMBER;

/// Measure, host position, performed length and the normal grace index.
/// A leading grace is at the next attack and a trailing one at the preceding end.
type Time = (usize, Rational, Rational, i32);

#[derive(Default)]
struct Row<'a, 'i> {
    notes: Vec<Note<Time, Xml<'a, 'i>>>,
    directions: BTreeMap<(usize, Rational), Vec<Xml<'a, 'i>>>,
    rests: BTreeMap<Time, Xml<'a, 'i>>,
    omitted: Vec<(Xml<'a, 'i>, String)>,
}

fn tuning(instrument: Xml<'_, '_>) -> Result<Vec<i32>> {
    let shift = number::<i32>(instrument, "transposeChromatic", INVALID)?.unwrap_or(0);
    let Some(data) = child(instrument, "StringData") else {
        return Ok(vec![]);
    };
    // The file lists strings from the last to the first, even for re-entrant tunings.
    let mut strings = children(data, "string")
        .map(|n| {
            n.text()
                .and_then(|v| v.trim().parse::<i32>().ok())
                .and_then(|p| p.checked_add(shift))
                .filter(|p| (0..=127).contains(p))
                .ok_or_else(|| {
                    at(
                        n,
                        INVALID,
                        "Give each open string a sounding pitch in the range 0 to 127",
                    )
                })
        })
        .collect::<Result<Vec<_>>>()?;
    strings.reverse();
    Ok(strings)
}

fn open(p: i32) -> OpenString {
    let name = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ][p as usize % 12];
    OpenString(format!("{name}{}", p / 12 - 1))
}

pub(super) fn is_number(n: Xml<'_, '_>) -> bool {
    matches!(value(n, "style"), Some("String Number" | "string_number"))
}

pub(super) fn printed_number<'a, 'i>(note: Xml<'a, 'i>) -> Result<Option<(u32, Xml<'a, 'i>)>> {
    let mut found = None;
    for n in children(note, "Fingering").filter(|n| !hidden(*n) && is_number(*n)) {
        let number = value(n, "text")
            .map(printed)
            .unwrap_or_default()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| {
                at(
                    n,
                    INVALID_STRING_NUMBER,
                    "Give this note a positive string number",
                )
            })?;
        if found.is_some_and(|(other, _)| other != number) {
            return Err(at(
                n,
                INVALID_STRING_NUMBER,
                "Two printed string numbers disagree on this note",
            ));
        }
        found = Some((number, n));
    }
    Ok(found)
}

fn position(note: Xml<'_, '_>) -> Result<(u32, i32)> {
    let string = integer(note, "string")?
        .checked_add(1)
        .filter(|n| *n > 0)
        .ok_or_else(|| at(note, INVALID_STRING_NUMBER, "Check the string of this note"))?;
    let fret = integer(note, "fret")?;
    Ok((string as u32, fret))
}

fn sign_key<'a, 'i>(s: Xml<'a, 'i>) -> (&'a str, Option<&'a str>, Option<&'a str>, String) {
    (
        s.tag_name().name(),
        s.attribute("type"),
        value(s, "subtype"),
        visible_text(s),
    )
}

impl<'a, 'i: 'a> Reader<'a, 'i> {
    pub(super) fn tuning(
        &mut self,
        decl: Xml<'a, 'i>,
        part: Xml<'a, 'i>,
        bars: &[Xml<'a, 'i>],
    ) -> Result<Option<Tablature>> {
        let Some(kind) =
            child(decl, "StaffType").filter(|k| k.attribute("group") == Some("tablature"))
        else {
            return Ok(None);
        };
        let strings = child(part, "Instrument")
            .map(tuning)
            .transpose()?
            .unwrap_or_default();
        if !(1..=32).contains(&strings.len()) {
            return Err(at(
                decl,
                UNSUPPORTED_MUSESCORE_STAFF,
                "Give this tablature a tuning for each string",
            ));
        }
        for change in bars
            .iter()
            .flat_map(|b| b.descendants())
            .filter(|n| n.has_tag_name("InstrumentChange"))
        {
            if let Some(inst) =
                child(change, "Instrument").filter(|v| child(*v, "StringData").is_some())
            {
                if tuning(inst)? != strings {
                    return Err(at(
                        change,UNSUPPORTED_MUSESCORE_STAFF,
                        "The tuning changes here. A tablature needs one tuning throughout the piece",
                    ));
                }
            }
        }
        if let Some(lines) = child(kind, "lines") {
            if lines
                .text()
                .is_none_or(|v| v.trim().parse::<usize>().ok() != Some(strings.len()))
            {
                self.warn(lines, MUSESCORE_PRINT_LOSS, common::tablature::LINE_COUNT);
            }
        }
        for (field, lost) in [
            ("useNumbers", "letters for frets"),
            ("onLines", "frets between the lines"),
            ("upsideDown", "reversed string order"),
        ] {
            if value(kind, field) == Some(if field == "upsideDown" { "1" } else { "0" }) {
                self.warn(
                    kind,MUSESCORE_PRINT_LOSS,
                    format!("The tablature uses {lost}. Used numbers on the lines with string 1 at the top"),
                );
            }
        }
        Ok(Some(Tablature {
            strings: strings.into_iter().map(open).collect(),
            capo: None,
            shows: None,
        }))
    }

    /// Reuse the normal review of each bar. All voices must be included
    /// before a tablature can become a view with no sounding voice of its own.
    pub(super) fn tablatures(
        &mut self,
        part: &mut Part,
        tracks: std::ops::Range<usize>,
    ) -> Result<Vec<hidden_notes::Preview<'a, 'i>>> {
        let mut reviews = vec![];
        if !tracks.clone().any(|j| self.input.staffs[j].tab) {
            return Ok(reviews);
        }
        let mut rows: Vec<Row> = tracks.clone().map(|_| Row::default()).collect();
        let mut stretch = vec![Rational::ONE; tracks.end];
        for m in 0..self.input.lengths.len() {
            let copies = self.preview(tracks.clone(), m, &stretch)?;
            for (j, row) in tracks.clone().zip(&mut rows) {
                self.index_bar(j, m, &mut stretch[j], row, &copies)?;
            }
            reviews.push(copies);
        }
        for row in &mut rows {
            order(&mut row.notes);
            row.directions
                .values_mut()
                .for_each(|v| v.sort_by_cached_key(|n| sign_key(*n)));
        }
        let mut used = BTreeSet::new();
        for (i, row) in rows.iter().enumerate() {
            let Some(tab) = part.staves[i].tablature.as_mut() else {
                continue;
            };
            let j = tracks.start + i;
            self.check_frets(j, row, tab)?;
            let options = rows
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != i)
                .map(|(k, row)| {
                    (
                        k,
                        self.input.staffs[tracks.start + k].tab,
                        row.notes.as_slice(),
                    )
                });
            let Some(k) = host(&row.notes, options, &mut used)
                .map_err(|n| at(n, UNSUPPORTED_MUSESCORE_TAB, PARTIAL))?
            else {
                continue;
            };
            let other = tracks.start + k;
            let beside = &rows[k];
            self.transfer_strings(row, beside)?;
            tab.shows = Some(self.input.staffs[other].id.clone());

            let track = &mut self.input.staffs[j];
            track.showing = true;
            part.voices.retain(|v| v.staff != track.id);
            if track.extra_rhythm {
                self.warn(
                    row.notes[0].node,
                    MUSESCORE_PRINT_LOSS,
                    "Left out the separate rhythm on the tablature beside the staff",
                );
            }
        }
        Ok(reviews)
    }

    fn transfer_strings(&mut self, row: &Row<'a, 'i>, beside: &Row<'a, 'i>) -> Result<()> {
        for (a, b) in pairs(&row.notes, &beside.notes) {
            let string = a.string.expect("checked at the tablature");
            if b.string.is_some_and(|s| s != string) {
                return Err(at(
                    b.node,
                    INVALID_STRING_NUMBER,
                    format!(
                        "The printed string number disagrees with string {string} in the tablature"
                    ),
                ));
            }
            self.input.strings.insert(b.node.range().start, string);
            self.tab_signs(a.node, Some(b.node));
        }
        for (time, &rest) in &row.rests {
            self.tab_signs(rest, beside.rests.get(time).copied());
        }
        for (at, signs) in &row.directions {
            let mut others = beside
                .directions
                .get(at)
                .into_iter()
                .flatten()
                .map(|n| sign_key(*n))
                .peekable();
            for &sign in signs {
                let key = sign_key(sign);
                while others.peek().is_some_and(|k| *k < key) {
                    others.next();
                }
                if others.peek() == Some(&key) {
                    others.next();
                    continue;
                }
                self.warn(
                    sign,
                    MUSESCORE_PRINT_LOSS,
                    "Left out a direction found only on the tablature beside the staff",
                );
            }
        }
        for (n, message) in &row.omitted {
            self.warn(*n, HIDDEN_NOTE_REMOVED, message);
        }
        Ok(())
    }

    fn index_bar(
        &self,
        j: usize,
        m: usize,
        ratio: &mut Rational,
        row: &mut Row<'a, 'i>,
        copies: &hidden_notes::Preview,
    ) -> Result<()> {
        for (v, voice) in children(self.input.staffs[j].bars[m], "voice").enumerate() {
            let mut cursor = Cursor::new(*ratio, self.input.lengths[m]);
            for chord in elements(voice) {
                let (duration, grace, attack) = match cursor.step(chord)?.kind {
                    Kind::Timed(t) => (
                        t.duration,
                        0,
                        Attack::Timed {
                            value: t.kind.as_str(),
                            dots: t.dots.unwrap_or(0),
                            paired: t.paired,
                        },
                    ),
                    Kind::Grace {
                        name,
                        slash,
                        after,
                        index,
                    } => (
                        Rational::ZERO,
                        index,
                        Attack::Grace {
                            dots: 0,
                            value: name,
                            slash,
                            after,
                        },
                    ),
                    Kind::Sign if !hidden(chord) && rhythm::instruction(chord).is_some() => {
                        row.directions
                            .entry((m, cursor.at))
                            .or_default()
                            .push(chord);
                        continue;
                    }
                    _ => continue,
                };
                let time = (m, cursor.at, duration, grace);

                if chord.has_tag_name("Rest") {
                    if !hidden(chord) {
                        row.rests.insert(time, chord);
                    }
                    continue;
                }
                let shift = self.octave(
                    j,
                    Position {
                        bar: m,
                        at: cursor.at,
                    },
                );
                for node in children(chord, "Note") {
                    let place = ties::Place {
                        bar: m as i32,
                        staff: j as i32,
                        voice: v as i32,
                        beat: cursor.at,
                        head: 0,
                        grace: None,
                    };
                    if let Some(reason) = copies
                        .removal(node)
                        .map_err(|e| place.locate(e, self.input.sites.at(node)))?
                    {
                        let site = format!("measure {}, staff {}, voice {}", m + 1, j + 1, v + 1);
                        row.omitted
                            .push((node, copies.message(node, reason, &site)));
                        continue;
                    }
                    let midi = rhythm::pitch(shift, node, self.input.sheet.concert)?.0;
                    let cue =
                        value(chord, "small") == Some("1") || value(node, "small") == Some("1");
                    let string = if self.input.staffs[j].tab {
                        Some(position(node)?.0)
                    } else {
                        printed_number(node)?.map(|p| p.0)
                    };
                    row.notes.push(Note {
                        attack,
                        string,
                        node,
                        midi,
                        cue,
                        time,
                    });
                }
            }
            *ratio = cursor.stretch;
        }
        Ok(())
    }

    fn check_frets(&mut self, j: usize, row: &Row<'a, 'i>, tab: &mut Tablature) -> Result<()> {
        let track = &self.input.staffs[j];
        let mut capo = None;
        for n in track
            .bars
            .iter()
            .flat_map(|b| b.descendants())
            .filter(|n| n.has_tag_name("Capo"))
        {
            let fret = number::<u8>(n, "fretPosition", INVALID)?;
            if let Some(f) = fret {
                if f > 24 {
                    return Err(at(n, UNSUP, "The capo must be between frets 0 and 24"));
                }
                if capo.is_some_and(|p| p != f) {
                    return Err(at(
                        n,
                        UNSUP,
                        "The capo changes here. One tablature needs one capo throughout",
                    ));
                }
                capo = Some(f)
            }
        }
        // A capo symbol alone does not say where fret zero is. Require the
        // same offset at every attack, including open strings and graces.
        let mut offset = None;
        for note in &row.notes {
            let n = note.node;
            let (string, fret) = position(n)?;
            let Some(open) = tab.strings.get(string as usize - 1) else {
                return Err(at(
                    n,
                    INVALID_STRING_NUMBER,
                    format!("There is no string {string} on this tablature"),
                ));
            };
            let pitch = mujson_core::Pitch::parse(&open.0)
                .ok_or_else(|| at(n, INVALID_STRING_NUMBER, "Check the tuning of this string"))?
                .midi();
            let delta = i64::from(note.midi - pitch) - i64::from(fret);
            if fret < 0
                || (delta != 0 && Some(delta) != capo.map(i64::from))
                || offset.is_some_and(|d| d != delta)
            {
                let measure = note.time.0 + 1;
                let staff = j - track.first + 1;
                let midi = note.midi;
                return Err(at(
                    n,
                    INVALID_STRING_NUMBER,
                    format!(
                    "Measure {measure}, staff {staff}: the sounding pitch ({midi}) does not match \
                     fret {fret} of string {string} (open pitch {pitch})"
                ),
                ));
            }
            offset = Some(delta);
            self.input.strings.insert(n.range().start, string);
        }
        if offset.is_some_and(|v| v > 0) {
            tab.capo = capo
        }
        Ok(())
    }

    fn tab_signs(&mut self, n: Xml<'a, 'i>, other: Option<Xml<'a, 'i>>) {
        let signs = |head: Xml<'a, 'i>| {
            let parent = head.parent_element().filter(|p| p.has_tag_name("Chord"));
            elements(head)
                .chain(parent.into_iter().flat_map(elements))
                .filter(|s| !hidden(*s) && !is_number(*s))
                .filter_map(|s| hidden_notes::sign_name(s).map(|name| (s, name, sign_key(s))))
                .collect::<Vec<_>>()
        };
        let beside: BTreeSet<_> = other
            .map(signs)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, _, key)| key)
            .collect();
        for (sign, name, key) in signs(n) {
            if !beside.contains(&key) {
                self.warn(
                    sign,
                    MUSESCORE_PRINT_LOSS,
                    format!("Left out the {name} found only on the tablature beside the staff"),
                );
            }
        }
    }
}

pub(super) fn number_style(
    reader: &mut Reader<'_, '_>,
    number: u32,
    sign: Xml<'_, '_>,
    head: &mut Head,
) {
    let shown = head.string.is_some();
    head.string = Some(number);
    let print = common::tablature::print_number(true, shown);
    let placement = lines::side(value(sign, "placement"));
    let face = reader.face(sign);
    if print.is_some() || placement.is_some() || !face.is_plain() {
        let row = StringStyle {
            of: marks::name(head, &reader.out.names),
            print,
            bracketed: None,
            enclosure: face.enclosure.clone(),
            placement,
            color: face.color.clone(),
            size: None,
            font: face.font(),
        };
        push(&mut reader.out.appearance.string, row);
    }
}
