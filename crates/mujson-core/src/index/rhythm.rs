use super::{time, CutSide, WrittenPosition, WrittenRecord};
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::path::Place;
use crate::scalar::{is_written_duration, written_duration, NoteKind, Pitch, Rational};
use crate::schema::{Item, Measure, RhythmicRecord};
use crate::RecordKind;
use crate::{message, Fault};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemKind {
    Note,
    Chord,
    Tuplet,
    Space,
}

/// The index is the host's entry in the enclosing voice's item list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraceAttachment {
    Before(usize),
    After(usize),
}

/// Ordinal in the score-wide written head table, independent of route visits.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct HeadId(pub(crate) u32);

/// What two heads of a part have in common when they are one sound (core, Section 1.3).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum HeadKey {
    Midi(i32),
    /// The rank of the instrument.
    Instrument(usize),
}

#[derive(Debug)]
pub struct HeadIndex {
    pub(crate) id: HeadId,
    pub(crate) grace_order: i64,
    pub(crate) pitch: Option<Pitch>,
    /// The pitch as which the head is compared with others; that of an unpitched head follows
    /// from the position of its instrument (core, Section 7.2). A rest has none.
    pub(crate) level: Option<Pitch>,
    pub(crate) key: Option<HeadKey>,
    pub(crate) cue: bool,
    /// The number of its string.
    pub(crate) string: Option<u32>,
    pub kind: RecordKind,
    pub pointer: String,
    pub position: WrittenPosition,
}

#[derive(Debug)]
pub struct ItemIndex {
    pub pointer: String,
    pub kind: ItemKind,
    pub onset: Rational,
    pub duration: Rational,
    pub end: Rational,
    pub heads: Vec<HeadIndex>,
    /// Indices into `heads`, including for mixed-staff chords.
    pub representative: Option<usize>,
    /// Indices into the voice's item list, from the outermost tuplet inward.
    pub tuplets: Vec<usize>,
    pub grace: Option<GraceAttachment>,
    /// What the written value is multiplied by: the ratios of the tuplets, and that of the time
    /// signature of the staff.
    pub enclosing_scale: Rational,
}

#[derive(Debug)]
pub struct VoiceIndex {
    pub name: String,
    pub staff: usize,
    /// Depth-first items, with each host before its attached graces.
    pub items: Vec<ItemIndex>,
    /// End of the last written item. The rest of the measure is implicit space.
    pub end: Rational,
}

/// The part of a voice, and the ranks of its home staff and of itself.
#[derive(Clone, Copy)]
pub(crate) struct VoiceOwner {
    pub(crate) part: usize,
    pub(crate) staff: usize,
    pub(crate) voice: usize,
}

/// `halved`: the notes of the tremolos between two notes. The first error of each voice in each
/// measure is reported.
pub(crate) fn build(
    measures: &mut [Measure],
    owners: &BTreeMap<&str, VoiceOwner>,
    halved: &BTreeSet<&str>,
    ctx: &mut Context<'_>,
) {
    for (measure, row) in measures.iter_mut().enumerate() {
        let Some(length) = ctx.index.measures.get(measure).map(|bar| bar.length) else {
            // The measures end where the time of the score is out of range.
            break;
        };
        ctx.measure.clone_from(&row.id);
        let path = child(&child("/music/measures", measure), "voices");
        if let Some(voices) = &mut row.voices {
            let mut empty = Vec::new();
            for (voice_no, (name, written)) in voices.0.iter_mut().enumerate() {
                let owner = owners[name.as_str()];
                let path = child(&path, name.as_str());
                let mut walk = Walk {
                    bounded: !ctx.unsound_measures.contains(&measure),
                    ctx,
                    halved,
                    measure,
                    length,
                    owner,
                    items: Vec::new(),
                    tuplets: Vec::new(),
                    overflow: None,
                    reach: Rational::ZERO,
                };
                let scale = walk.ctx.index.measures[measure].scale_on(owner.staff);
                let result = walk.list(written, &path, &path, Rational::ZERO, scale);
                if let Some((code, path)) = walk.overflow {
                    let measure = message::measure(Some(measure), row.id.as_deref());
                    let voice = message::quote(name);
                    let total = match &result {
                        Ok(_) => format!(
                            "Voice {voice} is {} long in {measure}, which has {length}.",
                            message::quarters(walk.reach)
                        ),
                        Err(_) => format!(
                            "Voice {voice} is too long in {measure}, which has {}.",
                            message::quarters(length)
                        ),
                    };
                    let item = if code == INVALID_TUPLET_BARLINE {
                        "This item of a tuplet ends"
                    } else {
                        "This item ends"
                    };
                    let message = format!("{total} {item} beyond the measure.");
                    walk.ctx.report_written(Fault::new(code, path, message));
                }
                let end = match result {
                    Ok((end, _)) => end,
                    Err(error) => {
                        walk.ctx.report_written(error);
                        continue;
                    }
                };
                if walk.items.is_empty() {
                    empty.push(voice_no);
                } else {
                    walk.ctx.index.measures[measure].voices.push(VoiceIndex {
                        name: name.clone(),
                        staff: owner.staff,
                        items: walk.items,
                        end,
                    });
                }
            }
            for i in empty.into_iter().rev() {
                voices.0.remove(i);
            }
            if voices.0.is_empty() {
                row.voices = None;
            }
        }
    }
    ctx.measure = None;
}

struct Walk<'a, 'src> {
    ctx: &'a mut Context<'src>,
    halved: &'a BTreeSet<&'a str>,
    measure: usize,
    length: Rational,
    owner: VoiceOwner,
    items: Vec<ItemIndex>,
    tuplets: Vec<usize>,
    /// Whether the length of the measure is known.
    bounded: bool,
    /// The code and the place of the first item that ends beyond the measure.
    overflow: Option<(&'static str, String)>,
    /// The latest end of an item.
    reach: Rational,
}

impl Walk<'_, '_> {
    fn list(
        &mut self,
        rows: &mut Vec<Item>,
        source: &str,
        written: &str,
        start: Rational,
        scale: Rational,
    ) -> Result<(Rational, bool)> {
        let mut cursor = start;
        let mut has_head = false;
        let mut input = std::mem::take(rows).into_iter().enumerate().peekable();
        while let Some((index, mut row)) = input.next() {
            let path = child(source, index);
            let pointer = child(written, rows.len());
            if let Item::Space(written_space) = &mut row {
                let start = cursor;
                let mut space = Rational::ZERO;
                let mut last = index;
                let mut next = Some(written_space.space.parse::<Rational>().unwrap());
                while let Some(value) = next {
                    let at = child(source, last);
                    space = time(space.checked_add(value), &at)?;
                    cursor = time(
                        cursor.checked_add(time(value.checked_mul(scale), &at)?),
                        &at,
                    )?;
                    self.boundary(cursor, &at);
                    next = input.peek().and_then(|(_, item)| match item {
                        Item::Space(space) => Some(space.space.parse::<Rational>().unwrap()),
                        _ => None,
                    });
                    if next.is_some() {
                        last = input.next().expect("peeked space").0;
                    }
                }
                if self.tuplets.is_empty() && input.peek().is_none() {
                    for index in index..=last {
                        self.ctx.notice_written(
                            "trailing_space",
                            child(source, index).into(),
                            format_args!(
                                "This space is at the end of the voice, where the rest of the \
                                 measure is empty anyway. It can be left out."
                            ),
                            None,
                        );
                    }
                    cursor = start;
                    break;
                }
                for next in index + 1..=last {
                    let first = child(source, index);
                    self.ctx.notice_written(
                        "adjacent_spaces",
                        child(source, next).into(),
                        format_args!(
                            "This space follows another one. The canonical form writes one space \
                             of {}.",
                            message::quarters(space)
                        ),
                        Some((first.into(), "the first of these spaces")),
                    );
                }
                let duration = time(cursor.checked_sub(start), &path)?;
                self.push(
                    &path,
                    &pointer,
                    ItemKind::Space,
                    start,
                    duration,
                    cursor,
                    scale,
                );
                written_space.space = space.to_string();
            } else if let Item::Tuplet(tuplet) = &mut row {
                let (actual, normal) = tuplet.tuplet.split_once(':').expect("checked tuplet");
                let (actual, normal) = (
                    actual.parse::<u32>().unwrap(),
                    normal.parse::<i64>().unwrap(),
                );
                if self.tuplets.len() == 4 {
                    return Err(Fault::new(
                        INVALID_TUPLET,
                        &path,
                        "This tuplet is inside four others. Tuplets can be nested up to four deep.",
                    ));
                }
                let factor = time(
                    scale.checked_mul(Rational::new(normal, actual).unwrap()),
                    &path,
                )?;
                let item = self.push(
                    &path,
                    &pointer,
                    ItemKind::Tuplet,
                    cursor,
                    Rational::ZERO,
                    cursor,
                    scale,
                );
                self.tuplets.push(item);
                let (end, contains_heads) = self.list(
                    &mut tuplet.items,
                    &child(&path, "items"),
                    &child(&pointer, "items"),
                    cursor,
                    factor,
                )?;
                self.tuplets.pop();
                if !contains_heads {
                    return Err(Fault::new(
                        INVALID_ITEM,
                        &path,
                        "This tuplet has no note and no rest. It needs at least one.",
                    ));
                }
                let duration = time(end.checked_sub(cursor), &path)?;
                let unit = time(duration.checked_div(factor), &path)?;
                let unit = time(unit.checked_mul(Rational::new(1, actual).unwrap()), &path)?;
                if !is_written_duration(unit) && self.overflow.is_none() {
                    let content = time(duration.checked_div(factor), &path)?;
                    let message = format!(
                        "The items of this {actual}:{normal} tuplet are {} long as written. They must \
                         make {actual} equal note values, such as {} for eighth notes.",
                        message::quarters(content),
                        Rational::new(actual.into(), 2).expect("a length")
                    );
                    return Err(Fault::new(INVALID_TUPLET_CONTENT, &path, message));
                }
                self.items[item].duration = duration;
                self.items[item].end = end;
                cursor = end;
                has_head = true;
            } else {
                cursor =
                    self.measured(RhythmicRecord::Item(&row), &path, &pointer, cursor, scale)?;
                has_head = true;
            }
            rows.push(row);
        }
        Ok((cursor, has_head))
    }

    fn measured(
        &mut self,
        row: RhythmicRecord<'_>,
        path: &str,
        pointer: &str,
        onset: Rational,
        scale: Rational,
    ) -> Result<Rational> {
        let kind = item_kind(row);
        let dots = row.dots();
        let written = row.written_type().unwrap();
        let duration = if written == crate::schema::WrittenValue::Measure {
            if onset != Rational::ZERO || !self.tuplets.is_empty() {
                let message = if self.tuplets.is_empty() {
                    format!(
                        "A rest of the value \"measure\" fills the whole measure, and this one comes \
                         after {}. Write a rest with a note value.",
                        message::quarters(onset)
                    )
                } else {
                    "A rest of the value \"measure\" cannot stand in a tuplet. Write a rest with a \
                     note value."
                        .into()
                };
                return Err(Fault::new(INVALID_MEASURE_REST, path, message));
            }
            if dots != 0 {
                return Err(Fault::new(
                    INVALID_REST_NOTATION,
                    path,
                    "A rest of the value \"measure\" fills the measure and cannot have dots.",
                ));
            }
            self.length
        } else {
            let scale = if row
                .heads()
                .any(|head| head.id.is_some_and(|id| self.halved.contains(id)))
            {
                time(scale.checked_mul(Rational::new(1, 2).unwrap()), path)?
            } else {
                scale
            };
            time(written_duration(written, dots).checked_mul(scale), "")?
        };
        let end = time(onset.checked_add(duration), "")?;
        let start = self.ctx.index.measures[self.measure].start;
        time(start.checked_add(onset), "")?;
        time(start.checked_add(end), "")?;
        self.boundary(end, &head_path(path, kind, 0));
        let host = self.push(path, pointer, kind, onset, duration, end, scale);
        let position = self.position(host, onset, CutSide::Main);
        let staff = self.index_heads(row, host, position, self.owner.staff, 0)?;
        let cue = self.items[host].heads.iter().all(|head| head.cue);
        for (field, attachment, at, side) in [
            (
                "graces",
                GraceAttachment::Before(host),
                onset,
                CutSide::BeforeGrace,
            ),
            (
                "tail_graces",
                GraceAttachment::After(host),
                end,
                CutSide::Left,
            ),
        ] {
            let graces = row.graces(matches!(attachment, GraceAttachment::After(_)));
            for (i, grace) in graces.iter().enumerate() {
                let grace = RhythmicRecord::Grace(grace);
                let path = child(&child(path, field), i);
                if grace.slash()
                    && matches!(
                        grace.written_type(),
                        Some(
                            crate::schema::WrittenValue::Whole
                                | crate::schema::WrittenValue::Breve
                                | crate::schema::WrittenValue::Long
                                | crate::schema::WrittenValue::Maxima
                        )
                    )
                {
                    let value = grace.written_type().map_or("", |value| value.as_str());
                    let message = format!(
                        "A grace note of the value {} has no stem for a slash. Write a shorter value, \
                         or leave \"slash\" out.",
                        message::quote(value)
                    );
                    return Err(Fault::new(
                        INVALID_GRACE_GROUP,
                        child(&path, "slash"),
                        message,
                    ));
                }
                let pointer = child(&child(pointer, field), i);
                let item = self.push(
                    &path,
                    &pointer,
                    item_kind(grace),
                    at,
                    Rational::ZERO,
                    at,
                    Rational::ONE,
                );
                self.items[item].grace = Some(attachment);
                let mut position = self.position(item, at, side);
                position.grace = Some(i);
                let base = match attachment {
                    GraceAttachment::Before(_) => -(graces.len() as i64),
                    // After the end of the host (`i64::MIN`), before the before-graces.
                    GraceAttachment::After(_) => i64::MIN / 4,
                };
                self.index_heads(grace, item, position, staff, base + i as i64)?;
                for head in &mut self.items[item].heads {
                    head.cue = cue;
                }
            }
        }
        Ok(end)
    }

    fn boundary(&mut self, end: Rational, path: &str) {
        self.reach = self.reach.max(end);
        if self.bounded && end > self.length && self.overflow.is_none() {
            let code = if self.tuplets.is_empty() {
                INVALID_EVENT_OFFSET
            } else {
                INVALID_TUPLET_BARLINE
            };
            self.overflow = Some((code, path.into()));
        }
    }

    #[expect(clippy::too_many_arguments)]
    fn push(
        &mut self,
        path: &str,
        pointer: &str,
        kind: ItemKind,
        onset: Rational,
        duration: Rational,
        end: Rational,
        scale: Rational,
    ) -> usize {
        let index = self.items.len();
        if path != pointer {
            let place = |pointer: &str| Place::from(pointer).path();
            self.ctx.original.moved(&place(pointer), place(path));
        }
        self.items.push(ItemIndex {
            pointer: pointer.into(),
            kind,
            onset,
            duration,
            end,
            heads: Vec::new(),
            representative: None,
            tuplets: self.tuplets.clone(),
            grace: None,
            enclosing_scale: scale,
        });
        index
    }

    fn position(&self, item: usize, offset: Rational, side: CutSide) -> WrittenPosition {
        WrittenPosition {
            measure: self.measure,
            offset,
            side,
            part: Some(self.owner.part),
            voice: Some(self.owner.voice),
            item: Some(item),
            ..WrittenPosition::default()
        }
    }

    fn index_heads(
        &mut self,
        row: RhythmicRecord<'_>,
        item: usize,
        position: WrittenPosition,
        staff: usize,
        grace_order: i64,
    ) -> Result<usize> {
        let entry = &mut self.items[item];
        let mut notes = BTreeMap::new();
        let mut strings = BTreeMap::new();

        for (index, head) in row.heads().enumerate() {
            let staff = head
                .staff
                .map(|name| self.ctx.index.rank(name))
                .unwrap_or(staff);
            let bar = &self.ctx.index.measures[self.measure];
            let home = bar.meter_on(self.owner.staff);
            if bar.meter_on(staff) != home {
                let place = self
                    .ctx
                    .source_pointer(&head_path(&entry.pointer, entry.kind, index));
                let message = format!(
                    "This staff has the time signature {}, and the staff of the voice has {home}. The \
                     notes and rests of a voice are on staves with one time signature.",
                    bar.meter_on(staff)
                );
                return Err(Fault::new(UNSUPPORTED_CROSS_STAFF_METER, place, message));
            }
            let note = head.note;
            let pitch = Pitch::parse(note);
            let instrument = self.ctx.index.instruments.get(note).copied();
            let place = |head| {
                let pointer = head_path(&entry.pointer, entry.kind, head);
                self.ctx.source_pointer(&pointer)
            };
            let twin = notes.insert((staff, note), (index, head.string));
            if let Some((first, string)) = twin {
                if string.is_none() || head.string.is_none() {
                    let message = format!(
                        "This chord has {} twice on one staff.",
                        message::quote(note)
                    );
                    return Err(Fault::new(INVALID_CHORD, place(index), message)
                        .with_related(place(first), "first written here"));
                }
            }
            if let Some(string) = head.string {
                if let Some(first) = strings.insert(string, index) {
                    let message = format!("This chord has two notes on string {string}.");
                    return Err(Fault::new(INVALID_STRING_NUMBER, place(index), message)
                        .with_related(place(first), "the other note"));
                }
            }
            let start = WrittenPosition {
                staff: Some(staff),
                head: Some(index),
                ..position
            };
            let end = if entry.grace.is_some() {
                WrittenPosition {
                    grace_end: true,
                    ..start
                }
            } else {
                WrittenPosition {
                    offset: entry.end,
                    side: CutSide::Left,
                    ..start
                }
            };
            self.ctx.index.remember_name(
                head.id,
                WrittenRecord {
                    start,
                    end: Some(end),
                    row: (0, 0),
                },
            );
            let kind = NoteKind::of(note).record_kind(entry.grace.is_some());
            let pointer = head_path(&entry.pointer, entry.kind, index);
            self.ctx.index.rebase_name(head.id, &pointer);
            entry.heads.push(HeadIndex {
                id: HeadId::default(),
                grace_order,
                pitch,
                level: pitch.or(instrument.map(|row| Pitch::at_position(row.position))),
                key: match pitch {
                    Some(pitch) => Some(HeadKey::Midi(pitch.midi())),
                    None => instrument.map(|_| HeadKey::Instrument(self.ctx.index.rank(note))),
                },
                cue: head.cue,
                string: head.string,
                kind,
                pointer,
                position: start,
            });
        }
        let representative = crate::representative_head(entry.heads.iter().map(|head| head.level))
            .expect("note or chord has heads");
        entry.representative = Some(representative);
        Ok(entry.heads[representative].position.staff.unwrap())
    }
}

fn item_kind(row: RhythmicRecord<'_>) -> ItemKind {
    if row.chord().is_some() {
        ItemKind::Chord
    } else {
        ItemKind::Note
    }
}

pub(crate) fn head_path(path: &str, kind: ItemKind, index: usize) -> String {
    if kind == ItemKind::Chord {
        child(&child(path, "chord"), index)
    } else {
        path.into()
    }
}
