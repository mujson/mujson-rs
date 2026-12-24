use super::*;
use mujson_core::codes::*;
use mujson_core::{Emphasis, PrintedText};
use mujson_core::{NoteKind, Pitch};
use rhythm::SourceHead;

mod slurs;

pub(super) fn notations<'a, 'i>(note: Xml<'a, 'i>) -> impl Iterator<Item = Xml<'a, 'i>> {
    children(note, "notations").flat_map(elements)
}

pub(super) fn printed(node: Xml<'_, '_>, raw: &str) -> String {
    let mut result = PrintedText::default();
    presentation::append(&mut result, raw.trim(), text_emphasis(node));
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
    out: &mut Output,
) -> Result<SourceHead<'a, 'i>> {
    let pitch = child(node, "pitch");
    let rest = child(node, "rest");
    let unpitched = child(node, "unpitched");
    let (note, pitch) = match (pitch, rest, unpitched) {
        (Some(pitch), None, None) => {
            let (note, pitch) = context::concert_pitch(pitch, transpose)?;
            (note, Some(pitch))
        }
        (None, Some(_), None) => ("rest".into(), None),
        (None, None, Some(unpitched)) => {
            let drum = value(node, "instrument");
            return Err(at(
                unpitched,
                UNSUPPORTED_UNPITCHED_TARGET,
                format!("Unpitched instrument {drum:?} needs a supported declaration"),
            ));
        }
        _ => {
            return Err(at(
                node,
                INVALID_MUSICXML_NOTE,
                "Expected one pitch, rest or unpitched element",
            ));
        }
    };
    let mut marks = Vec::new();
    let mut fingerings: Vec<(String, Xml<'a, 'i>)> = Vec::new();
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
                                    !matches!(
                                        attr.name(),
                                        "placement" | "alternate" | "substitution" | "print-object"
                                    )
                                })
                            {
                                return Err(at(
                                    mark,
                                    UNSUPPORTED_MUSICXML_FINGERING,
                                    "Nested or styled fingering is outside the finite digit profile",
                                ));
                            }
                            if let Some(raw) = mark.text() {
                                let raw = raw.trim();
                                let entries = raw.split_whitespace().collect::<Vec<_>>();
                                if entries.is_empty()
                                    || !entries.iter().all(|token| {
                                        token.split('-').all(|digit| {
                                            matches!(digit, "0" | "1" | "2" | "3" | "4" | "5")
                                        })
                                    })
                                {
                                    continue;
                                }
                                if raw.contains(['\n', '\r']) && entries.len() > 1 {
                                    fingering_stack = Some(mark);
                                }
                                for (index, token) in entries.into_iter().enumerate() {
                                    let substitution =
                                        index == 0 && mark.attribute("substitution") == Some("yes");
                                    if let Some((previous, before)) =
                                        fingerings.last_mut().filter(|_| substitution)
                                    {
                                        if before.attribute("placement")
                                            != mark.attribute("placement")
                                        {
                                            out.notices.push(xml::notice(mark, MUSICXML_FINGERING_STYLE_LOSS, "A finger change shares its first figure's placement"));
                                        }
                                        previous.push('-');
                                        previous.push_str(token);
                                    } else {
                                        if substitution && !token.contains('-') {
                                            out.notices.push(xml::notice(mark, MUSICXML_FINGERING_SUBSTITUTION_LOSS, "A substitution without its starting digit keeps its printed figure"));
                                        }
                                        fingerings.push((token.to_owned(), mark));
                                    }
                                }
                            }
                        }
                        "string" => {
                            let number = mark
                                .text()
                                .unwrap_or("")
                                .trim()
                                .parse::<u32>()
                                .ok()
                                .filter(|n| *n > 0)
                                .ok_or_else(|| {
                                    at(mark, INVALID_STRING_NUMBER, "Invalid string number")
                                })?;
                            marks.push(Mark::Detail(Box::new(MarkDetail::String(StringNumber {
                                number,
                            }))));
                        }
                        "hammer-on" | "pull-off" => {}
                        _ => {
                            return Err(at(
                                mark,
                                UNSUPPORTED_MUSICXML_TECHNICAL,
                                "Unsupported playing technique",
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
                matches!(
                    attr.name(),
                    "type"
                        | "smufl"
                        | "placement"
                        | "default-x"
                        | "default-y"
                        | "relative-x"
                        | "relative-y"
                )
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
                "Merged the equivalent SMuFL and named articulation on the same head",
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
            "Merged an identical mark on the same head",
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
                    "Unsupported ornament",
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
                        "Ornament has two accidentals for the same auxiliary",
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
                        .map(|raw| xml::vocabulary(row, raw, INVALID_MARK))
                        .transpose()?,
                    departure: row
                        .attribute("departure")
                        .map(|raw| xml::vocabulary(row, raw, INVALID_MARK))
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
                "Unsupported fermata shape",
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
            "Fermata type requires upright or inverted",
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
                        "One note has different fermata shapes",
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
                        "Unsupported articulation",
                    ));
                }
            };
            if let Some(first) = articulations.insert(kind, mark) {
                if xml::same_element(first, mark) {
                    out.notices.push(xml::notice(
                        mark,
                        DUPLICATE_MUSICXML_MARK,
                        "An identical articulation on the same head was merged",
                    ));
                    continue;
                }
                return Err(at(
                    mark,
                    INVALID_SCORE_ARTICULATION,
                    "Duplicate kind on one source head",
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
    pitch: Option<Pitch>,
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
    fn key(&self) -> (Kind, &str, Option<i32>) {
        let pitch = if self.kind == Kind::Tie {
            self.pitch.map(Pitch::midi)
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
    tie_hosts: BTreeMap<(Position, Option<i32>), Vec<TieHost<'a, 'i>>>,
    hidden_tie_stops: BTreeMap<(Position, Option<i32>, u16), Vec<Xml<'a, 'i>>>,
    counts: BTreeMap<Kind, usize>,
    arpeggios: BTreeMap<(Position, bool, &'a str), Vec<ArpeggioHead<'a>>>,
}

pub(super) struct GraceRepitch {
    pub serial: usize,
    pub position: Position,
    pub old: Pitch,
    pub new: Pitch,
}

struct TieHost<'a, 'i> {
    node: Xml<'a, 'i>,
    name: names::HeadName<'a>,
    scope: (&'a str, u16),
    pitch: Option<Pitch>,
    cue: bool,
}

struct ArpeggioHead<'a> {
    serial: usize,
    source: usize,
    name: names::HeadName<'a>,
    staff: u16,
    staff_local: bool,
    unbroken: bool,
    pitch: Option<Pitch>,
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
            .entry((position, Some(pitch.midi()), staff))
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
            .map(|row| (row.position, Some(row.old.midi())))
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
                    .entry((change.position, Some(change.new.midi())))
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
                .entry((position, head.pitch.map(Pitch::midi)))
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
                        format!("Invalid {tag} type"),
                    ));
                }
            };
            for &start in types {
                if let Some(first) = claims.insert((kind, number, start), row) {
                    if kind == Kind::Slur && !start && !slurs::same_stop(first, row) {
                        return Err(at(
                            row,
                            INVALID_MUSICXML_SLUR,
                            "Two slur stops with one number differ, and cannot be assigned to one start",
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
            if kind == Kind::Slur && NoteKind::of(&head.head.note) == NoteKind::Rest {
                return Err(at(
                    node,
                    INVALID_MUSICXML_SLUR,
                    "A slur endpoint requires a pitched head",
                ));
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
        let mut opens = BTreeMap::<(Kind, &str, Option<i32>), Vec<&Endpoint<'_, '_>>>::new();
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
                    format!("Omitted unmatched {} stop", stop.kind.label()),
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
            .map(|(row, _)| (tie_site(row), row.scope.1, row.pitch.map(Pitch::midi)))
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
                        row.pitch.map(Pitch::midi),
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
                    "A sound or print-only cue tie needs a matching endpoint of its own kind",
                ));
            }
            let stop = recover_tie_stop(row, &self.tie_hosts, out)?;
            emit_pair(row, &stop, part, source_names, names, out, row.sequence)?;
            let hidden = self.hidden_tie_stops.get(&(
                stop.position,
                stop.pitch.map(Pitch::midi),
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
                    "Retained the sound tie at the removed endpoint's cut",
                ));
            } else {
                out.notices.push(
                    mujson_core::Diagnostic::new(
                        INFERRED_CROSS_VOICE_TIE,
                        mujson_core::Severity::Info,
                        row.name.resolve(part, source_names),
                        "The tie ends at the next note of its pitch in another voice",
                    )
                    .with_origin(mujson_core::DiagnosticOrigin::MusicXml),
                );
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
            emit_pair(start, stop, part, source_names, names, out, sequence)?;
        }
        for (start, stop) in alternate_stops {
            emit_pair(start, stop, part, source_names, names, out, start.sequence)?;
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
                format!("Omitted unmatched {} start", row.kind.label()),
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
                        "Non-arpeggiate requires exactly one bottom and one top",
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
                    let rank = |staff, pitch: Option<Pitch>| {
                        (std::cmp::Reverse(staff), pitch.map(Pitch::diatonic))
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
                        out.notices.push(
                            mujson_core::Diagnostic::new(
                                ARPEGGIO_ENCLOSED_HEADS_INCLUDED,
                                mujson_core::Severity::Info,
                                format!("{part}-arpeggio{}", arpeggio_ordinals[&site]),
                                format!(
                                    "The written range includes untagged heads {}",
                                    enclosed.join(", ")
                                ),
                            )
                            .with_origin(mujson_core::DiagnosticOrigin::MusicXml),
                        );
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
                "Several voices can supply this tie start",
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
    hosts: &BTreeMap<(Position, Option<i32>), Vec<TieHost<'a, 'i>>>,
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
    let pitch = front.pitch.map(Pitch::midi);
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
        return Err(at(
            front.sound.unwrap_or(front.node),
            INVALID_MUSICXML_TIE,
            "A tie start has no unique connectable endpoint",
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
        "The tie connects only on the route visits where the same pitch continues",
    ));
}

fn tremolo_count(row: Xml<'_, '_>) -> Result<u8> {
    row.text()
        .unwrap_or("")
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=8).contains(n))
        .ok_or_else(|| at(row, INVALID_TREMOLO, "A tremolo needs 1–8 slashes"))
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
    mut pairs: Vec<(&Endpoint<'_, '_>, &Endpoint<'_, '_>)>,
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
    let mut duplicates = BTreeMap::<_, Vec<usize>>::new();
    let mut kept = Vec::<(&Endpoint<'_, '_>, &Endpoint<'_, '_>)>::new();
    for (start, stop) in pairs {
        let lane = duplicates.entry((start.serial, stop.serial)).or_default();
        let compare = |a: &Endpoint<'_, '_>, b: &Endpoint<'_, '_>| {
            // Copies with source IDs are merged with the other spans.
            a.node.attribute("id").is_none()
                && b.node.attribute("id").is_none()
                && ["line-type", "color", "dash-length", "space-length"]
                    .iter()
                    .all(|attribute| a.node.attribute(*attribute) == b.node.attribute(*attribute))
        };
        // A slur without a side is another one than a slur with a side: often a
        // chord has one above, which is written, and one below, which is not.
        if lane.iter().any(|&index| {
            let (left, right) = kept[index];
            compare(left, start)
                && compare(right, stop)
                && slur_side(left, right) == slur_side(start, stop)
        }) {
            out.notices.push(xml::notice(
                start.node,
                SOURCE_REPAIRED,
                "Identical slurs on the same pair of heads were merged",
            ));
        } else {
            lane.push(kept.len());
            kept.push((start, stop));
        }
    }
    kept.sort_by_cached_key(order);
    for (index, (start, stop)) in kept.into_iter().enumerate() {
        emit_pair(start, stop, part, source_names, names, out, index + 1)?;
    }
    Ok(())
}

fn emit_pair(
    start: &Endpoint<'_, '_>,
    stop: &Endpoint<'_, '_>,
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
                    "Measured tremolo strokes follow the stems; the explicit placement is omitted",
                ));
            }
        }
        None
    } else if start.kind == Kind::Slur {
        slur_side(start, stop)
    } else {
        curve_side(start.node)
    };
    let color = start.node.attribute("color").map(str::to_owned);
    let line_type = start
        .node
        .attribute("line-type")
        .filter(|line| *line != "solid" || start.kind == Kind::Slide)
        .map(|line| {
            line.parse().map_err(|()| {
                at(
                    start.node,
                    INVALID_APPEARANCE_PROPERTIES,
                    "Value is outside the permitted vocabulary",
                )
            })
        })
        .transpose()?;
    let style = placement.is_some() || color.is_some() || line_type.is_some();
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
    let inscription = start
        .node
        .text()
        .map(|raw| printed(start.node, raw))
        .filter(|text| !text.is_empty());
    match start.kind {
        Kind::Tie => {
            if let Some(sound) = start.sound.or(stop.sound) {
                if start.node.has_tag_name("tie") && stop.node.has_tag_name("tie") {
                    return Err(at(
                        sound,
                        UNSUPPORTED_MUSICXML_TIE_SEMANTICS,
                        "A sound tie has no matching printed tied pair; fix the source before import",
                    ));
                }
            } else if !(start.cue && stop.cue) {
                if start.name.grace || stop.name.grace {
                    return Err(at(
                        start.node,
                        UNSUPPORTED_MUSICXML_TIE_SEMANTICS,
                        "Printed tied endpoints require a lawful sound connection with matching sound markers, or two silent cues",
                    ));
                }
                let mut notice = xml::notice(
                    start.node,
                    MUSICXML_TIED_WITHOUT_TIE,
                    "Printed tied endpoints have no sound tie markers",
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
                crate::notices::TieOrigin {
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
                text: inscription.filter(|s| s != "H"),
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
                text: inscription.filter(|s| s != "P"),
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
        push(
            &mut out.appearance.span,
            span_style(of, placement, color, line_type),
        );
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
                "Retained the printed {} at the same written cut",
                start.kind.label()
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

#[derive(Default)]
pub(super) struct Lyrics<'a, 'i> {
    lines: BTreeMap<&'a str, Vec<LyricClaim<'a, 'i>>>,
    lost: BTreeMap<&'a str, Vec<(Position, &'a str, Xml<'a, 'i>)>>,
}

fn verse<'a>(row: Xml<'a, '_>) -> &'a str {
    row.attribute("number")
        .or_else(|| row.attribute("name"))
        .unwrap_or("1")
}

fn lyric_language<'a>(
    lyric: Xml<'a, '_>,
    first_text: Option<Xml<'a, '_>>,
) -> Result<Option<String>> {
    let lang = ("http://www.w3.org/XML/1998/namespace", "lang");
    let explicit = first_text
        .and_then(|text| text.attribute(lang))
        .or_else(|| lyric.attribute(lang));
    if let Some(tag) = explicit {
        return Ok(Some(tag.to_owned()));
    }
    let defaults = child(lyric.document().root_element(), "defaults");
    let mut best = None::<(usize, &'a str)>;
    let mut conflict = false;
    for row in defaults
        .into_iter()
        .flat_map(|node| children(node, "lyric-language"))
    {
        let number = row.attribute("number");
        let name = row.attribute("name");
        if number.is_some_and(|number| number != lyric.attribute("number").unwrap_or("1"))
            || name.is_some() && name != lyric.attribute("name")
        {
            continue;
        }
        let tag = row.attribute(lang).ok_or_else(|| {
            at(
                row,
                INVALID_MUSICXML_LYRIC_LANGUAGE,
                "lyric-language needs xml:lang",
            )
        })?;
        let specificity = usize::from(number.is_some()) + usize::from(name.is_some());
        match best {
            Some((prior, _)) if specificity < prior => {}
            Some((prior, old)) if specificity == prior => {
                conflict |= !tag.eq_ignore_ascii_case(old)
            }
            _ => {
                best = Some((specificity, tag));
                conflict = false;
            }
        }
    }
    if conflict {
        return Err(at(
            lyric,
            INVALID_MUSICXML_LYRIC_LANGUAGE,
            "Conflicting lyric-language defaults match this line",
        ));
    }
    Ok(best.map(|(_, tag)| tag.to_owned()))
}

struct LyricClaim<'a, 'i> {
    node: Xml<'a, 'i>,
    at: Position,
    voice: &'a str,
    staff: u16,
    language: Option<String>,
    syllable: Syllable,
    /// Whether every head of its item is a silent cue head.
    silent: bool,
    starts_word: bool,
    ends_word: bool,
    times: Option<Vec<u32>>,
    style: Option<LyricStyle>,
}

impl<'a, 'i> Lyrics<'a, 'i> {
    pub(super) fn mark_loss(&mut self, row: Xml<'a, 'i>, at: Position, voice: &'a str) {
        if !xml::hidden(row)
            && children(row, "text").any(|text| {
                !xml::hidden(text)
                    && text
                        .text()
                        .is_some_and(|ink| !mujson_core::blank_printed_text(ink))
            })
        {
            self.lost
                .entry(verse(row))
                .or_default()
                .push((at, voice, row));
        }
    }

    pub(super) fn observe(
        &mut self,
        head: &SourceHead<'a, 'i>,
        at_pos: Position,
        voice: &'a str,
        silent: bool,
        out: &mut Output,
        target: impl Fn() -> String,
    ) -> Result<bool> {
        let mut used = false;
        let mut seen = Vec::new();
        for row in children(head.xml, "lyric") {
            if seen.iter().any(|&old| xml::same_element(old, row)) {
                out.notices.push(xml::notice(
                    row,
                    DUPLICATE_MUSICXML_LYRIC,
                    "Identical duplicate syllable on this head was merged",
                ));
                continue;
            }
            seen.push(row);
            if !xml::printed_lyric(head.xml, row) {
                out.notices.push(xml::notice(
                    row,
                    UNPRINTED_LYRIC_DROPPED,
                    "Omitted an unprinted lyric",
                ));
                continue;
            }
            let is_arc = |text| matches!(text, "\u{203f}" | "\u{e550}" | "\u{e551}" | "\u{e552}");
            let unsupported_elision = elements(row).any(|piece| {
                let raw = piece
                    .text()
                    .unwrap_or("")
                    .trim_matches(|ch: char| ch.is_ascii_whitespace());
                if piece.has_tag_name("elision") {
                    piece.attribute("smufl").map_or_else(
                        || !raw.trim().is_empty() && !is_arc(raw),
                        |glyph| !glyph.starts_with("lyricsElision"),
                    )
                } else {
                    piece.has_tag_name("text")
                        && !is_arc(raw)
                        && raw.chars().any(|ch| matches!(ch, '\u{e550}' | '\u{e552}'))
                }
            });
            if unsupported_elision {
                self.mark_loss(row, at_pos, voice);
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_LYRIC_ELISION_LOSS,
                    "Omitted a lyric with an unsupported elision",
                ));
                continue;
            }
            let mut runs: Vec<_> = elements(row)
                .filter_map(|piece| match piece.tag_name().name() {
                    "text" if xml::hidden(piece) => {
                        out.notices.push(xml::notice(
                            piece,
                            UNPRINTED_LYRIC_DROPPED,
                            "Omitted an unprinted lyric fragment",
                        ));
                        None
                    }
                    "text" => piece.text().map(|text| (piece, text)),
                    "elision" => Some((piece, "")),
                    _ => None,
                })
                .collect();
            let mut underscore = None;
            for (piece, raw) in runs.iter_mut().rev() {
                if piece.has_tag_name("elision") {
                    break;
                }
                let prefix = raw.trim_end_matches(|character: char| {
                    character == '_' || character.is_whitespace()
                });
                if raw[prefix.len()..].contains('_') {
                    underscore.get_or_insert(*piece);
                }
                if underscore.is_some() {
                    *raw = prefix;
                }
                if !prefix.is_empty() {
                    break;
                }
            }
            if let Some(piece) = underscore {
                out.notices.push(xml::notice(
                    piece,
                    MUSICXML_LYRIC_UNDERSCORE_EXTENDER,
                    "Read trailing underscores as a lyric extender",
                ));
            }
            let mut first_run: Option<Xml<'_, '_>> = None;
            let mut text = PrintedText::default();
            for (piece, raw) in runs {
                if piece.has_tag_name("elision") {
                    if piece.text().is_none_or(|raw| raw.trim().is_empty())
                        && !piece.has_attribute("smufl")
                    {
                        text.push_text(" ", Emphasis::Plain);
                    } else {
                        text.push_glyph(
                            mujson_core::printed_glyph("lyricsElision").expect("lyric glyph"),
                        );
                    }
                } else if !mujson_core::blank_printed_text(raw) {
                    // A standalone undertie is a separator, including when
                    // MusicXML writes it as a styled text run.
                    if !is_arc(raw.trim()) {
                        if let Some(first) = first_run {
                            if [
                                "font-family",
                                "font-size",
                                "font-style",
                                "font-weight",
                                "color",
                            ]
                            .iter()
                            .any(|&attr| first.attribute(attr) != piece.attribute(attr))
                            {
                                out.notices.push(xml::notice(
                                    piece,
                                    MUSICXML_PRINTED_RUN_STYLE_LOSS,
                                    "Lyric fragments share one syllable style",
                                ));
                            }
                        } else {
                            first_run = Some(piece);
                        }
                    }
                    let raw = if is_arc(raw.trim()) { raw.trim() } else { raw };
                    presentation::append(&mut text, raw, Emphasis::Plain);
                } else if raw.chars().all(char::is_whitespace) {
                    text.push_text(raw, Emphasis::Plain);
                }
            }
            let text = text.tidy().to_string();
            if text.is_empty() {
                continue;
            }
            if NoteKind::of(&head.head.note) == NoteKind::Rest {
                self.mark_loss(row, at_pos, voice);
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_REST_LYRIC_LOSS,
                    "Omitted the unsupported lyric",
                ));
                continue;
            }
            let number = verse(row);
            let first_text = child(row, "text");
            let language = lyric_language(row, first_text)?;
            let extender = (underscore.is_some()
                || child(row, "extend")
                    .is_some_and(|node| node.attribute("type").is_none_or(|kind| kind == "start")))
            .then_some(true);
            let times = row
                .attribute("time-only")
                .map(|raw| routes::passes(row, raw))
                .transpose()?;
            let font_node = first_text
                .filter(|text| {
                    text.attributes().any(|attr| {
                        matches!(attr.name(), "font-style" | "font-weight" | "font-size")
                    })
                })
                .unwrap_or(row);
            let font = presentation::font(font_node, true)?;
            let placement = row
                .attribute("placement")
                .map(|side| xml::vocabulary(row, side, INVALID_APPEARANCE_PROPERTIES))
                .transpose()?;
            let alignment = row
                .attribute("halign")
                .or_else(|| row.attribute("justify"))
                .or_else(|| first_text.and_then(|text| text.attribute("halign")))
                .map(str::to_owned);
            let color = row
                .attribute("color")
                .or_else(|| first_text.and_then(|text| text.attribute("color")))
                .map(str::to_owned);
            let id = target();
            let style =
                (font.is_some() || placement.is_some() || color.is_some() || alignment.is_some())
                    .then(|| LyricStyle {
                        of: id.clone(),
                        line: 0,
                        bracketed: None,
                        enclosure: None,
                        alignment,
                        placement,
                        color,
                        size: None,
                        font,
                    });
            let syllable = Syllable {
                note_id: id,
                extender,
                text,
            };
            let (starts_word, ends_word) = match value(row, "syllabic").unwrap_or("single") {
                "single" => (true, true),
                "begin" => (true, false),
                "middle" => (false, false),
                "end" => (false, true),
                _ => return Err(at(row, INVALID_MUSICXML_LYRIC, "Invalid syllabic value")),
            };
            self.lines.entry(number).or_default().push(LyricClaim {
                node: row,
                syllable,
                at: at_pos,
                voice,
                staff: head.staff,
                language,
                silent,
                starts_word,
                ends_word,
                times,
                style,
            });
            used = true;
        }
        Ok(used)
    }

    pub(super) fn finish(
        mut self,
        part: &str,
        homes: &BTreeMap<&str, (String, u16)>,
        out: &mut Output,
    ) -> Result<()> {
        let mut rows = Vec::new();
        let mut lines: Vec<_> = self.lines.into_iter().collect();
        lines.sort_by_key(|(_, claims)| claims.iter().map(|row| row.node.range().start).min());
        let number = |label: &str| label.parse::<u32>().ok().filter(|n| *n != 0);
        let mut numeric: Vec<_> = lines
            .iter_mut()
            .filter_map(|(label, claims)| number(label).map(|rank| (rank, std::mem::take(claims))))
            .collect();
        numeric.sort_by_key(|(rank, _)| *rank);
        // Named verses keep the slots in which the source first prints them.
        let mut numeric = numeric.into_iter();
        let mut parallel = Vec::new();
        let mut primary = Vec::new();
        let mut rounds = BTreeMap::<Option<String>, u32>::new();
        for (label, claims) in lines {
            let (label, claims) = if number(label).is_some() {
                let (_, claims) = numeric.next().expect("numbered verse slot");
                (verse(claims[0].node), claims)
            } else {
                (label, claims)
            };
            let language = claims
                .iter()
                .find_map(|claim| claim.language.as_ref())
                .cloned();
            let round = rounds
                .entry(language.as_ref().map(|lang| lang.to_ascii_lowercase()))
                .or_default();
            *round += 1;
            let mut locations = BTreeMap::<_, BTreeSet<_>>::new();
            let mut cuts = BTreeMap::new();
            let mut shared = None;
            for claim in &claims {
                locations.entry(claim.voice).or_default().insert((
                    claim.staff,
                    claim.node.attribute("placement") == Some("above"),
                ));
                // Words under a cue note are not sung beside those of a voice.
                if !claim.silent
                    && cuts
                        .insert(claim.at, claim.voice)
                        .is_some_and(|earlier| earlier != claim.voice)
                {
                    shared.get_or_insert(claim.node);
                }
            }
            let distinct = locations.values().all(|places| places.len() == 1)
                && locations.values().flatten().collect::<BTreeSet<_>>().len() == locations.len();
            if let Some(source) = shared.filter(|_| distinct) {
                out.notices.push(xml::notice(source, MUSICXML_PARALLEL_LYRIC_LINES,
                    "A shared lyric number on simultaneous voices with distinct print positions was split into parallel lines"));
                let mut by_voice = BTreeMap::<_, Vec<_>>::new();
                for claim in claims {
                    by_voice.entry(claim.voice).or_default().push(claim);
                }
                let mut lines: Vec<_> = by_voice.into_values().collect();
                lines.sort_by_key(|claims| homes.get(claims[0].voice).map(|(name, _)| name));
                let mut lines = lines.into_iter();
                primary.push((
                    label,
                    language.clone(),
                    lines.next().expect("parallel voices"),
                    None,
                ));
                parallel
                    .extend(lines.map(|claims| (label, language.clone(), claims, Some(*round))));
            } else {
                primary.push((label, language, claims, None));
            }
        }
        for (label, language, mut claims, parallel_round) in primary.into_iter().chain(parallel) {
            // Of two notes at one moment, one may end the word before the other's.
            claims.sort_by_key(|row| (row.at, row.starts_word, row.silent));
            claims.dedup_by(|a, b| {
                a.at == b.at
                    && a.syllable == b.syllable
                    && a.starts_word == b.starts_word
                    && a.ends_word == b.ends_word
                    && a.language == b.language
                    && a.times == b.times
                    && a.style == b.style
            });
            let mut slots = BTreeSet::new();
            for claim in &claims {
                if !slots.insert((claim.at, claim.voice)) {
                    return Err(at(
                        claim.node,
                        LYRIC_SLOT_CONFLICT,
                        "One lyric line can have only one written syllable at each onset in a voice",
                    ));
                }
            }
            let times = claims.first().and_then(|row| row.times.clone());
            let mut words = Vec::new();
            let mut pending = Vec::new();
            let voice = claims
                .first()
                .map(|row| row.voice)
                .filter(|&voice| claims.iter().all(|row| row.voice == voice));
            let losses = self.lost.entry(label).or_default();
            losses.sort_by_key(|(cut, _, row)| (*cut, row.range().start));
            let mut lost = losses
                .iter()
                .filter(|(_, lane, _)| voice.is_none_or(|voice| voice == *lane))
                .peekable();
            let mut broken = false;
            let mut after_cue = false;
            let mut last = None;
            let line = u32::try_from(rows.len() + 1).expect("bounded lyric count");
            let path = format!("/lyrics/{}/{}", super::source::escape(part), rows.len());
            if let Some(first) = claims.first() {
                out.origins.record(path.clone(), None, first.node);
            }
            for claim in claims {
                last = Some(claim.node);
                if claim.times != times {
                    return Err(at(
                        claim.node,
                        UNSUPPORTED_MUSICXML_LYRIC,
                        "One lyric line requires the same time-only pass set",
                    ));
                }
                while lost.peek().is_some_and(|(cut, _, row)| {
                    (*cut, row.range().start) < (claim.at, claim.node.range().start)
                }) {
                    let (_, _, row) = lost.next().expect("next loss");
                    apply_lyric_loss(*row, &mut broken, &mut pending, &mut words);
                }
                if !broken && claim.starts_word != pending.is_empty() {
                    if !(claim.silent || after_cue) {
                        return Err(at(
                            claim.node,
                            INVALID_MUSICXML_LYRIC,
                            "Syllabic sequence cannot form complete words",
                        ));
                    }
                    divided(claim.node, out);
                }
                after_cue = claim.silent;
                if claim.starts_word && !pending.is_empty() {
                    words.push(LyricWord(std::mem::take(&mut pending)));
                }
                if claim.starts_word || claim.ends_word {
                    broken = false;
                }
                out.origins.record(
                    format!("{path}/words/{}/{}", words.len(), pending.len()),
                    None,
                    claim.node,
                );
                pending.push(claim.syllable);
                if claim.ends_word {
                    words.push(LyricWord(std::mem::take(&mut pending)));
                }
                if let Some(mut style) = claim.style {
                    style.line = line;
                    out.origins.push(
                        &mut out.appearance.lyric,
                        "/appearance/lyric",
                        style,
                        |_| None,
                        claim.node,
                    );
                }
            }
            for (_, _, row) in lost {
                apply_lyric_loss(*row, &mut broken, &mut pending, &mut words);
            }
            if !pending.is_empty() {
                let last = last.expect("open word contains a syllable");
                if !after_cue {
                    return Err(at(last, INVALID_MUSICXML_LYRIC, "Unclosed lyric word"));
                }
                divided(last, out);
                words.push(LyricWord(pending));
            }
            if !words.is_empty() {
                rows.push(LyricLine {
                    language,
                    times: times.or_else(|| parallel_round.map(|round| vec![round])),
                    of: None,
                    words,
                });
            }
        }
        if !rows.is_empty() {
            out.lyrics.push((part.into(), rows));
        }
        Ok(())
    }
}

/// Report a word that a syllable under a cue note leaves without its beginning
/// or end: its syllables are kept, as words of their own.
fn divided(node: Xml<'_, '_>, out: &mut Output) {
    out.notices.push(xml::notice(
        node,
        MUSICXML_CUE_LYRIC_DIVIDED,
        "The syllables at a cue note form no complete word and were kept as separate words",
    ));
}

fn apply_lyric_loss(
    row: Xml<'_, '_>,
    broken: &mut bool,
    pending: &mut Vec<Syllable>,
    words: &mut Vec<LyricWord>,
) {
    match xml::value(row, "syllabic") {
        Some("begin" | "middle") => *broken = true,
        Some("end") => {
            *broken = false;
            if !pending.is_empty() {
                words.push(LyricWord(std::mem::take(pending)));
            }
        }
        _ => {}
    }
}

pub(super) fn observe_grace_stem(node: Xml<'_, '_>, out: &mut Output) {
    if let Some(stem) = child(node, "stem").filter(|stem| {
        xml::hidden(*stem) || matches!(stem.text().map(str::trim), Some("none" | "double"))
    }) {
        out.notices.push(xml::notice(
            stem,
            MUSICXML_GRACE_STEM_LOSS,
            "The grace uses its default stem",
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
            let pitch = |index: usize| heads[index].pitch.map(Pitch::midi);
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
                    "The figures remain on their source head because the stack has no unique distribution",
                ));
            }
            for (index, &source) in head.fingering_sources.iter().enumerate() {
                if let Some(side) = source.attribute("placement") {
                    let side = xml::vocabulary(source, side, INVALID_APPEARANCE_PROPERTIES)?;
                    self.names.insert(head.serial());
                    push(
                        &mut out.appearance.fingering,
                        FingeringStyle {
                            of: head.name(&self.id, self.source_names),
                            entry: (index + 1) as u32,
                            bracketed: None,
                            enclosure: None,
                            placement: Some(side),
                            color: None,
                            size: None,
                            font: None,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn note_appearance(
        &mut self,
        head: &SourceHead<'_, '_>,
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
                    "The rest uses its standard glyph",
                ));
            }
            match (value(rest, "display-step"), value(rest, "display-octave")) {
                (Some(step), Some(octave))
                    if matches!(step, "A" | "B" | "C" | "D" | "E" | "F" | "G")
                        && octave.parse::<u8>().is_ok_and(|octave| octave <= 9) =>
                {
                    self.names.insert(head.serial());
                    push(
                        &mut out.appearance.position,
                        PositionStyle {
                            of: head.name(&self.id, self.source_names),
                            pitch: format!("{step}{octave}"),
                        },
                    );
                }
                (None, None) => {}
                _ => {
                    return Err(at(
                        rest,
                        INVALID_MUSICXML_APPEARANCE,
                        "Rest display requires a step A..G and octave pair",
                    ));
                }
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
                            .map(|side| xml::vocabulary(dot, side, INVALID_APPEARANCE_PROPERTIES))
                            .transpose()?,
                        color: ink,
                        size: None,
                    },
                );
            }
        }
        if NoteKind::of(note) != NoteKind::Rest {
            if let Some(notehead) = child(node, "notehead") {
                let shape = notehead
                    .text()
                    .map(str::trim)
                    .filter(|shape| !matches!(*shape, "normal" | "other"))
                    .map(|shape| {
                        shape.replace([' ', '-'], "_").parse().map_err(|()| {
                            at(
                                notehead,
                                INVALID_APPEARANCE_PROPERTIES,
                                "Value is outside the permitted vocabulary",
                            )
                        })
                    })
                    .transpose()?;
                let filled = notehead.attribute("filled").map(|value| value == "yes");
                let color = notehead.attribute("color").map(str::to_owned);
                let bracketed =
                    (notehead.attribute("parentheses") == Some("yes")).then(|| "round".into());
                let smufl = notehead.attribute("smufl").map(str::to_owned);
                if shape.is_some()
                    || filled.is_some()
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
                            size: None,
                        },
                    );
                }
            }
        }
        let color = node.attribute("color").map(str::to_owned);
        let size = child(node, "type")
            .filter(|value| xml::printed_note_sign(node, *value))
            .and_then(|row| row.attribute("size"))
            .and_then(|size| match size {
                "full" | "cue" | "large" => size.parse().ok(),
                "grace-cue" => Some(NotationSize::GraceCue),
                _ => None,
            })
            .or_else(|| playable_cue.then_some(NotationSize::Cue));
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
            && (point.kind == MarkKind::Fermata || point.glyph.starts_with("artic"));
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
                "fingering" | "other-articulation" | "hammer-on" | "pull-off" | "tremolo"
                | "wavy-line" => continue,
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
                let kind = parsed.map_err(|()| {
                    at(
                        mark,
                        INVALID_APPEARANCE_PROPERTIES,
                        "Value is outside the permitted vocabulary",
                    )
                })?;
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
        of,
        mark,
        order: None,
        bracketed: None,
        enclosure: None,
        smufl: None,
        with_natural: None,
        placement,
        color,
        size: None,
        font: None,
    }
}

pub(super) fn representative(heads: &[SourceHead<'_, '_>]) -> usize {
    mujson_core::representative_head(heads.iter().map(|head| head.pitch)).unwrap_or(0)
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
                "The grace uses its default stem",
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
