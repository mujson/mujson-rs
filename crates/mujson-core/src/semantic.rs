//! Semantic relationships between the checked written records and route visits.
use crate::codes::*;
pub(crate) mod directions;
pub(crate) mod lyrics;
pub(crate) mod marks;
pub(crate) mod spans;
mod ties;

use crate::decode::{Context, Result};
use crate::index::time;
use crate::routes::RouteCut;
use crate::{
    GraceAttachment, HeadIndex, Index, ItemIndex, Rational, Reading, ReadingView, RouteModel,
    VoiceIndex,
};

#[derive(Clone, Copy)]
pub(crate) struct Head<'a> {
    pub(crate) voice: &'a VoiceIndex,
    pub(crate) item: &'a ItemIndex,
    pub(crate) head: &'a HeadIndex,
}

impl<'a> Head<'a> {
    pub(crate) fn indexed(index: &'a Index, id: crate::index::HeadId) -> Self {
        let [m, v, i, h] = index.locate_head(id);
        let voice = &index.measures()[m].voices[v];
        let item = &voice.items[i];
        let head = &item.heads[h];
        Self { voice, item, head }
    }

    pub(crate) fn named(index: &'a Index, name: &str) -> Option<Self> {
        let at = index.written_position(name)?;
        let voice = index.measures()[at.measure]
            .voices
            .iter()
            .find(|voice| Some(index.rank(&voice.name)) == at.voice)?;
        let item = voice.items.get(at.item?)?;
        let head = item.heads.get(at.head?)?;
        Some(Self { voice, item, head })
    }

    pub(crate) fn cut(self) -> RouteCut {
        self.head.position.into()
    }

    fn host(self) -> &'a ItemIndex {
        match self.item.grace {
            Some(GraceAttachment::Before(host) | GraceAttachment::After(host)) => {
                &self.voice.items[host]
            }
            None => self.item,
        }
    }

    fn selected(self, reading: &ReadingView<'_>, occurrence: usize) -> bool {
        reading.selects(
            occurrence,
            &reading.route.visits[occurrence - 1],
            self.voice,
            self.item,
            self.head,
        )
    }
}

pub(crate) fn check(
    document: &crate::Document,
    routes: &mut RouteModel,
    tremolos: &spans::Tremolos,
    ctx: &mut Context<'_>,
) -> Result<lyrics::Extents> {
    spans::routed(document, routes, ctx);
    directions::returns(document, routes, ctx);
    let rounds = lyrics::Rounds::new(document, &ctx.index, routes.containing());
    let extents = lyrics::extents(document, &ctx.index, |part, line, note| {
        rounds.of(part, line, note)
    });
    let lyrics = lyrics::validate_written(
        document,
        &ctx.index,
        &rounds,
        &extents,
        &mut ctx.diagnostics,
    );
    let lyric_notices = lyrics::check_passes(routes, &ctx.index, &lyrics, &mut ctx.diagnostics)?;
    let ties::TieReadingResult {
        notices,
        connections,
        gaps,
    } = ties::validate_readings(
        document,
        routes,
        tremolos,
        &lyrics,
        &ctx.index,
        &mut ctx.diagnostics,
    )?;
    routes.tie_edges = connections;
    routes.tie_gaps = gaps;
    for (pointer, measure, event) in lyric_notices {
        crate::routes::warning(
            ctx,
            LYRIC_TIMES_EXCEED_ROUTE,
            "lyric_times_exceed_route",
            &pointer,
            measure,
            Some(event),
        );
    }
    for (pointer, measure, event) in notices {
        crate::routes::warning(
            ctx,
            TIE_TIMES_EXCEED_ROUTE,
            "tie_times_exceed_route",
            &pointer,
            measure,
            Some(event),
        );
    }
    Ok(extents)
}

/// Coordinates of the existing visits on the performance clock. Adjacent
/// visits have a shared boundary even when their written cuts are distant.
struct VisitClock(Vec<Rational>);

impl VisitClock {
    fn new(reading: &Reading) -> Result<Self> {
        let mut elapsed = Rational::ZERO;
        let mut starts = Vec::with_capacity(reading.visits.len());
        for visit in &reading.visits {
            let at = time(elapsed.checked_sub(visit.from), "/music/routes")?;
            starts.push(at);
            elapsed = time(at.checked_add(visit.to), "/music/routes")?;
        }
        Ok(Self(starts))
    }

    fn at(&self, occurrence: usize, offset: Rational) -> Result<Rational> {
        time(self.0[occurrence - 1].checked_add(offset), "/music/routes")
    }
}
