//! MusicXML parts and voice streams.
use crate::codes::*;
use crate::common::{
    self, copies, doubles, local, names,
    names::{measure_name, part_name, staff, voice_name},
    navigation, page_texts,
    positions::{assign_measure_numbers, BarNumber},
    push, source, Position, Xml, MAX_MEASURES, MAX_NOTES, MAX_PARTS, MAX_STAVES,
};
use crate::xml::{self, at, child, children, elements, number, value, Result};
use crate::{ImportOptions, SourceWithoutBeams};
use mujson_core::codes::INVALID_ID;
use mujson_core::codes::RESOURCE_LIMIT;
use mujson_core::schema::*;
use mujson_core::{Diagnostic, Meter, Rational, FORMAT_VERSION};
use presentation::word_attribute;
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

mod accidentals;
mod admission;
mod beams;
mod context;
mod notices;

mod directions;

mod dynamics;
mod harmony;
mod hidden_notes;
mod lyrics;
mod meters;

mod notation;
mod percussion;
mod point;
mod presentation;

mod rhythm;
mod rounding;
mod routes;

mod tablature;

#[derive(Default)]
struct Output {
    shared: BTreeMap<usize, crate::common::playback::HeadLook>,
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
    words_candidates: Vec<notices::WordsCandidate>,
    multi_rest_claims: Vec<notices::multi_rests::Claim>,
    dropped_analysis_labels: usize,
    source_overlaps: BTreeMap<usize, BTreeSet<usize>>,
    direction_y: BTreeMap<String, f64>,
    ornament_sources: OrnamentSources,
    accidental_claims: accidentals::Claims,
}

impl<'a> names::SourceNames<'a> {
    fn read(root: Xml<'a, '_>, out: &mut Output) -> Self {
        let mut counts = BTreeMap::new();
        for node in root.descendants().filter(Node::is_element) {
            if matches!(
                node.tag_name().name(),
                "part" | "instrument" | "midi-instrument"
            ) {
                continue;
            }
            if let Some(id) = node.attribute("id") {
                if mujson_core::valid_record_name(id) {
                    *counts.entry(id).or_default() += 1;
                } else {
                    let mut notice =
                        xml::notice(node, INVALID_ID, "MuJSON cannot use this ID. Left it out");
                    notice.severity = mujson_core::Severity::Warning;
                    out.notices.push(notice);
                }
            }
        }
        Self::from_counts(counts)
    }
    fn merge_heads(
        &self,
        part: &str,
        prior: &mut rhythm::SourceHead<'a, '_>,
        other: Xml<'a, '_>,
        out: &mut Output,
    ) -> Result<()> {
        let first = prior.xml.attribute("id").or(prior.name.source);
        let source = self.merged(first, other.attribute("id")).ok_or_else(|| {
            at(
                other,
                INVALID_MUSICXML_CHORD,
                "The same notehead in this chord has two different IDs. Give it one ID",
            )
        })?;
        if let (None, Some(source)) = (prior.name.source, source) {
            let from = prior.name.resolve(part, self);
            self.adopt(&from, source);
            prior.name.source = Some(source);
            if let Some(rows) = out.ornament_sources.remove(&from) {
                out.ornament_sources.insert(source.into(), rows);
            }
        }
        Ok(())
    }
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
        rename_styles!(
            dot,
            event,
            mark,
            notehead,
            ornament_accidental,
            position,
            string
        );
        for row in self.spans.tremolo.iter_mut().flatten() {
            names.resolve_adopted(&mut row.from);
        }
    }
}

struct BuiltScore<'a> {
    pub document: Document,
    pub notices: Vec<Diagnostic>,
    pub origins: source::Origins,
    pub accidentals: accidentals::Claims,
    pub names: names::SourceNames<'a>,
    pub direction_y: BTreeMap<String, f64>,
    pub ornament_sources: OrnamentSources,
    pub source_overlaps: BTreeMap<usize, BTreeSet<usize>>,
    pub multi_rest_claims: Vec<notices::multi_rests::Claim>,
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

fn apply_appearance_order(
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

pub(super) fn read(
    root: Xml<'_, '_>,
    declared_version: Option<&str>,
    options: ImportOptions,
) -> Result<crate::Imported> {
    let (ink, mut omitted_signs) = hidden_notes::omit_signs(root)?;
    let ink = ink.as_deref().map(xml::parse).transpose()?;
    let root = ink.as_ref().map_or(root, |(doc, _)| doc.root_element());
    admission::check(root).map_err(|mut error| {
        notices::refused_source(root, &mut error, omitted_signs.clone());
        error
    })?;
    // A sign may move to a voice that comes first in the file. Reparse the
    // edited text so the voice reader sees the sign once, on the printed note.
    // The edits preserve line breaks so findings still point to the source lines.
    let mut shared = std::collections::BTreeMap::new();
    let (revised, mut hidden_notices) =
        hidden_notes::prepare(root, options.hidden_notes, &mut shared)?;
    hidden_notices.append(&mut omitted_signs);
    let revised = revised.as_deref().map(xml::parse).transpose()?;
    let root = revised.as_ref().map_or(root, |(doc, _)| doc.root_element());
    let BuiltScore {
        document,
        notices: mut source_notices,
        mut origins,
        accidentals,
        names,
        direction_y,
        ornament_sources,
        source_overlaps,
        multi_rest_claims,
    } = build(root, options, shared).map_err(|mut error| {
        notation::explain_ties(root, &mut error);
        notices::refused_source(root, &mut error, hidden_notices.clone());
        error
    })?;
    source_notices.extend(hidden_notices);
    if declared_version.is_some_and(|version| root.attribute("version") != Some(version)) {
        let mut notice = xml::notice(
            root,
            MUSICXML_VERSION_MISMATCH,
            "The MusicXML version on the DOCTYPE line differs from the one on the score. Kept the \
             version on the score",
        );
        notice.severity = mujson_core::Severity::Warning;
        notice.location = None;
        source_notices.push(notice);
    }
    let read = origins
        .check(document, root)
        .and_then(|read| accidentals.apply(read, &names, &mut source_notices, &mut origins, root))
        .and_then(|read| {
            apply_appearance_order(read, &direction_y, &ornament_sources, &mut origins, root)
        });
    let score = match read {
        Ok(read) => read.score,
        Err(mut error) => {
            notation::explain_ties(root, &mut error);
            notices::refused_source(root, &mut error, source_notices);
            return Err(error);
        }
    };
    notices::printed_reviews(root, &score, &source_overlaps, &mut source_notices);
    notices::routed_ties(&score, &origins, &mut source_notices);
    common::notices::short_measures(&score, &mut source_notices);
    notices::strophic_repeat(&score, &origins, root, &mut source_notices);
    notices::multi_rests::report(&score, &multi_rest_claims, &mut source_notices);
    crate::finish(score, options, &names, source_notices)
}

fn build<'a>(
    root: Xml<'a, '_>,
    options: ImportOptions,
    shared: BTreeMap<usize, crate::common::playback::HeadLook>,
) -> Result<BuiltScore<'a>> {
    let source = ScoreSource::read(root)?;
    let mut output = Output {
        measures: vec![Measure::default(); source.count],
        shared,
        ..Output::default()
    };
    notices::soft_pedal_candidate(root, &mut output.notices);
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
    let meters = meters::Meters::read(&source.parts, &mut output.notices)?;
    let mut parts = Vec::new();
    let mut part_readers = Vec::new();
    let mut clocks = vec![BarClock::default(); source.count];
    let mut route_claims = Vec::new();
    let mut route_owners = Vec::new();
    let mut source_notes = 0;
    let source_has_beams = root.descendants().any(|node| node.has_tag_name("beam"));
    let source_measured_beams = root.descendants().any(|node| {
        node.has_tag_name("beam")
            && node
                .parent_element()
                .is_some_and(|note| note.has_tag_name("note") && child(note, "grace").is_none())
    });
    let single_part = source.parts.len() == 1;
    for (index, (declaration, cells)) in source.parts.into_iter().enumerate() {
        let id = source_names
            .authored(declaration)
            .map_or_else(|| part_name(index, &source_names), str::to_owned);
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
            &meters,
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
        hidden_staves(&reader.id, &cells, &mut output.notices)?;
        let owner = if root.has_tag_name("score-partwise") {
            cells[0].0.parent_element().expect("partwise measure owner")
        } else {
            cells[0].1
        };
        reader.tablatures = tablature::Tablatures::read(&cells, &mut output)?;
        reader.percussion = percussion::Percussion::read(
            declaration,
            &cells,
            &reader.tablatures,
            &source_names,
            &mut output,
        )?;
        let mut part_cells = Vec::with_capacity(cells.len());
        for (bar, (header, content)) in cells.into_iter().enumerate() {
            let cell = reader.measure(header, content, bar, &mut output, &mut source_notes)?;
            clocks[bar].add(header, &cell)?;
            part_cells.push(cell);
        }
        notices::part_defaults(owner, &reader, &mut output.notices);
        if reader.playable_cues != 0 {
            output.notices.push(Diagnostic::new(
                DISPLAY_CUES_AS_SMALL_NOTES,
                mujson_core::Severity::Warning,
                "",
                format!(
                    "This score has one part. Kept {} notes marked as cues as small notes \
                         that sound",
                    reader.playable_cues
                ),
            ));
        }
        let name = presentation::part_name(declaration, &reader.id, &mut output)?;
        route_claims.push(std::mem::take(&mut reader.routes));
        route_owners.push(owner);
        part_readers.push((reader, name, part_cells));
    }
    let lengths = assign_measure_lengths(root, &clocks, &mut output.measures)?;
    let ids: Vec<_> = part_readers.iter().map(|(reader, ..)| &reader.id).collect();
    let unprinted = assign_meters(&clocks, &ids, &mut output.measures);
    for (_, _, cells) in &part_readers {
        for (cell, length) in cells.iter().zip(&lengths) {
            if let Some((_, rest)) = cell.overrun.filter(|(end, _)| end > length) {
                output.notices.push(xml::notice(
                    rest,
                    SOURCE_REPAIRED,
                    if hidden_notes::was_removed(rest) {
                        "This hidden note extends past the barline and nothing follows it. Shortened it \
                         to end at the barline"
                    } else {
                        "This hidden rest extends past the barline and nothing follows it. Shortened it \
                         to end at the barline"
                    },
                ));
            }
        }
    }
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
    for (bar, part) in unprinted {
        let of = output.measures[bar]
            .id
            .get_or_insert_with(|| measure_name(bar, &source_names))
            .clone();
        push(
            &mut output.appearance.time_form,
            TimeFormStyle {
                of,
                scope: parts[part].id.clone(),
                form: Some(TimeForm::Name(TimeFormName::None)),
                grouping: None,
                alignment: None,
                language: None,
                color: None,
                size: None,
                font: None,
            },
        );
    }
    output.resolve_head_aliases(&source_names);
    context::merge_keys(&parts, &mut output);
    context::merge_part_copies(&parts, &mut output);
    context::part_groups(source.list, &parts, &mut output);
    let lengths = std::mem::take(&mut output.lengths);
    musicxml_numbers(
        root,
        &clocks,
        &lengths,
        &source_names,
        routes.as_ref(),
        &mut output,
    )?;
    notices::printed_candidates(
        std::mem::take(&mut output.words_candidates),
        &lengths,
        &mut output.notices,
    );
    let metadata = metadata(root);
    let page_texts = if child(root, "credit").is_some() {
        let credits = presentation::page_credits(root, &source_names, &mut output)?;
        (!credits.is_empty()).then_some(credits)
    } else {
        let texts = page_texts(&metadata, options);
        if texts.is_some() {
            output.notices.push(xml::notice(
                root,
                PAGE_TEXT_FROM_METADATA,
                "The source prints no title or names of its own; they were taken from its metadata",
            ));
        }
        texts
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
        output.notices.push(Diagnostic::new(
            MUSICXML_ANALYSIS_LABELS_DROPPED,
            mujson_core::Severity::Info,
            "",
            format!(
                "Left out {} harmonic analysis labels",
                output.dropped_analysis_labels
            ),
        ));
    }
    notices::score_defaults(root, &mut output.notices);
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
                "Save this file as a partwise or timewise MusicXML score",
            ));
        }
        if !matches!(
            root.attribute("version"),
            None | Some("1.0" | "1.1" | "2.0" | "3.0" | "3.1" | "4.0")
        ) {
            return Err(at(
                root,
                UNSUPPORTED_MUSICXML_VERSION,
                "Use MusicXML version 1.0, 1.1, 2.0, 3.0, 3.1 or 4.0",
            ));
        }
        let list = xml::required(root, "part-list")?;
        let declarations: Vec<_> = children(list, "score-part").collect();
        if declarations.len() > MAX_PARTS {
            return Err(at(list, RESOURCE_LIMIT, "The file lists too many parts"));
        }
        if declarations.is_empty() {
            return Err(at(
                list,
                INVALID_MUSICXML_PART,
                "The list of parts is empty",
            ));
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
                    "Give every part in the list a nonempty ID of its own",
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
                "Give every part the same number of measures",
            ));
        }
        if count > MAX_MEASURES {
            return Err(at(
                root,
                RESOURCE_LIMIT,
                "This score has more measures than the importer can read",
            ));
        }
        if count == 0 {
            return Err(at(
                root,
                INVALID_MUSICXML_MEASURE,
                "This score has no measures",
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
                    "The list of parts names a part missing from the music",
                )
            })?;
            if part.attribute("id") != declaration.attribute("id") {
                return Err(at(
                    part,
                    INVALID_MUSICXML_PART,
                    "Arrange the parts in the order given in the list of parts",
                ));
            }
        }
        if let Some(extra) = rows.next() {
            return Err(at(
                extra,
                INVALID_MUSICXML_PART,
                "This part is missing from the list of parts",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
struct BarClock {
    number: Option<String>,
    text: Option<String>,
    implicit: bool,
    /// The common time signature.
    meter: Option<Meter>,
    /// Per part, its own time signature and whether it is printed here.
    parts: Vec<(Meter, bool)>,
    used: Rational,
    /// The longest extent among the Parts whose content tells one, and whether they differ.
    told: Option<Rational>,
    disagree: bool,
    at_least: Rational,
    at_most: Option<Rational>,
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
                    "Give this measure a number",
                )
            })?;
        if self.number.as_deref().is_some_and(|old| old != number) {
            return Err(at(
                header,
                INCONSISTENT_PART_MEASURES,
                "The parts give different numbers to this measure. Use the same number in each \
                 part",
            ));
        }
        self.number = Some(number.to_owned());
        self.text = header.attribute("text").map(xml::text);
        self.implicit |= header.attribute("implicit") == Some("yes");
        let Some(own) = &cell.meter else {
            return Err(at(
                header,
                INVALID_MUSICXML_METER,
                "The first measure of this part has no time signature. MusicXML allows that, but \
                 MuJSON needs one there; write it, or senza-misura for free time",
            ));
        };
        let meter = cell.common.as_ref().unwrap_or(own);
        if let Some(other) = self.meter.as_ref().filter(|&other| other != meter) {
            return Err(at(
                header,
                UNSUPPORTED_MUSICXML_NON_ALIGNED_METER,
                format!(
                    "In this measure this part is in {own}, but the parts before it are in {other}, \
                     and under neither do the notes and rests of all parts fill the measures \
                     together. It is not known how long they last"
                ),
            ));
        }
        if let Some((end, _)) = cell.overrun {
            // Blanks that run on past the bar tell only that it is not longer than they are.
            self.at_most = Some(self.at_most.map_or(end, |most| most.min(end)));
            self.at_least = self.at_least.max(cell.used);
        } else if self.told.is_some_and(|told| told != cell.used) {
            self.disagree = true;
            self.told = self.told.max(Some(cell.used));
        } else {
            self.told = Some(cell.used);
        }
        let nominal = meter.nominal_length();
        if let Some(told) = self
            .told
            .filter(|&told| nominal.is_some_and(|nominal| told.max(self.at_least) > nominal))
        {
            if self.disagree || self.at_least > told || self.at_most.is_some_and(|most| most < told)
            {
                return Err(at(
                    header,
                    INCONSISTENT_PART_MEASURES,
                    format!(
                        "This measure is longer than its time signature, and the parts give it different \
                         lengths: here it lasts {} quarter notes, in other parts up to {}",
                        cell.used, told
                    ),
                ));
            }
        }
        self.meter = Some(meter.clone());
        self.parts.push((own.clone(), cell.printed_meter));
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
    for (clock, row) in clocks.iter().zip(measures) {
        let meter = clock.meter.as_ref().ok_or_else(|| {
            at(
                root,
                INVALID_MUSICXML_METER,
                "Write the time signature in the first measure",
            )
        })?;
        let nominal = meter.nominal_length();
        let length = clock.measure_rest.unwrap_or_default().max(clock.used);
        if length == Rational::ZERO {
            return Err(at(
                root,
                INVALID_MUSICXML_MEASURE,
                "This measure has no length. Give it a time signature or write a note or rest \
                 that takes time",
            ));
        }
        if Some(length) != nominal {
            row.length = Some(length.to_string());
        }
        lengths.push(length);
    }
    Ok(lengths)
}

/// Writes the time signatures: `time` for the parts with the common one, `context.time` for a
/// part with its own. Returns the measures and parts where one is written that the source does
/// not print.
fn assign_meters(
    clocks: &[BarClock],
    ids: &[&String],
    measures: &mut [Measure],
) -> Vec<(usize, usize)> {
    let mut unprinted = Vec::new();
    let mut common = None;
    // The time signature that holds for each part.
    let mut held = vec![None; ids.len()];
    for (bar, (clock, row)) in clocks.iter().zip(measures).enumerate() {
        let meter = clock.meter.as_ref();
        // A part that returns to the common signature has a row; one that repeats it has `time`.
        let mut parts = clock.parts.iter().zip(&held);
        let repeats = |((own, printed), held): (&(Meter, bool), &Option<&Meter>)| {
            *printed && Some(own) == meter && *held == meter
        };
        let time = common != meter || parts.any(repeats);
        if time {
            common = meter;
            held.fill(meter);
            row.time = meter.map(Meter::to_string);
        }
        for (part, (own, printed)) in clock.parts.iter().enumerate() {
            let by_time = time && Some(own) == meter;
            let by_row = !by_time && (*printed || Some(own) != held[part]);
            if by_row {
                held[part] = Some(own);
                let context = row.context.get_or_insert_with(MeasureContext::default);
                let time = Time {
                    scope: ids[part].clone(),
                    time: own.to_string(),
                };
                context.time.get_or_insert_with(Vec::new).push(time);
            }
            if (by_time || by_row) && !printed {
                unprinted.push((bar, part));
            }
        }
    }
    unprinted
}

fn musicxml_numbers(
    root: Xml<'_, '_>,
    clocks: &[BarClock],
    lengths: &[Rational],
    names: &names::SourceNames<'_>,
    routes: Option<&Routes>,
    out: &mut Output,
) -> Result<()> {
    let mut facts = Vec::with_capacity(clocks.len());
    for (index, clock) in clocks.iter().enumerate() {
        let source = clock.number.as_deref().expect("required in BarClock");
        let unprinted = source
            .strip_prefix('X')
            .is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_digit()));
        let number = source.trim().parse::<i64>().ok();
        let mut text = clock.text.clone();
        if !unprinted && number.is_none() {
            if text.as_ref().is_some_and(|t| *t != xml::text(source)) {
                return Err(at(
                    root,
                    CONFLICTING_MEASURE_LABEL,
                    "The file gives this measure two different labels to print. Choose one",
                ));
            } else {
                text = Some(xml::text(source));
            }
        }

        facts.push(BarNumber {
            number,
            unprinted,
            text,
            implicit: clock.implicit,
            short: clock
                .meter
                .as_ref()
                .and_then(Meter::nominal_length)
                .is_some_and(|x| lengths[index] < x),
            site: xml::location(root),
        });
    }
    let measures = &mut out.measures;
    for (index, text) in assign_measure_numbers(facts, routes, measures)? {
        let row = &mut measures[index];
        let of = row.id.get_or_insert_with(|| measure_name(index, names));
        push(
            &mut out.appearance.measure,
            MeasureStyle {
                of: of.clone(),
                text: Some(text),
                enclosure: None,
                color: None,
                size: None,
                font: None,
            },
        );
    }
    Ok(())
}

/// A score can leave out a staff on the lines where it only rests. The staff and its rests stay.
fn hidden_staves(
    part: &str,
    cells: &[(Node<'_, '_>, Node<'_, '_>)],
    notices: &mut Vec<Diagnostic>,
) -> Result<()> {
    let mut hidden = BTreeMap::new();
    for &(_, content) in cells {
        for detail in children(content, "attributes")
            .flat_map(|group| children(group, "staff-details"))
            .filter(|row| row.attribute("print-object") == Some("no"))
        {
            let staff = context::staff_number(detail, detail.attribute("number"))?;
            for note in children(content, "note").filter(|row| child(*row, "rest").is_none()) {
                if context::staff_number(note, value(note, "staff"))? == staff {
                    return Err(at(
                        detail,
                        UNSUPPORTED_MUSICXML_PRINT_OBJECT,
                        "This staff is hidden here but has notes. Show the staff, or remove the \
                         notes",
                    ));
                }
            }
            hidden.entry(staff).or_insert((detail, 0)).1 += 1;
        }
    }
    for (staff, (first, count)) in hidden {
        notices.push(xml::notice(
            first,
            IGNORED_HIDDEN_STAFF,
            format!(
                "Staff {staff} of part {part} is hidden where it has no notes ({count}). The staff and \
                 its rests were kept"
            ),
        ));
    }
    Ok(())
}

struct PartReader<'a, 'i, 'names> {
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
    meters: &'names meters::Meters,
    /// The clefs of each staff, as written.
    clefs: BTreeMap<u16, Vec<(Position, ClefKind, i8)>>,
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
    percussion: percussion::Percussion<'a>,
    tablatures: tablature::Tablatures,
    relations: notation::Relations<'a, 'i>,
    rests: Vec<RestPlace<'a, 'i>>,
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
        meters: &'names meters::Meters,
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
            meters,
            clefs: BTreeMap::new(),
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
            percussion: percussion::Percussion::default(),
            tablatures: tablature::Tablatures::default(),
            relations: notation::Relations::default(),
            rests: Vec::new(),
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
        self.place_rests(out);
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
            let id = voice_name(&self.id, index, self.source_names);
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
        let disable_beams = !self.source_measured_beams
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
        let mut lyric_lines = lyrics::Lyrics::default();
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
                lines: self.percussion.lines(index).filter(|lines| *lines != 5),
                tablature: self
                    .tablatures
                    .of(index, |shown| staff(&self.id, shown, self.source_names)),
            })
            .collect();
        let instruments = self.percussion.instruments;
        Ok(Part {
            id: Some(self.id),
            name,
            instruments: (!instruments.is_empty()).then_some(instruments),
            staves,
            ossia: None,
            voices,
        })
    }
}

/// A rest that is printed at a place of its own.
struct RestPlace<'a, 'i> {
    node: Xml<'a, 'i>,
    of: names::HeadName<'a>,
    staff: u16,
    at: Position,
    diatonic: i32,
}

impl PartReader<'_, '_, '_> {
    /// Writes the places of rests, which MusicXML gives as pitches, as positions on the staff.
    fn place_rests(&mut self, out: &mut Output) {
        for rest in std::mem::take(&mut self.rests) {
            let clefs = self.clefs.get(&rest.staff).into_iter().flatten();
            let clef = clefs
                .filter(|(at, ..)| *at <= rest.at)
                .max_by_key(|(at, ..)| *at);
            // Without a pitched clef a place is read as in the treble clef.
            let (name, octave) = clef.map_or((ClefKind::Treble, 0), |row| (row.1, row.2));
            let lowest = mujson_core::interop::lowest_line(name).unwrap_or(30);
            let steps = rest.diatonic - i32::from(lowest) - 7 * i32::from(octave);
            if let Some(position) = percussion::position(steps) {
                self.names.insert(rest.node.range().start);
                let of = rest.of.resolve(&self.id, self.source_names);
                push(&mut out.appearance.position, PositionStyle { of, position });
            } else {
                out.notices.push(xml::notice(
                    rest.node,
                    SOURCE_REPAIRED,
                    "The display position of this rest is far from the staff; the rest takes its \
                     default position",
                ));
            }
        }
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
