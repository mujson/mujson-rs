//! The beat groups of the staves (presentation, Section 7).
use super::*;
use crate::index::default_groups;
use crate::{time_signatures, MeasureIndex, Meter};
use std::sync::Arc;

/// The group origin and, for denominators up to four, the quarter grid on this staff.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) start: Rational,
    pub(super) quarter: Option<Rational>,
}

impl Group {
    /// The quarter boundary at or before this onset, or the group start in smaller units.
    pub(super) fn origin(self, onset: Rational) -> Option<Rational> {
        let Some(quarter) = self.quarter else {
            return Some(self.start);
        };
        let count = onset
            .checked_sub(self.start)
            .and_then(|offset| offset.checked_div(quarter))
            .ok()?
            .floor();
        let phase = quarter.checked_mul(Rational::new(count, 1).ok()?).ok()?;
        self.start.checked_add(phase).ok()
    }
}

/// The groups in force on each staff: how long each is, in quarter notes of the measure.
type Groups = Arc<BTreeMap<usize, Vec<GroupLength>>>;

#[derive(Clone)]
struct GroupLength {
    length: Rational,
    quarter: Option<Rational>,
}

/// The groups in force in each measure.
pub(super) struct BeatGroups(Vec<Groups>);

impl BeatGroups {
    pub(super) fn new(input: &Inputs<'_>) -> Self {
        // The staves with a name. A member staff of an ossia has the time signature of its host.
        let staves: Vec<_> = (input.document.music.parts.iter())
            .flat_map(|part| {
                let ossias = part.ossia.iter().flatten().flat_map(|ossia| &ossia.staves);
                let ossias = ossias.map(|staff| (staff.id.as_deref(), Some(&*staff.host)));
                let staves = part.staves.iter().map(|staff| staff.id.as_deref());
                staves.map(|staff| (staff, staff)).chain(ossias)
            })
            .filter_map(|(staff, host)| staff.zip(host))
            .collect();
        let mut held = Groups::default();
        let measures = input.document.music.measures.iter().enumerate();
        let groups = measures.map(|(m, measure)| {
            for &(staff, host) in &staves {
                let scopes = time_signatures::wider(input.document, input.index(), Some(host));
                let Some(signature) = time_signatures::written(measure, scopes) else {
                    continue;
                };
                let rows = signature.rows(input, measure.id.as_deref()).into_iter();
                let written = rows.filter_map(|(_, row)| row.grouping.as_deref()).next();
                let bar = &input.index().measures()[m];
                let rank = input.index().rank(staff);
                let groups = written.map_or_else(
                    || default_groups(bar.meter_on(rank)),
                    |groups| Meter::parse(groups).expect("checked beat groups"),
                );
                let scale = bar.scale_on(rank);
                let lengths = groups.beat_groups().map(|(duration, quarter_grid)| {
                    duration.checked_mul(scale).map(|length| GroupLength {
                        length,
                        quarter: quarter_grid.then_some(scale),
                    })
                });
                let lengths = lengths.collect::<Result<_, _>>().unwrap_or_default();
                Arc::make_mut(&mut held).insert(rank, lengths);
            }
            held.clone()
        });
        Self(groups.collect())
    }

    /// The group at a measure offset. A long measure repeats the groups.
    pub(super) fn start(
        &self,
        m: usize,
        bar: &MeasureIndex,
        staff: usize,
        offset: Rational,
    ) -> Option<Group> {
        let full = bar.meter.nominal_length()?;
        let aligned = offset.checked_add(bar.phase).ok()?;
        let cycles = aligned.checked_div(full).ok()?.floor();
        let mut at = full.checked_mul(Rational::new(cycles, 1).ok()?).ok()?;
        for &GroupLength { length, quarter } in self.0[m].get(&staff)? {
            let next = at.checked_add(length).ok()?;
            if aligned < next {
                return Some(Group {
                    start: at.checked_sub(bar.phase).ok()?,
                    quarter,
                });
            }
            at = next;
        }
        None
    }
}
