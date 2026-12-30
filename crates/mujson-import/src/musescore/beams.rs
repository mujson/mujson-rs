//! BeamMode belongs to the event, Beam to the run starting there.
//! Delay the run until the core knows the metrical groups. An automatic
//! neighbour can end a run but must not acquire an explicit depth.
use super::*;
use common::push;

use std::ops::Range;

// Sounding chords, per written voice of one measure. Time spent in rests
// and cursor gaps does not force the stems in a different voice to turn.
#[derive(Default)]
pub(super) struct Activity(BTreeMap<usize, Vec<Range<Rational>>>);
impl Activity {
    pub fn sound(&mut self, voice: usize, at: Rational, end: Rational) {
        self.0.entry(voice).or_default().push(at..end);
    }
    pub fn mark(&self, lanes: &mut [Lane]) {
        for lane in lanes.iter_mut().filter(|l| l.voice_side.is_some()) {
            for e in &mut lane.events {
                let Some(span) = &e.span else { continue };
                e.overlap = self.0.iter().any(|(slot, chords)| {
                    if *slot == lane.voice {
                        return false;
                    }
                    let j = chords.partition_point(|r| r.end <= span.start);
                    chords.get(j).is_some_and(|r| r.start < span.end)
                });
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Lane {
    events: Vec<Event>,
    voice_side: Option<StemDirection>,
    voice: usize,
    previous: Option<Boundary>,
    active: bool,
    disconnected: bool,
}
#[derive(Clone, Copy)]
pub(super) struct Boundary {
    bar: usize,
    rest: bool,
    levels: u32,
    mode: Mode,
}
struct Event {
    span: Option<Range<Rational>>,
    overlap: bool,
    after_gap: bool,
    marker: bool,
    id: String,
    levels: u32,
    slope: Option<(f64, f64)>,
    chosen: Option<StemDirection>,
    meter: Option<(beats::Onset, Option<cursor::Tuplets>)>,
    mode: Mode,
    beam: Option<StemDirection>,
    shift: i32,
    staff: Option<String>,
    rest: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Auto,
    Start,
    Stop,
    Alone,
    Join,
    Keep(u32),
}

impl Lane {
    pub(super) fn gap(&mut self) {
        self.disconnected = true;
        self.active = false;
    }
    pub(super) fn observe(
        &mut self,
        reader: &mut Reader<'_, '_>,
        node: Xml<'_, '_>,
        heads: &mut [Head],
        kind: WrittenValue,
        meter: Option<(beats::Onset, Option<cursor::Tuplets>)>,
        span: Option<Range<Rational>>,
    ) {
        let levels = mujson_core::written_value_beam_levels(kind.as_str()).unwrap_or_default();
        let marker = node
            .prev_siblings()
            .skip(1)
            .find(roxmltree::Node::is_element)
            .filter(|x| x.has_tag_name("Beam"));
        let mode = match value(node, "BeamMode") {
            Some("begin") => Mode::Start,
            Some("mid") => Mode::Join,
            Some("end") => Mode::Stop,
            Some("no") => Mode::Alone,
            Some("begin16") => Mode::Keep(1),
            Some("begin32") => Mode::Keep(2),
            _ => Mode::Auto,
        };
        let Some(i) = mujson_core::representative_head(
            heads.iter().map(|h| reader.out.engraved_pitch(&h.note)),
        ) else {
            std::mem::take(self).finish(reader);
            return;
        };
        let head = &mut heads[i];
        let rest = head.note == "rest";
        if levels == 0 || mode == Mode::Alone || marker.is_some() {
            self.active = false;
        }
        if marker.is_some_and(|m| child(m, "growLeft").is_some() || child(m, "growRight").is_some())
        {
            reader.warn(
                node,
                MUSESCORE_PRINT_LOSS,
                "Used parallel lines for a feathered beam",
            );
        }
        if marker.is_some_and(hidden) {
            reader.warn(
                node,
                IGNORED_HIDDEN_NOTATION,
                "Used ordinary flags for a hidden beam",
            );
        }
        let slope = marker.and_then(fragment);
        let chosen = value(node, "StemDirection").and_then(|d| d.parse().ok());
        let beam = marker
            .and_then(|m| value(m, "StemDirection"))
            .and_then(|v| v.parse().ok());
        let shift = marker
            .and_then(|m| value(m, "crossStaffMove"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        self.active |= beam.is_some() || shift != 0 || slope.is_some() || chosen.is_some();
        let need = levels > 0
            && (self.active
                || meter.is_some()
                || mode != Mode::Auto
                || self
                    .events
                    .last()
                    .is_some_and(|e| matches!(e.mode, Mode::Alone | Mode::Stop)));
        let id = if need {
            marks::name(head, &reader.out.names)
        } else {
            head.id.clone().unwrap_or_default()
        };
        self.events.push(Event {
            span,
            overlap: false,
            after_gap: std::mem::take(&mut self.disconnected),
            marker: marker.is_some(),
            id,
            levels,
            slope,
            chosen,
            meter,
            mode,
            beam,
            shift,
            staff: head.staff.clone(),
            rest,
        });
        if matches!(mode, Mode::Alone | Mode::Stop) {
            self.active = false
        }
    }
    pub(super) fn finish_measure(
        mut self,
        reader: &mut Reader<'_, '_>,
        line: &rhythm::VoiceReader,
    ) {
        self.voice_side = line.voice_side;
        self.voice = line.voice;

        let key = (line.staff, line.voice);
        // A written join at the barline can reach only the same voice
        // in the immediately preceding measure. The old run keeps its side.
        self.previous = reader
            .carry
            .lane_edges
            .remove(&key)
            .filter(|b| b.bar + 1 == line.bar);
        if let Some(last) = self
            .events
            .last()
            .filter(|_| line.cursor.at == reader.input.lengths[line.bar])
        {
            reader.carry.lane_edges.insert(
                key,
                Boundary {
                    bar: line.bar,
                    rest: last.rest,
                    levels: last.levels,
                    mode: last.mode,
                },
            );
        }
        self.finish(reader)
    }
    pub(super) fn finish_graces(mut self, reader: &mut Reader<'_, '_>, after: bool) {
        // Tail graces are stored nearest the host last. Their beam
        // neighbours follow the order of the printed list, like grace_item.
        if after {
            self.events.reverse();
        }
        self.finish(reader)
    }
    pub(super) fn finish(self, reader: &mut Reader<'_, '_>) {
        if self.events.iter().any(|e| {
            e.slope.is_some()
                || e.levels > 0 && e.chosen.is_some()
                || e.meter.is_some()
                || e.beam.is_some()
                || e.shift != 0
                || e.mode != Mode::Auto
        }) {
            reader.pending.lanes.push(self);
        }
    }

    fn write(
        &self,
        look: &mut Appearance,
        defaults: &BTreeMap<String, u32>,
        directions: &mut BTreeMap<String, StemDirection>,
        heights: &BTreeMap<String, i64>,
    ) {
        let mut start = 0;
        let joins = depths(&self.events, self.previous, defaults);
        for (i, (e, (depth, stated))) in self.events.iter().zip(joins).enumerate() {
            if stated && !e.id.is_empty() && e.levels > 0 {
                push(
                    &mut look.beam,
                    BeamStyle {
                        of: e.id.clone(),
                        depth: Some(depth),
                        color: None,
                        size: None,
                    },
                );
            }
            if depth == 0 {
                group(
                    self.voice_side,
                    &self.events[start..i],
                    look,
                    directions,
                    heights,
                );
                start = i;
            }
        }
        group(
            self.voice_side,
            &self.events[start..],
            look,
            directions,
            heights,
        );
    }
}

// Two separate triplets consult the faster level at their common
// edge. A single sextuplet uses its written value inside the group.
fn shortest(beat: &[Event]) -> u32 {
    beat.iter()
        .filter(|e| !e.rest)
        .map(|e| {
            let first = e
                .meter
                .is_some_and(|(_, group)| group.is_some_and(|g| g.first));
            e.levels + u32::from(e.levels != 0 && first)
        })
        .max()
        .unwrap_or_default()
}

// Return the number of joins from the left and whether the file states
// the result. Direction and appearance have no part in this calculation.
fn depths(
    events: &[Event],
    previous: Option<Boundary>,
    defaults: &BTreeMap<String, u32>,
) -> Vec<(u32, bool)> {
    let mut result = Vec::with_capacity(events.len());
    let (mut fastest, mut adjacent) = (0, 0);
    let at_quarter = |e: &Event| e.meter.is_some_and(|(at, _)| at.quarter());
    let mut start = 0;
    for (i, e) in events.iter().enumerate() {
        let left = if e.after_gap {
            None
        } else if i == 0 {
            previous.map(|b| (b.levels, b.mode, b.rest))
        } else {
            let left = &events[i - 1];
            Some((left.levels, left.mode, left.rest))
        };
        // Scan each quarter once. On its left edge use both neighbours,
        // the pickup phase and the flags at the attack itself. A rest can
        // change capacity but never sets the fastest value of the quarter.
        if i == 0 || at_quarter(e) {
            let count = events[i + 1..]
                .iter()
                .take_while(|r| !at_quarter(r))
                .count();
            let previous_beat = fastest;
            fastest = shortest(&events[i..=i + count]);
            adjacent = previous_beat.max(fastest);
        }
        let limit = e.meter.map(|(at, tuplet)| {
            let across = if tuplet.is_some_and(|g| g.continuing) {
                0
            } else {
                adjacent.max(left.map_or(0, |(levels, _, _)| levels))
            };
            at.depth(e.levels, across)
        });
        // An end followed by mid normally separates two groups. A mid
        // that would stand alone attaches to the preceding pair.
        let stop = left.is_some_and(|(_, mode, _)| mode == Mode::Stop);
        let isolate = stop && e.mode == Mode::Join && (i == 0 || e.marker || i - start > 2);
        let (depth, stated) = if isolate {
            (0, true)
        } else {
            link(left, e, defaults.get(&e.id).copied().unwrap_or(0), limit)
        };
        // A new measure never starts an automatic join. A meter
        // supplies rules inside the bar only, even when it has Groups.
        let (depth, stated) = if i == 0 && matches!(e.mode, Mode::Auto | Mode::Keep(_)) {
            (0, false)
        } else {
            (depth, stated)
        };
        if depth == 0 {
            start = i;
        }
        result.push((depth, stated));
    }
    result
}

fn link(
    left: Option<(u32, Mode, bool)>,
    e: &Event,
    automatic: u32,
    limit: Option<u32>,
) -> (u32, bool) {
    let Some((levels, mode, rest)) = left else {
        return (0, e.mode != Mode::Auto);
    };
    let capacity = levels.min(e.levels);
    // An automatic rest does not participate, even before a requested join.
    // Otherwise an explicit continuation wins over a stop on the left.
    if capacity == 0
        || mode == Mode::Alone
        || matches!(e.mode, Mode::Start | Mode::Alone)
        || rest && mode == Mode::Auto
        || e.rest && e.mode == Mode::Auto
    {
        return (
            0,
            e.mode != Mode::Auto || matches!(mode, Mode::Stop | Mode::Alone),
        );
    }
    match e.mode {
        Mode::Auto if mode == Mode::Stop => (0, true),
        Mode::Auto => match limit {
            // Groups directs automatic beaming. An explicit mode on either
            // neighbour still records the author's edge, even at the default.
            Some(cut) => {
                let depth = capacity.min(cut);
                (depth, depth != automatic)
            }
            None => (automatic.min(capacity), false),
        },
        Mode::Keep(n) => (n.min(capacity), true),
        Mode::Join | Mode::Stop => (capacity, true),
        Mode::Start | Mode::Alone => (0, true),
    }
}

fn fragment(n: Xml<'_, '_>) -> Option<(f64, f64)> {
    let f = child(n, "Fragment")?;
    let read = |field| {
        value(f, field)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    };
    Some((read("y1")?, read("y2")?))
}

// Dragging the primary beam past a head turns that stem around. Only
// the side survives: never store the slope or either engraving coordinate.
fn under_pen(
    first: &Event,
    run: &[Event],
    heights: &BTreeMap<String, i64>,
    directions: &mut BTreeMap<String, StemDirection>,
) {
    let Some((a, b)) = first.slope else { return };
    for (i, u) in run.iter().enumerate() {
        let Some(height) = heights.get(&u.id) else {
            continue;
        };
        if u.rest {
            continue;
        }
        let y = 4.0 - (*height as f64) * 0.5;
        // The two end stems have known heights. An inner stem may be
        // anywhere between them: a head between their heights has no
        // certain side, whatever its ordinal number or written duration.
        let (lo, hi) = if i == 0 {
            (a, a)
        } else if i + 1 == run.len() {
            (b, b)
        } else {
            (a.min(b), a.max(b))
        };
        let dir = if y > hi {
            StemDirection::Up
        } else if y < lo {
            StemDirection::Down
        } else {
            continue;
        };
        directions.insert(u.id.clone(), dir);
    }
}

fn group(
    voice_side: Option<StemDirection>,
    run: &[Event],
    look: &mut Appearance,
    directions: &mut BTreeMap<String, StemDirection>,
    heights: &BTreeMap<String, i64>,
) {
    let Some(first) = run.first() else { return };
    if run.len() < 2
        || !run
            .iter()
            .any(|e| e.beam.is_some() || e.chosen.is_some() || e.slope.is_some() || e.shift != 0)
    {
        return;
    }
    let cross = run.iter().any(|e| e.staff != first.staff);
    if cross && !first.id.is_empty() {
        let placement = match first.shift {
            -1 => Placement::Above,
            1 => Placement::Below,
            _ => return,
        };
        push(
            &mut look.cross_staff_beam,
            CrossStaffBeamStyle {
                of: first.id.clone(),
                placement: Some(placement),
                color: None,
                size: None,
            },
        );
        return;
    }
    // A Beam tag starts a new set of stem choices, even where the
    // automatic meter of the target would have made one longer run.
    let mut start = 0;
    for (i, e) in run.iter().enumerate().skip(1) {
        if e.marker {
            orient(voice_side, &run[start..i], heights, directions);
            start = i;
        }
    }
    orient(voice_side, &run[start..], heights, directions);
}

fn orient(
    voice_side: Option<StemDirection>,
    run: &[Event],
    heights: &BTreeMap<String, i64>,
    directions: &mut BTreeMap<String, StemDirection>,
) {
    let Some(first) = run.first() else { return };
    if run.len() < 2 {
        return;
    }
    // In a polyphonic beam the voice supplies the direction. Only a
    // choice on the beam itself overrides it. A single voice follows
    // the first directed chord in the group.
    let voice_side = voice_side.filter(|_| run.iter().any(|e| e.overlap));
    let chosen = run.iter().find_map(|e| e.chosen);
    if let Some(side) = first
        .beam
        .or_else(|| chosen.map(|d| voice_side.unwrap_or(d)))
    {
        for event in run {
            if !event.rest && !event.id.is_empty() {
                directions.insert(event.id.clone(), side);
            }
        }
    }
    under_pen(first, run, heights, directions);
}

pub(super) fn record(lanes: &[Lane], score: &mujson_core::Score, look: &mut Appearance) {
    let defaults = score
        .derive(mujson_core::DerivationRule::BeamGrouping)
        .into_iter()
        .filter_map(|p| Some((p.address.name?, p.value.as_u64()? as u32)))
        .collect();
    let heights = if lanes
        .iter()
        .any(|l| l.events.iter().any(|e| e.slope.is_some()))
    {
        score
            .derive(mujson_core::DerivationRule::StaffHeight)
            .into_iter()
            .filter_map(|row| Some((row.address.name?, row.value.as_i64()?)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let mut directions = BTreeMap::new();

    for lane in lanes {
        lane.write(look, &defaults, &mut directions, &heights);
    }
    for row in look.stem.iter_mut().flatten() {
        if let Some(side) = directions.remove(&row.of) {
            if row.direction != Some(StemDirection::None) {
                row.direction = Some(side);
            }
        }
    }
    for (of, direction) in directions {
        push(
            &mut look.stem,
            StemStyle {
                of,
                direction: Some(direction),
                color: None,
                size: None,
            },
        );
    }
}

impl Reader<'_, '_> {
    // Explicit beams can force a stem. Collapse coincident curves after
    // choosing sides, unless the duplicate prevents a checked preview.
    pub(super) fn settle_beams(
        &mut self,
        mut doc: Document,
        root: Xml<'_, '_>,
    ) -> Result<Document> {
        if self.pending.lanes.is_empty() {
            return Ok(doc);
        }
        let stems = doc.appearance.as_mut().and_then(|a| a.stem.take());
        let preview = if let Ok(score) = mujson_core::check(doc.clone()) {
            score
        } else {
            self.merge_curves(&mut doc, root);
            self.out.origins.check(doc, root)?.score
        };
        let mut look = preview.document().appearance.clone().unwrap_or_default();
        look.stem = stems;
        record(&self.pending.lanes, &preview, &mut look);
        let mut doc = preview.into_document();
        doc.appearance = Some(look);
        Ok(doc)
    }
}
