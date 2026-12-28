//! Unpitched instruments: which ones a part has, and where their notes stand.
use super::*;
use mujson_core::codes::INVALID_APPEARANCE_PROPERTIES;
use mujson_core::Pitch;

/// The pitch as which a head is compared with others, and its instrument if it has no pitch
/// (core, Section 7.2).
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Tone {
    pub(super) pitch: Pitch,
    pub(super) instrument: Option<usize>,
}

/// Heads with one key are one sound.
pub(super) type Key = (Option<usize>, i32);

impl Tone {
    pub(super) fn pitched(pitch: Pitch) -> Self {
        Self {
            pitch,
            instrument: None,
        }
    }

    pub(super) fn key(self) -> Key {
        (self.instrument, self.pitch.midi())
    }
}

/// What tells the instruments of a part apart: the `instrument` of the notes, else their look.
#[derive(Eq, PartialEq)]
enum Source<'a> {
    Declared(&'a str),
    Look(Look),
}

/// The position of a note and its notehead.
type Look = (i8, NoteheadShape);

#[derive(Default)]
pub(super) struct Percussion<'a> {
    sources: Vec<Source<'a>>,
    pub(super) instruments: Vec<Instrument>,
    /// The lines of the staves that say how many they have and can keep it.
    lines: BTreeMap<u16, u32>,
}

impl<'a> Percussion<'a> {
    pub(super) fn read<'i>(
        declaration: Xml<'a, 'i>,
        measures: &[(Xml<'a, 'i>, Xml<'a, 'i>)],
        tablatures: &tablature::Tablatures,
        names: &names::SourceNames<'a>,
        out: &mut Output,
    ) -> Result<Self> {
        let content = || measures.iter().flat_map(|&(_, content)| elements(content));
        let mut part = Self {
            lines: staff_lines(content(), tablatures, out)?,
            ..Self::default()
        };
        // The looks of each instrument and how many written places have them.
        let mut looks: Vec<Vec<(Look, usize)>> = Vec::new();
        let mut undeclared = None;
        for note in content().filter(|row| row.has_tag_name("note")) {
            if child(note, "unpitched").is_none()
                || xml::hidden(note)
                || value(note, "notehead") == Some("none")
            {
                continue;
            }
            if children(note, "instrument").count() > 1 {
                return Err(at(
                    note,
                    UNSUPPORTED_UNPITCHED_INSTRUMENTS,
                    "This unpitched note names several instruments. In MuJSON a note is a stroke of \
                     one; write a chord with a note for each",
                ));
            }
            let place = part.place(note)?;
            let written = usize::from(place.is_some());
            let Some(place) = place.or(part.guess(note)?) else {
                continue;
            };
            let look = (place, notehead(note)?);
            let source = declared(note).map_or(Source::Look(look), Source::Declared);
            if matches!(source, Source::Look(_)) {
                undeclared.get_or_insert(note);
            }
            let index = part.sources.iter().position(|row| *row == source);
            let index = index.unwrap_or_else(|| {
                part.sources.push(source);
                looks.push(Vec::new());
                looks.len() - 1
            });
            match looks[index].iter_mut().find(|row| row.0 == look) {
                Some((_, count)) => *count += written,
                None => looks[index].push((look, written)),
            }
        }
        if let Some(note) = undeclared {
            out.notices.push(xml::notice(
                note,
                SOURCE_REPAIRED,
                "These unpitched notes name no instrument. Treated notes with the same staff \
                 position and notehead as one instrument",
            ));
        }
        let listed: Vec<_> = children(declaration, "score-instrument").collect();
        let order = |source: &Source<'_>| match source {
            Source::Declared(id) => listed
                .iter()
                .position(|row| row.attribute("id") == Some(*id)),
            Source::Look(_) => None,
        };
        let mut rows: Vec<_> = part.sources.into_iter().zip(looks).collect();
        rows.sort_by_key(|(source, _)| order(source).unwrap_or(usize::MAX));
        part.sources = Vec::new();
        for (source, looks) in rows {
            // The most frequent look, and of equally frequent ones the first.
            let most = looks.iter().map(|row| row.1).max();
            let usual = looks.iter().find(|row| Some(row.1) == most);
            let (position, shape) = usual.expect("an instrument has a note").0;
            let row = match (order(&source), &listed[..]) {
                (Some(index), _) => Some(listed[index]),
                (None, [only]) => Some(*only),
                _ => None,
            };
            let name = row.and_then(|row| value(row, "instrument-name"));
            let name = name.map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "));
            let name = name.filter(|name| !name.is_empty());
            part.instruments.push(Instrument {
                id: names.fresh(&identifier(name.as_deref().unwrap_or_default())),
                name,
                position,
                notehead: (shape != NoteheadShape::Normal).then_some(shape),
            });
            part.sources.push(source);
        }
        Ok(part)
    }

    /// The instrument of an unpitched note.
    pub(super) fn of(&self, note: Xml<'_, '_>) -> Result<usize> {
        let place = self.place(note)?.or(self.guess(note)?);
        let source = match (declared(note), place) {
            (Some(id), _) => Some(Source::Declared(id)),
            (None, Some(place)) => Some(Source::Look((place, notehead(note)?))),
            (None, None) => None,
        };
        let index = source.and_then(|source| self.sources.iter().position(|row| *row == source));
        index.ok_or_else(|| {
            at(
                note,
                INVALID_MUSICXML_NOTE,
                format!(
                    "This unpitched note stands at {}, far from any staff, and no other note shows \
                     where its instrument belongs",
                    written_place(note)
                ),
            )
        })
    }

    pub(super) fn tone(&self, note: Xml<'_, '_>) -> Result<Tone> {
        let instrument = self.of(note)?;
        Ok(Tone {
            pitch: Pitch::at_position(self.instruments[instrument].position),
            instrument: Some(instrument),
        })
    }

    /// The position of an unpitched note, which MusicXML writes as the pitch that would stand
    /// there in the treble clef: E4 is the lowest line. None where it is far from any staff or
    /// not written.
    pub(super) fn place(&self, note: Xml<'_, '_>) -> Result<Option<i8>> {
        let unpitched = child(note, "unpitched").expect("an unpitched note");
        let step = value(unpitched, "display-step");
        Ok(step
            .zip(value(unpitched, "display-octave"))
            .and_then(|(step, octave)| diatonic(step, octave))
            .and_then(|number| position(number - 30)))
    }

    /// The middle line, for a note without a place.
    fn guess(&self, note: Xml<'_, '_>) -> Result<Option<i8>> {
        if !without_place(note) {
            return Ok(None);
        }
        let staff = context::staff_number(note, value(note, "staff"))?;
        let middle = self.lines(staff).unwrap_or(5) - 1;
        Ok(i8::try_from(middle).ok())
    }

    pub(super) fn lines(&self, staff: u16) -> Option<u32> {
        self.lines.get(&staff).copied()
    }
}

/// Seven times the octave and the step: C4 is 28.
pub(super) fn diatonic(step: &str, octave: &str) -> Option<i32> {
    let step = "CDEFGAB".find(step).filter(|_| step.len() == 1)?;
    octave
        .parse::<i32>()
        .ok()?
        .checked_mul(7)?
        .checked_add(step as i32)
}

/// A position on the staff, where the format has it.
pub(super) fn position(steps: i32) -> Option<i8> {
    let (low, high) = STAFF_POSITIONS;
    (low..=high)
        .contains(&i64::from(steps))
        .then_some(steps as i8)
}

/// Whether MusicXML leaves the place of an unpitched note open.
pub(super) fn without_place(note: Xml<'_, '_>) -> bool {
    child(note, "unpitched").is_some_and(|row| elements(row).next().is_none())
}

pub(super) fn written_place(note: Xml<'_, '_>) -> String {
    let unpitched = child(note, "unpitched");
    let part = |name| unpitched.and_then(|row| value(row, name)).unwrap_or("?");
    format!("{}{}", part("display-step"), part("display-octave"))
}

fn declared<'a>(note: Xml<'a, '_>) -> Option<&'a str> {
    child(note, "instrument")?.attribute("id")
}

/// The shape of a notehead; `normal` when none is written.
pub(super) fn notehead(note: Xml<'_, '_>) -> Result<NoteheadShape> {
    let Some(row) = child(note, "notehead") else {
        return Ok(NoteheadShape::Normal);
    };
    match row.text().map(str::trim) {
        None | Some("other") => Ok(NoteheadShape::Normal),
        Some(shape) => xml::vocabulary(
            row,
            "notehead",
            shape,
            INVALID_APPEARANCE_PROPERTIES,
            shape.replace([' ', '-'], "_").parse(),
        ),
    }
}

/// `Closed Hi-Hat` is `closed_hi_hat`. In small letters no name has the form of a pitch.
fn identifier(name: &str) -> String {
    let words = name.split(|letter: char| !letter.is_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return "instrument".into();
    }
    words.join("_").to_lowercase()
}

/// The staves with a written number of lines. A pitched clef needs five; a tablature has its strings.
fn staff_lines<'a, 'i: 'a>(
    content: impl Iterator<Item = Xml<'a, 'i>>,
    tablatures: &tablature::Tablatures,
    out: &mut Output,
) -> Result<BTreeMap<u16, u32>> {
    let mut pitched = BTreeSet::new();
    let mut written = BTreeMap::<u16, Vec<Xml<'_, '_>>>::new();
    for row in content
        .filter(|row| row.has_tag_name("attributes"))
        .flat_map(elements)
    {
        let staff = || context::staff_number(row, row.attribute("number"));
        if row.has_tag_name("clef") {
            if value(row, "sign") != Some("percussion") {
                pitched.insert(staff()?);
            }
        } else if row.has_tag_name("staff-details") {
            if let Some(lines) = child(row, "staff-lines") {
                written.entry(staff()?).or_default().push(lines);
            }
        }
    }
    let mut result = BTreeMap::new();
    written.retain(|&staff, _| !tablatures.has(staff));
    for (staff, rows) in written {
        for row in rows {
            let raw = row.text().unwrap_or("").trim();
            let lines = raw.parse::<u32>().ok().filter(|lines| *lines > 0);
            let refuse = |message| Err(at(row, UNSUPPORTED_MUSICXML_STAFF_LINES, message));
            match lines {
                Some(5) if pitched.contains(&staff) => {}
                Some(1) if pitched.contains(&staff) => out.notices.push(xml::notice(
                    row,
                    MUSICXML_STAFF_LINES_LOSS,
                    "This staff has one line and a pitched clef. Read it as a five-line staff",
                )),
                Some(lines) if !pitched.contains(&staff) => {
                    if *result.entry(staff).or_insert(lines) != lines {
                        return refuse("Use the same number of staff lines throughout this part");
                    }
                }
                _ => return refuse("In MuJSON a staff with a clef for pitches has five lines"),
            }
        }
    }
    Ok(result)
}
