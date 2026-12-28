use super::*;
use mujson_core::codes::*;

const REPEAT: &str = INVALID_MUSICXML_REPEAT;
const ENDING: &str = INVALID_MUSICXML_ENDING;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Navigation {
    Segno,
    Coda,
    DaCapo,
    DalSegno,
    Fine,
    ToCoda,
}

impl Navigation {
    const ATTRIBUTES: [(&'static str, Self); 6] = [
        ("segno", Self::Segno),
        ("coda", Self::Coda),
        ("dacapo", Self::DaCapo),
        ("dalsegno", Self::DalSegno),
        ("fine", Self::Fine),
        ("tocoda", Self::ToCoda),
    ];

    fn target(self) -> bool {
        matches!(self, Self::Segno | Self::Coda)
    }

    fn spelling(self) -> &'static str {
        Self::ATTRIBUTES
            .iter()
            .find(|(_, kind)| *kind == self)
            .expect("known rule")
            .0
    }
}

struct Control<'a, 'i> {
    pos: Position,
    node: Xml<'a, 'i>,
    ink: Option<Xml<'a, 'i>>,
    kind: Navigation,
    value: &'a str,
    inscription: Option<String>,
    passes: Option<Vec<u32>>,
    display_staff: Option<String>,
    ordinal: usize,
    source_id: Option<&'a str>,
}

impl<'a> Control<'a, '_> {
    fn key(&self) -> (Position, Navigation, &'a str, Option<Vec<u32>>) {
        (self.pos, self.kind, self.value, self.passes.clone())
    }

    fn print_priority(&self) -> (u16, u8) {
        let staff = value(self.node, "staff")
            .and_then(|raw| raw.parse().ok())
            .unwrap_or(1);
        let placement = match self.node.attribute("placement") {
            Some("above") => 0,
            Some("below") => 1,
            _ => 2,
        };
        (staff, placement)
    }

    fn name(&self, measures: &[Measure], names: &names::SourceNames<'_>) -> String {
        if let Some(id) = self.source_id {
            return id.into();
        }
        let measure = measures[self.pos.bar]
            .id
            .clone()
            .unwrap_or_else(|| measure_name(self.pos.bar, names));
        names.generated(format!(
            "route-{measure}-{}-{}",
            self.kind.spelling(),
            self.ordinal
        ))
    }

    fn style(&self, id: impl FnOnce() -> String) -> Result<Option<RouteSignStyle>> {
        let Some(ink) = self.ink else { return Ok(None) };
        let placement = notation::placement(ink).filter(|&side| side != Placement::Above);
        let alignment = ink
            .attribute("halign")
            .or_else(|| ink.attribute("justify"))
            .map(str::to_owned);
        let enclosure = ink
            .attribute("enclosure")
            .filter(|shape| *shape != "none")
            .map(str::to_owned);
        let color = ink.attribute("color").map(str::to_owned);
        let language = ink
            .attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
            .map(str::to_owned);
        let font = directions::inscription_font(&[ink])?;
        Ok((placement.is_some()
            || alignment.is_some()
            || enclosure.is_some()
            || color.is_some()
            || language.is_some()
            || font.is_some())
        .then(|| RouteSignStyle {
            of: id(),
            alignment,
            enclosure,
            language,
            placement,
            color,
            font,
            smufl: None,
            size: None,
        }))
    }
}

#[derive(Default)]
pub(super) struct Claims<'a, 'i> {
    repeats: Vec<(usize, Xml<'a, 'i>)>,
    endings: Vec<(usize, Xml<'a, 'i>)>,
    controls: Vec<Control<'a, 'i>>,
}

impl<'a, 'i> Claims<'a, 'i> {
    pub(super) fn has_control_at_boundary(&self, left: usize, length: Rational) -> bool {
        let meets = |index, node: Xml<'_, '_>| {
            let right = node
                .parent_element()
                .and_then(|barline| barline.attribute("location"))
                != Some("left");
            index + usize::from(right) == left + 1
        };
        self.repeats
            .iter()
            .chain(&self.endings)
            .any(|&(index, node)| meets(index, node))
            || self.controls.iter().any(|control| {
                control.pos
                    == (Position {
                        bar: left,
                        at: length,
                    })
                    || control.pos
                        == (Position {
                            bar: left + 1,
                            at: Rational::ZERO,
                        })
            })
    }

    pub(super) fn direction(
        &mut self,
        node: Xml<'a, 'i>,
        pos: Position,
        words: &[Xml<'a, 'i>],
        others: &[Xml<'a, 'i>],
        display_staff: Option<String>,
        source_id: Option<&'a str>,
    ) -> Result<bool> {
        let sound = child(node, "sound");
        let fields: Vec<_> = Navigation::ATTRIBUTES
            .into_iter()
            .filter_map(|(name, kind)| Some((kind, sound?.attribute(name)?)))
            .collect();
        let marker = others.iter().find_map(|&row| match row.tag_name().name() {
            "segno" => Some((row, Navigation::Segno)),
            "coda" => Some((row, Navigation::Coda)),
            _ => None,
        });
        let glyph_marker = words.iter().find_map(|&row| {
            let glyph = mujson_core::interop::printed_glyph_at(row.text()?.trim().chars().next()?)?;
            match glyph.name {
                "segno" => Some((row, Navigation::Segno)),
                "coda" => Some((row, Navigation::Coda)),
                _ => None,
            }
        });
        let conventional = words
            .iter()
            .filter_map(|row| row.text())
            .find_map(inscription_rule);
        if fields.is_empty() && marker.is_none() && glyph_marker.is_none() && conventional.is_none()
        {
            return Ok(false);
        }
        if let Some((source, kind)) = marker.or(glyph_marker) {
            if !fields.iter().any(|&(rule, _)| rule == kind) {
                return Err(at(
                    source,
                    MISSING_MUSICXML_ROUTE_RULE,
                    format!(
                        "This printed sign has no matching playback instruction. Add the {:?} \
                         attribute to the sound element in this direction",
                        kind.spelling()
                    ),
                ));
            }
        }
        let mut label = words
            .iter()
            .filter_map(|row| row.text().map(|text| xml::text(text.trim())))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if let Some((_, marker)) = marker {
            if !label.is_empty() {
                label.push(' ');
            }
            label.push_str(if marker == Navigation::Segno {
                "${segno}"
            } else {
                "${coda}"
            });
        }
        let times = sound
            .and_then(|sound| sound.attribute("time-only"))
            .map(|raw| passes(node, raw))
            .transpose()?;
        if fields.is_empty() {
            return Err(at(
                node,
                MISSING_MUSICXML_ROUTE_RULE,
                "These words suggest a jump but give no playback instructions. Add a sound \
                 element to this direction to say where to go",
            ));
        }
        for (index, (kind, value)) in fields.into_iter().enumerate() {
            if !kind.target() && label.is_empty() {
                return Err(at(
                    node,
                    MISSING_MUSICXML_ROUTE_SIGN,
                    "This playback jump has no printed sign. Add the jump to the score",
                ));
            }
            self.controls.push(Control {
                pos,
                node,
                ink: if kind.target() {
                    marker
                        .or(glyph_marker)
                        .map(|(row, _)| row)
                        .or_else(|| words.first().copied())
                } else {
                    words.first().copied()
                },
                kind,
                value,
                inscription: (!label.is_empty()).then(|| label.clone()),
                passes: times.clone(),
                display_staff: (!label.is_empty()).then(|| display_staff.clone()).flatten(),
                ordinal: 0,
                source_id: if index == 0 { source_id } else { None },
            });
        }
        Ok(true)
    }
}

fn inscription_rule(raw: &str) -> Option<Navigation> {
    let normalized = raw.trim().trim_end_matches('.').to_lowercase();
    let joined = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    let letters = joined.replace(['.', ' '], "");
    if letters == "fine" {
        Some(Navigation::Fine)
    } else if joined.starts_with("da capo")
        || joined.ends_with("da capo")
        || letters == "dc"
        || matches!(letters.as_str(), "dcalfine" | "dcalcoda")
    {
        Some(Navigation::DaCapo)
    } else if joined.starts_with("dal segno")
        || matches!(letters.as_str(), "ds" | "dsalfine" | "dsalcoda")
    {
        Some(Navigation::DalSegno)
    } else if joined.starts_with("to coda") {
        Some(Navigation::ToCoda)
    } else {
        None
    }
}

pub(super) fn passes(node: Xml<'_, '_>, raw: &str) -> Result<Vec<u32>> {
    let mut list = BTreeSet::new();
    for token in raw.split(',').map(str::trim) {
        let value = token
            .parse::<u32>()
            .ok()
            .filter(|n| *n > 0 && !token.starts_with(['0', '+']))
            .ok_or_else(|| {
                at(
                    node,
                    INVALID_ROUTE_PASSES,
                    format!(
                        "Use pass numbers from 1 up with commas between them. Check \
                         {raw:?} for a missing number, a sign or a leading zero"
                    ),
                )
            })?;
        if !list.insert(value) {
            return Err(at(
                node,
                INVALID_ROUTE_PASSES,
                "Give each pass a different number",
            ));
        }
    }
    Ok(list.into_iter().collect())
}

impl<'a, 'i> PartReader<'a, 'i, '_> {
    pub(super) fn barline(
        &mut self,
        _header: Xml<'a, 'i>,
        node: Xml<'a, 'i>,
        pos: Position,
        out: &mut Output,
    ) -> Result<()> {
        let anchor = match node.attribute("location") {
            None | Some("right") => None,
            Some("left") => Some("0".into()),
            Some("middle") if pos.at > Rational::ZERO => local(pos.at),
            _ => {
                return Err(at(
                    node,
                    INVALID_MUSICXML_BARLINE,
                    "Place this barline at the left or right edge of the measure or inside it after \
                     some music",
                ));
            }
        };
        let repeat = child(node, "repeat");
        if let Some(repeat) = repeat {
            if node.attribute("location") == Some("middle") {
                return Err(at(
                    repeat,
                    REPEAT,
                    "This repeat sign is inside a measure. Place it at the start or end of a \
                     measure",
                ));
            }
            self.routes.repeats.push((pos.bar, repeat));
        }
        if let Some(ending) = child(node, "ending") {
            self.routes.endings.push((pos.bar, ending));
        }
        let mut pause = None;
        let mut sides = BTreeMap::new();
        for row in children(node, "fermata").filter(|row| !xml::hidden(*row)) {
            let mark = notation::fermata(row)?;
            if pause.as_ref().is_some_and(|earlier| earlier != &mark) {
                return Err(at(
                    row,
                    UNSUPPORTED_MUSICXML_FERMATA,
                    "Two fermatas on this barline have different shapes. Choose one shape",
                ));
            }
            pause = Some(mark);
            let side = notation::fermata_side(row)?;
            if let Some(first) = sides.insert(side, row) {
                if xml::same_element(first, row) {
                    out.notices.push(xml::notice(
                        row,
                        DUPLICATE_MUSICXML_MARK,
                        "Kept one copy of the fermata on this barline",
                    ));
                } else {
                    return Err(at(
                        row,
                        UNSUPPORTED_MUSICXML_FERMATA,
                        "Two different fermatas appear on the same side of this barline. Choose \
                         one",
                    ));
                }
            }
        }
        let styled = sides.len() > 1
            || sides.contains_key(&Placement::Below)
            || sides.values().any(|row| row.has_attribute("color"));
        let id = self
            .source_names
            .authored(node)
            .map(str::to_owned)
            .or_else(|| {
                styled.then(|| {
                    let measure = out.measures[pos.bar]
                        .id
                        .clone()
                        .unwrap_or_else(|| measure_name(pos.bar, self.source_names));
                    let suffix = anchor.as_deref().map_or_else(String::new, |offset| {
                        format!("-{}", offset.replace('/', "_"))
                    });
                    let prefix = if self.single_part {
                        String::new()
                    } else {
                        format!("{}-", self.id)
                    };
                    self.source_names
                        .generated(format!("{prefix}{measure}.bar{suffix}"))
                })
            });
        if styled {
            let of = id.as_ref().expect("marked barline");
            for (side, row) in sides {
                push(
                    &mut out.appearance.mark,
                    notation::mark_style(
                        of.clone(),
                        MarkKind::Fermata,
                        Some(side),
                        row.attribute("color").map(str::to_owned),
                    ),
                );
            }
        }
        let style = value(node, "bar-style")
            .filter(|value| *value != "regular")
            .filter(|value| {
                let built_in_repeat = if node.attribute("location") == Some("left") {
                    "heavy-light"
                } else {
                    "light-heavy"
                };
                repeat.is_none() || *value != built_in_repeat || pause.is_some() || id.is_some()
            })
            .map(|raw| {
                xml::vocabulary(
                    node,
                    "bar style",
                    raw,
                    INVALID_BARLINE,
                    raw.replace('-', "_").parse(),
                )
            })
            .transpose()?;
        let interior_line = node.attribute("location") == Some("middle")
            && (child(node, "bar-style").is_some() || elements(node).next().is_none());
        if style.is_some() || pause.is_some() || id.is_some() || interior_line {
            out.origins.push(
                &mut out.measures[pos.bar].barlines,
                &format!("/music/measures/{}/barlines", pos.bar),
                Barline {
                    id,
                    at: anchor,
                    scope: Some(self.id.clone()),
                    marks: pause.map(|mark| vec![mark]),
                    style,
                },
                |row| row.id.as_deref(),
                node,
            );
        }
        Ok(())
    }
}

pub(super) fn build(
    claims: Vec<Claims<'_, '_>>,
    owners: &[Xml<'_, '_>],
    lengths: &[Rational],
    names: &names::SourceNames<'_>,
    out: &mut Output,
) -> Result<Option<Routes>> {
    let mut repeats = BTreeMap::new();
    let mut repeat_parts = BTreeMap::<_, BTreeSet<_>>::new();
    let mut source_closes = BTreeMap::new();
    let mut endings = BTreeMap::new();
    let mut ending_sources = BTreeMap::<_, BTreeSet<_>>::new();
    let mut ending_parts = BTreeSet::new();
    let mut controls = Vec::<Control<'_, '_>>::new();
    let mut seen = BTreeMap::<_, usize>::new();
    let mut merged_ordinals = Vec::new();
    for (part, claims) in claims.into_iter().enumerate() {
        if !claims.endings.is_empty() {
            ending_parts.insert(part);
        }
        for (index, row) in claims.repeats {
            if row.attribute("direction") == Some("backward") {
                repeat_parts.entry(index).or_default().insert(part);
                source_closes.insert(row.range().start, index);
            }
            let slot = (index, row.attribute("direction"));
            if let Some(previous) = repeats.insert(slot, row) {
                if previous.attribute("times") != row.attribute("times") {
                    return Err(at(
                        row,
                        INCONSISTENT_PART_REPEATS,
                        "The parts give different numbers of passes for this repeat",
                    ));
                }
            }
        }
        for (index, row) in claims.endings {
            let label = row.attribute("number").unwrap_or("");
            ending_sources
                .entry((index, row.attribute("type"), label))
                .or_default()
                .insert(part);
            let old = endings
                .entry((index, row.attribute("type"), label))
                .or_insert(row);
            if xml::hidden(*old) && !xml::hidden(row) {
                *old = row;
            }
        }
        let mut prints = claims
            .controls
            .iter()
            .filter(|row| row.ink.is_some())
            .collect::<Vec<_>>();
        prints.sort_by_key(|row| row.print_priority());
        let mut printed = BTreeSet::new();
        for row in prints {
            if !printed.insert((row.pos, row.kind, row.value, &row.passes, &row.inscription)) {
                out.notices.push(xml::notice(
                    child(row.node, "sound").unwrap_or(row.node),
                    MUSICXML_ROUTE_REPRINT_DROPPED,
                    "Kept one copy of this navigation sign here",
                ));
                break;
            }
        }
        let mut local = Vec::<Control<'_, '_>>::new();
        let mut sites = BTreeMap::<_, usize>::new();
        for control in claims.controls {
            let key = control.key();
            if let Some(&index) = sites.get(&key) {
                let first = &mut local[index];
                if first.ink.is_some()
                    && control.ink.is_some()
                    && first.inscription == control.inscription
                {
                    let same_staff = first.print_priority().0 == control.print_priority().0;
                    let dropped = if control.print_priority() < first.print_priority() {
                        std::mem::replace(first, control)
                    } else {
                        control
                    };
                    if same_staff {
                        merged_ordinals.push((dropped.pos, dropped.node.range().start));
                    }
                }
            } else {
                sites.insert(key, local.len());
                local.push(control);
            }
        }
        for control in local {
            let key = control.key();
            if let Some(&index) = seen.get(&key) {
                let first = &mut controls[index];
                if first.inscription == control.inscription {
                    first.display_staff = first.display_staff.take().or(control.display_staff);
                }
            } else {
                seen.insert(key, controls.len());
                controls.push(control);
            }
        }
    }
    let repeat_closes: Vec<_> = repeats
        .iter()
        .filter_map(|(&(i, direction), row)| {
            (direction == Some("backward")).then_some((i, row.range().start))
        })
        .collect();
    let mut section_start = 0;
    let mut stack = Vec::new();
    let mut ranges = Vec::new();
    let mut repeats: Vec<_> = repeats.into_iter().collect();
    repeats.sort_by_key(|((index, direction), _)| (*index, *direction != Some("forward")));
    for ((index, direction), row) in repeats {
        match direction {
            Some("forward") => stack.push((index, row)),
            Some("backward") => {
                let from = stack.pop();
                if from.is_some() && !stack.is_empty() {
                    out.notices.push(xml::notice(
                        row,
                        NESTED_REPEATS,
                        "This repeat stands inside another one and is played each time through; if the \
                         outer start is a mistake, delete it",
                    ));
                }
                let count = row
                    .attribute("times")
                    .map(str::parse::<u32>)
                    .transpose()
                    .map_err(|_| at(row, REPEAT, "Give the repeat count as a whole number"))?
                    .unwrap_or(mujson_core::DEFAULT_REPEAT_ROUNDS);
                if count == 0 {
                    return Err(at(
                        row,
                        REPEAT,
                        "The repeat count is zero. Give the number of times to play the section",
                    ));
                }
                let start = from.map_or(section_start, |(start, _)| start);
                if start > index {
                    return Err(at(
                        row,
                        REPEAT,
                        "The end repeat comes before the start repeat. Check the two barlines",
                    ));
                }
                ranges.push(Section {
                    start,
                    end: index,
                    rounds: count,
                    source: row,
                    print_start: from.is_some(),
                    replaced: false,
                    endings: Vec::new(),
                });
                section_start = index + 1;
            }
            _ => {
                return Err(at(
                    row,
                    REPEAT,
                    "Give the repeat a direction of forward or backward",
                ))
            }
        }
    }
    if let Some((_, row)) = stack.pop() {
        return Err(at(
            row,
            REPEAT,
            "No repeat sign ends the repeat that starts here, so it is not known what is \
             repeated. Add the end, or delete this sign",
        ));
    }
    let mut starts = BTreeMap::new();
    let mut closed = Vec::new();
    let mut endings: Vec<_> = endings
        .into_iter()
        .map(|((index, kind, label), row)| {
            let left = row
                .parent_element()
                .and_then(|barline| barline.attribute("location"))
                == Some("left");
            let boundary = index + usize::from(!left);
            ((boundary, kind, label), row)
        })
        .collect();
    endings.sort_by_key(|((boundary, kind, _), _)| (*boundary, *kind == Some("start")));
    for ((boundary, kind, label), row) in endings {
        match kind {
            Some("start") => {
                if xml::hidden(row) {
                    return Err(at(
                        row,
                        UNSUPPORTED_MUSICXML_UNPRINTED_ENDING,
                        "No part prints this ending",
                    ));
                }
                if starts.insert(label, (boundary, row)).is_some() {
                    return Err(at(
                        row,
                        INVALID_ROUTE_ENDING,
                        "This ending starts twice. Finish the first bracket before starting another",
                    ));
                }
            }
            Some("stop" | "discontinue") => {
                let (start, source) = starts.remove(label).ok_or_else(|| {
                    at(
                        row,
                        INVALID_ROUTE_ENDING,
                        "This ending bracket has no start. Mark its first measure",
                    )
                })?;
                let end = boundary
                    .checked_sub(1)
                    .filter(|end| *end >= start)
                    .ok_or_else(|| {
                        at(
                            row,
                            INVALID_ROUTE_ENDING,
                            "This ending closes before it starts. Check the bracket at both ends",
                        )
                    })?;
                let count = passes(source, label)?;
                closed.push(EndingClaim {
                    start,
                    end,
                    times: count,
                    source,
                    finish: Some(row),
                });
            }
            _ => {
                return Err(at(
                    row,
                    ENDING,
                    "Mark this ending as start, stop or discontinue",
                ))
            }
        }
    }
    for (label, (start, source)) in starts {
        let end = lengths.len() - 1;
        if start > end {
            return Err(at(
                source,
                INVALID_ROUTE_ENDING,
                "This ending would start after the last measure",
            ));
        }
        closed.push(EndingClaim {
            start,
            end,
            source,
            times: passes(source, label)?,
            finish: None,
        });
        let left = source
            .parent_element()
            .and_then(|row| row.attribute("location"))
            == Some("left");
        for _ in &ending_sources[&(start - usize::from(!left), Some("start"), label)] {
            out.notices.push(crate::notices::measure_notice(
                end,
                IMPLIED_ENDING_END,
                "This ending has no closing sign. Extended it to the end of the score",
            ));
        }
    }
    let closed = whole_endings(closed, &ranges, &mut out.notices);
    attach_endings(closed, &mut ranges)?;
    // A following backward repeat with no explicit start begins after the
    // preceding region, including that region's final ending.
    let mut previous_end = None;
    for section in ranges.iter_mut().filter(|section| !section.replaced) {
        if let Some(end) = previous_end.filter(|end| !section.print_start && *end >= section.start)
        {
            section.start = end + 1;
            if section.start > section.end {
                return Err(at(
                    section.source,
                    REPEAT,
                    "No measure remains after the preceding ending",
                ));
            }
        }
        previous_end = Some(section.end);
    }
    let mut routes = Routes::default();
    let mut implied_reported = BTreeSet::new();
    let mut defaults_reported = BTreeSet::new();
    for range in ranges.into_iter().filter(|range| !range.replaced) {
        for &part in &repeat_parts[&source_closes[&range.source.range().start]] {
            if !ending_parts.is_empty() && !ending_parts.contains(&part) {
                continue;
            }
            if !range.print_start && implied_reported.insert(part) {
                out.notices.push(crate::notices::measure_notice(
                    range.start,
                    IMPLIED_REPEAT_START,
                    "This part has a backward repeat with no printed beginning here",
                ));
            }
            if range.endings.is_empty()
                && !range.source.has_attribute("times")
                && defaults_reported.insert(part)
            {
                out.notices.push(xml::notice(
                    owners[part],
                    DEFAULTED_REPEAT_COUNT,
                    "Used two passes for repeats without a count or endings",
                ));
            }
        }
        emit_repeat(range, &mut routes, out, names)?;
    }
    controls.sort_by_key(|row| row.pos);
    merged_ordinals.sort_unstable();
    for (index, row) in controls.iter_mut().enumerate() {
        let source = row.node.range().start;
        let earlier_repeats = repeat_closes.partition_point(|&cut| cut < (row.pos.bar, source));
        let earlier_reprints = merged_ordinals.partition_point(|&cut| cut < (row.pos, source));
        row.ordinal = index + 1 + earlier_repeats + earlier_reprints;
    }
    let mut targets = BTreeMap::<_, Vec<_>>::new();
    let mut referenced = BTreeSet::new();
    let jumps: Vec<_> = controls.iter().filter(|row| !row.kind.target()).collect();
    let returns: Vec<_> = jumps
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            matches!(row.kind, Navigation::DaCapo | Navigation::DalSegno).then_some(index)
        })
        .collect();
    for row in controls.iter().filter(|row| row.kind.target()) {
        targets.entry((row.kind, row.value)).or_default().push(row);
    }
    for row in &jumps {
        let (to, text) = match row.kind {
            Navigation::DaCapo => (
                JumpDestination::Boundary(ScoreBoundary::Start),
                row.inscription.clone(),
            ),
            Navigation::Fine => (
                JumpDestination::Boundary(ScoreBoundary::End),
                row.inscription.clone(),
            ),
            Navigation::DalSegno | Navigation::ToCoda => {
                let kind = if row.kind == Navigation::DalSegno {
                    Navigation::Segno
                } else {
                    Navigation::Coda
                };
                let mut matching = targets
                    .get(&(kind, row.value))
                    .into_iter()
                    .flatten()
                    .filter(|target| {
                        if kind == Navigation::Segno {
                            target.pos < row.pos
                        } else {
                            target.pos > row.pos
                        }
                    });
                let refuse = |count| {
                    let side = if kind == Navigation::Segno {
                        "before"
                    } else {
                        "after"
                    };
                    at(
                        row.node,
                        ROUTE_TARGET_MISSING,
                        format!(
                            "This jump names {:?}. Found {count} matching {} sign in the playback \
                             instructions {side} it",
                            row.value,
                            kind.spelling()
                        ),
                    )
                };
                let target = matching.next().ok_or_else(|| refuse("no"))?;
                if matching.next().is_some() {
                    return Err(refuse("more than one"));
                }
                referenced.insert(target.ordinal);
                (
                    JumpDestination::Target(JumpTarget {
                        target: target.name(&out.measures, names),
                    }),
                    row.inscription.clone(),
                )
            }
            _ => unreachable!("only jumps"),
        };
        let times = None;
        let at = address(row.pos, lengths, &mut out.measures, names);
        let style = row.style(|| row.name(&out.measures, names))?;
        let id = style
            .as_ref()
            .map(|style| style.of.clone())
            .or_else(|| row.source_id.map(str::to_owned))
            .or_else(|| {
                row.display_staff
                    .as_ref()
                    .map(|_| row.name(&out.measures, names))
            });
        if let Some(staff) = &row.display_staff {
            push(
                &mut out.appearance.display_staff,
                DisplayStaff {
                    of: id.clone().expect("staff override names a route sign"),
                    staff: staff.clone(),
                },
            );
        }
        if let Some(style) = style {
            push(&mut out.appearance.route_sign, style);
        }
        out.origins.push(
            &mut routes.jump,
            "/music/routes/jump",
            Jump {
                id,
                to,
                optional: None,
                at,
                text,
                times,
                replica: None,
            },
            |row| row.id.as_deref(),
            row.node,
        );
    }
    for row in controls.iter().filter(|row| row.kind.target()) {
        let at = address(row.pos, lengths, &mut out.measures, names);
        let style = row.style(|| row.name(&out.measures, names))?;
        let id = style
            .as_ref()
            .map(|style| style.of.clone())
            .or_else(|| row.source_id.map(str::to_owned))
            .or_else(|| {
                (referenced.contains(&row.ordinal) || row.display_staff.is_some())
                    .then(|| row.name(&out.measures, names))
            });
        if let Some(staff) = &row.display_staff {
            push(
                &mut out.appearance.display_staff,
                DisplayStaff {
                    of: id.clone().expect("staff override names a route target"),
                    staff: staff.clone(),
                },
            );
        }
        if let Some(style) = style {
            push(&mut out.appearance.route_sign, style);
        }
        out.origins.push(
            &mut routes.target,
            "/music/routes/target",
            RouteTarget {
                id,
                at,
                text: row.inscription.clone(),
            },
            |row| row.id.as_deref(),
            row.node,
        );
    }
    prove_exits(&jumps, &returns, lengths, out, &mut routes)?;
    Ok((routes != Routes::default()).then_some(routes))
}

/// Finds the arrivals at which the jumps without `time-only` are taken.
///
/// A D.C. or D.S. where a repeat goes back is taken after the last pass. A Fine or To Coda is
/// taken at the first arrival after the return it belongs to: the one whose words name it, or
/// else the only one that names no other exit.
fn prove_exits(
    jumps: &[&Control<'_, '_>],
    returns: &[usize],
    lengths: &[Rational],
    out: &mut Output,
    routes: &mut Routes,
) -> Result<()> {
    let exits: Vec<_> = jumps
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.passes.is_none() && matches!(row.kind, Navigation::Fine | Navigation::ToCoda)
        })
        .collect();
    let selectors: BTreeMap<usize, BTreeSet<u32>> = jumps
        .iter()
        .enumerate()
        .filter_map(|(i, row)| Some((i, row.passes.as_ref()?.iter().copied().collect())))
        .collect();
    let mut waiting = BTreeSet::new();
    for &index in returns.iter().filter(|&&i| jumps[i].passes.is_none()) {
        let row = jumps[index];
        if row.pos.at != lengths[row.pos.bar] {
            continue;
        }
        match goes_back(routes, &out.measures, row.pos.bar) {
            None => {}
            Some(true) => {
                waiting.insert(index);
            }
            Some(false) => out.notices.push(xml::notice(
                row.node,
                JUMP_AMID_REPEATS,
                "A repeat goes back where this jump stands, and which of the two comes first is \
                 not certain; the jump is taken on the first arrival",
            )),
        }
    }
    if exits.is_empty() && selectors.is_empty() && waiting.is_empty() {
        return Ok(());
    }
    let measures = &out.measures;
    let origins = &out.origins;
    let read = |routes: &Routes| {
        if selectors.is_empty() {
            mujson_core::interop::authored_reading(measures, routes)
                .map_err(|diagnostic| origins.source_error(diagnostic, jumps[0].node))
        } else {
            source_pass_reading(jumps, measures, routes, &selectors, origins)
        }
    };
    let set = |routes: &mut Routes, index: usize, times: Option<Vec<u32>>| {
        routes.jump.as_mut().expect("route rules")[index].times = times;
    };
    let taken = |arrival: u32| (arrival != 1).then(|| vec![arrival]);
    let arrivals_at = |reading: &mujson_core::Reading, row: &Control<'_, '_>| {
        let cut = mujson_core::RouteCut {
            measure: row.pos.bar,
            offset: row.pos.at,
        };
        let visits = reading.visits_to(cut.measure).filter(|visit| {
            if cut.offset == Rational::ZERO {
                visit.from == cut.offset
            } else {
                visit.to == cut.offset
            }
        });
        visits
            .map(|visit| visit.navigation_jump)
            .zip(reading.arrivals_at(cut).iter().map(|&(arrival, _)| arrival))
            .collect::<Vec<_>>()
    };
    let owner = |exit: Navigation| {
        let names = |index: usize, exit: Navigation| {
            let text = jumps[index].inscription.as_deref().unwrap_or("");
            let letters = text.to_lowercase().replace(['.', ' '], "");
            letters.contains(if exit == Navigation::Fine {
                "alfine"
            } else {
                "alcoda"
            })
        };
        let other = if exit == Navigation::Fine {
            Navigation::ToCoda
        } else {
            Navigation::Fine
        };
        let named = returns.iter().copied().filter(|&i| names(i, exit));
        let named: Vec<_> = named.collect();
        let open = returns.iter().copied().filter(|&i| !names(i, other));
        let candidates = if named.is_empty() {
            open.collect()
        } else {
            named
        };
        <[usize; 1]>::try_from(candidates).ok().map(|[index]| index)
    };
    // Settle the returns in their order, each with the exits that belong to it.
    let never = Some(vec![u32::MAX]);
    let mut settled = routes.clone();
    for index in exits
        .iter()
        .map(|&(index, _)| index)
        .chain(waiting.iter().copied())
    {
        set(&mut settled, index, never.clone());
    }
    for &index in returns {
        if waiting.contains(&index) {
            let reading = read(&settled)?;
            let last = arrivals_at(&reading, jumps[index]).last().copied();
            if let Some((_, arrival)) = last {
                set(&mut settled, index, taken(arrival));
                out.notices.push(xml::notice(
                    jumps[index].node,
                    JUMP_AFTER_LAST_PASS,
                    "A repeat goes back where this jump stands, and the source does not say on which \
                     pass the jump is taken (its sound element has no time-only). As is usual in \
                     print, it is taken after the last pass",
                ));
            } else {
                set(&mut settled, index, None);
            }
        }
        for &(exit, row) in &exits {
            if owner(row.kind) != Some(index) {
                continue;
            }
            let arrivals = arrivals_at(&read(&settled)?, row);
            let arrival = arrivals.iter().find(|(jump, _)| *jump == Some(index));
            let &(_, arrival) = arrival.ok_or_else(|| unproved(row, returns))?;
            set(&mut settled, exit, taken(arrival));
        }
    }
    for &(exit, row) in &exits {
        if owner(row.kind).is_some() {
            continue;
        }
        let arrivals = arrivals_at(&read(&settled)?, row);
        let natural_end = row.pos.bar + 1 == lengths.len() && row.pos.at == lengths[row.pos.bar];
        let arrival = match row.kind {
            Navigation::Fine if natural_end => arrivals.last(),
            Navigation::ToCoda if returns.is_empty() => arrivals.get(1),
            _ => None,
        };
        let &(_, arrival) = arrival.ok_or_else(|| unproved(row, returns))?;
        set(&mut settled, exit, taken(arrival));
    }
    let reading = read(&settled)?;
    let is_taken = |index: usize| {
        let mut edges = reading.transitions().iter();
        edges.any(|edge| edge.edge == mujson_core::Edge::Jump(index))
    };
    if let Some((_, row)) = exits.iter().find(|&&(index, _)| !is_taken(index)) {
        return Err(unproved(row, returns));
    }
    if !selectors.is_empty() {
        let arrivals_by_jump: BTreeMap<_, _> = reading
            .jump_arrivals()
            .map(|row| (row.pointer, row.arrivals))
            .collect();
        for (&index, passes) in &selectors {
            let taken: BTreeSet<_> = reading
                .transitions()
                .iter()
                .filter_map(|edge| {
                    (edge.edge == mujson_core::Edge::Jump(index)).then_some(edge.counted_pass)
                })
                .collect();
            if &taken != passes {
                return Err(at(
                    jumps[index].node,
                    UNVERIFIED_MUSICXML_ROUTE_EXIT,
                    "The time-only attribute in the playback instructions lists the wrong passes \
                     for this jump. Match them to the passes on which it is taken",
                ));
            }
            let pointer = format!("/music/routes/jump/{index}");
            let arrivals: Vec<_> = arrivals_by_jump[pointer.as_str()].iter().copied().collect();
            set(&mut settled, index, (arrivals != [1]).then_some(arrivals));
        }
    }
    *routes = settled;
    Ok(())
}

/// Whether a repeat goes back at the end of the measure: `Some(true)` when its last pass goes on
/// from there too, `Some(false)` when that is not so or another repeat surrounds it.
fn goes_back(routes: &Routes, measures: &[Measure], bar: usize) -> Option<bool> {
    let index = |name: &String| {
        measures
            .iter()
            .position(|row| row.id.as_ref() == Some(name))
    };
    let around: Vec<_> = routes
        .repeat
        .iter()
        .flatten()
        .filter(|repeat| {
            index(&repeat.measures[0]) <= Some(bar) && Some(bar) <= index(&repeat.measures[1])
        })
        .collect();
    let mut last_pass = false;
    let back = around.iter().any(|repeat| match &repeat.endings {
        None => {
            last_pass = index(&repeat.measures[1]) == Some(bar);
            last_pass && repeat.rounds != Some(Rounds::Fixed(1))
        }
        Some(endings) => endings[..endings.len().saturating_sub(1)]
            .iter()
            .any(|ending| {
                let Ending::Counted(ending) = ending else {
                    return false;
                };
                index(&ending.measures[1]) == Some(bar)
            }),
    });
    back.then_some(last_pass && around.len() == 1)
}

fn unproved(row: &Control<'_, '_>, returns: &[usize]) -> crate::ImportError {
    let sign = if row.kind == Navigation::Fine {
        "Fine"
    } else {
        "To Coda"
    };
    let reason = if returns.is_empty() {
        "no D.C. or D.S. with playback instructions leads back to it"
    } else {
        "it is not certain to which D.C. or D.S. it belongs"
    };
    at(
        row.node,
        UNVERIFIED_MUSICXML_ROUTE_EXIT,
        format!(
            "It is unclear when to follow {sign} because {reason}. List the passes in the \
             time-only attribute of the sound element"
        ),
    )
}

fn source_pass_reading(
    jumps: &[&Control<'_, '_>],
    measures: &[Measure],
    routes: &Routes,
    selectors: &BTreeMap<usize, BTreeSet<u32>>,
    origins: &super::source::Origins,
) -> Result<mujson_core::Reading> {
    mujson_core::interop::authored_pass_reading(measures, routes, selectors).map_err(|diagnostic| {
        if diagnostic.code == mujson_core::interop::COMPETING_JUMPS
            || diagnostic.code == RESOURCE_LIMIT
        {
            let index = diagnostic
                .pointer
                .strip_prefix("/music/routes/jump/")
                .and_then(|index| index.parse::<usize>().ok())
                .filter(|&i| i < jumps.len())
                .or_else(|| selectors.keys().next().copied())
                .expect("nonempty selectors");
            let code = if diagnostic.code == RESOURCE_LIMIT {
                XML_RESOURCE_LIMIT
            } else {
                UNVERIFIED_MUSICXML_ROUTE_EXIT
            };
            at(jumps[index].node, code, diagnostic.message)
        } else {
            origins.source_error(diagnostic, jumps[0].node)
        }
    })
}

struct EndingClaim<'a, 'i> {
    start: usize,
    end: usize,
    times: Vec<u32>,
    source: Xml<'a, 'i>,
    finish: Option<Xml<'a, 'i>>,
}

struct Section<'a, 'i> {
    start: usize,
    end: usize,
    rounds: u32,
    source: Xml<'a, 'i>,
    print_start: bool,
    replaced: bool,
    endings: Vec<EndingClaim<'a, 'i>>,
}

/// Joins the brackets of one ending that are written measure by measure.
fn whole_endings<'a, 'i>(
    mut closed: Vec<EndingClaim<'a, 'i>>,
    ranges: &[Section<'a, 'i>],
    notices: &mut Vec<Diagnostic>,
) -> Vec<EndingClaim<'a, 'i>> {
    closed.sort_by_key(|ending| ending.start);
    let goes_back = |bar: usize| ranges.iter().any(|range| range.end == bar);
    let mut whole = Vec::<EndingClaim<'a, 'i>>::new();
    for ending in closed {
        if let Some(last) = whole.last_mut() {
            if last.times == ending.times && last.end + 1 == ending.start && !goes_back(last.end) {
                notices.push(xml::notice(
                    ending.source,
                    SOURCE_REPAIRED,
                    "Brackets side by side with the same number are one ending; they were joined",
                ));
                last.end = ending.end;
                last.finish = ending.finish;
                continue;
            }
        }
        whole.push(ending);
    }
    whole
}

/// The number that the source gives to the measure at an index, in the part of a node.
fn source_number(node: Xml<'_, '_>, index: usize) -> String {
    node.ancestors()
        .find(|row| row.has_tag_name("part"))
        .and_then(|part| children(part, "measure").nth(index)?.attribute("number"))
        .map_or_else(|| (index + 1).to_string(), str::to_owned)
}

fn attach_endings<'a, 'i>(
    mut closed: Vec<EndingClaim<'a, 'i>>,
    ranges: &mut [Section<'a, 'i>],
) -> Result<()> {
    closed.sort_by_key(|ending| ending.start);
    let mut groups = Vec::<Vec<EndingClaim<'a, 'i>>>::new();
    for ending in closed {
        if let Some(group) = groups.last_mut().filter(|group| {
            !ending.times.contains(&1)
                && group
                    .last()
                    .is_some_and(|last| last.end + 1 == ending.start)
        }) {
            group.push(ending);
        } else {
            groups.push(vec![ending]);
        }
    }
    for group in groups {
        let first = &group[0];
        let count = group
            .iter()
            .flat_map(|ending| ending.times.iter().copied())
            .max()
            .expect("nonempty ending times");
        let owner = ranges
            .iter()
            .position(|region| {
                !region.replaced
                    && region.endings.is_empty()
                    && region.start <= first.start
                    && group.iter().any(|ending| region.end == ending.end)
            })
            .ok_or_else(|| {
                let later = ranges
                    .iter()
                    .filter(|region| region.start <= first.start && region.end > first.end)
                    .min_by_key(|region| region.end);
                let (start, end) = (
                    source_number(first.source, first.start),
                    source_number(first.source, first.end),
                );
                let message = match later {
                    Some(region) => format!(
                        "The bracket of this ending stops with measure {end}, but the repeat goes back \
                         only after measure {} (line {}). It is not certain whether the measures between \
                         them belong to the ending; end the bracket at the repeat sign, or move the sign",
                        source_number(first.source, region.end),
                        xml::location(region.source).0
                    ),
                    None => format!(
                        "No repeat sign ends with this ending, in measure {start} to {end}, so it is not \
                         known when it is played"
                    ),
                };
                at(first.source, UNSUPPORTED_ENDING_WITHOUT_REPEAT, message)
            })?;
        for ending in &group {
            let mut backs = ranges
                .iter()
                .enumerate()
                .filter(|(_, range)| !range.replaced && range.end == ending.end);
            let back = backs.next();
            if ending.times.iter().any(|pass| *pass < count) != back.is_some()
                || backs.next().is_some()
            {
                let reason = if group.len() == 1 && ending.times.contains(&1) {
                    "MuJSON needs an ending for every pass, and no ending for the last pass follows \
                     this one"
                } else if back.is_some() {
                    "The repeat goes back after the last ending. Check which ending should play \
                     on the next pass"
                } else {
                    "No repeat sign goes back after this ending, although another pass follows it"
                };
                return Err(at(ending.source, INVALID_ROUTE_ENDING, reason));
            }
            if let Some((index, back)) = back {
                if back.source.has_attribute("times") && back.rounds != count
                    || index != owner && back.print_start
                {
                    return Err(at(
                        ending.source,
                        INVALID_ROUTE_ENDING,
                        "The passes of this ending do not fit the repeat count, or another \
                         repeat starts between these endings",
                    ));
                }
                if index != owner {
                    ranges[index].replaced = true;
                }
            }
        }
        ranges[owner].end = group.last().expect("nonempty group").end;
        ranges[owner].endings = group;
    }
    Ok(())
}

fn emit_repeat(
    region: Section<'_, '_>,
    routes: &mut Routes,
    out: &mut Output,
    names: &names::SourceNames<'_>,
) -> Result<()> {
    let measures = [region.start, region.end].map(|index| {
        out.measures[index]
            .id
            .get_or_insert_with(|| measure_name(index, names))
            .clone()
    });
    let mut endings = Vec::new();
    for ending in region.endings {
        let node = ending.source;
        let measures = [ending.start, ending.end].map(|index| {
            out.measures[index]
                .id
                .get_or_insert_with(|| measure_name(index, names))
                .clone()
        });
        let text = node.text().map(xml::text).filter(|label| !label.is_empty());
        if let Some(finish) = ending.finish.filter(|_| !xml::hidden(node)) {
            push(
                &mut out.appearance.ending,
                EndingStyle {
                    of: measures[0].clone(),
                    print_bracket: None,
                    print_label: None,
                    enclosure: None,
                    alignment: None,
                    language: None,
                    placement: None,
                    color: node.attribute("color").map(str::to_owned),
                    size: None,
                    font: presentation::font(node, true)?,
                    line_end: Some(if finish.attribute("type") == Some("stop") {
                        LineEnd::Down
                    } else {
                        LineEnd::None
                    }),
                },
            );
        }
        out.origins.record(
            format!(
                "/music/routes/repeat/{}/endings/{}",
                routes.repeat.as_ref().map_or(0, Vec::len),
                endings.len()
            ),
            None,
            node,
        );
        endings.push(Ending::Counted(CountedEnding {
            measures,
            text,
            times: ending.times,
        }));
    }
    let rounds = (endings.is_empty() && region.rounds != mujson_core::DEFAULT_REPEAT_ROUNDS)
        .then_some(Rounds::Fixed(region.rounds));
    let derived_start = mujson_core::interop::default_repeat_print_start(region.start);
    let wings = region
        .source
        .attribute("winged")
        .filter(|raw| *raw != "none")
        .map(|raw| raw.replace('-', "_"));
    if region.print_start != derived_start || wings.is_some() {
        push(
            &mut out.appearance.repeat,
            RepeatStyle {
                of: measures[0].clone(),
                end: measures[1].clone(),
                print_start: (region.print_start != derived_start).then_some(region.print_start),
                repeat_wings: wings,
                color: None,
                size: None,
            },
        );
    }
    out.origins.push(
        &mut routes.repeat,
        "/music/routes/repeat",
        Repeat {
            id: None,
            measures,
            signs: None,
            rounds,
            endings: (!endings.is_empty()).then_some(endings),
        },
        |_| None,
        region.source,
    );
    Ok(())
}

pub(super) fn address(
    pos: Position,
    lengths: &[Rational],
    measures: &mut [Measure],
    names: &names::SourceNames<'_>,
) -> String {
    if lengths.get(pos.bar) == Some(&pos.at) {
        let id = measures[pos.bar]
            .id
            .get_or_insert_with(|| measure_name(pos.bar, names));
        format!("{id}@end")
    } else {
        pos.address(measures, names)
    }
}
