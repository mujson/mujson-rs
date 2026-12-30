use super::{Head, VisitClock};
use crate::budget::Findings;
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::routes::{items, ChoiceKind, RouteCut, Warning};
use crate::{message, Fault, Index, Rational, ReadingView, RecordKind, Related, RouteModel};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

pub(crate) fn normalize(document: &mut crate::Document, ctx: &mut Context<'_>) {
    let index = &ctx.index;
    let mut changes = Vec::new();
    let mut aliases = BTreeMap::new();
    for (p, (part, lines)) in document
        .lyrics
        .iter()
        .flat_map(|table| &table.0)
        .enumerate()
    {
        for (i, line) in lines.iter().enumerate() {
            let path = child(&child("/lyrics", part), i);
            let mut owners = BTreeMap::<_, usize>::new();
            for (_, _, row) in line.syllables() {
                if let Some(head) = Head::named(index, &row.note_id) {
                    *owners.entry(head.item.pointer.as_str()).or_default() += 1;
                }
            }
            for (j, k, row) in line.syllables() {
                let Some(head) = Head::named(index, &row.note_id) else {
                    continue;
                };
                let representative = head.item.representative.unwrap();
                if head.head.position.head == Some(representative) {
                    continue;
                }
                let target = document
                    .rhythm_at(&head.item.pointer)
                    .and_then(|row| row.head(representative));
                let at = format!("{path}/words/{j}/{k}/note_id");
                if let Some(target) = target
                    .and_then(|head| head.id)
                    .filter(|_| owners[head.item.pointer.as_str()] == 1)
                {
                    aliases.insert((i + 1, row.note_id.clone()), target.to_owned());
                    changes.push(((p, i, j, k), at, target.to_owned(), head.cut().measure));
                } else {
                    ctx.diagnostics.push(Fault::new(
                        INVALID_LYRIC_TARGET,
                        &at,
                        "This syllable names a note of a chord that is not the lowest. Name the lowest \
                         one, once for each line of lyrics.",
                    ));
                }
            }
        }
    }
    for ((p, i, j, k), at, target, measure) in changes {
        let row = &mut document.lyrics.as_mut().unwrap().0[p].1[i].words[j].0[k];
        let shown = message::quote(&target);
        ctx.event = Some(std::mem::replace(&mut row.note_id, target));
        ctx.measure.clone_from(&ctx.index.measures()[measure].name);
        ctx.notice(
            "equivalent_spelling",
            &at,
            format_args!(
                "A syllable on a chord names its lowest note in the canonical form, {shown}."
            ),
        );
    }
    for style in document
        .appearance
        .iter_mut()
        .flat_map(|appearance| appearance.lyric.iter_mut().flatten())
    {
        if let Some(name) = aliases.get(&(style.line as usize, style.of.clone())) {
            style.of.clone_from(name);
        }
    }
    ctx.measure = None;
    ctx.event = None;
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Extent {
    pub(crate) measure: usize,
    onset: Rational,
    pub(crate) item: usize,
}

pub(crate) type Extents = BTreeMap<String, BTreeMap<String, Extent>>;

/// The passes on which a syllable is sung (core, Section 13.3).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Passes {
    /// Every pass on which its note is reached.
    Every,
    /// The listed passes.
    Only(BTreeSet<u32>),
}

impl Passes {
    fn contains(&self, pass: u32) -> bool {
        match self {
            Self::Every => true,
            Self::Only(list) => list.contains(&pass),
        }
    }

    /// Whether some pass is in both.
    fn meet(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Only(a), Self::Only(b)) => !a.is_disjoint(b),
            _ => true,
        }
    }

    /// The largest pass that is listed, 0 for every pass.
    pub(crate) fn largest(&self) -> u32 {
        match self {
            Self::Every => 0,
            Self::Only(list) => list.last().copied().unwrap_or(0),
        }
    }
}

/// The language group of a line: its part and its language.
pub(crate) type Group<'a> = (&'a str, Option<String>);

struct Round {
    /// The number *k* of the line among the lines of its group that can be sung.
    number: Option<u32>,
    written: Option<BTreeSet<u32>>,
    /// The measures where the line can be sung, and whether it is alone there.
    alone: BTreeMap<usize, bool>,
}

/// The passes of all syllables (rule `lyric_round`). A line that is the only one
/// of its group with words in a place is sung there on every pass; of several,
/// the *k*-th line of the group is sung on pass *k*. The place of a syllable
/// is the innermost repeat around its note or, outside repeats, its measure.
/// Syllables under silent cue notes are never sung and count for nothing here.
pub(crate) struct Rounds<'a>(BTreeMap<(&'a str, usize), Round>);

impl<'a> Rounds<'a> {
    /// `containing` holds the repeats around each measure, outermost first.
    pub(crate) fn new(
        document: &'a crate::Document,
        index: &Index,
        containing: &[Vec<usize>],
    ) -> Self {
        let place = |measure: usize| match containing[measure].last() {
            Some(&repeat) => (Some(repeat), 0),
            None => (None, measure),
        };
        let mut counts = BTreeMap::<_, u32>::new();
        let mut present = BTreeMap::<_, BTreeSet<usize>>::new();
        let mut rows = Vec::new();
        for (part, i, line) in document.lyric_records() {
            let group = group(part, line);
            let measures: BTreeSet<_> = singable(line, index)
                .map(|head| head.cut().measure)
                .collect();
            for &measure in &measures {
                let here = (group.clone(), place(measure));
                present.entry(here).or_default().insert(i);
            }
            let number = (!measures.is_empty()).then(|| {
                let count = counts.entry(group.clone()).or_default();
                *count += 1;
                *count
            });
            rows.push((part, i, line, group, measures, number));
        }
        let rounds = rows
            .into_iter()
            .map(|(part, i, line, group, measures, number)| {
                let alone = |measure| present[&(group.clone(), place(measure))].len() == 1;
                let round = Round {
                    number,
                    written: line
                        .times
                        .as_ref()
                        .map(|list| list.iter().copied().collect()),
                    alone: measures.into_iter().map(|m| (m, alone(m))).collect(),
                };
                ((part, i), round)
            });
        Self(rounds.collect())
    }

    /// The number of the line in its group; `None` when it is never sung.
    pub(crate) fn number(&self, part: &str, line: usize) -> Option<u32> {
        self.0[&(part, line)].number
    }

    /// The passes of a syllable of the line on the note.
    pub(crate) fn of(&self, part: &str, line: usize, note: Head<'_>) -> Passes {
        match &self.0[&(part, line)].written {
            Some(times) if note.item.heads.iter().any(sounding) => Passes::Only(times.clone()),
            _ => self.default(part, line, note),
        }
    }

    /// The same without regard to a written `times`.
    pub(crate) fn default(&self, part: &str, line: usize, note: Head<'_>) -> Passes {
        let round = &self.0[&(part, line)];
        if !note.item.heads.iter().any(sounding) {
            Passes::Only(BTreeSet::new())
        } else if round.alone[&note.cut().measure] {
            Passes::Every
        } else {
            Passes::Only(round.number.into_iter().collect())
        }
    }
}

pub(crate) fn group<'a>(part: &'a str, line: &crate::schema::LyricLine) -> Group<'a> {
    (part, line.language.as_deref().map(str::to_ascii_lowercase))
}

/// The notes of the syllables that can be sung: not under a silent cue note.
pub(crate) fn singable<'b>(
    line: &'b crate::schema::LyricLine,
    index: &'b Index,
) -> impl Iterator<Item = Head<'b>> {
    line.syllables()
        .filter_map(|(_, _, row)| Head::named(index, &row.note_id))
        .filter(|head| head.item.heads.iter().any(sounding))
}

/// The attacks of all syllables in written order. One singer sings one syllable
/// at a time (core, Section 13.4). A line belongs to one singer in whatever voice
/// it is written, and so does what one voice sings, whatever the line; two
/// lines in two voices are two singers.
#[derive(Default)]
struct Attacks<'a> {
    lines: BTreeMap<(&'a str, usize), BTreeSet<RouteCut>>,
    voices: BTreeMap<(Group<'a>, &'a str), BTreeMap<RouteCut, Vec<Passes>>>,
}

impl<'a> Attacks<'a> {
    /// `passes` gives those of a syllable of a line on a note.
    fn new(
        document: &'a crate::Document,
        index: &'a Index,
        passes: impl Fn(&str, usize, Head<'_>) -> Passes,
    ) -> Self {
        let mut attacks = Self::default();
        for (part, i, line) in document.lyric_records() {
            let group = group(part, line);
            for head in singable(line, index) {
                let at = head.cut().joined(index);
                attacks.lines.entry((part, i)).or_default().insert(at);
                attacks
                    .voices
                    .entry((group.clone(), &head.voice.name))
                    .or_default()
                    .entry(at)
                    .or_default()
                    .push(passes(part, i, head));
            }
        }
        attacks
    }

    /// The attack of the syllable that ends one of the line with these passes,
    /// sung in the voice at `at`: the next one of the line, or of another line
    /// in the voice with a pass in common.
    fn next(
        &self,
        line: (&'a str, usize),
        voice: &(Group<'a>, &'a str),
        passes: &Passes,
        at: RouteCut,
    ) -> Option<RouteCut> {
        let later = (Bound::Excluded(at), Bound::Unbounded);
        let own = self.lines[&line].range(later).next().copied();
        let other = self.voices[voice]
            .range(later)
            .find(|(_, list)| list.iter().any(|other| other.meet(passes)))
            .map(|(&at, _)| at);
        own.into_iter().chain(other).min()
    }
}

/// The extender ends of every line (rule `lyric_extender_end`): an extender
/// runs through consecutive sounding items of its syllable's voice and stops
/// before a rest, a gap or space, an item with only silent cue heads, and the
/// next syllable of its singer ([`Attacks`]). `passes` gives the passes of a
/// syllable of a line on a note.
pub(crate) fn extents(
    document: &crate::Document,
    index: &Index,
    passes: impl Fn(&str, usize, Head<'_>) -> Passes,
) -> Extents {
    let attacks = Attacks::new(document, index, &passes);
    let mut records = BTreeMap::new();
    for (part, i, line) in document.lyric_records() {
        let syllables: BTreeMap<_, _> = line
            .syllables()
            .map(|(_, _, row)| (row.note_id.as_str(), row.extender == Some(true)))
            .collect();
        if !syllables.values().any(|&extends| extends) {
            continue;
        }
        let group = group(part, line);
        let mut active = BTreeMap::<_, (_, Option<RouteCut>, _)>::new();
        let mut extents = BTreeMap::new();
        for (measure, voice, item) in items(index) {
            let from = RouteCut {
                measure,
                offset: item.onset,
            }
            .joined(index);
            let row = document
                .rhythm_at(&item.pointer)
                .expect("indexed rhythmic record");
            let start = row.heads().find_map(|head| {
                let name = head.id?;
                syllables.get(name).map(|&extends| (name, extends))
            });
            let pitched = item.heads.iter().any(sounding);
            let owner = match start {
                Some((name, true)) if pitched => {
                    let head = Head {
                        voice,
                        item,
                        head: &item.heads[0],
                    };
                    let voice = (group.clone(), voice.name.as_str());
                    let passes = passes(part, i, head);
                    Some((name, attacks.next((part, i), &voice, &passes, from)))
                }
                None if pitched => active
                    .get(&voice.name)
                    .filter(|(_, next, end)| *end == from && next.is_none_or(|next| from < next))
                    .map(|&(name, next, _)| (name, next)),
                _ => None,
            };
            if let Some((name, next)) = owner {
                let end = RouteCut {
                    measure,
                    offset: item.end,
                }
                .joined(index);
                active.insert(&voice.name, (name, next, end));
                extents.insert(
                    name.to_owned(),
                    Extent {
                        measure,
                        onset: item.onset,
                        item: item.heads[0].position.item.unwrap(),
                    },
                );
            } else {
                active.remove(&voice.name);
            }
        }
        records.insert(child(&child("/lyrics", part), i), extents);
    }
    records
}

/// Whether the head is a note and not a silent cue head.
fn sounding(head: &crate::HeadIndex) -> bool {
    head.kind == RecordKind::Note && !head.cue
}

pub(crate) fn extender_measures<'a>(
    extents: &'a Extents,
    path: &str,
) -> impl Iterator<Item = usize> + 'a {
    extents
        .get(path)
        .into_iter()
        .flat_map(|line| line.values().map(|end| end.measure))
}

pub(super) struct Line<'a> {
    path: String,
    part: &'a str,
    language: Option<String>,
    syllables: Vec<Syllable<'a>>,
    row: &'a crate::schema::LyricLine,
    valid: bool,
}

struct Syllable<'a> {
    head: Head<'a>,
    name: &'a str,
    pointer: String,
    passes: Passes,
    extender: Option<Extent>,
    word: usize,
}

pub(super) fn validate_written<'a>(
    document: &'a crate::Document,
    index: &'a Index,
    rounds: &Rounds<'_>,
    extents: &Extents,
    diagnostics: &mut Findings<Fault>,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    for (part, line_index, line) in document.lyric_records() {
        let path = child(&child("/lyrics", part), line_index);
        let diagnostic_count = diagnostics.len();
        let mut seen = BTreeMap::<&str, String>::new();
        let mut previous: Option<(RouteCut, String)> = None;
        let mut covered = BTreeMap::new();
        let mut syllables = Vec::new();
        for (i, j, row) in line.syllables() {
            let pointer = format!("{path}/words/{i}/{j}");
            let name = row.note_id.as_str();
            let Some(head) = Head::named(index, name) else {
                continue;
            };
            let at = head.cut().joined(index);
            let first = seen.insert(head.head.pointer.as_str(), pointer.clone());
            if let Some(first) = &first {
                let message = format!(
                    "{} already has a syllable of this line.",
                    message::quote(name)
                );
                diagnostics.push(
                    Fault::new(INVALID_LYRIC_ORDER, &pointer, message)
                        .with_related(first, "the first one is here"),
                );
            }
            // Syllables follow the written order of their notes; two at one
            // moment are refused by the reading check where both are sung.
            let before = previous.replace((at, pointer.clone()));
            let before = before.filter(|(prior, _)| first.is_none() && at < *prior);
            if let Some((_, before)) = before {
                let error = Fault::new(
                    INVALID_LYRIC_ORDER,
                    &pointer,
                    format!(
                        "{} comes before the note of the previous syllable. The syllables of a line \
                         are in the order of the music.",
                        message::quote(name)
                    ),
                );
                diagnostics.push(error.with_related(before, "the previous syllable"));
            }
            let extender = extents.get(&path).and_then(|line| line.get(name)).copied();
            let end = extender.map_or(at, |end| RouteCut {
                measure: end.measure,
                offset: end.onset,
            });
            let occupied = covered.entry(&head.voice.name);
            let (occupied, holder) = occupied.or_insert_with(|| (at, pointer.clone()));
            if first.is_none() && *occupied > at {
                let error = Fault::new(
                    OVERLAPPING_LYRIC_SYLLABLES,
                    &pointer,
                    format!(
                        "{} is still held by the extender of an earlier syllable of this line.",
                        message::quote(name)
                    ),
                );
                diagnostics.push(error.with_related(&*holder, "the earlier syllable"));
            }
            if end > *occupied {
                *occupied = end;
                holder.clone_from(&pointer);
            }
            syllables.push(Syllable {
                passes: rounds.of(part, line_index, head),
                head,
                name,
                pointer,
                extender,
                word: i,
            });
        }
        lines.push(Line {
            row: line,
            part,
            path,
            valid: diagnostics.len() == diagnostic_count,
            language: line.language.as_deref().map(str::to_ascii_lowercase),
            syllables,
        });
    }
    lines
}

pub(super) fn check_passes(
    routes: &RouteModel,
    index: &Index,
    lines: &[Line<'_>],
    out: &mut Findings<Fault>,
) -> Result<Vec<Warning>> {
    let mut notices = Findings::default();
    for line in lines {
        let mut warned = false;
        for row in &line.syllables {
            let at = row.head.cut();
            if routes.ossias().voice_is_decoration(&row.head.voice.name) {
                continue;
            }
            routes.check_owner_of(
                line.row.of.as_ref(),
                at,
                index,
                INVALID_LYRIC_TIMES,
                &line.path,
                out,
            );
            let Passes::Only(passes) = &row.passes else {
                continue;
            };
            if warned {
                continue;
            }
            let owner = routes.owner_of(line.row.of.as_ref(), at, index);
            let mut missing = passes.clone();
            for view in routes.views(index) {
                for (occurrence, visit) in view.route.occurrences_to(at.measure) {
                    if let Some(pass) = visit.printed_pass(owner) {
                        if missing.contains(&pass)
                            && sung_head(&view, occurrence, row.head).is_some()
                        {
                            missing.remove(&pass);
                        }
                    }
                }
                if missing.is_empty() {
                    break;
                }
            }
            if !missing.is_empty() {
                let reached = passes.difference(&missing).copied().collect();
                let message = message::passes_missing("This syllable is sung", passes, &reached);
                let note = Related::new(&row.head.head.pointer, "the note of the syllable");
                notices.push(Warning {
                    code: LYRIC_TIMES_EXCEED_ROUTE,
                    kind: "lyric_times_exceed_route",
                    pointer: row.pointer.clone(),
                    measure: at.measure,
                    event: Some(row.name.to_owned()),
                    message,
                    related: vec![note],
                });
                warned = true;
            }
        }
    }
    notices.finish()
}

/// A syllable sung on one visit of a reading.
struct Sung<'a> {
    row: &'a Syllable<'a>,
    line: usize,
    head: crate::index::HeadId,
    start: Rational,
}

/// The incomplete or reordered pieces of words that the printed reading
/// sings: for each (line, word), the syllables sung together, in order. A
/// repeat can split a word on the page. A reading that takes an ossia
/// compares the pieces after removing the host syllables it replaces.
pub(super) type Fragments = BTreeMap<(usize, usize), BTreeSet<Vec<usize>>>;

/// The reading checks of lyrics (core, Section 13.4, and choices, Section 3.4), on
/// one checked reading: one syllable at a time, whole words, and no extender
/// without its syllable. A syllable whose note does not sound is not sung. The
/// printed reading is checked first and fills `fragments`.
pub(super) fn check_reading(
    routes: &RouteModel,
    index: &Index,
    reading: &ReadingView<'_>,
    clock: &VisitClock,
    lines: &[Line<'_>],
    fragments: &mut Fragments,
    out: &mut Findings<Fault>,
) -> Result<()> {
    let printed = reading.switches.is_empty() && reading.content.is_empty();
    let mut charge = 0usize;
    let mut groups = BTreeMap::<_, Vec<Sung<'_>>>::new();
    for (line_index, line) in lines.iter().enumerate().filter(|(_, line)| line.valid) {
        // A selected ossia edits the main word before we test any visits.
        // Omissions still count against that shorter word. Keep the written
        // indices so two identical syllables cannot stand in for one another.
        let mut replaced = BTreeSet::new();
        let mut sizes = vec![0; line.row.words.len()];
        let mut words = BTreeMap::<_, BTreeMap<_, _>>::new();
        let group = groups
            .entry((line.part, line.language.as_deref()))
            .or_default();
        for (ordinal, row) in line.syllables.iter().enumerate() {
            let head = row.head;
            let at = head.cut();
            if routes
                .ossias()
                .voice_choice(&head.voice.name, at, index)
                .is_some_and(|(group, guest)| {
                    !guest && reading.content.contains(&ChoiceKind::Ossia(group))
                })
            {
                replaced.insert(ordinal);
            } else {
                sizes[row.word] += 1;
            }
            let owner = routes.owner_of(line.row.of.as_ref(), at, index);
            for (occurrence, visit) in reading.route.occurrences_to(at.measure) {
                let Some(pass) = visit
                    .printed_pass(owner)
                    .filter(|&pass| row.passes.contains(pass))
                else {
                    continue;
                };
                if !visit.reaches(at, true) {
                    continue;
                }
                charge += 1;
                if charge > 4_194_304 {
                    return Err(Fault::new(
                        RESOURCE_LIMIT,
                        &line.path,
                        "The ways through this score have more syllables than this program can check.",
                    ));
                }
                if !reading.content.is_empty() && broken(routes, index, reading, row, occurrence) {
                    out.push(Fault::new(
                        LYRIC_EXTENSION_NOT_PLAYED,
                        child(&row.pointer, "extender"),
                        format!(
                            "With one of the choices of the score, a note under this extender is not \
                             played and a later one is, in {}. End the extender before the choice, \
                             or after it.",
                            index.describe(reading.route.visits[occurrence - 1].measure)
                        ),
                    ));
                }
                let Some(sung) = sung_head(reading, occurrence, head) else {
                    continue;
                };
                words
                    .entry((row.word, visit.navigation_round, pass))
                    .or_default()
                    .entry(ordinal)
                    .or_insert((occurrence, head.item.onset));
                group.push(Sung {
                    row,
                    line: line_index,
                    head: sung.head.id,
                    start: clock.at(occurrence, sung.item.onset)?,
                });
            }
        }
        // A repeat may already split the word on the page. Compare the
        // surviving syllables on both sides of that comparison, once per word.
        let mut allowed = BTreeMap::new();
        let mut reported = BTreeSet::new();
        for ((word, _, _), positions) in words {
            let mut piece: Vec<_> = positions.into_iter().map(|(k, at)| (at, k)).collect();
            piece.sort_unstable();
            let piece: Vec<_> = piece.into_iter().map(|(_, k)| k).collect();
            if piece.len() == sizes[word] && piece.is_sorted() {
                continue;
            }
            if printed {
                fragments
                    .entry((line_index, word))
                    .or_default()
                    .insert(piece);
                continue;
            }
            let printed_pieces = allowed.entry(word).or_insert_with(|| {
                fragments
                    .get(&(line_index, word))
                    .into_iter()
                    .flatten()
                    .map(|part| {
                        part.iter()
                            .copied()
                            .filter(|n| !replaced.contains(n))
                            .collect::<Vec<_>>()
                    })
                    .collect::<BTreeSet<_>>()
            });
            if !printed_pieces.contains(&piece) && reported.insert(word) {
                out.push(Fault::new(
                    INCOMPLETE_CHOICE_WORD,
                    format!("{}/words/{word}/0", line.path),
                    "This reading sings only part of the word. A choice must keep or omit a \
                     whole word. Only an ossia may replace part of it with syllables of its own.",
                ));
            }
        }
    }
    for sung in groups.values_mut() {
        // A later syllable ends an earlier one, so only attacks at one moment
        // conflict: two of one line, or two lines on one note.
        sung.sort_by_key(|row| (row.start, row.row.pointer.as_str()));
        for moment in sung.chunk_by(|a, b| a.start == b.start) {
            let mut lines = BTreeMap::new();
            let mut heads = BTreeMap::new();
            for current in moment {
                let pointer = current.row.pointer.as_str();
                let same_line = lines.insert(current.line, pointer);
                let same_head = heads.insert(current.head, pointer);
                let (message, other) = match (same_line, same_head) {
                    (Some(other), _) => ("This line sings two syllables at the same time.", other),
                    (_, Some(other)) => (
                        "Two lines of lyrics sing this note on the same pass. Give them other \
                         \"times\", or another \"language\".",
                        other,
                    ),
                    _ => continue,
                };
                let error = Fault::new(LYRIC_SLOT_CONFLICT, pointer, message);
                out.push(error.with_related(other, "the other syllable"));
            }
        }
    }
    Ok(())
}

/// Whether a choice silences the note of a syllable or one that its extender
/// reaches, and a later one of them still sounds in the same stretch.
fn broken(
    routes: &RouteModel,
    index: &Index,
    reading: &ReadingView<'_>,
    row: &Syllable<'_>,
    occurrence: usize,
) -> bool {
    let Some(end) = row.extender else {
        return false;
    };
    let route = reading.route;
    let stretch = route.stretch(occurrence);
    let mut broken = false;
    for (i, visit) in route.visits.iter().enumerate().skip(occurrence - 1) {
        let i = i + 1;
        let voice = index.measures()[visit.measure].voice(&row.head.voice.name);
        let Some(voice) = voice.filter(|_| route.stretch(i) == stretch) else {
            return false;
        };
        let start = if i == occurrence {
            row.head.item.onset
        } else {
            visit.from
        };
        for (k, item) in voice.items.iter().enumerate() {
            if item.grace.is_some() || item.onset < start || item.onset >= visit.to {
                continue;
            }
            let sounds = item
                .heads
                .iter()
                .any(|head| sounding(head) && Head { voice, item, head }.selected(reading, i));
            let at = RouteCut {
                measure: visit.measure,
                offset: item.onset,
            };
            if sounds && broken {
                return true;
            }
            let silenced = !sounds
                && (!routes
                    .ossias()
                    .voice_played(&voice.name, at, index, reading.content)
                    || item.heads.iter().any(|head| reading.omits(i, head.id)));
            broken |= silenced;
            let first = i == occurrence && std::ptr::eq(item, row.head.item);
            let last = visit.measure == end.measure && k == end.item;
            if last || first && !sounds && !silenced {
                return false;
            }
        }
    }
    false
}

/// The head a syllable is sung on: the lowest sounding head of its item, which
/// is the representative one unless that is a cue head or omitted.
fn sung_head<'a>(
    reading: &ReadingView<'_>,
    occurrence: usize,
    anchor: Head<'a>,
) -> Option<Head<'a>> {
    anchor
        .item
        .heads
        .iter()
        .map(|head| Head { head, ..anchor })
        .filter(|&head| sounding(head.head) && head.selected(reading, occurrence))
        .min_by_key(|head| head.head.level)
}
