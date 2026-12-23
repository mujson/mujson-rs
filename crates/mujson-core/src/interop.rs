//! Support for importers, which `mujson-import` uses. It may change between versions; the
//! main API of the crate exposes the written records, routes and derivation rules.
use crate::{
    derivations::{
        direction_stack_groups as direction_groups, ornament_stack_groups as ornament_groups,
        pitch, Inputs,
    },
    GraceAttachment, Meter, Rational, Score,
};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::semantic::spans::{doubles as doubled_spans, DoubledSpan};

pub use crate::routes::{
    authored_pass_reading, authored_reading, authored_short_measure_pairs, BoundaryCause,
    SectionBoundary,
};

/// The code of the diagnostic [`authored_pass_reading`] returns when several
/// jump selectors take the same arrival. Only importers pass selectors, so a
/// score file cannot produce it; it is not a code of the format.
pub const COMPETING_JUMPS: &str = "COMPETING_JUMPS";

/// Sparse mapping back to an importer-built document before canonicalization.
#[derive(Default)]
pub struct SourcePaths {
    pub(crate) records: crate::input::OriginalPaths,
    pub(crate) fields: crate::input::OriginalPaths,
}

impl SourcePaths {
    pub fn original(&self, pointer: &str) -> String {
        self.records.resolve_with_fields(&self.fields, pointer)
    }
}

/// Check the written records while retaining their canonical-to-input paths.
pub fn check_with_source_paths(
    document: crate::Document,
) -> Result<(crate::Read, SourcePaths), crate::Refusal> {
    crate::authored::check_with_paths(document, crate::MAX_DOCUMENT_BYTES)
}

pub fn section_boundaries(score: &Score) -> BTreeSet<SectionBoundary> {
    score.section_boundaries()
}

pub fn short_measure_pairs(score: &Score) -> BTreeSet<(usize, usize)> {
    score.short_measure_pairs()
}

#[derive(Clone, Copy)]
pub struct MeasureTiming<'a> {
    pub meter: &'a Meter,
    pub length: Rational,
}

pub fn measure_timings(score: &Score) -> Vec<MeasureTiming<'_>> {
    score
        .index
        .measures
        .iter()
        .map(|bar| MeasureTiming {
            meter: &bar.meter,
            length: bar.length,
        })
        .collect()
}

/// A lyric line of a score with a derived strophic repeat.
pub struct StrophicLine<'a> {
    pub record: &'a crate::schema::LyricLine,
    /// The position of the line in the list of its part, from 1.
    pub position: usize,
    /// The pointer of the line in the canonical document.
    pub pointer: String,
    /// Lines with equal numbers are of one language group.
    pub group: usize,
    /// Whether the line is a verse, one of the lines that make the repeat.
    pub verse: bool,
    /// The measures in which a syllable of the line begins.
    pub measures: BTreeSet<usize>,
}

/// The repeat that rule `strophic_repeat` derives, with the lyric lines it read.
pub struct StrophicRepeat<'a> {
    /// The first and the last measure.
    pub measures: [usize; 2],
    pub rounds: u32,
    pub lines: Vec<StrophicLine<'a>>,
}

pub fn strophic_repeat(score: &Score) -> Option<StrophicRepeat<'_>> {
    let repeat = &score.routes.repeats[score.routes.strophic?];
    let lines = crate::routes::sung_lines(&score.document, &score.index).into_iter();
    Some(StrophicRepeat {
        measures: [repeat.first, repeat.last],
        rounds: repeat.rounds,
        lines: lines
            .map(|line| StrophicLine {
                record: line.record,
                position: line.position,
                verse: line.role == crate::routes::LineRole::Verse,
                pointer: line.path,
                group: line.group,
                measures: line.worded,
            })
            .collect(),
    })
}

pub fn voice_end(score: &Score, bar: usize, voice: &str) -> Option<Rational> {
    Some(score.index.measures.get(bar)?.voice(voice)?.end)
}

#[derive(Default)]
pub struct AttachedHeads<'a> {
    pub main: Vec<&'a str>,
    pub before: Vec<Vec<&'a str>>,
    pub after: Vec<Vec<&'a str>>,
}

pub fn voice_heads<'a>(
    score: &'a Score,
    bar: usize,
    voice: &str,
) -> Option<Vec<AttachedHeads<'a>>> {
    let voice = score.index.measures.get(bar)?.voice(voice)?;
    let mut slots = BTreeMap::new();
    let mut units = Vec::new();
    for (index, item) in voice
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.heads.is_empty())
    {
        let heads = item
            .heads
            .iter()
            .map(|head| head.pointer.as_str())
            .collect();
        match item.grace {
            Some(GraceAttachment::Before(host)) => {
                let slot: &mut AttachedHeads<'_> = units.get_mut(slots[&host])?;
                slot.before.push(heads);
            }
            Some(GraceAttachment::After(host)) => {
                let slot: &mut AttachedHeads<'_> = units.get_mut(slots[&host])?;
                slot.after.push(heads);
            }
            None => {
                slots.insert(index, units.len());
                units.push(AttachedHeads {
                    main: heads,
                    ..Default::default()
                });
            }
        }
    }
    Some(units)
}

/// Accidental necessity at each canonical head pointer, excluding courtesy pins.
pub fn accidental_requirements(score: &Score) -> BTreeMap<&str, bool> {
    pitch::accidental_requirements(&Inputs::new(score))
        .into_iter()
        .map(|(pointer, _, required)| (pointer, required))
        .collect()
}

pub struct DirectionStack {
    pub below: bool,
    /// Names, when available, in default stacking order.
    pub members: Vec<Option<String>>,
}

pub fn direction_stack_groups(score: &Score) -> Vec<DirectionStack> {
    direction_groups(&Inputs::new(score))
}

/// The default stack contains ornaments identified by head name and mark kind.
/// A non-ornament or anonymous head still occupies a slot.
pub type OrnamentStack = Vec<Option<(String, String)>>;

pub fn ornament_stack_groups(score: &Score) -> Vec<OrnamentStack> {
    ornament_groups(&Inputs::new(score))
}

/// For a permutation of zero-based member indices, return the member and
/// one-based pin pairs needed to realize the requested order.
pub fn stacking_pins(order: &[usize]) -> impl Iterator<Item = (usize, u32)> + '_ {
    crate::derivations::presentation::stacking_pins(order)
}
