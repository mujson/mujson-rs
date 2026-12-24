use super::{time, WrittenPosition, WrittenRecord};
use crate::codes::*;
use crate::decode::Context;
use crate::input::child;
use crate::scalar::{Meter, Rational};
use crate::schema::Measure;
use crate::{message, Fault};
use std::sync::Arc;

use super::VoiceIndex;

/// One nominal cycle of the beat grid. Clip the cycle to the written length
/// starting at `phase`, repeating the cycle for long measures.
#[derive(Debug)]
pub struct BeatGrid {
    pub unit: Rational,
    pub groups: Arc<[u16]>,
    pub phase: Rational,
}

#[derive(Debug)]
pub struct MeasureIndex {
    pub name: Option<String>,
    pub meter: Arc<Meter>,
    pub start: Rational,
    pub length: Rational,
    pub number: i64,
    pub grid: Option<BeatGrid>,
    pub voices: Vec<VoiceIndex>,
}

impl MeasureIndex {
    pub fn voice(&self, name: &str) -> Option<&VoiceIndex> {
        self.voices.iter().find(|voice| voice.name == name)
    }
}

/// The numbering state immediately before the next written measure.
///
/// Implements the `measure_number` rule for programs that build measures one by
/// one: start from [`MeasureNumbering::default`] (the first counted measure is
/// 1) and call [`MeasureNumbering::advance`] for each measure in order.
pub struct MeasureNumbering {
    next: i64,
}

impl Default for MeasureNumbering {
    fn default() -> Self {
        Self { next: 1 }
    }
}

impl MeasureNumbering {
    /// The number the measure would get, with `numbered` (when given) in place
    /// of the measure's own `numbered` field. Does not advance the state.
    pub fn predicted(&self, measure: &Measure, numbered: Option<bool>) -> i64 {
        let (_, number) = self.resolve(
            numbered.or(measure.numbered),
            measure.align == Some(crate::schema::MeasureAlignment::Right),
            measure.number_from,
        );
        number
    }

    /// The measure's number; moves the state past the measure.
    pub fn advance(&mut self, measure: &crate::schema::Measure) -> i64 {
        self.advance_fields(
            measure.numbered,
            measure.align == Some(crate::schema::MeasureAlignment::Right),
            measure.number_from,
        )
    }

    fn advance_fields(&mut self, numbered: Option<bool>, right: bool, restart: Option<i32>) -> i64 {
        let (next, number) = self.resolve(numbered, right, restart);
        self.next = next;
        number
    }

    fn resolve(&self, numbered: Option<bool>, right: bool, restart: Option<i32>) -> (i64, i64) {
        if let Some(restart) = restart.map(i64::from) {
            (restart + 1, restart)
        } else {
            let numbered = numbered.unwrap_or_else(|| default_count(right));
            (
                self.next + i64::from(numbered),
                self.next - i64::from(!numbered),
            )
        }
    }
}

/// The numbers of a measure that its fields give.
struct Extent {
    meter: Arc<Meter>,
    length: Rational,
    grid: Option<BeatGrid>,
}

/// Lays out the measures and reports their errors. A measure whose length is not known gets one
/// that nothing may rely on, and is in `ctx.unsound_measures`.
pub(crate) fn build(rows: &mut [Measure], ctx: &mut Context<'_>) {
    let mut meter = None;
    let mut previous_groups: Arc<[u16]> = Arc::from([]);
    let mut start = Rational::ZERO;
    let mut numbering = MeasureNumbering::default();
    for (ordinal, row) in rows.iter_mut().enumerate() {
        let path = child("/music/measures", ordinal);
        if let Some(value) = row.time.as_deref() {
            let parsed = Arc::new(Meter::parse(value).expect("checked meter"));
            previous_groups = default_groups(&parsed);
            meter = Some(parsed);
        }
        let known = !ctx.unsound_measures.contains(&ordinal);
        let extent = known.then(|| extent(row, meter.as_ref(), &previous_groups, &path, ctx));
        let extent = extent.flatten().unwrap_or_else(|| {
            ctx.unsound_measures.insert(ordinal);
            let meter = Meter::parse("4/4").expect("a meter");
            Extent {
                length: meter.nominal_length().expect("a counted meter"),
                meter: Arc::new(meter),
                grid: None,
            }
        });
        // One report is enough for the measures without a time signature at the start.
        if meter.is_none() {
            ctx.unsound_measures.insert(ordinal + 1);
        }
        let number = numbering.advance(row);
        ctx.index.measures.push(MeasureIndex {
            name: row.id.clone(),
            meter: extent.meter,
            start,
            length: extent.length,
            number,
            grid: extent.grid,
            voices: Vec::new(),
        });
        ctx.index.remember_name(
            row.id.as_deref(),
            WrittenRecord {
                start: WrittenPosition::at(ordinal, Rational::ZERO),
                end: Some(WrittenPosition::at(ordinal, extent.length)),
                row: (0, ordinal),
            },
        );
        match time(start.checked_add(extent.length), "") {
            Ok(end) => start = end,
            Err(error) => {
                ctx.report_written(error);
                break;
            }
        }
    }
    ctx.measure = None;
}

/// None, after a report, when the length is not known.
fn extent(
    row: &Measure,
    meter: Option<&Arc<Meter>>,
    previous_groups: &Arc<[u16]>,
    path: &str,
    ctx: &mut Context<'_>,
) -> Option<Extent> {
    let missing = |code, message| Fault::new(code, path, message);
    let Some(meter) = meter.cloned() else {
        ctx.report_written(missing(
            INVALID_TIME_SIGNATURE,
            "\"time\" is missing. The first measure needs a time signature, such as \"4/4\".",
        ));
        return None;
    };
    let nominal = meter.nominal_length();
    let written = row.length.as_deref();
    let written = written.map(|value| value.parse().expect("checked duration"));
    let Some(length) = written.or(nominal) else {
        ctx.report_written(missing(
            INVALID_DURATION,
            "\"length\" is missing. A measure without a meter (\"senza_misura\") needs its length in \
             quarter notes.",
        ));
        return None;
    };
    if row.align.is_some() && nominal.is_none_or(|nominal| length >= nominal) {
        let of_meter = nominal.map_or_else(
            || "has no meter".into(),
            |nominal| format!("of {meter} has {nominal}"),
        );
        let message = format!(
            "This measure is {} long, and a full one {of_meter}. Only a measure shorter than a full \
             one has \"align\".",
            message::quarters(length),
        );
        ctx.report_written(Fault::new(INVALID_DURATION, child(path, "align"), message));
    }
    let Some((nominal, finest)) = nominal.zip(meter.finest_unit()) else {
        if row.grouping.is_some() {
            ctx.report_written(Fault::new(
                INVALID_METER_GROUPING,
                child(path, "grouping"),
                "A measure without a meter (\"senza_misura\") has no beats to group.",
            ));
        }
        return Some(Extent {
            meter,
            length,
            grid: None,
        });
    };
    let unit = Rational::new(4, finest.into()).expect("validated denominator");
    let groups = match &row.grouping {
        Some(groups) => {
            let total = groups.iter().map(|&group| i64::from(group)).sum::<i64>();
            let units = nominal.checked_div(unit).ok().and_then(Rational::whole);
            if groups.contains(&0) || units != Some(total) {
                let sum = groups.iter().map(u16::to_string).collect::<Vec<_>>();
                let message = format!(
                    "The beat groups {} make {total}. They must fill the time signature {meter}, \
                     which has {} units of 1/{finest}, and none may be 0.",
                    sum.join("+"),
                    units.unwrap_or_default(),
                );
                ctx.report_written(Fault::new(
                    INVALID_METER_GROUPING,
                    child(path, "grouping"),
                    message,
                ));
            }
            Arc::from(groups.as_slice())
        }
        None => previous_groups.clone(),
    };
    let right = row.align == Some(crate::schema::MeasureAlignment::Right);
    let phase = if right {
        match time(nominal.checked_sub(length), path) {
            Ok(phase) => phase,
            Err(error) => {
                ctx.report_written(error);
                return None;
            }
        }
    } else {
        Rational::ZERO
    };
    Some(Extent {
        meter,
        length,
        grid: Some(BeatGrid {
            unit,
            groups,
            phase,
        }),
    })
}

pub(crate) fn default_groups(meter: &Meter) -> Arc<[u16]> {
    let Some(finest) = meter.finest_unit() else {
        return Arc::from([]);
    };
    let mut groups = Vec::new();
    for term in &meter.terms {
        let multiplier = finest / term.denominator;
        if let [count] = term.numerators.as_slice() {
            let count = *count;
            let unit = term.denominator;
            if count % 3 == 0 && (count > 3 || unit >= 8) {
                groups.extend(std::iter::repeat_n(3 * multiplier, usize::from(count / 3)));
            } else if unit <= 4 || count == 1 {
                groups.extend(std::iter::repeat_n(multiplier, usize::from(count)));
            } else {
                groups.extend(std::iter::repeat_n(2 * multiplier, usize::from(count / 2)));
                if count % 2 != 0 {
                    *groups.last_mut().expect("odd count greater than one") = 3 * multiplier;
                }
            }
        } else {
            groups.extend(term.numerators.iter().map(|&group| group * multiplier));
        }
    }
    groups.into()
}

pub(crate) fn default_count(right_aligned_pickup: bool) -> bool {
    !right_aligned_pickup
}
