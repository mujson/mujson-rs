use super::{time, WrittenPosition, WrittenRecord};
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::scalar::{Meter, Rational};
use crate::schema::Measure;
use crate::Diagnostic;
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

pub(crate) fn build(rows: &mut [Measure], ctx: &mut Context<'_>) -> Result<()> {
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
        let meter = meter.clone().ok_or_else(|| {
            Diagnostic::error(
                INVALID_TIME_SIGNATURE,
                &path,
                "The first measure requires time",
            )
        })?;
        let nominal = meter.nominal_length();
        let length = row
            .length
            .as_deref()
            .map(|value| value.parse().expect("checked duration"))
            .or(nominal)
            .ok_or_else(|| {
                Diagnostic::error(INVALID_DURATION, &path, "Free measure requires length")
            })?;
        let short = nominal.is_some_and(|nominal| length < nominal);
        if row.align.is_some() && !short {
            return Err(Diagnostic::error(
                INVALID_DURATION,
                &child(&path, "align"),
                "Only a short measure is aligned right",
            ));
        }
        let right = row.align == Some(crate::schema::MeasureAlignment::Right);
        if nominal.is_none() && row.grouping.is_some() {
            return Err(Diagnostic::error(
                INVALID_METER_GROUPING,
                &child(&path, "grouping"),
                "A beat grouping needs a meter",
            ));
        }
        let grid = match nominal.zip(meter.finest_unit()) {
            Some((nominal, finest)) => {
                let unit = Rational::new(4, finest.into()).expect("validated denominator");
                let groups = if let Some(groups) = &row.grouping {
                    let total = groups.iter().map(|&group| i64::from(group)).sum::<i64>();
                    if groups.contains(&0)
                        || time(unit.checked_mul(Rational::new(total, 1).unwrap()), &path)?
                            != nominal
                    {
                        return Err(Diagnostic::error(
                            INVALID_METER_GROUPING,
                            &child(&path, "grouping"),
                            "Grouping must partition the nominal meter in the finest beat unit",
                        ));
                    }
                    Arc::from(groups.as_slice())
                } else {
                    previous_groups.clone()
                };
                let phase = if right {
                    time(nominal.checked_sub(length), &path)?
                } else {
                    Rational::ZERO
                };
                Some(BeatGrid {
                    unit,
                    groups,
                    phase,
                })
            }
            None => None,
        };
        let number = numbering.advance(row);
        ctx.index.measures.push(MeasureIndex {
            name: row.id.clone(),
            meter,
            start,
            length,
            number,
            grid,
            voices: Vec::new(),
        });
        ctx.index.remember_name(
            row.id.as_deref(),
            WrittenRecord {
                start: WrittenPosition::at(ordinal, Rational::ZERO),
                end: Some(WrittenPosition::at(ordinal, length)),
                row: (0, ordinal),
            },
        );
        start = time(start.checked_add(length), "")?;
    }
    ctx.measure = None;
    Ok(())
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
