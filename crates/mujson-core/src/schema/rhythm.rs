use super::*;

#[derive(Clone, Copy)]
pub(crate) enum RhythmicRecord<'a> {
    Item(&'a Item),
    Grace(&'a Grace),
}

#[derive(Clone, Copy)]
pub(crate) struct HeadRecord<'a> {
    pub id: Option<&'a str>,
    pub staff: Option<&'a str>,
    pub note: &'a str,
    pub cue: bool,
    pub marks: &'a [Mark],
    pub fingering: Option<&'a str>,
    pub string: Option<u32>,
}

impl<'a> RhythmicRecord<'a> {
    pub(crate) fn written_type(self) -> Option<WrittenValue> {
        Some(match self {
            Self::Item(Item::Note(row)) => row.r#type,
            Self::Item(Item::Chord(row)) => row.r#type,
            Self::Grace(Grace::Note(row)) => row.r#type,
            Self::Grace(Grace::Chord(row)) => row.r#type,
            _ => return None,
        })
    }

    pub(crate) fn dots(self) -> u8 {
        match self {
            Self::Item(Item::Note(row)) => row.dots,
            Self::Item(Item::Chord(row)) => row.dots,
            Self::Grace(Grace::Note(row)) => row.dots,
            Self::Grace(Grace::Chord(row)) => row.dots,
            _ => None,
        }
        .unwrap_or_default()
    }

    pub(crate) fn graces(self, after: bool) -> &'a [Grace] {
        let list = match self {
            Self::Item(Item::Note(row)) if after => &row.tail_graces,
            Self::Item(Item::Chord(row)) if after => &row.tail_graces,
            Self::Item(Item::Note(row)) => &row.graces,
            Self::Item(Item::Chord(row)) => &row.graces,
            _ => return &[],
        };
        list.as_deref().unwrap_or_default()
    }

    pub(crate) fn slash(self) -> bool {
        match self {
            Self::Grace(Grace::Note(row)) => row.slash == Some(true),
            Self::Grace(Grace::Chord(row)) => row.slash == Some(true),
            _ => false,
        }
    }

    pub(crate) fn marks(self) -> &'a [Mark] {
        match self {
            Self::Item(Item::Chord(row)) => row.marks.as_deref().unwrap_or_default(),
            Self::Grace(Grace::Chord(row)) => row.marks.as_deref().unwrap_or_default(),
            _ => self.head(0).map_or(&[], |head| head.marks),
        }
    }

    pub(crate) fn chord(self) -> Option<&'a [Head]> {
        match self {
            Self::Item(Item::Chord(row)) => Some(&row.chord),
            Self::Grace(Grace::Chord(row)) => Some(&row.chord),
            _ => None,
        }
    }

    pub(crate) fn head(self, i: usize) -> Option<HeadRecord<'a>> {
        macro_rules! fields {
            ($row:expr, $cue:expr) => {
                HeadRecord {
                    id: $row.id.as_deref(),
                    staff: $row.staff.as_deref(),
                    note: &$row.note,
                    cue: $cue,
                    marks: $row.marks.as_deref().unwrap_or_default(),
                    fingering: $row.fingering.as_deref(),
                    string: $row.string,
                }
            };
        }
        if let Some(chord) = self.chord() {
            let row = chord.get(i)?;
            return Some(fields!(row, row.cue == Some(true)));
        }
        match self {
            Self::Item(Item::Note(row)) if i == 0 => Some(fields!(row, row.cue == Some(true))),
            Self::Grace(Grace::Note(row)) if i == 0 => Some(fields!(row, false)),
            _ => None,
        }
    }

    pub(crate) fn heads(self) -> impl Iterator<Item = HeadRecord<'a>> {
        (0..self.chord().map_or(1, <[Head]>::len)).map_while(move |i| self.head(i))
    }

    pub(crate) fn passes(self) -> (Option<&'a [u32]>, Option<&'a [String; 2]>) {
        match self {
            Self::Item(Item::Note(row)) => (row.times.as_deref(), row.of.as_ref()),
            Self::Item(Item::Chord(row)) => (row.times.as_deref(), row.of.as_ref()),
            _ => (None, None),
        }
    }
}

impl Document {
    pub(crate) fn head_at(&self, pointer: &str) -> Option<HeadRecord<'_>> {
        if let Some((item, index)) = pointer.rsplit_once("/chord/") {
            self.rhythm_at(item)?.head(index.parse().ok()?)
        } else {
            self.rhythm_at(pointer)?.head(0)
        }
    }

    /// Follow the structural address assigned by the rhythm index.
    pub(crate) fn rhythm_at(&self, pointer: &str) -> Option<RhythmicRecord<'_>> {
        let mut path = pointer.strip_prefix("/music/measures/")?.split('/');
        let measure = self
            .music
            .measures
            .get(path.next()?.parse::<usize>().ok()?)?;
        (path.next()? == "voices").then_some(())?;
        let voice = path.next()?.replace("~1", "/").replace("~0", "~");
        let (_, items) = measure
            .voices
            .as_ref()?
            .0
            .iter()
            .find(|(name, _)| name == &voice)?;
        let mut items = items.as_slice();
        loop {
            let item = items.get(path.next()?.parse::<usize>().ok()?)?;
            let record = RhythmicRecord::Item(item);
            match path.next() {
                None => return Some(record),
                Some("items") => match item {
                    Item::Tuplet(tuplet) => items = &tuplet.items,
                    _ => return None,
                },
                Some(field @ ("graces" | "tail_graces")) => {
                    let grace = record
                        .graces(field == "tail_graces")
                        .get(path.next()?.parse::<usize>().ok()?)?;
                    return path
                        .next()
                        .is_none()
                        .then_some(RhythmicRecord::Grace(grace));
                }
                _ => return None,
            }
        }
    }
}

impl Document {
    pub(crate) fn marks_at_mut(&mut self, pointer: &str) -> Option<&mut Vec<Mark>> {
        let mut path = pointer.strip_prefix("/music/measures/")?.split('/');
        let measure = self
            .music
            .measures
            .get_mut(path.next()?.parse::<usize>().ok()?)?;
        (path.next()? == "voices").then_some(())?;
        let voice = path.next()?.replace("~1", "/").replace("~0", "~");
        let (_, items) = measure
            .voices
            .as_mut()?
            .0
            .iter_mut()
            .find(|(name, _)| name == &voice)?;
        let mut items = items.as_mut_slice();
        loop {
            let item = items.get_mut(path.next()?.parse::<usize>().ok()?)?;
            let next = path.next();
            if next == Some("items") {
                let Item::Tuplet(tuplet) = item else {
                    return None;
                };
                items = &mut tuplet.items;
                continue;
            }
            if let Some(field @ ("graces" | "tail_graces")) = next {
                let list = match (item, field) {
                    (Item::Note(row), "graces") => row.graces.as_mut()?,
                    (Item::Note(row), _) => row.tail_graces.as_mut()?,
                    (Item::Chord(row), "graces") => row.graces.as_mut()?,
                    (Item::Chord(row), _) => row.tail_graces.as_mut()?,
                    _ => return None,
                };
                let row = list.get_mut(path.next()?.parse::<usize>().ok()?)?;
                return match (row, path.next()) {
                    (Grace::Note(row), None) => row.marks.as_mut(),
                    (Grace::Chord(row), None) => row.marks.as_mut(),
                    (Grace::Chord(row), Some("chord")) => row
                        .chord
                        .get_mut(path.next()?.parse::<usize>().ok()?)?
                        .marks
                        .as_mut(),
                    _ => None,
                };
            }
            return match (item, next) {
                (Item::Note(row), None) => row.marks.as_mut(),
                (Item::Chord(row), None) => row.marks.as_mut(),
                (Item::Chord(row), Some("chord")) => row
                    .chord
                    .get_mut(path.next()?.parse::<usize>().ok()?)?
                    .marks
                    .as_mut(),
                _ => None,
            };
        }
    }
}
