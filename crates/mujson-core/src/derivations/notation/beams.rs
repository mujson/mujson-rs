use super::*;
use crate::codes::*;
use crate::scalar::{beam_levels, written_duration};
use crate::{BeatGrid, MeasureIndex};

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
    written_levels: u32,
    rest: bool,
    written: Rational,
    range: Heights,
    incoming: Option<u32>,
    shared: bool,
}

impl<'a> Unit<'a> {
    fn new(
        input: &Inputs<'a>,
        item: &'a ItemIndex,
        voice: &'a VoiceIndex,
        staff: usize,
        heads: Vec<&'a HeadIndex>,
        shared: &BTreeMap<String, Stem>,
    ) -> Self {
        let row = input.rhythm(item);
        let kind = row
            .written_type()
            .filter(|&kind| kind != WrittenValue::Measure);
        let dots = row.dots();
        let range = heights(
            heads
                .iter()
                .filter_map(|head| input.pitches().heads[head.pointer.as_str()].height),
        );
        let incoming = heads.iter().find_map(|head| {
            input
                .addressed_style::<BeamStyle>(&head.pointer)
                .and_then(|row| row.depth)
        });
        let has_shared = heads
            .iter()
            .any(|head| shared.contains_key(head.pointer.as_str()));
        let bar = &input.index().measures()[heads[0].position.measure];
        let written_levels = kind.map_or(0, beam_levels);
        Self {
            voice,
            bar,
            absolute_onset: bar
                .start
                .checked_add(item.onset)
                .expect("checked absolute onset"),
            rest: heads[0].kind == RecordKind::Rest,
            item,
            heads,
            staff,
            range,
            incoming,
            levels: written_levels,
            written_levels,
            written: kind.map_or(item.duration, |kind| written_duration(kind, dots)),
            shared: has_shared,
        }
    }

    /// The carrier of this staff portion: its lowest head (presentation, Section 3.2).
    fn key(&self) -> &'a str {
        portion_carrier(&self.heads).pointer.as_str()
    }
}

fn origin(grid: &BeatGrid, meter: Rational, offset: Rational) -> Option<Rational> {
    let aligned = offset.checked_add(grid.phase).ok()?;
    let cycles = aligned.checked_div(meter).ok()?.floor();
    let cycle = meter.checked_mul(Rational::new(cycles, 1).ok()?).ok()?;
    let mut at = cycle;
    for &group in grid.groups.iter() {
        let length = grid
            .unit
            .checked_mul(Rational::new(i64::from(group), 1).ok()?)
            .ok()?;
        let next = at.checked_add(length).ok()?;
        if aligned < next {
            break;
        }
        at = next;
    }
    at.checked_sub(grid.phase).ok()
}

fn beat_origin(measure: &MeasureIndex, offset: Rational) -> Option<Rational> {
    origin(
        measure.grid.as_ref()?,
        measure.meter.nominal_length()?,
        offset,
    )
}

fn interior_cuts(
    input: &Inputs<'_>,
    measure: usize,
    staff: usize,
    part: Option<&str>,
) -> Vec<Rational> {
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

fn rest_capacity(units: &mut [Unit<'_>]) {
    for i in 0..units.len() {
        if units[i].rest {
            let before = units[i].incoming.unwrap_or(0);
            let after = units.get(i + 1).and_then(|next| next.incoming).unwrap_or(0);
            units[i].levels = units[i].written_levels.max(before).max(after);
        }
    }
}

fn partition(units: &[Unit<'_>], predicted: &mut [u32]) {
    let mut run = 0;
    while run < units.len() {
        let end = (run + 1..units.len())
            .find(|&i| predicted[i] == 0)
            .unwrap_or(units.len());
        let Some(ranges) = units[run..end]
            .iter()
            .map(|unit| unit.range)
            .collect::<Option<Vec<_>>>()
        else {
            run = end;
            continue;
        };
        let mut start = 0;
        while start < ranges.len() {
            let (mut low, mut high) = ranges[start];
            let mut stop = start + 1;
            if high - low <= 8 {
                while let Some(&(a, b)) = ranges.get(stop) {
                    if high.max(b) - low.min(a) > 8 {
                        break;
                    }
                    low = low.min(a);
                    high = high.max(b);
                    stop += 1;
                }
            }
            if stop == ranges.len() {
                break;
            }
            let boundary = (start + 2..=stop)
                .rev()
                .find(|&i| {
                    let at = units[run + i].item.onset;
                    beat_origin(units[run + i].bar, at).is_some_and(|origin| {
                        at.checked_sub(origin)
                            .and_then(|phase| phase.checked_mul(Rational::new(2, 1).unwrap()))
                            .ok()
                            .and_then(Rational::whole)
                            .is_some()
                    })
                })
                .unwrap_or(stop);
            predicted[run + boundary] = 0;
            start = boundary;
        }
        run = end;
    }
}

#[derive(Clone, Copy)]
enum Lane {
    Staff,
    CrossStaff,
    Grace,
}

fn adjacent(left: &Unit<'_>, right: &Unit<'_>, grace: bool) -> bool {
    if grace {
        left.heads[0]
            .position
            .grace
            .zip(right.heads[0].position.grace)
            .is_some_and(|(a, b)| a + 1 == b)
    } else {
        left.heads[0].position.measure == right.heads[0].position.measure
            && left.item.end == right.item.onset
    }
}

fn staff_defaults(
    units: &[Unit<'_>],
    off: bool,
    cuts: &BTreeMap<(usize, usize), Vec<Rational>>,
) -> Vec<u32> {
    let mut depths = vec![0; units.len()];
    if !off {
        for (i, pair) in units.windows(2).enumerate() {
            let [left, right] = pair else { unreachable!() };
            let group = beat_origin(left.bar, left.item.onset);
            if adjacent(left, right, false)
                && !left.rest
                && !right.rest
                && !left.shared
                && !right.shared
                && group.is_some()
                && group == beat_origin(right.bar, right.item.onset)
                && !cuts
                    .get(&(right.heads[0].position.measure, right.staff))
                    .into_iter()
                    .flatten()
                    .any(|&cut| left.item.onset < cut && cut <= right.item.onset)
            {
                depths[i + 1] = left.levels.min(right.levels);
            }
        }
        partition(units, &mut depths);
    }
    depths
}

impl Beams {
    pub(super) fn new(input: &Inputs<'_>, shared: &BTreeMap<String, Stem>) -> Self {
        let mut result = Self::default();
        let mut measured = BTreeMap::<_, Vec<_>>::new();
        let mut cuts = BTreeMap::<_, Vec<_>>::new();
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
                    let unit = Unit::new(input, item, voice, staff, heads, shared);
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
            let mut last_grace = None;
            let mut previous = 0;
            for item in &voice.items {
                if let Some(attachment) = item.grace {
                    let current = beam_levels(input.rhythm(item).written_type().unwrap());
                    let capacity = if last_grace == Some(attachment) {
                        current.min(previous)
                    } else {
                        0
                    };
                    for head in &item.heads {
                        let depth = input
                            .addressed_style::<BeamStyle>(&head.pointer)
                            .and_then(|row| row.depth)
                            .unwrap_or_default();
                        if depth > capacity {
                            result.diagnostic.get_or_insert_with(|| {
                                crate::Fault::new(
                                    INVALID_NOTATION_BEAM,
                                    head.pointer.as_str(),
                                    format!(
                                        "\"depth\" is {depth}, and this grace note and the one before it \
                                         have {capacity} beams in common."
                                    ),
                                )
                            });
                        }
                    }
                    last_grace = Some(attachment);
                    previous = current;
                }
            }
            for units in graces.into_values() {
                result.grace_lanes(input, units, off, &BTreeMap::new());
            }
        }
        for ((_, off), mut units) in measured {
            // Assemble written joins along the complete voice before
            // projecting the remaining items onto their individual staves.
            rest_capacity(&mut units);
            let mut extracted = BTreeSet::new();
            let mut current = 0;
            while current < units.len() {
                let mut end = current + 1;
                while end < units.len()
                    && units[end].incoming.unwrap_or(0) > 0
                    && units[end - 1].absolute_onset < units[end].absolute_onset
                {
                    end += 1;
                }
                let run = &units[current..end];
                let upper = run.iter().map(|unit| unit.staff).min().unwrap();
                if run.iter().any(|unit| unit.staff != upper) {
                    let lower = run.iter().map(|unit| unit.staff).max().unwrap();
                    let first = &run[0];
                    if lower != upper + 1
                        || run.iter().any(|unit| {
                            unit.shared
                                || unit.heads.iter().any(|head| {
                                    let clef =
                                        &input.pitches().heads[head.pointer.as_str()].context.clef;
                                    !matches!(head.kind, RecordKind::Note | RecordKind::Rest)
                                        || clef.as_ref().is_none_or(|clef| {
                                            clef.name == crate::schema::ClefKind::Percussion
                                        })
                                })
                                || unit.item.heads.len() != unit.heads.len()
                        })
                    {
                        result.diagnostic.get_or_insert_with(|| crate::Fault::new(
                            UNSUPPORTED_CROSS_STAFF_BEAM_SCOPE,
                            first.item.pointer.as_str(),
                            "The notes under this beam are on two staves. Each chord must be on one staff, and \
                             the staves must be next to each other and have clefs for pitches.",
                        ));
                    }
                    let owner = run[0].key();
                    for unit in run {
                        extracted.insert(unit.key());
                        for head in &unit.heads {
                            result
                                .cross
                                .insert(head.pointer.clone(), (owner.to_owned(), upper));
                        }
                    }
                    result.lane(run, false, Lane::CrossStaff, &BTreeMap::new());
                }
                current = end;
            }
            let mut lanes = BTreeMap::<_, Vec<_>>::new();
            for unit in units {
                lanes.entry(unit.staff).or_default().push(unit);
            }
            for mut units in lanes.into_values() {
                // Automatic groups are partitioned on the full written staff.
                // Written cross-staff joins replace those defaults afterwards.
                let defaults: BTreeMap<_, _> = units
                    .iter()
                    .map(Unit::key)
                    .zip(staff_defaults(&units, off, &cuts))
                    .collect();
                for run in units.split_mut(|unit| extracted.contains(unit.key())) {
                    rest_capacity(run);
                    result.lane(run, off, Lane::Staff, &defaults);
                }
            }
        }
        result
    }

    fn grace_lanes<'a>(
        &mut self,
        input: &Inputs<'a>,
        units: Vec<Unit<'a>>,
        off: bool,
        empty: &BTreeMap<&str, u32>,
    ) {
        let groups: Vec<_> = units
            .chunk_by(|a, b| a.item.pointer == b.item.pointer)
            .collect();
        let authored_cross_staff = groups.windows(2).any(|pair| {
            pair[1].iter().any(|right| {
                right.incoming.is_some_and(|depth| depth > 0)
                    && pair[0].iter().all(|left| left.staff != right.staff)
            })
        });
        if authored_cross_staff {
            let combined: Vec<_> = groups
                .into_iter()
                .map(|group| {
                    let first = &group[0];
                    let item = first.item;
                    let staff = item
                        .representative
                        .map_or(first.staff, |i| written_staff(&item.heads[i]));
                    Unit::new(
                        input,
                        item,
                        first.voice,
                        staff,
                        item.heads.iter().collect(),
                        &BTreeMap::new(),
                    )
                })
                .collect();
            self.lane(&combined, off, Lane::Grace, empty);
        } else {
            let mut by_staff = BTreeMap::<_, Vec<_>>::new();
            for unit in units {
                by_staff.entry(unit.staff).or_default().push(unit);
            }
            for lane in by_staff.into_values() {
                self.lane(&lane, off, Lane::Grace, empty);
            }
        }
    }

    fn lane(
        &mut self,
        units: &[Unit<'_>],
        off: bool,
        lane: Lane,
        staff_defaults: &BTreeMap<&str, u32>,
    ) {
        let cross = matches!(lane, Lane::CrossStaff);
        let grace = matches!(lane, Lane::Grace);
        let mut links = vec![0; units.len()];
        for (i, unit) in units.iter().enumerate() {
            let previous = i.checked_sub(1).map(|p| &units[p]);
            let contiguous = previous.is_some_and(|left| adjacent(left, unit, grace));
            let depth = match previous {
                Some(left) if cross || grace && !off && contiguous && left.staff == unit.staff => {
                    left.levels.min(unit.levels)
                }
                Some(_) if !grace && contiguous => staff_defaults[unit.key()],
                _ => 0,
            };
            if unit.levels > 0 {
                self.predicted.push((unit.key().to_owned(), depth));
            }
            let supporting = previous.filter(|_| contiguous || !grace && unit.incoming.is_some());
            let capacity = supporting.map_or(0, |left| left.levels.min(unit.levels));
            if let Some(depth) = unit.incoming.filter(|&depth| !grace && depth > capacity) {
                self.diagnostic.get_or_insert_with(|| {
                    crate::Fault::new(
                        INVALID_NOTATION_BEAM,
                        unit.key(),
                        format!(
                            "\"depth\" is {depth}, and this note and the one before it have {capacity} \
                             beams in common."
                        ),
                    )
                });
            }
            links[i] = unit.incoming.unwrap_or(depth).min(capacity);
        }
        let mut start = 0;
        while start < units.len() {
            let end = (start + 1..units.len())
                .find(|&i| links[i] == 0)
                .unwrap_or(units.len());
            if end - start >= 2 {
                self.component(&units[start..end], &links[start..end], lane);
            }
            start = end;
        }
    }

    fn component(&mut self, units: &[Unit<'_>], links: &[u32], lane: Lane) {
        let component = Component {
            start: units[0].item.onset,
            end: units.last().unwrap().item.end,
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

fn hook_side(units: &[Unit<'_>], i: usize, level: u32, links: (u32, u32), lane: Lane) -> HookSide {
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
    let previous = &units[i - 1];
    let current = &units[i];
    let next = &units[i + 1];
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
        let inside =
            |unit: &Unit<'_>| unit.item.onset >= tuplet.onset && unit.item.end <= tuplet.end;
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
        .or_else(|| {
            matches!(lane, Lane::Staff)
                .then(|| beat_origin(current.bar, current.item.onset))
                .flatten()
        })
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

pub(in crate::derivations) fn cross_staff_membership(input: &Inputs<'_>) -> Values {
    input
        .heads()
        .filter(|(_, item, _)| item.grace.is_none())
        .map(|(_, _, head)| {
            let id = input
                .notation()
                .beams
                .cross
                .get(head.pointer.as_str())
                .map(|(pointer, _)| input.address_as(pointer, Some(DerivationSubpart::Beam)));
            prediction(input.address(&head.pointer), json!(id))
        })
        .collect()
}
