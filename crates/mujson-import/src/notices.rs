//! One report for each source-level choice, separate from core admission.
use crate::codes::*;
use crate::{
    score::{PartReader, Position},
    xml,
};
use mujson_core::{Diagnostic, Rational, Score, Severity};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

mod alternatives;
pub(crate) use alternatives::small as small_note;
pub(super) mod multi_rests;
mod typed_lines;

pub(super) fn soft_pedal_candidate(root: Node<'_, '_>, out: &mut Vec<Diagnostic>) {
    if let Some(words) = root.descendants().find(|&node| {
        node.has_tag_name("words")
            && !xml::hidden(node)
            && node
                .parent_element()
                .is_some_and(|parent| parent.has_tag_name("direction-type"))
            && matches!(
                node.text()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
                    .trim_end_matches('.'),
                "una corda" | "u.c" | "u. c" | "tre corde"
            )
    }) {
        out.push(xml::notice(
            words,
            MUSICXML_SOFT_PEDAL_TEXT_CANDIDATE,
            "These words may call for the soft pedal. Kept them as text",
        ));
    }
}

pub(super) fn printed_reviews(
    root: Node<'_, '_>,
    score: &Score,
    source_overlaps: &BTreeMap<usize, BTreeSet<usize>>,
    out: &mut Vec<Diagnostic>,
) {
    alternatives::review(root, Some(score), source_overlaps, out);
    out.extend(typed_lines::review(root));
    for node in root.descendants().filter(Node::is_element) {
        for attribute in [
            "underline",
            "overline",
            "line-through",
            "superscript",
            "subscript",
        ] {
            if let Some(attr) = node
                .attribute_node(attribute)
                .filter(|attr| attr.value() != "0")
            {
                let mut notice = xml::notice(
                    node,
                    MUSICXML_TEXT_DECORATION_LOSS,
                    format!("Left out the {attribute} setting, which MuJSON cannot print"),
                );
                notice.location = Some(xml::location_at(node, attr.range_qname().start));
                out.push(notice);
            }
        }
    }
}

pub(super) fn refused_source(
    root: Node<'_, '_>,
    error: &mut crate::ImportError,
    mut accumulated: Vec<Diagnostic>,
) {
    accumulated.retain(|row| {
        !matches!(
            row.code,
            DEFAULTED_REPEAT_COUNT
                | DEFAULTED_DIRECTION_SCOPE
                | DEFAULTED_STAFF
                | HIDDEN_RESTS_REMOVED
                | HIDDEN_KEY_CHANGE_DROPPED
                | MUSICXML_FREE_TIME_CANDIDATE
                | MUSICXML_FOLLOW_PART_CANDIDATE
                | MUSICXML_OPTIONAL_MATERIAL_CANDIDATE
                | MUSICXML_INVISIBLE_HEAD_LYRIC_LOSS
                | MUSICXML_CUE_LYRIC_DIVIDED
                | MUSICXML_CLEF_POSITION_LOSS
                | MUSICXML_PEDAL_SIGN_LOSS
                | MUSICXML_PRINTED_BLANK_RUN
                | MUSICXML_SOFT_PEDAL_TEXT_CANDIDATE
                | MUSICXML_SWING_CANDIDATE
                | MUSICXML_STRAIGHT_CANDIDATE
                | MUSICXML_TEMPO_RETURN_CANDIDATE
                | MUSICXML_DYNAMIC_TEXT_RETAINED
                | MUSICXML_LYRIC_UNDERSCORE_EXTENDER
                | MUSICXML_PRINTED_RUN_STYLE_LOSS
                | MUSICXML_PRINTED_WORDS_MERGED
                | STAFF_DYNAMIC_SCOPE_PROVEN
                | IGNORED_MUSICXML_LAYOUT
                | IGNORED_MUSICXML_SEMANTICS
                | IGNORED_MUSICXML_SOUND_TEMPO
                | IRREGULAR_MUSICXML_MEASURE
                | MUSICXML_DIRECTION_BEFORE_GRACES
                | INFERRED_CROSS_VOICE_TIE
                | INFERRED_REPEAT_TIE
                | SOURCE_REPAIRED
        )
    });
    error.diagnostics.extend(accumulated);
    if !matches!(
        error.code(),
        UNREPRESENTABLE_DURATION | UNSUPPORTED_UNPITCHED_CLEF
    ) {
        alternatives::review(root, None, &BTreeMap::new(), &mut error.diagnostics);
    }
}

type SourceLocation = (usize, usize);
#[derive(Clone, Copy)]
pub(super) struct TieOrigin {
    pub location: SourceLocation,
    pub mixed_cue: Option<SourceLocation>,
}
const SOUND_JUMPS: [&str; 4] = ["fine", "dacapo", "dalsegno", "tocoda"];

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum TimingWords {
    Free,
    Follow,
    Return,
    Swing,
    Straight,
}

pub(super) struct WordsCandidate {
    class: Option<TimingWords>,
    words: String,
    position: Position,
    part: usize,
    optional: bool,
    staff: Option<u16>,
    source: SourceLocation,
}

impl WordsCandidate {
    pub(super) fn read(
        node: Node<'_, '_>,
        part: usize,
        position: Position,
        staff: Option<u16>,
    ) -> Option<Self> {
        let words = node.text()?;
        let normalized = words
            .to_lowercase()
            .trim_matches(|ch: char| ch.is_whitespace() || ".()[]:".contains(ch))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let optional = optional_material_words(&normalized);
        let class = (|| {
            Some(match normalized.as_str() {
                "free time" | "freely" | "senza tempo" | "senza misura" | "senza rigore"
                | "a piacere" | "à volonté" | "sans rigueur" | "frei im takt" | "ad lib"
                | "ad libitum" | "recit" | "recitativo" | "récitatif" | "cadenza" | "cadence"
                | "tempo rubato" => TimingWords::Free,
                "colla voce" | "colla parte" | "col canto" | "col basso" | "suivez la voix"
                | "suivre le chant" | "mit der singstimme" => TimingWords::Follow,
                "a tempo" | "tempo" | "tempo i" | "tempo 1" | "tempo primo" | "1° tempo"
                | "1º tempo" | "au mouvement" | "premier mouvement" | "im takt"
                | "wieder im tempo" => TimingWords::Return,
                other => {
                    let style = [
                        " 8ths",
                        " 8th",
                        " 8's",
                        " eighths",
                        " quavers",
                        " 16ths",
                        " 16th",
                        " 16's",
                        " sixteenths",
                        " semiquavers",
                    ]
                    .into_iter()
                    .find_map(|suffix| other.strip_suffix(suffix))
                    .unwrap_or(other);
                    match style {
                        "swing" | "slow swing" | "medium swing" | "med. swing" | "fast swing"
                        | "light swing" | "shuffle" | "slow shuffle" | "fast shuffle" => {
                            TimingWords::Swing
                        }
                        "straight" | "play straight" | "even" | "binaire" | "end swing"
                        | "no swing" => TimingWords::Straight,
                        _ => return None,
                    }
                }
            })
        })();
        if class.is_none() && !optional {
            return None;
        }
        Some(Self {
            class,
            words: words.into(),
            position,
            part,
            optional,
            staff,
            source: xml::location(node),
        })
    }

    pub(super) fn optional_site(&self, part: usize) -> Option<(Position, Option<u16>)> {
        (self.part == part && self.optional).then_some((self.position, self.staff))
    }

    pub(super) fn optional_notice(&self) -> Diagnostic {
        Diagnostic::new(
            MUSICXML_OPTIONAL_MATERIAL_CANDIDATE,
            Severity::Info,
            "",
            format!(
                "The words {:?} beside a small note or a note in parentheses may mean it is \
                 optional. Kept the words as text",
                self.words
            ),
        )
        .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
        .with_location(self.source)
    }

    fn location(&self) -> String {
        let at = self.position.at;
        format!(
            "part {}, measure {}, {at} quarter notes after the start of the measure (line {}, \
             column {})",
            self.part + 1,
            self.position.bar + 1,
            self.source.0,
            self.source.1
        )
    }
}

fn optional_material_words(text: &str) -> bool {
    let tokens = text
        .split(|ch: char| !ch.is_alphabetic() && ch != '.')
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>();
    let plain = tokens
        .iter()
        .map(|token| token.trim_end_matches('.'))
        .collect::<Vec<_>>();
    plain.iter().enumerate().any(|(i, word)| {
        let following = &plain[i + 1..];
        match *word {
            "optional" | "omissible" | "facultatif" | "facultatifs" | "facultative"
            | "facultatives" | "facultativo" | "facultativa" | "facoltativo" | "facoltativa"
            | "adlib" | "adlibitum" => true,
            "opt" => tokens[i] == "opt.",
            "ad" => matches!(following.first(), Some(&("lib" | "libitum"))),
            "may" | "can" => matches!(following, ["be", "omitted", ..] | ["omit", ..]),
            "kan" => matches!(following, ["utelades" | "udelades", ..]),
            "kann" | "können" => following
                .iter()
                .take(4)
                .any(|word| matches!(*word, "wegbleiben" | "weggelassen" | "entfallen")),
            "peut" => matches!(following, ["être", "omis" | "omise", ..]),
            _ => false,
        }
    })
}

pub(super) fn printed_candidates(
    rows: Vec<WordsCandidate>,
    lengths: &[Rational],
    out: &mut Vec<Diagnostic>,
) {
    let order = |row: &WordsCandidate| {
        if lengths.get(row.position.bar) == Some(&row.position.at) {
            Position {
                bar: row.position.bar + 1,
                at: Rational::ZERO,
            }
        } else {
            row.position
        }
    };
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for row in &rows {
        if let Some(class) = row.class {
            groups.entry(class).or_default().push((order(row), row));
        }
    }
    for group in groups.values_mut() {
        group.sort_by_key(|row| row.0);
    }
    let next = |class, at| {
        let rows = groups.get(&class)?;
        rows.get(rows.partition_point(|(cut, _)| *cut <= at))
            .copied()
    };
    for row in &rows {
        let Some(class) = row.class else {
            continue;
        };
        let (code, name) = match class {
            TimingWords::Free => (MUSICXML_FREE_TIME_CANDIDATE, "free timing"),
            TimingWords::Follow => (
                MUSICXML_FOLLOW_PART_CANDIDATE,
                "an instruction to follow another part",
            ),
            TimingWords::Return => (MUSICXML_TEMPO_RETURN_CANDIDATE, "a return to tempo"),
            TimingWords::Swing => (MUSICXML_SWING_CANDIDATE, "swing"),
            TimingWords::Straight => (MUSICXML_STRAIGHT_CANDIDATE, "straight rhythm"),
        };
        let mut message = format!(
            "The words {:?} at {} may indicate {name}",
            row.words,
            row.location()
        );
        let return_class = match class {
            TimingWords::Free | TimingWords::Follow => Some(TimingWords::Return),
            TimingWords::Swing => Some(TimingWords::Straight),
            TimingWords::Return | TimingWords::Straight => None,
        };
        if let Some(return_class) = return_class {
            let at = order(row);
            if let Some((_, end)) = next(return_class, at)
                .filter(|(end, _)| next(class, at).is_none_or(|(later, _)| *end <= later))
            {
                message.push_str(&format!(
                    ". The words {:?} at {} may mark the return",
                    end.words,
                    end.location()
                ));
            } else {
                message.push_str(". It is unclear where this ends");
            }
        }
        out.push(
            Diagnostic::new(code, Severity::Info, "", message)
                .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
                .with_location(row.source),
        );
    }
}

pub(super) fn part_defaults(
    owner: Node<'_, '_>,
    reader: &PartReader<'_, '_, '_>,
    out: &mut Vec<Diagnostic>,
) {
    for (used, code, message) in [
        (
            reader.default_scope,
            DEFAULTED_DIRECTION_SCOPE,
            "Applied directions that name no staff to the whole part",
        ),
        (
            reader.default_voice,
            DEFAULTED_VOICE,
            "Used voice 1 as the default where the file gives no voice",
        ),
        (
            reader.default_staff,
            DEFAULTED_STAFF,
            "Used 1 as the default staff number and staff count",
        ),
    ] {
        if used {
            out.push(xml::notice(owner, code, message));
        }
    }
}

pub(super) fn score_defaults(root: Node<'_, '_>, out: &mut Vec<Diagnostic>) {
    out.extend(omitted_semantics(root));
    out.extend(tempo_locations(root));
    out.extend(omitted_layout(root));
    omitted_details(root, out);
}

pub(super) fn routed_ties(
    score: &Score,
    origins: &crate::score::source::Origins,
    out: &mut Vec<Diagnostic>,
) {
    for gap in mujson_core::interop::tie_gaps(score) {
        let (code, reason) = if gap.release < gap.continuation {
            (
                HELD_SOUND_TIE,
                "the tied notes do not meet: the first note ends before the continuation starts",
            )
        } else {
            (
                OVERLAPPING_SOUND_TIE,
                "the tied notes overlap: the continuation starts before the first note ends",
            )
        };
        let Some(location) = origins.tie_location(gap.from, gap.to) else {
            continue;
        };
        out.push(
            Diagnostic::new(
                code,
                Severity::Info,
                "",
                format!(
                    "In the tie from {} to {}, {reason}. In playback the first note ends {} \
                     quarter notes from the start of the score and the next starts {} quarter \
                     notes from the start",
                    gap.from, gap.to, gap.release, gap.continuation,
                ),
            )
            .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
            .with_location(location),
        );
    }
}

/// The repeat that the verses of a score make without repeat signs, and lyric
/// lines that make the score repeat although they have words in fewer
/// than half as many measures as the longest line of their language group.
pub(super) fn strophic_repeat(
    score: &Score,
    origins: &crate::score::source::Origins,
    root: Node<'_, '_>,
    out: &mut Vec<Diagnostic>,
) {
    let Some(repeat) = mujson_core::interop::strophic_repeat(score) else {
        return;
    };
    let [first, last] = repeat.measures;
    if let Some(line) = repeat.lines.iter().filter(|line| line.verse).nth(1) {
        out.push(
            Diagnostic::new(
                STROPHIC_REPEAT_DERIVED,
                Severity::Info,
                line.pointer.clone(),
                format!(
                    "The source has no repeat signs, but its verses make measures {} to {} play {} \
                     times",
                    first + 1,
                    last + 1,
                    repeat.rounds,
                ),
            )
            .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
            .with_location(origins.location(&format!("{}/words/0/0", line.pointer), root)),
        );
    }
    let mut longest = BTreeMap::<_, usize>::new();
    for line in &repeat.lines {
        let measures = longest.entry(line.group).or_default();
        *measures = line.measures.len().max(*measures);
    }
    let (sparse, full): (Vec<_>, Vec<_>) = repeat
        .lines
        .iter()
        .filter(|line| line.verse)
        .partition(|line| 2 * line.measures.len() < longest[&line.group]);
    // All groups propose the same rounds: one without such a line proves them.
    let groups: BTreeSet<_> = sparse.iter().map(|line| line.group).collect();
    if full.iter().any(|line| !groups.contains(&line.group)) {
        return;
    }
    for line in sparse {
        let count = line.measures.len();
        let syllable = &line.record.words[0].0[0];
        out.push(
            Diagnostic::new(
                MUSICXML_SPARSE_LYRIC_LINE,
                Severity::Warning,
                line.pointer.clone(),
                format!(
                "Lyric line {} has words in {count} measure{} (from note {}), the longest line of \
                 its language in {}, and makes measures {} to {} play {} times; check whether it \
                 is a verse",
                line.position,
                if count == 1 { "" } else { "s" },
                syllable.note_id,
                longest[&line.group],
                first + 1,
                last + 1,
                repeat.rounds,
            ),
            )
            .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
            .with_location(origins.location(&format!("{}/words/0/0", line.pointer), root)),
        );
    }
}

pub(super) fn measure_notice(
    index: usize,
    code: &'static str,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic::new(
        code,
        Severity::Info,
        format!("/music/measures/{index}"),
        message,
    )
    .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
}

pub(super) fn short_measures(score: &Score, out: &mut Vec<Diagnostic>) {
    let short = |bar: &mujson_core::interop::MeasureTiming<'_>| {
        bar.meter
            .nominal_length()
            .is_some_and(|nominal| bar.length < nominal)
    };
    let bars = mujson_core::interop::measure_timings(score);
    if !bars.iter().any(short) {
        return;
    }
    let pairs = mujson_core::interop::short_measure_pairs(score);
    let authored_routes = score.document().music.routes.is_some();
    let mut partnered = BTreeSet::new();
    for (left, right) in pairs {
        // The source advisory uses written navigation. A return inferred from
        // alternate lyric verses is absent from the source route.
        if authored_routes || right == left + 1 {
            partnered.extend([left, right]);
        }
    }
    let boundaries: BTreeSet<_> = mujson_core::interop::section_boundaries(score)
        .into_iter()
        .filter(|section| section.cut.offset == mujson_core::Rational::ZERO)
        .map(|section| section.cut.measure)
        .collect();
    // The import report uses the first affected measure for each section advisory.
    let mut unbalanced = false;
    let mut without_boundary = false;
    for (index, bar) in bars.iter().enumerate() {
        if !short(bar) {
            continue;
        }
        if !partnered.contains(&index) {
            if unbalanced {
                continue;
            }
            unbalanced = true;
            let mut notice = measure_notice(
                index,
                SECTION_SPLIT_UNBALANCED,
                "This measure is short and no adjoining measure completes it in playing order. \
                 Kept its length",
            );
            notice.severity = Severity::Warning;
            out.push(notice);
        } else if !without_boundary
            && !boundaries.contains(&index)
            && !boundaries.contains(&(index + 1))
        {
            without_boundary = true;
            out.push(measure_notice(
                index,
                SECTION_SPLIT_WITHOUT_BOUNDARY,
                "Two short measures make a full measure in playing order. Neither end of this \
                 short measure has a section boundary",
            ));
        }
    }
    let written = &score.document().music.measures;
    if let ([first, .., last], [first_row, .., last_row]) = (bars.as_slice(), written.as_slice()) {
        let complement = first.length.checked_add(last.length).ok();
        if !unbalanced
            && short(first)
            && short(last)
            && first_row.align == Some(mujson_core::schema::MeasureAlignment::Right)
            && last_row.align != Some(mujson_core::schema::MeasureAlignment::Right)
            && complement != first.meter.nominal_length()
            && complement != last.meter.nominal_length()
        {
            let mut notice = measure_notice(
                bars.len() - 1,
                SECTION_SPLIT_UNBALANCED,
                "The last short measure and the pickup together do not fill one bar in the \
                 written meter",
            );
            notice.severity = Severity::Warning;
            out.push(notice);
        }
    }
}

fn location_label(node: Node<'_, '_>, offset: usize) -> String {
    let (line, column) = xml::location_at(node, offset);
    format!("xml:{line}:{column}")
}

/// Printed details that the score has no field for, each at the first place of its kind.
fn omitted_details(root: Node<'_, '_>, out: &mut Vec<Diagnostic>) {
    let mut seen = BTreeSet::new();
    for node in root.descendants().filter(Node::is_element) {
        let name = node.tag_name().name();
        match name {
            "time" | "key" | "clef"
                if node.attribute("color").is_some_and(|ink| ink != "#000000")
                    && seen.insert(name) =>
            {
                out.push(xml::notice(
                    node,
                    MUSICXML_COLOR_LOSS,
                    match name {
                        "time" => "Left out the colour of this time signature",
                        "key" => "Left out the colour of this key signature",
                        _ => "Left out the colour of this clef",
                    },
                ));
            }
            _ => {}
        }
    }
}

fn omitted_layout(root: Node<'_, '_>) -> Option<Diagnostic> {
    let mut omitted = BTreeSet::new();
    for node in root.descendants().filter(Node::is_element) {
        let name = node.tag_name().name();
        if matches!(
            name,
            "identification"
                | "defaults"
                | "print"
                | "system-layout"
                | "page-layout"
                | "staff-layout"
                | "measure-layout"
                | "measure-numbering"
                | "part-name-display"
                | "part-abbreviation-display"
        ) {
            omitted.insert(name);
        }
        for attr in node.attributes() {
            if matches!(
                attr.name(),
                "default-x"
                    | "default-y"
                    | "relative-x"
                    | "relative-y"
                    | "width"
                    | "font-family"
                    | "rotation"
                    | "bezier-x"
                    | "bezier-x2"
                    | "bezier-y"
                    | "bezier-y2"
                    | "bezier-offset"
                    | "bezier-offset2"
                    | "letter-spacing"
                    | "line-height"
            ) {
                omitted.insert(attr.name());
            }
        }
    }
    (!omitted.is_empty()).then(|| {
        xml::notice(
            root,
            IGNORED_MUSICXML_LAYOUT,
            format!(
                "MuJSON leaves out some or all of these layout details and headings: {}",
                omitted.into_iter().collect::<Vec<_>>().join(", ")
            ),
        )
    })
}

/// Playback routing and grouping declarations that are admitted as a whole.
const SEMANTIC_ELEMENTS: &[&str] = &["midi-device", "midi-instrument"];

#[derive(Default)]
struct Omissions {
    kinds: BTreeMap<&'static str, (usize, usize)>,
}

impl Omissions {
    fn add(&mut self, kind: &'static str, offset: usize) {
        let (count, first) = self.kinds.entry(kind).or_insert((0, offset));
        *count += 1;
        *first = (*first).min(offset);
    }

    fn attribute(&mut self, node: Node<'_, '_>, name: &str, kind: &'static str) {
        if let Some(attribute) = node.attribute_node(name) {
            self.add(kind, attribute.range_qname().start);
        }
    }

    fn element(&mut self, node: Node<'_, '_>, kind: &'static str) {
        self.add(kind, node.range().start);
    }
}

fn omitted_semantics(root: Node<'_, '_>) -> Option<Diagnostic> {
    let mut omitted = Omissions::default();
    let unpitched = |note: &Node<'_, '_>| note.children().any(|row| row.has_tag_name("unpitched"));
    let instruments: BTreeSet<_> = root
        .descendants()
        .filter(|row| row.has_tag_name("note") && unpitched(row))
        .filter_map(|note| note.children().find(|row| row.has_tag_name("instrument")))
        .filter_map(|row| row.attribute("id"))
        .collect();
    for node in root.descendants().filter(Node::is_element) {
        let parent = node.parent_element().map(|p| p.tag_name().name());
        match (node.tag_name().name(), parent) {
            ("note", Some("measure" | "part")) => {
                omitted.attribute(node, "dynamics", "note@dynamics");
                omitted.attribute(node, "end-dynamics", "note@end-dynamics");
            }
            ("sound", Some("measure" | "part" | "direction")) => {
                omitted.attribute(node, "dynamics", "sound@dynamics");
                omitted.attribute(node, "tempo", "sound@tempo");
                omitted.attribute(node, "divisions", "sound@divisions");
                sound_qualifiers(node, &mut omitted);
            }
            ("direction", _) if !node.children().any(|n| n.has_tag_name("sound")) => {
                if let Some(offset) = node.children().find(|n| n.has_tag_name("offset")) {
                    omitted.attribute(offset, "sound", "direction/offset@sound (unused)");
                }
            }
            ("play", Some("sound")) => omitted.element(node, "sound/play"),
            ("instrument-change", Some("sound")) => {
                omitted.element(node, "sound/instrument-change");
            }
            ("midi-instrument", Some("sound")) => {
                omitted.element(node, "sound/midi-instrument");
            }
            ("instruments", Some("attributes")) => {
                omitted.element(node, "attributes/instruments");
            }
            ("instrument", Some("note"))
                if node.parent_element().is_some_and(|note| {
                    note.children().any(|child| child.has_tag_name("pitch"))
                }) =>
            {
                omitted.element(node, "pitched note/instrument");
            }
            ("opus", Some("work")) => omitted.element(node, "work/opus"),
            ("mode", Some("key")) => omitted.element(node, "key/mode"),
            ("grace", Some("note")) => {
                omitted.attribute(node, "steal-time-previous", "grace@steal-time-previous");
                omitted.attribute(node, "steal-time-following", "grace@steal-time-following");
            }
            ("score-instrument", Some("score-part"))
                if !node
                    .attribute("id")
                    .is_some_and(|id| instruments.contains(id)) =>
            {
                omitted.element(node, "score-part/score-instrument");
            }
            ("repeat", Some("barline")) if node.attribute("direction") == Some("forward") => {
                omitted.attribute(node, "times", "forward repeat@times");
                omitted.attribute(node, "after-jump", "forward repeat@after-jump");
            }
            ("lyric", Some("note"))
                if node.attribute("number").is_some_and(|number| {
                    number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit())
                }) =>
            {
                omitted.attribute(node, "number", "lyric@number (label)");
            }
            (name, _) => {
                if let Some(kind) = SEMANTIC_ELEMENTS.iter().copied().find(|kind| *kind == name) {
                    omitted.element(node, kind);
                }
            }
        }
    }
    if omitted.kinds.is_empty() {
        return None;
    }
    let entries = omitted
        .kinds
        .into_iter()
        .map(|(kind, (count, first))| {
            let consequence = consequence(kind).map_or(String::new(), |c| format!("; {c}"));
            format!(
                "{kind}: {count} (first at {}{consequence})",
                location_label(root, first)
            )
        })
        .collect::<Vec<_>>();
    Some(omission(
        IGNORED_MUSICXML_SEMANTICS,
        format!("Left out these MusicXML settings: {}", entries.join("; ")),
    ))
}

/// What the score uses in place of an omitted property, where
/// that is not simply its absence.
fn consequence(kind: &str) -> Option<&'static str> {
    match kind {
        "key/mode" => Some("key signatures keep the ordered printed accidentals"),
        "lyric@number (label)" => Some("lyric line order follows first appearance"),
        _ => None,
    }
}

fn omission(code: &'static str, message: String) -> Diagnostic {
    Diagnostic::new(code, Severity::Info, "", message)
        .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
}

fn sound_qualifiers(node: Node<'_, '_>, omitted: &mut Omissions) {
    let is_jump = SOUND_JUMPS
        .iter()
        .any(|name| node.attribute(*name).is_some());
    let carries_position = is_jump
        || ["tempo", "segno", "coda"]
            .iter()
            .any(|name| node.attribute(*name).is_some())
        || node.attribute("forward-repeat") == Some("yes");
    if node
        .attribute("forward-repeat")
        .is_some_and(|value| value != "yes")
    {
        omitted.attribute(node, "forward-repeat", "sound@forward-repeat (unused)");
    }
    let direction = node
        .parent_element()
        .filter(|n| n.has_tag_name("direction"));
    if !is_jump && !direction_selects_passes(direction, node) {
        omitted.attribute(node, "time-only", "sound@time-only (unused)");
    }
    let offset = node.children().find(|n| n.has_tag_name("offset"));
    if let Some(offset) = offset {
        if !carries_position {
            omitted.element(offset, "sound/offset (unused)");
        }
        omitted.attribute(offset, "sound", "sound/offset@sound");
    }
    if !carries_position || offset.is_some() {
        if let Some(offset) =
            direction.and_then(|d| d.children().find(|n| n.has_tag_name("offset")))
        {
            omitted.attribute(offset, "sound", "direction/offset@sound (unused)");
        }
    }
}

fn direction_selects_passes(direction: Option<Node<'_, '_>>, sound: Node<'_, '_>) -> bool {
    if sound.attribute("time-only").is_none()
        || SOUND_JUMPS.iter().any(|name| sound.has_attribute(*name))
    {
        return false;
    }
    direction.is_some_and(|direction| {
        direction
            .children()
            .filter(|n| n.has_tag_name("direction-type"))
            .flat_map(|kind| kind.children())
            .any(|n| matches!(n.tag_name().name(), "dynamics" | "wedge"))
    })
}

fn tempo_locations(root: Node<'_, '_>) -> Option<Diagnostic> {
    let locations: Vec<_> = root
        .descendants()
        .filter(|node| node.has_tag_name("sound"))
        .filter_map(|node| node.attribute_node("tempo"))
        .map(|attr| location_label(root, attr.range_qname().start))
        .collect();
    (!locations.is_empty()).then(|| {
        omission(
            IGNORED_MUSICXML_SOUND_TEMPO,
            format!("Left out the playback tempo at {}", locations.join(", ")),
        )
    })
}
