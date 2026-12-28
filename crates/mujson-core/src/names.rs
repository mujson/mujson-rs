//! The global name table. Unnamed records use their document position.
use crate::codes::*;
use crate::path::{Path, Place, Step};
use crate::similar::Search;
use crate::{message, Fault};
use serde_json::Value;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RecordKind {
    PageText,
    Part,
    Instrument,
    Staff,
    Ossia,
    OssiaStaff,
    Voice,
    Measure,
    Note,
    GraceNote,
    Rest,
    Barline,
    Rehearsal,
    Harmony,
    FiguredBass,
    Dynamic,
    Text,
    Tempo,
    Span,
    Hairpin,
    Pedal,
    PedalChange,
    OctaveLine,
    Line,
    Repeat,
    Target,
    Jump,
    Omission,
}

impl RecordKind {
    /// What a musician calls such a record.
    pub(crate) const fn noun(self) -> &'static str {
        match self {
            Self::PageText => "page text",
            Self::Part => "part",
            Self::Instrument => "unpitched instrument",
            Self::Staff => "staff",
            Self::Ossia => "ossia",
            Self::OssiaStaff => "ossia staff",
            Self::Voice => "voice",
            Self::Measure => "measure",
            Self::Note => "note",
            Self::GraceNote => "grace note",
            Self::Rest => "rest",
            Self::Barline => "barline",
            Self::Rehearsal => "rehearsal mark",
            Self::Harmony => "chord symbol",
            Self::FiguredBass => "figured bass",
            Self::Dynamic => "dynamic",
            Self::Text => "text direction",
            Self::Tempo => "tempo",
            Self::Span => "span between notes",
            Self::Hairpin => "hairpin",
            Self::Pedal => "pedal",
            Self::PedalChange => "pedal change",
            Self::OctaveLine => "octave line",
            Self::Line => "line",
            Self::Repeat => "repeat",
            Self::Target => "jump target",
            Self::Jump => "jump",
            Self::Omission => "omission",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Name {
    pub kind: RecordKind,
    pub(crate) place: Place,
    pub(crate) ordinal: usize,
    pub(crate) part: Option<usize>,
}

impl Name {
    /// The record in a sentence: a measure by its position, another record by its kind.
    pub(crate) fn describe(&self) -> String {
        match self.kind {
            RecordKind::Measure => message::measure(self.place.position(), None),
            kind => message::a(kind.noun()),
        }
    }

    /// The address of the record.
    pub fn pointer(&self) -> String {
        self.place.to_string()
    }
}

#[derive(Debug, Default)]
pub struct Index {
    names: BTreeMap<String, Name>,
    pub(crate) measures: Vec<crate::index::MeasureIndex>,
    pub(crate) written: BTreeMap<String, crate::index::WrittenRecord>,
    pub(crate) instruments: BTreeMap<String, crate::index::InstrumentIndex>,
    heads: Vec<[usize; 4]>,
}

impl Index {
    pub(crate) fn finish_heads(&mut self) {
        for (m, bar) in self.measures.iter_mut().enumerate() {
            bar.voices
                .sort_by_key(|voice| self.names[&voice.name].ordinal);
            for (v, voice) in bar.voices.iter_mut().enumerate() {
                for (i, item) in voice.items.iter_mut().enumerate() {
                    for (h, head) in item.heads.iter_mut().enumerate() {
                        let id = u32::try_from(self.heads.len())
                            .expect("document budget bounds head count");
                        head.id = crate::index::HeadId(id);
                        self.heads.push([m, v, i, h]);
                    }
                }
            }
        }
    }

    pub(crate) fn locate_head(&self, id: crate::index::HeadId) -> [usize; 4] {
        self.heads[id.0 as usize]
    }

    pub fn name(&self, name: &str) -> Option<&Name> {
        self.names.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = (&str, &Name)> {
        self.names.iter().map(|(key, value)| (key.as_str(), value))
    }

    pub(crate) fn insert(
        &mut self,
        name: &str,
        kind: RecordKind,
        path: &Path,
        enclosing_part: Option<usize>,
    ) -> Result<(), Fault> {
        let ordinal = self.names.len();
        match self.names.entry(name.into()) {
            Entry::Occupied(existing) => Err(Fault::new(
                if kind == RecordKind::Ossia && existing.get().kind == RecordKind::Staff {
                    INVALID_OSSIA_TARGET
                } else {
                    DUPLICATE_ID
                },
                path.field("id"),
                format!(
                    "The name {} is already used by {}. Give this {} another name, or leave its \
                     \"id\" out.",
                    message::quote(name),
                    existing.get().describe(),
                    kind.noun(),
                ),
            )
            .with_related(existing.get().place.field("id"), "first used here")),
            Entry::Vacant(slot) => {
                let part = path.part().or(enclosing_part);
                slot.insert(Name {
                    kind,
                    place: path.into(),
                    ordinal,
                    part,
                });
                Ok(())
            }
        }
    }

    pub(crate) fn rebase_name(&mut self, id: Option<&str>, path: &str) {
        if let Some(entry) = id.and_then(|id| self.names.get_mut(id)) {
            entry.place = path.into();
        }
    }

    pub(crate) fn rerank(
        &mut self,
        staves: &BTreeMap<usize, usize>,
        voices: &BTreeMap<usize, usize>,
    ) {
        let remap = |rank, order: &BTreeMap<_, _>| order.get(&rank).copied().unwrap_or(rank);
        for name in self.names.values_mut() {
            name.ordinal = match name.kind {
                RecordKind::Staff | RecordKind::OssiaStaff => remap(name.ordinal, staves),
                RecordKind::Voice => remap(name.ordinal, voices),
                _ => name.ordinal,
            };
        }
        let position = |at: &mut crate::index::WrittenPosition| {
            at.staff = at.staff.map(|rank| remap(rank, staves));
            at.voice = at.voice.map(|rank| remap(rank, voices));
            at.scope = at.scope.map(|(level, rank)| {
                let rank = match level {
                    1 => remap(rank, staves),
                    2 => remap(rank, voices),
                    _ => rank,
                };
                (level, rank)
            });
        };
        for measure in &mut self.measures {
            let meters = std::mem::take(&mut measure.staff_meters).into_iter();
            measure.staff_meters = meters
                .map(|(staff, meter)| (remap(staff, staves), meter))
                .collect();
            for voice in &mut measure.voices {
                voice.staff = remap(voice.staff, staves);
                for head in voice.items.iter_mut().flat_map(|item| &mut item.heads) {
                    position(&mut head.position);
                }
            }
        }
        for row in self.written.values_mut() {
            position(&mut row.start);
            if let Some(end) = &mut row.end {
                position(end);
            }
        }
    }

    pub(crate) fn rank(&self, name: &str) -> usize {
        self.name(name).map_or(usize::MAX, |entry| entry.ordinal)
    }

    pub(crate) fn scope_rank(&self, name: Option<&str>) -> (Option<usize>, u8, usize) {
        let Some(entry) = name.and_then(|name| self.name(name)) else {
            return (None, 0, 0);
        };
        let level = match entry.kind {
            RecordKind::Part => 0,
            RecordKind::Staff | RecordKind::OssiaStaff => 1,
            _ => 2,
        };
        (entry.part, level, entry.ordinal)
    }
}

/// Whether a string can name a written MuJSON record.
pub fn valid(name: &str) -> bool {
    !name.is_empty()
        && name != "score"
        && !name.chars().any(|c| {
            c == '@' || c.is_whitespace() || c.is_control() || !crate::text::xml_character(c)
        })
}

/// Why a string cannot name a record.
pub(crate) fn fault(name: &str) -> Option<String> {
    if valid(name) {
        return None;
    }
    let written = message::quote(name);
    Some(if name.is_empty() {
        "This name is empty. Write at least one character, or leave the field out.".into()
    } else if name == "score" {
        "\"score\" cannot be the name of a record: it means the whole score.".into()
    } else if name.contains('@') {
        format!("The name {written} contains \"@\", which separates a name from an offset.")
    } else if name.contains(char::is_whitespace) {
        format!("The name {written} contains a blank. Write a name without blanks.")
    } else {
        format!("The name {written} contains a character that names cannot have.")
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub(crate) kinds: &'static [RecordKind],
    pub(crate) code: &'static str,
}

pub(crate) const fn target(kinds: &'static [RecordKind], code: &'static str) -> Target {
    Target { kinds, code }
}

#[derive(Clone)]
pub(crate) struct Reference {
    pub(crate) name: String,
    pub(crate) path: Path,
    pub(crate) target: Target,
    pub(crate) owner: Owner,
}

/// A set of kinds of records.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Kinds(u32);

impl Kinds {
    pub(crate) const NONE: Self = Self(0);
    /// What a record in the place of a note can be: its fields decide.
    pub(crate) const NOTES: Self = Self::NONE
        .with(RecordKind::Note)
        .with(RecordKind::GraceNote)
        .with(RecordKind::Rest);

    const fn with(self, kind: RecordKind) -> Self {
        Self(self.0 | 1 << kind as u32)
    }

    /// The kinds that a record of a table can have.
    pub(crate) const fn of(kind: RecordKind) -> Self {
        match kind {
            RecordKind::Note | RecordKind::GraceNote | RecordKind::Rest => Self::NOTES,
            kind => Self::NONE.with(kind),
        }
    }

    pub(crate) const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub(crate) fn is_empty(self) -> bool {
        self == Self::NONE
    }

    fn has_one_of(self, kinds: &[RecordKind]) -> bool {
        kinds.iter().any(|&kind| !self.meets(kind).is_empty())
    }

    fn meets(self, kind: RecordKind) -> Self {
        Self(self.0 & Self::NONE.with(kind).0)
    }
}

/// The records that broken values may declare, by their part; none where that is not known.
#[derive(Default)]
struct Possible(BTreeMap<Option<usize>, Kinds>);

impl Possible {
    fn add(&mut self, kinds: Kinds, part: Option<usize>) {
        let known = self.0.entry(part).or_default();
        *known = known.and(kinds);
    }

    /// Whether the reference can mean one of them.
    fn answers(&self, reference: &Reference) -> bool {
        let kinds = |part| {
            let kinds = self.0.get(&part).copied();
            kinds.is_some_and(|kinds| kinds.has_one_of(reference.target.kinds))
        };
        match reference.owner {
            Owner::Any => self.0.keys().any(|&part| kinds(part)),
            Owner::Part(part) => kinds(None) || kinds(Some(part)),
        }
    }
}

/// In a file with errors, the records that its broken values declare or may declare.
#[derive(Default)]
pub(crate) struct Doubtful {
    named: BTreeMap<String, Possible>,
    /// Those whose name cannot be read. It can be any that is missing.
    lost: Possible,
}

impl Doubtful {
    pub(crate) fn lose(&mut self, kinds: Kinds, part: Option<usize>) {
        if !kinds.is_empty() {
            self.lost.add(kinds, part);
        }
    }

    /// The value may be the name of a record of these kinds.
    pub(crate) fn name(&mut self, value: &Value, kinds: Kinds, part: Option<usize>) {
        let name = match value {
            Value::String(name) => name.clone(),
            Value::Number(name) => name.to_string(),
            _ => return,
        };
        if !kinds.is_empty() {
            self.named.entry(name).or_default().add(kinds, part);
        }
    }

    /// The value may hold records of these kinds.
    pub(crate) fn records(&mut self, value: &Value, kinds: Kinds, part: Option<usize>) {
        if kinds.is_empty() {
            return;
        }
        match value {
            Value::Object(fields) => {
                if let Some(id) = fields.get("id") {
                    self.name(id, kinds, part);
                }
                fields
                    .values()
                    .for_each(|value| self.records(value, kinds, part));
            }
            Value::Array(rows) => rows
                .iter()
                .for_each(|value| self.records(value, kinds, part)),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Owner {
    #[default]
    Any,
    Part(usize),
}

impl Reference {
    fn accepts(&self, entry: &Name) -> bool {
        let same_part = match &self.owner {
            Owner::Any => true,
            Owner::Part(part) => entry.part == Some(*part),
        };
        self.target.kinds.contains(&entry.kind) && same_part
    }

    /// Whether an earlier error can be the reason that this reference seems wrong.
    pub(crate) fn uncertain(&self, index: &Index, doubtful: &Doubtful) -> bool {
        let named = doubtful.named.get(&self.name);
        if named.is_some_and(|records| records.answers(self)) {
            return true;
        }
        match index.name(&self.name) {
            // The part of a note is that of its voice.
            Some(entry) => entry.part.is_none() && self.target.kinds.contains(&entry.kind),
            None => doubtful.lost.answers(self),
        }
    }

    pub(crate) fn check(&self, index: &Index) -> Result<(), Fault> {
        let entry = index.name(&self.name);
        if entry.is_some_and(|entry| self.accepts(entry)) {
            return Ok(());
        }
        let name = message::quote(&self.name);
        // The key of a table is the name itself.
        let field = match self.path.split() {
            Some((_, Step::Key(_))) => "The key".into(),
            _ => message::field(&self.path),
        };
        let kinds = self.target.kinds.iter().map(|kind| message::a(kind.noun()));
        let kinds = message::join(kinds, "or");
        let error = |message| Fault::new(self.target.code, &self.path, message);
        let Some(entry) = entry else {
            let error = error(if self.target.kinds == [RecordKind::Instrument] {
                format!(
                    "{name} is not a pitch, and no instrument has this name. Write a step, its \
                     accidental and its octave, such as \"C4\" or \"F#3\"; or the name of an \
                     instrument of the part."
                )
            } else {
                format!("No record has the name {name}. {field} must name {kinds}.")
            });
            let reference = self.clone();
            return Err(error.with_advice(move |index, search| reference.hint(index, search)));
        };
        let message = if self.target.kinds.contains(&entry.kind) {
            format!(
                "{name} is {} of another part. {field} must name {kinds} of the same part.",
                entry.describe()
            )
        } else {
            format!("{name} is {}. {field} must name {kinds}.", entry.describe())
        };
        Err(error(message).with_related(entry.place.clone(), format!("{name} is this record")))
    }

    /// The hint at a similar name that could stand here.
    fn hint(&self, index: &Index, search: &mut Search) -> String {
        let names = index.names().filter(|(_, entry)| self.accepts(entry));
        let near = search.nearest(&self.name, names.map(|(name, _)| name));
        near.map_or_else(String::new, message::hint)
    }
}

pub(crate) struct RangeReference {
    pub(crate) ends: [String; 2],
    pub(crate) owner: bool,
    pub(crate) path: Path,
    pub(crate) code: &'static str,
}

impl RangeReference {
    /// `repeats`: the ranges of the written repeats, when they are known. The two ends are
    /// references of their own; a range with a wrong one is not checked here.
    pub(crate) fn check(
        &self,
        index: &Index,
        repeats: Option<&BTreeSet<[String; 2]>>,
    ) -> Result<(), Fault> {
        let measure = |name: &String| {
            let entry = index.name(name);
            entry.filter(|entry| entry.kind == RecordKind::Measure)
        };
        let [Some(first), Some(last)] = self.ends.each_ref().map(measure) else {
            return Ok(());
        };
        let backwards = first.ordinal > last.ordinal;
        let unknown = self.owner && repeats.is_some_and(|repeats| !repeats.contains(&self.ends));
        if !backwards && !unknown {
            return Ok(());
        }
        let [from, to] = self.ends.each_ref().map(|name| message::quote(name));
        let message = if backwards {
            format!("The range runs backwards: measure {from} comes after measure {to}.")
        } else {
            format!(
                "No repeat goes from measure {from} to measure {to}. \"of\" must give the first \
                 and the last measure of a repeat in \"routes\"."
            )
        };
        Err(Fault::new(self.code, &self.path, message))
    }
}
