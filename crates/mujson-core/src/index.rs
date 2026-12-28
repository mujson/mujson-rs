//! Written measures and positions shared by validation and canonical ordering.
use crate::codes::*;
mod measure;
mod rhythm;

pub(crate) use measure::build as build_measures;
pub(crate) use measure::{default_count, default_groups};
pub use measure::{MeasureIndex, MeasureNumbering};
pub(crate) use rhythm::HeadId;
pub(crate) use rhythm::HeadKey;
pub(crate) use rhythm::{build as build_voices, VoiceOwner};
pub use rhythm::{GraceAttachment, HeadIndex, ItemIndex, ItemKind, VoiceIndex};

use crate::decode::{Context, Result};
use crate::names::Index;
use crate::scalar::{position, Cut, Rational};
use crate::Fault;

/// What the heads of an unpitched instrument have from it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InstrumentIndex {
    pub(crate) position: i8,
    pub(crate) notehead: crate::schema::NoteheadShape,
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum CutSide {
    Left,
    #[default]
    At,
    AfterBarline,
    BeforeGrace,
    AfterGraces,
    Main,
}

/// The place of a record in the written order of the score (core, Section 3.9.2). All ranks are
/// structural: the names of the records do not count.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct WrittenPosition {
    pub measure: usize,
    pub offset: Rational,
    pub side: CutSide,
    pub part: Option<usize>,
    pub(crate) scope: Option<(u8, usize)>,
    pub staff: Option<usize>,
    pub voice: Option<usize>,
    pub item: Option<usize>,
    pub grace: Option<usize>,
    /// The end of a grace (`n@end`): after all of its own attacks and before
    /// the next grace. The end of a main note is on the left side instead.
    pub grace_end: bool,
    pub head: Option<usize>,
}

impl WrittenPosition {
    pub(crate) fn at(measure: usize, offset: Rational) -> Self {
        Self {
            measure,
            offset,
            ..Self::default()
        }
    }

    pub(crate) fn with_side(self, side: CutSide) -> Self {
        Self { side, ..self }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WrittenRecord {
    pub(crate) start: WrittenPosition,
    pub(crate) end: Option<WrittenPosition>,
    /// The table, counted in the order of the canonical file, and the row in it.
    /// Records at one written position compare by it (canonical, Section 3).
    pub(crate) row: (usize, usize),
}

/// Musical time has no bound in the format: a value beyond [`Rational`] exceeds
/// the capacity of this implementation (core, Section 2.5).
pub(crate) fn time<T>(result: std::result::Result<T, &'static str>, path: &str) -> Result<T> {
    result.map_err(|_| {
        let message = format!(
            "A musical time here is beyond the range that this program can hold: fractions with up \
             to {} above and {} below the line.",
            i64::MAX,
            u32::MAX
        );
        Fault::new(RESOURCE_LIMIT, path, message)
    })
}

impl Index {
    pub fn measures(&self) -> &[MeasureIndex] {
        &self.measures
    }

    /// A measure in a sentence of a message.
    pub(crate) fn describe(&self, measure: usize) -> String {
        let name = self
            .measures
            .get(measure)
            .and_then(|bar| bar.name.as_deref());
        crate::message::measure(Some(measure), name)
    }

    /// A range of measures in a sentence of a message.
    pub(crate) fn describe_range(&self, first: usize, last: usize) -> String {
        if first == last {
            self.describe(first)
        } else {
            format!("{} to {}", self.describe(first), self.describe(last))
        }
    }

    pub fn written_position(&self, name: &str) -> Option<WrittenPosition> {
        self.written.get(name).map(|row| row.start)
    }

    pub fn written_end(&self, name: &str) -> Option<WrittenPosition> {
        self.written.get(name)?.end
    }

    /// Resolve a global cut in the closed interval of its written measure.
    pub fn cut(&self, address: &str) -> Option<WrittenPosition> {
        let (measure, cut) = position(address).ok()?;
        let measure = self.measure_ordinal(measure)?;
        self.local_cut(measure, cut)
    }

    /// Declaration index of a named measure.
    pub fn measure_ordinal(&self, name: &str) -> Option<usize> {
        let entry = self.name(name)?;
        let measure = entry.kind == crate::RecordKind::Measure;
        measure.then(|| entry.place.position()).flatten()
    }

    pub(crate) fn measure_range(&self, measures: &[String; 2]) -> [usize; 2] {
        [0, 1].map(|i| self.measure_ordinal(&measures[i]).expect("checked range"))
    }

    /// Read the optional local address with the record's default cut.
    pub(crate) fn local_position(
        &self,
        measure: usize,
        at: Option<&str>,
        fallback: Cut,
    ) -> Option<WrittenPosition> {
        self.local_cut(
            measure,
            at.map_or(fallback, |at| at.parse().expect("checked cut")),
        )
    }

    pub(crate) fn cut_in_measure(&self, measure: usize, at: Option<&str>) -> crate::RouteCut {
        self.local_position(measure, at, Cut::Offset(Rational::ZERO))
            .expect("validated local cut")
            .into()
    }

    /// Resolve a measure-local cut in that measure’s closed interval.
    pub fn local_cut(&self, measure: usize, cut: Cut) -> Option<WrittenPosition> {
        let length = self.measures.get(measure)?.length;
        let offset = match cut {
            Cut::Offset(offset) if offset >= Rational::ZERO && offset <= length => offset,
            Cut::End => length,
            _ => return None,
        };
        Some(WrittenPosition::at(measure, offset))
    }

    pub(crate) fn note_point(&self, anchor: &str) -> Option<WrittenPosition> {
        if let Some(name) = anchor.strip_suffix("@end") {
            self.written_end(name)
        } else {
            self.written_position(anchor)
        }
    }

    pub(crate) fn remember_name(&mut self, id: Option<&str>, record: WrittenRecord) {
        if let Some(id) = id {
            self.written.insert(id.to_owned(), record);
        }
    }

    pub(crate) fn has_before_grace(&self, at: WrittenPosition, scope: Option<&str>) -> bool {
        let scope = self.scope_rank(scope);
        self.measures[at.measure]
            .voices
            .iter()
            .flat_map(|voice| &voice.items)
            .filter(|item| {
                item.onset == at.offset && matches!(item.grace, Some(GraceAttachment::Before(_)))
            })
            .flat_map(|item| &item.heads)
            .any(|head| self.scope_covers(scope, head.position))
    }

    pub(crate) fn scope_covers(
        &self,
        scope: (Option<usize>, u8, usize),
        at: WrittenPosition,
    ) -> bool {
        let (part, level, ordinal) = scope;
        part.is_none()
            || at.part == part
                && match level {
                    0 => true,
                    1 => at.staff == Some(ordinal),
                    _ => at.voice == Some(ordinal),
                }
    }
}

/// Reports the errors of the measures and of the voices in them.
pub(crate) fn build(music: &mut crate::schema::Music, ctx: &mut Context<'_>) {
    measure::build(&music.parts, &mut music.measures, ctx);
    let owners = music.parts.iter().enumerate().flat_map(|(part, row)| {
        row.voices
            .iter()
            .filter_map(move |voice| Some((part, voice.id.as_deref()?, voice)))
    });
    let owners = owners
        .map(|(part, name, voice)| {
            let owner = VoiceOwner {
                part,
                staff: ctx.index.rank(&voice.staff),
                voice: ctx.index.rank(name),
            };
            (name, owner)
        })
        .collect();
    let tremolos = music
        .spans
        .iter()
        .flat_map(|spans| spans.tremolo.iter().flatten());
    let halved = tremolos
        .filter_map(|row| Some([row.from.as_str(), row.to.as_deref()?]))
        .flatten()
        .collect();
    rhythm::build(&mut music.measures, &owners, &halved, ctx);
}
