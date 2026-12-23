use crate::codes::*;
use crate::xml::{self, at, child, children, elements, number, value, Result};
use crate::{ImportOptions, PageTextsFromMetadata, SourceWithoutBeams};
use mujson_core::codes::RESOURCE_LIMIT;
use mujson_core::schema::*;
use mujson_core::{Diagnostic, Meter, Rational, FORMAT_VERSION};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

mod accidentals;
mod beams;
mod context;
mod directions;
mod doubles;
mod dynamics;
mod harmony;
mod names;
mod notation;
mod point;
mod presentation;
pub(crate) use presentation::word_attribute;
mod rhythm;
mod rounding;
mod routes;
pub(crate) mod source;

type Xml<'a, 'i> = Node<'a, 'i>;

const MAX_PARTS: usize = 256;
const MAX_MEASURES: usize = 16_384;
const MAX_NOTES: usize = 262_144;
const MAX_STAVES: u16 = 256;

fn staff(part: &str, index: u16, names: &names::SourceNames<'_>) -> String {
    names.generated(format!("{part}-s{index}"))
}

fn measure_name(index: usize, names: &names::SourceNames<'_>) -> String {
    names.generated(format!("xml-m{}", index + 1))
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Position {
    pub(super) bar: usize,
    pub(super) at: Rational,
}

impl Position {
    fn address(self, measures: &mut [Measure], names: &names::SourceNames<'_>) -> String {
        let id = measures[self.bar]
            .id
            .get_or_insert_with(|| measure_name(self.bar, names));
        if self.at == Rational::ZERO {
            id.clone()
        } else {
            format!("{id}@{}", self.at)
        }
    }
}

fn local(offset: Rational) -> Option<String> {
    (offset != Rational::ZERO).then(|| offset.to_string())
}

#[derive(Default)]
struct Output {
    measures: Vec<Measure>,
    lengths: Vec<Rational>,
    appearance: Appearance,
    spans: Spans,
    notices: Vec<Diagnostic>,
    origins: source::Origins,
    measured_tremolo_heads: BTreeSet<usize>,
    route_joins: BTreeMap<Position, BTreeSet<Position>>,
    route_visits: Vec<mujson_core::Visit>,
    lyrics: Vec<(String, Vec<LyricLine>)>,
    words_candidates: Vec<crate::notices::WordsCandidate>,
    multi_rest_claims: Vec<crate::notices::multi_rests::Claim>,
    dropped_analysis_labels: usize,
    source_overlaps: BTreeMap<usize, BTreeSet<usize>>,
    direction_y: BTreeMap<String, f64>,
    ornament_sources: OrnamentSources,
    accidental_claims: accidentals::Claims,
}

impl Output {
    fn resolve_head_aliases(&mut self, names: &names::SourceNames<'_>) {
        if !names.has_adopted() {
            return;
        }
        macro_rules! rename_styles {
            ($($table:ident),+) => {$(
                for row in self.appearance.$table.iter_mut().flatten() {
                    names.resolve_adopted(&mut row.of);
                }
            )+};
        }
        rename_styles!(dot, event, mark, notehead, ornament_accidental, position);
        for row in self.spans.tremolo.iter_mut().flatten() {
            names.resolve_adopted(&mut row.from);
        }
    }
}

fn push<T>(rows: &mut Option<Vec<T>>, row: T) {
    rows.get_or_insert_with(Vec::new).push(row);
}

pub(super) struct BuiltScore<'a> {
    pub document: Document,
    pub notices: Vec<Diagnostic>,
    pub origins: source::Origins,
    pub accidentals: accidentals::Claims,
    pub names: names::SourceNames<'a>,
    pub direction_y: BTreeMap<String, f64>,
    pub ornament_sources: OrnamentSources,
    pub source_overlaps: BTreeMap<usize, BTreeSet<usize>>,
    pub multi_rest_claims: Vec<crate::notices::multi_rests::Claim>,
}

type OrnamentSources = BTreeMap<String, BTreeMap<String, usize>>;

fn source_direction_pins(
    score: &mujson_core::Score,
    heights: &BTreeMap<String, f64>,
) -> Vec<(String, u32)> {
    let mut pins = Vec::new();
    for group in mujson_core::interop::direction_stack_groups(score) {
        let coordinates: Option<Vec<_>> = group
            .members
            .iter()
            .map(|member| {
                let name = member.as_ref()?;
                let height = *heights.get(name)?;
                height
                    .is_finite()
                    .then_some((name, if group.below { -height } else { height }))
            })
            .collect();
        let Some(coordinates) = coordinates else {
            continue;
        };
        let mut order: Vec<_> = (0..coordinates.len()).collect();
        order.sort_by(|&a, &b| {
            coordinates[a]
                .1
                .partial_cmp(&coordinates[b].1)
                .expect("finite source coordinates")
        });
        pins.extend(
            mujson_core::interop::stacking_pins(&order)
                .map(|(index, rank)| (coordinates[index].0.clone(), rank)),
        );
    }
    pins
}

fn source_ornament_pins(
    score: &mujson_core::Score,
    ornaments: &OrnamentSources,
) -> Vec<(String, String, u32)> {
    let mut result = Vec::new();
    for group in mujson_core::interop::ornament_stack_groups(score) {
        let mut positions = BTreeMap::<_, Vec<_>>::new();
        for (index, row) in group.iter().enumerate() {
            if let Some((owner, kind)) = row {
                if let Some(source) = ornaments.get(owner).and_then(|kinds| kinds.get(kind)) {
                    positions.entry(owner).or_default().push((index, *source));
                }
            }
        }
        let mut ranks: Vec<_> = (0..group.len()).collect();
        for slots in positions.into_values() {
            let mut source = slots.clone();
            source.sort_by_key(|&(_, source)| source);
            for ((slot, _), (index, _)) in slots.into_iter().zip(source) {
                ranks[slot] = index;
            }
        }
        let mut pins: Vec<_> = mujson_core::interop::stacking_pins(&ranks).collect();
        if pins.iter().any(|&(index, _)| group[index].is_none()) {
            pins = ranks
                .into_iter()
                .enumerate()
                .filter_map(|(slot, index)| (slot != index).then_some((index, (slot + 1) as u32)))
                .collect();
        }
        for (index, rank) in pins {
            if let Some((owner, kind)) = &group[index] {
                result.push((owner.clone(), kind.clone(), rank));
            }
        }
    }
    result
}

pub(super) fn apply_appearance_order(
    read: mujson_core::Read,
    heights: &BTreeMap<String, f64>,
    ornaments: &OrnamentSources,
    origins: &mut source::Origins,
    root: Xml<'_, '_>,
) -> Result<mujson_core::Read> {
    let pins = if heights.len() < 2 {
        Vec::new()
    } else {
        source_direction_pins(&read.score, heights)
    };
    let mark_pins = if ornaments.is_empty() {
        Vec::new()
    } else {
        source_ornament_pins(&read.score, ornaments)
    };
    if pins.is_empty() && mark_pins.is_empty() {
        return Ok(read);
    }
    let mut document = read.score.document().clone();
    let appearance = document.appearance.get_or_insert_with(Appearance::default);
    let rows = appearance.direction.get_or_insert_with(Vec::new);
    let mut positions = rows
        .iter()
        .enumerate()
        .map(|(i, row)| (row.of.clone(), i))
        .collect::<BTreeMap<_, _>>();
    for (of, rank) in pins {
        if let Some(&i) = positions.get(&of) {
            rows[i].order = Some(rank);
        } else {
            positions.insert(of.clone(), rows.len());
            rows.push(DirectionStyle {
                of,
                order: Some(rank),
                alignment: None,
                bracketed: None,
                enclosure: None,
                language: None,
                placement: None,
                color: None,
                size: None,
                font: None,
            });
        }
    }
    if !mark_pins.is_empty() {
        let rows = appearance.mark.get_or_insert_with(Vec::new);
        let positions: BTreeMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| ((row.of.clone(), row.mark), index))
            .collect();
        for (of, kind, rank) in mark_pins {
            let kind = kind.parse().expect("core ornament kind");
            if let Some(&index) = positions.get(&(of.clone(), kind)) {
                rows[index].order = Some(rank);
            } else {
                let mut style = notation::mark_style(of, kind, None, None);
                style.order = Some(rank);
                rows.push(style);
            }
        }
    }
    origins.check(document, root)
}

/// Leaves out the values that the rules give anyway, and the names that the importer made only
/// for them. Returns how many values were left out.
pub(super) fn drop_derived(
    score: &mujson_core::Score,
    names: &names::SourceNames<'_>,
) -> (mujson_core::Score, usize) {
    let dropped = mujson_core::drop_derived(score).expect("an imported score declares standard/1");
    let made = |name: &str| !names.in_source(name);
    let score = mujson_core::interop::drop_lost_names(score, dropped.score, made);
    (score, dropped.count)
}

pub(super) fn build<'a>(root: Xml<'a, '_>, options: ImportOptions) -> Result<BuiltScore<'a>> {
    let source = ScoreSource::read(root)?;
    let mut output = Output {
        measures: vec![Measure::default(); source.count],
        ..Output::default()
    };
    crate::notices::soft_pedal_candidate(root, &mut output.notices);
    let source_names = names::SourceNames::read(root, &mut output);
    for (_, cells) in &source.parts {
        for (bar, &(header, _)) in cells.iter().enumerate() {
            output.origins.record(
                format!("/music/measures/{bar}"),
                source_names.authored(header),
                header,
            );
            if let Some(id) = source_names.authored(header) {
                output.measures[bar].id.get_or_insert_with(|| id.into());
            }
        }
    }
    let mut parts = Vec::new();
    let mut part_readers = Vec::new();
    let mut clocks = vec![BarClock::default(); source.count];
    let mut route_claims = Vec::new();
    let mut route_owners = Vec::new();
    let mut source_notes = 0;
    let source_has_beams = root.descendants().any(|node| node.has_tag_name("beam"));
    let source_measured_beams = source_has_beams
        && root.descendants().any(|node| {
            node.has_tag_name("tuplet")
                || node.has_tag_name("beam")
                    && node.parent_element().is_some_and(|note| {
                        note.has_tag_name("note") && child(note, "grace").is_none()
                    })
        });
    let single_part = source.parts.len() == 1;
    for (index, (declaration, cells)) in source.parts.into_iter().enumerate() {
        let id = source_names.authored(declaration).map_or_else(
            || source_names.generated(format!("P{}", index + 1)),
            str::to_owned,
        );
        output
            .origins
            .record(format!("/music/parts/{index}"), Some(&id), declaration);
        let mut reader = PartReader::new(
            &id,
            index,
            options,
            (source_has_beams, source_measured_beams),
            single_part,
            &source_names,
        );
        for detail in cells
            .iter()
            .flat_map(|&(_, content)| children(content, "attributes"))
            .flat_map(|group| children(group, "staff-details"))
        {
            let index = context::staff_number(detail, detail.attribute("number"))?;
            if value(detail, "staff-type") == Some("ossia") {
                reader.ossia_staves.insert(index);
            }
            if detail.attribute("print-object") == Some("no")
                && child(detail, "staff-size").is_some()
            {
                reader.cutaway_staves.insert(index);
            }
        }
        let owner = if root.has_tag_name("score-partwise") {
            cells[0].0.parent_element().expect("partwise measure owner")
        } else {
            cells[0].1
        };
        let mut part_cells = Vec::with_capacity(cells.len());
        for (bar, (header, content)) in cells.into_iter().enumerate() {
            let cell = reader.measure(header, content, bar, &mut output, &mut source_notes)?;
            clocks[bar].add(header, &cell)?;
            part_cells.push(cell);
        }
        crate::notices::part_defaults(owner, &reader, &mut output.notices);
        if reader.playable_cues != 0 {
            output.notices.push(Diagnostic {
                origin: mujson_core::DiagnosticOrigin::MusicXml,
                code: DISPLAY_CUES_AS_SMALL_NOTES,
                severity: mujson_core::Severity::Warning,
                pointer: String::new(),
                message: format!(
                    "The exporter encoded small playable notes as cue in a single-Part score: {}",
                    reader.playable_cues
                ),
                location: None,
            });
        }
        let name = presentation::part_name(declaration, &reader.id, &mut output)?;
        route_claims.push(std::mem::take(&mut reader.routes));
        route_owners.push(owner);
        part_readers.push((reader, name, part_cells));
    }
    let lengths = assign_measure_lengths(root, &clocks, &mut output.measures)?;
    let routes = routes::build(
        route_claims,
        &route_owners,
        &lengths,
        &source_names,
        &mut output,
    )?;
    if let Some(routes) = &routes {
        let reading = mujson_core::interop::authored_reading(&output.measures, routes)
            .map_err(|error| output.origins.source_error(error, root))?;
        for connection in reading.visits().windows(2) {
            let from = Position {
                bar: connection[0].measure,
                at: connection[0].to,
            };
            let to = Position {
                bar: connection[1].measure,
                at: connection[1].from,
            };
            output.route_joins.entry(from).or_default().insert(to);
        }
        output.route_visits = reading.into_visits();
    }
    output.lengths = lengths;
    if part_readers.iter().all(|(reader, _, _)| reader.multi_rest) {
        output.appearance.global = Some(GlobalStyle {
            stem_policy: None,
            beam_policy: None,
            harmony_style: None,
            tuplet_bracket_shape: None,
            pedal_style: None,
            pedal_print_release: None,
            multi_rest: Some(MultiRestPolicy::Condense),
        });
        for (reader, _, _) in &mut part_readers {
            reader.multi_rest = false;
        }
    }
    for (reader, name, part_cells) in part_readers {
        parts.push(reader.finish(name, part_cells, &mut output)?);
    }
    for (bar, clock) in clocks.iter().enumerate() {
        if !clock.printed_meter.iter().any(|&printed| printed) {
            continue;
        }
        for (part, printed) in parts.iter().zip(&clock.printed_meter) {
            if !printed {
                let of = output.measures[bar]
                    .id
                    .get_or_insert_with(|| measure_name(bar, &source_names))
                    .clone();
                push(
                    &mut output.appearance.time_form,
                    TimeFormStyle {
                        of,
                        scope: part.id.clone(),
                        form: Some(TimeForm::Name(TimeFormName::None)),
                        alignment: None,
                        language: None,
                        color: None,
                        size: None,
                        font: None,
                    },
                );
            }
        }
    }
    output.resolve_head_aliases(&source_names);
    context::merge_keys(&parts, &mut output);
    context::merge_part_copies(&parts, &mut output);
    context::part_groups(source.list, &parts, &mut output);
    let lengths = std::mem::take(&mut output.lengths);
    assign_measure_numbers(
        root,
        &clocks,
        &lengths,
        &mut output.measures,
        routes.as_ref(),
    )?;
    crate::notices::printed_candidates(
        std::mem::take(&mut output.words_candidates),
        &lengths,
        &mut output.notices,
    );
    let metadata = metadata(root);
    let page_texts = if child(root, "credit").is_some() {
        let credits = presentation::page_credits(root, &source_names, &mut output)?;
        (!credits.is_empty()).then_some(credits)
    } else {
        page_texts(&metadata, options)
    };
    let mut document = Document {
        format_version: FORMAT_VERSION,
        derivation_rules: "standard/1".into(),
        metadata: (metadata != Metadata::default()).then_some(metadata),
        page_texts,
        music: Music {
            parts,
            measures: output.measures,
            spans: (output.spans != Spans::default()).then_some(output.spans),
            routes,
            omissions: None,
        },
        appearance: (output.appearance != Appearance::default()).then_some(output.appearance),
        lyrics: (!output.lyrics.is_empty()).then_some(NamedRows(output.lyrics)),
    };
    doubles::merge(
        &mut document,
        root,
        &source_names,
        &mut output.origins,
        &mut output.notices,
    );
    if output.dropped_analysis_labels != 0 {
        output.notices.push(Diagnostic {
            origin: mujson_core::DiagnosticOrigin::MusicXml,
            code: MUSICXML_ANALYSIS_LABELS_DROPPED,
            severity: mujson_core::Severity::Info,
            pointer: String::new(),
            message: format!(
                "Omitted {} harmonic analysis labels",
                output.dropped_analysis_labels
            ),
            location: None,
        });
    }
    crate::notices::score_defaults(root, &mut output.notices);
    Ok(BuiltScore {
        document,
        notices: output.notices,
        origins: output.origins,
        direction_y: output.direction_y,
        ornament_sources: output.ornament_sources,
        source_overlaps: output.source_overlaps,
        multi_rest_claims: output.multi_rest_claims,
        accidentals: output.accidental_claims,
        names: source_names,
    })
}

type CellNodes<'a, 'i> = Vec<(Xml<'a, 'i>, Xml<'a, 'i>)>;

struct ScoreSource<'a, 'i> {
    list: Xml<'a, 'i>,
    parts: Vec<(Xml<'a, 'i>, CellNodes<'a, 'i>)>,
    count: usize,
}

impl<'a, 'i> ScoreSource<'a, 'i> {
    fn read(root: Xml<'a, 'i>) -> Result<Self> {
        let partwise = root.has_tag_name("score-partwise");
        if !partwise && !root.has_tag_name("score-timewise") {
            return Err(at(
                root,
                UNSUPPORTED_MUSICXML_FORMAT,
                "Expected a partwise or timewise score",
            ));
        }
        if !matches!(
            root.attribute("version"),
            None | Some("1.0" | "1.1" | "2.0" | "3.0" | "3.1" | "4.0")
        ) {
            return Err(at(
                root,
                UNSUPPORTED_MUSICXML_VERSION,
                "Supported versions are 1.0 through 4.0",
            ));
        }
        let list = xml::required(root, "part-list")?;
        let declarations: Vec<_> = children(list, "score-part").collect();
        if declarations.len() > MAX_PARTS {
            return Err(at(list, RESOURCE_LIMIT, "Too many Part declarations"));
        }
        if declarations.is_empty() {
            return Err(at(list, INVALID_MUSICXML_PART, "Invalid number of Parts"));
        }
        let mut ids = BTreeSet::new();
        for declaration in &declarations {
            if !declaration
                .attribute("id")
                .is_some_and(|id| !id.is_empty() && ids.insert(id))
            {
                return Err(at(
                    *declaration,
                    INVALID_MUSICXML_PART,
                    "Expected a unique Part ID",
                ));
            }
        }
        let mut parts: Vec<_> = declarations
            .into_iter()
            .map(|row| (row, Vec::new()))
            .collect();
        if partwise {
            Self::match_parts(root, &parts)?;
            for ((_, cells), part) in parts.iter_mut().zip(children(root, "part")) {
                cells.extend(children(part, "measure").map(|bar| (bar, bar)));
            }
        } else {
            for bar in children(root, "measure") {
                Self::match_parts(bar, &parts)?;
                for ((_, cells), content) in parts.iter_mut().zip(children(bar, "part")) {
                    cells.push((bar, content));
                }
            }
        }
        let count = parts[0].1.len();
        if parts.iter().any(|(_, cells)| cells.len() != count) {
            return Err(at(
                root,
                INCONSISTENT_PART_MEASURES,
                "Parts must share the same measures",
            ));
        }
        if count > MAX_MEASURES {
            return Err(at(root, RESOURCE_LIMIT, "Too many measures"));
        }
        if count == 0 {
            return Err(at(
                root,
                INVALID_MUSICXML_MEASURE,
                "Invalid number of measures",
            ));
        }
        Ok(Self { list, parts, count })
    }

    fn match_parts(parent: Xml<'a, 'i>, parts: &[(Xml<'a, 'i>, CellNodes<'a, 'i>)]) -> Result<()> {
        let mut rows = children(parent, "part");
        for (declaration, _) in parts {
            let part = rows.next().ok_or_else(|| {
                at(
                    parent,
                    INVALID_MUSICXML_PART,
                    "Part is missing from the score",
                )
            })?;
            if part.attribute("id") != declaration.attribute("id") {
                return Err(at(
                    part,
                    INVALID_MUSICXML_PART,
                    "Parts must match part-list order",
                ));
            }
        }
        if let Some(extra) = rows.next() {
            return Err(at(extra, INVALID_MUSICXML_PART, "Unexpected Part"));
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
struct BarClock {
    number: Option<String>,
    text: Option<String>,
    implicit: bool,
    meter: Option<Meter>,
    printed_meter: Vec<bool>,
    used: Rational,
    measure_rest: Option<Rational>,
}

impl BarClock {
    fn add(&mut self, header: Xml<'_, '_>, cell: &rhythm::Cell<'_, '_>) -> Result<()> {
        let number = header
            .attribute("number")
            .filter(|number| !number.trim().is_empty())
            .ok_or_else(|| {
                at(
                    header,
                    INVALID_MUSICXML_MEASURE,
                    "Measure requires a nonempty number label",
                )
            })?;
        if self.number.as_deref().is_some_and(|old| old != number) {
            return Err(at(
                header,
                INCONSISTENT_PART_MEASURES,
                "Measures disagree on numbering",
            ));
        }
        self.number = Some(number.to_owned());
        self.text = header.attribute("text").map(xml::text);
        self.implicit |= header.attribute("implicit") == Some("yes");
        if cell.meter.is_none() {
            return Err(at(
                header,
                INVALID_MUSICXML_METER,
                "Part must establish a time signature or senza-misura",
            ));
        }
        if self
            .meter
            .as_ref()
            .zip(cell.meter.as_ref())
            .is_some_and(|(previous, meter)| previous != meter)
        {
            return Err(at(
                header,
                UNSUPPORTED_MUSICXML_NON_ALIGNED_METER,
                "Parts have different actual measure extents or nominal meters; an overfull cadenza in one Part and nominal rests in another require an explicit shared measure interval",
            ));
        }
        if let Some(nominal) = cell.meter.as_ref().and_then(Meter::nominal_length) {
            if self.meter.is_some() && self.used != cell.used && self.used.max(cell.used) > nominal
            {
                return Err(at(
                    header,
                    INCONSISTENT_PART_MEASURES,
                    "Part lengths disagree on a measure that exceeds its nominal meter",
                ));
            }
        }
        if let Some(meter) = &cell.meter {
            self.meter = Some(meter.clone());
        }
        self.printed_meter.push(cell.printed_meter);
        self.used = self.used.max(cell.used);
        if let Some(duration) = cell.measure_rest {
            self.measure_rest = Some(self.measure_rest.unwrap_or(duration).max(duration));
        }
        Ok(())
    }
}

fn assign_measure_lengths(
    root: Xml<'_, '_>,
    clocks: &[BarClock],
    measures: &mut [Measure],
) -> Result<Vec<Rational>> {
    let mut lengths = Vec::with_capacity(clocks.len());
    for (index, (clock, row)) in clocks.iter().zip(measures).enumerate() {
        let meter = clock.meter.as_ref().ok_or_else(|| {
            at(
                root,
                INVALID_MUSICXML_METER,
                "The first measure must establish a meter",
            )
        })?;
        let nominal = meter.nominal_length();
        let length = clock.measure_rest.unwrap_or_default().max(clock.used);
        if length == Rational::ZERO {
            return Err(at(
                root,
                INVALID_MUSICXML_MEASURE,
                "A measure must contain positive musical time",
            ));
        }
        if index == 0
            || clock.printed_meter.iter().any(|&printed| printed)
            || clocks[index - 1].meter.as_ref() != Some(meter)
        {
            row.time = Some(meter.to_string());
        }
        if Some(length) != nominal {
            row.length = Some(length.to_string());
        }
        lengths.push(length);
    }
    Ok(lengths)
}

fn assign_measure_numbers(
    root: Xml<'_, '_>,
    clocks: &[BarClock],
    lengths: &[Rational],
    measures: &mut [Measure],
    routes: Option<&Routes>,
) -> Result<()> {
    let short = |index: usize| {
        clocks[index]
            .meter
            .as_ref()
            .and_then(Meter::nominal_length)
            .is_some_and(|nominal| lengths[index] < nominal)
    };
    let pairs = if (0..clocks.len())
        .filter(|&index| short(index))
        .take(2)
        .count()
        == 2
    {
        mujson_core::interop::authored_short_measure_pairs(measures, routes).map_err(
            |diagnostic| crate::ImportError::from(mujson_core::Refusal::from(diagnostic)),
        )?
    } else {
        BTreeSet::new()
    };
    let left: BTreeSet<_> = pairs.iter().map(|&(left, _)| left).collect();
    let right: BTreeSet<_> = pairs.iter().map(|&(_, right)| right).collect();
    let mut numbering = mujson_core::interop::MeasureNumbering::default();
    for (index, (clock, row)) in clocks.iter().zip(measures).enumerate() {
        let closing = left.contains(&index);
        let right_aligned = short(index) && !closing && (index == 0 || right.contains(&index));
        row.align = right_aligned.then_some(MeasureAlignment::Right);
        row.text = clock.text.clone();
        let source = clock.number.as_deref().expect("required in BarClock");
        let unnumbered = source
            .strip_prefix('X')
            .is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_digit()));
        row.numbered = (clock.implicit || unnumbered).then_some(false);
        if !unnumbered {
            if let Ok(number) = source.trim().parse::<i64>() {
                if number != numbering.predicted(row, None) {
                    if row.numbered.is_none()
                        && number == numbering.predicted(row, Some(right_aligned))
                    {
                        row.numbered = Some(right_aligned);
                    } else {
                        row.number_from = Some(i32::try_from(number).map_err(|_| {
                            at(
                                root,
                                INVALID_MEASURE_NUMBER,
                                "Measure numbering restart is out of range",
                            )
                        })?);
                    }
                }
            } else if row
                .text
                .as_ref()
                .is_some_and(|text| *text != xml::text(source))
            {
                return Err(at(
                    root,
                    CONFLICTING_MEASURE_LABEL,
                    "Source number conflicts with printed measure text",
                ));
            } else {
                row.text = Some(xml::text(source));
            }
        }
        numbering.advance(row);
    }
    Ok(())
}

pub(super) struct PartReader<'a, 'i, 'names> {
    part_index: usize,
    id: String,
    options: ImportOptions,
    source_has_beams: bool,
    source_measured_beams: bool,
    single_part: bool,
    playable_cues: usize,
    lost_lyrics: Vec<(Position, &'a str, Xml<'a, 'i>)>,
    staves: u16,
    divisions: u32,
    meter: Option<Meter>,
    transpose: (i16, i16),
    ordinal: usize,
    grace_ordinal: usize,
    source_names: &'names names::SourceNames<'a>,
    clefs_seen: BTreeSet<u16>,
    ossia_staves: BTreeSet<u16>,
    cutaway_staves: BTreeSet<u16>,
    dynamic_claims: directions::DynamicClaims<'a, 'i>,
    voice_dynamics: Vec<directions::VoiceDynamic<'a>>,
    direction_ordinal: usize,
    pub(super) default_scope: bool,
    pub(super) default_staff: bool,
    pub(super) default_voice: bool,
    multi_rest: bool,
    source_voice_order: BTreeMap<&'a str, usize>,
    hidden_tuplet_voices: BTreeMap<&'a str, u16>,
    source_fifths: BTreeMap<u16, i8>,
    shared_stems: BTreeSet<usize>,
    names: BTreeSet<usize>,
    relations: notation::Relations<'a, 'i>,
    routes: routes::Claims<'a, 'i>,
    direction_lines: directions::Lines<'a, 'i>,
}

#[derive(Default)]
struct HomeStaff {
    first: Option<(usize, u16)>,
    by_staff: BTreeMap<u16, (usize, usize)>,
}

impl HomeStaff {
    fn register(&mut self, head: &rhythm::SourceHead<'_, '_>) {
        let source = head.serial();
        self.first = self.first.into_iter().chain([(source, head.staff)]).min();
        if mujson_core::NoteKind::of(&head.head.note) != mujson_core::NoteKind::Rest {
            let (count, first) = self.by_staff.entry(head.staff).or_insert((0, source));
            *count += 1;
            *first = (*first).min(source);
        }
    }

    fn choose(&self, option: crate::VoiceHomeStaff) -> u16 {
        let first = self
            .by_staff
            .iter()
            .min_by_key(|(_, (_, source))| *source)
            .map_or_else(
                || self.first.expect("visible voice has a head").1,
                |(&staff, _)| staff,
            );
        if option == crate::VoiceHomeStaff::Majority {
            let maximum = self
                .by_staff
                .values()
                .map(|(count, _)| *count)
                .max()
                .unwrap_or_default();
            let mut busiest = self
                .by_staff
                .iter()
                .filter(|(_, (count, _))| *count == maximum);
            if let (Some((&staff, _)), None) = (busiest.next(), busiest.next()) {
                return staff;
            }
        }
        first
    }
}

impl<'a, 'i, 'names> PartReader<'a, 'i, 'names> {
    fn new(
        id: &str,
        part_index: usize,
        options: ImportOptions,
        (source_has_beams, source_measured_beams): (bool, bool),
        single_part: bool,
        source_names: &'names names::SourceNames<'a>,
    ) -> Self {
        Self {
            id: id.into(),
            part_index,
            options,
            source_has_beams,
            source_measured_beams,
            single_part,
            playable_cues: 0,
            lost_lyrics: Vec::new(),
            staves: 1,
            divisions: 0,
            meter: None,
            transpose: (0, 0),
            ordinal: 0,
            grace_ordinal: 0,
            source_names,
            clefs_seen: BTreeSet::new(),
            ossia_staves: BTreeSet::new(),
            cutaway_staves: BTreeSet::new(),
            dynamic_claims: directions::DynamicClaims::default(),
            voice_dynamics: Vec::new(),
            direction_ordinal: 0,
            default_scope: false,
            default_staff: false,
            default_voice: false,
            multi_rest: false,
            source_voice_order: BTreeMap::new(),
            hidden_tuplet_voices: BTreeMap::new(),
            source_fifths: BTreeMap::new(),
            shared_stems: BTreeSet::new(),
            names: BTreeSet::new(),
            relations: notation::Relations::default(),
            routes: routes::Claims::default(),
            direction_lines: directions::Lines::default(),
        }
    }

    fn finish(
        mut self,
        name: Option<PartName>,
        mut cells: Vec<rhythm::Cell<'a, 'i>>,
        out: &mut Output,
    ) -> Result<Part> {
        rhythm::attach_boundary_graces(&mut cells, &self, out)?;
        rhythm::finish_shared_stems(&cells, &mut self, out)?;
        rhythm::finish_fingerings(&mut cells, &mut self, out)?;
        rhythm::report_directions_in_grace_runs(&cells, &mut out.notices);
        rhythm::report_optional_material(&cells, self.part_index, out);
        let grace_cuts = rhythm::grace_cuts(&cells)?;
        std::mem::take(&mut self.relations).finish(
            &self.id,
            self.source_names,
            &mut self.names,
            &grace_cuts,
            &self.direction_lines,
            out,
        )?;
        std::mem::take(&mut self.direction_lines).finish(
            &self.id,
            self.staves,
            self.source_names,
            out,
        )?;
        let mut voices = Vec::new();
        let mut homes = BTreeMap::new();
        let mut source_voices: Vec<_> = self.source_voice_order.iter().collect();
        source_voices.sort_by_key(|(_, source)| *source);
        let voice_homes = rhythm::voice_homes(&cells);
        for (index, (source, &offset)) in source_voices.into_iter().enumerate() {
            let Some(home) = voice_homes.get(source) else {
                if let Some(&staff) = self.hidden_tuplet_voices.get(source) {
                    voices.push(Voice {
                        id: None,
                        staff: self::staff(&self.id, staff, self.source_names),
                    });
                }
                continue;
            };
            let id = self
                .source_names
                .generated(format!("{}-v{}", self.id, index + 1));
            let staff = home.choose(self.options.voice_home_staff);
            homes.insert(*source, (id.clone(), staff));
            out.origins.record_offset(
                format!("/music/parts/{}/voices/{}", self.part_index, voices.len()),
                Some(&id),
                offset,
            );
            voices.push(Voice {
                id: Some(id),
                staff: self::staff(&self.id, staff, self.source_names),
            });
        }
        if voices.is_empty() {
            voices.push(Voice {
                id: None,
                staff: self::staff(&self.id, 1, self.source_names),
            });
        }
        self.finish_voice_dynamics(&homes, out);
        let disable_beams = !self.source_has_beams
            && self.options.source_without_beams == SourceWithoutBeams::Literal;
        if disable_beams || self.multi_rest {
            push(
                &mut out.appearance.part,
                PartStyle {
                    of: self.id.clone(),
                    beam_policy: disable_beams.then_some(BeamPolicy::None),
                    stem_policy: None,
                    harmony_style: None,
                    tuplet_bracket_shape: None,
                    pedal_style: None,
                    pedal_print_release: None,
                    multi_rest: self.multi_rest.then_some(MultiRestPolicy::Condense),
                },
            );
        }
        let mut lyric_lines = notation::Lyrics::default();
        for &(at, voice, row) in &self.lost_lyrics {
            lyric_lines.mark_loss(row, at, voice);
        }
        let mut lanes = BTreeMap::new();
        for (bar, cell) in cells.into_iter().enumerate() {
            cell.emit(bar, &self, &homes, &mut lanes, &mut lyric_lines, out)?;
        }
        for lane in lanes.into_values() {
            lane.finish()?;
        }
        lyric_lines.finish(&self.id, &homes, out)?;
        let staves = (1..=self.staves)
            .map(|index| Staff {
                id: Some(staff(&self.id, index, self.source_names)),
            })
            .collect();
        Ok(Part {
            id: Some(self.id),
            name,
            staves,
            ossia: None,
            voices,
        })
    }
}

fn metadata(root: Xml<'_, '_>) -> Metadata {
    let identification = child(root, "identification");
    let work = child(root, "work");
    let text = |node, key| {
        child(node, key)
            .and_then(|row| row.text())
            .map(str::to_owned)
    };
    Metadata {
        title: work.and_then(|node| text(node, "work-title")),
        work_number: work.and_then(|node| text(node, "work-number")),
        movement_title: text(root, "movement-title"),
        movement_number: text(root, "movement-number"),
        opus: work
            .and_then(|node| child(node, "opus"))
            .and_then(|row| row.attribute(("http://www.w3.org/1999/xlink", "href")))
            .map(str::to_owned),
        remarks: identification
            .and_then(|node| child(node, "miscellaneous"))
            .and_then(|node| {
                let remarks = children(node, "miscellaneous-field")
                    .filter(|row| row.attribute("name") == Some("notes"))
                    .filter_map(|row| row.text())
                    .filter(|raw| !raw.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                (!remarks.is_empty()).then_some(remarks)
            }),
        source: identification.and_then(|node| text(node, "source")),
        creators: identification.and_then(|node| {
            let rows: Vec<_> = children(node, "creator")
                .filter_map(|row| {
                    row.text().map(|text| Creator {
                        role: row.attribute("type").map(str::to_owned),
                        text: text.into(),
                    })
                })
                .collect();
            (!rows.is_empty()).then_some(rows)
        }),
        rights: identification.and_then(|node| {
            let rows: Vec<_> = children(node, "rights")
                .filter_map(|row| {
                    row.text().map(|text| Rights {
                        kind: row.attribute("type").map(str::to_owned),
                        text: text.into(),
                    })
                })
                .collect();
            (!rows.is_empty()).then_some(rows)
        }),
    }
}

fn page_texts(metadata: &Metadata, options: ImportOptions) -> Option<Vec<PageText>> {
    if options.page_texts_from_metadata == PageTextsFromMetadata::No {
        return None;
    }
    let mut rows = Vec::new();
    let nonblank = |text: &&String| !mujson_core::blank_printed_text(text);
    if let Some(title) = metadata
        .movement_title
        .as_ref()
        .filter(nonblank)
        .or_else(|| metadata.title.as_ref().filter(nonblank))
    {
        rows.push(PageText {
            id: None,
            role: PageRole::Title,
            text: xml::text(title),
        });
    }
    if let Some((movement, work)) = metadata
        .movement_title
        .as_ref()
        .zip(metadata.title.as_ref())
    {
        if nonblank(&movement) && nonblank(&work) && movement.trim() != work.trim() {
            rows.push(PageText {
                id: None,
                role: PageRole::Subtitle,
                text: xml::text(work),
            });
        }
    }
    for creator in metadata.creators.iter().flatten() {
        let role = creator
            .role
            .as_ref()
            .map(|role| role.trim().to_ascii_lowercase());
        if let Some(role @ ("composer" | "lyricist")) =
            role.as_deref().filter(|_| nonblank(&&creator.text))
        {
            rows.push(PageText {
                id: None,
                role: role.parse().expect("supported page-text role"),
                text: xml::text(&creator.text),
            });
        }
    }
    (!rows.is_empty()).then_some(rows)
}
