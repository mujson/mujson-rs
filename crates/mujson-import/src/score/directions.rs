use super::*;
use mujson_core::codes::*;
use mujson_core::{Emphasis, PrintRun, PrintedText};
use notation::{placement, span_style};
use std::collections::VecDeque;

const DIRECTION: &str = INVALID_MUSICXML_DIRECTION;

struct DynamicClaim<'a, 'i> {
    node: Xml<'a, 'i>,
    level: Option<String>,
    ink: String,
    passes: Option<Vec<u32>>,
    target: DynamicTarget,
}

enum DynamicTarget {
    Point(usize, DirectionName),
    Wedge(usize),
}

type DynamicLane<'a> = (Rational, u16, Option<&'a str>);

#[derive(Default)]
pub(super) struct DynamicClaims<'a, 'i>(BTreeMap<DynamicLane<'a>, Vec<DynamicClaim<'a, 'i>>>);

pub(super) struct VoiceDynamic<'a> {
    bar: usize,
    index: usize,
    source_voice: &'a str,
    staff: u16,
    name: DirectionName,
}

impl<'a, 'i> DynamicClaims<'a, 'i> {
    fn observe(&mut self, lane: DynamicLane<'a>, claim: DynamicClaim<'a, 'i>) -> Result<()> {
        let rows = self.0.entry(lane).or_default();
        for earlier in rows.iter() {
            let overlapping = earlier
                .passes
                .as_ref()
                .zip(claim.passes.as_ref())
                .is_none_or(|(a, b)| a.iter().any(|pass| b.binary_search(pass).is_ok()));
            if overlapping
                && earlier
                    .level
                    .as_ref()
                    .zip(claim.level.as_ref())
                    .is_some_and(|(a, b)| a != b)
            {
                return Err(at(
                    earlier.node,
                    CONFLICTING_MUSICXML_DYNAMIC_STATES,
                    format!(
                        "This staff has two different dynamics at the same time, {} here and {} \
                         on line {}. Choose one",
                        earlier.ink,
                        claim.ink,
                        xml::location(claim.node).0
                    ),
                ));
            }
        }
        rows.push(claim);
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct DirectionName {
    index: usize,
    component: usize,
    tempo: bool,
}

impl DirectionName {
    fn generated(self, part: &str) -> String {
        let kind = if self.tempo { "tempo" } else { "direction" };
        if self.component == 0 {
            format!("{part}-{kind}{}", self.index)
        } else {
            format!("{part}-{kind}{}-{}", self.index, self.component)
        }
    }
}

struct Endpoint<'a, 'i> {
    node: Xml<'a, 'i>,
    pos: Position,
    staff: u16,
    staff_written: bool,
    label: Option<String>,
    label_node: Option<Xml<'a, 'i>>,
    line_ordinal: usize,
    name: DirectionName,
    authored: Option<&'a str>,
    times: Option<Vec<u32>>,
    staff_scope: bool,
    after_graces: bool,
    voice: Option<&'a str>,
}

#[derive(Default)]
pub(super) struct Lines<'a, 'i> {
    endpoints: Vec<Endpoint<'a, 'i>>,
    line_ordinal: usize,
    note_line_ordinals: BTreeMap<usize, usize>,
    pedal_glyphs: Vec<(Xml<'a, 'i>, Position, Option<u16>)>,
}

fn pedal_glyph_matches(glyph: &str, action: Option<&str>) -> bool {
    match glyph {
        "keyboardPedalPed" | "keyboardPedalP" => action == Some("start"),
        "keyboardPedalSost" | "keyboardPedalS" => action == Some("sostenuto"),
        "keyboardPedalUp" | "keyboardPedalUpNotch" | "keyboardPedalUpSpecial" => {
            matches!(action, Some("stop" | "discontinue"))
        }
        "keyboardPedalHalf" | "keyboardPedalHalf2" | "keyboardPedalHalf3" => {
            matches!(action, Some("start" | "change" | "stop"))
        }
        _ => false,
    }
}

fn pedal_gap_endpoints(
    endpoints: &[Endpoint<'_, '_>],
    out: &mut Output,
) -> Result<BTreeSet<usize>> {
    let mut previous = BTreeMap::new();
    let mut omit = BTreeSet::new();
    for (index, row) in endpoints.iter().enumerate() {
        let node = row.node;
        if !node.has_tag_name("pedal") {
            continue;
        }
        let prior = previous.insert(node.attribute("number").unwrap_or("1"), index);
        if node.attribute("type") == Some("resume") && node.attribute("sign") != Some("yes") {
            let stop = prior
                .filter(|&index| endpoints[index].node.attribute("type") == Some("discontinue"))
                .ok_or_else(|| {
                    at(
                        node,
                        INVALID_MUSICXML_PEDAL,
                        "This pedal line resumes without a matching break. Mark the break with \
                         the same pedal number",
                    )
                })?;
            omit.extend([stop, index]);
            out.notices.push(xml::notice(
                node,
                MUSICXML_PEDAL_LAYOUT_GAP_DROPPED,
                "The printed pedal line has a gap but the pedal stays down. Left out the gap",
            ));
        }
    }
    Ok(omit)
}

/// The endpoints of lines without extent. Such a line is written with its stop before its start,
/// at one place, so the stop has no line to end and the start is never ended.
fn empty_lines(
    endpoints: &[Endpoint<'_, '_>],
    join: impl Fn(Position) -> Position,
    out: &mut Output,
) -> BTreeSet<usize> {
    let mut lanes = BTreeMap::<_, Vec<usize>>::new();
    for (index, row) in endpoints.iter().enumerate() {
        let name = row.node.tag_name().name();
        let end = matches!(
            row.node.attribute("type"),
            Some("stop" | "discontinue" | "start" | "up" | "down" | "crescendo" | "diminuendo")
        );
        if end && !matches!(name, "pedal" | "wavy-line") {
            let number = row.node.attribute("number").unwrap_or("1");
            lanes.entry((name, number)).or_default().push(index);
        }
    }
    let mut omit = BTreeSet::new();
    for lane in lanes.into_values() {
        let groups: Vec<_> = lane
            .chunk_by(|&a, &b| join(endpoints[a].pos) == join(endpoints[b].pos))
            .collect();
        // First every stop without a line to end is taken as one of these; if the lane does not
        // come out even, only the stops at a start that nothing later ends.
        let found = empty_in_lane(endpoints, &groups, true)
            .or_else(|| empty_in_lane(endpoints, &groups, false))
            .unwrap_or_default();
        for (stop, start) in found {
            omit.extend([stop, start]);
            out.notices.push(xml::notice(
                endpoints[start].node,
                SOURCE_REPAIRED,
                "Left out a line that starts and ends at the same time",
            ));
        }
    }
    omit
}

/// The stops and starts of the lines without extent among those of one kind and number, grouped
/// by place. With `even`, only if every stop then has its line and every line its stop.
fn empty_in_lane(
    endpoints: &[Endpoint<'_, '_>],
    groups: &[&[usize]],
    even: bool,
) -> Option<Vec<(usize, usize)>> {
    let is_stop = |index: usize| {
        matches!(
            endpoints[index].node.attribute("type"),
            Some("stop" | "discontinue")
        )
    };
    let mut found = Vec::new();
    let mut open = 0_usize;
    for (place, group) in groups.iter().enumerate() {
        let (stops, starts): (Vec<usize>, Vec<usize>) =
            group.iter().copied().partition(|&index| is_stop(index));
        let surplus = stops.len().saturating_sub(open);
        let later = || {
            let rest = groups[place + 1..].iter().copied().flatten();
            rest.take_while(|&&index| is_stop(index)).count()
        };
        let mut empty = if even && open == 0 {
            surplus
        } else {
            surplus.min(starts.len().saturating_sub(later()))
        };
        if even && empty > starts.len() {
            return None;
        }
        let one_staff = group
            .iter()
            .all(|&index| endpoints[index].staff == endpoints[group[0]].staff);
        let alike = empty == starts.len()
            || starts.iter().all(|&index| {
                endpoints[index].label.is_none()
                    && xml::same_element(endpoints[starts[0]].node, endpoints[index].node)
            });
        if !one_staff || !alike {
            empty = 0;
        }
        open = open.saturating_sub(stops.len()) + starts.len() - empty;
        found.extend(stops.into_iter().rev().zip(starts).take(empty));
    }
    (!even || open == 0).then_some(found)
}

type LineLane<'a> = (&'a str, &'a str, u16, Option<&'a str>);
type OpenLines<'a, 'i> = BTreeMap<LineLane<'a>, (Endpoint<'a, 'i>, Vec<Position>)>;

fn line_error(node: Xml<'_, '_>) -> &'static str {
    match node.tag_name().name() {
        "wedge" => INVALID_MUSICXML_WEDGE,
        "pedal" => INVALID_MUSICXML_PEDAL,
        "octave-shift" => INVALID_MUSICXML_OCTAVE_LINE,
        _ => INVALID_MUSICXML_SPAN,
    }
}

impl<'a, 'i> Lines<'a, 'i> {
    pub(super) fn has_staff_sign(&self, bar: usize, at: Rational) -> bool {
        self.endpoints
            .iter()
            .any(|row| row.pos == (Position { bar, at }) && row.node.has_tag_name("octave-shift"))
    }

    fn observe(&mut self, mut endpoint: Endpoint<'a, 'i>) -> usize {
        if matches!(
            endpoint.node.tag_name().name(),
            "bracket" | "dashes" | "wavy-line"
        ) {
            self.line_ordinal += 1;
            endpoint.line_ordinal = self.line_ordinal;
        }
        self.endpoints.push(endpoint);
        self.endpoints.len() - 1
    }

    pub(super) fn hidden_wavy_lines(
        &mut self,
        note: Xml<'a, 'i>,
        voice: &'a str,
        pos: Position,
        end: Rational,
    ) -> Result<()> {
        for mark in notation::notations(note)
            .filter(|row| row.has_tag_name("ornaments") && !xml::locally_hidden(*row))
            .flat_map(|row| children(row, "wavy-line"))
            .filter(|row| !xml::locally_hidden(*row))
        {
            let staff = context::staff_number(note, value(note, "staff"))?;
            self.wavy_endpoint(mark, staff, voice, pos, end);
        }
        Ok(())
    }

    fn wavy_endpoint(
        &mut self,
        mark: Xml<'a, 'i>,
        staff: u16,
        voice: &'a str,
        pos: Position,
        end: Rational,
    ) {
        let release = mark.attribute("type") == Some("stop")
            && mark.parent().is_some_and(|group| {
                children(group, "wavy-line").any(|start| {
                    start.attribute("type") == Some("start")
                        && start.attribute("number").unwrap_or("1")
                            == mark.attribute("number").unwrap_or("1")
                })
            });
        self.observe(Endpoint {
            node: mark,
            pos: if release {
                Position { at: end, ..pos }
            } else {
                pos
            },
            staff,
            staff_written: true,
            label: None,
            label_node: None,
            line_ordinal: 0,
            name: DirectionName {
                index: 0,
                component: 0,
                tempo: false,
            },
            authored: mark.attribute("id"),
            times: None,
            staff_scope: true,
            after_graces: false,
            voice: Some(voice),
        });
    }

    pub(super) fn note_signs(
        &mut self,
        note: Xml<'a, 'i>,
        head: &rhythm::SourceHead<'a, 'i>,
        pos: Position,
        end: Rational,
    ) {
        self.pedal_glyphs.extend(
            children(note, "notations")
                .flat_map(|group| children(group, "other-notation"))
                .filter(|&node| point::generic(node) && point::pedal(node) && !xml::hidden(node))
                .map(|node| (node, pos, None)),
        );
        for mark in notation::notations(note).flat_map(|group| {
            if matches!(group.tag_name().name(), "ornaments" | "technical") {
                elements(group).collect()
            } else {
                vec![group]
            }
        }) {
            let name = mark.tag_name().name();
            if name == "wavy-line" && xml::printed_note_sign(note, mark) {
                self.wavy_endpoint(
                    mark,
                    head.staff,
                    value(note, "voice").unwrap_or("1"),
                    pos,
                    end,
                );
            } else if matches!(name, "slide" | "glissando" | "hammer-on" | "pull-off")
                || name == "tremolo" && matches!(mark.attribute("type"), Some("start" | "stop"))
            {
                self.line_ordinal += 1;
                self.note_line_ordinals
                    .insert(mark.range().start, self.line_ordinal);
            }
        }
    }

    pub(super) fn note_line_ordinal(&self, node: Xml<'_, '_>) -> Option<usize> {
        self.note_line_ordinals.get(&node.range().start).copied()
    }

    pub(super) fn delay_octave(&mut self, node: Xml<'a, 'i>) {
        if let Some(endpoint) = self.endpoints.iter_mut().find(|row| row.node == node) {
            endpoint.after_graces = true;
        }
    }

    pub(super) fn finish(
        mut self,
        part: &str,
        lowest_staff: u16,
        names: &names::SourceNames<'_>,
        out: &mut Output,
    ) -> Result<()> {
        let join = |pos: Position, lengths: &[Rational]| {
            if lengths.get(pos.bar) == Some(&pos.at) {
                Position {
                    bar: pos.bar + 1,
                    at: Rational::ZERO,
                }
            } else {
                pos
            }
        };
        for (node, pos, staff) in self.pedal_glyphs.drain(..) {
            let glyph = node.attribute("smufl").expect("pedal glyph from XML");
            let mut matching = self.endpoints.iter().filter(|row| {
                row.node.has_tag_name("pedal")
                    && join(row.pos, &out.lengths) == join(pos, &out.lengths)
                    && staff.is_none_or(|staff| row.staff == staff)
                    && pedal_glyph_matches(glyph, row.node.attribute("type"))
            });
            if matching.next().is_none() || matching.next().is_some() {
                return Err(at(
                    node,
                    UNSUPPORTED_MUSICXML_PEDAL,
                    format!(
                        "The pedal sign {glyph} needs exactly one matching pedal start, stop or \
                     change at the same time. Add the matching mark or delete the sign"
                    ),
                ));
            }
        }
        self.endpoints.sort_by_key(|row| {
            let release = matches!(row.node.attribute("type"), Some("stop" | "discontinue"));
            (row.pos, !release, row.name.index, row.name.component)
        });
        let mut omitted = pedal_gap_endpoints(&self.endpoints, out)?;
        let lengths = std::mem::take(&mut out.lengths);
        omitted.extend(empty_lines(&self.endpoints, |pos| join(pos, &lengths), out));
        out.lengths = lengths;
        let mut pedal_releases = BTreeMap::<_, BTreeMap<_, usize>>::new();
        for row in self.endpoints.iter().filter(|row| {
            row.node.has_tag_name("pedal")
                && matches!(row.node.attribute("type"), Some("stop" | "discontinue"))
        }) {
            let lane = (
                row.node.attribute("number").unwrap_or("1"),
                row.staff,
                row.voice,
            );
            *pedal_releases
                .entry(lane)
                .or_default()
                .entry(join(row.pos, &out.lengths))
                .or_default() += 1;
        }
        let mut open = OpenLines::new();
        let mut other_starts = BTreeMap::<_, VecDeque<_>>::new();
        let mut other_stops = BTreeMap::<_, VecDeque<_>>::new();
        let mut completed = Vec::new();
        let mut releases = BTreeMap::<_, Xml<'_, '_>>::new();
        for (index, row) in self.endpoints.into_iter().enumerate() {
            if omitted.contains(&index) {
                continue;
            }
            let node = row.node;
            let name = node.tag_name().name();
            let key = (
                name,
                node.attribute("number").unwrap_or("1"),
                row.staff,
                row.voice,
            );
            let failure = line_error(node);
            match node.attribute("type") {
                Some("stop" | "discontinue") => {
                    let release = (key, join(row.pos, &out.lengths));
                    if let Some(alternatives) = other_stops.get_mut(&release) {
                        if let Some(start) = alternatives.pop_front() {
                            let same_written_stop =
                                releases.get(&release).copied().filter(|first| {
                                    row.authored.is_none()
                                        && xml::same_element(*first, node)
                                        && notation::placement(*first) == notation::placement(node)
                                });
                            if let Some(first) =
                                same_written_stop.filter(|_| alternatives.is_empty())
                            {
                                out.notices.push(xml::notice(
                                    first,
                                    SOURCE_REPAIRED,
                                    "Used the repeated stop signs here to end the matching lines",
                                ));
                            } else if same_written_stop.is_none() {
                                releases.remove(&release);
                            }
                            completed.push((start, row, Vec::new()));
                            continue;
                        }
                    }
                    if let Some(&previous) = releases.get(&release) {
                        if xml::same_element(previous, node)
                            && notation::placement(previous) == notation::placement(node)
                            && row.authored.is_none()
                        {
                            out.notices.push(xml::notice(
                                node,
                                SOURCE_REPAIRED,
                                "Kept one copy of the line ending here",
                            ));
                            continue;
                        }
                    }
                    let matched = open.contains_key(&key).then_some(key).or_else(|| {
                        let mut keys = open
                            .keys()
                            .filter(|candidate| (candidate.0, candidate.1) == (key.0, key.1));
                        let found = keys.next().copied();
                        if keys.next().is_none() {
                            found
                        } else {
                            None
                        }
                    });
                    if let Some(key) = matched {
                        let (start, changes) = open.remove(&key).expect("paired line");
                        if let Some(alternatives) = other_starts.remove(&key) {
                            other_stops.insert(release, alternatives);
                        }
                        if row.authored.is_none() {
                            releases.insert(release, row.node);
                        }
                        completed.push((start, row, changes));
                    } else if name == "wavy-line" {
                        out.notices.push(xml::notice(
                            node,
                            MUSICXML_DIRECTION_LOSS,
                            "Left out the end of a wavy line without a matching start",
                        ));
                    } else {
                        return Err(at(
                            node,
                            failure,
                            "This line ends here without a matching start. Check its number \
                             and mark where it starts",
                        ));
                    }
                }
                Some("change") => {
                    let (_, changes) = open.get_mut(&key).ok_or_else(|| {
                        at(
                            node,
                            failure,
                            "The pedal changes here but no matching pedal is down. Mark where it \
                             starts",
                        )
                    })?;
                    changes.push(row.pos);
                }
                Some("continue") => {}
                Some(
                    "start" | "sostenuto" | "resume" | "up" | "down" | "crescendo" | "diminuendo",
                ) => {
                    let cut = join(row.pos, &out.lengths);
                    let repeated = open.get(&key).is_some_and(|(earlier, changes)| {
                        changes.is_empty()
                            && row.authored.is_none()
                            && join(earlier.pos, &out.lengths) == cut
                            && xml::same_element(earlier.node, node)
                    });
                    if name == "pedal" && open.contains_key(&key) && !repeated {
                        let two_releases = pedal_releases
                            .get(&(key.1, key.2, key.3))
                            .and_then(|cuts| {
                                cuts.range((
                                    std::ops::Bound::Excluded(cut),
                                    std::ops::Bound::Unbounded,
                                ))
                                .next()
                            })
                            .is_some_and(|(_, &count)| count > 1);
                        let code = if two_releases {
                            OVERLAPPING_PEDAL_SPANS
                        } else {
                            failure
                        };
                        return Err(at(
                            node,
                            code,
                            format!(
                                "This pedal begins while the one from line {} has not ended",
                                xml::location(open[&key].0.node).0
                            ),
                        ));
                    }
                    if open.get(&key).is_some_and(|(earlier, _)| {
                        join(earlier.pos, &out.lengths) == cut
                            && earlier.node.attribute("type") == node.attribute("type")
                    }) {
                        if matches!(name, "bracket" | "dashes")
                            && row.label.is_some()
                            && row.label != open[&key].0.label
                        {
                            let others = other_starts.entry(key).or_default();
                            if !others
                                .iter()
                                .any(|other: &Endpoint<'_, '_>| other.label == row.label)
                            {
                                others.push_back(row);
                                continue;
                            }
                        }
                        out.notices.push(xml::notice(
                            node,
                            SOURCE_REPAIRED,
                            "Kept one copy of the line beginning here",
                        ));
                    } else if name == "wavy-line" && open.contains_key(&key) {
                        out.notices.push(xml::notice(
                            node,
                            MUSICXML_DIRECTION_LOSS,
                            "Left out the start of a wavy line that overlaps another in this \
                             voice",
                        ));
                    } else if let Some((earlier, _)) = open.insert(key, (row, Vec::new())) {
                        return Err(at(
                            node,
                            failure,
                            format!(
                                "The line with this number at line {} is still open. Mark its end \
                                 or use a different number here",
                                xml::location(earlier.node).0
                            ),
                        ));
                    }
                }
                _ => {
                    return Err(at(
                        node,
                        failure,
                        "This line has no recognized start, change or end. Check its type",
                    ))
                }
            }
        }
        for (_, (row, _)) in open {
            if matches!(
                row.node.tag_name().name(),
                "wedge" | "pedal" | "octave-shift"
            ) {
                return Err(at(
                    row.node,
                    line_error(row.node),
                    format!(
                        "This {} has no end. Add an end sign",
                        match row.node.tag_name().name() {
                            "wedge" => "crescendo or diminuendo",
                            "pedal" => "pedal line",
                            _ => "octave line",
                        }
                    ),
                ));
            }
            out.notices.push(xml::notice(
                row.node,
                SOURCE_REPAIRED,
                "Left out this line because it has no end",
            ));
        }
        let mut octave_starts: Vec<_> = completed
            .iter()
            .filter(|(start, _, _)| start.node.has_tag_name("octave-shift"))
            .map(|(start, _, _)| start.node.range().start)
            .collect();
        octave_starts.sort_unstable();
        for (start, stop, changes) in completed {
            let node = start.node;
            let name = node.tag_name().name();
            let kind = node.attribute("type").expect("paired direction");
            if name == "wavy-line" && xml::hidden(node) && xml::hidden(stop.node) {
                continue;
            }
            if start.pos >= stop.pos {
                if name == "pedal" {
                    return Err(at(
                        stop.node,
                        INVALID_PEDAL_SPAN,
                        "Place the pedal release after the pedal starts",
                    ));
                }
                out.notices.push(xml::notice(
                    stop.node,
                    SOURCE_REPAIRED,
                    "Left out a line that starts and ends at the same time",
                ));
                continue;
            }
            let from = routes::address(start.pos, &out.lengths, &mut out.measures, names);
            let to = routes::address(stop.pos, &out.lengths, &mut out.measures, names);
            let id = |number| {
                if let Some(authored) = start.authored {
                    return authored.to_owned();
                }
                let generated = match name {
                    "octave-shift" => format!("{part}-octave{number}"),
                    "bracket" | "dashes" | "wavy-line" => format!("{part}-line-endpoint{number}"),
                    _ => start.name.generated(part),
                };
                names.generated(generated)
            };
            let placement = placement(node)
                .or_else(|| start.label_node.and_then(source_side))
                .or_else(|| placement(stop.node));
            let color = node.attribute("color").map(str::to_owned);
            let line_type = node
                .attribute("line-type")
                .filter(|value| {
                    *value != "solid" || matches!(name, "bracket" | "dashes" | "wavy-line")
                })
                .map(|line| {
                    xml::vocabulary(
                        node,
                        "line type",
                        line,
                        INVALID_APPEARANCE_PROPERTIES,
                        line.parse(),
                    )
                })
                .transpose()?;
            let font = start
                .label_node
                .map(|node| inscription_font(&[node]))
                .transpose()?
                .flatten();
            let has_style =
                placement.is_some() || color.is_some() || line_type.is_some() || font.is_some();
            let scope = Some(if start.staff_written {
                staff(part, start.staff, names)
            } else {
                part.into()
            });
            if name == "pedal" {
                let bracket = kind == "resume" || node.attribute("line") == Some("yes");
                let sign = node
                    .attribute("sign")
                    .map_or(!bracket, |value| value == "yes");
                let style = match (sign, bracket) {
                    (true, true) => PedalStyle::SignBracket,
                    (true, false) => PedalStyle::Sign,
                    (false, true) => PedalStyle::Bracket,
                    (false, false) => {
                        return Err(at(
                            node,
                            UNSUPPORTED_MUSICXML_PEDAL,
                            "Print a pedal sign or a bracket here",
                        ));
                    }
                };
                let stop_line = stop.node.attribute("line") == Some("yes");
                let stop_sign = stop
                    .node
                    .attribute("sign")
                    .map_or(!stop_line, |value| value == "yes");
                let hook_without_sign = style == PedalStyle::SignBracket
                    && stop.node.attribute("type") == Some("stop")
                    && stop_line
                    && !stop_sign;
                if hook_without_sign {
                    out.notices.push(xml::notice(
                        stop.node,
                        MUSICXML_PEDAL_SIGN_LOSS,
                        "MuJSON cannot print just an end hook on a pedal line with text. Remove \
                         the text or change the end of the line",
                    ));
                }
                let release_prints = stop.node.attribute("type") != Some("discontinue")
                    && (stop_sign || stop_line)
                    && !hook_without_sign;
                let release = (!release_prints
                    || stop.node.has_attribute("sign")
                    || stop.node.has_attribute("line"))
                .then_some(release_prints);
                let staff_override = start.staff_written && start.staff != lowest_staff;
                let keep_pedal_form = node.has_attribute("line")
                    || node.has_attribute("sign")
                    || style != PedalStyle::Sign;
                let style_needed =
                    keep_pedal_form || release.is_some() || placement == Some(Placement::Above);
                let stop_color = stop
                    .node
                    .attribute("color")
                    .filter(|_| release_prints)
                    .map(str::to_owned);
                let changes: Vec<_> = changes
                    .iter()
                    .map(|pos| PedalChange {
                        id: None,
                        at: routes::address(*pos, &out.lengths, &mut out.measures, names),
                    })
                    .collect();
                let named = style_needed
                    || staff_override
                    || start.authored.is_some()
                    || color.is_some()
                    || stop_color.is_some();
                let id = named.then(|| id(0));
                out.origins.push(
                    &mut out.spans.pedal,
                    "/music/spans/pedal",
                    Pedal {
                        id: id.clone(),
                        from,
                        to,
                        kind: if kind == "sostenuto" {
                            PedalKind::Sostenuto
                        } else {
                            PedalKind::Damper
                        },
                        part: part.into(),
                        after_graces: None,
                        changes: (!changes.is_empty()).then_some(changes),
                    },
                    |row| row.id.as_deref(),
                    node,
                );
                if style_needed {
                    push(
                        &mut out.appearance.pedal,
                        PedalAppearance {
                            of: id.clone().expect("pedal appearance has a name"),
                            enclosure: None,
                            placement,
                            style: keep_pedal_form.then_some(style),
                            print_release: release,
                            color: None,
                            size: None,
                            font: None,
                        },
                    );
                }
                for (end, ink) in [
                    (SpanEndpoint::Start, color),
                    (SpanEndpoint::End, stop_color),
                ] {
                    if let Some(color) = ink {
                        push(
                            &mut out.appearance.span_end,
                            SpanEndStyle {
                                of: id.clone().expect("pedal endpoint appearance has a name"),
                                end,
                                color: Some(color),
                                size: None,
                                line_end: None,
                            },
                        );
                    }
                }
                if staff_override {
                    push(
                        &mut out.appearance.display_staff,
                        DisplayStaff {
                            of: id.expect("staff override has a name"),
                            staff: staff(part, start.staff, names),
                        },
                    );
                }
                continue;
            }
            let line_type = line_type.or(match name {
                "dashes" => Some(LineType::Dashed),
                "wavy-line" => Some(LineType::Wavy),
                _ => None,
            });
            let end_style = node.attribute("line-end").filter(|end| *end != "none");
            let stop_style = stop.node.attribute("line-end").filter(|end| *end != "none");
            let display_staff = name == "wedge" && start.staff != 1 && !start.staff_scope;
            let niente = node.attribute("niente") == Some("yes")
                || stop.node.attribute("niente") == Some("yes");
            let named = start.authored.is_some()
                || display_staff
                || has_style
                || line_type.is_some()
                || end_style.is_some()
                || stop_style.is_some();
            let ordinal = match name {
                "octave-shift" => {
                    octave_starts
                        .binary_search(&node.range().start)
                        .expect("paired octave start")
                        + 1
                }
                "bracket" | "dashes" | "wavy-line" => start.line_ordinal,
                _ => 0,
            };
            let id = named.then(|| id(ordinal));
            match name {
                "wedge" => out.origins.push(
                    &mut out.spans.hairpin,
                    "/music/spans/hairpin",
                    Hairpin {
                        id: id.clone(),
                        from,
                        to,
                        kind: kind.parse().expect("supported wedge kind"),
                        scope: Some(if start.staff_scope {
                            staff(part, start.staff, names)
                        } else {
                            part.into()
                        }),
                        times: start.times,
                        of: None,
                        niente: niente.then_some(true),
                    },
                    |row| row.id.as_deref(),
                    node,
                ),
                "octave-shift" => {
                    let sign = match (kind, node.attribute("size").unwrap_or("8")) {
                        ("down", "8") => "8va",
                        ("up", "8") => "8vb",
                        ("down", "15") => "15ma",
                        ("up", "15") => "15mb",
                        ("down", "22") => "22ma",
                        ("up", "22") => "22mb",
                        _ => {
                            return Err(at(
                                node,
                                UNSUPPORTED_MUSICXML_OCTAVE_LINE,
                                "MuJSON cannot print this octave shift. Check the direction and \
                                 the number of octaves",
                            ));
                        }
                    };
                    out.origins.push(
                        &mut out.spans.octave_line,
                        "/music/spans/octave_line",
                        OctaveLine {
                            id: id.clone(),
                            from,
                            to,
                            sign: sign.into(),
                            staff: staff(part, start.staff, names),
                            after_graces: start.after_graces.then_some(true),
                        },
                        |row| row.id.as_deref(),
                        node,
                    );
                }
                "bracket" | "dashes" | "wavy-line" => {
                    out.origins.push(
                        &mut out.spans.line,
                        "/music/spans/line",
                        Line {
                            id: id.clone(),
                            from,
                            to,
                            scope,
                            text: start.label,
                        },
                        |row| row.id.as_deref(),
                        node,
                    );
                    if name == "wavy-line" {
                        if let Some(owner) = [node, stop.node]
                            .into_iter()
                            .find(|&mark| xml::hidden(mark))
                            .and_then(|mark| mark.ancestors().find(|row| row.has_tag_name("note")))
                        {
                            out.notices.push(xml::notice(
                                owner,
                                SOURCE_REPAIRED,
                                "Kept the printed line where the hidden note begins",
                            ));
                        }
                    }
                }
                _ => unreachable!("admitted directions"),
            }
            if has_style || line_type.is_some() {
                let mut style = span_style(
                    id.clone().expect("span appearance has a name"),
                    placement,
                    color,
                    line_type,
                );
                style.font = font;
                push(&mut out.appearance.span, style);
            }
            for (end, style) in [
                (SpanEndpoint::Start, end_style),
                (SpanEndpoint::End, stop_style),
            ] {
                if let Some(style) = style {
                    push(
                        &mut out.appearance.span_end,
                        SpanEndStyle {
                            of: id.clone().expect("end appearance has a name"),
                            end,
                            color: None,
                            size: None,
                            line_end: Some(xml::vocabulary(
                                if end == SpanEndpoint::Start {
                                    node
                                } else {
                                    stop.node
                                },
                                "line end",
                                style,
                                INVALID_APPEARANCE_PROPERTIES,
                                style.parse(),
                            )?),
                        },
                    );
                }
            }
            if display_staff {
                push(
                    &mut out.appearance.display_staff,
                    DisplayStaff {
                        of: id.expect("staff override has a name"),
                        staff: staff(part, start.staff, names),
                    },
                );
            }
        }
        Ok(())
    }
}

pub(super) fn inscription_font(runs: &[Xml<'_, '_>]) -> Result<Option<Font>> {
    let first = runs[0];
    let common = |name| {
        let value = word_attribute(first, name)?;
        runs.iter()
            .all(|&node| word_attribute(node, name) == Some(value))
            .then_some(value)
    };
    let style = if runs.iter().any(|run| run.has_tag_name("metronome")) {
        common("font-style")
    } else {
        inscription_emphasis(runs, "font-style")
    }
    .map(str::to_owned);
    let weight = if runs.iter().any(|run| run.has_tag_name("metronome")) {
        common("font-weight")
    } else {
        inscription_emphasis(runs, "font-weight")
    }
    .map(str::to_owned);
    let size = inscription_size(runs)
        .map(|raw| presentation::font_size(first, raw))
        .transpose()?;
    Ok(
        (style.is_some() || weight.is_some() || size.is_some()).then_some(Font {
            style,
            weight,
            size,
        }),
    )
}

fn inscription_size<'a>(runs: &[Xml<'a, '_>]) -> Option<&'a str> {
    let metronome = runs.iter().any(|run| run.has_tag_name("metronome"));
    let mut ink = runs.iter().copied().filter(|run| {
        metronome
            || !run.has_tag_name("words")
            || run.text().is_some()
            || run.has_attribute("font-size")
    });
    let size = word_attribute(ink.next()?, "font-size")?;
    ink.all(|run| word_attribute(run, "font-size") == Some(size))
        .then_some(size)
}

fn inscription_glyph(run: Xml<'_, '_>) -> bool {
    matches!(
        run.tag_name().name(),
        "symbol" | "other-direction" | "metronome"
    ) || run.text().is_some_and(|text| {
        let text = text.trim();
        !text.is_empty() && text.chars().all(mujson_core::interop::is_private_use)
    })
}

fn inscription_emphasis<'a>(runs: &[Xml<'a, '_>], name: &str) -> Option<&'a str> {
    let is_text = |run: &Xml<'_, '_>| {
        !inscription_glyph(*run) && run.text().is_some_and(|raw| !raw.is_empty())
    };
    let has_text = runs.iter().any(is_text);
    let mut applicable = runs.iter().copied().filter(|run| !has_text || is_text(run));
    let value = word_attribute(applicable.next()?, name)?;
    applicable
        .all(|run| word_attribute(run, name) == Some(value))
        .then_some(value)
}

fn source_y(node: Xml<'_, '_>) -> Option<f64> {
    let tenths = |value: &str| value.trim().parse::<f64>().ok();
    let y = tenths(node.attribute("default-y")?)?
        + tenths(node.attribute("relative-y").unwrap_or("0"))?;
    y.is_finite().then_some(y)
}

fn source_side(node: Xml<'_, '_>) -> Option<Placement> {
    let y = source_y(node)?;
    if y > 0.0 {
        Some(Placement::Above)
    } else if y < -40.0 {
        Some(Placement::Below)
    } else {
        None
    }
}

fn direction_style(
    of: impl FnOnce() -> String,
    node: Xml<'_, '_>,
    emphasis: bool,
    font: Option<Font>,
    infer_side: bool,
) -> Result<Option<DirectionStyle>> {
    let placement = placement(node).or_else(|| infer_side.then(|| source_side(node)).flatten());
    let color = xml::formatted(node, "color").map(str::to_owned);
    let alignment = xml::formatted(node, "halign")
        .or_else(|| xml::formatted(node, "justify"))
        .map(str::to_owned);
    let enclosure = xml::formatted(node, "enclosure")
        .or_else(|| node.has_tag_name("rehearsal").then_some("square"))
        .filter(|value| *value != "none")
        .map(str::to_owned);
    let language = node
        .attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
        .map(str::to_owned);
    let font = if font.is_some() {
        font
    } else if node.has_tag_name("words") && emphasis {
        inscription_font(&[node])?
    } else {
        presentation::font(node, emphasis)?
    };
    let bracketed = if node.attribute("parentheses") == Some("yes") {
        Some("round".into())
    } else {
        None
    };
    Ok((placement.is_some()
        || color.is_some()
        || alignment.is_some()
        || enclosure.is_some()
        || language.is_some()
        || font.is_some()
        || bracketed.is_some())
    .then(|| DirectionStyle {
        of: of(),
        order: None,
        alignment,
        bracketed,
        enclosure,
        language,
        placement,
        color,
        size: None,
        font,
    }))
}

const COORDINATES: [&str; 4] = ["default-x", "default-y", "relative-x", "relative-y"];

/// The sign that a word in a figure of figured bass stands for. Strokes through the number are
/// characters that combine with it.
fn figure_sign(raw: &str, over_number: bool) -> String {
    match raw {
        "sharp" => "♯",
        "flat" => "♭",
        "natural" => "♮",
        "double-sharp" => "𝄪",
        "sharp-sharp" => "♯♯",
        "flat-flat" | "double-flat" => "𝄫",
        "plus" | "cross" => "+",
        "slash" if over_number => "\u{338}",
        "slash" => "/",
        "back-slash" | "backslash" if over_number => "\u{20e5}",
        "back-slash" | "backslash" => "\\",
        "vertical" if over_number => "\u{20d2}",
        "vertical" => "|",
        other => other,
    }
    .into()
}

fn word_groups<'a, 'i>(words: &[Xml<'a, 'i>]) -> Vec<Vec<Xml<'a, 'i>>> {
    let absolute =
        |node: Xml<'_, '_>| node.has_attribute("default-x") || node.has_attribute("default-y");
    let mut groups: Vec<Vec<Xml<'a, 'i>>> = Vec::new();
    for &word in words {
        if let Some(group) = groups.last_mut() {
            let last = *group.last().expect("nonempty words");
            let ink = last.text().unwrap_or("");
            let adjacent = last.next_siblings().skip(1).find(|node| node.is_element());
            if adjacent == Some(word)
                && !absolute(word)
                && (!absolute(last)
                    || matches!(ink.trim(), "(" | "[" | "{")
                    || ink.ends_with(char::is_whitespace)
                    || word
                        .text()
                        .is_some_and(|text| text.starts_with(char::is_whitespace)))
            {
                group.push(word);
                continue;
            }
        }
        groups.push(vec![word]);
    }
    groups
}

fn inscription_text(
    runs: &[Xml<'_, '_>],
    metronome: Option<(Xml<'_, '_>, Option<&str>)>,
) -> Result<String> {
    let common = |name| {
        if metronome.is_none() {
            return inscription_emphasis(runs, name);
        }
        let has_text = runs
            .iter()
            .any(|row| row.text().is_some_and(|raw| !raw.is_empty()));
        let mut applicable = runs
            .iter()
            .copied()
            .filter(|row| !has_text || row.text().is_some_and(|raw| !raw.is_empty()));
        let value = word_attribute(applicable.next()?, name)?;
        applicable
            .all(|row| word_attribute(row, name) == Some(value))
            .then_some(value)
    };
    let common_style = common("font-style");
    let common_weight = common("font-weight");
    let mut text = PrintedText::default();
    for (index, &run) in runs.iter().enumerate() {
        let bracketed = runs.len() > 1 && run.attribute("parentheses") == Some("yes");
        let (open, close) = if bracketed { ("(", ")") } else { ("", "") };
        if let Some((_, label)) = metronome.filter(|(row, _)| *row == run) {
            text.push_text(open, Emphasis::Plain);
            if let Some(label) = label {
                let label =
                    PrintedText::parse(label).map_err(|error| at(run, error.code, error.reason))?;
                for part in label.runs() {
                    text.push_run(part);
                }
            } else {
                text.push_run(&PrintRun::Auto);
            }
            text.push_text(close, Emphasis::Plain);
            continue;
        }
        let raw = run.text().unwrap_or("");
        if run.has_tag_name("symbol") || run.has_tag_name("other-direction") {
            let name = run.attribute("smufl").unwrap_or(raw.trim());
            let glyph = mujson_core::printed_glyph(name).ok_or_else(|| {
                at(
                    run,
                    UNKNOWN_PRINTED_GLYPH,
                    format!(
                        "MuJSON does not recognize the music symbol {name:?}. Check its SMuFL name"
                    ),
                )
            })?;
            text.push_text(open, Emphasis::Plain);
            text.push_glyph(glyph);
            text.push_text(close, Emphasis::Plain);
            continue;
        }
        let ink = raw.trim();
        let start = raw.len() - raw.trim_start().len();
        let beside_mark = |index: Option<usize>| {
            index
                .and_then(|index| runs.get(index))
                .is_some_and(|row| !row.has_tag_name("words"))
        };
        let left = beside_mark(index.checked_sub(1));
        let right = beside_mark(Some(index + 1));
        if ink.is_empty() {
            let blank = if (left || right) && (raw.is_empty() || raw.contains(['\n', '\r'])) {
                " "
            } else {
                raw
            };
            text.push_text(blank, Emphasis::Plain);
            continue;
        }
        fn spacing(blanks: &str, beside: bool, delimiter: bool) -> &str {
            if beside && (blanks.is_empty() || blanks.contains(['\n', '\r'])) {
                if delimiter {
                    ""
                } else {
                    " "
                }
            } else {
                blanks
            }
        }
        let bold =
            word_attribute(run, "font-weight") == Some("bold") && common_weight != Some("bold");
        let italic =
            word_attribute(run, "font-style") == Some("italic") && common_style != Some("italic");
        let emphasis = match (bold, italic) {
            (true, true) => Emphasis::BoldItalic,
            (true, false) => Emphasis::Bold,
            (false, true) => Emphasis::Italic,
            (false, false) => Emphasis::Plain,
        };
        text.push_text(
            spacing(
                &raw[..start],
                left && (metronome.is_some() || !raw[..start].is_empty()),
                ink.starts_with([')', ']', '}']),
            ),
            Emphasis::Plain,
        );
        text.push_text(open, Emphasis::Plain);
        presentation::append(&mut text, ink, emphasis);
        text.push_text(close, Emphasis::Plain);
        text.push_text(
            spacing(
                &raw[start + ink.len()..],
                right && (metronome.is_some() || raw.len() > start + ink.len()),
                ink.ends_with(['(', '[', '{']),
            ),
            Emphasis::Plain,
        );
    }
    Ok(text.tidy().to_string())
}

fn inscription_style(
    of: impl FnOnce() -> String,
    runs: &[Xml<'_, '_>],
    notices: &mut Vec<mujson_core::Diagnostic>,
) -> Result<Option<DirectionStyle>> {
    if let [word] = runs {
        return direction_style(of, *word, true, None, true);
    }
    let font = inscription_font(runs)?;
    let first = runs[0];
    let placement = placement(first).or_else(|| source_side(first));
    let common = |name| {
        let value = word_attribute(first, name)?;
        runs.iter()
            .all(|&row| word_attribute(row, name) == Some(value))
            .then_some(value)
    };
    let color = common("color").map(str::to_owned);
    let alignment = common("halign")
        .or_else(|| common("justify"))
        .map(str::to_owned);
    let enclosure = common("enclosure")
        .filter(|shape| *shape != "none")
        .map(str::to_owned);
    for &run in runs {
        let partial_style = (run.has_attribute("font-size") && inscription_size(runs).is_none())
            || ["color", "halign", "justify", "font-family", "enclosure"]
                .iter()
                .any(|&attr| run.has_attribute(attr) && common(attr).is_none());
        if partial_style
            || ["letter-spacing", "line-height", "rotation"]
                .iter()
                .any(|&attr| run.has_attribute(attr))
        {
            notices.push(xml::notice(
                run,
                MUSICXML_PRINTED_RUN_STYLE_LOSS,
                "MuJSON uses one style for this text. Left out the separate style of these words",
            ));
        }
    }
    Ok((font.is_some()
        || placement.is_some()
        || color.is_some()
        || alignment.is_some()
        || enclosure.is_some())
    .then(|| DirectionStyle {
        font,
        placement,
        of: of(),
        order: None,
        alignment,
        bracketed: None,
        enclosure,
        language: None,
        color,
        size: None,
    }))
}

fn beat_inscription(beat: &str) -> String {
    let value = beat.trim_end_matches('.');
    let glyph = match value {
        "breve" => "metNoteDoubleWhole",
        "1" => "metNoteWhole",
        "2" => "metNoteHalfUp",
        "4" => "metNoteQuarterUp",
        "8" => "metNote8thUp",
        "16" => "metNote16thUp",
        "32" => "metNote32ndUp",
        "64" => "metNote64thUp",
        "128" => "metNote128thUp",
        "256" => "metNote256thUp",
        "512" => "metNote512thUp",
        "1024" => "metNote1024thUp",
        _ => return xml::text(value),
    };
    format!(
        "${{{glyph}}}{}",
        "${metAugmentationDot}".repeat(beat.len() - value.len())
    )
}

fn valid_unmeasured_rate(raw: &str) -> bool {
    let positive = |value: &str| {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    let raw = raw.strip_prefix("c. ").unwrap_or(raw);
    if let Some((low, high)) = raw.split_once('–') {
        positive(low)
            .zip(positive(high))
            .is_some_and(|(low, high)| low < high)
    } else {
        positive(raw).is_some()
    }
}

/// Spell out a beat inferred from playback so a player need not know the file notation.
fn beat_name(unit: &str) -> String {
    let sign = unit.trim_end_matches('.');
    let dots = match unit.len() - sign.len() {
        0 => "",
        1 => "dotted ",
        _ => "double-dotted ",
    };
    let value = match sign {
        "breve" => "breve",
        "1" => "whole note",
        "2" => "half note",
        "4" => "quarter note",
        "8" if dots.is_empty() => return "an eighth note".to_owned(),
        "8" => "eighth note",
        "16" => "sixteenth note",
        "32" => "thirty-second note",
        "64" => "sixty-fourth note",
        _ => return unit.to_owned(),
    };
    format!("a {dots}{value}")
}

/// The beat, with its dots, for which a metronome mark says the tempo of its sound element.
fn beat_of_tempo(metronome: Xml<'_, '_>, sound: Option<Xml<'_, '_>>) -> Option<String> {
    let code = INVALID_MUSICXML_DIRECTION;
    let sound = sound?;
    let quarters = xml::decimal_value(sound, sound.attribute("tempo")?, code).ok()?;
    let rate = xml::decimal(child(metronome, "per-minute")?, code).ok()?;
    let beat = quarters.checked_div(rate).ok()?;
    let mut units = ["breve", "1", "2", "4", "8", "16", "32", "64"]
        .into_iter()
        .flat_map(|unit| (0..=2).map(move |dots| (unit, dots)));
    let (unit, dots) = units
        .find(|&(unit, dots)| mujson_core::written_value_duration(unit, dots) == Some(beat))?;
    Some(format!("{unit}{}", ".".repeat(usize::from(dots))))
}

impl<'a, 'i> PartReader<'a, 'i, '_> {
    pub(super) fn finish_voice_dynamics(
        &mut self,
        homes: &BTreeMap<&str, (String, u16)>,
        out: &mut Output,
    ) {
        for row in std::mem::take(&mut self.voice_dynamics) {
            let Some((voice, home)) = homes.get(row.source_voice) else {
                continue;
            };
            let dynamic = &mut out.measures[row.bar]
                .directions
                .as_mut()
                .expect("dynamic directions")
                .dynamic
                .as_mut()
                .expect("dynamic records")[row.index];
            dynamic.scope = Some(voice.clone());
            if row.staff != *home {
                let of = dynamic
                    .id
                    .get_or_insert_with(|| {
                        self.source_names.generated(row.name.generated(&self.id))
                    })
                    .clone();
                push(
                    &mut out.appearance.display_staff,
                    DisplayStaff {
                        of,
                        staff: staff(&self.id, row.staff, self.source_names),
                    },
                );
            }
        }
    }

    pub(super) fn finish_dynamic_scope(&mut self, bar: usize, out: &mut Output) {
        let claims = std::mem::take(&mut self.dynamic_claims.0);
        let mut cuts = BTreeMap::<_, BTreeMap<_, Vec<_>>>::new();
        for ((cut, staff, voice), rows) in claims {
            for row in rows {
                let wedge = matches!(row.target, DynamicTarget::Wedge(_));
                cuts.entry((cut, wedge))
                    .or_default()
                    .entry((staff, voice))
                    .or_insert_with(Vec::new)
                    .push(row);
            }
        }
        for lanes in cuts.into_values() {
            let by_staff: Vec<_> = lanes
                .iter()
                .filter(|((_, voice), _)| voice.is_none())
                .collect();
            let split = by_staff.len() == usize::from(self.staves) && by_staff.len() > 1 && {
                let mut ink = by_staff.iter().map(|(_, rows)| {
                    rows.iter()
                        .map(|row| row.ink.as_str())
                        .collect::<BTreeSet<_>>()
                });
                let first = ink.next().expect("simultaneous staves");
                let mut rows = by_staff.iter().flat_map(|(_, rows)| *rows);
                let first_passes = &rows.next().expect("staff has signs").passes;
                rows.all(|row| &row.passes == first_passes) && ink.any(|other| other != first)
            };
            let mut levels = BTreeMap::<_, BTreeSet<_>>::new();
            for ((staff, _), claims) in &lanes {
                levels
                    .entry(*staff)
                    .or_default()
                    .extend(claims.iter().filter_map(|claim| claim.level.clone()));
            }
            for ((staff_number, voice), rows) in lanes {
                let staff_scope = split && voice.is_none();
                for claim in rows {
                    if staff_scope {
                        out.notices.push(xml::notice(
                            claim.node,
                            STAFF_DYNAMIC_SCOPE_PROVEN,
                            "The staves have different dynamics at the same time. Applied each \
                             one to its own staff",
                        ));
                    }
                    match claim.target {
                        DynamicTarget::Wedge(index) => {
                            self.direction_lines.endpoints[index].staff_scope = staff_scope
                        }
                        DynamicTarget::Point(index, name) => {
                            if let Some(source_voice) =
                                voice.filter(|_| levels[&staff_number].len() > 1)
                            {
                                self.voice_dynamics.push(VoiceDynamic {
                                    bar,
                                    index,
                                    source_voice,
                                    staff: staff_number,
                                    name,
                                });
                                continue;
                            }
                            let dynamic = &mut out.measures[bar]
                                .directions
                                .as_mut()
                                .expect("dynamic direction")
                                .dynamic
                                .as_mut()
                                .expect("dynamic record")[index];
                            if staff_scope {
                                dynamic.scope =
                                    Some(staff(&self.id, staff_number, self.source_names));
                            } else if staff_number > 1 {
                                let id = dynamic.id.get_or_insert_with(|| {
                                    self.source_names.generated(name.generated(&self.id))
                                });
                                out.origins.name_record(
                                    &format!("/music/measures/{bar}/directions/dynamic/{index}"),
                                    id,
                                );
                                push(
                                    &mut out.appearance.display_staff,
                                    DisplayStaff {
                                        of: id.clone(),
                                        staff: staff(&self.id, staff_number, self.source_names),
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn reserve_sound_ordinal(&mut self, node: Xml<'_, '_>) {
        if node.attributes().any(|attr| {
            matches!(
                attr.name(),
                "dynamics"
                    | "tempo"
                    | "time-only"
                    | "segno"
                    | "coda"
                    | "fine"
                    | "dacapo"
                    | "dalsegno"
                    | "tocoda"
                    | "forward-repeat"
            )
        }) {
            self.direction_ordinal += 1;
        }
    }

    pub(super) fn note_dynamic(
        &mut self,
        node: Xml<'a, 'i>,
        pos: Position,
        voice: &'a str,
        staff: u16,
        out: &mut Output,
    ) -> Result<()> {
        for row in notation::notations(node)
            .filter(|row| row.has_tag_name("dynamics") && !xml::hidden(*row))
        {
            if elements(row).next().is_none() {
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_HIDDEN_DYNAMIC_TEXT_OMITTED,
                    "Left out an empty dynamic marking",
                ));
                continue;
            }
            let (value, text) = dynamics::read(row, &mut out.notices)?;
            let Some(value) = value else { continue };
            self.direction_ordinal += 1;
            let name = DirectionName {
                index: self.direction_ordinal,
                component: 0,
                tempo: false,
            };
            let id = || {
                self.source_names
                    .authored(row)
                    .map(str::to_owned)
                    .unwrap_or_else(|| self.source_names.generated(name.generated(&self.id)))
            };
            let style = direction_style(id, row, true, dynamics::font(row, false)?, true)?;
            let dynamics = &mut out.measures[pos.bar]
                .directions
                .get_or_insert_with(Directions::default)
                .dynamic;
            self.voice_dynamics.push(VoiceDynamic {
                bar: pos.bar,
                index: dynamics.as_ref().map_or(0, Vec::len),
                source_voice: voice,
                staff,
                name,
            });
            out.origins.push(
                dynamics,
                &format!("/music/measures/{}/directions/dynamic", pos.bar),
                Dynamic {
                    id: style
                        .as_ref()
                        .map(|style| style.of.clone())
                        .or_else(|| self.source_names.authored(row).map(str::to_owned)),
                    return_to: None,
                    at: local(pos.at),
                    scope: Some(self.id.clone()),
                    value: Some(value),
                    text,
                    times: None,
                    of: None,
                },
                |row| row.id.as_deref(),
                row,
            );
            if let Some(style) = style {
                push(&mut out.appearance.direction, style);
            }
        }
        Ok(())
    }

    fn offset(&self, node: Xml<'_, '_>, pos: Position, out: &mut Output) -> Result<Position> {
        let Some(offset) = child(node, "offset") else {
            return Ok(pos);
        };
        let ticks = xml::decimal(offset, INVALID_DIRECTION_POSITION)?;
        let divisions = Rational::new(i64::from(self.divisions), 1).expect("integer");
        let offset = ticks
            .checked_div(divisions)
            .map_err(|error| at(offset, INVALID_DIRECTION_POSITION, error))?;
        let (conversion, certain) = self.meters.conversion(self.part_index, pos.bar);
        if !certain && offset != Rational::ZERO {
            out.notices.push(xml::notice(
                node,
                COMMON_TIME_SIGNATURE_CHOSEN,
                "The parts have different time signatures and the offset could be read in either \
                 of two ways. Used the time signature of this measure",
            ));
        }
        let offset = xml::mul(node, offset, conversion)?;
        let at_pos = xml::add(node, pos.at, offset)?;
        if at_pos < Rational::ZERO {
            return Err(at(
                node,
                INVALID_DIRECTION_POSITION,
                "This direction falls before the start of the measure. Check its offset",
            ));
        }
        Ok(Position { at: at_pos, ..pos })
    }

    pub(super) fn direction(
        &mut self,
        node: Xml<'a, 'i>,
        pos: Position,
        out: &mut Output,
    ) -> Result<()> {
        let pos = self.offset(node, pos, out)?;
        let staff_number = context::staff_number(node, value(node, "staff"))?;
        if staff_number > self.staves {
            return Err(at(
                node,
                INVALID_MUSICXML_STAFF,
                "This direction names a staff that this part does not have. Check the staff \
                 number",
            ));
        }
        let mut source = Vec::new();
        let mut blank = false;
        for group in children(node, "direction-type") {
            let mut rows = elements(group).peekable();
            if rows.peek().is_none() {
                blank = true;
                out.notices.push(xml::notice(
                    group,
                    MUSICXML_PRINTED_BLANK_RUN,
                    "Left out an empty direction because it has no sign to print",
                ));
            }
            source.extend(rows);
        }
        let mut words = Vec::new();
        let mut line = Vec::new();
        let mut others = Vec::new();
        let mut visible = Vec::new();
        for row in source.iter().copied() {
            let blank = match row.tag_name().name() {
                "words" => xml::blank_run(row, true),
                "rehearsal" | "other-direction" => xml::blank_run(row, false),
                "dynamics" => elements(row).next().is_none(),
                _ => false,
            };
            if xml::hidden(row) || blank {
                let code = match row.tag_name().name() {
                    "pedal" => UNPRINTED_PEDAL_DROPPED,
                    "metronome" => MUSICXML_METRONOME_PRINT_HIDDEN,
                    "dynamics" => MUSICXML_HIDDEN_DYNAMIC_TEXT_OMITTED,
                    _ => MUSICXML_PRINTED_BLANK_RUN,
                };
                out.notices
                    .push(xml::notice(row, code, "Left out an unprinted direction"));
                continue;
            }
            if row.has_tag_name("octave-shift") && self.tablatures.has(staff_number) {
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_TABLATURE_LOSS,
                    "A tablature has no octave lines; this one was left out",
                ));
                continue;
            }
            visible.push(row);
            match row.tag_name().name() {
                "words" | "symbol" => words.push(row),
                "wedge" | "pedal" | "octave-shift" | "dashes" | "bracket" => line.push(row),
                _ => others.push(row),
            }
        }
        let tempo = others.iter().any(|row| row.has_tag_name("metronome"));
        out.words_candidates
            .extend(words.iter().filter_map(|&words| {
                crate::notices::WordsCandidate::read(
                    words,
                    self.part_index,
                    pos,
                    child(node, "staff").map(|_| staff_number),
                )
            }));
        let standalone_octaves = child(node, "sound").is_none()
            && !source.is_empty()
            && source.iter().all(|row| row.has_tag_name("octave-shift"));
        if !standalone_octaves {
            self.direction_ordinal += 1;
        }
        let ordinal = self.direction_ordinal;
        let sound = child(node, "sound");
        if let Some(sound) = sound {
            self.reserve_sound_ordinal(sound);
        }
        let name = |row, joined| DirectionName {
            index: ordinal,
            component: if joined {
                0
            } else {
                source.iter().position(|&child| child == row).unwrap_or(0)
            },
            tempo,
        };
        let route_staff = (self.part_index != 0 || staff_number != 1)
            .then(|| staff(&self.id, staff_number, self.source_names));
        if self.routes.direction(
            node,
            pos,
            &words,
            &others,
            route_staff,
            self.source_names.authored(node),
        )? {
            return Ok(());
        }
        if source.is_empty() {
            if blank {
                return Ok(());
            }
            return Err(at(
                node,
                INVALID_MUSICXML_DIRECTION,
                "This direction has no sign to print and gives no repeat or jump. Add the missing \
                 sign or playback instruction",
            ));
        }
        let joined_metronome = others
            .iter()
            .copied()
            .find(|row| row.has_tag_name("metronome"))
            .filter(|&metro| {
                !words.is_empty()
                    && visible.iter().all(|&row| {
                        row == metro
                            || row.has_tag_name("words")
                                && COORDINATES.iter().all(|&attr| {
                                    row.attribute(attr)
                                        .zip(metro.attribute(attr))
                                        .is_none_or(|(word, mark)| word == mark)
                                })
                    })
            });
        let mut inscriptions = word_groups(&words);
        let passes = sound
            .and_then(|row| row.attribute("time-only"))
            .map(|raw| routes::passes(node, raw))
            .transpose()?;
        let voice = value(node, "voice");
        for row in &line {
            let label = if matches!(row.tag_name().name(), "dashes" | "bracket")
                && row.attribute("type") == Some("start")
            {
                let position = row.range().start;
                let prior = inscriptions
                    .iter()
                    .rposition(|group| group[0].range().start < position);
                prior
                    .or_else(|| (!inscriptions.is_empty()).then_some(0))
                    .map(|index| inscriptions.remove(index))
            } else {
                None
            };
            let label_node = label
                .as_ref()
                .and_then(|runs| (runs.len() == 1).then(|| runs[0]));
            let label = label
                .as_deref()
                .map(|runs| inscription_text(runs, None))
                .transpose()?;
            let endpoint = self.direction_lines.observe(Endpoint {
                node: *row,
                pos,
                staff: staff_number,
                staff_written: child(node, "staff").is_some(),
                label,
                label_node,
                line_ordinal: 0,
                name: name(*row, false),
                authored: self.source_names.authored(*row).or_else(|| {
                    (name(*row, false).component == 0)
                        .then(|| self.source_names.authored(node))
                        .flatten()
                }),
                times: passes.clone(),
                staff_scope: false,
                after_graces: false,
                voice: None,
            });
            if row.has_tag_name("wedge") {
                if let Some(ink @ ("crescendo" | "diminuendo")) = row.attribute("type") {
                    self.dynamic_claims.observe(
                        (pos.at, staff_number, voice),
                        DynamicClaim {
                            node: *row,
                            level: None,
                            ink: ink.into(),
                            passes: passes.clone(),
                            target: DynamicTarget::Wedge(endpoint),
                        },
                    )?;
                }
            }
        }
        let authored = |row| {
            self.source_names.authored(row).or_else(|| {
                (name(row, joined_metronome == Some(row)).component == 0)
                    .then(|| self.source_names.authored(node))
                    .flatten()
            })
        };
        let named = |row, joined| {
            authored(row).map_or_else(
                || {
                    self.source_names
                        .generated(name(row, joined).generated(&self.id))
                },
                str::to_owned,
            )
        };
        let staff_id = staff(&self.id, staff_number, self.source_names);
        let at_pos = local(pos.at);
        let directions = out.measures[pos.bar]
            .directions
            .get_or_insert_with(Directions::default);
        for runs in inscriptions.iter().filter(|_| joined_metronome.is_none()) {
            if runs.len() > 1 {
                out.notices.push(xml::notice(
                    runs[0],
                    MUSICXML_PRINTED_WORDS_MERGED,
                    "Joined adjacent words into one line of text",
                ));
            } else if runs[0].parent().is_some_and(|group| {
                let mut words = words.iter().filter(|row| row.parent() == Some(group));
                words.clone().nth(1).is_some()
                    && words.any(|word| {
                        word.has_attribute("default-x") || word.has_attribute("default-y")
                    })
            }) {
                out.notices.push(xml::notice(
                    runs[0],
                    MUSICXML_PRINTED_RUN_POSITION_LOSS,
                    "The file places these words separately. Kept them as separate directions",
                ));
            }
            let text = inscription_text(runs, None)?;
            if text.is_empty() {
                out.notices.push(xml::notice(
                    runs[0],
                    MUSICXML_PRINTED_BLANK_RUN,
                    "These words contain only spaces. Left them out",
                ));
                continue;
            }
            let first = runs[0];
            self.default_scope |= child(node, "staff").is_none();
            let style = inscription_style(|| named(first, false), runs, &mut out.notices)?;
            let id = style
                .as_ref()
                .map(|style| style.of.clone())
                .or_else(|| authored(first).map(str::to_owned))
                .or_else(|| {
                    if text.contains(['(', '['])
                        && PrintedText::parse(&text).ok()?.take_brackets().is_some()
                    {
                        Some(named(first, false))
                    } else {
                        None
                    }
                });
            if let Some((id, y)) = id.as_ref().zip(source_y(first)) {
                out.direction_y.insert(id.clone(), y);
            }
            out.origins.push(
                &mut directions.text,
                &format!("/music/measures/{}/directions/text", pos.bar),
                TextDirection {
                    id,
                    at: at_pos.clone(),
                    staff: staff_id.clone(),
                    text,
                    times: None,
                    of: None,
                },
                |row| row.id.as_deref(),
                first,
            );
            if let Some(style) = style {
                push(&mut out.appearance.direction, style);
            }
        }
        for row in others {
            let joined = joined_metronome == Some(row);
            let dynamic = row
                .has_tag_name("dynamics")
                .then(|| dynamics::read(row, &mut out.notices))
                .transpose()?;
            let style = if joined {
                inscription_style(|| named(row, joined), &visible, &mut out.notices)?
            } else {
                let font = dynamic
                    .as_ref()
                    .map(|(value, text)| dynamics::font(row, value.is_none() && text.is_some()))
                    .transpose()?
                    .flatten();
                direction_style(|| named(row, joined), row, true, font, true)?
            };
            let display_staff = matches!(row.tag_name().name(), "metronome" | "rehearsal")
                && (self.part_index != 0 || staff_number != 1);
            let id = style
                .as_ref()
                .map(|style| style.of.clone())
                .or_else(|| authored(row).map(str::to_owned))
                .or_else(|| display_staff.then(|| named(row, joined)));
            if let Some((id, y)) = id.as_ref().zip(source_y(row)) {
                out.direction_y.insert(id.clone(), y);
            }
            let override_of = id.clone().filter(|_| display_staff);
            match row.tag_name().name() {
                "dynamics" => {
                    let (value, text) = dynamic.expect("read dynamic");
                    if let Some(value) = value {
                        let level = matches!(
                            value.as_str(),
                            "pppppp"
                                | "ppppp"
                                | "pppp"
                                | "ppp"
                                | "pp"
                                | "p"
                                | "mp"
                                | "mf"
                                | "f"
                                | "ff"
                                | "fff"
                                | "ffff"
                                | "fffff"
                                | "ffffff"
                                | "n"
                        )
                        .then(|| value.clone());
                        self.dynamic_claims.observe(
                            (pos.at, staff_number, voice),
                            DynamicClaim {
                                node: row,
                                level,
                                ink: text.as_ref().unwrap_or(&value).clone(),
                                passes: passes.clone(),
                                target: DynamicTarget::Point(
                                    directions.dynamic.as_ref().map_or(0, Vec::len),
                                    name(row, false),
                                ),
                            },
                        )?;
                        let scope = Some(self.id.clone());
                        out.origins.push(
                            &mut directions.dynamic,
                            &format!("/music/measures/{}/directions/dynamic", pos.bar),
                            Dynamic {
                                id: id.clone(),
                                return_to: None,
                                at: at_pos.clone(),
                                scope,
                                value: Some(value),
                                text,
                                times: passes.clone(),
                                of: None,
                            },
                            |row| row.id.as_deref(),
                            row,
                        );
                    } else if let Some(text) = text {
                        out.origins.push(
                            &mut directions.text,
                            &format!("/music/measures/{}/directions/text", pos.bar),
                            TextDirection {
                                id,
                                at: at_pos.clone(),
                                staff: staff_id.clone(),
                                text,
                                times: None,
                                of: None,
                            },
                            |row| row.id.as_deref(),
                            row,
                        );
                    } else {
                        continue;
                    }
                }
                "rehearsal" => {
                    if let Some(raw) = row.text().filter(|text| !text.trim().is_empty()) {
                        let mut text = mujson_core::PrintedText::default();
                        presentation::append(&mut text, raw.trim(), mujson_core::Emphasis::Plain);
                        out.origins.push(
                            &mut directions.rehearsal,
                            &format!("/music/measures/{}/directions/rehearsal", pos.bar),
                            Rehearsal {
                                id,
                                at: at_pos.clone(),
                                text: text.to_string(),
                                times: None,
                                of: None,
                            },
                            |row| row.id.as_deref(),
                            row,
                        );
                    } else {
                        continue;
                    }
                }
                "metronome" => {
                    let beats: Vec<_> = children(row, "beat-unit")
                        .map(|beat| {
                            match beat.text().map(str::trim).filter(|raw| !raw.is_empty()) {
                                Some(raw) => rhythm::written_type(raw).map(str::to_owned),
                                None => beat_of_tempo(row, sound).inspect(|unit| {
                                    out.notices.push(xml::notice(
                                        beat,
                                        SOURCE_REPAIRED,
                                        format!(
                                            "The metronome beat is blank. Used {} to match \
                                             the playback tempo",
                                            beat_name(unit)
                                        ),
                                    ));
                                }),
                            }
                            .ok_or_else(|| {
                                at(
                                    beat,
                                    DIRECTION,
                                    "Give the metronome mark a recognized note value for the beat",
                                )
                            })
                        })
                        .collect::<Result<_>>()?;
                    let mut beats = beats;
                    for (slot, unit) in children(row, "beat-unit").enumerate() {
                        let dots = unit
                            .next_siblings()
                            .skip(1)
                            .filter(|child| child.is_element())
                            .take_while(|child| child.has_tag_name("beat-unit-dot"))
                            .count();
                        beats[slot].push_str(&".".repeat(dots));
                    }
                    let mut beat_units = beats.into_iter();
                    let mut beat = beat_units.next();
                    let equals = beat_units.next();
                    let rate = child(row, "per-minute");
                    let mut inscription = None;
                    let bpm = rate.and_then(|rate| {
                        let raw = rate.text().unwrap_or("").trim();
                        let spelling = if raw.bytes().all(|byte| byte.is_ascii_digit()) {
                            raw.trim_start_matches('0')
                        } else {
                            raw
                        };
                        if !spelling.is_empty() && spelling != raw {
                            out.notices.push(xml::notice(
                                rate,
                                NONCANONICAL_MUSICXML_METRONOME_RATE,
                                "Wrote the metronome number in standard form",
                            ));
                        }
                        spelling.parse().ok()
                    });
                    if beat.is_none()
                        || beat_units.next().is_some()
                        || rate.is_some() == equals.is_some()
                    {
                        return Err(at(
                            row,
                            DIRECTION,
                            "Use one beat value with a tempo or two beat values without a tempo \
                             for this metronome mark",
                        ));
                    }
                    if let Some(rate) = rate.filter(|_| bpm.is_none()) {
                        let raw = rate.text().unwrap_or("").trim();
                        let mut text = beat_inscription(&beat.take().expect("checked beat"));
                        if raw.is_empty() {
                            out.notices.push(xml::notice(
                                rate,
                                MUSICXML_METRONOME_EMPTY_RATE,
                                "The metronome number is blank. Kept the beat without a tempo",
                            ));
                        } else {
                            if !valid_unmeasured_rate(raw) {
                                return Err(at(
                                    rate,
                                    INVALID_SCORE_TEMPO_POINT,
                                    "Give a tempo greater than zero or print a range of tempos",
                                ));
                            }
                            text.push_str(" = ");
                            text.push_str(&xml::text(raw));
                        }
                        inscription = Some(text);
                    }
                    let beat = if beat.as_deref() == Some("4") {
                        None
                    } else {
                        beat
                    };
                    out.origins.push(
                        &mut directions.tempo,
                        &format!("/music/measures/{}/directions/tempo", pos.bar),
                        Tempo {
                            id,
                            return_to: None,
                            at: at_pos.clone(),
                            text: if joined {
                                Some(inscription_text(
                                    &visible,
                                    Some((row, inscription.as_deref())),
                                )?)
                            } else {
                                inscription
                            },
                            beat,
                            bpm,
                            equals,
                            times: None,
                            of: None,
                        },
                        |row| row.id.as_deref(),
                        row,
                    );
                }
                "other-direction" if point::pedal(row) => {
                    self.direction_lines.pedal_glyphs.push((
                        row,
                        pos,
                        value(node, "staff").map(|_| staff_number),
                    ));
                    continue;
                }
                "other-direction"
                    if row
                        .attribute("smufl")
                        .and_then(mujson_core::printed_glyph)
                        .is_some_and(|glyph| !glyph.name.starts_with("keyboardPedal")) =>
                {
                    let text = inscription_text(&[row], None)?;
                    out.origins.push(
                        &mut directions.text,
                        &format!("/music/measures/{}/directions/text", pos.bar),
                        TextDirection {
                            id,
                            at: at_pos.clone(),
                            staff: staff_id.clone(),
                            text,
                            times: None,
                            of: None,
                        },
                        |row| row.id.as_deref(),
                        row,
                    );
                }
                "other-direction" | "segno" | "coda" => {
                    out.notices.push(xml::notice(
                        row,
                        MUSICXML_DIRECTION_LOSS,
                        "Left out this direction because MuJSON cannot print it",
                    ));
                    continue;
                }
                _ => {
                    return Err(at(
                        row,
                        UNSUPPORTED_MUSICXML_DIRECTION,
                        format!(
                            "MuJSON cannot print this {} direction. Write it as words or remove \
                             it",
                            row.tag_name().name()
                        ),
                    ));
                }
            }
            if let Some(style) = style {
                push(&mut out.appearance.direction, style);
            }
            self.default_scope |= child(node, "staff").is_none() && !row.has_tag_name("metronome");
            if let Some(of) = override_of {
                push(
                    &mut out.appearance.display_staff,
                    DisplayStaff {
                        of,
                        staff: staff_id.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn harmony(
        &mut self,
        node: Xml<'a, 'i>,
        pos: Position,
        out: &mut Output,
    ) -> Result<()> {
        if node.has_tag_name("figured-bass") && elements(node).next().is_none() {
            out.notices.push(xml::notice(
                node,
                SOURCE_REPAIRED,
                "Left out an empty figured bass",
            ));
            return Ok(());
        }
        self.direction_ordinal += 1;
        if xml::hidden(node) {
            return Ok(());
        }
        let pos = self.offset(node, pos, out)?;
        let staff = staff(
            &self.id,
            context::staff_number(node, value(node, "staff"))?,
            self.source_names,
        );
        let name = || {
            self.source_names
                .authored(node)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    self.source_names
                        .generated(format!("{}-direction{}", self.id, self.direction_ordinal))
                })
        };
        let style = direction_style(name, node, true, None, false)?;
        let id = style
            .as_ref()
            .map(|style| style.of.clone())
            .or_else(|| self.source_names.authored(node).map(str::to_owned));
        let directions = out.measures[pos.bar]
            .directions
            .get_or_insert_with(Directions::default);
        if node.has_tag_name("figured-bass") {
            let figures = children(node, "figure")
                .map(|figure| Figure {
                    prefix: value(figure, "prefix").map(|raw| figure_sign(raw, false)),
                    number: value(figure, "figure-number").map(str::to_owned),
                    suffix: value(figure, "suffix")
                        .map(|raw| figure_sign(raw, child(figure, "figure-number").is_some())),
                    extend: child(figure, "extend")
                        .and_then(|node| node.attribute("type"))
                        .map(str::to_owned),
                })
                .collect::<Vec<_>>();
            if !figures.is_empty() {
                out.origins.push(
                    &mut directions.figured_bass,
                    &format!("/music/measures/{}/directions/figured_bass", pos.bar),
                    FiguredBass {
                        id,
                        at: local(pos.at),
                        staff,
                        times: None,
                        of: None,
                        figures,
                    },
                    |row| row.id.as_deref(),
                    node,
                );
                if let Some(style) = style {
                    push(&mut out.appearance.direction, style);
                }
            }
            return Ok(());
        }
        let function = value(node, "function").filter(|_| {
            child(node, "kind").is_none_or(|kind| {
                kind.text().map(str::trim) != Some("none") || kind.attribute("text") != Some("")
            })
        });
        let analysis = function
            .or_else(|| child(node, "numeral").and_then(|numeral| value(numeral, "numeral-root")))
            .or_else(|| harmony::analysis_label(node));
        let content = if let Some(label) = analysis {
            if self.options.analysis_labels == crate::AnalysisLabels::Drop {
                out.dropped_analysis_labels += 1;
                return Ok(());
            }
            harmony::Content::Text(xml::text(label))
        } else {
            harmony::read(node, &mut out.notices)?
        };
        match content {
            harmony::Content::Chord(value, text, symbols) => {
                let id = if let Some(symbols) = symbols {
                    let of = id.unwrap_or_else(name);
                    push(&mut out.appearance.harmony_style, symbols.write(of.clone()));
                    Some(of)
                } else {
                    id
                };
                out.origins.push(
                    &mut directions.harmony,
                    &format!("/music/measures/{}/directions/harmony", pos.bar),
                    Harmony {
                        id,
                        at: local(pos.at),
                        staff,
                        value,
                        text,
                        times: None,
                        of: None,
                    },
                    |row| row.id.as_deref(),
                    node,
                );
            }
            harmony::Content::Text(text) if !text.is_empty() => out.origins.push(
                &mut directions.text,
                &format!("/music/measures/{}/directions/text", pos.bar),
                TextDirection {
                    id: id.clone(),
                    at: local(pos.at),
                    staff,
                    text,
                    times: None,
                    of: None,
                },
                |row| row.id.as_deref(),
                node,
            ),
            harmony::Content::Text(_) => return Ok(()),
        }
        if let Some(style) = style {
            push(&mut out.appearance.direction, style);
        }

        Ok(())
    }

    pub(super) fn time_appearance(
        &self,
        node: Xml<'_, '_>,
        bar: usize,
        out: &mut Output,
    ) -> Result<()> {
        out.origins
            .record(format!("/music/measures/{bar}/time"), None, node);
        let symbol = if xml::hidden(node) {
            Some("none")
        } else {
            node.attribute("symbol")
        };
        let form = if let Some(other) = child(node, "interchangeable") {
            if !matches!(node.attribute("symbol"), None | Some("normal"))
                || !matches!(value(other, "time-relation"), None | Some("parentheses"))
                || !matches!(other.attribute("symbol"), None | Some("normal"))
            {
                return Err(at(
                    other,
                    UNSUPPORTED_MUSICXML_INTERCHANGEABLE,
                    "Write both time signatures in numbers and put the alternative in parentheses",
                ));
            }
            let meter = context::meter(other)?;
            if symbol == Some("none") {
                TimeForm::Name(TimeFormName::None)
            } else {
                TimeForm::Interchangeable(mujson_core::schema::Interchangeable {
                    interchangeable: meter.to_string(),
                })
            }
        } else if let Some(text) = value(node, "senza-misura").filter(|_| symbol != Some("none")) {
            TimeForm::Symbol(TimeSymbol {
                symbol: xml::text(text),
            })
        } else {
            TimeForm::Name(match symbol {
                None | Some("normal") => return Ok(()),
                Some("common") => TimeFormName::Common,
                Some("cut") => TimeFormName::Cut,
                Some("single-number") => TimeFormName::SingleNumber,
                Some("note") => TimeFormName::Note,
                Some("dotted-note") => TimeFormName::DottedNote,
                Some("none") => TimeFormName::None,
                _ => {
                    return Err(at(
                        node,
                        INVALID_MUSICXML_METER,
                        format!(
                            "MuJSON has no time signature symbol {:?}",
                            symbol.unwrap_or_default()
                        ),
                    ))
                }
            })
        };
        let of = out.measures[bar]
            .id
            .get_or_insert_with(|| measure_name(bar, self.source_names))
            .clone();
        out.origins.push(
            &mut out.appearance.time_form,
            "/appearance/time_form",
            TimeFormStyle {
                of,
                scope: Some(self.id.clone()),
                form: Some(form),
                grouping: None,
                alignment: None,
                language: None,
                color: None,
                size: None,
                font: None,
            },
            |_| None,
            node,
        );
        Ok(())
    }
}
