//! The global name table. Unnamed records use their document position.
use crate::codes::*;
use crate::Diagnostic;
use std::collections::{btree_map::Entry, BTreeMap};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RecordKind {
    PageText,
    Part,
    Staff,
    Ossia,
    OssiaStaff,
    Voice,
    Measure,
    Note,
    GraceNote,
    Rest,
    Unpitched,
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

#[derive(Clone, Debug)]
pub struct Name {
    pub kind: RecordKind,
    pub pointer: String,
    pub(crate) ordinal: usize,
    pub(crate) part: Option<usize>,
}

#[derive(Debug, Default)]
pub struct Index {
    names: BTreeMap<String, Name>,
    pub(crate) measures: Vec<crate::index::MeasureIndex>,
    pub(crate) written: BTreeMap<String, crate::index::WrittenRecord>,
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
        pointer: &str,
        enclosing_part: Option<usize>,
    ) -> Result<(), Diagnostic> {
        let ordinal = self.names.len();
        match self.names.entry(name.into()) {
            Entry::Occupied(existing) => Err(Diagnostic::error(
                if kind == RecordKind::Ossia && existing.get().kind == RecordKind::Staff {
                    INVALID_OSSIA_TARGET
                } else {
                    DUPLICATE_ID
                },
                &crate::input::child(pointer, "id"),
                format!("Name {name:?} is already declared"),
            )),
            Entry::Vacant(slot) => {
                let part = pointer
                    .strip_prefix("/music/parts/")
                    .and_then(|path| path.split('/').next()?.parse().ok())
                    .or(enclosing_part);
                slot.insert(Name {
                    kind,
                    pointer: pointer.into(),
                    ordinal,
                    part,
                });
                Ok(())
            }
        }
    }

    pub(crate) fn rebase_name(&mut self, id: Option<&str>, path: &str) {
        if let Some(entry) = id.and_then(|id| self.names.get_mut(id)) {
            entry.pointer = path.into();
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

#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub(crate) kinds: &'static [RecordKind],
    pub(crate) code: &'static str,
}

pub(crate) const fn target(kinds: &'static [RecordKind], code: &'static str) -> Target {
    Target { kinds, code }
}

pub(crate) struct Reference {
    pub(crate) name: String,
    pub(crate) pointer: String,
    pub(crate) target: Target,
    pub(crate) owner: Owner,
}

#[derive(Default)]
pub(crate) enum Owner {
    #[default]
    Any,
    Part(usize),
}

impl Reference {
    pub(crate) fn check(&self, index: &Index) -> Result<(), Diagnostic> {
        let valid = index.name(&self.name).is_some_and(|entry| {
            let same_part = match &self.owner {
                Owner::Any => true,
                Owner::Part(part) => entry.part == Some(*part),
            };
            self.target.kinds.contains(&entry.kind) && same_part
        });
        if valid {
            Ok(())
        } else {
            Err(Diagnostic::error(
                self.target.code,
                &self.pointer,
                format!("Name {:?} must identify a permitted record here", self.name),
            ))
        }
    }
}

pub(crate) struct RangeReference {
    pub(crate) ends: [String; 2],
    pub(crate) owner: bool,
    pub(crate) pointer: String,
    pub(crate) code: &'static str,
}

impl RangeReference {
    pub(crate) fn check(
        &self,
        index: &Index,
        repeats: &std::collections::BTreeSet<[String; 2]>,
    ) -> Result<(), Diagnostic> {
        if index.rank(&self.ends[0]) > index.rank(&self.ends[1]) {
            return Err(Diagnostic::error(
                self.code,
                &self.pointer,
                "Measure range is reversed",
            ));
        }
        if self.owner && !repeats.contains(&self.ends) {
            return Err(Diagnostic::error(
                self.code,
                &self.pointer,
                "Repeat owner has no written repeat",
            ));
        }
        Ok(())
    }
}
