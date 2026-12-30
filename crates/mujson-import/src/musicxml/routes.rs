pub(super) use super::navigation::address;
use super::navigation::*;
use super::*;
use mujson_core::codes::*;

const REPEAT: &str = INVALID_MUSICXML_REPEAT;
const ENDING: &str = INVALID_MUSICXML_ENDING;

use crate::common::words::Navigation;
impl Navigation {
    const ATTRIBUTES: [(&'static str, Self); 6] = [
        ("segno", Self::Segno),
        ("coda", Self::Coda),
        ("dacapo", Self::DaCapo),
        ("dalsegno", Self::DalSegno),
        ("fine", Self::Fine),
        ("tocoda", Self::ToCoda),
    ];

    pub(crate) fn target(self) -> bool {
        matches!(self, Self::Segno | Self::Coda)
    }

    pub(crate) fn spelling(self) -> &'static str {
        Self::ATTRIBUTES
            .iter()
            .find(|(_, kind)| *kind == self)
            .expect("known rule")
            .0
    }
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

use crate::common::words::inscription_rule;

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
                    counted: row.has_attribute("times"),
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
                        UNPRINTED_ENDING,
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
            out.notices.push(crate::common::notices::measure_notice(
                end,
                IMPLIED_ENDING_END,
                "This ending has no closing sign. Extended it to the end of the score",
            ));
        }
    }
    let closed = whole_endings(closed, &ranges, &mut out.notices);
    attach_endings(source_number, closed, &mut ranges)?;
    align(REPEAT, &mut ranges)?;
    let mut routes = Routes::default();
    let mut implied_reported = BTreeSet::new();
    let mut defaults_reported = BTreeSet::new();
    for range in ranges.into_iter().filter(|range| !range.replaced) {
        for &part in &repeat_parts[&source_closes[&range.source.range().start]] {
            if !ending_parts.is_empty() && !ending_parts.contains(&part) {
                continue;
            }
            if !range.print_start && implied_reported.insert(part) {
                out.notices.push(crate::common::notices::measure_notice(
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
        let wings = range
            .source
            .attribute("winged")
            .filter(|raw| *raw != "none")
            .map(|raw| raw.replace('-', "_"));
        emit_repeat(
            range,
            &mut routes,
            &mut plan(out),
            names,
            wings,
            ending_style,
        )?;
    }
    controls.sort_by_key(|row| row.pos);
    merged_ordinals.sort_unstable();
    for (index, row) in controls.iter_mut().enumerate() {
        let source = row.node.range().start;
        let earlier_repeats = repeat_closes.partition_point(|&cut| cut < (row.pos.bar, source));
        let earlier_reprints = merged_ordinals.partition_point(|&cut| cut < (row.pos, source));
        row.ordinal = index + 1 + earlier_repeats + earlier_reprints;
    }
    resolve(
        &controls,
        lengths,
        names,
        &mut plan(out),
        routes,
        |row, id| row.style(|| id),
    )
}

fn source_number(node: Xml<'_, '_>, index: usize) -> String {
    node.ancestors()
        .find(|row| row.has_tag_name("part"))
        .and_then(|part| children(part, "measure").nth(index)?.attribute("number"))
        .map_or_else(|| (index + 1).to_string(), str::to_owned)
}

fn plan(out: &mut Output) -> Plan<'_> {
    Plan {
        last_pass:
            "A repeat goes back where this jump stands, and the source does not say on which \
                     pass the jump is taken (its sound element has no time-only). As is usual in \
                     print, it is taken after the last pass",
        wrong_pass: "The time-only attribute in the playback instructions lists the wrong passes \
                     for this jump. Match them to the passes on which it is taken",
        exit_code: UNVERIFIED_MUSICXML_ROUTE_EXIT,
        exit_help: "List the passes in the \
             time-only attribute of the sound element",
        measures: &mut out.measures,
        appearance: &mut out.appearance,
        origins: &mut out.origins,
        notices: &mut out.notices,
    }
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

fn ending_style(
    ending: &EndingClaim<'_, '_>,
    of: &str,
    look: &mut Appearance,
) -> Result<Option<String>> {
    let node = ending.source;
    let text = node.text().map(xml::text).filter(|label| !label.is_empty());
    if let Some(finish) = ending.finish.filter(|_| !xml::hidden(node)) {
        push(
            &mut look.ending,
            EndingStyle {
                of: of.to_owned(),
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
    Ok(text)
}
