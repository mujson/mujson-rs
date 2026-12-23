use super::*;
use mujson_core::codes::*;
use mujson_core::written_value_duration;
use std::cmp::Ordering;

const DURATION: &str = INVALID_MUSICXML_DURATION;
const TUPLET: &str = INVALID_MUSICXML_TUPLET;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Ratio {
    actual: u32,
    normal: u32,
}

impl Ratio {
    const ONE: Self = Self {
        actual: 1,
        normal: 1,
    };

    fn read(node: Xml<'_, '_>, actual: &'static str, normal: &'static str) -> Result<Self> {
        let part = |name| -> Result<u32> {
            number::<u32>(node, name, TUPLET)?
                .filter(|value| (1..=64).contains(value))
                .ok_or_else(|| at(node, TUPLET, format!("Invalid {name}")))
        };
        Ok(Self {
            actual: part(actual)?,
            normal: part(normal)?,
        })
    }

    fn scale(self) -> Rational {
        Rational::new(i64::from(self.normal), self.actual).expect("positive ratio")
    }
}

struct TupletStart<'a, 'i> {
    node: Xml<'a, 'i>,
    number: &'a str,
    ratio: Ratio,
    normal_value: Rational,
    stop: Option<Xml<'a, 'i>>,
    last: usize,
}

struct TupletOpen<'a, 'i> {
    claim: TupletStart<'a, 'i>,
    items: Vec<Item>,
    implicit: bool,
    extent: Rational,
    target: Rational,
    appearance_pending: bool,
    source_extent: Option<(Rational, Rational, u32)>,
    hidden_cue: bool,
}

pub(super) struct SourceHead<'a, 'i> {
    pub(super) xml: Xml<'a, 'i>,
    pub(super) name: names::HeadName<'a>,
    pub(super) staff: u16,
    pub(super) head: Head,
    pub(super) pitch: Option<mujson_core::Pitch>,
    pub(super) auxiliary: Vec<notation::OrnamentAux<'a, 'i>>,
    pub(super) points: Vec<point::Point<'a, 'i>>,
    pub(super) fingering_sources: Vec<Xml<'a, 'i>>,
    pub(super) fingering_stack: Option<Xml<'a, 'i>>,
}

impl SourceHead<'_, '_> {
    pub(super) fn serial(&self) -> usize {
        self.xml.range().start
    }

    pub(super) fn name(&self, part: &str, source: &names::SourceNames<'_>) -> String {
        self.name.resolve(part, source)
    }
}

struct Written<'a, 'i> {
    xml: Xml<'a, 'i>,
    at: Rational,
    duration: Rational,
    written: Rational,
    kind: String,
    dots: Option<u8>,
    start_tuplets: Vec<TupletStart<'a, 'i>>,
    stop_tuplets: Vec<(&'a str, Xml<'a, 'i>)>,
    ratio: Ratio,
    normal_unit: Rational,
    divisions: u32,
    heads: Vec<SourceHead<'a, 'i>>,
    marks: Vec<Mark>,
    slash: Option<bool>,
    graces: Vec<Written<'a, 'i>>,
    tail_graces: Vec<Written<'a, 'i>>,
    times: Option<Vec<u32>>,
}

fn grace_steals_from_previous(note: Xml<'_, '_>) -> bool {
    child(note, "grace").is_some_and(|node| node.has_attribute("steal-time-previous"))
}

fn check_grace_time(grace: Xml<'_, '_>) -> Result<()> {
    let timing = UNSUPPORTED_MUSICXML_GRACE_TIMING;
    if grace.has_attribute("make-time") {
        return Err(at(
            grace,
            timing,
            "Grace make-time changes written timing, which MuJSON does not record",
        ));
    }
    for attribute in ["steal-time-previous", "steal-time-following"] {
        if let Some(raw) = grace.attribute(attribute) {
            let value = xml::decimal_value(grace, raw, INVALID_MUSICXML_NUMBER)?;
            if value < Rational::ZERO || value > Rational::new(100, 1).expect("percentage") {
                return Err(at(
                    grace,
                    INVALID_MUSICXML_GRACE,
                    "Grace percentage must be between zero and 100",
                ));
            }
            if value != Rational::ZERO {
                return Err(at(
                    grace,
                    timing,
                    "Explicit grace timing (steal-time) is not recorded in MuJSON",
                ));
            }
        }
    }
    Ok(())
}

fn grace_attachment(note: Xml<'_, '_>) -> crate::ImportError {
    at(
        note,
        UNSUPPORTED_MUSICXML_GRACE_ATTACHMENT,
        "Grace group needs a unique printed host at its voice cut",
    )
}

fn grace_has_slur(graces: &[Written<'_, '_>], host: &Written<'_, '_>, tail: bool) -> bool {
    let markings = |note, kind| {
        children(note, "notations")
            .flat_map(|group| children(group, "slur"))
            .filter(move |node| node.attribute("type") == Some(kind) && !xml::hidden(*node))
            .map(|node| node.attribute("number").unwrap_or("1"))
    };
    let (near, far) = if tail {
        ("start", "stop")
    } else {
        ("stop", "start")
    };
    host.heads
        .iter()
        .flat_map(|head| markings(head.xml, near))
        .any(|number| {
            graces
                .iter()
                .flat_map(|grace| &grace.heads)
                .any(|head| markings(head.xml, far).any(|other| other == number))
        })
}

#[derive(Default)]
pub(super) struct Cell<'a, 'i> {
    pub(super) meter: Option<Meter>,
    pub(super) printed_meter: bool,
    pub(super) used: Rational,
    pub(super) measure_rest: Option<Rational>,
    voices: BTreeMap<&'a str, Vec<Written<'a, 'i>>>,
    boundary_graces: Vec<Vec<Written<'a, 'i>>>,
}

struct HiddenSigns<'a, 'i> {
    note: Xml<'a, 'i>,
    voice: &'a str,
    cut: Rational,
    duration: Rational,
    staff: u16,
    pitch: Option<String>,
    lyric: bool,
    signs: Vec<Xml<'a, 'i>>,
}

fn read_duration(node: Xml<'_, '_>, divisions: u32) -> Result<Rational> {
    if divisions == 0 {
        return Err(at(
            node,
            INVALID_MUSICXML_DIVISIONS,
            "Positive divisions must be declared before duration",
        ));
    }
    let ticks = number::<i64>(node, "duration", DURATION)?
        .ok_or_else(|| at(node, DURATION, "Expected a duration"))?;
    if ticks <= 0 {
        return Err(at(
            child(node, "duration").unwrap_or(node),
            INVALID_MUSICXML_NUMBER,
            "Expected a positive duration",
        ));
    }
    Rational::new(ticks, divisions).map_err(|error| at(node, DURATION, error))
}

fn prove_cursor_start<'a, 'i>(
    row: Xml<'a, 'i>,
    movement: Xml<'a, 'i>,
    divisions: u32,
    rounded: &BTreeMap<usize, Rational>,
    expected: Rational,
) -> Result<(Xml<'a, 'i>, Rational)> {
    let tail = movement
        .next_siblings()
        .skip(1)
        .filter(|row| row.is_element());
    complete_voice_extent(tail, divisions, rounded)?
        .filter(|(_, extent)| *extent == expected && *extent > Rational::ZERO)
        .ok_or_else(|| {
            at(
                row,
                AMBIGUOUS_MUSICXML_CURSOR,
                "Backup/forward leaves the measure without a uniquely aligned complete voice",
            )
        })
}

fn transposition_changes(
    content: Xml<'_, '_>,
    part: &str,
    mut divisions: u32,
    rounded: &BTreeMap<usize, Rational>,
    nominal: Option<Rational>,
) -> Result<BTreeMap<Rational, (i16, i16)>> {
    let mut changes = BTreeMap::new();
    if !children(content, "attributes").any(|row| child(row, "transpose").is_some()) {
        return Ok(changes);
    }
    let mut cursor = Rational::ZERO;
    let mut furthest = Rational::ZERO;
    let mut rows = elements(content).peekable();
    while let Some(row) = rows.next() {
        match row.tag_name().name() {
            "attributes" => {
                if let Some(value) = number(row, "divisions", INVALID_MUSICXML_DIVISIONS)? {
                    divisions = value;
                }
                if let Some(transpose) = child(row, "transpose") {
                    let (_, interval) = context::transpose(transpose, part, cursor)?;
                    if changes
                        .insert(cursor, interval)
                        .is_some_and(|prior| prior != interval)
                    {
                        return Err(at(
                            transpose,
                            INVALID_MUSICXML_TRANSPOSE,
                            "Conflicting transpositions at one written cut",
                        ));
                    }
                }
            }
            "backup" | "forward" => {
                let movement = move_cursor(row, &mut rows, &mut cursor, divisions, rounded)?;
                if cursor < Rational::ZERO {
                    prove_cursor_start(
                        row,
                        movement,
                        divisions,
                        rounded,
                        nominal.unwrap_or(furthest).max(furthest),
                    )?;
                    cursor = Rational::ZERO;
                }
            }
            "note" if child(row, "grace").is_none() && child(row, "chord").is_none() => {
                let duration = rounded
                    .get(&row.range().start)
                    .copied()
                    .map_or_else(|| read_duration(row, divisions), Ok)?;
                cursor = xml::add(row, cursor, duration)?;
            }
            _ => {}
        }
        furthest = furthest.max(cursor);
    }
    Ok(changes)
}

fn move_cursor<'a, 'i>(
    row: Xml<'a, 'i>,
    rows: &mut std::iter::Peekable<impl Iterator<Item = Xml<'a, 'i>>>,
    cursor: &mut Rational,
    divisions: u32,
    rounded: &BTreeMap<usize, Rational>,
) -> Result<Xml<'a, 'i>> {
    let mut movement = row;
    loop {
        let duration = rounded
            .get(&movement.range().start)
            .copied()
            .map_or_else(|| read_duration(movement, divisions), Ok)?;
        *cursor = if movement.has_tag_name("backup") {
            xml::sub(movement, *cursor, duration)?
        } else {
            xml::add(movement, *cursor, duration)?
        };
        let Some(next) =
            rows.next_if(|next| matches!(next.tag_name().name(), "backup" | "forward"))
        else {
            break;
        };
        movement = next;
    }
    Ok(movement)
}

pub(super) fn written_type(name: &str) -> Option<&'static str> {
    Some(match name {
        "maxima" => "maxima",
        "long" => "long",
        "breve" => "breve",
        "whole" => "1",
        "half" => "2",
        "quarter" => "4",
        "eighth" => "8",
        "16th" => "16",
        "32nd" => "32",
        "64th" => "64",
        "128th" => "128",
        "256th" => "256",
        "512th" => "512",
        "1024th" => "1024",
        _ => return None,
    })
}

fn infer_written(
    node: Xml<'_, '_>,
    duration: Rational,
    ratio: Ratio,
) -> Result<(&'static str, u8)> {
    let unscale = Rational::new(i64::from(ratio.actual), ratio.normal).expect("positive ratio");
    let target = xml::mul(node, duration, unscale)?;
    for kind in [
        "maxima", "long", "breve", "1", "2", "4", "8", "16", "32", "64", "128", "256", "512",
        "1024",
    ] {
        for dots in 0..=8 {
            if written_value_duration(kind, dots) == Some(target) {
                return Ok((kind, dots));
            }
        }
    }
    Err(at(
        node,
        UNREPRESENTABLE_DURATION,
        "Cannot infer a written value from the source duration",
    ))
}

fn unit(
    node: Xml<'_, '_>,
    name: &'static str,
    dot: &'static str,
    fallback: Rational,
) -> Result<Rational> {
    if let Some(kind) = value(node, name) {
        let dots = children(node, dot).count();
        let kind = written_type(kind)
            .ok_or_else(|| at(node, TUPLET, "Invalid source tuplet note value"))?;
        u8::try_from(dots)
            .ok()
            .and_then(|dots| written_value_duration(kind, dots))
            .ok_or_else(|| at(node, TUPLET, "Invalid source tuplet dots"))
    } else {
        Ok(fallback)
    }
}

type TupletClaims<'a, 'i> = (Vec<TupletStart<'a, 'i>>, Vec<(&'a str, Xml<'a, 'i>)>);

fn tuplet_claims<'a, 'i>(
    node: Xml<'a, 'i>,
    ratio: Ratio,
    reference: Rational,
) -> Result<TupletClaims<'a, 'i>> {
    let mut starts = Vec::new();
    let mut stops = Vec::new();
    for row in children(node, "notations").flat_map(|notations| children(notations, "tuplet")) {
        let number = row.attribute("number").unwrap_or("1");
        match row.attribute("type") {
            Some("stop") => stops.push((number, row)),
            Some("start") => {
                let read = |tag, fallback| -> Result<_> {
                    if let Some(part) = child(row, tag) {
                        let count =
                            xml::number::<u32>(part, "tuplet-number", TUPLET)?.unwrap_or(fallback);
                        Ok((count, unit(part, "tuplet-type", "tuplet-dot", reference)?))
                    } else {
                        Ok((fallback, reference))
                    }
                };
                let (actual, actual_unit) = read("tuplet-actual", ratio.actual)?;
                let (normal, normal_unit) = read("tuplet-normal", ratio.normal)?;
                let normal_value = xml::mul(
                    row,
                    normal_unit,
                    Rational::new(i64::from(normal), 1).expect("integer"),
                )?;
                let normal = xml::div(row, normal_value, actual_unit)?
                    .whole()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| (1..=64).contains(n))
                    .ok_or_else(|| {
                        at(
                            row,
                            TUPLET,
                            "Normal notes must be countable in the actual note value",
                        )
                    })?;
                let ratio = Ratio { actual, normal };
                if !(1..=64).contains(&actual) {
                    return Err(at(row, TUPLET, "Tuplet start needs a supported ratio"));
                }
                starts.push(TupletStart {
                    node: row,
                    number,
                    ratio,
                    normal_value,
                    stop: None,
                    last: 0,
                });
            }
            _ => return Err(at(row, TUPLET, "Invalid tuplet type")),
        }
    }
    Ok((starts, stops))
}

fn pair_tuplets(items: &mut [Written<'_, '_>]) -> Result<()> {
    let mut active = BTreeMap::new();
    for i in 0..items.len() {
        for (index, claim) in items[i].start_tuplets.iter().enumerate() {
            if active.insert(claim.number, (i, index)).is_some() {
                return Err(at(
                    claim.node,
                    UNSUPPORTED_MUSICXML_TUPLET,
                    "Overlapping numbered tuplet starts",
                ));
            }
        }
        let stops = items[i].stop_tuplets.clone();
        for (number, stop) in stops {
            let Some((from, index)) = active.remove(number) else {
                return Err(at(stop, TUPLET, "Tuplet stop has no corresponding start"));
            };
            items[from].start_tuplets[index].stop = Some(stop);
            items[from].start_tuplets[index].last = i;
        }
    }
    if let Some((i, index)) = active.into_values().next() {
        return Err(at(
            items[i].start_tuplets[index].node,
            TUPLET,
            "Tuplet does not close in the measure",
        ));
    }
    for item in items {
        item.start_tuplets
            .sort_by_key(|row| (std::cmp::Reverse(row.last), row.number));
        if item
            .start_tuplets
            .windows(2)
            .any(|pair| pair[0].last == pair[1].last)
        {
            return Err(at(
                item.xml,
                TUPLET,
                "Equal-span tuplets have ambiguous nesting",
            ));
        }
    }
    Ok(())
}

impl<'a, 'i> PartReader<'a, 'i, '_> {
    pub(super) fn measure(
        &mut self,
        header: Xml<'a, 'i>,
        content: Xml<'a, 'i>,
        bar: usize,
        out: &mut Output,
        notes: &mut usize,
    ) -> Result<Cell<'a, 'i>> {
        let mut cell = Cell::default();
        if bar == 0 && !children(content, "attributes").any(|row| child(row, "staves").is_some()) {
            self.default_staff = true;
        }
        let mut cursor = Rational::ZERO;
        let nominal = children(content, "attributes")
            .find_map(|block| child(block, "time"))
            .and_then(|time| context::meter(time).ok())
            .or_else(|| self.meter.clone())
            .as_ref()
            .and_then(Meter::nominal_length);
        let rounded = rounding::prove(content, self.divisions, nominal, &mut out.notices);
        let changes = transposition_changes(content, &self.id, self.divisions, &rounded, nominal)?;
        let inherited = self.transpose;
        use std::ops::Bound::{Excluded, Included, Unbounded};
        let interval_at = |upper| {
            changes
                .range((Unbounded, upper))
                .next_back()
                .map_or(inherited, |(_, &interval)| interval)
        };
        let mut last = None;
        let mut unprinted_end = None;
        let mut pending = BTreeMap::<(&str, Rational), Vec<Written<'a, 'i>>>::new();
        let mut hidden_hosts = BTreeSet::new();
        let mut hidden_signs = Vec::new();
        let mut pitch_intervals = Vec::new();
        let mut furthest = Rational::ZERO;
        let mut clamped = None;
        let mut rows = elements(content).peekable();
        while let Some(row) = rows.next() {
            match row.tag_name().name() {
                "attributes" => self.attributes(
                    row,
                    bar,
                    cursor,
                    interval_at(Included(cursor)),
                    &mut cell,
                    out,
                )?,
                "backup" | "forward" => {
                    let movement =
                        move_cursor(row, &mut rows, &mut cursor, self.divisions, &rounded)?;
                    if cursor < Rational::ZERO {
                        let (source, extent) = prove_cursor_start(
                            row,
                            movement,
                            self.divisions,
                            &rounded,
                            nominal.unwrap_or(furthest).max(furthest),
                        )?;
                        cursor = Rational::ZERO;
                        clamped = Some((row, extent));
                        out.notices.push(xml::notice(source, SOURCE_REPAIRED,
                            "backup-overshoot-clamped-to-measure-start: the following complete voice uniquely aligns at the measure start"));
                    }
                    if movement.has_tag_name("forward")
                        && unprinted_end.is_none_or(|(end, _)| end < cursor)
                    {
                        unprinted_end = Some((cursor, movement));
                    }
                    last = None;
                }
                "note" => {
                    *notes += 1;
                    if *notes > MAX_NOTES {
                        return Err(at(row, RESOURCE_LIMIT, "Too many note elements"));
                    }
                    let chord = child(row, "chord").is_some();
                    let grace = child(row, "grace");
                    self.default_staff |= child(row, "staff").is_none();
                    self.default_voice |= grace.is_none() && child(row, "voice").is_none();
                    let voice = value(row, "voice")
                        .or_else(|| chord.then(|| last.map(|(voice, _, _)| voice)).flatten())
                        .unwrap_or("1");
                    if grace.is_none() {
                        self.source_voice_order
                            .entry(voice)
                            .or_insert(row.range().start);
                    }
                    let rest = child(row, "rest");
                    if let Some(cue) = child(row, "cue")
                        .filter(|_| grace.is_some() && !xml::hidden(row) && !self.single_part)
                    {
                        let staff = context::staff_number(row, value(row, "staff"))?;
                        if !self.ossia_staves.contains(&staff) {
                            return Err(at(
                                cue,
                                UNSUPPORTED_MUSICXML_GRACE_CUE,
                                "A silent grace cue needs its own role; it cannot inherit the played anchor's role",
                            ));
                        }
                    }
                    if let Some(grace) = grace {
                        check_grace_time(grace)?;
                    }
                    let duration = if grace.is_some() {
                        Rational::ZERO
                    } else {
                        if self.divisions == 0 && self.meter.is_none() {
                            return Err(at(
                                header,
                                INVALID_MUSICXML_METER,
                                "The first measure must establish a meter",
                            ));
                        }
                        rounded
                            .get(&row.range().start)
                            .copied()
                            .map_or_else(|| read_duration(row, self.divisions), Ok)?
                    };
                    let at_pos = if chord {
                        last.filter(|(_, _, is_grace)| *is_grace == grace.is_some())
                            .map(|(_, time, _)| time)
                            .ok_or_else(|| {
                                at(
                                    row,
                                    INVALID_MUSICXML_CHORD,
                                    "Chord member has no matching predecessor",
                                )
                            })?
                    } else {
                        let at_pos = cursor;
                        cursor = xml::add(row, cursor, duration)?;
                        last = Some((voice, at_pos, grace.is_some()));
                        at_pos
                    };
                    let end = xml::add(row, at_pos, duration)?;
                    let mut transpose = interval_at(Included(at_pos));
                    // A group's attachment is decided after the complete measure.
                    // Keep a representable provisional spelling until that side is known.
                    if grace.is_some()
                        && changes.contains_key(&at_pos)
                        && (grace_steals_from_previous(row)
                            || child(row, "pitch")
                                .is_some_and(|pitch| context::pitch(pitch, transpose).is_err()))
                    {
                        transpose = interval_at(Excluded(at_pos));
                    }
                    if grace.is_none() && rest.is_none() && child(row, "pitch").is_some() {
                        pitch_intervals.push((at_pos, end));
                    }
                    furthest = furthest.max(cursor);
                    let (ordinal, is_grace) = if grace.is_some() {
                        self.grace_ordinal += 1;
                        (self.grace_ordinal, true)
                    } else {
                        self.ordinal += 1;
                        (self.ordinal, false)
                    };
                    let hidden_cue = xml::hidden(row) && child(row, "cue").is_some();
                    let invisible_head =
                        child(row, "notehead").and_then(|n| n.text()) == Some("none");
                    let hidden = xml::hidden(row) || invisible_head;
                    if hidden {
                        if !is_grace
                            && notation::notations(row).any(|sign| {
                                sign.has_tag_name("tuplet")
                                    && sign.attribute("type") == Some("start")
                            })
                        {
                            let staff = context::staff_number(row, value(row, "staff"))?;
                            self.hidden_tuplet_voices.entry(voice).or_insert(staff);
                        }
                        if rest.is_some_and(|rest| rest.attribute("measure") != Some("yes"))
                            && xml::hidden(row)
                            && grace.is_none()
                            && child(row, "time-modification").is_none()
                        {
                            let written =
                                value(row, "type").and_then(written_type).and_then(|kind| {
                                    let dots = children(row, "dot").count().try_into().ok()?;
                                    written_value_duration(kind, dots)
                                });
                            if written.is_some_and(|shown| shown != duration) {
                                let mut notice = xml::notice(
                                    row,
                                    INDEPENDENT_MUSICXML_DURATION,
                                    "The hidden rest advances the MusicXML cursor by its duration rather than its written value",
                                );
                                notice.severity = mujson_core::Severity::Warning;
                                out.notices.push(notice);
                            }
                        }
                        if is_grace && invisible_head {
                            notation::observe_grace_stem(row, out);
                            for beam in children(row, "beam") {
                                beams::read_fan(beam, out)?;
                            }
                        }
                        if grace.is_none() && child(row, "cue").is_some() {
                            if xml::hidden(row)
                                && children(row, "tie")
                                    .any(|tie| tie.attribute("type") == Some("stop"))
                            {
                                if let Some(pitch) = child(row, "pitch") {
                                    self.relations.hidden_tie_stop(
                                        row,
                                        Position { bar, at: at_pos },
                                        context::concert_pitch(pitch, transpose)?.1,
                                        context::staff_number(row, value(row, "staff"))?,
                                    );
                                }
                            }
                            self.direction_lines.hidden_wavy_lines(
                                row,
                                voice,
                                Position { bar, at: at_pos },
                                end,
                            )?;
                        }
                        if rest.is_none()
                            && !xml::hidden(row)
                            && child(row, "lyric").is_some()
                            && (chord
                                || child(row, "cue").is_some() && self.single_part
                                || ["time-only", "dynamics", "end-dynamics"]
                                    .into_iter()
                                    .any(|field| row.has_attribute(field))
                                || elements(row).any(|field| match field.tag_name().name() {
                                    "pitch" | "duration" | "voice" | "staff" | "type" | "dot"
                                    | "lyric" | "notehead" => false,
                                    "stem" => {
                                        field.text().map(str::trim) != Some("none")
                                            && !xml::hidden(field)
                                    }
                                    _ => true,
                                }))
                        {
                            return Err(at(
                                row,
                                UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE,
                                "The invisible lyric anchor carries notation or sound information of its own",
                            ));
                        }
                        for lyric in children(row, "lyric") {
                            if xml::printed_lyric(row, lyric) {
                                if invisible_head && !xml::hidden(row) && rest.is_none() {
                                    out.notices.push(xml::notice(
                                        lyric,
                                        MUSICXML_INVISIBLE_HEAD_LYRIC_LOSS,
                                        "Omitted a lyric on an invisible notehead",
                                    ));
                                }
                                self.lost_lyrics
                                    .push((Position { bar, at: at_pos }, voice, lyric));
                            } else {
                                out.notices.push(xml::notice(
                                    lyric,
                                    UNPRINTED_LYRIC_DROPPED,
                                    "Omitted an unprinted lyric",
                                ));
                            }
                        }
                        let breath_marks = notation::notations(row)
                            .filter(|sign| sign.has_tag_name("articulations") && rest.is_some())
                            .flat_map(|group| children(group, "breath-mark"));
                        let signs: Vec<_> = notation::notations(row)
                            .chain(breath_marks)
                            .filter(|&sign| xml::printed_note_sign(row, sign))
                            .filter(|sign| {
                                matches!(
                                    sign.tag_name().name(),
                                    "fermata"
                                        | "breath-mark"
                                        | "tied"
                                        | "slur"
                                        | "arpeggiate"
                                        | "non-arpeggiate"
                                )
                            })
                            .collect();
                        let lyric = rest.is_none()
                            && !xml::hidden(row)
                            && child(row, "cue").is_none()
                            && children(row, "lyric")
                                .filter(|lyric| !xml::hidden(*lyric))
                                .any(|lyric| {
                                    children(lyric, "text").any(|text| {
                                        text.text().is_some_and(|raw| {
                                            !mujson_core::blank_printed_text(raw)
                                        })
                                    })
                                });
                        if !signs.is_empty() || lyric {
                            hidden_signs.push(HiddenSigns {
                                note: row,
                                voice,
                                cut: at_pos,
                                duration,
                                staff: context::staff_number(row, value(row, "staff"))?,
                                pitch: child(row, "pitch")
                                    .map(|pitch| context::pitch(pitch, transpose))
                                    .transpose()?,
                                lyric,
                                signs,
                            });
                        }
                        if grace.is_none() && !chord {
                            hidden_hosts.insert((voice, at_pos));
                        }
                        if unprinted_end.is_none_or(|(previous, _)| previous < end) {
                            unprinted_end = Some((end, row));
                        }
                        let code = if hidden_cue {
                            HIDDEN_CUES_REMOVED
                        } else if rest.is_some() || invisible_head {
                            if invisible_head
                                && (rest.is_none() || !xml::hidden(row))
                                && !children(row, "lyric")
                                    .any(|lyric| xml::printed_lyric(row, lyric))
                            {
                                out.notices.push(xml::notice(row, INVISIBLE_NOTEHEAD_DROPPED,
                                    "This note has an invisible notehead; it is not score content and was dropped"));
                            }
                            HIDDEN_RESTS_REMOVED
                        } else {
                            return Err(at(
                                row,
                                HIDDEN_NON_CUE_NOTE,
                                "Hidden pitched note has no cue claim",
                            ));
                        };
                        out.notices
                            .push(xml::notice(row, code, "Removed a hidden MusicXML item"));
                        // Keep the source cut of a hidden member long enough to pair its
                        // rhythmic signs. The core receives an anonymous space at that cut.
                        let rhythmic = child(row, "time-modification").is_some()
                            || child(row, "beam").is_some()
                            || children(row, "notations")
                                .any(|group| child(group, "tuplet").is_some());
                        let leads_visible_chord = row.next_sibling_element().is_some_and(|next| {
                            next.has_tag_name("note") && child(next, "chord").is_some()
                        });
                        if grace.is_some() || chord || !rhythmic && !leads_visible_chord {
                            continue;
                        }
                    } else {
                        cell.used = cell.used.max(end);
                        if rest.is_some_and(|node| node.attribute("measure") == Some("yes")) {
                            cell.measure_rest =
                                Some(cell.measure_rest.unwrap_or_default().max(duration));
                        }
                    }
                    let head = if hidden {
                        None
                    } else {
                        let staff = context::staff_number(row, value(row, "staff"))?;
                        self.staves = self.staves.max(staff);
                        if chord {
                            let host = if is_grace {
                                pending.get_mut(&(voice, at_pos))
                            } else {
                                cell.voices.get_mut(voice)
                            }
                            .and_then(|items| items.last_mut())
                            .filter(|item| item.at == at_pos);
                            if let Some((pitch, host)) = child(row, "pitch").zip(host) {
                                let at_change = is_grace && changes.contains_key(&at_pos);
                                let interval = if at_change { (0, 0) } else { transpose };
                                let concert = if at_change {
                                    context::transposed_pitch(pitch, interval)?
                                } else {
                                    context::concert_pitch(pitch, interval)?.1
                                };
                                let prior = host.heads.iter_mut().find(|head| {
                                    if head.staff != staff {
                                        return false;
                                    }
                                    let old = if at_change {
                                        child(head.xml, "pitch").and_then(|pitch| {
                                            context::concert_pitch(pitch, interval)
                                                .ok()
                                                .map(|(_, pitch)| pitch)
                                        })
                                    } else {
                                        head.pitch
                                    };
                                    old == Some(concert)
                                });
                                if let Some(prior) = prior {
                                    if host.duration != duration
                                        || !xml::same_chord_head(prior.xml, row)
                                    {
                                        return Err(at(
                                            row,
                                            INVALID_MUSICXML_CHORD,
                                            "Duplicate chord heads disagree",
                                        ));
                                    }
                                    self.source_names.merge_heads(&self.id, prior, row, out)?;
                                    out.notices.push(xml::notice(
                                        row,
                                        SOURCE_REPAIRED,
                                        "Merged an identical duplicate chord head",
                                    ));
                                    continue;
                                }
                            }
                        }
                        let name = names::HeadName {
                            source: self.source_names.authored(row),
                            ordinal,
                            grace: is_grace,
                        };
                        let mut head = notation::read_head(row, name, staff, transpose, out)?;
                        if !is_grace {
                            self.note_dynamic(
                                row,
                                Position { bar, at: at_pos },
                                voice,
                                staff,
                                out,
                            )?;
                        }
                        let playable_cue = self.single_part
                            && head.head.cue.is_some()
                            && !row.has_attribute("time-only");
                        if playable_cue {
                            head.head.cue = None;
                            self.playable_cues += 1;
                        }
                        self.direction_lines.note_signs(
                            row,
                            &head,
                            Position { bar, at: at_pos },
                            end,
                        );
                        self.relations.observe(
                            &head,
                            notation::NoteSite {
                                claims: row,
                                voice,
                                position: Position { bar, at: at_pos },
                                end,
                            },
                            &self.id,
                            self.source_names,
                            &mut self.names,
                            out,
                        )?;
                        self.note_appearance(&head, playable_cue, out)?;
                        Some(head)
                    };
                    let modification = child(row, "time-modification");
                    let ratio = modification
                        .map(|node| Ratio::read(node, "actual-notes", "normal-notes"))
                        .transpose()?
                        .unwrap_or(Ratio::ONE);
                    let list = if grace.is_some() {
                        pending.entry((voice, at_pos)).or_default()
                    } else {
                        cell.voices.entry(voice).or_default()
                    };
                    if let Some(target) = chord
                        .then(|| list.last_mut())
                        .flatten()
                        .filter(|item| item.at == at_pos)
                    {
                        if target.duration != duration {
                            return Err(at(
                                row,
                                INVALID_MUSICXML_CHORD,
                                "Chord duration or visibility disagrees with its leader",
                            ));
                        }
                        let head = head.expect("visible chord member");
                        if !pitch_head(&head.head) {
                            return Err(at(
                                row,
                                INVALID_MUSICXML_CHORD,
                                "Chord heads must be pitched",
                            ));
                        }
                        let (starts, stops) = tuplet_claims(row, ratio, target.normal_unit)?;
                        for claim in starts {
                            if !target
                                .start_tuplets
                                .iter()
                                .any(|old| old.number == claim.number)
                            {
                                target.start_tuplets.push(claim);
                            }
                        }
                        for (number, stop) in stops {
                            if !target.stop_tuplets.iter().any(|(old, _)| *old == number) {
                                target.stop_tuplets.push((number, stop));
                            }
                        }
                        let point_marks = head
                            .points
                            .iter()
                            .filter(|point| point.whole_item)
                            .map(|point| point.mark.clone());
                        for mark in notation::group_marks(row, out)?
                            .into_iter()
                            .chain(point_marks)
                        {
                            if !target.marks.contains(&mark) {
                                target.marks.push(mark);
                            }
                        }
                        target.heads.push(head);
                        continue;
                    }
                    if chord
                        && (value(row, "voice").is_none()
                            || last.is_some_and(|(lead, _, _)| lead == voice))
                    {
                        return Err(at(
                            row,
                            INVALID_MUSICXML_CHORD,
                            "Chord member has no matching predecessor",
                        ));
                    }
                    let dots = children(row, "dot").count();
                    if dots > 8 {
                        return Err(at(row, DURATION, "At most eight dots are supported"));
                    }
                    let (kind, dots) = if rest
                        .is_some_and(|node| node.attribute("measure") == Some("yes"))
                        || rest.is_some()
                            && child(row, "type").is_none()
                            && at_pos == Rational::ZERO
                            && self.meter.as_ref().and_then(Meter::nominal_length) == Some(duration)
                    {
                        ("measure", 0)
                    } else if let Some(kind) = value(row, "type") {
                        (
                            written_type(kind)
                                .ok_or_else(|| at(row, DURATION, "Unknown written value"))?,
                            dots as u8,
                        )
                    } else if grace.is_some() {
                        return Err(at(
                            row,
                            UNSUPPORTED_GRACE_CONTENT,
                            "A grace note needs a written value",
                        ));
                    } else {
                        infer_written(row, duration, ratio)?
                    };
                    let written = if kind == "measure" {
                        duration
                    } else {
                        written_value_duration(kind, dots).expect("checked written value")
                    };
                    let normal_unit = modification
                        .map(|node| unit(node, "normal-type", "normal-dot", written))
                        .transpose()?
                        .unwrap_or(written);
                    let (start_tuplets, stop_tuplets) = tuplet_claims(row, ratio, normal_unit)?;
                    if grace.is_some() && (ratio != Ratio::ONE || !start_tuplets.is_empty()) {
                        return Err(at(
                            row,
                            UNSUPPORTED_MUSICXML_GRACE_TUPLET,
                            "MuJSON has no record for grace tuplets",
                        ));
                    }
                    let times = row
                        .attribute("time-only")
                        .map(|value| routes::passes(row, value))
                        .transpose()?;
                    let mut marks = if hidden {
                        Vec::new()
                    } else {
                        notation::group_marks(row, out)?
                    };
                    for point in head
                        .iter()
                        .flat_map(|head| &head.points)
                        .filter(|point| point.whole_item)
                    {
                        if !marks.contains(&point.mark) {
                            marks.push(point.mark.clone());
                        }
                    }
                    let record = Written {
                        xml: row,
                        at: at_pos,
                        duration,
                        written,
                        kind: kind.into(),
                        dots: (dots != 0).then_some(dots),
                        start_tuplets,
                        stop_tuplets,
                        ratio,
                        normal_unit,
                        divisions: self.divisions,
                        heads: head.into_iter().collect(),
                        marks,
                        slash: grace.and_then(|row| {
                            (row.attribute("slash") == Some("yes")).then_some(true)
                        }),
                        graces: Vec::new(),
                        tail_graces: Vec::new(),
                        times,
                    };
                    list.push(record);
                }
                "direction" => self.direction(row, Position { bar, at: cursor }, out)?,
                "harmony" | "figured-bass" => {
                    self.harmony(row, Position { bar, at: cursor }, out)?
                }
                "barline" => self.barline(header, row, Position { bar, at: cursor }, out)?,
                "sound" => self.reserve_sound_ordinal(row),
                "print" => presentation::measure_label(row, &self.id, &mut out.measures[bar])?,
                "grouping" | "link" | "bookmark" => {}
                tag => {
                    return Err(at(
                        row,
                        UNSUPPORTED_MUSICXML_ELEMENT,
                        format!("Unsupported measure element {tag}"),
                    ));
                }
            }
            furthest = furthest.max(cursor);
        }
        if let Some((source, _)) = clamped.filter(|(_, extent)| *extent != furthest) {
            return Err(at(
                source,
                AMBIGUOUS_MUSICXML_CURSOR,
                "A later voice extends the bar beyond the extent that could prove this backup start",
            ));
        }
        self.transpose = interval_at(Included(furthest));
        self.remove_overlapping_unisons(&mut cell, out)?;
        self.place_hidden_signs(bar, &mut cell, hidden_signs, out)?;
        self.finish_dynamic_scope(bar, out);
        if let Some((end, row)) = unprinted_end {
            if self
                .meter
                .as_ref()
                .and_then(Meter::nominal_length)
                .is_some_and(|nominal| end > nominal.max(cell.used))
            {
                return Err(at(
                    row,
                    HIDDEN_MEASURE_OVERFLOW,
                    "Unprinted content extends beyond the source bar and its visible notes",
                ));
            }
            cell.used = cell.used.max(end);
        }
        if self
            .meter
            .as_ref()
            .and_then(Meter::nominal_length)
            .is_some_and(|nominal| cell.used > nominal)
        {
            let mut notice = xml::notice(
                header,
                IRREGULAR_MUSICXML_MEASURE,
                "Actual source event extent exceeds the nominal time signature",
            );
            notice.severity = mujson_core::Severity::Warning;
            out.notices.push(notice);
        }
        let mut repitches = Vec::new();
        for ((voice, cut), mut graces) in pending {
            let first = graces[0].xml;
            let explicitly_after = graces
                .iter()
                .any(|grace| grace_steals_from_previous(grace.xml));
            let explicitly_before = graces.iter().any(|grace| {
                child(grace.xml, "grace")
                    .is_some_and(|node| node.has_attribute("steal-time-following"))
            });
            let mut hosts: Vec<_> = cell
                .voices
                .get_mut(&voice)
                .into_iter()
                .flatten()
                .filter(|item| !item.heads.is_empty())
                .filter_map(|item| {
                    if !explicitly_after && item.at == cut {
                        Some((item, false))
                    } else if !explicitly_before
                        && item.at.checked_add(item.duration) == Ok(cut)
                        && (explicitly_after
                            || hidden_hosts.contains(&(voice, cut))
                            || grace_has_slur(&graces, item, true))
                    {
                        Some((item, true))
                    } else {
                        None
                    }
                })
                .collect();
            if hosts.iter().any(|(_, tail)| !tail) {
                hosts.retain(|(_, tail)| !tail);
            }
            if hosts.is_empty() {
                drop(hosts);
                hosts = cell
                    .voices
                    .values_mut()
                    .flatten()
                    .filter_map(|item| {
                        if !item.heads.iter().any(|head| pitch_head(&head.head)) {
                            return None;
                        }
                        let before = !explicitly_after
                            && item.at == cut
                            && grace_has_slur(&graces, item, false);
                        let after = !explicitly_before
                            && item.at.checked_add(item.duration) == Ok(cut)
                            && grace_has_slur(&graces, item, true);
                        (before || after).then_some((item, after))
                    })
                    .collect();
            }
            if hosts.is_empty() && (cut == Rational::ZERO || cut == cell.used) {
                cell.boundary_graces.push(graces);
                continue;
            }
            if explicitly_after && explicitly_before || hosts.len() != 1 {
                return Err(grace_attachment(first));
            }
            let (item, tail) = hosts.pop().expect("unique grace host");
            let slur_attachment = grace_has_slur(&graces, item, tail);
            let hidden_attachment = hidden_hosts.contains(&(voice, cut));
            let resolved_tail = tail && (slur_attachment || hidden_attachment);
            let resolved_head = hidden_attachment && slur_attachment;
            if (resolved_tail || resolved_head) && !explicitly_after && !explicitly_before {
                out.notices.push(xml::notice(
                    first,
                    SOURCE_REPAIRED,
                    "Retained a printed grace group by attaching it to a visible host at the cut",
                ));
            }
            if changes.contains_key(&cut) {
                let interval = if tail {
                    interval_at(Excluded(cut))
                } else {
                    interval_at(Included(cut))
                };
                for head in graces.iter_mut().flat_map(|grace| &mut grace.heads) {
                    if let Some((old, pitch)) = head.pitch.zip(child(head.xml, "pitch")) {
                        let (spelling, pitch) = context::concert_pitch(pitch, interval)?;
                        if old != pitch {
                            repitches.push(notation::GraceRepitch {
                                serial: head.serial(),
                                position: Position { bar, at: cut },
                                old,
                                new: pitch,
                            });
                        }
                        head.head.note = spelling;
                        head.pitch = Some(pitch);
                    }
                }
            }
            if tail {
                item.tail_graces = graces;
            } else {
                let last = item.xml.range().start;
                if first.range().start < last {
                    for direction in octave_directions_between(first, last) {
                        let site = context::staff_number(direction, value(direction, "staff"))?;
                        if graces
                            .iter()
                            .flat_map(|grace| &grace.heads)
                            .any(|head| head.staff == site)
                        {
                            let shift = children(direction, "direction-type")
                                .find_map(|group| child(group, "octave-shift"))
                                .expect("octave direction");
                            if matches!(shift.attribute("type"), Some("down" | "up"))
                                && graces
                                    .iter()
                                    .all(|grace| grace.xml.range().start < shift.range().start)
                            {
                                self.direction_lines.delay_octave(shift);
                                continue;
                            }
                            return Err(at(
                                shift,
                                UNSUPPORTED_MUSICXML_GRACE_CONTEXT,
                                "The octave-shift separates grace notes from their main note",
                            ));
                        }
                    }
                }
                item.graces = graces;
            }
        }
        self.relations.repitch_graces(bar, &repitches);
        pitch_intervals.sort_unstable();
        let mut last_end = Rational::ZERO;
        if pitch_intervals.into_iter().any(|(start, end)| {
            let overlaps = start < last_end;
            last_end = last_end.max(end);
            overlaps
        }) {
            out.source_overlaps
                .entry(self.part_index)
                .or_default()
                .insert(bar);
        }
        cell.meter = self.meter.clone();
        for detail in
            children(content, "attributes").flat_map(|group| children(group, "staff-details"))
        {
            if detail.attribute("print-object") != Some("no") {
                continue;
            }
            let staff = context::staff_number(detail, detail.attribute("number"))?;
            let live = cell
                .voices
                .values()
                .flatten()
                .any(|item| item.heads.iter().any(|head| head.staff == staff));
            if live || !self.ossia_staves.contains(&staff) && child(detail, "staff-size").is_none()
            {
                return Err(at(
                    detail,
                    UNSUPPORTED_MUSICXML_PRINT_OBJECT,
                    "Only a staff with an empty alternative bar can omit its staff lines",
                ));
            }
        }
        Ok(cell)
    }

    fn remove_overlapping_unisons(
        &mut self,
        cell: &mut Cell<'a, 'i>,
        out: &mut Output,
    ) -> Result<()> {
        let mut overlapping = BTreeSet::new();
        let end = |item: &Written<'_, '_>| xml::add(item.xml, item.at, item.duration);
        for items in cell.voices.values_mut() {
            items.sort_by_key(|item| item.at);
        }
        for (&voice, items) in &cell.voices {
            let mut extent = Rational::ZERO;
            let mut conflict = false;
            for item in items.iter() {
                conflict |= item.at < extent && !item.heads.is_empty();
                extent = extent.max(end(item)?);
            }
            if conflict {
                overlapping.insert(voice);
            }
        }
        if overlapping.is_empty() {
            return Ok(());
        }
        let mut stable = BTreeMap::<_, Vec<_>>::new();
        for (&voice, items) in &cell.voices {
            if overlapping.contains(voice) {
                continue;
            }
            for item in items {
                if let [head] = item.heads.as_slice() {
                    stable
                        .entry((item.at, item.duration, head.staff, head.head.note.as_str()))
                        .or_default()
                        .push(item);
                }
            }
        }
        let mut dropped = BTreeSet::new();
        for &voice in &overlapping {
            for (index, item) in cell.voices[voice].iter().enumerate() {
                let [head] = item.heads.as_slice() else {
                    continue;
                };
                let source = head.xml;
                let plain = item.graces.is_empty()
                    && item.tail_graces.is_empty()
                    && head.head.cue.is_none()
                    && !self.names.contains(&head.serial())
                    && elements(source).all(|row| {
                        matches!(
                            row.tag_name().name(),
                            "pitch"
                                | "duration"
                                | "tie"
                                | "voice"
                                | "type"
                                | "dot"
                                | "stem"
                                | "staff"
                                | "beam"
                                | "notations"
                        )
                    })
                    && notation::notations(source).all(|row| row.has_tag_name("tied"));
                if !plain
                    || !cell.voices[voice][..index].iter().any(|other| {
                        other.at < item.at && end(other).is_ok_and(|end| item.at < end)
                    })
                {
                    continue;
                }
                let matching =
                    stable.get(&(item.at, item.duration, head.staff, head.head.note.as_str()));
                if let Some([peer]) = matching.map(Vec::as_slice) {
                    let same = |tag| {
                        let old = source.children().filter(|row| row.has_tag_name(tag));
                        let new = peer.heads[0]
                            .xml
                            .children()
                            .filter(|row| row.has_tag_name(tag));
                        old.clone().count() == new.clone().count()
                            && old.zip(new).all(|(a, b)| xml::same_element(a, b))
                    };
                    if item.kind == peer.kind
                        && item.dots == peer.dots
                        && item.times == peer.times
                        && source.attribute("dynamics") == peer.heads[0].xml.attribute("dynamics")
                        && same("tie")
                        && same("beam")
                        && same("stem")
                        && same("notations")
                    {
                        dropped.insert(head.serial());
                        out.notices.push(xml::notice(source, SOURCE_REPAIRED,
                            "An identical key at the same cut in a nonoverlapping voice proves this contributor redundant"));
                    }
                }
            }
        }
        for voice in overlapping {
            cell.voices
                .get_mut(voice)
                .expect("known voice")
                .retain(|item| {
                    item.heads
                        .first()
                        .is_none_or(|head| !dropped.contains(&head.serial()))
                });
        }
        self.relations.remove_duplicate_heads(&dropped);
        Ok(())
    }

    fn place_hidden_signs(
        &mut self,
        bar: usize,
        cell: &mut Cell<'a, 'i>,
        rows: Vec<HiddenSigns<'a, 'i>>,
        out: &mut Output,
    ) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let mut by_cut = BTreeMap::<_, Vec<_>>::new();
        for (&voice, items) in &cell.voices {
            for (index, item) in items.iter().enumerate() {
                by_cut.entry(item.at).or_default().push((voice, index));
            }
        }
        for row in rows {
            let passes = row
                .note
                .attribute("time-only")
                .map(|raw| routes::passes(row.note, raw))
                .transpose()?;
            let candidates = by_cut.get(&row.cut).into_iter().flatten().copied();
            if row.lyric {
                let mut peers = candidates
                    .clone()
                    .filter(|(voice, _)| *voice != row.voice)
                    .flat_map(|(voice, index)| {
                        let item = &cell.voices[voice][index];
                        item.heads.iter().map(move |head| (item, head))
                    })
                    .filter(|(_, head)| {
                        head.staff == row.staff
                            && row.pitch.as_ref() == Some(&head.head.note)
                            && head.head.cue.is_none()
                            && child(head.xml, "cue").is_none()
                            && child(head.xml, "tie").is_none()
                            && !notation::notations(head.xml).any(|sign| sign.has_tag_name("tied"))
                    });
                let (peer, head) = peers.next().filter(|_| peers.next().is_none())
                    .ok_or_else(|| at(row.note, UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE,
                        "The invisible lyric has no unique visible, independently sounding anchor in another voice"))?;
                if peer.duration != row.duration
                    || peer.times.is_some()
                    || value(row.note, "type") != value(head.xml, "type")
                    || children(row.note, "dot").count() != children(head.xml, "dot").count()
                {
                    return Err(at(
                        row.note,
                        UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE,
                        "The coincident visible note has a different duration, written rhythm or pass condition",
                    ));
                }
                let at_pos = row.cut.to_string();
                let suffix = if at_pos.contains('/') { "" } else { "/1" };
                out.notices.push(xml::notice(row.note, MUSICXML_INVISIBLE_HEAD_DUPLICATE, format!(
                    "xml-m{}@{at_pos}{suffix}: matched the invisible head to a duplicate sounding note", bar + 1)));
            }
            let mut relation_host = None;
            for &sign in &row.signs {
                let tag = sign.tag_name().name();
                let breath = tag == "breath-mark";
                let pause = (tag == "fermata")
                    .then(|| notation::fermata(sign))
                    .transpose()?;
                if pause.is_some()
                    && candidates.clone().any(|(voice, index)| {
                        cell.voices[voice][index].heads.iter().any(|head| {
                            head.staff == row.staff
                                && notation::notations(head.xml).any(|other| {
                                    other.has_tag_name("fermata")
                                        && !xml::hidden(other)
                                        && notation::fermata(other).ok().as_ref() == pause.as_ref()
                                        && notation::fermata_side(other).ok()
                                            == notation::fermata_side(sign).ok()
                                        && other.attribute("color") == sign.attribute("color")
                                })
                        })
                    })
                {
                    out.notices.push(xml::notice(
                        row.note,
                        HIDDEN_REST_MARK_DUPLICATE,
                        "Fermata on removed event retained at its position",
                    ));
                    continue;
                }
                let chord = matches!(tag, "arpeggiate" | "non-arpeggiate");
                let mut leader = row.note;
                if chord {
                    while child(leader, "chord").is_some() {
                        let Some(previous) = leader
                            .prev_sibling_element()
                            .filter(|previous| previous.has_tag_name("note"))
                        else {
                            break;
                        };
                        leader = previous;
                    }
                }
                let sound = tag == "tied" && children(row.note, "tie").next().is_some();
                let mut possible = candidates.clone().flat_map(|(voice, index)| {
                    let item = &cell.voices[voice][index];
                    let (row, pause, passes) = (&row, &pause, &passes);
                    item.heads.iter().enumerate().filter(move |(_, head)| {
                        head.staff == row.staff && pitch_head(&head.head)
                            && if let Some(pause) = pause {
                                !item.marks.iter().any(|mark| matches!(mark,
                                    Mark::Bare(MarkKind::Fermata)) && mark != pause
                                    || matches!(mark, Mark::Detail(detail) if matches!(detail.as_ref(), MarkDetail::Fermata(_))) && mark != pause)
                            } else if breath {
                                true
                            } else if chord {
                                voice == row.voice && item.xml == leader
                                    && row.pitch.as_ref() == Some(&head.head.note)
                            } else {
                                row.pitch.as_ref() == Some(&head.head.note)
                                    && (!sound || item.duration == row.duration)
                                    && (tag != "tied" || item.times == *passes)
                            }
                    }).map(move |(head, _)| (voice, index, head))
                });
                let host = possible.next().filter(|&(voice, index, _)| {
                    possible.all(|(v, i, _)| {
                        (pause.is_some() || chord || breath) && (v, i) == (voice, index)
                    })
                });
                let Some((voice, item, head)) = host.filter(|_| child(row.note, "grace").is_none())
                else {
                    let description = match tag {
                        "tied" if sound => "sound tie (requires the same duration and passes)",
                        "tied" => "tie",
                        _ => tag,
                    };
                    return Err(if tag == "slur" && child(row.note, "rest").is_some() {
                        at(
                            sign,
                            INVALID_MUSICXML_SLUR,
                            "A slur endpoint requires a pitched head",
                        )
                    } else if pause.is_some() && child(row.note, "rest").is_some() {
                        at(
                            row.note,
                            UNSUPPORTED_HIDDEN_REST_MARK,
                            "A fermata on a removed event needs a printed note on its staff at that time with no conflicting fermata",
                        )
                    } else {
                        at(
                            row.note,
                            UNSUPPORTED_MUSICXML_HIDDEN_HOST,
                            format!(
                                "Printed {description} on a removed event has no unique surviving host at its written staff and cut"
                            ),
                        )
                    });
                };
                if breath {
                    let item = &mut cell.voices.get_mut(voice).expect("located voice")[item];
                    let mark = Mark::Bare(MarkKind::BreathMark);
                    if !item.marks.contains(&mark) {
                        item.marks.push(mark);
                    }
                    let side = notation::placement(sign);
                    let color = sign.attribute("color").map(str::to_owned);
                    if side.is_some() || color.is_some() {
                        let head = &item.heads[notation::representative(&item.heads)];
                        self.names.insert(head.serial());
                        push(
                            &mut out.appearance.mark,
                            notation::mark_style(
                                head.name(&self.id, self.source_names),
                                MarkKind::BreathMark,
                                side,
                                color,
                            ),
                        );
                    }
                    out.notices.push(xml::notice(
                        row.note,
                        HIDDEN_REST_MARK_MOVED,
                        "Breath mark on a removed rest retained at the same cut",
                    ));
                } else if let Some(pause) = pause {
                    let item = &mut cell.voices.get_mut(voice).expect("located voice")[item];
                    let head = &item.heads[head];
                    if !item.marks.contains(&pause) {
                        item.marks.push(pause);
                    }
                    let side = notation::fermata_side(sign)?;
                    let color = sign.attribute("color").map(str::to_owned);
                    if side != Placement::Above || color.is_some() {
                        self.names.insert(head.serial());
                        let of = head.name(&self.id, self.source_names);
                        let style = notation::mark_style(of, MarkKind::Fermata, Some(side), color);
                        let styles = out.appearance.mark.get_or_insert_with(Vec::new);
                        if !styles.contains(&style) {
                            styles.push(style);
                        }
                    }
                    out.notices.push(xml::notice(
                        row.note,
                        HIDDEN_REST_MARK_MOVED,
                        "Fermata on removed event retained at its position",
                    ));
                } else {
                    let address = (voice, item, head);
                    if relation_host
                        .replace(address)
                        .is_some_and(|earlier| earlier != address)
                    {
                        return Err(at(
                            row.note,
                            UNSUPPORTED_MUSICXML_HIDDEN_HOST,
                            "Printed endpoints require different surviving hosts",
                        ));
                    }
                }
            }
            if let Some((voice, index, head)) = relation_host {
                let item = &cell.voices[voice][index];
                self.relations.observe(
                    &item.heads[head],
                    notation::NoteSite {
                        claims: row.note,
                        voice,
                        position: Position { bar, at: row.cut },
                        end: xml::add(row.note, row.cut, item.duration)?,
                    },
                    &self.id,
                    self.source_names,
                    &mut self.names,
                    out,
                )?;
            }
        }
        Ok(())
    }

    fn attributes(
        &mut self,
        node: Xml<'a, 'i>,
        bar: usize,
        offset: Rational,
        interval: (i16, i16),
        cell: &mut Cell<'a, 'i>,
        out: &mut Output,
    ) -> Result<()> {
        if let Some(divisions) = number::<u32>(node, "divisions", INVALID_MUSICXML_DIVISIONS)? {
            if offset != Rational::ZERO {
                return Err(at(
                    node,
                    UNSUPPORTED_MID_MEASURE_ATTRIBUTES,
                    "Divisions must be declared at a measure opening",
                ));
            }
            if divisions == 0 {
                return Err(at(
                    node,
                    INVALID_MUSICXML_DIVISIONS,
                    "Divisions must be positive",
                ));
            }
            self.divisions = divisions;
        }
        if let Some(symbol) = child(node, "part-symbol") {
            return Err(at(
                symbol,
                UNSUPPORTED_MUSICXML_ELEMENT,
                "Unsupported element part-symbol in attributes",
            ));
        }
        if let Some(raw) = value(node, "staves") {
            let staves = context::bounded_staff_number(node, raw, "Invalid number of staves")?;
            self.staves = self.staves.max(staves);
        }
        let context = out.measures[bar]
            .context
            .get_or_insert_with(MeasureContext::default);
        if let Some(transpose) = child(node, "transpose") {
            let (row, _) = context::transpose(transpose, &self.id, offset)?;
            if bar != 0 || offset != Rational::ZERO || interval != (0, 0) {
                out.origins.push(
                    &mut context.transpose,
                    &format!("/music/measures/{bar}/context/transpose"),
                    row,
                    |_| None,
                    transpose,
                );
            }
        }
        for time in children(node, "time") {
            let meter = context::meter(time)?;
            if offset != Rational::ZERO || cell.printed_meter && self.meter.as_ref() != Some(&meter)
            {
                return Err(at(
                    time,
                    UNSUPPORTED_MUSICXML_NON_ALIGNED_METER,
                    "The measure requires one common meter at its starting cut",
                ));
            }
            self.meter = Some(meter);
            cell.printed_meter = true;
            self.time_appearance(time, bar, out)?;
        }
        for style in children(node, "measure-style") {
            if let Some(rest) = child(style, "multiple-rest") {
                let count = rest
                    .text()
                    .unwrap_or("")
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| {
                        at(
                            rest,
                            INVALID_MUSICXML_MEASURE_STYLE,
                            "Multiple-rest requires a nonnegative integer",
                        )
                    })?;
                self.multi_rest |= count >= 2;
                out.multi_rest_claims
                    .push(crate::notices::multi_rests::Claim {
                        part: self.part_index,
                        bar,
                        count,
                        location: xml::location(rest),
                    });
                if rest.has_attribute("use-symbols") {
                    out.notices.push(xml::notice(
                        rest,
                        MUSICXML_MULTI_REST_SYMBOLS_LOSS,
                        "The multi-measure rest uses the standard glyph selection",
                    ));
                }
                if style.has_attribute("number") {
                    out.notices.push(xml::notice(
                        style,
                        MUSICXML_MULTI_REST_STAFF_LOSS,
                        "Multi-measure rest condensation is determined for the Part",
                    ));
                }
            }
        }
        let context = out.measures[bar]
            .context
            .get_or_insert_with(MeasureContext::default);
        for clef in children(node, "clef") {
            let index = context::staff_number(clef, clef.attribute("number"))?;
            if xml::hidden(clef) {
                if !self.ossia_staves.contains(&index) && !self.cutaway_staves.contains(&index) {
                    return Err(at(
                        clef,
                        UNSUPPORTED_MUSICXML_PRINT_OBJECT,
                        "Only the borrowed start clef of a declared ossia may be unprinted",
                    ));
                }
                continue;
            }
            let mut row = context::clef(clef, &self.id, offset, self.source_names)?;
            self.staves = self.staves.max(index);
            if self.clefs_seen.insert(index)
                && row.at.as_deref() == Some("0")
                && !children(node, "clef").any(|other| {
                    other != clef
                        && !xml::hidden(other)
                        && other.attribute("number").unwrap_or("1")
                            == clef.attribute("number").unwrap_or("1")
                        && other.attribute("after-barline") != Some("yes")
                })
            {
                row.at = None;
                let notice = xml::notice(
                    clef,
                    MUSICXML_CLEF_POSITION_LOSS,
                    "The first clef on this staff establishes its opening clef",
                );
                out.notices.push(notice);
            }
            if let Some(existing) = context
                .clef
                .iter_mut()
                .flatten()
                .find(|old| old.at == row.at && old.staff == row.staff)
            {
                if *existing != row {
                    return Err(at(
                        clef,
                        INVALID_CONTEXT,
                        "Conflicting clefs at one position",
                    ));
                }
            } else {
                out.origins.push(
                    &mut context.clef,
                    &format!("/music/measures/{bar}/context/clef"),
                    row,
                    |_| None,
                    clef,
                );
            }
        }
        for key in children(node, "key") {
            if !xml::hidden(key) {
                if let Some(cancel) = child(key, "cancel").filter(|row| {
                    matches!(row.attribute("location"), Some("right" | "before-barline"))
                }) {
                    out.notices.push(xml::notice(
                        cancel,
                        MUSICXML_KEY_CANCELLATION_LOSS,
                        "Cancellation prints in the standard position",
                    ));
                }
                let staff = key
                    .attribute("number")
                    .map(|number| context::staff_number(key, Some(number)))
                    .transpose()?;
                let fifths = value(key, "fifths").and_then(|raw| raw.parse::<i8>().ok());
                for staff in
                    (1..=self.staves).filter(|number| staff.is_none_or(|staff| staff == *number))
                {
                    if let Some(cancel) = child(key, "cancel") {
                        let requested = cancel.text().and_then(|raw| raw.trim().parse::<i8>().ok());
                        let before = self.source_fifths.get(&staff).copied();
                        let cancels = before.zip(fifths).is_some_and(|(before, after)| {
                            before != 0
                                && (before.signum() != after.signum()
                                    || before.unsigned_abs() > after.unsigned_abs())
                        });
                        if requested != before || !cancels {
                            out.notices.push(xml::notice(
                                cancel,
                                MUSICXML_KEY_CANCELLATION_LOSS,
                                "The cancellation glyphs follow the actual change of key",
                            ));
                        }
                    }
                    if let Some(fifths) = fifths {
                        self.source_fifths.insert(staff, fifths);
                    } else {
                        self.source_fifths.remove(&staff);
                    }
                }
                out.origins.push(
                    &mut context.key,
                    &format!("/music/measures/{bar}/context/key"),
                    context::key(key, &self.id, offset, interval, self.source_names)?,
                    |_| None,
                    key,
                );
            } else if bar != 0 {
                let only = key
                    .attribute("number")
                    .map(|number| context::staff_number(key, Some(number)))
                    .transpose()?;
                for staff in
                    (1..=self.staves).filter(|staff| only.is_none_or(|only| only == *staff))
                {
                    if !self.cutaway_staves.contains(&staff) {
                        out.notices.push(xml::notice(
                            key,
                            HIDDEN_KEY_CHANGE_DROPPED,
                            "Omitted an unprinted key change",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

fn octave_directions_between<'a, 'i>(
    first: Xml<'a, 'i>,
    last: usize,
) -> impl Iterator<Item = Xml<'a, 'i>> {
    first
        .next_siblings()
        .skip(1)
        .filter(|row| row.is_element())
        .take_while(move |row| {
            row.range().start < last && !matches!(row.tag_name().name(), "backup" | "forward")
        })
        .filter(|row| {
            row.has_tag_name("direction")
                && children(*row, "direction-type")
                    .any(|group| child(group, "octave-shift").is_some())
        })
}

fn complete_voice_extent<'a, 'i>(
    tail: impl Iterator<Item = Xml<'a, 'i>>,
    divisions: u32,
    rounded: &BTreeMap<usize, Rational>,
) -> Result<Option<(Xml<'a, 'i>, Rational)>> {
    let mut extent = Rational::ZERO;
    let mut voice = None;
    let mut first = None;
    for row in tail.take_while(|row| !row.has_tag_name("backup")) {
        match row.tag_name().name() {
            "note" => {
                let key = value(row, "voice").unwrap_or("1");
                if voice.replace(key).is_some_and(|earlier| earlier != key) {
                    return Ok(None);
                }
                if child(row, "grace").is_some() || child(row, "chord").is_some() {
                    continue;
                }
                first.get_or_insert(row);
            }
            "forward" => return Ok(None),
            "attributes" if child(row, "divisions").is_some() => return Ok(None),
            _ => continue,
        }
        let duration = rounded
            .get(&row.range().start)
            .copied()
            .map_or_else(|| read_duration(row, divisions), Ok)?;
        extent = xml::add(row, extent, duration)?;
    }
    Ok(first.map(|row| (row, extent)))
}

pub(super) fn attach_boundary_graces(
    cells: &mut [Cell<'_, '_>],
    part: &PartReader<'_, '_, '_>,
    out: &mut Output,
) -> Result<()> {
    for (bar, length) in out.lengths.iter().copied().enumerate() {
        let pending = std::mem::take(&mut cells[bar].boundary_graces);
        for graces in pending {
            let first = &graces[0];
            let tail = first.at == Rational::ZERO;
            if graces.iter().any(|grace| {
                let xml = child(grace.xml, "grace").expect("written grace");
                xml.has_attribute(if tail {
                    "steal-time-following"
                } else {
                    "steal-time-previous"
                })
            }) || !tail && first.at != length
            {
                return Err(grace_attachment(first.xml));
            }
            let neighbour = if tail {
                bar.checked_sub(1)
            } else {
                Some(bar + 1).filter(|&next| next < cells.len())
            }
            .ok_or_else(|| grace_attachment(first.xml))?;
            let left = bar.min(neighbour);
            let right = bar.max(neighbour);
            if part.routes.has_control_at_boundary(left, out.lengths[left]) {
                return Err(grace_attachment(first.xml));
            }
            let staff_at_cut = |staff| {
                graces
                    .iter()
                    .flat_map(|grace| &grace.heads)
                    .any(|head| self::staff(&part.id, head.staff, part.source_names) == staff)
            };
            let at_cut = |offset: Option<&str>, cut| {
                offset
                    .and_then(|value| value.parse::<Rational>().ok())
                    .unwrap_or_default()
                    == cut
            };
            if [(left, out.lengths[left]), (right, Rational::ZERO)]
                .into_iter()
                .any(|(index, cut)| {
                    out.measures[index].context.as_ref().is_some_and(|context| {
                        context
                            .transpose
                            .iter()
                            .flatten()
                            .any(|row| row.part == part.id && at_cut(row.at.as_deref(), cut))
                            || context.clef.iter().flatten().any(|row| {
                                at_cut(row.at.as_deref(), cut) && staff_at_cut(row.staff.as_str())
                            })
                    }) || part.direction_lines.has_staff_sign(index, cut)
                })
            {
                return Err(grace_attachment(first.xml));
            }
            let mut candidates = cells[neighbour]
                .voices
                .values_mut()
                .flatten()
                .filter(|item| {
                    item.times.is_none()
                        && item.heads.iter().any(|head| pitch_head(&head.head))
                        && (if tail {
                            item.at.checked_add(item.duration) == Ok(out.lengths[neighbour])
                        } else {
                            item.at == Rational::ZERO
                        })
                        && grace_has_slur(&graces, item, tail)
                });
            let host = candidates
                .next()
                .filter(|_| candidates.next().is_none())
                .ok_or_else(|| grace_attachment(first.xml))?;
            let slot = if tail {
                &mut host.tail_graces
            } else {
                &mut host.graces
            };
            if !slot.is_empty() {
                return Err(grace_attachment(first.xml));
            }
            out.notices.push(xml::notice(
                first.xml,
                SOURCE_REPAIRED,
                "A complete slur identifies the unique grace host across the measure boundary",
            ));
            *slot = graces;
        }
    }
    Ok(())
}

fn pitch_head(head: &Head) -> bool {
    mujson_core::NoteKind::of(&head.note) == mujson_core::NoteKind::Pitched
}

pub(super) fn finish_shared_stems(
    cells: &[Cell<'_, '_>],
    part: &mut PartReader<'_, '_, '_>,
    out: &mut Output,
) -> Result<()> {
    for cell in cells {
        if !cell
            .voices
            .values()
            .flatten()
            .any(|item| !item.heads.is_empty() && child(item.xml, "chord").is_some())
        {
            continue;
        }
        let mut chords = BTreeMap::<_, Vec<_>>::new();
        for item in cell
            .voices
            .values()
            .flatten()
            .filter(|item| !item.heads.is_empty())
        {
            let mut leader = item.xml;
            while child(leader, "chord").is_some() {
                let Some(previous) = leader
                    .prev_sibling_element()
                    .filter(|row| row.has_tag_name("note"))
                else {
                    break;
                };
                leader = previous;
            }
            chords.entry(leader.range().start).or_default().push(item);
        }
        for members in chords.values().filter(|members| members.len() > 1) {
            let first = members[0];
            let staff = first.heads[0].staff;
            let mut directions = BTreeSet::new();
            let mut colors = BTreeSet::new();
            let valid = members.len() == 2
                && members.iter().all(|item| {
                    item.at == first.at
                        && !matches!(
                            item.kind.as_str(),
                            "1" | "breve" | "long" | "maxima" | "measure"
                        )
                        && item.heads.iter().all(|head| {
                            if let Some(stem) =
                                child(head.xml, "stem").filter(|row| !xml::hidden(*row))
                            {
                                directions.extend(
                                    stem.text().map(str::trim).filter(|dir| !dir.is_empty()),
                                );
                                colors.extend(stem.attribute("color"));
                            }
                            head.staff == staff
                                && pitch_head(&head.head)
                                && value(head.xml, "voice").is_some()
                                && child(head.xml, "beam").is_none()
                        })
                });
            if !valid || directions.contains("none") || directions.len() > 1 || colors.len() > 1 {
                return Err(at(
                    members[1].xml,
                    INVALID_MUSICXML_CHORD,
                    "A mixed chord requires two explicit, pitched, unbeamed voices with a compatible stem on one staff",
                ));
            }
            let items = [members[0], members[1]].map(|item| {
                let head = &item.heads[notation::representative(&item.heads)];
                part.shared_stems.insert(head.serial());
                part.names.insert(head.serial());
                head.name(&part.id, part.source_names)
            });
            push(
                &mut out.appearance.shared_stem,
                SharedStemStyle {
                    items,
                    direction: directions
                        .first()
                        .map(|value| {
                            value.parse().map_err(|()| {
                                at(
                                    first.xml,
                                    INVALID_APPEARANCE_PROPERTIES,
                                    "Value is outside the permitted vocabulary",
                                )
                            })
                        })
                        .transpose()?,
                    color: colors.first().map(|value| (*value).to_owned()),
                    size: None,
                },
            );
        }
    }
    Ok(())
}

pub(super) fn voice_homes<'a>(cells: &[Cell<'a, '_>]) -> BTreeMap<&'a str, HomeStaff> {
    let mut homes = BTreeMap::<_, HomeStaff>::new();
    for cell in cells {
        for (&voice, items) in &cell.voices {
            for item in items {
                for head in item.heads.iter().chain(
                    item.graces
                        .iter()
                        .chain(&item.tail_graces)
                        .flat_map(|grace| &grace.heads),
                ) {
                    homes.entry(voice).or_default().register(head);
                }
            }
        }
    }
    homes
}

pub(super) fn finish_fingerings(
    cells: &mut [Cell<'_, '_>],
    part: &mut PartReader<'_, '_, '_>,
    out: &mut Output,
) -> Result<()> {
    for item in cells
        .iter_mut()
        .flat_map(|cell| cell.voices.values_mut().flatten())
    {
        part.finish_fingerings(&mut item.heads, out)?;
        for grace in item.graces.iter_mut().chain(&mut item.tail_graces) {
            part.finish_fingerings(&mut grace.heads, out)?;
        }
    }
    Ok(())
}

pub(super) fn report_optional_material(cells: &[Cell<'_, '_>], part: usize, out: &mut Output) {
    for candidate in &out.words_candidates {
        let Some((site, staff)) = candidate.optional_site(part) else {
            continue;
        };
        let Some(limit) = site.at.checked_add(Rational::ONE).ok() else {
            continue;
        };
        if cells[site.bar].voices.values().flatten().any(|item| {
            (site.at..=limit).contains(&item.at)
                && item.heads.iter().any(|head| {
                    pitch_head(&head.head)
                        && staff.is_none_or(|number| head.staff == number)
                        && (crate::notices::small_note(head.xml)
                            || child(head.xml, "notehead")
                                .is_some_and(|glyph| glyph.attribute("parentheses") == Some("yes")))
                })
        }) {
            out.notices.push(candidate.optional_notice());
        }
    }
}

pub(super) fn grace_cuts(cells: &[Cell<'_, '_>]) -> Result<BTreeMap<usize, (Position, i64)>> {
    let mut result = BTreeMap::new();
    for (bar, cell) in cells.iter().enumerate() {
        for item in cell.voices.values().flatten() {
            for (graces, at, base) in [
                (&item.graces, item.at, -(item.graces.len() as i64)),
                (
                    &item.tail_graces,
                    xml::add(item.xml, item.at, item.duration)?,
                    i64::MIN / 2,
                ),
            ] {
                for (i, grace) in graces.iter().enumerate() {
                    for head in &grace.heads {
                        result.insert(head.serial(), (Position { bar, at }, base + i as i64));
                    }
                }
            }
        }
    }
    Ok(result)
}

pub(super) fn report_directions_in_grace_runs(
    cells: &[Cell<'_, '_>],
    notices: &mut Vec<Diagnostic>,
) {
    let mut reported = BTreeSet::new();
    for item in cells.iter().flat_map(|cell| cell.voices.values().flatten()) {
        for (graces, before) in [(&item.graces, true), (&item.tail_graces, false)] {
            let Some(first) = graces.first().map(|grace| grace.xml) else {
                continue;
            };
            let limit = if before {
                item.xml
            } else {
                graces.last().expect("nonempty grace run").xml
            };
            let crosses_bar = first.parent() != limit.parent();
            let openers = |row: &Xml<'_, '_>| {
                matches!(row.tag_name().name(), "backup" | "forward")
                    || row.has_tag_name("note")
                        && child(*row, "grace").is_none()
                        && child(*row, "chord").is_none()
            };
            let leading = first
                .next_siblings()
                .skip(1)
                .filter(Xml::is_element)
                .take_while(|row| row.range().start < limit.range().start && !openers(row));
            let continuation = limit
                .prev_siblings()
                .skip(1)
                .filter(Xml::is_element)
                .take_while(|row| crosses_bar && !openers(row));
            for direction in leading.chain(continuation).filter(|row| {
                row.has_tag_name("direction")
                    && value(*row, "offset").is_none_or(|offset| offset.parse::<i32>() == Ok(0))
            }) {
                for sign in children(direction, "direction-type").flat_map(xml::elements) {
                    if !xml::hidden(sign)
                        && (matches!(
                            sign.tag_name().name(),
                            "words" | "symbol" | "dynamics" | "wedge"
                        ) || sign.has_tag_name("pedal")
                            && sign.attribute("type") == Some("change"))
                        && reported.insert(sign.range().start)
                    {
                        notices.push(xml::notice(
                            sign,
                            MUSICXML_DIRECTION_BEFORE_GRACES,
                            "The direction stands before the grace notes at the same cut",
                        ));
                    }
                }
            }
        }
    }
}

impl<'a, 'i> Cell<'a, 'i> {
    pub(super) fn emit(
        self,
        bar: usize,
        part: &PartReader<'_, '_, '_>,
        homes: &BTreeMap<&'a str, (String, u16)>,
        lanes: &mut BTreeMap<&'a str, beams::Lane>,
        lyrics: &mut notation::Lyrics<'a, 'i>,
        out: &mut Output,
    ) -> Result<()> {
        let mut voices: Vec<_> = self.voices.into_iter().collect();
        voices.sort_by_key(|(voice, _)| {
            part.source_voice_order
                .get(voice)
                .copied()
                .unwrap_or(usize::MAX)
        });
        for (voice, mut items) in voices {
            let beam_lane = lanes.entry(voice).or_default();
            let home = homes.get(voice);
            items.sort_by_key(|item| item.at);
            if let [item] = items.as_mut_slice() {
                if item.at == Rational::ZERO
                    && item.duration == out.lengths[bar]
                    && child(item.xml, "type").is_none()
                    && child(item.xml, "rest")
                        .is_some_and(|rest| rest.attribute("measure").is_none())
                    && item.ratio == Ratio::ONE
                    && item.start_tuplets.is_empty()
                {
                    item.kind = "measure".into();
                    item.dots = None;
                }
            }
            pair_tuplets(&mut items)?;
            if home.is_none() {
                for claim in items.iter().flat_map(|item| &item.start_tuplets) {
                    validate_hidden_tuplet(claim)?;
                }
                continue;
            }
            let mut list = Vec::new();
            let mut unit = 0;
            let mut tuplets = Vec::<TupletOpen<'_, '_>>::new();
            let mut cursor = Rational::ZERO;
            for (index, mut item) in items.into_iter().enumerate() {
                let source = item.xml;
                let visible = !item.heads.is_empty();
                let mut effective = tuplets.iter().try_fold(Rational::ONE, |scale, group| {
                    xml::mul(source, scale, group.claim.ratio.scale())
                })?;
                match item.at.cmp(&cursor) {
                    Ordering::Less => {
                        return Err(at(
                            source,
                            UNSUPPORTED_VOICE_OVERLAP,
                            "Successive items in one voice overlap",
                        ));
                    }
                    Ordering::Greater => {
                        let gap = xml::sub(source, item.at, cursor)?;
                        let written = xml::div(source, gap, effective)?;
                        append(
                            &mut list,
                            &mut tuplets,
                            Item::Space(Space {
                                space: written.to_string(),
                            }),
                        );
                    }
                    Ordering::Equal => {}
                }
                for start in std::mem::take(&mut item.start_tuplets) {
                    let expected = xml::mul(source, effective, start.normal_value)?;
                    effective = xml::mul(source, effective, start.ratio.scale())?;
                    tuplets.push(TupletOpen {
                        claim: start,
                        items: Vec::new(),
                        implicit: false,
                        extent: Rational::ZERO,
                        target: Rational::ZERO,
                        appearance_pending: true,
                        source_extent: Some((item.at, expected, item.divisions)),
                        hidden_cue: false,
                    });
                }
                let measured_tremolo = item
                    .heads
                    .iter()
                    .any(|head| out.measured_tremolo_heads.contains(&head.serial()));
                if tuplets.is_empty() && item.ratio != Ratio::ONE && !measured_tremolo {
                    let tremolo = notation::notations(source)
                        .filter(|row| row.has_tag_name("ornaments"))
                        .flat_map(|group| children(group, "tremolo"))
                        .any(|mark| matches!(mark.attribute("type"), Some("start" | "stop")));
                    if visible && !tremolo {
                        return Err(at(
                            source,
                            UNSUPPORTED_MUSICXML_UNMARKED_TUPLET,
                            "A time modification requires an enclosing written tuplet",
                        ));
                    }
                    effective = item.ratio.scale();
                    let target = xml::mul(
                        source,
                        item.normal_unit,
                        Rational::new(i64::from(item.ratio.normal), 1).expect("integer"),
                    )?;
                    tuplets.push(TupletOpen {
                        claim: TupletStart {
                            node: source,
                            number: "",
                            ratio: item.ratio,
                            normal_value: target,
                            stop: None,
                            last: 0,
                        },
                        items: Vec::new(),
                        implicit: true,
                        extent: Rational::ZERO,
                        target,
                        appearance_pending: false,
                        source_extent: None,
                        hidden_cue: false,
                    });
                }
                let written_scale = if measured_tremolo {
                    xml::mul(source, effective, Rational::new(1, 2).expect("half"))?
                } else {
                    effective
                };
                if visible
                    && xml::mul(source, item.written, written_scale)? != item.duration
                    && item.kind != "measure"
                {
                    return Err(at(
                        source,
                        UNREPRESENTABLE_DURATION,
                        "Source duration disagrees with the written value and tuplets",
                    ));
                }
                cursor = xml::add(source, item.at, item.duration)?;
                let elapsed = item.duration;
                if !visible && child(source, "cue").is_some() {
                    for group in &mut tuplets {
                        group.hidden_cue = true;
                    }
                }
                let source_path = home.map(|(voice_id, _)| {
                    let voice = super::source::escape(voice_id);
                    let mut path = format!("/music/measures/{bar}/voices/{voice}");
                    let mut slot = list.len();
                    for group in &tuplets {
                        path = format!("{path}/{slot}");
                        out.origins.record(path.clone(), None, group.claim.node);
                        path.push_str("/items");
                        slot = group.items.len();
                    }
                    format!("{path}/{slot}")
                });
                let canonical = if visible {
                    let (voice_id, home) = home.expect("voice with printed notes was registered");
                    let site = (bar, voice_id.as_str(), unit);
                    unit += 1;
                    out.accidental_claims.observe(
                        site,
                        &part.id,
                        accidentals::Layer::Main,
                        &item.heads,
                    )?;
                    for (i, grace) in item.graces.iter().enumerate() {
                        out.accidental_claims.observe(
                            site,
                            &part.id,
                            accidentals::Layer::Grace(i),
                            &grace.heads,
                        )?;
                    }
                    for (i, grace) in item.tail_graces.iter().enumerate() {
                        out.accidental_claims.observe(
                            site,
                            &part.id,
                            accidentals::Layer::Tail(i),
                            &grace.heads,
                        )?;
                    }
                    for (depth, group) in tuplets.iter_mut().enumerate() {
                        if group.appearance_pending {
                            item.tuplet_appearance(part, &group.claim, depth as u32 + 1, out)?;
                            group.appearance_pending = false;
                        }
                    }
                    notation::item_appearance(&mut item.heads, part, &item.kind, out)?;
                    beam_lane.write(item.xml, &mut item.heads, part, &item.kind, None, out)?;
                    for group in [&mut item.graces, &mut item.tail_graces] {
                        let mut lane = beams::Lane::default();
                        for (index, grace) in group.iter_mut().enumerate() {
                            notation::item_appearance(&mut grace.heads, part, &grace.kind, out)?;
                            lane.write(
                                grace.xml,
                                &mut grace.heads,
                                part,
                                &grace.kind,
                                Some(index),
                                out,
                            )?;
                        }
                        lane.finish()?;
                    }
                    item.emit(
                        part,
                        *home,
                        bar,
                        voice,
                        lyrics,
                        out,
                        source_path.as_deref().expect("visible voice"),
                    )?
                } else {
                    if let Some(path) = source_path {
                        out.origins.record(path, None, source);
                    }
                    beam_lane.gap(source, !tuplets.is_empty(), out)?;
                    Item::Space(Space {
                        space: xml::div(source, elapsed, effective)?.to_string(),
                    })
                };
                append(&mut list, &mut tuplets, canonical);
                if let Some(group) = tuplets.last_mut().filter(|group| group.implicit) {
                    group.extent = xml::add(source, group.extent, elapsed)?;
                }
                while tuplets.last().is_some_and(|group| {
                    if group.implicit {
                        group.extent >= group.target
                    } else {
                        group.claim.last == index
                    }
                }) {
                    close(&mut list, &mut tuplets, cursor)?;
                }
                if tuplets
                    .iter()
                    .any(|group| !group.implicit && group.claim.last <= index)
                {
                    return Err(at(source, TUPLET, "Crossing written tuplet groups"));
                }
            }
            if let Some(group) = tuplets.last() {
                return Err(at(
                    group.claim.node,
                    TUPLET,
                    "Tuplet does not close in the measure",
                ));
            }
            if let Some((voice_id, _)) = home.filter(|_| !list.is_empty()) {
                let table = out.measures[bar]
                    .voices
                    .get_or_insert_with(|| NamedRows(Vec::new()));
                table.0.push((voice_id.clone(), list));
            }
        }
        Ok(())
    }
}

fn append(list: &mut Vec<Item>, tuplets: &mut [TupletOpen<'_, '_>], item: Item) {
    if let Some(group) = tuplets.last_mut() {
        group.items.push(item);
    } else {
        list.push(item);
    }
}

fn close(list: &mut Vec<Item>, tuplets: &mut Vec<TupletOpen<'_, '_>>, end: Rational) -> Result<()> {
    let group = tuplets.pop().expect("open tuplet");
    let ratio = group.claim.ratio;
    if let Some((start, expected, divisions)) = group.source_extent.filter(|_| !group.hidden_cue) {
        let node = group.claim.node;
        let delta = xml::sub(node, xml::sub(node, end, start)?, expected)?;
        let tick = Rational::new(1, divisions).expect("positive source divisions");
        let negative_tick = Rational::new(-1, divisions).expect("positive source divisions");
        if delta <= negative_tick || delta >= tick {
            return Err(at(
                group.claim.node,
                INVALID_TUPLET_CONTENT,
                "A source tuplet spans its normal count of normal notes (scaled by its enclosing tuplets)",
            ));
        }
    }
    if ratio == Ratio::ONE {
        return Err(at(
            group.claim.node,
            INVALID_TUPLET_COVERAGE,
            "Printed tuplet marks require a change in written time",
        ));
    }
    let item = if group
        .items
        .iter()
        .all(|item| matches!(item, Item::Space(_)))
    {
        let node = group.claim.node;
        if !group.implicit {
            validate_hidden_tuplet(&group.claim)?;
        }
        let written = group.items.iter().try_fold(Rational::ZERO, |sum, item| {
            let Item::Space(space) = item else {
                unreachable!("space-only tuplet")
            };
            xml::add(node, sum, space.space.parse().expect("written rational"))
        })?;
        Item::Space(Space {
            space: xml::mul(node, written, ratio.scale())?.to_string(),
        })
    } else {
        Item::Tuplet(Tuplet {
            tuplet: format!("{}:{}", ratio.actual, ratio.normal),
            items: group.items,
        })
    };
    append(list, tuplets, item);
    Ok(())
}

fn validate_hidden_tuplet(claim: &TupletStart<'_, '_>) -> Result<()> {
    let node = claim.node;
    let boundary = claim.stop.unwrap_or(node);
    if !tuplet_hidden(node)
        && (node
            .attribute("show-number")
            .or_else(|| boundary.attribute("show-number"))
            != Some("none")
            || node
                .attribute("bracket")
                .or_else(|| boundary.attribute("bracket"))
                != Some("no"))
    {
        return Err(at(
            node,
            UNSUPPORTED_TUPLET_CONTENT,
            "A printed tuplet with only hidden members has no supported notation anchor",
        ));
    }
    Ok(())
}

fn tuplet_hidden(node: Xml<'_, '_>) -> bool {
    node.attribute("print-object") == Some("no")
        || node.parent_element().is_some_and(|parent| {
            parent.has_tag_name("notations") && parent.attribute("print-object") == Some("no")
        })
}

impl<'a, 'i> Written<'a, 'i> {
    fn tuplet_appearance(
        &mut self,
        part: &PartReader<'_, '_, '_>,
        claim: &TupletStart<'_, '_>,
        depth: u32,
        out: &mut Output,
    ) -> Result<()> {
        let node = claim.node;
        let mut print_bracket = match node.attribute("bracket") {
            Some("yes") => Some(true),
            Some("no") => Some(false),
            None => None,
            _ => return Err(at(node, TUPLET, "Tuplet bracket requires yes or no")),
        };
        let (mut number, mut text) = match node.attribute("show-number") {
            None | Some("actual") => (None, None),
            Some("both") => (Some("ratio".into()), None),
            Some("none") => (None, Some(String::new())),
            _ => return Err(at(node, TUPLET, "Invalid tuplet number display")),
        };
        if tuplet_hidden(node) || claim.stop.is_some_and(tuplet_hidden) {
            number = None;
            text = Some(String::new());
            print_bracket = Some(print_bracket.unwrap_or(false));
        } else if claim.stop.is_some_and(|stop| {
            stop.attribute("show-number") == Some("none") && stop.attribute("bracket") == Some("no")
        }) {
            number = None;
            text = Some(String::new());
            print_bracket = Some(false);
        }
        let placement = notation::placement(node)
            .filter(|_| text.as_deref() != Some("") || print_bracket != Some(false));
        let bracket_shape = node
            .attribute("line-shape")
            .or_else(|| claim.stop.and_then(|stop| stop.attribute("line-shape")))
            .map(|shape| {
                shape.parse().map_err(|()| {
                    at(
                        node,
                        INVALID_APPEARANCE_PROPERTIES,
                        "Value is outside the permitted vocabulary",
                    )
                })
            })
            .transpose()?;
        if matches!(node.attribute("show-type"), Some("actual" | "both")) {
            out.notices.push(xml::notice(
                node,
                MUSICXML_TUPLET_TYPE_GLYPH_LOSS,
                "Omitted the note-type glyphs from the tuplet label",
            ));
        }
        let color = node.attribute("color").map(str::to_owned);
        if print_bracket.is_some()
            || number.is_some()
            || text.is_some()
            || placement.is_some()
            || color.is_some()
            || bracket_shape.is_some()
        {
            let index = notation::representative(&self.heads);
            let of = self.heads[index].name(&part.id, part.source_names);
            self.heads[index].head.id = Some(of.clone());
            push(
                &mut out.appearance.tuplet,
                TupletStyle {
                    of,
                    depth,
                    enclosure: None,
                    number,
                    text,
                    print_bracket,
                    bracket_shape,
                    placement,
                    color,
                    size: None,
                    font: None,
                },
            );
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments)]
    fn emit(
        mut self,
        part: &PartReader<'_, '_, '_>,
        home: u16,
        bar: usize,
        voice: &'a str,
        lyrics: &mut notation::Lyrics<'a, 'i>,
        out: &mut Output,
        path: &str,
    ) -> Result<Item> {
        let anchor_staff = self.heads[0].staff;
        let graces = self
            .graces
            .drain(..)
            .enumerate()
            .map(|(i, row)| {
                row.emit_grace(
                    part,
                    anchor_staff,
                    &mut out.origins,
                    &format!("{path}/graces/{i}"),
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let tail = self
            .tail_graces
            .drain(..)
            .enumerate()
            .map(|(i, row)| {
                row.emit_grace(
                    part,
                    anchor_staff,
                    &mut out.origins,
                    &format!("{path}/tail_graces/{i}"),
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let graces = (!graces.is_empty()).then_some(graces);
        let tail_graces = (!tail.is_empty()).then_some(tail);
        let marks = (!self.marks.is_empty()).then_some(self.marks);
        let representative = notation::representative(&self.heads);
        let at_pos = Position { bar, at: self.at };
        let silent = self.heads.iter().all(|row| row.head.cue.is_some());
        let mut referenced = false;
        for row in &self.heads {
            referenced |= lyrics.observe(row, at_pos, voice, silent, out, || {
                self.heads[representative].name(&part.id, part.source_names)
            })?;
        }
        if referenced {
            let id = self.heads[representative].name(&part.id, part.source_names);
            self.heads[representative].head.id = Some(id);
        }
        let chord = self.heads.len() > 1;
        if chord {
            out.origins.record(path.into(), None, self.xml);
        }
        let heads: Vec<_> = self
            .heads
            .into_iter()
            .enumerate()
            .map(|(i, mut row)| {
                row.assign(part, home);
                row.locate(&mut out.origins, path, chord, i);
                row.head
            })
            .collect();
        if heads.len() == 1 {
            let head = heads.into_iter().next().expect("one head");
            Ok(Item::Note(Note {
                id: head.id,
                staff: head.staff,
                note: head.note,
                r#type: self.kind.parse().expect("checked written value"),
                dots: self.dots,
                times: self.times,
                of: None,
                cue: head.cue,
                marks: combine(marks, head.marks),
                fingering: head.fingering,
                graces,
                tail_graces,
            }))
        } else {
            Ok(Item::Chord(Chord {
                r#type: self.kind.parse().expect("checked written value"),
                dots: self.dots,
                times: self.times,
                of: None,
                marks,
                graces,
                chord: heads,
                tail_graces,
            }))
        }
    }

    fn emit_grace(
        self,
        part: &PartReader<'_, '_, '_>,
        home: u16,
        origins: &mut super::source::Origins,
        path: &str,
    ) -> Result<Grace> {
        let chord = self.heads.len() > 1;
        if chord {
            origins.record(path.into(), None, self.xml);
        }
        let marks = (!self.marks.is_empty()).then_some(self.marks);
        let heads = self
            .heads
            .into_iter()
            .enumerate()
            .map(|(i, mut row)| {
                if row.head.cue.is_some() || !pitch_head(&row.head) {
                    return Err(at(
                        row.xml,
                        UNSUPPORTED_GRACE_CONTENT,
                        "Grace notes must be pitched and inherit their host's cue status",
                    ));
                }
                row.assign(part, home);
                row.locate(origins, path, chord, i);
                Ok(row.head)
            })
            .collect::<Result<Vec<_>>>()?;
        if heads.len() == 1 {
            let head = heads.into_iter().next().expect("one head");
            Ok(Grace::Note(GraceNote {
                id: head.id,
                staff: head.staff,
                note: head.note,
                r#type: self.kind.parse().expect("checked written value"),
                dots: self.dots,
                marks: combine(marks, head.marks),
                fingering: head.fingering,
                slash: self.slash,
            }))
        } else {
            Ok(Grace::Chord(GraceChord {
                r#type: self.kind.parse().expect("checked written value"),
                dots: self.dots,
                marks,
                slash: self.slash,
                chord: heads,
            }))
        }
    }
}

impl SourceHead<'_, '_> {
    fn locate(&self, origins: &mut super::source::Origins, path: &str, chord: bool, index: usize) {
        let path = if chord {
            format!("{path}/chord/{index}")
        } else {
            path.into()
        };
        origins.record(path, self.head.id.as_deref(), self.xml);
    }

    fn assign(&mut self, part: &PartReader<'_, '_, '_>, home: u16) {
        if self.name.source.is_some() || part.names.contains(&self.serial()) {
            self.head.id = Some(self.name(&part.id, part.source_names));
        }
        if self.staff != home {
            self.head.staff = Some(staff(&part.id, self.staff, part.source_names));
        }
    }
}

fn combine(left: Option<Vec<Mark>>, right: Option<Vec<Mark>>) -> Option<Vec<Mark>> {
    match (left, right) {
        (Some(mut left), Some(right)) => {
            left.extend(right);
            Some(left)
        }
        (left, right) => left.or(right),
    }
}
