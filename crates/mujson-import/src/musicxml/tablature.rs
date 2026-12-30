//! Tablatures: their strings, the staff that one shows, and the strings of the notes.
use super::*;
use crate::ImportError;
use mujson_core::codes::{INVALID_APPEARANCE_PROPERTIES, INVALID_STRING_NUMBER};
use mujson_core::Pitch;

type Interval = (i16, i16);

/// Measure, onset, duration, and the number among the graces before the same onset.
type Time = (usize, i64, i64, usize);

const TUNING: [&str; 3] = ["tuning-step", "tuning-alter", "tuning-octave"];

#[derive(Default)]
pub(super) struct Tablatures {
    staves: BTreeMap<u16, Strings>,
    /// The strings of the notes that a tablature shows, by the place of the note in the source.
    shown: BTreeMap<usize, u32>,
}

struct Strings {
    /// The open strings, string 1 first.
    open: Vec<Pitch>,
    names: Vec<String>,
    capo: Option<u8>,
    /// Its notes are written at concert pitch in a part that transposes.
    concert: bool,
    shows: Option<u16>,
}

/// The printed notes and the rests of a staff.
#[derive(Default)]
struct Staff<'a, 'i> {
    notes: Vec<Note<'a, 'i>>,
    rests: Vec<(Time, Xml<'a, 'i>)>,
}

use crate::common::tablature::{host, order, pairs, print_number, PARTIAL};
type Note<'a, 'i> = crate::common::tablature::Note<Time, Xml<'a, 'i>>;

impl Tablatures {
    pub(super) fn read<'a, 'i>(
        measures: &[(Xml<'a, 'i>, Xml<'a, 'i>)],
        out: &mut Output,
    ) -> Result<Self> {
        let attributes = || {
            let content = measures.iter().map(|&(_, content)| content);
            content.flat_map(|content| children(content, "attributes"))
        };
        // Of each staff its clefs and its details.
        let mut staves = BTreeMap::<u16, [Vec<Xml<'a, 'i>>; 2]>::new();
        for (index, tag) in ["clef", "staff-details"].into_iter().enumerate() {
            for row in attributes().flat_map(|row| children(row, tag)) {
                let staff = context::staff_number(row, row.attribute("number"))?;
                staves.entry(staff).or_default()[index].push(row);
            }
        }
        let is_tab = |clef: &&Xml<'_, '_>| value(**clef, "sign") == Some("TAB");
        let mut found = Vec::new();
        for (staff, [clefs, rows]) in &staves {
            let details = || rows.iter();
            let declared = || details().find(|row| value(**row, "staff-type") == Some("tablature"));
            let Some(&tablature) = clefs.iter().find(is_tab).or_else(declared) else {
                let tuned = ["staff-tuning", "capo"].into_iter();
                let mut tuned =
                    tuned.flat_map(|tag| details().filter_map(move |row| child(*row, tag)));
                if let Some(row) = tuned.next() {
                    out.notices.push(xml::notice(
                        row,
                        MUSICXML_TABLATURE_LOSS,
                        "Left out the tuning or capo because this staff is not a tablature",
                    ));
                }
                continue;
            };
            if let Some(clef) = clefs.iter().find(|clef| !is_tab(clef)) {
                return Err(at(
                    *clef,
                    UNSUPPORTED_MUSICXML_TAB,
                    "This staff has both a tablature clef and another clef. MuJSON needs it to \
                     use tablature throughout or not at all",
                ));
            }
            found.push((*staff, tablature, Strings::read(tablature, rows, out)?));
        }
        let mut result = Self::default();
        if found.is_empty() {
            return Ok(result);
        }
        let interval = interval(attributes())?;
        let mut printed = printed(measures)?;
        for (staff, tablature, mut strings) in found {
            let notes = printed.get(&staff).map_or(&[][..], |row| &row.notes);
            strings.settle(tablature, notes, interval, out)?;
            result.staves.insert(staff, strings);
        }
        for (staff, row) in &mut printed {
            if !result.is_concert(*staff) {
                for note in &mut row.notes {
                    note.midi += i32::from(interval.1);
                }
            }
        }
        for staff in printed.values_mut() {
            for note in &mut staff.notes {
                note.string = written_string(note.node).ok().flatten().map(|(s, _)| s);
            }
            order(&mut staff.notes);
        }
        let mut used = BTreeSet::new();
        let staves: Vec<_> = result.staves.keys().copied().collect();
        for staff in staves {
            result.show(staff, &printed, &mut used, out)?;
        }
        Ok(result)
    }

    fn show(
        &mut self,
        staff: u16,
        printed: &BTreeMap<u16, Staff<'_, '_>>,
        used: &mut BTreeSet<u16>,
        out: &mut Output,
    ) -> Result<()> {
        let Some(tab) = printed.get(&staff).filter(|s| !s.notes.is_empty()) else {
            return Ok(());
        };
        let others = printed
            .iter()
            .filter(|(k, _)| **k != staff)
            .map(|(&k, row)| (k, self.has(k), row.notes.as_slice()));
        let Some(other) = host(&tab.notes, others, used)
            .map_err(|node| at(node, UNSUPPORTED_MUSICXML_TAB, PARTIAL))?
        else {
            return Ok(());
        };
        let beside = &printed[&other];
        for (note, shown) in pairs(&tab.notes, &beside.notes) {
            let string = note.string.expect("checked at the tablature");
            self.shown.insert(shown.node.range().start, string);
            report_signs(note.node, &[shown.node], out);
        }
        let mut rests = BTreeMap::<_, Vec<_>>::new();
        for &((m, at, ..), rest) in &beside.rests {
            rests.entry((m, at)).or_default().push(rest);
        }
        for &((m, at, ..), rest) in &tab.rests {
            report_signs(rest, rests.get(&(m, at)).map_or(&[], Vec::as_slice), out);
        }
        self.staves.get_mut(&staff).expect("a tablature").shows = Some(other);
        Ok(())
    }

    /// Whether the staff is a tablature.
    pub(super) fn has(&self, staff: u16) -> bool {
        self.staves.contains_key(&staff)
    }

    /// Whether the staff prints the notes of another one, so that its own are read already.
    pub(super) fn shows_another(&self, staff: u16) -> bool {
        self.staves
            .get(&staff)
            .is_some_and(|row| row.shows.is_some())
    }

    pub(super) fn is_concert(&self, staff: u16) -> bool {
        self.staves.get(&staff).is_some_and(|row| row.concert)
    }

    /// The string of a note: the written one, or that of the tablature that shows it.
    pub(super) fn string(&self, note: Xml<'_, '_>) -> Result<Option<u32>> {
        let written = written_string(note)?;
        let shown = self.shown.get(&note.range().start).copied();
        if let Some(((own, node), shown)) = written.zip(shown) {
            if own != shown {
                return Err(at(
                    node,
                    INVALID_STRING_NUMBER,
                    format!("This note is on string {own}, but on string {shown} in the tablature beside \
                     it"),
                ));
            }
        }
        Ok(shown.or(written.map(|(string, _)| string)))
    }

    /// The record of a tablature; `name` names its staves.
    pub(super) fn of(&self, staff: u16, name: impl Fn(u16) -> String) -> Option<Tablature> {
        let row = self.staves.get(&staff)?;
        Some(Tablature {
            strings: row.names.iter().cloned().map(OpenString).collect(),
            capo: row.capo,
            shows: row.shows.map(name),
        })
    }
}

impl Strings {
    fn read(tablature: Xml<'_, '_>, rows: &[Xml<'_, '_>], out: &mut Output) -> Result<Self> {
        let refuse = |node, message| Err(at(node, UNSUPPORTED_MUSICXML_TAB, message));
        let mut open = Vec::new();
        let mut capo = None;
        for &row in rows {
            // MusicXML counts the lines from the lowest one, the strings from the highest.
            let mut lines = BTreeMap::new();
            for tuning in children(row, "staff-tuning") {
                let line = tuning.attribute("line").and_then(|line| line.parse().ok());
                let pitch = context::pitch_of(tuning, TUNING, (0, 0))?;
                lines.insert(std::cmp::Reverse(line.unwrap_or(0_usize)), pitch);
            }
            if let Some(tuning) = child(row, "staff-tuning") {
                let count = children(row, "staff-tuning").count();
                if !lines.keys().map(|line| line.0).eq((1..=count).rev()) {
                    return refuse(tuning, "Number the tuned strings in order starting at 1");
                }
                let strings: Vec<_> = lines.into_values().collect();
                if !open.is_empty() && open != strings {
                    return refuse(
                        tuning,
                        "In MuJSON a tablature has one tuning for the whole piece",
                    );
                }
                open = strings;
            }
            if let Some(node) = child(row, "capo") {
                let fret = number::<u8>(row, "capo", UNSUPPORTED_MUSICXML_TAB)?;
                if row != rows[0] && fret != capo {
                    return refuse(
                        node,
                        "In MuJSON a tablature has one capo for the whole piece",
                    );
                }
                capo = fret;
            }
        }
        if open.is_empty() {
            return refuse(
                tablature,
                "This tablature does not say how its strings are tuned",
            );
        }
        for lines in rows.iter().filter_map(|row| child(*row, "staff-lines")) {
            if lines.text().map(str::trim) != Some(&open.len().to_string()) {
                out.notices.push(xml::notice(
                    lines,
                    MUSICXML_STAFF_LINES_LOSS,
                    crate::common::tablature::LINE_COUNT,
                ));
            }
        }
        for row in rows {
            if row.attribute("show-frets") == Some("letters") {
                out.notices.push(xml::notice(
                    *row,
                    MUSICXML_TABLATURE_LOSS,
                    "This tablature uses letters for frets. Used numbers instead",
                ));
            }
        }
        Ok(Self {
            open,
            names: Vec::new(),
            capo: capo.filter(|fret| *fret != 0),
            concert: false,
            shows: None,
        })
    }

    /// Compares the pitches of the notes with their frets, which tells how the pitches and the
    /// tuning are written in a part that transposes, and makes the tuning one of concert pitches.
    fn settle(
        &mut self,
        tablature: Xml<'_, '_>,
        notes: &[Note<'_, '_>],
        interval: Interval,
        out: &mut Output,
    ) -> Result<()> {
        let shift = i32::from(interval.1);
        let mut found = None;
        for note in notes {
            let Some((string, node)) = written_string(note.node)? else {
                return Err(at(
                    note.node,
                    UNSUPPORTED_MUSICXML_TAB,
                    "Give this tablature note a string number",
                ));
            };
            let Some(open) = self.open.get(string as usize - 1) else {
                let count = self.open.len();
                return Err(at(
                    node,
                    INVALID_STRING_NUMBER,
                    format!(
                        "This note is on string {string}, but the tablature has {count} strings"
                    ),
                ));
            };
            let written = one_number::<u16>(note.node, "fret", 0, |row| {
                let message = "Give this tablature note one fret number";
                at(row, UNSUPPORTED_MUSICXML_TAB, message)
            })?;
            let Some((fret, row)) = written else {
                continue;
            };
            let printed = open.midi() + i32::from(self.capo.unwrap_or(0)) + i32::from(fret);
            let distance = note.midi - printed;
            let fits = found.map_or([0, shift, -shift].contains(&distance), |other| {
                distance == other
            });
            if !fits {
                return Err(at(
                    row,
                    UNSUPPORTED_MUSICXML_TAB,
                    format!(
                        "The pitch of this note is not that of its fret: by the tuning, fret {fret} of \
                         string {string} is {} semitone{} {}",
                        distance.abs(),
                        if distance.abs() == 1 { "" } else { "s" },
                        if distance > 0 { "lower" } else { "higher" }
                    ),
                ));
            }
            if found.is_none() && shift != 0 && distance == shift {
                self.concert = true;
                out.notices.push(xml::notice(
                    row,
                    SOURCE_REPAIRED,
                    "This part transposes but its tablature pitches match the frets only at \
                     concert pitch. Read them at concert pitch",
                ));
            }
            found = Some(distance);
        }
        if shift != 0 && found.is_none() {
            return Err(at(
                tablature,
                UNSUPPORTED_MUSICXML_TAB,
                "The part of this tablature transposes, and no note has a fret. So it is not \
                 known whether its tuning is written or sounding",
            ));
        }
        let sounding = shift != 0 && found == Some(-shift);
        for pitch in &mut self.open {
            let interval = if sounding { (0, 0) } else { interval };
            *pitch = pitch.transpose(interval.0, interval.1).unwrap_or(*pitch);
            self.names.push(context::spelling(tablature, *pitch)?);
        }
        Ok(())
    }
}

/// The transposition of a part with a tablature, which is one for the whole piece.
fn interval<'a, 'i: 'a>(attributes: impl Iterator<Item = Xml<'a, 'i>>) -> Result<Interval> {
    let mut found = None;
    for row in attributes.filter_map(|row| child(row, "transpose")) {
        let (_, interval) = context::transpose(row, "", Rational::ZERO)?;
        if *found.get_or_insert(interval) != interval {
            return Err(at(
                row,
                UNSUPPORTED_MUSICXML_TAB,
                "The transposition of a part with a tablature changes; it is not known which \
                 tuning belongs to it",
            ));
        }
    }
    Ok(found.unwrap_or((0, 0)))
}

/// What each staff prints, with the pitches as written.
fn printed<'a, 'i>(
    measures: &[(Xml<'a, 'i>, Xml<'a, 'i>)],
) -> Result<BTreeMap<u16, Staff<'a, 'i>>> {
    let mut result = BTreeMap::<u16, Staff<'_, '_>>::new();
    for (measure, &(_, content)) in measures.iter().enumerate() {
        let (mut cursor, mut onset) = (0, 0);
        let mut graces = BTreeMap::new();
        for row in elements(content) {
            // A duration that is no number is refused where the note is read.
            let duration = value(row, "duration").and_then(|raw| raw.parse::<i64>().ok());
            let duration = duration.unwrap_or(0);
            match row.tag_name().name() {
                "backup" => cursor -= duration,
                "forward" => cursor += duration,
                "note" => {
                    let staff = context::staff_number(row, value(row, "staff"))?;
                    let chord = child(row, "chord").is_some();
                    if !chord {
                        onset = cursor;
                        cursor += duration;
                    }
                    let grace = graces.entry((staff, onset)).or_insert(0);
                    let is_grace = child(row, "grace").is_some();
                    *grace += usize::from(is_grace && !chord);
                    let number = if is_grace { *grace } else { 0 };
                    let time = (measure, onset, duration, number);
                    let hidden = xml::hidden(row) || value(row, "notehead") == Some("none");
                    let staff = result.entry(staff).or_default();
                    if child(row, "rest").is_some() {
                        staff.rests.push((time, row));
                    } else if let Some(pitch) = child(row, "pitch").filter(|_| !hidden) {
                        use common::tablature::Attack;
                        let written =
                            value(row, "type").and_then(crate::common::durations::written_type);
                        let dots = children(row, "dot").count().min(255) as u8;
                        let attack = if let Some(grace) = child(row, "grace") {
                            Attack::Grace {
                                value: written.unwrap_or("8"),
                                dots,
                                slash: grace.attribute("slash") == Some("yes"),
                                after: rhythm::grace_steals_from_previous(row),
                            }
                        } else {
                            let paired = row.descendants().any(|n| {
                                n.has_tag_name("tremolo")
                                    && matches!(n.attribute("type"), Some("start" | "stop"))
                            });
                            Attack::Timed {
                                value: written.unwrap_or(""),
                                dots,
                                paired,
                            }
                        };
                        staff.notes.push(Note {
                            attack,
                            string: None,
                            node: row,
                            midi: context::transposed_pitch(pitch, (0, 0))?.midi(),
                            cue: child(row, "cue").is_some(),
                            time,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    Ok(result)
}

fn technical<'a, 'i>(note: Xml<'a, 'i>, tag: &'static str) -> impl Iterator<Item = Xml<'a, 'i>> {
    notation::notations(note)
        .filter(|row| row.has_tag_name("technical"))
        .flat_map(move |row| children(row, tag))
}

/// The string number of a note and where it is written.
fn written_string<'a, 'i>(note: Xml<'a, 'i>) -> Result<Option<(u32, Xml<'a, 'i>)>> {
    one_number(note, "string", 1, |row| {
        let message = "Give the note one string number starting at 1";
        at(row, INVALID_STRING_NUMBER, message)
    })
}

/// The number that a note has in the elements of this name, from `least` on, and where the first of
/// them is written.
fn one_number<'a, 'i, T: Copy + PartialOrd + std::str::FromStr>(
    note: Xml<'a, 'i>,
    tag: &'static str,
    least: T,
    error: impl Fn(Xml<'a, 'i>) -> ImportError,
) -> Result<Option<(T, Xml<'a, 'i>)>> {
    let mut found = None;
    for row in technical(note, tag) {
        let number = row.text().and_then(|raw| raw.trim().parse::<T>().ok());
        let number = number.filter(|number| *number >= least);
        let number = number.ok_or_else(|| error(row))?;
        if found.get_or_insert((number, row)).0 != number {
            return Err(error(row));
        }
    }
    Ok(found)
}

/// Reports what the tablature prints at a note or rest and the staff beside it does not.
fn report_signs(tablature: Xml<'_, '_>, staff: &[Xml<'_, '_>], out: &mut Output) {
    let printed: BTreeSet<_> = (staff.iter().flat_map(|row| signs(*row)))
        .map(content)
        .collect();
    for sign in signs(tablature).filter(|row| !printed.contains(&content(*row))) {
        out.notices.push(xml::notice(
            sign,
            MUSICXML_TABLATURE_LOSS,
            format!(
                "Only the tablature has this {}. It was left out, because the tablature prints \
                 the notes of the staff beside it",
                sign.tag_name().name()
            ),
        ));
    }
}

/// What a sign says, without its place, its look and the number of a line.
fn content(sign: Xml<'_, '_>) -> String {
    const SAID: [&str; 8] = [
        "type",
        "direction",
        "long",
        "approach",
        "departure",
        "slash",
        "substitution",
        "alternate",
    ];
    let mut result = format!("<{}", sign.tag_name().name());
    for name in SAID {
        if let Some(value) = sign.attribute(name) {
            result += &format!(" {name}={value:?}");
        }
    }
    result += &format!(">{}", sign.text().unwrap_or("").trim());
    result.extend(elements(sign).map(content));
    result + "</>"
}

fn signs<'a, 'i>(note: Xml<'a, 'i>) -> impl Iterator<Item = Xml<'a, 'i>> {
    let group = |row: Xml<'_, '_>| {
        matches!(
            row.tag_name().name(),
            "technical" | "ornaments" | "articulations"
        )
    };
    let notations = notation::notations(note).flat_map(move |row| {
        let inner = elements(row).filter(move |_| group(row));
        std::iter::once(row)
            .filter(move |_| !group(row))
            .chain(inner)
    });
    notations
        .chain(children(note, "notehead"))
        .chain(children(note, "lyric"))
        .filter(|row| !xml::hidden(*row))
        .filter(|row| !matches!(row.tag_name().name(), "string" | "fret" | "tuplet"))
}

impl PartReader<'_, '_, '_> {
    /// How the number of the string is printed. A tablature prints none.
    pub(super) fn string_appearance(
        &mut self,
        head: &rhythm::SourceHead<'_, '_>,
        out: &mut Output,
    ) -> Result<()> {
        let Some((_, row)) = written_string(head.xml)?.filter(|_| !self.tablatures.has(head.staff))
        else {
            return Ok(());
        };
        let shown = self.tablatures.shown.contains_key(&head.serial());
        let print = !xml::hidden(row);
        let placement = row
            .attribute("placement")
            .map(|side| {
                xml::vocabulary(
                    row,
                    "placement",
                    side,
                    INVALID_APPEARANCE_PROPERTIES,
                    side.parse(),
                )
            })
            .transpose()?;
        let font = presentation::font(row, true)?;
        let color = row.attribute("color").map(str::to_owned);
        if print == shown || placement.is_some() || font.is_some() || color.is_some() {
            self.names.insert(head.serial());
            push(
                &mut out.appearance.string,
                StringStyle {
                    of: head.name(&self.id, self.source_names),
                    print: print_number(print, shown),
                    bracketed: None,
                    enclosure: None,
                    placement,
                    color,
                    size: None,
                    font,
                },
            );
        }
        Ok(())
    }
}
