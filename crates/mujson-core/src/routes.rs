//! Written navigation and its finite readings.
pub(crate) mod choices;
mod passes;
mod readings;
mod sections;
pub(crate) use passes::{items, sung_lines, LineRole};
pub use readings::ReadingView;
pub use sections::{
    authored_pass_reading, authored_reading, authored_short_measure_pairs, BoundaryCause,
    SectionBoundary,
};
mod topology;
mod walk;

use crate::decode::{Context, Refused, Result};
use crate::ossia::OssiaModel;
use crate::{Fault, Index, Rational, RecordKind, Related, Severity, WrittenPosition};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The printed repeat count when neither the author nor endings specify it.
pub const DEFAULT_REPEAT_ROUNDS: u32 = 2;

/// A repeat starting at the first written measure needs no opening sign by default.
pub fn default_repeat_print_start(first_measure: usize) -> bool {
    first_measure != 0
}

/// The most measure visits one reading may have; longer routes are refused with
/// `RESOURCE_LIMIT`.
pub const MAX_ROUTE_VISITS: usize = 16_384 * 64;
const PROOF_BUDGET: usize = 262_144 * 16;
/// The most checked readings one score may have: the combinations of all its
/// choice points (route and content choices together). Each is walked and
/// checked; a score with more is refused with `RESOURCE_LIMIT`.
pub const MAX_CHOICE_COMBINATIONS: usize = 4_096;
type Numbers = BTreeSet<u32>;

/// A point in the written score: a measure and an offset in it.
///
/// The offset is in quarter notes from the start of the measure; the end of a
/// measure is the offset equal to its length.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct RouteCut {
    /// Zero-based index into `music.measures`.
    pub measure: usize,
    /// Offset from the start of the measure, in quarter notes.
    pub offset: Rational,
}

impl RouteCut {
    pub(crate) fn start(measure: usize) -> Self {
        Self {
            measure,
            offset: Rational::ZERO,
        }
    }

    pub(crate) fn end(index: &Index, measure: usize) -> Self {
        Self {
            measure,
            offset: index.measures()[measure].length,
        }
    }

    pub(crate) fn incoming(self, index: &Index) -> Self {
        let joined = self.joined(index);
        if joined.measure < index.measures().len() {
            joined
        } else {
            self
        }
    }

    /// Collapse the two addresses at a shared barline for interval comparisons.
    /// The walker and its arrival table retain the original addresses.
    pub(crate) fn joined(self, index: &Index) -> Self {
        if self.offset == index.measures()[self.measure].length {
            Self::start(self.measure + 1)
        } else {
            self
        }
    }
}

impl From<WrittenPosition> for RouteCut {
    fn from(at: WrittenPosition) -> Self {
        Self {
            measure: at.measure,
            offset: at.offset,
        }
    }
}

/// How often a repeat is played.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatKind {
    /// A fixed number of rounds.
    Fixed,
    /// The player chooses whether to repeat (`"rounds": "optional"`).
    Optional,
    /// The player repeats until a cue (`"rounds": "open"`).
    Open,
}

impl From<RouteCut> for WrittenPosition {
    fn from(at: RouteCut) -> Self {
        Self::at(at.measure, at.offset)
    }
}

/// One ending (volta) of a [`Repeat`].
#[derive(Debug, Serialize)]
pub struct Ending {
    /// Index of the ending's first measure.
    pub first: usize,
    /// Index of the ending's last measure.
    pub last: usize,
    /// The one-based passes on which the ending is played.
    pub times: Numbers,
}

/// A written repeat with its derived properties.
#[derive(Debug, Serialize)]
pub struct Repeat {
    /// Index of the repeat's first measure.
    pub first: usize,
    /// Index of the repeat's last measure.
    pub last: usize,
    /// The number of rounds (written or derived).
    pub rounds: u32,
    /// Fixed, optional or open.
    pub kind: RepeatKind,
    /// The endings, in measure order.
    pub endings: Vec<Ending>,
    /// Whether a start-repeat sign is printed.
    pub print_start: bool,
    /// The repeat's written `id`, when it has one.
    pub id: Option<String>,
    pub(crate) pointer: String,
}

impl Repeat {
    /// The measures at whose end the reading returns to the repeat's start:
    /// none for a repeat of one round.
    pub fn return_measures(&self) -> impl Iterator<Item = usize> + '_ {
        let bare = (self.endings.is_empty() && self.rounds > 1).then_some(self.last);
        bare.into_iter()
            .chain(self.endings.iter().filter_map(|ending| {
                (ending.times.first().copied()? < self.rounds).then_some(ending.last)
            }))
    }

    pub(crate) fn range(&self, index: &Index) -> [RouteCut; 2] {
        [RouteCut::start(self.first), RouteCut::end(index, self.last)]
    }
}

/// A written jump (such as D.C., D.S. or To Coda) with its resolved points.
#[derive(Debug, Serialize)]
pub struct Jump {
    /// The jump's written `id`, when it has one.
    pub id: Option<String>,
    /// Where the jump leaves.
    pub from: RouteCut,
    /// Where the jump arrives, or `None` when it goes to the end of the score.
    pub to: Option<RouteCut>,
    /// Whether the player may choose not to take the jump.
    pub optional: bool,
    /// Whether repeats are played again after the jump (`con replica`).
    pub con_replica: bool,
    /// The one-based arrivals at the jump point on which the jump is taken.
    pub times: Numbers,
    pub(crate) returns: bool,
    pub(crate) pointer: String,
}

/// The kind of control a [`Transition`] executes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Edge {
    /// Return to the start of a repeat; index into [RouteModel::repeats].
    RepeatBack(usize),
    /// Skip an ending that is not played on this pass.
    EndingSkip {
        /// Index into [RouteModel::repeats].
        repeat: usize,
        /// Index into the repeat's [`Repeat::endings`].
        ending: usize,
    },
    /// Index into [RouteModel::jumps].
    Jump(usize),
}

/// A non-linear step of a reading: a repeat, a skipped ending or a jump.
#[derive(Debug, Serialize)]
pub struct Transition {
    /// The control executed.
    pub edge: Edge,
    /// Where the reading leaves.
    pub from: RouteCut,
    /// Where the reading continues, or `None` when it ends.
    pub to: Option<RouteCut>,
    /// One-based number of the arrival at `from` on which the control fired.
    pub arrival: u32,
    /// The pass number as printed (by ending numbers) in the innermost repeat.
    pub printed_pass: u32,
    /// The pass number counted cumulatively, including passes after a return jump.
    pub counted_pass: u32,
    /// Number of visits already emitted when the control fired.
    pub after_visit: usize,
}

/// The pass of one enclosing repeat during a [`Visit`].
#[derive(Debug, Serialize)]
pub struct RepeatPass {
    /// Index into [RouteModel::repeats].
    pub repeat: usize,
    /// The pass number as printed (by ending numbers).
    pub printed: u32,
    /// The pass number counted cumulatively, including passes after a return jump.
    pub counted: u32,
}

/// One stretch of a reading inside one measure.
#[derive(Debug, Serialize)]
pub struct Visit {
    /// Index of the measure.
    pub measure: usize,
    /// One-based count of the visits to this measure so far in the reading.
    pub ordinal: u32,
    /// One-based navigation round: 1, plus one for each return jump (D.C., D.S.) taken.
    pub navigation_round: u32,
    /// Index into [RouteModel::jumps] for the latest navigation jump.
    pub navigation_jump: Option<usize>,
    /// The passes of the repeats that contain the measure, outermost first.
    pub repeats: Vec<RepeatPass>,
    /// Offset at which the visit starts, in quarter notes.
    pub from: Rational,
    /// Offset at which the visit ends, in quarter notes.
    pub to: Rational,
}

impl Visit {
    /// Whether the visit covers the cut. With `onset`, the end of the visit does
    /// not count (an event starting there belongs to the next visit).
    pub fn reaches(&self, cut: RouteCut, onset: bool) -> bool {
        self.measure == cut.measure
            && self.from <= cut.offset
            && (cut.offset < self.to || !onset && cut.offset == self.to)
    }

    /// Whether the visit reaches a written point, by the side of the cut it is
    /// on (core, Section 11.5): a note end or a tail grace belongs to the visit that
    /// comes to it from the left, a cut itself to every visit that touches it,
    /// and everything on the right side to the visit that goes on from it.
    pub(crate) fn reaches_point(&self, at: WrittenPosition) -> bool {
        self.measure == at.measure
            && match at.side {
                crate::CutSide::Left => self.from < at.offset && at.offset <= self.to,
                crate::CutSide::At => self.from <= at.offset && at.offset <= self.to,
                _ => self.from <= at.offset && at.offset < self.to,
            }
    }

    /// The printed pass of the repeat `owner` during this visit, or the visit
    /// ordinal when `owner` is `None`. `None` if the repeat does not contain the visit.
    pub fn printed_pass(&self, owner: Option<usize>) -> Option<u32> {
        match owner {
            Some(owner) => self
                .repeats
                .iter()
                .find(|pass| pass.repeat == owner)
                .map(|pass| pass.printed),
            None => Some(self.ordinal),
        }
    }
}

/// Arrivals at which a written jump was taken.
#[derive(Debug)]
pub struct JumpArrival<'a> {
    /// JSON pointer to the jump row in the document (source order for a draft).
    pub pointer: &'a str,
    /// Written record ID, when present.
    pub name: Option<&'a str>,
    /// One-based arrival numbers on this reading.
    pub arrivals: &'a BTreeSet<u32>,
}

/// One complete route through the score: its visits and transitions.
#[derive(Debug, Default)]
pub struct Reading {
    pub(crate) visits: Vec<Visit>,
    pub(crate) transitions: Vec<Transition>,
    /// Arrivals that executed each written jump, including empty sets.
    pub(crate) jump_arrivals: Vec<Numbers>,
    jumps: Arc<[Jump]>,
    departures: BTreeMap<RouteCut, (usize, usize)>,
    /// Every actual arrival at a jump cut, even if no control fired.
    pub(crate) cut_arrivals: BTreeMap<RouteCut, Vec<(u32, u32)>>,
    by_measure: Vec<Vec<usize>>,
    /// For each omission with `times`, the occurrences on which it is active.
    pub(crate) omission_visits: Vec<BTreeSet<usize>>,
}

impl Reading {
    /// The visits in route order.
    pub fn visits(&self) -> &[Visit] {
        &self.visits
    }

    /// The transitions in route order.
    pub fn transitions(&self) -> &[Transition] {
        &self.transitions
    }

    /// The arrivals of each written jump, including jumps with no arrivals.
    pub fn jump_arrivals(&self) -> impl ExactSizeIterator<Item = JumpArrival<'_>> {
        debug_assert_eq!(self.jumps.len(), self.jump_arrivals.len());
        self.jumps
            .iter()
            .zip(&self.jump_arrivals)
            .map(|(jump, arrivals)| JumpArrival {
                pointer: &jump.pointer,
                name: jump.id.as_deref(),
                arrivals,
            })
    }

    pub(crate) fn reaches_in_order(&self, from: RouteCut, to: RouteCut) -> bool {
        let bounds = |cut: RouteCut, first: bool| {
            let mut visits = self
                .occurrences_to(cut.measure)
                .filter(|&(_, visit)| visit.reaches(cut, false));
            let visit = if first { visits.next() } else { visits.last() }
                // Occurrence numbers are one-based. A departure after i visits
                // precedes the next visit, whose zero-based index is i.
                .map(|(i, _)| (i - 1, usize::MAX, cut));
            let departure = self.departures.get(&cut).map(|&(start, end)| {
                let i = if first { start } else { end };
                (self.transitions[i].after_visit, i, cut)
            });
            match (visit, departure) {
                (Some(a), Some(b)) if first => Some(a.min(b)),
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            }
        };
        bounds(from, true)
            .zip(bounds(to, false))
            .is_some_and(|(a, b)| a < b)
    }

    /// For each arrival at this cut, its arrival number and counted pass.
    pub fn arrivals_at(&self, cut: RouteCut) -> &[(u32, u32)] {
        self.cut_arrivals.get(&cut).map_or(&[], Vec::as_slice)
    }

    /// Consume the reading to obtain its visits in route order.
    pub fn into_visits(self) -> Vec<Visit> {
        self.visits
    }

    /// The visits to one measure, in route order.
    pub fn visits_to(&self, measure: usize) -> impl Iterator<Item = &Visit> {
        self.occurrences_to(measure).map(|(_, visit)| visit)
    }

    /// The passes (of repeat `owner`, or visit ordinals when `None`) on which the
    /// reading reaches the cut; `onset` as in [`Visit::reaches`].
    pub fn reachable_passes(&self, at: RouteCut, owner: Option<usize>, onset: bool) -> Numbers {
        self.visits_to(at.measure)
            .filter(|visit| visit.reaches(at, onset))
            .filter_map(|visit| visit.printed_pass(owner))
            .collect()
    }
}

/// What a [`ChoicePoint`] chooses between. The index refers to the
/// corresponding list of the route model.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum ChoiceKind {
    /// Playing an ossia instead of the main staff; index into [OssiaModel::groups].
    Ossia(usize),
    /// Leaving out an omission range; index into `music.omissions`.
    Omission(usize),
    /// Taking an optional jump; index into [RouteModel::jumps].
    OptionalJump(usize),
    /// Playing an optional repeat; index into [RouteModel::repeats].
    OptionalRepeat(usize),
    /// The number of rounds of an open repeat; index into [RouteModel::repeats].
    OpenRepeat(usize),
}

/// A place where a performer may choose between readings.
#[derive(Debug, Serialize)]
pub struct ChoicePoint {
    /// The written `id` of the record that makes the choice, when it has one.
    pub id: Option<String>,
    /// What is chosen.
    pub kind: ChoiceKind,
    /// Start of the affected range.
    pub from: RouteCut,
    /// End of the affected range.
    pub to: RouteCut,
    /// The passes the choice is limited to, when it is limited.
    pub times: Option<Numbers>,
    /// The repeat whose passes `times` counts, if any; index into [RouteModel::repeats].
    pub repeat: Option<usize>,
    pub(crate) pointer: String,
}

impl ChoicePoint {
    /// Whether switching the choice changes the visits of the route.
    pub(crate) fn changes_route(&self) -> bool {
        matches!(
            self.kind,
            ChoiceKind::OptionalJump(_) | ChoiceKind::OptionalRepeat(_) | ChoiceKind::OpenRepeat(_)
        )
    }
}

/// A route choice taken away from its default in a reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct RouteSwitch {
    /// The route choice: an optional jump, an optional repeat or an open repeat.
    pub kind: ChoiceKind,
    /// The number of rounds chosen for an optional or open repeat; `None` for a
    /// taken optional jump.
    pub rounds: Option<u32>,
}

/// A combination of route choices other than the printed one, and its route.
type SwitchedRoute = (Vec<RouteSwitch>, Reading);

pub(crate) type HeadVisit = (usize, crate::index::HeadId);
pub(crate) type TiePredecessors = BTreeMap<HeadVisit, Vec<HeadVisit>>;

#[derive(Clone, Copy, Debug)]
pub(crate) struct TieGap {
    pub from: crate::index::HeadId,
    pub to: crate::index::HeadId,
    pub release: Rational,
    pub continuation: Rational,
}

/// The release and next onset of a validated sounding tie on its first realized visit.
#[derive(Clone, Debug)]
pub struct RoutedTieGap<'a> {
    /// The `id` of the head the tie starts on.
    pub from: &'a str,
    /// The `id` of the head the tie ends on.
    pub to: &'a str,
    /// When the first head is released, in quarter notes along the reading.
    pub release: Rational,
    /// When the second head starts, in quarter notes along the reading.
    pub continuation: Rational,
}

/// Repeats, jumps, choice points and readings computed once from the written routes.
#[derive(Debug)]
pub struct RouteModel {
    pub(crate) tie_edges: Vec<TiePredecessors>,
    pub(crate) tie_gaps: Vec<TieGap>,
    pub(crate) repeats: Vec<Repeat>,
    pub(crate) jumps: Arc<[Jump]>,
    pub(crate) default: Reading,
    pub(crate) choices: Vec<ChoicePoint>,
    pub(crate) ossias: OssiaModel,
    pub(crate) omissions: Vec<choices::Omission>,
    item_passes: BTreeMap<String, readings::ItemPasses>,
    alternatives: Vec<SwitchedRoute>,
    /// Every combination of content choices switched to their alternatives,
    /// the empty combination first.
    content: Vec<Vec<ChoiceKind>>,
    containing: Vec<Vec<usize>>,
    pub(crate) strophic: Option<usize>,
}

impl RouteModel {
    /// Publish the jump catalogue using canonical route-table addresses.
    pub(crate) fn rebase_addresses(
        &mut self,
        document: &crate::Document,
        original: &crate::path::OriginalPaths,
    ) {
        let Some(routes) = &document.music.routes else {
            return;
        };
        let table = |kind, len| {
            (0..len)
                .map(|row| {
                    let current = format!("/music/routes/{kind}/{row}");
                    (original.resolve(&current), current)
                })
                .collect::<BTreeMap<_, _>>()
        };
        let repeats = table("repeat", routes.repeat.as_ref().map_or(0, Vec::len));
        for repeat in &mut self.repeats {
            if let Some(pointer) = repeats.get(&repeat.pointer) {
                repeat.pointer.clone_from(pointer);
            }
        }
        let jumps = table("jump", routes.jump.as_ref().map_or(0, Vec::len));
        for jump in Arc::get_mut(&mut self.jumps).expect("only published readings share jumps") {
            if let Some(pointer) = jumps.get(&jump.pointer) {
                jump.pointer.clone_from(pointer);
            }
        }
        for reading in std::iter::once(&mut self.default)
            .chain(self.alternatives.iter_mut().map(|(_, reading)| reading))
        {
            reading.jumps = Arc::clone(&self.jumps);
        }
    }

    /// The repeats, ordered by first measure (outer repeats before inner ones).
    pub fn repeats(&self) -> &[Repeat] {
        &self.repeats
    }
    /// The jumps. [`Edge::Jump`] and [`Visit::navigation_jump`] index into this list.
    pub fn jumps(&self) -> &[Jump] {
        &self.jumps
    }
    /// The printed reading: every optional choice at its default.
    pub fn printed(&self) -> &Reading {
        &self.default
    }
    /// The choice points, ordered by position.
    pub fn choice_points(&self) -> &[ChoicePoint] {
        &self.choices
    }
    /// The ossia declarations.
    pub fn ossias(&self) -> &OssiaModel {
        &self.ossias
    }
    /// The repeats containing a measure, as indices into [RouteModel::repeats], outermost first.
    pub fn containing_repeats(&self, measure: usize) -> &[usize] {
        self.containing.get(measure).map_or(&[], Vec::as_slice)
    }
    /// For every measure, the result of [`RouteModel::containing_repeats`].
    pub(crate) fn containing(&self) -> &[Vec<usize>] {
        &self.containing
    }
    /// The routes of every other combination of route choices: for each, the
    /// route choices switched away from their defaults, and the route.
    pub fn alternative_routes(&self) -> impl Iterator<Item = (&[RouteSwitch], &Reading)> {
        self.alternatives
            .iter()
            .map(|(switches, reading)| (switches.as_slice(), reading))
    }

    pub(crate) fn owner_of(
        &self,
        range: Option<&[String; 2]>,
        at: RouteCut,
        index: &Index,
    ) -> Option<usize> {
        self.owner_range(range.map(|ends| index.measure_range(ends)), at)
    }

    fn owner_range(&self, range: Option<[usize; 2]>, at: RouteCut) -> Option<usize> {
        let containing = self.containing_repeats(at.measure);
        let Some(range) = range else {
            return containing.last().copied();
        };
        containing.iter().copied().find(|&repeat| {
            let repeat = &self.repeats[repeat];
            [repeat.first, repeat.last] == range
        })
    }

    pub(crate) fn canonicalize_repeat_counts(
        &self,
        routes: Option<&mut crate::schema::Routes>,
        ctx: &mut Context<'_>,
    ) {
        use crate::decode::Wire;
        let repeats: BTreeMap<_, _> = self
            .repeats
            .iter()
            .map(|repeat| (repeat.pointer.as_str(), repeat))
            .collect();
        for (i, row) in routes
            .and_then(|rows| rows.repeat.as_mut())
            .into_iter()
            .flatten()
            .enumerate()
        {
            let path = crate::input::child("/music/routes/repeat", i);
            let repeat = repeats[path.as_str()];
            if repeat.kind == RepeatKind::Fixed
                && (!repeat.endings.is_empty() || repeat.rounds == DEFAULT_REPEAT_ROUNDS)
                && row.rounds.take().is_some()
            {
                let at = crate::input::child(&path, "rounds");
                if repeat.endings.is_empty() {
                    crate::scalar::fixed_default(&at, &repeat.rounds.to_string(), ctx);
                } else {
                    let endings = crate::input::child(&path, "endings");
                    ctx.notice_with(
                        "repeat_rounds",
                        &at,
                        format_args!(
                            "The endings already say that the repeat is played {} times. \"rounds\" can \
                             be left out.",
                            repeat.rounds
                        ),
                        Some((&endings, "the endings")),
                    );
                }
            }
            let original = ctx.repeat_field_orders.remove(&path);
            crate::decode::report_field_order::<crate::schema::Repeat>(
                |field| match field {
                    "id" => row.id.is_some(),
                    "signs" => row.signs.is_some(),
                    "rounds" => row.rounds.is_some(),
                    "endings" => row.endings.is_some(),
                    _ => true,
                },
                crate::schema::Repeat::FIELDS,
                original,
                &path,
                ctx,
            );
        }
    }

    pub(crate) fn build(
        document: &crate::Document,
        ossias: OssiaModel,
        ctx: &mut Context<'_>,
    ) -> std::result::Result<Self, Refused> {
        let topology = topology::Topology::build(document, &ctx.index).map_err(|errors| {
            errors.into_iter().for_each(|error| ctx.report(error));
            Refused
        })?;
        let default = topology.walk(&ctx.index, &walk::Switches::default());
        let default = ctx.attempt(default).ok_or(Refused)?;
        let mut model = Self {
            tie_edges: Vec::new(),
            tie_gaps: Vec::new(),
            repeats: vec![],
            jumps: Arc::default(),
            choices: topology.choices(&ctx.index),
            default,
            ossias,
            omissions: vec![],
            alternatives: vec![],
            content: vec![vec![]],
            item_passes: BTreeMap::new(),
            containing: topology.containing.clone(),
            strophic: topology.strophic,
        };
        model.choices.extend(model.ossias.choices());
        let (omissions, errors) = choices::omissions(document, &topology.repeats, &ctx.index);
        model.omissions = omissions;
        errors.into_iter().for_each(|error| ctx.report(error));
        model.choices.extend(
            model
                .omissions
                .iter()
                .enumerate()
                .map(|(i, row)| row.choice(i)),
        );
        model.choices.sort_by_key(|point| (point.from, point.to));
        for point in &model.choices {
            if matches!(
                point.kind,
                ChoiceKind::OpenRepeat(_) | ChoiceKind::OptionalRepeat(_)
            ) {
                choices::check_repeat_signs(document, ctx, point);
            }
        }
        for error in topology.choice_faults(document, &model.choices, &ctx.index) {
            ctx.report(error);
        }
        let combinations = topology.combinations(document, &model, ctx);
        (model.alternatives, model.content) = ctx.attempt(combinations).ok_or(Refused)?;
        model.repeats = topology.repeats;
        model.jumps = topology.jumps.into();
        model.select_omission_ranges(&ctx.index);
        let times = model.check_times(document, ctx);
        ctx.attempt(times).ok_or(Refused)?;
        model.ossias.validate(document, &model, ctx);
        Ok(model)
    }
}

/// A notice about content that the music never comes to.
pub(crate) struct Warning {
    pub code: &'static str,
    pub kind: &'static str,
    pub pointer: String,
    pub measure: usize,
    pub event: Option<String>,
    pub message: String,
    pub related: Vec<Related>,
}

impl Warning {
    pub(crate) fn report(self, ctx: &mut Context<'_>) {
        let mut related = self.related;
        for related in &mut related {
            related.pointer = ctx.source_pointer(&related.pointer);
        }
        let measure = &ctx.index.measures()[self.measure].name;
        let pointer = ctx.source_pointer(&self.pointer);
        let length = related.iter().map(|related| related.pointer.len());
        let names = [measure, &self.event].into_iter().flatten();
        let length = pointer.len() + length.chain(names.map(String::len)).sum::<usize>();
        ctx.notices.push_with(length, || crate::Notice {
            code: self.code,
            kind: self.kind,
            pointer,
            severity: Severity::Warning,
            measure: measure.clone(),
            event: self.event,
            message: self.message,
            location: None,
            related,
        });
    }
}
