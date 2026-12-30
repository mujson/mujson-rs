//! Support for importers, made for `mujson-import`.
//!
//! This module is not part of the public interface of the crate: it is hidden in the
//! documentation, and it may change in any version, also in one that is otherwise compatible.
use crate::{
    derivations::{
        direction_stack_groups as direction_groups, ornament_stack_groups as ornament_groups,
        pitch, Inputs,
    },
    harmony::ChordSymbol,
    GraceAttachment, Meter, Rational, Score,
};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::semantic::spans::{doubled_spans, DoubledSpan};

pub use crate::appearance::{mark_from_glyph, PrintedMark};
pub use crate::derivations::{default_page_text_area, lowest_line, ornament_pattern_rank};
pub use crate::drop_derived::drop_lost_names;
pub use crate::finding::MADE;
pub use crate::index::MeasureNumbering;
pub use crate::printed_text::{
    is_private_use, jump_label, printed_glyph_at, span_label, SpanLabel,
};
pub use crate::routes::{
    authored_pass_reading, authored_reading, authored_short_measure_pairs,
    default_repeat_print_start, BoundaryCause, RoutedTieGap, SectionBoundary,
};
pub use crate::scalar::is_pitch_step;

/// Default ink of a pitched head at its written value.
pub fn notehead_filled(value: crate::schema::WrittenValue) -> bool {
    crate::derivations::basic::filled(value)
}

/// Glyph given by the written value and the other properties of a pitched head.
pub fn notehead_glyph(
    value: crate::schema::WrittenValue,
    shape: crate::schema::NoteheadShape,
    filled: bool,
) -> Option<&'static str> {
    crate::appearance::notehead_glyph(value, shape, filled)
}

/// The code of the diagnostic [`authored_pass_reading`] returns when several
/// jump selectors take the same arrival. Only importers pass selectors, so a
/// score file cannot produce it; it is not a code of the format.
pub const COMPETING_JUMPS: &str = "COMPETING_JUMPS";

/// Sparse mapping back to an importer-built document before canonicalization.
#[derive(Default)]
pub struct SourcePaths {
    pub(crate) records: crate::path::OriginalPaths,
    pub(crate) fields: crate::path::OriginalPaths,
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

/// First realized sounding ties whose release and continuation times differ.
pub fn tie_gaps(score: &Score) -> impl Iterator<Item = RoutedTieGap<'_>> {
    let name = |id| {
        let head = crate::semantic::Head::indexed(&score.index, id);
        score
            .document
            .head_at(&head.head.pointer)
            .and_then(|row| row.id)
            .expect("checked tie names its heads")
    };
    score.routes.tie_gaps.iter().map(move |gap| RoutedTieGap {
        from: name(gap.from),
        to: name(gap.to),
        release: gap.release,
        continuation: gap.continuation,
    })
}

/// Lower a written inversion to its spelled bass. An explicit bass takes precedence.
pub fn harmony_with_inversion(value: &str, inversion: usize) -> Option<String> {
    let ChordSymbol::Chord(mut chord) = ChordSymbol::parse(value)? else {
        return None;
    };
    chord.invert(inversion)?;
    Some(ChordSymbol::Chord(chord).to_string())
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
