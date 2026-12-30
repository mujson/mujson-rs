use super::*;
use crate::common::playback::HeadLook;
use mujson_core::codes::*;
use mujson_core::interop::{span_label, SpanLabel};
use mujson_core::{Emphasis, PrintedText};
use mujson_core::{NoteKind, Pitch};
use percussion::{Key, Tone};
use rhythm::SourceHead;

mod slurs;
use slurs::Pair;

pub(super) fn notations<'a, 'i>(note: Xml<'a, 'i>) -> impl Iterator<Item = Xml<'a, 'i>> {
    children(note, "notations").flat_map(elements)
}

pub(super) fn printed(node: Xml<'_, '_>, raw: &str) -> String {
    let mut result = PrintedText::default();
    common::pages::append(&mut result, raw.trim(), text_emphasis(node));
    result.to_string()
}

pub(super) fn text_emphasis(node: Xml<'_, '_>) -> Emphasis {
    match (
        style_attr(node, "font-style"),
        style_attr(node, "font-weight"),
    ) {
        (Some("italic"), Some("bold")) => Emphasis::BoldItalic,
        (Some("italic"), _) => Emphasis::Italic,
        (_, Some("bold")) => Emphasis::Bold,
        _ => Emphasis::Plain,
    }
}

fn style_attr<'a>(node: Xml<'a, '_>, field: &str) -> Option<&'a str> {
    node.ancestors().find_map(|node| node.attribute(field))
}

pub(super) fn placement(node: Xml<'_, '_>) -> Option<Placement> {
    style_attr(node, "placement")?.parse().ok()
}

pub(super) fn read_head<'a, 'i>(
    node: Xml<'a, 'i>,
    name: names::HeadName<'a>,
    staff: u16,
    transpose: (i16, i16),
    percussion: &percussion::Percussion<'_>,
    tablatures: &tablature::Tablatures,
    out: &mut Output,
) -> Result<SourceHead<'a, 'i>> {
    let pitch = child(node, "pitch");
    let rest = child(node, "rest");
    let unpitched = child(node, "unpitched");
    let (note, pitch) = match (pitch, rest, unpitched) {
        (Some(pitch), None, None) => {
            let octave = value(pitch, "octave").filter(|raw| {
                raw.parse::<i8>()
                    .is_ok_and(|octave| !(0..=9).contains(&octave))
            });
            let source = pitch;
            let (note, pitch) = context::concert_pitch(pitch, transpose)?;
            if let Some(octave) = octave {
                out.notices.push(xml::notice(
                    source,
                    SOURCE_REPAIRED,
                    format!(
                        "MusicXML has the octaves 0 to 9; octave {octave} was read as going on beyond \
                         them, as {note}"
                    ),
                ));
            }
            (note, Some(Tone::pitched(pitch)))
        }
        (None, Some(_), None) => ("rest".into(), None),
        (None, None, Some(_)) => {
            let tone = percussion.tone(node)?;
            let index = tone.instrument.expect("an unpitched note");
            (percussion.instruments[index].id.clone(), Some(tone))
        }
        _ => {
            return Err(at(
                node,
                INVALID_MUSICXML_NOTE,
                "Mark this as exactly one of a pitched note, a rest or an unpitched note",
            ));
        }
    };
    let mut marks = Vec::new();
    let mut fingerings: Vec<(String, (Xml<'a, 'i>, bool))> = Vec::new();
    let mut fingering_stack = None;
    let mut auxiliary = Vec::new();
    let mut seen: Vec<_> = Vec::new();
    let mut points = Vec::new();
    for row in notations(node).filter(|row| !xml::hidden(*row)) {
        let wrapper = matches!(
            row.tag_name().name(),
            "technical" | "ornaments" | "articulations"
        );
        for generic in std::iter::once(row)
            .chain(elements(row).filter(move |_| wrapper))
            .filter(|&node| point::generic(node))
        {
            if !duplicate_point(&mut seen, generic, out) {
                if let Some(point) = point::read(generic, node, &mut out.notices)? {
                    if !point.whole_item && !marks.contains(&point.mark) {
                        marks.push(point.mark.clone());
                    }
                    points.push(point);
                }
            }
        }
        match row.tag_name().name() {
            "technical" => {
                for mark in elements(row).filter(|row| !xml::hidden(*row)) {
                    if point::generic(mark)
                        || !mark.has_tag_name("fingering") && duplicate_point(&mut seen, mark, out)
                    {
                        continue;
                    }
                    match mark.tag_name().name() {
                        "up-bow" | "down-bow" | "open-string" | "snap-pizzicato"
                        | "thumb-position" | "stopped" => {
                            marks.push(Mark::Bare(
                                mark.tag_name()
                                    .name()
                                    .replace('-', "_")
                                    .parse()
                                    .expect("supported technical mark"),
                            ));
                        }
                        "harmonic"
                            if child(mark, "artificial").is_none()
                                && !elements(mark)
                                    .any(|row| row.tag_name().name().ends_with("-pitch")) =>
                        {
                            marks.push(Mark::Bare(MarkKind::Harmonic));
                        }
                        "fingering" => {
                            if elements(mark).next().is_some()
                                || mark.attributes().any(|attr| {
                                    !xml::COORDINATES.contains(&attr.name())
                                        && !matches!(
                                            attr.name(),
                                            "placement"
                                                | "alternate"
                                                | "substitution"
                                                | "print-object"
                                                | "color"
                                                | "font-family"
                                                | "font-size"
                                                | "font-style"
                                                | "font-weight"
                                        )
                                })
                            {
                                return Err(at(
                                    mark,
                                    UNSUPPORTED_MUSICXML_FINGERING,
                                    "This fingering has nested elements or attributes that \
                                     MuJSON has no field for",
                                ));
                            }
                            if let Some(raw) = mark.text() {
                                // The arc of a finger change is written as a hyphen.
                                let raw = raw.trim().replace(['\u{ed20}', '\u{ed21}'], "-");
                                let Some(entries) = crate::common::fingers::entries(&raw) else {
                                    if !raw.is_empty() {
                                        out.notices.push(xml::notice(
                                            mark,
                                            MUSICXML_FINGERING_DROPPED,
                                            format!(
                                                "Left out the fingering {raw:?}. Use only the \
                                                 digits 0 to 5"
                                            ),
                                        ));
                                    }
                                    continue;
                                };
                                if raw.contains(['\n', '\r']) && entries.len() > 1 {
                                    fingering_stack = Some(mark);
                                }
                                for (index, (token, bracketed)) in entries.into_iter().enumerate() {
                                    let substitution =
                                        index == 0 && mark.attribute("substitution") == Some("yes");
                                    if let Some((previous, (before, _))) =
                                        fingerings.last_mut().filter(|_| substitution)
                                    {
                                        if before.attribute("placement")
                                            != mark.attribute("placement")
                                        {
                                            out.notices.push(xml::notice(
                                                mark,
                                                MUSICXML_FINGERING_STYLE_LOSS,
                                                "The two finger numbers of this change have different \
                                                 positions. Used the position of the first for both",
                                            ));
                                        }
                                        previous.push('-');
                                        previous.push_str(token);
                                    } else {
                                        if substitution && !token.contains('-') {
                                            out.notices.push(xml::notice(
                                                mark,
                                                MUSICXML_FINGERING_SUBSTITUTION_LOSS,
                                                "This finger change has no starting number. Kept \
                                                 the number shown",
                                            ));
                                        }
                                        fingerings.push((token.to_owned(), (mark, bracketed)));
                                    }
                                }
                            }
                        }
                        "fret" if !tablatures.has(staff) => out.notices.push(xml::notice(
                            mark,
                            MUSICXML_TABLATURE_LOSS,
                            "The fret of this note was left out because its staff is not \
                             tablature",
                        )),
                        "string" | "fret" | "hammer-on" | "pull-off" => {}
                        _ => {
                            return Err(at(
                                mark,
                                UNSUPPORTED_MUSICXML_TECHNICAL,
                                "MuJSON cannot print this playing technique",
                            ));
                        }
                    }
                }
            }
            "ornaments" => ornaments(row, &mut marks, &mut auxiliary, &mut seen, out)?,
            "tied" if row.attribute("type") == Some("let-ring") => {
                marks.push(Mark::Bare(MarkKind::LetRing))
            }
            _ => {}
        }
    }
    for point in points.iter().filter(|point| {
        point.whole_item
            && point.glyph.starts_with("artic")
            && point.node.attributes().all(|attr| {
                xml::COORDINATES.contains(&attr.name())
                    || matches!(attr.name(), "type" | "smufl" | "placement")
            })
    }) {
        let equal = notations(node)
            .filter(|row| row.has_tag_name("articulations"))
            .flat_map(elements)
            .any(|mark| {
                xml::printed_note_sign(node, mark)
                    && curve_side(mark) == point.side
                    && match mark.tag_name().name() {
                        "strong-accent" if mark.attribute("type") == Some("down") => {
                            point.kind == MarkKind::StrongAccentDown
                        }
                        tag => tag.replace('-', "_").parse() == Ok(point.kind),
                    }
            });
        if equal {
            out.notices.push(xml::notice(
                point.node,
                DUPLICATE_MUSICXML_MARK,
                "This note names the same articulation twice, once by its symbol. Kept one copy",
            ));
        }
    }
    if let Some(sign) = child(node, "accidental") {
        let kind = sign.text().unwrap_or("").trim();
        if child(node, "unpitched").is_some() {
            out.notices.push(xml::notice(
                sign,
                MUSICXML_ACCIDENTAL_LOSS,
                "Left out the accidental on this unpitched note. MuJSON prints accidentals only \
                 on pitched notes",
            ));
        } else if !matches!(
            kind,
            "" | "sharp"
                | "natural"
                | "flat"
                | "double-sharp"
                | "sharp-sharp"
                | "flat-flat"
                | "double-flat"
                | "natural-sharp"
                | "natural-flat"
        ) && sign.attribute("smufl").is_none()
        {
            out.notices.push(xml::notice(
                sign,
                MUSICXML_ACCIDENTAL_LOSS,
                format!("MuJSON has no accidental {kind:?}. Kept the pitch and used the usual accidental \
                 for it"),
            ));
        }
    }
    let fingering = (!fingerings.is_empty()).then(|| {
        fingerings
            .iter()
            .map(|(value, _)| value.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    });
    Ok(SourceHead {
        xml: node,
        pitch,
        name,
        staff,
        auxiliary,
        points,
        fingering_sources: fingerings.into_iter().map(|(_, node)| node).collect(),
        fingering_stack,
        head: Head {
            id: None,
            staff: None,
            note,
            cue: child(node, "cue").is_some().then_some(true),
            marks: (!marks.is_empty()).then_some(marks),
            fingering,
            string: tablatures.string(node)?,
        },
    })
}

fn duplicate_point<'a, 'i>(
    seen: &mut Vec<Xml<'a, 'i>>,
    node: Xml<'a, 'i>,
    out: &mut Output,
) -> bool {
    if seen.iter().any(|&old| xml::same_element(old, node)) {
        out.notices.push(xml::notice(
            node,
            DUPLICATE_MUSICXML_MARK,
            "Kept one copy of this repeated sign on the same notehead",
        ));
        true
    } else {
        seen.push(node);
        false
    }
}

pub(super) struct OrnamentAux<'a, 'i> {
    node: Xml<'a, 'i>,
    owner: String,
    lower: bool,
}

fn ornaments<'a, 'i>(
    node: Xml<'a, 'i>,
    marks: &mut Vec<Mark>,
    auxiliary: &mut Vec<OrnamentAux<'a, 'i>>,
    seen: &mut Vec<Xml<'a, 'i>>,
    out: &mut Output,
) -> Result<()> {
    let mut elements = elements(node)
        .filter(|row| !xml::hidden(*row) && !row.has_tag_name("wavy-line"))
        .peekable();
    while let Some(row) = elements.next() {
        if point::generic(row) {
            continue;
        }
        let kind = match row.tag_name().name() {
            "trill-mark" => "trill",
            "turn"
            | "delayed-turn"
            | "inverted-turn"
            | "delayed-inverted-turn"
            | "vertical-turn"
            | "inverted-vertical-turn"
            | "shake"
            | "mordent"
            | "inverted-mordent"
            | "schleifer"
            | "haydn" => row.tag_name().name(),
            "tremolo" => continue,
            "other-ornament" => {
                let text = printed(row, row.text().unwrap_or(""));
                if !text.is_empty() && !duplicate_point(seen, row, out) {
                    marks.push(Mark::Detail(Box::new(MarkDetail::OtherOrnament(
                        OtherOrnament { text },
                    ))));
                }
                continue;
            }
            "accidental-mark" => {
                if !duplicate_point(seen, row, out) {
                    let accidental = row.text().unwrap_or("").trim().replace('-', "_");
                    marks.push(Mark::Detail(Box::new(MarkDetail::AccidentalMark(
                        AccidentalMark { accidental },
                    ))));
                }
                continue;
            }
            _ => {
                return Err(at(
                    row,
                    UNSUPPORTED_MUSICXML_ORNAMENT,
                    "MuJSON cannot print this ornament",
                ));
            }
        };
        let can_have_auxiliary = matches!(
            kind,
            "trill"
                | "turn"
                | "inverted-turn"
                | "delayed-turn"
                | "delayed-inverted-turn"
                | "mordent"
                | "inverted-mordent"
        ) && row.attribute("slash") != Some("yes");
        let (mut lower, mut upper) = (None, None);
        if can_have_auxiliary {
            while let Some(next) = elements
                .peek()
                .copied()
                .filter(|row| row.has_tag_name("accidental-mark"))
            {
                let value = next.text().unwrap_or("").trim();
                if !matches!(
                    value,
                    "natural" | "flat" | "sharp" | "flat-flat" | "double-sharp"
                ) {
                    break;
                }
                let below = next
                    .attribute("placement")
                    .map_or(kind == "mordent", |side| side == "below");
                let slot = if below { &mut lower } else { &mut upper };
                if slot.replace(value.replace('-', "_")).is_some() {
                    return Err(at(
                        next,
                        INVALID_MARK,
                        "This ornament has two accidentals for the same neighboring note. Choose \
                         one",
                    ));
                }
                elements.next();
                auxiliary.push(OrnamentAux {
                    node: next,
                    owner: kind.replace('-', "_"),
                    lower: below,
                });
            }
        }
        let plain = lower.is_none()
            && upper.is_none()
            && !["slash", "long", "approach", "departure"]
                .iter()
                .any(|name| row.has_attribute(*name));
        if plain && duplicate_point(seen, row, out) {
            continue;
        }
        let detail = match (kind, plain) {
            (_, true) => None,
            ("trill", _) => Some(MarkDetail::Trill(Trill {
                lower_accidental: lower,
                text: None,
                accidental: upper,
            })),
            ("mordent" | "inverted-mordent", _) => {
                let args = Mordent {
                    long: (row.attribute("long") == Some("yes")).then_some(true),
                    lower_accidental: lower,
                    text: None,
                    accidental: upper,
                    approach: row
                        .attribute("approach")
                        .map(|raw| xml::vocabulary(row, "approach", raw, INVALID_MARK, raw.parse()))
                        .transpose()?,
                    departure: row
                        .attribute("departure")
                        .map(|raw| {
                            xml::vocabulary(row, "departure", raw, INVALID_MARK, raw.parse())
                        })
                        .transpose()?,
                };
                Some(if kind == "mordent" {
                    MarkDetail::Mordent(args)
                } else {
                    MarkDetail::InvertedMordent(args)
                })
            }
            ("turn" | "inverted-turn" | "delayed-turn" | "delayed-inverted-turn", _) => {
                let args = Turn {
                    lower_accidental: lower,
                    text: None,
                    accidental: upper,
                    slash: (row.attribute("slash") == Some("yes")).then_some(true),
                };
                Some(match kind {
                    "turn" => MarkDetail::Turn(args),
                    "inverted-turn" => MarkDetail::InvertedTurn(args),
                    "delayed-turn" => MarkDetail::DelayedTurn(args),
                    _ => MarkDetail::DelayedInvertedTurn(args),
                })
            }
            _ => None,
        };
        marks.push(detail.map_or_else(
            || {
                Mark::Bare(
                    kind.replace('-', "_")
                        .parse()
                        .expect("supported source mark"),
                )
            },
            |detail| Mark::Detail(Box::new(detail)),
        ));
    }
    Ok(())
}

pub(super) fn fermata(node: Xml<'_, '_>) -> Result<Mark> {
    let shape = match node.text().map(str::trim).unwrap_or("") {
        "" | "normal" => return Ok(Mark::Bare(MarkKind::Fermata)),
        "angled" => FermataShape::Short,
        "square" => FermataShape::Long,
        "double-angled" => FermataShape::VeryShort,
        "double-square" => FermataShape::VeryLong,
        _ => {
            return Err(at(
                node,
                UNSUPPORTED_MUSICXML_FERMATA,
                format!(
                    "MuJSON has no fermata of the shape {:?}",
                    node.text().unwrap_or("").trim()
                ),
            ));
        }
    };
    Ok(Mark::Detail(Box::new(MarkDetail::Fermata(Fermata {
        shape: Some(shape),
    }))))
}

pub(super) fn fermata_side(node: Xml<'_, '_>) -> Result<Placement> {
    match node.attribute("type") {
        None | Some("upright") => Ok(Placement::Above),
        Some("inverted") => Ok(Placement::Below),
        _ => Err(at(
            node,
            INVALID_MUSICXML_FERMATA,
            "Use upright or inverted for the type of this fermata",
        )),
    }
}

pub(super) fn group_marks(note: Xml<'_, '_>, out: &mut Output) -> Result<Vec<Mark>> {
    let mut marks = Vec::new();
    let mut texts = Vec::new();
    let mut articulations = BTreeMap::new();
    let mut pause = None;
    for row in notations(note).filter(|row| !xml::hidden(*row)) {
        if row.has_tag_name("fermata") {
            fermata_side(row)?;
            let mark = fermata(row)?;
            if let Some(first) = &pause {
                if first != &mark {
                    return Err(at(
                        row,
                        UNSUPPORTED_MUSICXML_FERMATA,
                        "This note has two different fermata shapes. Choose one",
                    ));
                }
            } else {
                pause = Some(mark.clone());
                marks.push(mark);
            }
        }
        if !row.has_tag_name("articulations") {
            continue;
        }
        for mark in elements(row).filter(|row| !xml::hidden(*row)) {
            if point::generic(mark) {
                continue;
            }
            let kind = match mark.tag_name().name() {
                "staccato" | "staccatissimo" | "tenuto" | "detached-legato" | "spiccato"
                | "accent" | "stress" | "unstress" | "soft-accent" | "scoop" | "plop" | "doit"
                | "falloff" | "breath-mark" | "caesura" => mark.tag_name().name(),
                "strong-accent" if mark.attribute("type") == Some("down") => "strong_accent_down",
                "strong-accent" => "strong_accent",
                "other-articulation" => {
                    let text = printed(mark, mark.text().unwrap_or(""));
                    if !text.is_empty() {
                        texts.push(MarkText(text));
                    }
                    continue;
                }
                _ => {
                    return Err(at(
                        mark,
                        UNSUPPORTED_MUSICXML_ARTICULATION,
                        "MuJSON cannot print this articulation",
                    ));
                }
            };
            if let Some(first) = articulations.insert(kind, mark) {
                if xml::same_element(first, mark) {
                    out.notices.push(xml::notice(
                        mark,
                        DUPLICATE_MUSICXML_MARK,
                        "Kept one copy of this repeated articulation on the same note",
                    ));
                    continue;
                }
                return Err(at(
                    mark,
                    INVALID_SCORE_ARTICULATION,
                    "This note has two different versions of the same sign",
                ));
            }
            marks.push(Mark::Bare(
                kind.replace('-', "_")
                    .parse()
                    .expect("supported source mark"),
            ));
        }
    }
    if !texts.is_empty() {
        marks.push(Mark::Detail(Box::new(MarkDetail::OtherArticulation(
            OtherArticulation { texts },
        ))));
    }
    Ok(marks)
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    Tie,
    Slur,
    Glissando,
    Slide,
    HammerOn,
    PullOff,
    Tremolo,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Tie => "tie",
            Self::Slur => "slur",
            Self::Glissando => "glissando",
            Self::Slide => "slide",
            Self::HammerOn => "hammer-on",
            Self::PullOff => "pull-off",
            Self::Tremolo => "tremolo",
        }
    }
}

struct Endpoint<'a, 'i> {
    kind: Kind,
    serial: usize,
    name: names::HeadName<'a>,
    scope: (&'a str, u16),
    pitch: Option<Tone>,
    position: Position,
    end: Rational,
    node: Xml<'a, 'i>,
    moved_from: Option<Xml<'a, 'i>>,
    number: &'a str,
    printed: bool,
    sound: Option<Xml<'a, 'i>>,
    cue: bool,
    start: bool,
    sequence: usize,
}

impl Endpoint<'_, '_> {
    fn key(&self) -> (Kind, &str, Option<Key>) {
        let pitch = if self.kind == Kind::Tie {
            self.pitch.map(Tone::key)
        } else {
            None
        };
        (self.kind, self.number, pitch)
    }
}

pub(super) struct NoteSite<'a, 'i> {
    pub claims: Xml<'a, 'i>,
    pub voice: &'a str,
    pub position: Position,
    pub end: Rational,
}

#[derive(Default)]
pub(super) struct Relations<'a, 'i> {
    endpoints: Vec<Endpoint<'a, 'i>>,
    tie_hosts: BTreeMap<(Position, Option<Key>), Vec<TieHost<'a, 'i>>>,
    hidden_tie_stops: BTreeMap<(Position, Option<Key>, u16), Vec<Xml<'a, 'i>>>,
    counts: BTreeMap<Kind, usize>,
    arpeggios: BTreeMap<(Position, bool, &'a str), Vec<ArpeggioHead<'a>>>,
}

pub(super) struct GraceRepitch {
    pub serial: usize,
    pub position: Position,
    pub old: Tone,
    pub new: Tone,
}

struct TieHost<'a, 'i> {
    node: Xml<'a, 'i>,
    name: names::HeadName<'a>,
    scope: (&'a str, u16),
    pitch: Option<Tone>,
    cue: bool,
}

struct ArpeggioHead<'a> {
    serial: usize,
    source: usize,
    name: names::HeadName<'a>,
    staff: u16,
    staff_local: bool,
    unbroken: bool,
    pitch: Option<Tone>,
    mark: Option<String>,
}

impl<'a, 'i> Relations<'a, 'i> {
    pub(super) fn hidden_tie_stop(
        &mut self,
        node: Xml<'a, 'i>,
        position: Position,
        pitch: Pitch,
        staff: u16,
    ) {
        self.hidden_tie_stops
            .entry((position, Some(Tone::pitched(pitch).key()), staff))
            .or_default()
            .push(node);
    }

    pub(super) fn repitch_graces(&mut self, bar: usize, changes: &[GraceRepitch]) {
        if changes.is_empty() {
            return;
        }
        let by_serial: BTreeMap<_, _> = changes
            .iter()
            .map(|change| (change.serial, change.new))
            .collect();
        for endpoint in self
            .endpoints
            .iter_mut()
            .rev()
            .take_while(|row| row.position.bar == bar)
        {
            if let Some(&pitch) = by_serial.get(&endpoint.serial) {
                endpoint.pitch = Some(pitch);
            }
        }
        let start = Position {
            bar,
            at: Rational::ZERO,
        };
        for (_, heads) in self
            .arpeggios
            .range_mut((start, false, "")..)
            .take_while(|((at, _, _), _)| at.bar == bar)
        {
            for head in heads {
                if let Some(&pitch) = by_serial.get(&head.serial) {
                    head.pitch = Some(pitch);
                }
            }
        }
        let old_keys: BTreeSet<_> = changes
            .iter()
            .map(|row| (row.position, Some(row.old.key())))
            .collect();
        let mut moved = BTreeMap::new();
        for key in old_keys {
            if let Some(hosts) = self.tie_hosts.remove(&key) {
                let mut retained = Vec::new();
                for host in hosts {
                    let serial = host.node.range().start;
                    if by_serial.contains_key(&serial) {
                        moved.insert(serial, host);
                    } else {
                        retained.push(host);
                    }
                }
                if !retained.is_empty() {
                    self.tie_hosts.insert(key, retained);
                }
            }
        }
        for change in changes {
            if let Some(mut host) = moved.remove(&change.serial) {
                host.pitch = Some(change.new);
                self.tie_hosts
                    .entry((change.position, Some(change.new.key())))
                    .or_default()
                    .push(host);
            }
        }
    }

    pub(super) fn remove_duplicate_heads(&mut self, heads: &BTreeSet<usize>) {
        if !heads.is_empty() {
            self.endpoints.retain(|row| !heads.contains(&row.serial));
            self.tie_hosts.retain(|_, hosts| {
                hosts.retain(|head| !heads.contains(&head.node.range().start));
                !hosts.is_empty()
            });
        }
    }

    pub(super) fn observe(
        &mut self,
        head: &SourceHead<'a, 'i>,
        site: NoteSite<'a, 'i>,
        part: &str,
        source_names: &names::SourceNames<'_>,
        names: &mut BTreeSet<usize>,
        out: &mut Output,
    ) -> Result<()> {
        let NoteSite {
            claims: source,
            voice,
            position,
            end,
        } = site;
        if source == head.xml && head.pitch.is_some() {
            self.tie_hosts
                .entry((position, head.pitch.map(Tone::key)))
                .or_default()
                .push(TieHost {
                    node: head.xml,
                    name: head.name,
                    scope: (voice, head.staff),
                    pitch: head.pitch,
                    cue: head.head.cue.is_some(),
                });
        }
        let mut claims = BTreeMap::new();
        let mut repeated_slur_stops = Vec::new();
        for row in children(source, "tie").chain(notations(source)).chain(
            notations(source)
                .filter(|row| matches!(row.tag_name().name(), "technical" | "ornaments"))
                .flat_map(elements),
        ) {
            let tag = row.tag_name().name();
            let kind = match tag {
                "tie" | "tied" => Kind::Tie,
                "slur" => Kind::Slur,
                "glissando" => Kind::Glissando,
                "slide" => Kind::Slide,
                "hammer-on" => Kind::HammerOn,
                "pull-off" => Kind::PullOff,
                "tremolo" => Kind::Tremolo,
                "arpeggiate" | "non-arpeggiate" if xml::printed_note_sign(source, row) => {
                    self.arpeggios
                        .entry((
                            position,
                            tag == "arpeggiate",
                            row.attribute("number").unwrap_or("1"),
                        ))
                        .or_default()
                        .push(ArpeggioHead {
                            serial: head.serial(),
                            source: row.range().start,
                            name: head.name,
                            staff: head.staff,
                            staff_local: row.attribute("number").is_none(),
                            unbroken: row.attribute("unbroken") == Some("yes"),
                            pitch: head.pitch,
                            mark: row
                                .attribute(if tag == "arpeggiate" {
                                    "direction"
                                } else {
                                    "type"
                                })
                                .map(str::to_owned),
                        });
                    continue;
                }
                _ => continue,
            };
            if kind != Kind::Tie && !xml::printed_note_sign(source, row) {
                continue;
            }
            let number = row.attribute("number").unwrap_or("1");
            let types: &[bool] = match row.attribute("type") {
                Some("start") => &[true],
                Some("stop") => &[false],
                Some("continue") if kind == Kind::Tie => &[true, false],
                Some("continue" | "let-ring") => continue,
                Some("single") | None if kind == Kind::Tremolo => {
                    let slashes = tremolo_count(row)?;
                    names.insert(head.serial());
                    out.origins.push(
                        &mut out.spans.tremolo,
                        "/music/spans/tremolo",
                        Tremolo {
                            id: None,
                            from: head.name(part, source_names),
                            to: None,
                            slashes,
                        },
                        |row| row.id.as_deref(),
                        row,
                    );
                    continue;
                }
                _ => {
                    return Err(at(
                        row,
                        INVALID_MUSICXML_NOTATION,
                        format!(
                            "Check the type attribute {:?} on this {}",
                            row.attribute("type").unwrap_or(""),
                            tag.replace('-', " ")
                        ),
                    ));
                }
            };
            for &start in types {
                if let Some(first) = claims.insert((kind, number, start), row) {
                    if kind == Kind::Slur && !start && !slurs::same_stop(first, row) {
                        return Err(at(
                            row,
                            INVALID_MUSICXML_SLUR,
                            "Two slurs end here with the same number but different markings. \
                             Check which start belongs to each end",
                        ));
                    }
                    if kind == Kind::Slur && !start {
                        repeated_slur_stops.push(((kind, number, start), first));
                    }
                }
            }
        }
        for ((kind, number, start), node) in repeated_slur_stops.into_iter().chain(claims) {
            // Pair a transferred slur on the lane that wrote it. Its address
            // still belongs to the surviving printed head.
            let lane = if matches!(kind, Kind::Slur | Kind::Tie) {
                value(source, "voice").unwrap_or(voice)
            } else {
                voice
            };
            if source != head.xml
                && self.endpoints.iter().rev().any(|existing| {
                    existing.serial == head.serial()
                        && existing.kind == kind
                        && existing.number == number
                        && existing.start == start
                        && (kind != Kind::Slur || existing.scope.0 == lane)
                        && xml::same_element(existing.node, node)
                })
            {
                continue;
            }
            let sequence = self.counts.entry(kind).or_default();
            if start {
                *sequence += 1;
            }
            let sound = if kind == Kind::Tie {
                children(source, "tie").find(|mark| {
                    let endpoint = if start { "start" } else { "stop" };
                    matches!(mark.attribute("type"), Some("continue"))
                        || mark.attribute("type") == Some(endpoint)
                })
            } else {
                None
            };
            self.endpoints.push(Endpoint {
                kind,
                serial: head.serial(),
                name: head.name,
                scope: (lane, head.staff),
                pitch: head.pitch,
                position,
                end,
                node,
                moved_from: (source != head.xml).then_some(source),
                number,
                start,
                sequence: *sequence,
                printed: xml::printed_note_sign(source, node) && !node.has_tag_name("tie"),
                sound,
                cue: head.head.cue.is_some(),
            });
        }
        Ok(())
    }

    pub(super) fn finish(
        self,
        part: &str,
        source_names: &names::SourceNames<'_>,
        names: &mut BTreeSet<usize>,
        grace_cuts: &BTreeMap<usize, (Position, i64)>,
        lines: &directions::Lines<'_, '_>,
        out: &mut Output,
    ) -> Result<()> {
        let mut opens = BTreeMap::<(Kind, &str, Option<Key>), Vec<&Endpoint<'_, '_>>>::new();
        let mut unpaired_stops = Vec::new();
        let mut pairs = Vec::new();
        let mut endpoints: Vec<_> = self
            .endpoints
            .iter()
            .filter(|row| row.kind != Kind::Slur)
            .collect();
        endpoints.sort_by_key(|row| (row.position, row.serial, row.start));
        for row in endpoints {
            let open = opens.entry(row.key()).or_default();
            if row.start {
                open.push(row);
            } else {
                if let Some(index) = match_start(open, row, out)? {
                    pairs.push((open.remove(index), row));
                } else {
                    unpaired_stops.push(row);
                }
            }
        }
        let mut alternate_stops = Vec::new();
        for stop in unpaired_stops {
            let open = opens.entry(stop.key()).or_default();
            if let Some(index) = match_start(open, stop, out)? {
                pairs.push((open.remove(index), stop));
            } else if let Some(start) = alternate_tie_start(&pairs, stop, out) {
                alternate_stops.push((start, stop));
            } else {
                out.notices.push(xml::notice(
                    stop.node,
                    SOURCE_REPAIRED,
                    format!(
                        "Left out the end of a {} with no start",
                        stop.kind.label().replace('-', " ")
                    ),
                ));
            }
        }
        let tie_site = |row: &Endpoint<'_, '_>| {
            grace_cuts
                .get(&row.serial)
                .copied()
                .unwrap_or((row.position, 0))
        };
        let tied_starts: BTreeSet<_> = pairs
            .iter()
            .filter(|(row, _)| row.kind == Kind::Tie)
            .map(|(row, _)| (tie_site(row), row.scope.1, row.pitch.map(Tone::key)))
            .collect();
        let mut missing_starts: Vec<_> = opens
            .values()
            .flatten()
            .copied()
            .filter(|row| {
                row.kind == Kind::Tie
                    && row.start
                    && !tied_starts.contains(&(
                        tie_site(row),
                        row.scope.1,
                        row.pitch.map(Tone::key),
                    ))
            })
            .collect();
        missing_starts.sort_by_key(|row| row.node.range().start);
        for row in missing_starts {
            if row.node.has_tag_name("tie")
                || row.sound.is_none()
                    && (row.cue
                        || row
                            .node
                            .ancestors()
                            .any(|node| node.has_tag_name("note") && child(node, "cue").is_some()))
            {
                return Err(at(
                    row.sound.unwrap_or(row.node),
                    UNSUPPORTED_MUSICXML_TIE_SEMANTICS,
                    "This tie has no matching end. Add the matching playback tie or, between \
                     silent cues, the matching printed tie",
                ));
            }
            let stop = recover_tie_stop(row, &self.tie_hosts, out)?;
            emit_pair(
                (row, &stop),
                curve_side(row.node),
                part,
                source_names,
                names,
                out,
                row.sequence,
            )?;
            let hidden = self.hidden_tie_stops.get(&(
                stop.position,
                stop.pitch.map(Tone::key),
                stop.scope.1,
            ));
            if let Some([node]) = hidden.map(Vec::as_slice).filter(|nodes| {
                row.sound.is_some()
                    && nodes
                        .iter()
                        .all(|node| value(*node, "duration") == value(stop.node, "duration"))
            }) {
                out.notices.push(xml::notice(
                    *node,
                    SOURCE_REPAIRED,
                    "Kept the playback tie at the time of the note left out",
                ));
            } else {
                out.notices.push(mujson_core::Diagnostic::new(
                    INFERRED_CROSS_VOICE_TIE,
                    mujson_core::Severity::Info,
                    row.name.resolve(part, source_names),
                    "The tie ends at the next note of its pitch in another voice",
                ));
            }
            if row.sound.is_some() && tie_site(row) >= tie_site(&stop) {
                report_repeat_tie(row, out);
            }
        }
        for (start, stop) in pairs {
            if start.kind == Kind::Tie
                && start.sound.or(stop.sound).is_some()
                && tie_site(start) >= tie_site(stop)
            {
                report_repeat_tie(start, out);
            }
            let sequence = if matches!(start.kind, Kind::Slide | Kind::Glissando) {
                lines
                    .note_line_ordinal(start.node)
                    .unwrap_or(start.sequence)
            } else {
                start.sequence
            };
            emit_pair(
                (start, stop),
                curve_side(start.node),
                part,
                source_names,
                names,
                out,
                sequence,
            )?;
        }
        for (start, stop) in alternate_stops {
            emit_pair(
                (start, stop),
                curve_side(start.node),
                part,
                source_names,
                names,
                out,
                start.sequence,
            )?;
            let from = start.name.resolve(part, source_names);
            let to = stop.name.resolve(part, source_names);
            let styles = out.appearance.tie.get_or_insert_with(Vec::new);
            if let Some(style) = styles.iter_mut().find(|row| row.of == from && row.to == to) {
                style.print_start = Some(true);
            } else {
                styles.push(TieStyle {
                    of: from,
                    to,
                    placement: None,
                    color: None,
                    size: None,
                    line_type: None,
                    print_start: Some(true),
                    dash_length: None,
                    space_length: None,
                    segments: None,
                });
            }
        }
        let slurs = slurs::pair(&self.endpoints, grace_cuts, out)?;
        finish_slurs(slurs, part, source_names, names, grace_cuts, out)?;
        for row in opens.into_values().flatten() {
            if row.kind == Kind::Tie {
                continue;
            }
            out.notices.push(xml::notice(
                row.node,
                SOURCE_REPAIRED,
                format!(
                    "Left out the start of a {} with no end",
                    row.kind.label().replace('-', " ")
                ),
            ));
        }
        let mut arpeggios = BTreeMap::new();
        let mut arpeggio_sites = BTreeMap::<_, Vec<_>>::new();
        if !self.arpeggios.is_empty() {
            for ((position, _), hosts) in &self.tie_hosts {
                for host in hosts {
                    let cut = grace_cuts
                        .get(&host.node.range().start)
                        .copied()
                        .unwrap_or((*position, 0));
                    arpeggio_sites.entry(cut).or_default().push(host);
                }
            }
        }
        for ((position, arpeggio, number), heads) in self.arpeggios {
            let mut by_cut: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for head in heads {
                let cut = grace_cuts
                    .get(&head.serial)
                    .copied()
                    .unwrap_or((position, 0));
                by_cut.entry(cut).or_default().push(head);
            }
            for (cut, heads) in by_cut {
                let unbroken = heads.iter().any(|head| head.unbroken);
                for head in heads {
                    let staff = (arpeggio && !unbroken && head.staff_local).then_some(head.staff);
                    arpeggios
                        .entry((cut, arpeggio, number, staff))
                        .or_insert_with(Vec::new)
                        .push(head);
                }
            }
        }
        let mut source_order = arpeggios
            .iter()
            .filter(|((_, arpeggio, _, _), _)| *arpeggio)
            .map(|(key, heads)| {
                (
                    heads
                        .iter()
                        .map(|head| head.serial)
                        .min()
                        .expect("nonempty arpeggio"),
                    *key,
                )
            })
            .collect::<Vec<_>>();
        source_order.sort_unstable();
        let arpeggio_ordinals = source_order
            .into_iter()
            .enumerate()
            .map(|(ordinal, (_, key))| (key, ordinal + 1))
            .collect::<BTreeMap<_, _>>();
        for (site, mut heads) in arpeggios {
            let (cut, arpeggio, _, _) = site;
            if !arpeggio {
                let bottom = heads
                    .iter()
                    .filter(|head| head.mark.as_deref() == Some("bottom"))
                    .count();
                let top = heads
                    .iter()
                    .filter(|head| head.mark.as_deref() == Some("top"))
                    .count();
                if (bottom, top, heads.len()) != (1, 1, 2) {
                    return Err(xml::failure(
                        INVALID_MUSICXML_NON_ARPEGGIATE,
                        None,
                        "Mark just one bottom and one top for this non-arpeggio bracket",
                    ));
                }
            }
            heads.sort_by_key(|head| (std::cmp::Reverse(head.staff), head.pitch));
            let bottom = if arpeggio {
                heads.first()
            } else {
                heads
                    .iter()
                    .find(|head| head.mark.as_deref() == Some("bottom"))
            };
            let top = if arpeggio {
                heads.last()
            } else {
                heads
                    .iter()
                    .find(|head| head.mark.as_deref() == Some("top"))
            };
            if let (Some(bottom), Some(top)) = (bottom, top) {
                let [bottom_id, top_id] = [bottom, top].map(|head| {
                    names.insert(head.serial);
                    head.name.resolve(part, source_names)
                });
                if arpeggio {
                    let rank = |staff, pitch: Option<Tone>| {
                        (
                            std::cmp::Reverse(staff),
                            pitch.map(|tone| tone.pitch.diatonic()),
                        )
                    };
                    let limits = rank(bottom.staff, bottom.pitch)..=rank(top.staff, top.pitch);
                    let mut enclosed = Vec::new();
                    for peer in arpeggio_sites.get(&cut).into_iter().flatten() {
                        if limits.contains(&rank(peer.scope.1, peer.pitch))
                            && !heads
                                .iter()
                                .any(|head| head.serial == peer.node.range().start)
                        {
                            let (line, column) = xml::location(peer.node);
                            enclosed.push(format!("xml:{line}:{column}"));
                        }
                    }
                    if !enclosed.is_empty() {
                        out.notices.push(mujson_core::Diagnostic::new(
                            ARPEGGIO_ENCLOSED_HEADS_INCLUDED,
                            mujson_core::Severity::Info,
                            format!("{part}-arpeggio{}", arpeggio_ordinals[&site]),
                            format!(
                                "This bracket also covers notes {} that lack the sign. \
                                     Include those notes or shorten the bracket",
                                enclosed.join(", ")
                            ),
                        ));
                    }
                    let direction = heads.iter().find_map(|row| row.mark.clone());
                    out.origins.push_offset(
                        &mut out.spans.arpeggio,
                        "/music/spans/arpeggio",
                        Arpeggio {
                            id: None,
                            bottom: bottom_id,
                            top: top_id,
                            direction,
                        },
                        |row| row.id.as_deref(),
                        bottom.source,
                    );
                } else {
                    out.origins.push_offset(
                        &mut out.spans.non_arpeggiate,
                        "/music/spans/non_arpeggiate",
                        NonArpeggiate {
                            id: None,
                            bottom: bottom_id,
                            top: top_id,
                        },
                        |row| row.id.as_deref(),
                        bottom.source,
                    );
                }
            }
        }
        Ok(())
    }
}

fn alternate_tie_start<'row, 'a, 'i>(
    pairs: &[(&'row Endpoint<'a, 'i>, &Endpoint<'_, '_>)],
    stop: &Endpoint<'_, '_>,
    out: &Output,
) -> Option<&'row Endpoint<'a, 'i>> {
    if stop.kind != Kind::Tie || !stop.printed || stop.sound.is_none() {
        return None;
    }
    let mut fronts = pairs.iter().filter(|(front, first)| {
        front.key() == stop.key()
            && front.scope == stop.scope
            && front.printed
            && front.sound.is_some()
            && first.position != stop.position
            && out
                .route_joins
                .get(&Position {
                    bar: front.position.bar,
                    at: front.end,
                })
                .is_some_and(|cuts| cuts.contains(&stop.position) && cuts.contains(&first.position))
    });
    let (front, _) = fronts.next()?;
    fronts.next().is_none().then_some(*front)
}

fn match_start(
    open: &[&Endpoint<'_, '_>],
    stop: &Endpoint<'_, '_>,
    out: &Output,
) -> Result<Option<usize>> {
    let ranked = open
        .iter()
        .enumerate()
        .filter(|(_, row)| row.serial != stop.serial)
        .map(|(index, row)| {
            let touching = adjacent(row, stop, out);
            let ranking = (
                touching && stop.kind == Kind::Tie,
                row.scope.0 == stop.scope.0,
                row.scope.1 == stop.scope.1,
            );
            (ranking, row.position, index)
        });
    let candidate = ranked.max();
    if let Some((_, _, index)) = candidate {
        if stop.kind == Kind::Tie
            && open[index].scope.0 != stop.scope.0
            && open
                .iter()
                .filter(|row| {
                    row.scope.1 == stop.scope.1
                        && adjacent(row, stop, out) == adjacent(open[index], stop, out)
                })
                .count()
                > 1
        {
            return Err(at(
                stop.node,
                AMBIGUOUS_MUSICXML_TIE,
                "More than one voice could start this tie. Match each end to a single voice",
            ));
        }
    }
    Ok(candidate.map(|(_, _, i)| i))
}

fn adjacent(start: &Endpoint<'_, '_>, stop: &Endpoint<'_, '_>, out: &Output) -> bool {
    let end = Position {
        bar: start.position.bar,
        at: start.end,
    };
    end == stop.position
        || out
            .route_joins
            .get(&end)
            .is_some_and(|cuts| cuts.contains(&stop.position))
        || end.bar + 1 == stop.position.bar
            && out.lengths.get(end.bar) == Some(&end.at)
            && stop.position.at == Rational::ZERO
}

fn recover_tie_stop<'a, 'i>(
    front: &Endpoint<'a, 'i>,
    hosts: &BTreeMap<(Position, Option<Key>), Vec<TieHost<'a, 'i>>>,
    out: &Output,
) -> Result<Endpoint<'a, 'i>> {
    let end = Position {
        bar: front.position.bar,
        at: front.end,
    };
    let mut cuts = out.route_joins.get(&end).cloned().unwrap_or_default();
    cuts.insert(end);
    if out.lengths.get(end.bar) == Some(&end.at) && !out.route_joins.contains_key(&end) {
        cuts.insert(Position {
            bar: end.bar + 1,
            at: Rational::ZERO,
        });
    }
    let pitch = front.pitch.map(Tone::key);
    let candidates: Vec<_> = cuts
        .into_iter()
        .flat_map(|cut| {
            hosts
                .get(&(cut, pitch))
                .into_iter()
                .flatten()
                .map(move |host| (cut, host))
        })
        .filter(|(_, host)| {
            host.node.range().start != front.serial && host.cue == front.cue && !host.name.grace
        })
        .collect();
    let rank = |host: &TieHost<'_, '_>| {
        let authored = children(host.node, "tie").any(|row| row.attribute("type") == Some("stop"))
            || notations(host.node)
                .any(|row| row.has_tag_name("tied") && row.attribute("type") == Some("stop"));
        (
            authored,
            host.scope.0 == front.scope.0,
            host.scope.1 == front.scope.1,
        )
    };
    let best = candidates.iter().copied().min_by_key(|(_, host)| {
        let voice = host.scope.0;
        (
            std::cmp::Reverse(rank(host)),
            voice.parse::<u64>().unwrap_or(u64::MAX),
            voice,
            host.node.range().start,
        )
    });
    let result = best.filter(|(cut, host)| {
        candidates
            .iter()
            .all(|(other_cut, other)| other_cut == cut || rank(other) < rank(host))
    });
    let Some((cut, host)) = result else {
        let place = front.sound.unwrap_or(front.node);
        let broken = candidates.is_empty().then(|| {
            let note = place.ancestors().find(|row| row.has_tag_name("note"))?;
            broken_tie(note)
        });
        return Err(at(
            place,
            INVALID_MUSICXML_TIE,
            broken.flatten().unwrap_or_else(|| {
                "It is not certain which note ends this tie: several notes of its pitch follow it \
                 at once"
                    .into()
            }),
        ));
    };
    Ok(Endpoint {
        kind: Kind::Tie,
        serial: host.node.range().start,
        name: host.name,
        scope: host.scope,
        pitch: host.pitch,
        position: cut,
        end: cut.at,
        node: host.node,
        moved_from: None,
        number: front.number,
        printed: false,
        sound: None,
        cue: host.cue,
        start: false,
        sequence: front.sequence,
    })
}

fn report_repeat_tie(start: &Endpoint<'_, '_>, out: &mut Output) {
    out.notices.push(xml::notice(
        start.node,
        INFERRED_REPEAT_TIE,
        "The tie sounds only on passes when the same pitch continues",
    ));
}

fn tremolo_count(row: Xml<'_, '_>) -> Result<u8> {
    row.text()
        .unwrap_or("")
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=8).contains(n))
        .ok_or_else(|| {
            at(
                row,
                INVALID_TREMOLO,
                "Give this tremolo a whole number of strokes from 1 to 8",
            )
        })
}

fn curve_side(node: Xml<'_, '_>) -> Option<Placement> {
    placement(node).or_else(|| match node.attribute("orientation") {
        Some("over") => Some(Placement::Above),
        Some("under") => Some(Placement::Below),
        _ => None,
    })
}

/// The side written at the start of a slur, else at its end.
fn slur_side(start: &Endpoint<'_, '_>, stop: &Endpoint<'_, '_>) -> Option<Placement> {
    curve_side(start.node).or_else(|| curve_side(stop.node))
}

fn finish_slurs(
    mut pairs: Vec<Pair<'_, '_, '_>>,
    part: &str,
    source_names: &names::SourceNames<'_>,
    names: &mut BTreeSet<usize>,
    grace_cuts: &BTreeMap<usize, (Position, i64)>,
    out: &mut Output,
) -> Result<()> {
    // Number only the retained source arcs, in written onset and phase order.
    // Source ordinals supply the lexical tie-break at coincident heads.
    let source_head_key = |row: &Endpoint<'_, '_>| (row.name.grace, row.name.ordinal.to_string());
    let order = |(start, stop): &(&Endpoint<'_, '_>, &Endpoint<'_, '_>)| {
        let (cut, phase) = grace_cuts
            .get(&start.serial)
            .copied()
            .unwrap_or((start.position, 0));
        (
            slurs::written_key(cut, phase, &out.lengths),
            start.number.parse::<u32>().ok(),
            source_head_key(start),
            source_head_key(stop),
        )
    };
    pairs.sort_by_cached_key(order);
    let mut stated = BTreeMap::<_, Vec<Option<Placement>>>::new();
    for (start, stop) in &pairs {
        let sides = stated.entry((start.serial, stop.serial)).or_default();
        sides.push(slur_side(start, stop));
    }
    let mut duplicates = BTreeMap::<_, Vec<usize>>::new();
    let mut kept = Vec::<(Pair<'_, '_, '_>, Option<Placement>)>::new();
    for (start, stop) in pairs {
        if start.pitch.is_none() && stop.pitch.is_none() {
            return Err(at(
                start.node,
                INVALID_MUSICXML_SLUR,
                "This slur joins two rests. In MuJSON one of its ends is a note",
            ));
        }
        let ends = (start.serial, stop.serial);
        let mut side = slur_side(start, stop);
        if side.is_none() {
            if let Some((found, reason)) = slurs::side_among(start.node, stop.node, &stated[&ends])
            {
                let name = if found == Placement::Above {
                    "above"
                } else {
                    "below"
                };
                out.notices.push(xml::notice(
                    start.node,
                    SOURCE_REPAIRED,
                    format!(
                        "Slur number {} has the same ends as another one and states no side; {reason}, so \
                         it is {name}",
                        start.number
                    ),
                ));
                side = Some(found);
            }
        }
        let lane = duplicates.entry(ends).or_default();
        let compare = |a: &Endpoint<'_, '_>, b: &Endpoint<'_, '_>| {
            // Copies with source IDs are merged with the other spans.
            a.node.attribute("id").is_none()
                && b.node.attribute("id").is_none()
                && ["line-type", "color", "dash-length", "space-length"]
                    .iter()
                    .all(|attribute| a.node.attribute(*attribute) == b.node.attribute(*attribute))
        };
        // Those that are equal only by the rules are merged with the other spans.
        if lane.iter().any(|&index| {
            let ((left, right), other) = kept[index];
            compare(left, start) && compare(right, stop) && other == side
        }) {
            out.notices.push(xml::notice(
                start.node,
                SOURCE_REPAIRED,
                "Kept one copy of the slur between these two notes",
            ));
        } else {
            lane.push(kept.len());
            kept.push(((start, stop), side));
        }
    }
    kept.sort_by_cached_key(|(pair, _)| order(pair));
    for (index, ((start, stop), side)) in kept.into_iter().enumerate() {
        emit_pair(
            (start, stop),
            side,
            part,
            source_names,
            names,
            out,
            index + 1,
        )?;
    }
    Ok(())
}

fn emit_pair(
    (start, stop): Pair<'_, '_, '_>,
    side: Option<Placement>,
    part: &str,
    source_names: &names::SourceNames<'_>,
    names: &mut BTreeSet<usize>,
    out: &mut Output,
    sequence: usize,
) -> Result<()> {
    let [from, to] = [start, stop].map(|row| {
        names.insert(row.serial);
        row.name.resolve(part, source_names)
    });
    let placement = if start.kind == Kind::Tremolo {
        for node in [start.node, stop.node] {
            if curve_side(node).is_some() {
                out.notices.push(xml::notice(
                    node,
                    MUSICXML_TREMOLO_PLACEMENT_LOSS,
                    "The tremolo strokes follow the stems. Left out the separate position",
                ));
            }
        }
        None
    } else {
        side
    };
    let color = start.node.attribute("color").map(str::to_owned);
    let line_type = start
        .node
        .attribute("line-type")
        .filter(|line| *line != "solid" || start.kind == Kind::Slide)
        .map(|line| {
            xml::vocabulary(
                start.node,
                "line type",
                line,
                INVALID_APPEARANCE_PROPERTIES,
                line.parse(),
            )
        })
        .transpose()?;
    let inscription = start
        .node
        .text()
        .map(|raw| printed(start.node, raw))
        .filter(|text| !text.is_empty());
    let default = match start.kind {
        Kind::HammerOn => span_label("hammer_on", None),
        Kind::PullOff => span_label("pull_off", None),
        _ => None,
    };
    let label = match default {
        Some(SpanLabel::Letter(default)) => inscription
            .as_ref()
            .filter(|text| *text != default)
            .cloned(),
        _ => None,
    };
    let style = placement.is_some() || color.is_some() || line_type.is_some() || label.is_some();
    let id = if start.kind == Kind::Slur {
        source_names
            .authored(start.node)
            .map(str::to_owned)
            .or_else(|| style.then(|| source_names.generated(format!("{part}-slur{sequence}"))))
    } else if matches!(start.kind, Kind::Slide | Kind::Glissando) {
        source_names
            .authored(start.node)
            .map(str::to_owned)
            .or_else(|| {
                style.then(|| source_names.generated(format!("{part}-line-endpoint{sequence}")))
            })
    } else if matches!(start.kind, Kind::HammerOn | Kind::PullOff | Kind::Tremolo) {
        source_names
            .authored(start.node)
            .map(str::to_owned)
            .or_else(|| {
                style.then(|| {
                    source_names.generated(format!("{part}-{}{sequence}", start.kind.label()))
                })
            })
    } else {
        None
    };
    match start.kind {
        Kind::Tie => {
            if let Some(sound) = start.sound.or(stop.sound) {
                if start.node.has_tag_name("tie") && stop.node.has_tag_name("tie") {
                    return Err(at(
                        sound,
                        UNSUPPORTED_MUSICXML_TIE_SEMANTICS,
                        "This playback tie has no matching printed tie. Add both ends of the \
                         printed tie",
                    ));
                }
            } else if !(start.cue && stop.cue) {
                if start.name.grace || stop.name.grace {
                    return Err(at(
                        start.node,
                        UNSUPPORTED_MUSICXML_TIE_SEMANTICS,
                        "This printed tie touches a grace note. Add matching playback ties to \
                         both notes unless both are silent cues",
                    ));
                }
                let mut notice = xml::notice(
                    start.node,
                    MUSICXML_TIED_WITHOUT_TIE,
                    "Kept the printed tie even though the file gives no matching playback tie",
                );
                notice.severity = mujson_core::Severity::Warning;
                out.notices.push(notice);
            }
            if style || !start.printed && stop.printed {
                push(
                    &mut out.appearance.tie,
                    TieStyle {
                        of: from.clone(),
                        to: to.clone(),
                        placement,
                        color,
                        size: None,
                        line_type,
                        print_start: (!start.printed && stop.printed).then_some(false),
                        dash_length: None,
                        space_length: None,
                        segments: None,
                    },
                );
            }
            out.origins.tie(
                out.spans.tie.as_ref().map_or(0, Vec::len),
                (from.clone(), to.clone()),
                common::notices::TieOrigin {
                    location: xml::location(start.node),
                    mixed_cue: (start.cue != stop.cue)
                        .then(|| xml::location(if start.cue { start.node } else { stop.node })),
                },
            );
            push(&mut out.spans.tie, Tie { from, to });
            report_retained_span(start, stop, out);
            return Ok(());
        }
        Kind::Slur => out.origins.push(
            &mut out.spans.slur,
            "/music/spans/slur",
            Slur {
                id: id.clone(),
                from,
                to,
            },
            |row| row.id.as_deref(),
            start.node,
        ),
        Kind::Glissando => out.origins.push(
            &mut out.spans.glissando,
            "/music/spans/glissando",
            Glissando {
                id: id.clone(),
                from,
                to,
                text: inscription,
            },
            |row| row.id.as_deref(),
            start.node,
        ),
        Kind::Slide => out.origins.push(
            &mut out.spans.slide,
            "/music/spans/slide",
            Slide {
                id: id.clone(),
                from,
                to,
                text: inscription,
            },
            |row| row.id.as_deref(),
            start.node,
        ),
        Kind::HammerOn => out.origins.push(
            &mut out.spans.hammer_on,
            "/music/spans/hammer_on",
            HammerOn {
                id: id.clone(),
                from,
                to,
            },
            |row| row.id.as_deref(),
            start.node,
        ),
        Kind::PullOff => out.origins.push(
            &mut out.spans.pull_off,
            "/music/spans/pull_off",
            PullOff {
                id: id.clone(),
                from,
                to,
            },
            |row| row.id.as_deref(),
            start.node,
        ),
        Kind::Tremolo => {
            out.measured_tremolo_heads
                .extend([start.serial, stop.serial]);
            out.origins.push(
                &mut out.spans.tremolo,
                "/music/spans/tremolo",
                Tremolo {
                    id: id.clone(),
                    from,
                    to: Some(to),
                    slashes: tremolo_count(start.node)?,
                },
                |row| row.id.as_deref(),
                start.node,
            );
        }
    }
    if let Some(of) = id.filter(|_| style) {
        let mut row = span_style(of, placement, color, line_type);
        row.text = label;
        push(&mut out.appearance.span, row);
    }
    report_retained_span(start, stop, out);
    Ok(())
}

fn report_retained_span(start: &Endpoint<'_, '_>, stop: &Endpoint<'_, '_>, out: &mut Output) {
    if let Some(source) = start.moved_from.or(stop.moved_from) {
        out.notices.push(xml::notice(
            source,
            SOURCE_REPAIRED,
            format!(
                "Kept the printed {} at the time of the note left out",
                start.kind.label().replace('-', " ")
            ),
        ));
    }
}

pub(super) fn span_style(
    of: String,
    placement: Option<Placement>,
    color: Option<String>,
    line_type: Option<LineType>,
) -> SpanStyle {
    SpanStyle {
        of,
        placement,
        color,
        line_type,
        text: None,
        spread: None,
        enclosure: None,
        language: None,
        unbroken: None,
        size: None,
        font: None,
        dash_length: None,
        space_length: None,
        segments: None,
    }
}

pub(super) fn observe_grace_stem(node: Xml<'_, '_>, out: &mut Output) {
    if let Some(stem) = child(node, "stem").filter(|stem| {
        xml::hidden(*stem) || matches!(stem.text().map(str::trim), Some("none" | "double"))
    }) {
        out.notices.push(xml::notice(
            stem,
            MUSICXML_GRACE_STEM_LOSS,
            "Left out the separate stem setting for this grace note. Used its usual stem",
        ));
    }
}

impl PartReader<'_, '_, '_> {
    pub(super) fn finish_fingerings(
        &mut self,
        heads: &mut [SourceHead<'_, '_>],
        out: &mut Output,
    ) -> Result<()> {
        let stacks = heads
            .iter()
            .enumerate()
            .filter(|(_, head)| head.fingering_stack.is_some())
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if let [owner] = stacks.as_slice() {
            let mut pitch_order: Vec<_> = (0..heads.len()).collect();
            let pitch = |index: usize| heads[index].pitch.map(Tone::key);
            pitch_order.sort_by_key(|&index| std::cmp::Reverse(pitch(index)));
            let entries = heads[*owner]
                .head
                .fingering
                .as_deref()
                .unwrap_or("")
                .split(' ')
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if entries.len() == heads.len()
                && heads.iter().enumerate().all(|(index, head)| {
                    (index == *owner || head.head.fingering.is_none()) && head.pitch.is_some()
                })
                && pitch_order
                    .windows(2)
                    .all(|pair| pitch(pair[0]) != pitch(pair[1]))
            {
                let sources = std::mem::take(&mut heads[*owner].fingering_sources);
                heads[*owner].fingering_stack = None;
                for ((index, entry), source) in pitch_order.into_iter().zip(entries).zip(sources) {
                    heads[index].head.fingering = Some(entry);
                    heads[index].fingering_sources.push(source);
                }
            }
        }
        for head in heads {
            if let Some(source) = head.fingering_stack {
                out.notices.push(xml::notice(
                    source,
                    MUSICXML_FINGERING_STACK_LOSS,
                    "Kept the numbers on the original note because it is unclear how to divide them \
                     among the notes",
                ));
            }
            for (index, &(source, bracketed)) in head.fingering_sources.iter().enumerate() {
                let side = source
                    .attribute("placement")
                    .map(|side| {
                        xml::vocabulary(
                            source,
                            "placement",
                            side,
                            INVALID_APPEARANCE_PROPERTIES,
                            side.parse(),
                        )
                    })
                    .transpose()?;
                let font = presentation::font(source, true)?;
                let color = source.attribute("color").map(str::to_owned);
                if side.is_some() || font.is_some() || color.is_some() || bracketed {
                    self.names.insert(head.serial());
                    push(
                        &mut out.appearance.fingering,
                        FingeringStyle {
                            of: head.name(&self.id, self.source_names),
                            entry: (index + 1) as u32,
                            bracketed: bracketed.then(|| "round".into()),
                            enclosure: None,
                            placement: side,
                            color,
                            size: None,
                            font,
                        },
                    );
                }
            }
        }
        Ok(())
    }
}

fn event_size(node: Xml<'_, '_>) -> Option<NotationSize> {
    child(node, "type")
        .filter(|value| xml::printed_note_sign(node, *value))
        .and_then(|row| row.attribute("size"))
        .and_then(|size| match size {
            "full" | "cue" | "large" => size.parse().ok(),
            "grace-cue" => Some(NotationSize::GraceCue),
            _ => None,
        })
}

fn head_look(row: Option<Xml<'_, '_>>, shape: Option<NoteheadShape>, tablature: bool) -> HeadLook {
    let written = |name| row.and_then(|node| node.attribute(name));
    let glyph = |name| written(name).filter(|_| !tablature);
    HeadLook {
        shape,
        filled: glyph("filled").map(|v| v == "yes"),
        smufl: glyph("smufl").map(str::to_owned),
        bracketed: (written("parentheses") == Some("yes")).then(|| "round".into()),
        color: written("color").map(str::to_owned),
        size: None,
    }
}

pub(super) fn shared_look(
    own: &hidden_notes::Event<'_, '_>,
    printed_head: &hidden_notes::Event<'_, '_>,
) -> Result<HeadLook> {
    let (note, partner) = (own.note, printed_head.note);
    let mut look = HeadLook {
        size: event_size(note),
        color: note.attribute("color").map(str::to_owned),
        ..HeadLook::default()
    };
    let mut printed = head_look(
        child(partner, "notehead"),
        Some(percussion::notehead(partner)?),
        false,
    );
    printed.size = event_size(partner);
    printed.color = printed
        .color
        .or_else(|| partner.attribute("color").map(str::to_owned));
    look.share(
        rhythm::head_value(own)?,
        printed,
        rhythm::head_value(printed_head)?,
    );
    Ok(look)
}

impl<'a, 'i> PartReader<'a, 'i, '_> {
    pub(super) fn note_appearance(
        &mut self,
        head: &SourceHead<'a, 'i>,
        place: Position,
        playable_cue: bool,
        out: &mut Output,
    ) -> Result<()> {
        let node = head.xml;
        let note = &head.head.note;
        if child(node, "grace").is_some() && child(node, "tie").is_none() {
            observe_grace_stem(node, out);
        }
        if let Some(rest) = child(node, "rest") {
            if let Some(notehead) = child(node, "notehead") {
                out.notices.push(xml::notice(
                    notehead,
                    MUSICXML_REST_NOTEHEAD_LOSS,
                    "Used the usual sign for this rest",
                ));
            }
            match (value(rest, "display-step"), value(rest, "display-octave")) {
                (Some(_), _) if self.tablatures.has(head.staff) => out.notices.push(xml::notice(
                    rest,
                    MUSICXML_TABLATURE_LOSS,
                    "The place of this rest on a tablature was left out",
                )),
                (Some(step), Some(octave))
                    if octave.parse::<u8>().is_ok_and(|octave| octave <= 9)
                        && percussion::diatonic(step, octave).is_some() =>
                {
                    self.rests.push(RestPlace {
                        node,
                        of: head.name,
                        staff: head.staff,
                        at: place,
                        diatonic: percussion::diatonic(step, octave).expect("checked"),
                    });
                }
                (None, None) => {}
                (step, octave) => out.notices.push(xml::notice(
                    rest,
                    SOURCE_REPAIRED,
                    format!(
                        "The position {}{} given for this rest is not a pitch MuJSON can write. \
                         Used the usual position for the rest",
                        step.unwrap_or("(no step)"),
                        octave.unwrap_or("(no octave)")
                    ),
                )),
            }
        }
        let mut dots = children(node, "dot");
        if let Some(dot) = dots.next() {
            let color = |node: Xml<'_, '_>| node.attribute("color").map(str::to_owned);
            let side = dot.attribute("placement");
            let ink = color(dot);
            if (side.is_some() || ink.is_some())
                && dots.all(|other| other.attribute("placement") == side && color(other) == ink)
            {
                self.names.insert(head.serial());
                push(
                    &mut out.appearance.dot,
                    DotStyle {
                        of: head.name(&self.id, self.source_names),
                        placement: side
                            .map(|side| {
                                xml::vocabulary(
                                    dot,
                                    "placement",
                                    side,
                                    INVALID_APPEARANCE_PROPERTIES,
                                    side.parse(),
                                )
                            })
                            .transpose()?,
                        color: ink,
                        size: None,
                    },
                );
            }
        }
        if NoteKind::of(note) != NoteKind::Rest {
            let shape = percussion::notehead(node)?;
            let instrument = head.pitch.and_then(|tone| tone.instrument);
            let instrument = instrument.map(|index| &self.percussion.instruments[index]);
            let usual = instrument.and_then(|row| row.notehead);
            let shape = (shape != usual.unwrap_or(NoteheadShape::Normal)).then_some(shape);
            if let Some(instrument) = instrument {
                let position = self.percussion.place(node)?;
                if position.is_none() {
                    out.notices.push(xml::notice(
                        node,
                        SOURCE_REPAIRED,
                        if percussion::without_place(node) {
                            "This unpitched note has no place on the staff. Used the usual place for its \
                             instrument or the middle line if none is given".into()
                        } else {
                            format!(
                                "This note stands at {}, far from any staff; it was read at the usual place of \
                                 its instrument",
                                percussion::written_place(node)
                            )
                        },
                    ));
                }
                if let Some(position) = position.filter(|place| *place != instrument.position) {
                    self.names.insert(head.serial());
                    let of = head.name(&self.id, self.source_names);
                    push(&mut out.appearance.position, PositionStyle { of, position });
                }
            }
            let tablature = self.tablatures.has(head.staff);
            let fret =
                |shape: &NoteheadShape| matches!(shape, NoteheadShape::Normal | NoteheadShape::X);
            let notehead = child(node, "notehead");
            if let Some(row) = notehead.filter(|row| {
                tablature
                    && (shape.is_some_and(|shape| !fret(&shape))
                        || row.has_attribute("filled")
                        || row.has_attribute("smufl"))
            }) {
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_TABLATURE_LOSS,
                    "A tablature prints frets and crosses, no other notehead; the look of this one \
                     was left out",
                ));
            }
            let shape = shape.filter(|shape| !tablature || fret(shape));
            let shared = out.shared.remove(&node.range().start);
            if shape.is_some() || notehead.is_some() || shared.is_some() {
                let HeadLook {
                    color,
                    bracketed,
                    shape,
                    filled,
                    size,
                    smufl,
                } = shared.unwrap_or_else(|| head_look(notehead, shape, tablature));
                if shape.is_some()
                    || filled.is_some()
                    || size.is_some()
                    || bracketed.is_some()
                    || color.is_some()
                    || smufl.is_some()
                {
                    self.names.insert(head.serial());
                    push(
                        &mut out.appearance.notehead,
                        NoteheadStyle {
                            of: head.name(&self.id, self.source_names),
                            smufl,
                            shape,
                            filled,
                            bracketed,
                            color,
                            size,
                        },
                    );
                }
            }
        }
        self.string_appearance(head, out)?;
        let color = node.attribute("color").map(str::to_owned);
        let size = event_size(node).or_else(|| playable_cue.then_some(NotationSize::Cue));
        if color.is_some() || size.is_some() {
            self.names.insert(head.serial());
            push(
                &mut out.appearance.event,
                EventStyle {
                    of: head.name(&self.id, self.source_names),
                    color,
                    size,
                },
            );
        }
        for claim in &head.auxiliary {
            let node = claim.node;
            let bracketed = if node.attribute("parentheses") == Some("yes") {
                Some("round".into())
            } else if node.attribute("bracket") == Some("yes") {
                Some("square".into())
            } else {
                None
            };
            let smufl = node.attribute("smufl").map(str::to_owned);
            let placement = placement(node);
            let color = node.attribute("color").map(str::to_owned);
            if bracketed.is_some() || smufl.is_some() || placement.is_some() || color.is_some() {
                self.names.insert(head.serial());
                push(
                    &mut out.appearance.ornament_accidental,
                    OrnamentAccidentalStyle {
                        of: head.name(&self.id, self.source_names),
                        mark: claim
                            .owner
                            .parse()
                            .expect("supported ornament accidental owner"),
                        auxiliary: if claim.lower {
                            AuxiliarySide::Lower
                        } else {
                            AuxiliarySide::Upper
                        },
                        bracketed,
                        smufl,
                        placement,
                        color,
                        size: None,
                    },
                );
            }
        }
        let mut styles = Vec::new();
        let mut patterns = BTreeMap::new();
        let mut last = [None; 2];
        let mut reordered = false;
        for mark in notations(node)
            .filter(|row| row.has_tag_name("ornaments") && !xml::hidden(*row))
            .flat_map(elements)
            .filter(|row| !xml::hidden(*row))
        {
            let kind = if mark.has_tag_name("trill-mark") {
                "trill".into()
            } else {
                mark.tag_name().name().replace('-', "_")
            };
            if let Some(rank) = mujson_core::interop::ornament_pattern_rank(&kind) {
                if let std::collections::btree_map::Entry::Vacant(slot) = patterns.entry(kind) {
                    slot.insert(mark.range().start);
                    let below = usize::from(curve_side(mark) == Some(Placement::Below));
                    reordered |= last[below].is_some_and(|previous| previous > rank);
                    last[below] = Some(rank);
                }
            }
        }
        if reordered {
            self.names.insert(head.serial());
            out.ornament_sources
                .insert(head.name(&self.id, self.source_names), patterns);
        }
        mark_styles(
            head,
            false,
            || head.name(&self.id, self.source_names),
            &mut styles,
        )?;
        if !styles.is_empty() {
            self.names.insert(head.serial());
            out.appearance
                .mark
                .get_or_insert_with(Vec::new)
                .extend(styles);
        }
        Ok(())
    }
}

fn mark_styles(
    head: &SourceHead<'_, '_>,
    whole_item: bool,
    of: impl Fn() -> String,
    styles: &mut Vec<MarkStyle>,
) -> Result<()> {
    let node = head.xml;
    for point in head
        .points
        .iter()
        .filter(|point| point.whole_item == whole_item)
    {
        let conventional = point.side.is_some()
            && (point.kind == MarkKind::Fermata
                || point.glyph.starts_with("artic")
                    && mujson_core::interop::mark_from_glyph(point.glyph)
                        .is_none_or(|g| g.smufl.is_none()));
        let side = point
            .side
            .filter(|side| point.kind != MarkKind::Fermata || *side != Placement::Above);
        let color = point.node.attribute("color").map(str::to_owned);
        if conventional && side.is_none() && color.is_none() {
            continue;
        }
        let mut style = mark_style(of(), point.kind, side, color);
        style.smufl = (!conventional).then(|| point.glyph.into());
        if !styles.contains(&style) {
            styles.push(style);
        }
    }
    for row in notations(node).filter(|row| !xml::hidden(*row)) {
        if whole_item != matches!(row.tag_name().name(), "fermata" | "articulations") {
            continue;
        }
        let rows = match row.tag_name().name() {
            "fermata" => vec![row],
            "tied" if row.attribute("type") == Some("let-ring") => vec![row],
            "articulations" | "technical" | "ornaments" => {
                elements(row).filter(|row| !xml::hidden(*row)).collect()
            }
            _ => Vec::new(),
        };
        for mark in rows {
            if point::generic(mark) || head.auxiliary.iter().any(|claim| claim.node == mark) {
                continue;
            }
            let kind = match mark.tag_name().name() {
                "trill-mark" => "trill".into(),
                "tied" => "let_ring".into(),
                "strong-accent" if mark.attribute("type") == Some("down") => {
                    "strong_accent_down".into()
                }
                "fingering" | "string" | "fret" | "other-articulation" | "hammer-on"
                | "pull-off" | "tremolo" | "wavy-line" => continue,
                tag => tag.replace('-', "_"),
            };
            let parsed = kind.parse::<MarkKind>();
            let placement = curve_side(mark).or_else(|| match mark.attribute("type") {
                Some("upright") if parsed == Ok(MarkKind::Fermata) => Some(Placement::Above),
                Some("inverted") if parsed == Ok(MarkKind::Fermata) => Some(Placement::Below),
                _ => None,
            });
            let color = mark.attribute("color").map(str::to_owned);
            let glyph = match (parsed, mark.text().map(str::trim).unwrap_or("")) {
                (Ok(MarkKind::BreathMark), "tick") => Some("breathMarkTick"),
                (Ok(MarkKind::BreathMark), "upbow") => Some("breathMarkUpbow"),
                (Ok(MarkKind::BreathMark), "salzedo") => Some("breathMarkSalzedo"),
                (Ok(MarkKind::Caesura), "thick") => Some("caesuraThick"),
                (Ok(MarkKind::Caesura), "short") => Some("caesuraShort"),
                (Ok(MarkKind::Caesura), "curved") => Some("caesuraCurved"),
                (Ok(MarkKind::Caesura), "single") => Some("caesuraSingleStroke"),
                _ => None,
            };
            if placement.is_some() || color.is_some() || glyph.is_some() {
                let kind = xml::vocabulary(
                    mark,
                    "printed sign",
                    mark.tag_name().name(),
                    INVALID_APPEARANCE_PROPERTIES,
                    parsed,
                )?;
                let mut style = mark_style(of(), kind, placement, color);
                style.smufl = glyph.map(str::to_owned);
                if let Some(copy) = styles.iter_mut().find(|earlier| {
                    earlier.mark == style.mark
                        && earlier.placement == style.placement
                        && earlier.color == style.color
                        && earlier.smufl.as_ref().is_some_and(|glyph| {
                            glyph.starts_with("artic")
                                && (glyph.ends_with("Above") || glyph.ends_with("Below"))
                        })
                }) {
                    // The conventional sign supplies the same glyph and print side.
                    *copy = style;
                } else if !styles.contains(&style) {
                    styles.push(style);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn mark_style(
    of: String,
    mark: MarkKind,
    placement: Option<Placement>,
    color: Option<String>,
) -> MarkStyle {
    MarkStyle {
        placement,
        color,
        ..MarkStyle::new(of, mark)
    }
}

pub(super) fn representative(heads: &[SourceHead<'_, '_>]) -> usize {
    mujson_core::representative_head(heads.iter().map(|head| head.pitch.map(|tone| tone.pitch)))
        .unwrap_or(0)
}

pub(super) fn item_appearance(
    heads: &mut [SourceHead<'_, '_>],
    part: &PartReader<'_, '_, '_>,
    r#type: &str,
    out: &mut Output,
) -> Result<()> {
    let index = representative(heads);
    let mut styles = Vec::new();
    for head in heads.iter() {
        mark_styles(
            head,
            true,
            || heads[index].name(&part.id, part.source_names),
            &mut styles,
        )?;
    }
    let fermatas = styles
        .iter()
        .filter(|row| row.mark == MarkKind::Fermata)
        .count();
    if fermatas == 1 {
        styles.retain(|row| {
            row.mark != MarkKind::Fermata
                || row.placement != Some(Placement::Above)
                || row.color.is_some()
                || row.smufl.is_some()
        });
    }
    if let Some(first) = styles.first() {
        heads[index].head.id = Some(first.of.clone());
        out.appearance
            .mark
            .get_or_insert_with(Vec::new)
            .extend(styles);
    }
    let stem = heads
        .iter()
        .filter_map(|head| child(head.xml, "stem"))
        .find(|stem| !xml::hidden(*stem) && !part.shared_stems.contains(&heads[index].serial()));
    if let Some(stem) = stem {
        let direction = stem.text().map(str::trim).and_then(|dir| dir.parse().ok());
        let direction = if matches!(r#type, "1" | "breve" | "long" | "maxima" | "measure") {
            None
        } else {
            direction
        };
        let direction = if NoteKind::of(&heads[index].head.note) == NoteKind::Rest {
            None
        } else if heads[index].name.grace && direction == Some(StemDirection::None) {
            out.notices.push(xml::notice(
                stem,
                MUSICXML_GRACE_STEM_LOSS,
                "Left out the separate stem setting for this grace note. Used its usual stem",
            ));
            None
        } else {
            direction
        };
        let color = stem.attribute("color").map(str::to_owned);
        if direction.is_some() || color.is_some() {
            let id = heads[index].name(&part.id, part.source_names);
            heads[index].head.id = Some(id.clone());
            push(
                &mut out.appearance.stem,
                StemStyle {
                    of: id.clone(),
                    direction,
                    color,
                    size: None,
                },
            );
        }
    }
    Ok(())
}

pub(super) fn explain_ties(root: Xml<'_, '_>, error: &mut crate::ImportError) {
    for row in &mut error.diagnostics {
        if row.pointer.starts_with("/music/spans/tie/")
            && matches!(
                row.code,
                mujson_core::codes::INVALID_TIE | mujson_core::codes::INVALID_PRINTED_TIE
            )
        {
            if row.code == mujson_core::codes::INVALID_TIE {
                row.code = UNSUPPORTED_MUSICXML_TIE_SEMANTICS;
            } else {
                row.code = INVALID_MUSICXML_TIE;
                if let Some(message) = row
                    .location
                    .and_then(|site| note_at(root, site))
                    .and_then(broken_tie)
                {
                    row.message = message;
                }
            }
            row.pointer.clear();
        }
    }
}

/// The note at a place of the source, or around it.
fn note_at<'a, 'i>(root: Xml<'a, 'i>, location: (usize, usize)) -> Option<Xml<'a, 'i>> {
    let elements: Vec<_> = root.descendants().filter(Xml::is_element).collect();
    let index = elements.partition_point(|row| xml::location(*row) < location);
    elements
        .get(index)?
        .ancestors()
        .find(|row| row.has_tag_name("note"))
}

/// Says with the pitches of the source why the tie that starts at a note does not reach its end.
fn broken_tie(note: Xml<'_, '_>) -> Option<String> {
    let spelled = |note: Xml<'_, '_>| {
        let pitch = child(note, "pitch")?;
        let alter = match value(pitch, "alter") {
            Some("1") => "#",
            Some("2") => "##",
            Some("-1") => "b",
            Some("-2") => "bb",
            _ => "",
        };
        Some((
            format!("{}{alter}", value(pitch, "step")?),
            value(pitch, "octave")?.to_owned(),
        ))
    };
    let (step, octave) = spelled(note)?;
    let measure = note.parent_element()?;
    let voice = value(note, "voice");
    let mut later = note
        .next_siblings()
        .skip(1)
        .chain(
            measure
                .next_siblings()
                .skip(1)
                .flat_map(|bar| bar.children()),
        )
        .filter(|row| row.has_tag_name("note") && value(*row, "voice") == voice)
        .skip_while(|row| child(*row, "chord").is_some());
    let next = later.next()?;
    let mut heads = vec![next];
    heads.extend(later.take_while(|row| child(*row, "chord").is_some()));
    let pitches: Vec<_> = heads.into_iter().filter_map(spelled).collect();
    let same = pitches.contains(&(step.clone(), octave.clone()));
    let far = pitches
        .iter()
        .any(|(other, height)| *other == step && *height != octave);
    let reason = if pitches.is_empty() {
        "its voice goes on with a rest".to_owned()
    } else if same {
        "the next one in its voice does not begin where this note ends".to_owned()
    } else if far {
        "its voice continues with the same letter in another octave. Check the octaves \
         and any octave lines between the notes"
            .to_owned()
    } else {
        let list: Vec<_> = pitches
            .iter()
            .map(|(step, octave)| format!("{step}{octave}"))
            .collect();
        format!("its voice goes on with {}", list.join(" "))
    };
    Some(format!(
        "The tie from {step}{octave} does not reach another {step}{octave}: {reason}. A \
         tie joins a note to the next one of its pitch"
    ))
}
