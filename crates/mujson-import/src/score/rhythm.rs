use super::*;
use mujson_core::codes::*;
use mujson_core::written_value_duration;
use percussion::Tone;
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
                .ok_or_else(|| {
                    at(
                        node,
                        TUPLET,
                        format!(
                            "Give {} a whole number from 1 to 64",
                            name.replace('-', " ")
                        ),
                    )
                })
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
    pub(super) pitch: Option<Tone>,
    pub(super) auxiliary: Vec<notation::OrnamentAux<'a, 'i>>,
    pub(super) points: Vec<point::Point<'a, 'i>>,
    /// The source of each figure, and whether it stands in round brackets.
    pub(super) fingering_sources: Vec<(Xml<'a, 'i>, bool)>,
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
            "This grace note specifies extra time. MuJSON cannot record that setting",
        ));
    }
    for attribute in ["steal-time-previous", "steal-time-following"] {
        if let Some(raw) = grace.attribute(attribute) {
            let value = xml::decimal_value(grace, raw, INVALID_MUSICXML_NUMBER)?;
            if value < Rational::ZERO || value > Rational::new(100, 1).expect("percentage") {
                return Err(at(
                    grace,
                    INVALID_MUSICXML_GRACE,
                    "Give the percentage of time borrowed for the grace note as a number from 0 \
                     to 100",
                ));
            }
            if value != Rational::ZERO {
                return Err(at(
                    grace,
                    timing,
                    "This grace note specifies how much time to borrow from a neighboring \
                     note. MuJSON cannot record that amount, so remove the timing percentage \
                     to import it",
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
        "It is unclear which note in this voice the grace notes belong to",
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
    /// The time signature of the part, and the common one of the measure.
    pub(super) meter: Option<Meter>,
    pub(super) common: Option<Meter>,
    pub(super) printed_meter: bool,
    /// What the note values of the part are multiplied by.
    scale: Rational,
    pub(super) used: Rational,
    pub(super) measure_rest: Option<Rational>,
    /// The latest end of hidden rests that run on past the bar, and the first of them.
    pub(super) overrun: Option<(Rational, Xml<'a, 'i>)>,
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

/// Exact lengths of notes, rests and movements that replace the lengths in the file,
/// indexed by the start of each element in the source.
#[derive(Clone, Copy)]
pub(super) struct Durations<'m>(pub(super) &'m BTreeMap<usize, Rational>);

impl Durations<'_> {
    pub(super) fn of(self, node: Xml<'_, '_>, divisions: u32) -> Result<Rational> {
        self.0
            .get(&node.range().start)
            .copied()
            .map_or_else(|| read_duration(node, divisions), Ok)
    }
}

pub(super) fn read_duration(node: Xml<'_, '_>, divisions: u32) -> Result<Rational> {
    if divisions == 0 {
        return Err(at(
            node,
            INVALID_MUSICXML_DIVISIONS,
            "Set divisions to a positive number before the first duration",
        ));
    }
    let ticks = number::<i64>(node, "duration", DURATION)?.ok_or_else(|| {
        at(
            node,
            DURATION,
            "This note, rest or change of position needs a duration",
        )
    })?;
    // A movement by nothing is outside MusicXML, but says where it goes.
    let least = i64::from(node.has_tag_name("note"));
    if ticks < least {
        return Err(at(
            child(node, "duration").unwrap_or(node),
            INVALID_MUSICXML_NUMBER,
            if least == 0 {
                "Use a duration of zero or more"
            } else {
                "Give this note or rest a duration greater than zero"
            },
        ));
    }
    Rational::new(ticks, divisions).map_err(|error| at(node, DURATION, error))
}

fn prove_cursor_start<'a, 'i>(
    row: Xml<'a, 'i>,
    movement: Xml<'a, 'i>,
    divisions: u32,
    rounded: Durations<'_>,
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
                "Moving between voices takes the music to a time that fits no other voice. Check \
                 how far the file moves back or forward",
            )
        })
}

fn transposition_changes(
    content: Xml<'_, '_>,
    part: &str,
    mut divisions: u32,
    rounded: Durations<'_>,
    nominal: Option<Rational>,
) -> Result<BTreeMap<Rational, (i16, i16)>> {
    let mut changes = BTreeMap::new();
    if !children(content, "attributes").any(|row| child(row, "transpose").is_some()) {
        return Ok(changes);
    }
    let mut cursor = Rational::ZERO;
    let mut furthest = Rational::ZERO;
    // Two transpositions with no note or movement between them: the later one holds.
    let mut superseded = false;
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
                        .is_some_and(|prior| prior != interval && !superseded)
                    {
                        return Err(at(
                            transpose,
                            INVALID_MUSICXML_TRANSPOSE,
                            "Two different transpositions begin here. Choose one transposition \
                             for this part",
                        ));
                    }
                    superseded = true;
                }
            }
            "backup" | "forward" => {
                superseded = false;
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
                let duration = rounded.of(row, divisions)?;
                cursor = xml::add(row, cursor, duration)?;
                superseded = false;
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
    rounded: Durations<'_>,
) -> Result<Xml<'a, 'i>> {
    let mut movement = row;
    loop {
        let duration = rounded.of(movement, divisions)?;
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
        "The duration does not tell which note value to print. Give the note a type",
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
            .ok_or_else(|| at(node, TUPLET, "This tuplet has an unknown note value"))?;
        u8::try_from(dots)
            .ok()
            .and_then(|dots| written_value_duration(kind, dots))
            .ok_or_else(|| at(node, TUPLET, "Check the number of dots on this tuplet"))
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
                            "Check the number and value of the ordinary notes in this tuplet. They must fill a \
                             whole number of the written note values",
                        )
                    })?;
                let ratio = Ratio { actual, normal };
                if !(1..=64).contains(&actual) {
                    return Err(at(
                        row,
                        TUPLET,
                        "MuJSON cannot write this tuplet ratio. Check the two note counts",
                    ));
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
            _ => return Err(at(row, TUPLET, "Give this tuplet a start or stop mark")),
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
                    "Another tuplet with this number is still open. Mark its end or give the \
                     two tuplets different numbers",
                ));
            }
        }
        let stops = items[i].stop_tuplets.clone();
        for (number, stop) in stops {
            let Some((from, index)) = active.remove(number) else {
                return Err(at(
                    stop,
                    TUPLET,
                    "This tuplet ends without a start. Mark its first note",
                ));
            };
            items[from].start_tuplets[index].stop = Some(stop);
            items[from].start_tuplets[index].last = i;
        }
    }
    if let Some((i, index)) = active.into_values().next() {
        return Err(at(
            items[i].start_tuplets[index].node,
            TUPLET,
            "This tuplet does not end in this measure. Mark its last note here or split it at \
             the barline",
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
                "These tuplets cover the same notes. Mark the inner group separately so it is \
                 clear which goes inside the other",
            ));
        }
    }
    Ok(())
}

/// Leaves out the tuplet marks of a group whose notes all have their ordinary values: they
/// change no time, and a MuJSON tuplet always does.
fn drop_plain_groups(items: &mut [Written<'_, '_>], notices: &mut Vec<Diagnostic>) {
    for first in 0..items.len() {
        let plain = |claim: &TupletStart<'_, '_>| {
            claim.ratio == Ratio::ONE
                && items[first..=claim.last]
                    .iter()
                    .all(|item| item.ratio == Ratio::ONE)
        };
        let keep: Vec<_> = items[first]
            .start_tuplets
            .iter()
            .map(|claim| !plain(claim))
            .collect();
        for claim in items[first]
            .start_tuplets
            .iter()
            .zip(&keep)
            .filter_map(|(claim, keep)| (!keep).then_some(claim))
        {
            notices.push(xml::notice(
                claim.node,
                SOURCE_REPAIRED,
                "These notes take their usual time. Left out the tuplet bracket and number",
            ));
        }
        let mut keep = keep.into_iter();
        items[first]
            .start_tuplets
            .retain(|_| keep.next() == Some(true));
    }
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
        let meters = self.meters;
        let mut cell = Cell {
            common: meters.common(bar).cloned(),
            scale: meters.scale(self.part_index, bar),
            ..Cell::default()
        };
        if bar == 0 && !children(content, "attributes").any(|row| child(row, "staves").is_some()) {
            self.default_staff = true;
        }
        let mut cursor = Rational::ZERO;
        let nominal = children(content, "attributes")
            .find_map(|block| child(block, "time"))
            .and_then(|time| context::meter(time).ok())
            .or_else(|| self.meter.clone());
        let nominal = cell.common.as_ref().or(nominal.as_ref());
        let nominal = nominal.and_then(Meter::nominal_length);
        let proved;
        let rounded = Durations(
            if let Some(times) = meters.durations(self.part_index, bar) {
                times
            } else {
                proved = rounding::prove(content, self.divisions, nominal, &mut out.notices);
                &proved
            },
        );
        let changes = transposition_changes(content, &self.id, self.divisions, rounded, nominal)?;
        let inherited = self.transpose;
        use std::ops::Bound::{Excluded, Included};
        let unchanged = BTreeMap::new();
        let mut last = None;
        let mut unprinted = Vec::new();
        let mut last_printed_cut = Rational::ZERO;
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
                    interval_at(&changes, inherited, Included(cursor)),
                    &mut cell,
                    out,
                )?,
                "backup" | "forward" => {
                    let movement =
                        move_cursor(row, &mut rows, &mut cursor, self.divisions, rounded)?;
                    let run = row.next_siblings().filter(|step| {
                        step.range().start <= movement.range().start
                            && matches!(step.tag_name().name(), "backup" | "forward")
                    });
                    for still in run.filter(|step| value(*step, "duration") == Some("0")) {
                        out.notices.push(xml::notice(
                            still,
                            SOURCE_REPAIRED,
                            "Moving back or forward by zero changes nothing. Left out the \
                             instruction",
                        ));
                    }
                    if cursor < Rational::ZERO {
                        let (source, extent) = prove_cursor_start(
                            row,
                            movement,
                            self.divisions,
                            rounded,
                            nominal.unwrap_or(furthest).max(furthest),
                        )?;
                        cursor = Rational::ZERO;
                        clamped = Some((row, extent));
                        out.notices.push(xml::notice(
                            source,
                            SOURCE_REPAIRED,
                            "The file moves back past the start of the measure. Started the \
                             next voice there because only then does it fill the measure",
                        ));
                    }
                    if movement.has_tag_name("forward") {
                        unprinted.push((cursor, movement));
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
                    let staff = context::staff_number(row, value(row, "staff"))?;
                    if self.tablatures.shows_another(staff) {
                        if !chord && grace.is_none() {
                            let duration = rounded.of(row, self.divisions)?;
                            cursor = xml::add(row, cursor, duration)?;
                            furthest = furthest.max(cursor);
                            last = None;
                        }
                        continue;
                    }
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
                                "In a score with several parts, only an ossia staff can have a \
                                 printed grace note marked as a cue. Remove the cue mark here",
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
                                "Write the time signature in the first measure",
                            ));
                        }
                        rounded.of(row, self.divisions)?
                    };
                    let at_pos = if chord {
                        last.filter(|(_, _, is_grace)| *is_grace == grace.is_some())
                            .map(|(_, time, _)| time)
                            .ok_or_else(|| {
                                at(
                                    row,
                                    INVALID_MUSICXML_CHORD,
                                    "This note has a chord mark but no preceding note to join. \
                                     Remove the mark or put the first note of the chord before it",
                                )
                            })?
                    } else {
                        let at_pos = cursor;
                        cursor = xml::add(row, cursor, duration)?;
                        last = Some((voice, at_pos, grace.is_some()));
                        at_pos
                    };
                    let end = xml::add(row, at_pos, duration)?;
                    let concert = self.tablatures.is_concert(staff);
                    let changes = if concert { &unchanged } else { &changes };
                    let mut transpose = if concert {
                        (0, 0)
                    } else {
                        interval_at(changes, inherited, Included(at_pos))
                    };
                    // A group's attachment is decided after the complete measure.
                    // Keep a representable provisional spelling until that side is known.
                    if grace.is_some()
                        && changes.contains_key(&at_pos)
                        && (grace_steals_from_previous(row)
                            || child(row, "pitch")
                                .is_some_and(|pitch| context::pitch(pitch, transpose).is_err()))
                    {
                        transpose = interval_at(changes, inherited, Excluded(at_pos));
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
                            if written
                                .is_some_and(|shown| shown.checked_mul(cell.scale) != Ok(duration))
                            {
                                let mut notice = xml::notice(
                                    row,
                                    INDEPENDENT_MUSICXML_DURATION,
                                    "Used the duration of this hidden rest to place the next \
                                     note because its written value gives a different length",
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
                                "This note carries lyrics and also has signs or playback \
                                 instructions of its own. Move the lyrics to a printed note",
                            ));
                        }
                        for lyric in children(row, "lyric")
                            .filter(|_| !super::hidden_notes::was_removed(row))
                        {
                            if xml::printed_lyric(row, lyric) {
                                if invisible_head && !xml::hidden(row) && rest.is_none() {
                                    out.notices.push(xml::notice(
                                        lyric,
                                        MUSICXML_INVISIBLE_HEAD_LYRIC_LOSS,
                                        "Left out a lyric on an invisible notehead",
                                    ));
                                }
                                self.lost_lyrics
                                    .push((Position { bar, at: at_pos }, voice, lyric));
                            } else {
                                out.notices.push(xml::notice(
                                    lyric,
                                    UNPRINTED_LYRIC_DROPPED,
                                    "Left out an unprinted lyric",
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
                        unprinted.push((end, row));
                        // A hidden sounding note without a cue has already been reported.
                        if !super::hidden_notes::was_removed(row) {
                            let code = if hidden_cue {
                                HIDDEN_CUES_REMOVED
                            } else {
                                if invisible_head
                                    && (rest.is_none() || !xml::hidden(row))
                                    && !children(row, "lyric")
                                        .any(|lyric| xml::printed_lyric(row, lyric))
                                {
                                    out.notices.push(xml::notice(
                                        row,
                                        INVISIBLE_NOTEHEAD_DROPPED,
                                        "Left out this note because its notehead is invisible",
                                    ));
                                }
                                HIDDEN_RESTS_REMOVED
                            };
                            out.notices.push(xml::notice(
                                row,
                                code,
                                "Left out this hidden cue, rest or notehead",
                            ));
                        }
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
                        last_printed_cut = last_printed_cut.max(at_pos);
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
                            if let Some(host) = host.filter(|_| rest.is_none()) {
                                let pitch = child(row, "pitch");
                                let at_change =
                                    is_grace && changes.contains_key(&at_pos) && pitch.is_some();
                                let interval = if at_change { (0, 0) } else { transpose };
                                let concert = match pitch {
                                    Some(pitch) if at_change => {
                                        Tone::pitched(context::transposed_pitch(pitch, interval)?)
                                    }
                                    Some(pitch) => {
                                        Tone::pitched(context::concert_pitch(pitch, interval)?.1)
                                    }
                                    None => self.percussion.tone(row)?,
                                };
                                let string = self.tablatures.string(row)?;
                                let prior = host.heads.iter_mut().find(|head| {
                                    // One pitch on two strings is two heads.
                                    let strings = head.head.string.zip(string);
                                    if head.staff != staff || strings.is_some_and(|(a, b)| a != b) {
                                        return false;
                                    }
                                    let old = if at_change {
                                        child(head.xml, "pitch").and_then(|pitch| {
                                            context::concert_pitch(pitch, interval)
                                                .ok()
                                                .map(|(_, pitch)| Tone::pitched(pitch))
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
                                            "This chord gives the same pitch or instrument twice with \
                                             different details. Write the notes in separate voices",
                                        ));
                                    }
                                    self.source_names.merge_heads(&self.id, prior, row, out)?;
                                    out.notices.push(xml::notice(
                                        row,
                                        SOURCE_REPAIRED,
                                        "The chord has the same notehead twice. Kept one copy",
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
                        let mut head = notation::read_head(
                            row,
                            name,
                            staff,
                            transpose,
                            &self.percussion,
                            &self.tablatures,
                            out,
                        )?;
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
                        self.note_appearance(
                            &head,
                            Position { bar, at: at_pos },
                            playable_cue,
                            out,
                        )?;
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
                                "This note differs from the first note of the chord in length or \
                                 visibility. Make them agree",
                            ));
                        }
                        let head = head.expect("visible chord member");
                        if !note_head(&head.head) {
                            return Err(at(
                                row,
                                INVALID_MUSICXML_CHORD,
                                "A chord needs notes with pitches. Write the rest outside the \
                                 chord",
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
                            "This note has a chord mark but no preceding note to join. Remove the \
                             mark or put the first note of the chord before it",
                        ));
                    }
                    let dots = children(row, "dot").count();
                    if dots > 8 {
                        return Err(at(
                            row,
                            DURATION,
                            "MuJSON can print at most eight dots after a note or rest",
                        ));
                    }
                    let (kind, dots) = if rest
                        .is_some_and(|node| node.attribute("measure") == Some("yes"))
                        || rest.is_some()
                            && child(row, "type").is_none()
                            && at_pos == Rational::ZERO
                            && nominal == Some(duration)
                    {
                        ("measure", 0)
                    } else if let Some(kind) = value(row, "type") {
                        (
                            written_type(kind).ok_or_else(|| {
                                at(
                                    row,
                                    DURATION,
                                    "Give this note or rest a recognized written value",
                                )
                            })?,
                            dots as u8,
                        )
                    } else if grace.is_some() {
                        return Err(at(
                            row,
                            UNSUPPORTED_GRACE_CONTENT,
                            "Give this grace note a written note value",
                        ));
                    } else {
                        infer_written(row, xml::div(row, duration, cell.scale)?, ratio)?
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
                            "MuJSON cannot write a tuplet of grace notes",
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
                "harmony" => self.harmony(row, Position { bar, at: cursor }, out)?,
                "figured-bass" => {
                    // Several under one note follow each other by their durations.
                    let mut at = cursor;
                    let (conversion, _) = meters.conversion(self.part_index, bar);
                    for earlier in row
                        .prev_siblings()
                        .skip(1)
                        .filter(Xml::is_element)
                        .take_while(|row| row.has_tag_name("figured-bass"))
                        .filter(|row| child(*row, "duration").is_some())
                    {
                        let duration = read_duration(earlier, self.divisions)?;
                        at = xml::add(row, at, xml::mul(row, duration, conversion)?)?;
                    }
                    self.harmony(row, Position { bar, at }, out)?
                }
                "barline" => self.barline(header, row, Position { bar, at: cursor }, out)?,
                "sound" => self.reserve_sound_ordinal(row),
                "print" => presentation::measure_label(row, &self.id, &mut out.measures[bar])?,
                "grouping" | "link" | "bookmark" => {}
                tag => {
                    return Err(at(
                        row,
                        UNSUPPORTED_MUSICXML_ELEMENT,
                        format!("MuJSON cannot read {tag} in this measure"),
                    ));
                }
            }
            furthest = furthest.max(cursor);
        }
        if let Some((source, _)) = clamped.filter(|(_, extent)| *extent != furthest) {
            return Err(at(
                source,
                AMBIGUOUS_MUSICXML_CURSOR,
                "Another voice makes this measure longer. It is unclear where the music following \
                 the backward move begins",
            ));
        }
        self.transpose = interval_at(&changes, inherited, Included(furthest));
        self.remove_overlapping_unisons(&mut cell, out)?;
        self.place_hidden_signs(bar, &mut cell, hidden_signs, out)?;
        self.finish_dynamic_scope(bar, out);
        cut_blanks(&mut cell, unprinted, nominal, last_printed_cut)?;
        if nominal.is_some_and(|nominal| cell.used > nominal) {
            let mut notice = xml::notice(
                header,
                IRREGULAR_MUSICXML_MEASURE,
                "The music in this measure lasts longer than its time signature allows",
            );
            notice.severity = mujson_core::Severity::Warning;
            out.notices.push(notice);
        }
        self.attach_measure_graces(
            bar,
            &mut cell,
            pending,
            &hidden_hosts,
            &changes,
            inherited,
            out,
        )?;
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
                    "Only an empty measure on an ossia staff can hide its staff lines",
                ));
            }
        }
        Ok(cell)
    }

    /// Give each grace group to its main note after reading the measure.
    /// The main note may belong to a voice that comes later in the file.
    #[expect(clippy::too_many_arguments)]
    fn attach_measure_graces(
        &mut self,
        bar: usize,
        cell: &mut Cell<'a, 'i>,
        pending: BTreeMap<(&'a str, Rational), Vec<Written<'a, 'i>>>,
        hidden_hosts: &BTreeSet<(&str, Rational)>,
        changes: &BTreeMap<Rational, (i16, i16)>,
        inherited: (i16, i16),
        out: &mut Output,
    ) -> Result<()> {
        use std::ops::Bound::{Excluded, Included};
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
                        if !item.heads.iter().any(|head| note_head(&head.head)) {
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
            if hosts.is_empty()
                && (cut == Rational::ZERO || cut == cell.used)
                && !(cut == cell.used && changes.contains_key(&cut))
            {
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
                    "Attached the grace notes to the printed note beside them",
                ));
            }
            if changes.contains_key(&cut) {
                let interval = if tail {
                    interval_at(changes, inherited, Excluded(cut))
                } else {
                    interval_at(changes, inherited, Included(cut))
                };
                for head in graces.iter_mut().flat_map(|grace| &mut grace.heads) {
                    if let Some((old, pitch)) = head.pitch.zip(child(head.xml, "pitch")) {
                        let (spelling, pitch) = context::concert_pitch(pitch, interval)?;
                        let pitch = Tone::pitched(pitch);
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
                                "This octave line separates the grace notes from their main note",
                            ));
                        }
                    }
                }
                item.graces = graces;
            }
        }
        self.relations.repitch_graces(bar, &repitches);
        Ok(())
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
                        out.notices.push(xml::notice(
                            source,
                            SOURCE_REPAIRED,
                            "Another voice has the same note at the same time and for the same \
                             length. Kept one copy",
                        ));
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
                let (peer, head) =
                    peers
                        .next()
                        .filter(|_| peers.next().is_none())
                        .ok_or_else(|| {
                            at(
                                row.note,
                                UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE,
                                "It is unclear which printed note in another voice should carry \
                                 these lyrics",
                            )
                        })?;
                if peer.duration != row.duration
                    || peer.times.is_some()
                    || value(row.note, "type") != value(head.xml, "type")
                    || children(row.note, "dot").count() != children(head.xml, "dot").count()
                {
                    return Err(at(
                        row.note,
                        UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE,
                        "The printed note here differs in length or written rhythm, or names \
                         specific passes through the repeat. Check the note values and pass \
                         numbers",
                    ));
                }
                let at_pos = row.cut;
                out.notices.push(xml::notice(
                    row.note,
                    MUSICXML_INVISIBLE_HEAD_DUPLICATE,
                    format!(
                        "In measure {}, {at_pos} quarter notes after the start of the measure, \
                     matched the invisible notehead to a note of the same pitch in another voice",
                        bar + 1
                    ),
                ));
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
                        "The note or rest left out has the same fermata as a printed note at \
                         this time. Kept one copy",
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
                        head.staff == row.staff && note_head(&head.head)
                            && if let Some(pause) = pause {
                                !item.marks.iter().any(|mark| matches!(mark,
                                    Mark::Bare(MarkKind::Fermata)) && mark != pause
                                    || matches!(mark, Mark::Detail(detail) if matches!(detail.as_ref(), MarkDetail::Fermata(_))) && mark != pause)
                            } else if breath {
                                true
                            } else if chord {
                                voice == row.voice && item.xml == leader
                                    && row.pitch.as_ref() == Some(&head.head.note)
                            } else if tag == "slur" && child(row.note, "rest").is_some() {
                                true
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
                            "A slur ends or begins at a rest that is not printed, and its staff has no other \
                             single note at that time",
                        )
                    } else if pause.is_some() && child(row.note, "rest").is_some() {
                        at(
                            row.note,
                            UNSUPPORTED_HIDDEN_REST_MARK,
                            "A fermata on a note or rest left out needs a printed note on its staff at that \
                             time with no conflicting fermata",
                        )
                    } else {
                        at(
                            row.note,
                            UNSUPPORTED_MUSICXML_HIDDEN_HOST,
                            format!(
                                "It is unclear which printed note on this staff can carry the \
                                 {description} from the hidden note or rest. Put the sign on the \
                                 note it belongs to"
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
                        "Kept the breath mark where the hidden rest began",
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
                        "Moved the fermata from the note or rest left out to the printed note \
                         at this time",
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
                            "The signs of this hidden note or rest would move to \
                             different notes. Put each sign on the printed note it belongs to",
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
                    "Change the divisions at the start of the measure",
                ));
            }
            if divisions == 0 {
                return Err(at(
                    node,
                    INVALID_MUSICXML_DIVISIONS,
                    "Give the number of divisions per quarter note as a whole number greater than \
                     zero",
                ));
            }
            self.divisions = divisions;
        }
        if let Some(symbol) = child(node, "part-symbol") {
            return Err(at(
                symbol,
                UNSUPPORTED_MUSICXML_ELEMENT,
                "MuJSON cannot print this bracket or brace between staves in a part",
            ));
        }
        if let Some(raw) = value(node, "staves") {
            let staves = context::bounded_staff_number(
                node,
                raw,
                "Give the number of staves as a whole number greater than zero",
            )?;
            self.staves = self.staves.max(staves);
        }
        let context = out.measures[bar]
            .context
            .get_or_insert_with(MeasureContext::default);
        if let Some(transpose) = child(node, "transpose") {
            let (row, written) = context::transpose(transpose, &self.id, offset)?;
            let repeated = context
                .transpose
                .iter()
                .flatten()
                .any(|old| old.part == row.part && old.at == row.at);
            if repeated || written != interval {
                out.notices.push(xml::notice(
                    transpose,
                    SOURCE_REPAIRED,
                    if repeated {
                        "The same transposition is written twice at this place; it was kept once"
                    } else {
                        "Another transposition follows at once and replaces this one, which was \
                         left out"
                    },
                ));
            } else if bar != 0 || offset != Rational::ZERO || interval != (0, 0) {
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
                    "Give all staves of this part the same time signature at the start of the \
                     measure",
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
                            "Give the number of measures in this rest as a whole number of zero \
                             or more",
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
                        "The file specifies how to draw this multi-measure rest. Used the usual \
                         signs instead",
                    ));
                }
                if style.has_attribute("number") {
                    out.notices.push(xml::notice(
                        style,
                        MUSICXML_MULTI_REST_STAFF_LOSS,
                        "The file specifies this group of rests for one staff. In MuJSON the \
                         grouping applies to the whole part",
                    ));
                }
            }
        }
        let context = out.measures[bar]
            .context
            .get_or_insert_with(MeasureContext::default);
        for clef in children(node, "clef") {
            let index = context::staff_number(clef, clef.attribute("number"))?;
            if self.tablatures.has(index) {
                self.staves = self.staves.max(index);
                continue;
            }
            if xml::hidden(clef) {
                if !self.ossia_staves.contains(&index) && !self.cutaway_staves.contains(&index) {
                    return Err(at(
                        clef,
                        UNSUPPORTED_MUSICXML_PRINT_OBJECT,
                        "This clef is not printed. MuJSON has a clef without print only at the start of \
                         an ossia",
                    ));
                }
                continue;
            }
            let mut row = context::clef(clef, &self.id, offset, self.source_names)?;
            self.staves = self.staves.max(index);
            let clefs = self.clefs.entry(index).or_default();
            clefs.push((
                Position { bar, at: offset },
                row.name,
                row.octave.unwrap_or(0),
            ));
            if clefs.len() == 1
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
                    "Used the first clef on this staff as its starting clef",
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
                        "Two different clefs apply to this staff at the same time. Choose one",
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
                        "Printed the naturals in the usual place. Left out the separate placement",
                    ));
                }
                let staff = key
                    .attribute("number")
                    .map(|number| context::staff_number(key, Some(number)))
                    .transpose()?;
                if staff.is_some_and(|staff| self.tablatures.has(staff)) {
                    out.notices.push(xml::notice(
                        key,
                        MUSICXML_TABLATURE_LOSS,
                        "A tablature has no key signature; this one was left out",
                    ));
                    continue;
                }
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
                                "The cancellation in the file differs from the change of key. \
                                 Used the change of key to decide which naturals to print",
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
                            "Left out an unprinted key change",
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
    rounded: Durations<'_>,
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
        let duration = rounded.of(row, divisions)?;
        extent = xml::add(row, extent, duration)?;
    }
    Ok(first.map(|row| (row, extent)))
}

/// Gives graces after the last note of their voice in a measure to that note, whose tail they are:
/// they are printed before the barline. Returns the graces when a slur joins them to the next
/// measure, or when no such note ends where they stand.
fn attach_final_graces<'a, 'i>(
    cell: &mut Cell<'a, 'i>,
    graces: Vec<Written<'a, 'i>>,
    length: Rational,
    out: &mut Output,
) -> Option<Vec<Written<'a, 'i>>> {
    let first = graces[0].xml;
    let voice = value(first, "voice").unwrap_or("1");
    let open_slur = graces
        .iter()
        .flat_map(|grace| notation::notations(grace.xml))
        .filter(|row| row.has_tag_name("slur"))
        .fold(0, |open, row| match row.attribute("type") {
            Some("start") => open + 1,
            Some("stop") => open - 1,
            _ => open,
        });
    let steals = graces.iter().any(|grace| {
        child(grace.xml, "grace").is_some_and(|row| row.has_attribute("steal-time-following"))
    });
    let host = (graces[0].at == length && open_slur <= 0 && !steals)
        .then(|| {
            cell.voices
                .get_mut(voice)?
                .iter_mut()
                .filter(|item| item.at.checked_add(item.duration) == Ok(length))
                .find(|item| {
                    item.tail_graces.is_empty()
                        && item.xml.range().start < first.range().start
                        && item.heads.iter().any(|head| note_head(&head.head))
                })
        })
        .flatten();
    let Some(host) = host else {
        return Some(graces);
    };
    out.notices.push(xml::notice(
        first,
        SOURCE_REPAIRED,
        "These grace notes follow the last note of their voice in this measure. Read them as \
         graces after that note",
    ));
    host.tail_graces = graces;
    None
}

pub(super) fn attach_boundary_graces(
    cells: &mut [Cell<'_, '_>],
    part: &PartReader<'_, '_, '_>,
    out: &mut Output,
) -> Result<()> {
    for bar in 0..cells.len() {
        let length = out.lengths[bar];
        let pending = std::mem::take(&mut cells[bar].boundary_graces);
        for graces in pending {
            let Some(graces) = attach_final_graces(&mut cells[bar], graces, length, out) else {
                continue;
            };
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
                        && item.heads.iter().any(|head| note_head(&head.head))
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
                "Used the slur across the barline to tell which note the grace notes belong to",
            ));
            *slot = graces;
        }
    }
    Ok(())
}

fn note_head(head: &Head) -> bool {
    mujson_core::NoteKind::of(&head.note) != mujson_core::NoteKind::Rest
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
                                && note_head(&head.head)
                                && value(head.xml, "voice").is_some()
                                && child(head.xml, "beam").is_none()
                        })
                });
            if !valid || directions.contains("none") || directions.len() > 1 || colors.len() > 1 {
                return Err(at(
                    members[1].xml,
                    INVALID_MUSICXML_CHORD,
                    "Write this chord in two numbered voices on one staff. Both voices need pitched \
                     notes without beams and must be able to share a stem",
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
                            xml::vocabulary(
                                first.xml,
                                "stem",
                                value,
                                INVALID_APPEARANCE_PROPERTIES,
                                value.parse(),
                            )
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
                    note_head(&head.head)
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
                            "Placed the direction before the grace notes that start at the same \
                             time",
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
        lyrics: &mut lyrics::Lyrics<'a, 'i>,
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
            drop_plain_groups(&mut items, &mut out.notices);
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
                let mut effective = tuplets.iter().try_fold(self.scale, |scale, group| {
                    xml::mul(source, scale, group.claim.ratio.scale())
                })?;
                match item.at.cmp(&cursor) {
                    Ordering::Less => {
                        return Err(at(
                            source,
                            UNSUPPORTED_VOICE_OVERLAP,
                            format!(
                                "This note or rest starts {} quarter notes after the start of the measure. \
                                 The previous one in this voice lasts until {cursor} \
                                 quarter notes after the start of the measure",
                                item.at
                            ),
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
                            "These note lengths indicate a tuplet. Mark where it begins and ends",
                        ));
                    }
                    effective = xml::mul(source, self.scale, item.ratio.scale())?;
                    let target = xml::mul(
                        source,
                        item.normal_unit,
                        Rational::new(i64::from(item.ratio.normal), 1).expect("integer"),
                    )?;
                    let target = xml::mul(source, self.scale, target)?;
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
                        format!(
                            "The duration of this note is {} quarter notes, but its written value and tuplets \
                             give {}",
                            item.duration,
                            xml::mul(source, item.written, written_scale)?
                        ),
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
                        part,
                        accidentals::Layer::Main,
                        &item.heads,
                    )?;
                    for (i, grace) in item.graces.iter().enumerate() {
                        out.accidental_claims.observe(
                            site,
                            part,
                            accidentals::Layer::Grace(i),
                            &grace.heads,
                        )?;
                    }
                    for (i, grace) in item.tail_graces.iter().enumerate() {
                        out.accidental_claims.observe(
                            site,
                            part,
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
                    return Err(at(
                        source,
                        TUPLET,
                        "These tuplets overlap. End one before the next starts or put one \
                         entirely inside the other",
                    ));
                }
            }
            if let Some(group) = tuplets.last() {
                return Err(at(
                    group.claim.node,
                    TUPLET,
                    "This tuplet has no end in this measure. Mark its last note",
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
                format!(
                    "The notes in this {}:{} tuplet last {} quarter notes altogether. The ratio \
                     and note values call for {expected} quarter notes",
                    ratio.actual,
                    ratio.normal,
                    xml::sub(node, end, start)?,
                ),
            ));
        }
    }
    if ratio == Ratio::ONE {
        return Err(at(
            group.claim.node,
            INVALID_TUPLET_COVERAGE,
            "The file marks a tuplet but the notes keep their usual durations. Check the note \
             values and the ratio",
        ));
    }
    let item = if group
        .items
        .iter()
        .all(|item| matches!(item, Item::Space(_)))
    {
        let node = group.claim.node;
        if !group.implicit
            && !group
                .claim
                .node
                .ancestors()
                .any(super::hidden_notes::was_removed)
        {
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
            "This printed tuplet has no visible notes or rests. Print at least one of them or \
             hide the tuplet",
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
            _ => {
                return Err(at(
                    node,
                    TUPLET,
                    "Use yes or no to say whether to print the tuplet bracket",
                ))
            }
        };
        let (mut number, mut text) = match node.attribute("show-number") {
            None | Some("actual") => (None, None),
            Some("both") => (Some("ratio".into()), None),
            Some("none") => (None, Some(String::new())),
            _ => {
                return Err(at(
                    node,
                    TUPLET,
                    "Choose actual, both or none for the numbers printed over this tuplet",
                ))
            }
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
                xml::vocabulary(
                    node,
                    "line shape",
                    shape,
                    INVALID_APPEARANCE_PROPERTIES,
                    shape.parse(),
                )
            })
            .transpose()?;
        if matches!(node.attribute("show-type"), Some("actual" | "both")) {
            out.notices.push(xml::notice(
                node,
                MUSICXML_TUPLET_TYPE_GLYPH_LOSS,
                "Left out the note symbols beside the tuplet number",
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
        lyrics: &mut lyrics::Lyrics<'a, 'i>,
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
                string: head.string,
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
                if row.head.cue.is_some() || !note_head(&row.head) {
                    return Err(at(
                        row.xml,
                        UNSUPPORTED_GRACE_CONTENT,
                        "Give the grace notes pitches and mark them as cues only if the main note is a \
                         cue",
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
                string: head.string,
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

/// A trailing blank can fill the measure only up to the barline.
fn cut_blanks<'a, 'i>(
    cell: &mut Cell<'a, 'i>,
    unprinted: Vec<(Rational, Xml<'a, 'i>)>,
    nominal: Option<Rational>,
    last_printed_cut: Rational,
) -> Result<()> {
    let bar_end = nominal.map(|nominal| nominal.max(cell.used));
    for (end, row) in unprinted {
        let removed = super::hidden_notes::was_removed(row);
        if removed && nominal.is_some_and(|limit| end > limit) && last_printed_cut >= end {
            return Err(at(
                row,
                HIDDEN_MEASURE_OVERFLOW,
                "A hidden note runs past the barline and printed music follows it",
            ));
        }
        if bar_end.is_none_or(|bar_end| end <= bar_end) {
            cell.used = cell.used.max(end);
            continue;
        }
        // A blank that nothing follows only fills the bar; other hidden content has a claim.
        let blank = removed
            || row.has_tag_name("forward")
            || child(row, "rest").is_some()
                && ["notations", "lyric", "time-modification"]
                    .into_iter()
                    .all(|tag| child(row, tag).is_none());
        if !blank {
            return Err(at(
                row,
                HIDDEN_MEASURE_OVERFLOW,
                "This hidden note or marked hidden rest runs past the barline. Check how long it \
                 should last",
            ));
        }
        cell.used = cell.used.max(bar_end.expect("the bar has an end"));
        let first = cell.overrun.map_or(row, |(_, first)| first);
        let last = cell.overrun.map_or(end, |(last, _)| last.max(end));
        cell.overrun = Some((last, first));
    }
    Ok(())
}

/// The last transposition up to the bound, or the one in effect before the measure.
fn interval_at(
    changes: &BTreeMap<Rational, (i16, i16)>,
    inherited: (i16, i16),
    upper: std::ops::Bound<Rational>,
) -> (i16, i16) {
    changes
        .range((std::ops::Bound::Unbounded, upper))
        .next_back()
        .map_or(inherited, |(_, &interval)| interval)
}
