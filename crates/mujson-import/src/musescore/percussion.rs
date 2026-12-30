//! A drum key selects one row of the kit in force. The MIDI pitch is
//! neither a written pitch nor an indication of the staff position.
use super::*;
use common::percussion::{instrument, position};

/// The number of lines is fixed. Each instrument change selects a table for all voices.
pub(super) struct Kit<'a, 'i> {
    pub lines: u32,
    clefs: BTreeMap<Position, bool>,
    starts_on_drums: bool,
    initial: Option<Table<'a, 'i>>,
    changes: BTreeMap<Position, Option<Table<'a, 'i>>>,
    // Index in the current part, by source definition and MIDI key.
    used: BTreeMap<(Option<usize>, i32), usize>,
}

pub(super) struct Table<'a, 'i> {
    rows: BTreeMap<i32, Xml<'a, 'i>>,
}

/// A missing key selects one unnamed drum on this staff, even across kit changes.
pub(super) struct Hit<'a, 'i> {
    pitch: i32,
    row: Option<Xml<'a, 'i>>,
}
impl Hit<'_, '_> {
    pub(super) fn key(&self) -> (Option<usize>, i32) {
        (self.row.map(|r| r.range().start), self.pitch)
    }
}

impl<'a, 'i> Table<'a, 'i> {
    fn read(inst: Xml<'a, 'i>) -> Result<Self> {
        let mut rows = BTreeMap::new();
        for row in children(inst, "Drum") {
            let pitch = row
                .attribute("pitch")
                .and_then(|s| s.trim().parse::<i32>().ok())
                .filter(|key| (0..=127).contains(key))
                .ok_or_else(|| at(row, INVALID, "Give each drum a key from 0 to 127"))?;
            if rows.insert(pitch, row).is_some() {
                return Err(at(
                    row,
                    INVALID,
                    format!(
                        "Two drums have key {pitch} in this set. Choose a separate key for each"
                    ),
                ));
            }
        }
        Ok(Self { rows })
    }

    pub(super) fn sound(&self, n: Xml<'_, '_>) -> Result<Hit<'a, 'i>> {
        let pitch = key(n)?;
        Ok(Hit {
            pitch,
            row: self.rows.get(&pitch).copied(),
        })
    }
}

pub(super) fn clef_type<'a, 'i>(n: Xml<'a, 'i>) -> Option<&'a str> {
    value(n, "concertClefType").or_else(|| value(n, "transposingClefType"))
}
fn drum_clef(kind: &str) -> bool {
    matches!(kind, "PERC" | "PERC2")
}

pub(super) fn kit<'a, 'i>(
    decl: Xml<'a, 'i>,
    part: Xml<'a, 'i>,
    bars: &[Xml<'a, 'i>],
) -> Result<Option<Kit<'a, 'i>>> {
    let kind = child(decl, "StaffType");
    let inst = child(part, "Instrument");
    let header = bars[0]
        .descendants()
        .find(|e| e.has_tag_name("Clef") && value(*e, "isHeader") == Some("1"));
    let clef = header
        .and_then(clef_type)
        .or_else(|| value(decl, "defaultConcertClef"))
        .or_else(|| value(decl, "defaultTransposingClef"))
        .or_else(|| value(decl, "defaultClef"))
        .or_else(|| inst.and_then(|i| value(i, "concertClef").or_else(|| value(i, "clef"))));
    // A pitched staff can retain the instrument's unused playback kit
    // (for example timbales written in the bass clef).
    let drum_staff = kind.is_some_and(|s| s.attribute("group") == Some("percussion"));
    let unpitched = !inst.is_some_and(disabled)
        && match clef {
            Some("PERC" | "PERC2") => true,
            // A part may supply a default pitched clef for another staff.
            // On this staff the written clef wins over the inherited type.
            Some(_) if header.is_some() => false,
            Some(_) => drum_staff && inst.is_some_and(uses_table),
            None => drum_staff || inst.is_some_and(uses_table),
        };
    let changes = bars.iter().any(|b| {
        b.descendants().any(|n| {
            n.has_tag_name("InstrumentChange") && child(n, "Instrument").is_some_and(uses_table)
        })
    });
    let goes_to_drums = !unpitched
        && inst.is_some_and(uses_table)
        && bars.iter().any(|b| {
            b.descendants()
                .any(|n| n.has_tag_name("Clef") && clef_type(n).is_some_and(drum_clef))
        });
    if !unpitched && !changes && !goes_to_drums {
        return Ok(None);
    }
    let lines = kind
        .map(|n| number::<u32>(n, "lines", INVALID))
        .transpose()?
        .flatten()
        .unwrap_or(5);
    if lines == 0 {
        return Err(at(
            decl,
            INVALID,
            "Give this percussion staff at least one line",
        ));
    }
    Ok(Some(Kit {
        lines,
        clefs: BTreeMap::new(),
        starts_on_drums: unpitched,
        initial: (unpitched || goes_to_drums)
            .then(|| Table::read(inst.unwrap_or(decl)))
            .transpose()?,
        changes: BTreeMap::new(),
        used: BTreeMap::new(),
    }))
}

fn disabled(inst: Xml<'_, '_>) -> bool {
    matches!(value(inst, "useDrumset"), Some("0" | "false"))
}
fn uses_table(inst: Xml<'_, '_>) -> bool {
    !disabled(inst)
        && (matches!(value(inst, "useDrumset"), Some("1" | "true"))
            || child(inst, "Drum").is_some())
}

impl<'a, 'i> Kit<'a, 'i> {
    pub(super) fn clef(&mut self, pos: Position, kind: &str) {
        self.clefs.insert(pos, drum_clef(kind));
    }
    pub(super) fn change(&mut self, pos: Position, inst: Xml<'a, 'i>) -> Result<()> {
        if let Some(kind) = value(inst, "concertClef").or_else(|| value(inst, "clef")) {
            self.clefs.entry(pos).or_insert(drum_clef(kind));
        }
        self.changes.insert(
            pos,
            uses_table(inst).then(|| Table::read(inst)).transpose()?,
        );
        Ok(())
    }
}

impl<'a, 'i> Track<'a, 'i> {
    pub(super) fn kit_at(&self, pos: Position) -> Option<&Table<'a, 'i>> {
        let kit = self.kit.as_ref()?;
        let mode = kit.clefs.range(..=pos).next_back().map(|(_, v)| *v);
        if mode == Some(false) {
            return None;
        }
        if let Some((_, active)) = kit.changes.range(..=pos).next_back() {
            return active.as_ref();
        }
        if mode.unwrap_or(kit.starts_on_drums) {
            kit.initial.as_ref()
        } else {
            None
        }
    }
}

fn key(n: Xml<'_, '_>) -> Result<i32> {
    let pitch = integer(n, "pitch")?;
    if !(0..=127).contains(&pitch) {
        return Err(at(
            n,
            INVALID,
            "Check the key for this drum. Use a number from 0 to 127",
        ));
    }
    Ok(pitch)
}

fn appearance(row: Xml<'_, '_>, lines: u32) -> Result<(i8, NoteheadShape)> {
    // The drum table counts steps down from the top line. MuJSON counts up from the bottom.
    let line = number::<i32>(row, "line", INVALID)?.unwrap_or(0);
    let step = 2 * i64::from(lines - 1) - i64::from(line);
    let place = i32::try_from(step).ok().and_then(position).ok_or_else(|| {
        at(
            row,
            UNSUP,
            "Move this drum within 32 steps of the bottom line of the staff",
        )
    })?;
    Ok((place, notes::shape(row).unwrap_or(NoteheadShape::Normal)))
}

impl Reader<'_, '_> {
    pub(super) fn drum(
        &mut self,
        staff: usize,
        pos: Position,
        hit: Hit<'_, '_>,
        note: Xml<'_, '_>,
    ) -> Result<usize> {
        let source = hit.key();
        let Hit { pitch, row } = hit;
        let kit = self.input.staffs[staff]
            .kit
            .as_mut()
            .expect("a drum table belongs to a percussion staff");
        if let Some(&index) = kit.used.get(&source) {
            return Ok(index);
        }
        let index = self.out.drums.len();
        kit.used.insert(source, index);

        let drum = if let Some(row) = row {
            let (place, shape) = appearance(row, kit.lines)?;
            if child(row, "noteheads").is_some() {
                self.warn(
                    row,
                    MUSESCORE_PRINT_LOSS,
                    "Kept the drum head without its special symbols for individual note values",
                );
            }
            if value(row, "head").is_some() && notes::shape(row).is_none() {
                self.warn(
                    row,
                    MUSESCORE_PRINT_LOSS,
                    "Used a normal head for a special drum head",
                );
            }
            instrument(&self.out.names, value(row, "name"), place, shape)
        } else {
            self.warn(
                note,
                SOURCE_REPAIRED,
                format!(
                    "In measure {}, staff {}, drum key {pitch} is missing from the drum set. \
                 Used an unnamed instrument on the bottom line with a normal head",
                    pos.bar + 1,
                    staff + 1
                ),
            );
            instrument(&self.out.names, None, 0, NoteheadShape::Normal)
        };
        self.out.drums.push(drum);
        Ok(index)
    }
}

impl Output<'_> {
    pub(super) fn engraved_pitch(&self, name: &str) -> Option<mujson_core::Pitch> {
        mujson_core::Pitch::parse(name).or_else(|| {
            self.drums
                .iter()
                .find(|r| r.id == name)
                .map(|r| mujson_core::Pitch::at_position(r.position))
        })
    }
}
