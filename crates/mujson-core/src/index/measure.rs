use super::{time, WrittenPosition, WrittenRecord};
use crate::codes::*;
use crate::decode::Context;
use crate::input::child;
use crate::scalar::{Meter, MeterTerm, Rational};
use crate::schema::{Measure, Part};
use crate::{message, Fault};
use std::collections::BTreeMap;
use std::sync::Arc;

use super::VoiceIndex;

/// The time signature of a staff that is not the one of the measure.
#[derive(Debug)]
pub(crate) struct StaffMeter {
    meter: Arc<Meter>,
    /// The length of the measure under `time` divided by that under this signature: what a note
    /// value on this staff is multiplied by (core, Section 7.1).
    scale: Rational,
}

#[derive(Debug)]
pub struct MeasureIndex {
    pub name: Option<String>,
    /// The time signature of the measure, which its length and all positions count in.
    pub meter: Arc<Meter>,
    /// The staves with another time signature, by rank.
    pub(crate) staff_meters: BTreeMap<usize, StaffMeter>,
    pub start: Rational,
    pub length: Rational,
    pub number: i64,
    /// Where the measure begins in a full one: not 0 for a short measure aligned `right`.
    pub phase: Rational,
    pub voices: Vec<VoiceIndex>,
}

impl MeasureIndex {
    /// The time signature of a staff, by its rank (rule `meter_in_force`).
    pub fn meter_on(&self, staff: usize) -> &Meter {
        let own = self.staff_meters.get(&staff);
        own.map_or(&self.meter, |own| &own.meter)
    }

    /// What the note values of a staff are multiplied by.
    pub fn scale_on(&self, staff: usize) -> Rational {
        let own = self.staff_meters.get(&staff);
        own.map_or(Rational::ONE, |own| own.scale)
    }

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
    phase: Rational,
}

/// The staves with a time signature that is not the one of the measure.
type OwnMeters = BTreeMap<usize, Arc<Meter>>;

/// Lays out the measures and reports their errors. A measure whose length is not known gets one
/// that nothing may rely on, and is in `ctx.unsound_measures`.
pub(crate) fn build(parts: &[Part], rows: &mut [Measure], ctx: &mut Context<'_>) {
    let mut meter = None;
    let mut own = OwnMeters::new();
    let mut start = Rational::ZERO;
    let mut numbering = MeasureNumbering::default();
    for (ordinal, row) in rows.iter_mut().enumerate() {
        let path = child("/music/measures", ordinal);
        if let Some(value) = row.time.as_deref() {
            let parsed = Arc::new(Meter::parse(value).expect("checked meter"));
            meter = Some(parsed);
            own.clear();
        }
        staff_rows(parts, row, meter.as_deref(), &mut own, &path, ctx);
        let known = !ctx.unsound_measures.contains(&ordinal);
        let extent = known.then(|| extent(row, meter.as_ref(), &path, ctx));
        let extent = extent.flatten().unwrap_or_else(|| {
            ctx.unsound_measures.insert(ordinal);
            let meter = Meter::parse("4/4").expect("a meter");
            Extent {
                length: meter.nominal_length().expect("a counted meter"),
                meter: Arc::new(meter),
                phase: Rational::ZERO,
            }
        });
        // One report is enough for the measures without a time signature at the start.
        if meter.is_none() {
            ctx.unsound_measures.insert(ordinal + 1);
        }
        let number = numbering.advance(row);
        ctx.index.measures.push(MeasureIndex {
            name: row.id.clone(),
            staff_meters: staff_meters(&own, &extent),
            meter: extent.meter,
            start,
            length: extent.length,
            number,
            phase: extent.phase,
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

/// Lets the rows of `context.time` take effect: those of parts, then those of staves.
fn staff_rows(
    parts: &[Part],
    row: &Measure,
    meter: Option<&Meter>,
    own: &mut OwnMeters,
    path: &str,
    ctx: &mut Context<'_>,
) {
    let rows = row.context.iter().flat_map(|row| row.time.iter().flatten());
    let mut rows: Vec<_> = rows.enumerate().collect();
    rows.sort_by_key(|(_, row)| ctx.index.scope_rank(Some(&row.scope)));
    for (i, row) in rows {
        let written = Arc::new(Meter::parse(&row.time).expect("checked meter"));
        let free = |meter: &Meter| meter.nominal_length().is_none();
        if free(&written) || meter.is_some_and(free) {
            ctx.report_written(Fault::new(
                INVALID_TIME_SIGNATURE,
                child(&child(&child(path, "context"), "time"), i),
                "\"senza_misura\" is for all staves. A part or staff has no time signature of its own \
                 beside it.",
            ));
            continue;
        }
        for part in parts {
            let whole = part.id.as_deref() == Some(&row.scope);
            let hosts = part.staves.iter().filter_map(|staff| staff.id.as_deref());
            let hosts: Vec<_> = hosts.filter(|&id| whole || id == row.scope).collect();
            let ossias = part.ossia.iter().flatten().flat_map(|ossia| &ossia.staves);
            let ossias = ossias.filter(|staff| hosts.contains(&staff.host.as_str()));
            let ossias = ossias.filter_map(|staff| staff.id.as_deref());
            for staff in hosts.iter().copied().chain(ossias) {
                let staff = ctx.index.rank(staff);
                if meter == Some(&*written) {
                    own.remove(&staff);
                } else {
                    own.insert(staff, written.clone());
                }
            }
        }
    }
}

fn staff_meters(own: &OwnMeters, measure: &Extent) -> BTreeMap<usize, StaffMeter> {
    let staff = |(&staff, meter): (&usize, &Arc<Meter>)| {
        let length = measure.meter.nominal_length()?;
        let scale = length.checked_div(meter.nominal_length()?).ok()?;
        let meter = meter.clone();
        Some((staff, StaffMeter { meter, scale }))
    };
    own.iter().filter_map(staff).collect()
}

/// None, after a report, when the length is not known.
fn extent(
    row: &Measure,
    meter: Option<&Arc<Meter>>,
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
    let right = row.align == Some(crate::schema::MeasureAlignment::Right);
    let phase = match nominal.filter(|_| right) {
        Some(nominal) => match time(nominal.checked_sub(length), path) {
            Ok(phase) => phase,
            Err(error) => {
                ctx.report_written(error);
                return None;
            }
        },
        None => Rational::ZERO,
    };
    Some(Extent {
        meter,
        length,
        phase,
    })
}

/// The beat groups of a time signature without a written `grouping` (rule `beat_grouping`): each
/// term divided into groups of its own unit.
pub(crate) fn default_groups(meter: &Meter) -> Meter {
    let groups = |term: &MeterTerm| {
        let unit = term.denominator;
        let numerators = match term.numerators[..] {
            [count] if unit > 2 && count % 3 == 0 => {
                vec![3; usize::from(count / 3)]
            }
            [count] if unit <= 2 || count == 1 => vec![1; usize::from(count)],
            [count] => {
                let mut groups = vec![2; usize::from(count / 2)];
                *groups.last_mut().expect("a count greater than one") += count % 2;
                groups
            }
            _ => term.numerators.clone(),
        };
        MeterTerm {
            numerators,
            denominator: unit,
        }
    };
    Meter {
        terms: meter.terms.iter().map(groups).collect(),
    }
}

pub(crate) fn default_count(right_aligned_pickup: bool) -> bool {
    !right_aligned_pickup
}
