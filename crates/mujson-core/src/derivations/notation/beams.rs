use super::*;
use crate::codes::*;
use crate::scalar::{beam_levels, written_duration};
use crate::MeasureIndex;
use std::ops::Bound::{Excluded, Included};

use super::beat_groups::{BeatGroups, Group};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Component {
    pub(super) start: Rational,
    pub(super) end: Rational,
    pub(super) members: usize,
    owner: usize,
}

#[derive(Debug, Default)]
pub(super) struct Beams {
    pub(super) components: BTreeMap<String, Component>,
    pub(super) extremes: BTreeMap<String, (i16, i16)>,
    cross: BTreeMap<String, (String, usize)>,
    predicted: Vec<(String, u32)>,
    hooks: Vec<(String, u32, HookSide)>,
    hook_slots: BTreeMap<(String, u32), (bool, bool)>,
    next_component: usize,
    pub(super) diagnostic: Option<crate::Fault>,
}

struct Unit<'a> {
    item: &'a ItemIndex,
    voice: &'a VoiceIndex,
    bar: &'a MeasureIndex,
    absolute_onset: Rational,
    heads: Vec<&'a HeadIndex>,
    staff: usize,
    levels: u32,
    rest: bool,
    written: Rational,
    range: Heights,
    /// The written `depth`.
    explicit: Option<u32>,
    default: u32,
    /// Whether `depth` can be written here.
    joinable: bool,
    shared: bool,
    /// The beat group on the home staff of the voice.
    group: Option<Group>,
}

impl<'a> Unit<'a> {
    fn new(
        input: &Inputs<'a>,
        item: &'a ItemIndex,
        voice: &'a VoiceIndex,
        staff: usize,
        heads: Vec<&'a HeadIndex>,
        shared: &BTreeMap<String, Stem>,
        groups: &BeatGroups,
    ) -> Self {
        let row = input.rhythm(item);
        let kind = row
            .written_type()
            .filter(|&kind| kind != WrittenValue::Measure);
        let dots = row.dots();
        let range = heights(
            heads
                .iter()
                .filter(|_| input.tablatures().own(staff).is_none())
                .filter_map(|head| input.pitches().heads[head.pointer.as_str()].height),
        );
        let explicit = heads.iter().find_map(|head| {
            input
                .addressed_style::<BeamStyle>(&head.pointer)
                .and_then(|row| row.depth)
        });
        let has_shared = heads
            .iter()
            .any(|head| shared.contains_key(head.pointer.as_str()));
        let measure = heads[0].position.measure;
        let bar = &input.index().measures()[measure];
        let levels = kind.map_or(0, beam_levels);
        let rest = heads[0].kind == RecordKind::Rest;
        Self {
            voice,
            bar,
            absolute_onset: bar
                .start
                .checked_add(item.onset)
                .expect("checked absolute onset"),
            rest,
            item,
            heads,
            staff,
            range,
            explicit,
            default: 0,
            joinable: kind.is_some() && (levels > 0 || rest || item.grace.is_some()),
            levels,
            written: kind.map_or(item.duration, |kind| written_duration(kind, dots)),
            shared: has_shared,
            group: groups.start(measure, bar, voice.staff, item.onset),
        }
    }

    /// The carrier of this staff portion: its lowest head (presentation, Section 3.2).
    fn key(&self) -> &'a str {
        portion_carrier(&self.heads).pointer.as_str()
    }

    /// The effective number of levels that join this portion to the one before.
    fn join(&self) -> u32 {
        self.explicit.unwrap_or(self.default)
    }
}

fn interior_cuts(
    input: &Inputs<'_>,
    measure: usize,
    staff: usize,
    part: Option<&str>,
) -> BTreeSet<Rational> {
    let written = &input.document.music.measures[measure];
    let length = input.index().measures()[measure].length;
    written
        .barlines
        .iter()
        .flatten()
        .filter_map(|row| {
            let scope = row.scope.as_deref();
            if scope.is_some() && scope != input.staff(staff) && scope != part {
                return None;
            }
            let offset: Rational = row.at.as_deref()?.parse().ok()?;
            (offset > Rational::ZERO && offset < length).then_some(offset)
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Lane {
    Staff,
    CrossStaff,
    Grace,
}

/// The staff span of a proposed or effective beam.
struct Span {
    upper: usize,
    lower: usize,
    single_staff_only: bool,
}

impl Span {
    fn of_run<'a, 'b: 'a>(mut units: impl Iterator<Item = &'a Unit<'b>>) -> Self {
        let first = units.next().expect("a beam has members");
        let mut span = Self {
            upper: first.staff,
            lower: first.staff,
            single_staff_only: false,
        };
        for unit in std::iter::once(first).chain(units) {
            span.upper = span.upper.min(unit.staff);
            span.lower = span.lower.max(unit.staff);
            span.single_staff_only |= unit.shared || unit.heads.len() != unit.item.heads.len();
        }
        span
    }

    fn allowed(self) -> bool {
        self.upper == self.lower || (!self.single_staff_only && self.lower == self.upper + 1)
    }
}

fn defaults(units: &mut [Unit<'_>], cuts: &BTreeMap<(usize, usize), BTreeSet<Rational>>) {
    let before = neighbours(units);
    for (i, &prev) in before.iter().enumerate() {
        let Some(j) = prev else { continue };
        let left = &units[j];
        let right = &units[i];
        let m = right.heads[0].position.measure;
        let barline = |staff| {
            cuts.get(&(m, staff)).is_some_and(|cuts| {
                cuts.range((Excluded(left.item.onset), Included(right.item.onset)))
                    .next()
                    .is_some()
            })
        };
        if left.heads[0].position.measure == m
            && left.item.end == right.item.onset
            && !left.rest
            && !right.rest
            && !left.shared
            && !right.shared
            && left.group.is_some()
            && left.group == right.group
            && !barline(left.staff)
            && !barline(right.staff)
        {
            units[i].default = left.levels.min(right.levels);
        }
    }

    // A portion follows its own neighbour, even through a chord on two staves.
    let mut links = before;
    for (prev, unit) in links.iter_mut().zip(units.iter()) {
        if unit.default == 0 {
            *prev = None;
        }
    }
    for stretch in runs(&links) {
        let Some(group) = units[stretch[0]].group else {
            continue;
        };
        let Some(quarter) = group.quarter else {
            continue;
        };
        let shorter = |unit: &Unit<'_>| {
            unit.levels > 1
                || (unit.levels == 1
                    && !unit.item.tuplets.is_empty()
                    && unit
                        .item
                        .duration
                        .checked_mul(Rational::new(2, 1).unwrap())
                        .is_ok_and(|twice| twice < quarter))
        };
        if !stretch.iter().any(|&i| shorter(&units[i])) {
            continue;
        }
        for i in stretch {
            let Some(j) = links[i] else { continue };
            let slot = group.origin(units[i].item.onset);
            if slot.is_none() || slot != group.origin(units[j].item.onset) {
                units[i].default = 0;
                links[i] = None;
            }
        }
    }

    for run in runs(&links) {
        if !Span::of_run(run.iter().map(|&i| &units[i])).allowed() {
            for i in run {
                if links[i].is_some_and(|j| units[j].staff != units[i].staff) {
                    units[i].default = 0;
                }
            }
        }
    }
}

/// For each portion the one before it in its voice or list of graces: that of the item before on the
/// same staff, or else that item on another one.
fn neighbours(units: &[Unit<'_>]) -> Vec<Option<usize>> {
    let mut before = 0..0;
    let mut result = Vec::with_capacity(units.len());
    for item in units.chunk_by(|a, b| a.item.pointer == b.item.pointer) {
        result.extend(item.iter().map(|unit| {
            let same = before.clone().find(|&i| units[i].staff == unit.staff);
            same.or(before.clone().next())
        }));
        before = before.end..before.end + item.len();
    }
    result
}

/// The neighbours to which the portions are joined.
fn joined(units: &[Unit<'_>]) -> Vec<Option<usize>> {
    let neighbours = neighbours(units).into_iter();
    let joined = neighbours.zip(units);
    joined
        .map(|(before, unit)| before.filter(|_| unit.join() > 0))
        .collect()
}

/// Connected portions in voice order, given the joins to the preceding item.
fn runs(links: &[Option<usize>]) -> impl Iterator<Item = Vec<usize>> {
    let mut runs = Vec::<Vec<_>>::new();
    let mut run_of = Vec::with_capacity(links.len());
    for (i, &prev) in links.iter().enumerate() {
        let run = prev.map_or(runs.len(), |j| run_of[j]);
        if run == runs.len() {
            runs.push(Vec::new());
        }
        runs[run].push(i);
        run_of.push(run);
    }
    runs.into_iter().filter(|run| run.len() > 1)
}

impl Beams {
    pub(super) fn new(input: &Inputs<'_>, shared: &BTreeMap<String, Stem>) -> Self {
        let mut result = Self::default();
        let groups = BeatGroups::new(input);
        let mut measured = BTreeMap::<_, Vec<_>>::new();
        let mut cuts = BTreeMap::new();
        for (m, voice) in input.voices() {
            let Some(first) = voice.items.iter().find_map(|item| item.heads.first()) else {
                continue;
            };
            let part = first.position.part.and_then(|i| input.part_name(i));
            let off = input.part_property(part, |row| row.beam_policy, |row| row.beam_policy)
                == Some(BeamPolicy::None);
            let voice_units = measured.entry((first.position.voice, off)).or_default();
            let mut graces = BTreeMap::<_, Vec<_>>::new();
            for item in &voice.items {
                for (staff, heads) in staff_heads(item) {
                    let unit = Unit::new(input, item, voice, staff, heads, shared, &groups);
                    match item.grace {
                        Some(GraceAttachment::Before(host)) => {
                            graces.entry((host, false)).or_default().push(unit)
                        }
                        Some(GraceAttachment::After(host)) => {
                            graces.entry((host, true)).or_default().push(unit)
                        }
                        None => {
                            cuts.entry((m, staff))
                                .or_insert_with(|| interior_cuts(input, m, staff, part));
                            voice_units.push(unit);
                        }
                    }
                }
            }
            for units in graces.into_values() {
                result.graces(input, &groups, units, off);
            }
        }
        for ((_, off), mut units) in measured {
            if !off {
                defaults(&mut units, &cuts);
            }
            // A rest under a beam has the levels of the joins on its two sides.
            for (i, before) in joined(&units).into_iter().enumerate() {
                let depth = units[i].join();
                for i in before.into_iter().chain([i]) {
                    if units[i].rest && units[i].joinable {
                        units[i].levels = units[i].levels.max(depth);
                    }
                }
            }
            result.joins(&units);
            for run in runs(&joined(&units)) {
                let run: Vec<_> = run.iter().map(|&i| &units[i]).collect();
                let lane = result.cross_staff(&run);
                result.component(&run, lane);
            }
        }
        result
    }

    /// The beams of one list of graces.
    fn graces<'a>(
        &mut self,
        input: &Inputs<'a>,
        groups: &BeatGroups,
        mut units: Vec<Unit<'a>>,
        off: bool,
    ) {
        for (i, before) in neighbours(&units).into_iter().enumerate() {
            if let Some(before) = before.filter(|&b| !off && units[b].staff == units[i].staff) {
                units[i].default = units[before].levels.min(units[i].levels);
            }
        }
        self.joins(&units);
        if joined(&units)
            .into_iter()
            .zip(&units)
            .any(|(before, unit)| before.is_some_and(|i| units[i].staff != unit.staff))
        {
            // The list is one lane, each item on the staff of its representative head.
            let items = units.chunk_by(|a, b| a.item.pointer == b.item.pointer);
            units = items
                .map(|portions| {
                    let item = portions[0].item;
                    let staff = item.representative.map(|i| written_staff(&item.heads[i]));
                    let staff = staff.unwrap_or(portions[0].staff);
                    let heads = item.heads.iter().collect();
                    let none = BTreeMap::new();
                    let mut unit =
                        Unit::new(input, item, portions[0].voice, staff, heads, &none, groups);
                    unit.explicit = portions.iter().map(Unit::join).max();
                    unit
                })
                .collect();
        }
        for run in runs(&joined(&units)) {
            let run: Vec<_> = run.iter().map(|&i| &units[i]).collect();
            self.component(&run, Lane::Grace);
        }
    }

    /// Records the default joins and checks the written ones.
    fn joins(&mut self, units: &[Unit<'_>]) {
        for (unit, before) in units.iter().zip(joined(units)) {
            if unit.joinable {
                self.predicted.push((unit.key().to_owned(), unit.default));
            }
            let capacity = before.map_or(0, |i| units[i].levels.min(unit.levels));
            if let Some(depth) = unit.explicit.filter(|&depth| depth > capacity) {
                self.diagnostic.get_or_insert_with(|| {
                    crate::Fault::new(
                        INVALID_NOTATION_BEAM,
                        unit.key(),
                        format!(
                            "\"depth\" is {depth}, and this note and the one before it have \
                             {capacity} beams in common."
                        ),
                    )
                });
            }
        }
    }

    /// Records a run on two staves as a cross-staff group.
    fn cross_staff(&mut self, run: &[&Unit<'_>]) -> Lane {
        let span = Span::of_run(run.iter().copied());
        if span.upper == span.lower {
            return Lane::Staff;
        }
        let upper = span.upper;
        if !span.allowed() {
            self.diagnostic.get_or_insert_with(|| {
                crate::Fault::new(
                    UNSUPPORTED_CROSS_STAFF_BEAM_SCOPE,
                    run[0].item.pointer.as_str(),
                    "A beam may cross only two adjacent staves, with each chord on one staff. \
                     Write depth 0 to break the beam at a staff change.",
                )
            });
        }
        for head in run.iter().flat_map(|unit| &unit.heads) {
            self.cross
                .insert(head.pointer.clone(), (run[0].key().to_owned(), upper));
        }
        Lane::CrossStaff
    }

    fn component(&mut self, units: &[&Unit<'_>], lane: Lane) {
        let mut links: Vec<_> = units.iter().map(|unit| unit.join()).collect();
        links[0] = 0;
        let last = units.last().expect("a beam has members");
        let component = Component {
            start: units[0].absolute_onset,
            end: last
                .bar
                .start
                .checked_add(last.item.end)
                .expect("checked end"),
            members: units.iter().map(|unit| unit.heads.len()).sum(),
            owner: self.next_component,
        };
        self.next_component += 1;
        let extremes = heights(
            units
                .iter()
                .filter_map(|unit| unit.range)
                .flat_map(|(lo, hi)| [lo, hi]),
        );
        for (i, unit) in units.iter().enumerate() {
            for head in &unit.heads {
                self.components.insert(head.pointer.clone(), component);
                if let Some(extremes) = extremes {
                    self.extremes.insert(head.pointer.clone(), extremes);
                }
            }
            let left = links[i];
            let right = links.get(i + 1).copied().unwrap_or(0);
            let name = unit.key();
            for level in left.max(right).max(1) + 1..=unit.levels {
                self.hook_slots
                    .insert((name.to_owned(), level), (i > 0, i + 1 < units.len()));
                if !unit.rest {
                    let side = hook_side(units, i, level, (left, right), lane);
                    self.hooks.push((name.to_owned(), level, side));
                }
            }
        }
    }

    pub(super) fn cross_starts(&self, head: &HeadIndex) -> bool {
        self.cross
            .get(head.pointer.as_str())
            .is_some_and(|(id, _)| id == &head.pointer)
    }

    pub(super) fn has_hook(&self, target: &str, level: u32) -> bool {
        self.hooks
            .iter()
            .any(|(name, depth, _)| name == target && *depth == level)
    }

    pub(super) fn permits_hook(&self, target: &str, level: u32, side: HookSide) -> bool {
        self.hook_slots
            .get(&(target.to_owned(), level))
            .is_some_and(|&(left, right)| if side == HookSide::Left { left } else { right })
    }

    pub(super) fn cross_stem(&self, key: &str, staff: usize) -> Option<bool> {
        self.cross.get(key).map(|(_, upper)| staff != *upper)
    }
}

fn hook_side(units: &[&Unit<'_>], i: usize, level: u32, links: (u32, u32), lane: Lane) -> HookSide {
    let (left, right) = links;
    let deeper = || match left.min(level - 1).cmp(&right.min(level - 1)) {
        std::cmp::Ordering::Greater => Some(HookSide::Left),
        std::cmp::Ordering::Less => Some(HookSide::Right),
        _ => None,
    };
    if matches!(lane, Lane::Grace) {
        return deeper().unwrap_or(if right > 0 {
            HookSide::Right
        } else {
            HookSide::Left
        });
    }
    if i == 0 {
        return HookSide::Right;
    }
    if i + 1 == units.len() {
        return HookSide::Left;
    }
    let [previous, current, next] = [units[i - 1], units[i], units[i + 1]];
    if level == 2
        && current.written == Rational::new(1, 4).unwrap()
        && [previous, current, next]
            .iter()
            .all(|unit| !unit.rest && unit.item.tuplets.is_empty())
    {
        let left = current.absolute_onset.checked_sub(previous.absolute_onset);
        let right = next.absolute_onset.checked_sub(current.absolute_onset);
        if let (Ok(left), Ok(right)) = (left, right) {
            if left < right {
                return HookSide::Left;
            }
            if right < left {
                return HookSide::Right;
            }
        }
    }
    let tuplet = current
        .item
        .tuplets
        .last()
        .map(|&i| &current.voice.items[i]);
    if let Some(tuplet) = tuplet {
        let inside = |unit: &Unit<'_>| {
            unit.heads[0].position.measure == current.heads[0].position.measure
                && unit.item.onset >= tuplet.onset
                && unit.item.end <= tuplet.end
        };
        match (inside(previous), inside(next)) {
            (true, false) => return HookSide::Left,
            (false, true) => return HookSide::Right,
            _ => {}
        }
    }
    if let Some(side) = deeper() {
        return side;
    }
    let origin = tuplet
        .map(|item| item.onset)
        .or(current
            .group
            .map(|group| group.start)
            .filter(|_| matches!(lane, Lane::Staff)))
        .unwrap_or(Rational::ZERO);
    let aligned = current
        .item
        .end
        .checked_sub(origin)
        .and_then(|phase| phase.checked_div(current.item.enclosing_scale))
        .and_then(|phase| phase.checked_div(current.written))
        .and_then(|phase| phase.checked_div(Rational::new(2, 1).unwrap()))
        .ok()
        .and_then(Rational::whole)
        .is_some();
    if aligned {
        HookSide::Left
    } else {
        HookSide::Right
    }
}

pub(in crate::derivations) fn beam_grouping(input: &Inputs<'_>) -> Values {
    input
        .notation()
        .beams
        .predicted
        .iter()
        .map(|(pointer, depth)| prediction(input.address(pointer), json!(depth)))
        .collect()
}

pub(in crate::derivations) fn beam_hooks(input: &Inputs<'_>) -> Values {
    input
        .notation()
        .beams
        .hooks
        .iter()
        .map(|(name, level, side)| {
            prediction(
                input.address_as(name, Some(DerivationSubpart::BeamHook { level: *level })),
                json!({"level": level, "side": side}),
            )
        })
        .collect()
}
