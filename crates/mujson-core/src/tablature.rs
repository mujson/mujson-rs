//! Tablatures: the strings of a staff and the frets of the heads on them (core, Section 5.5).
use crate::codes::*;
use crate::decode::Context;
use crate::index::HeadIndex;
use crate::input::child;
use crate::names::Index;
use crate::scalar::Pitch;
use crate::schema::{self, Music};
use crate::{message, Fault, RecordKind};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub(crate) struct Tablature {
    /// The MIDI numbers of the strings with the capo, from string 1.
    strings: Vec<i32>,
}

impl Tablature {
    fn new(row: &schema::Tablature) -> Self {
        let capo = i32::from(row.capo.unwrap_or_default());
        let open = row.strings.iter().map(|string| Pitch::parse(&string.0));
        let strings = open.map(|pitch| pitch.expect("checked pitch").midi() + capo);
        Self {
            strings: strings.collect(),
        }
    }

    pub(crate) fn lines(&self) -> usize {
        self.strings.len()
    }

    /// The fret of a head, negative below the open string. A head without a pitch or without one
    /// of the strings has none.
    pub(crate) fn fret(&self, head: &HeadIndex) -> Option<i32> {
        let string = (head.string? as usize).checked_sub(1)?;
        Some(head.pitch?.midi() - self.strings.get(string)?)
    }

    /// The height of the line of a string.
    pub(crate) fn height(&self, string: u32) -> i8 {
        2 * (self.strings.len() as i8 - string as i8)
    }
}

/// The tablatures of a score by the rank of a staff.
#[derive(Debug, Default)]
pub(crate) struct Tablatures {
    /// The staves that have heads of their own, ossia staves included.
    own: BTreeMap<usize, Tablature>,
    /// The staves that another one shows.
    beside: BTreeMap<usize, Tablature>,
    /// The staves that show another one.
    without_heads: BTreeSet<usize>,
}

impl Tablatures {
    pub(crate) fn new(music: &Music, index: &Index) -> Self {
        let mut result = Self::default();
        for part in &music.parts {
            for staff in &part.staves {
                let Some(row) = &staff.tablature else {
                    continue;
                };
                if let Some(shown) = &row.shows {
                    result.beside.insert(index.rank(shown), Tablature::new(row));
                    let name = staff.id.iter();
                    result
                        .without_heads
                        .extend(name.map(|name| index.rank(name)));
                } else if let Some(name) = &staff.id {
                    result.own.insert(index.rank(name), Tablature::new(row));
                }
            }
            for staff in part.ossia.iter().flatten().flat_map(|ossia| &ossia.staves) {
                let host = result.own.get(&index.rank(&staff.host)).cloned();
                if let Some((name, host)) = staff.id.as_ref().zip(host) {
                    result.own.insert(index.rank(name), host);
                }
            }
        }
        result
    }

    /// The tablature that a staff is.
    pub(crate) fn own(&self, staff: usize) -> Option<&Tablature> {
        self.own.get(&staff)
    }

    /// Whether the staff is a tablature that shows another one.
    pub(crate) fn shows_another(&self, staff: usize) -> bool {
        self.without_heads.contains(&staff)
    }

    /// The tablature that shows a staff.
    pub(crate) fn beside(&self, staff: usize) -> Option<&Tablature> {
        self.beside.get(&staff)
    }

    /// The tablature on which the heads of a staff are printed as frets.
    pub(crate) fn own_or_beside(&self, staff: usize) -> Option<&Tablature> {
        self.own(staff).or_else(|| self.beside(staff))
    }
}

/// The named staves that are a tablature or an ossia of one, and whether they show another staff.
type Staves<'a> = BTreeMap<&'a str, TablatureRole>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TablatureRole {
    OwnHeads,
    ShowsAnother,
}

pub(crate) fn check(music: &Music, ctx: &mut Context<'_>) {
    let mut staves = music.parts.iter().flat_map(|part| &part.staves);
    if staves.any(|staff| staff.tablature.is_some()) {
        let staves = declarations(music, ctx);
        signs(music, &staves, ctx);
        heads(music, &staves, ctx);
    }
}

fn declarations<'a>(music: &'a Music, ctx: &mut Context<'_>) -> Staves<'a> {
    let mut staves = Staves::new();
    let mut shown = BTreeMap::new();
    for (p, part) in music.parts.iter().enumerate() {
        let part_path = child("/music/parts", p);
        for (i, staff) in part.staves.iter().enumerate() {
            let Some(row) = &staff.tablature else {
                continue;
            };
            let path = format!("{part_path}/staves/{i}/tablature/shows");
            if let Some(name) = &staff.id {
                staves.insert(
                    name.as_str(),
                    if row.shows.is_some() {
                        TablatureRole::ShowsAnother
                    } else {
                        TablatureRole::OwnHeads
                    },
                );
            }
            let Some(name) = row.shows.as_deref() else {
                continue;
            };
            let target = part
                .staves
                .iter()
                .find(|staff| staff.id.as_deref() == Some(name));
            if target.is_some_and(|staff| staff.tablature.is_some()) {
                let message = format!(
                    "Staff {} is a tablature itself. A tablature shows a staff with noteheads.",
                    message::quote(name)
                );
                ctx.report(Fault::new(INVALID_TABLATURE, &path, message));
            } else if let Some(first) = shown.insert(name, path.clone()) {
                let message = format!("Two tablatures show staff {}.", message::quote(name));
                let error = Fault::new(INVALID_TABLATURE, &path, message);
                ctx.report(error.with_related(first, "the other one"));
            }
        }
        for (i, voice) in part.voices.iter().enumerate() {
            if staves.get(voice.staff.as_str()) == Some(&TablatureRole::ShowsAnother) {
                let path = format!("{part_path}/voices/{i}/staff");
                ctx.report(Fault::new(
                    INVALID_TABLATURE,
                    path,
                    without_notes(&voice.staff),
                ));
            }
        }
        for (i, ossia) in part.ossia.iter().flatten().enumerate() {
            for (j, staff) in ossia.staves.iter().enumerate() {
                let path = format!("{part_path}/ossia/{i}/staves/{j}/host");
                match staves.get(staff.host.as_str()) {
                    Some(TablatureRole::ShowsAnother) => {
                        let message = without_notes(&staff.host);
                        ctx.report(Fault::new(INVALID_TABLATURE, path, message));
                    }
                    Some(TablatureRole::OwnHeads) => staves.extend(
                        staff
                            .id
                            .as_deref()
                            .map(|own| (own, TablatureRole::OwnHeads)),
                    ),
                    None => {}
                }
            }
        }
    }
    staves
}

/// The signs that a tablature has not.
fn signs(music: &Music, staves: &Staves<'_>, ctx: &mut Context<'_>) {
    let refused = |name: &str, what: &str| {
        staves.contains_key(name).then(|| {
            format!(
                "Staff {} is a tablature and has no {what}.",
                message::quote(name)
            )
        })
    };
    let mut report = |path: String, message: Option<String>| {
        if let Some(message) = message {
            ctx.report(Fault::new(INVALID_TABLATURE, path, message));
        }
    };
    for (measure, bar) in music.measures.iter().enumerate() {
        let Some(context) = &bar.context else {
            continue;
        };
        let path = format!("/music/measures/{measure}/context");
        for (i, row) in context.clef.iter().flatten().enumerate() {
            report(
                format!("{path}/clef/{i}/staff"),
                refused(&row.staff, "clef"),
            );
        }
        for (i, row) in context.key.iter().flatten().enumerate() {
            let scope = row.scope.as_deref().unwrap_or_default();
            report(
                format!("{path}/key/{i}/scope"),
                refused(scope, "key signature"),
            );
        }
        for (i, row) in context.time.iter().flatten().enumerate() {
            let shows = staves.get(row.scope.as_str()) == Some(&TablatureRole::ShowsAnother);
            let message = shows.then(|| without_time_signature(&row.scope));
            report(format!("{path}/time/{i}/scope"), message);
        }
    }
    let spans = music.spans.iter().flat_map(|spans| &spans.octave_line);
    for (i, row) in spans.flatten().enumerate() {
        let path = format!("/music/spans/octave_line/{i}/staff");
        report(path, refused(&row.staff, "octave lines"));
    }
}

pub(crate) fn without_time_signature(name: &str) -> String {
    format!(
        "Staff {} is a tablature that shows another staff. No time signature is printed there.",
        message::quote(name)
    )
}

fn without_notes(name: &str) -> String {
    format!(
        "Staff {} is a tablature that shows the notes of another staff. It has none of its own.",
        message::quote(name)
    )
}

fn heads(music: &Music, staves: &Staves<'_>, ctx: &mut Context<'_>) {
    let tablatures = Tablatures::new(music, &ctx.index);
    let empty: BTreeMap<_, _> = staves
        .iter()
        .filter(|(_, &role)| role == TablatureRole::ShowsAnother)
        .map(|(&name, _)| (ctx.index.rank(name), name))
        .collect();
    let mut errors = Vec::new();
    let voices = ctx.index.measures.iter().flat_map(|bar| &bar.voices);
    for voice in voices {
        for head in voice.items.iter().flat_map(|item| &item.heads) {
            let staff = head.position.staff.expect("indexed staff");
            // The home staff of the voice is refused at the voice.
            if let Some(name) = empty.get(&staff).filter(|_| staff != voice.staff) {
                let path = format!("{}/staff", head.pointer);
                errors.push(Fault::new(INVALID_TABLATURE, path, without_notes(name)));
            }
            let Some(tablature) = tablatures.own_or_beside(staff) else {
                continue;
            };
            if head.kind == RecordKind::Rest {
                continue;
            }
            if head.pitch.is_none() {
                let message = "An unpitched note cannot be printed on a tablature.";
                errors.push(Fault::new(
                    INVALID_TABLATURE,
                    format!("{}/note", head.pointer),
                    message,
                ));
                continue;
            }
            let count = tablature.lines();
            let message = match (head.string, tablature.fret(head)) {
                (None, _) => {
                    "This note is printed on a tablature and needs a \"string\".".to_owned()
                }
                (Some(string), None) => format!(
                    "The tablature of this note has {}, and the note is on string {string}.",
                    message::count(count, "string", "strings")
                ),
                (Some(string), Some(fret)) if fret < 0 => format!(
                    "This note is below string {string} of the tablature, by {}.",
                    message::count(-fret as usize, "semitone", "semitones")
                ),
                _ => continue,
            };
            let path = match head.string {
                Some(_) => format!("{}/string", head.pointer),
                None => head.pointer.clone(),
            };
            errors.push(Fault::new(INVALID_STRING_NUMBER, path, message));
        }
    }
    for error in errors {
        ctx.report(error);
    }
}
