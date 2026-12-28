use super::*;
use crate::codes::*;
use crate::{decode::Wire, schema::Document, Diagnostic, Score};

/// Find the complementary short bars in the written navigation before note
/// records are available. An importer can then choose the bar alignment.
pub fn authored_short_measure_pairs(
    measures: &[crate::schema::Measure],
    routes: Option<&crate::schema::Routes>,
) -> std::result::Result<BTreeSet<(usize, usize)>, Diagnostic> {
    let (index, route) = measure_reading(measures, routes, &BTreeMap::new())?;
    Ok(short_measure_pairs(&index, &route))
}

/// Walk written measure cuts and route records before note relations are present.
pub fn authored_reading(
    measures: &[crate::schema::Measure],
    routes: &crate::schema::Routes,
) -> std::result::Result<Reading, Diagnostic> {
    measure_reading(measures, Some(routes), &BTreeMap::new()).map(|(_, reading)| reading)
}

/// Walk measure cuts with selected jump conditions expressed as counted passes.
pub fn authored_pass_reading(
    measures: &[crate::schema::Measure],
    routes: &crate::schema::Routes,
    selectors: &BTreeMap<usize, BTreeSet<u32>>,
) -> std::result::Result<Reading, Diagnostic> {
    measure_reading(measures, Some(routes), selectors).map(|(_, reading)| reading)
}

fn measure_reading(
    measures: &[crate::schema::Measure],
    routes: Option<&crate::schema::Routes>,
    selectors: &BTreeMap<usize, Numbers>,
) -> std::result::Result<(Index, Reading), Diagnostic> {
    let bars: Vec<_> = measures
        .iter()
        .map(|bar| crate::schema::Measure {
            id: bar.id.clone(),
            time: bar.time.clone(),
            length: bar.length.clone(),
            ..Default::default()
        })
        .collect();
    let mut value = serde_json::json!({
        "format_version": crate::FORMAT_VERSION,
        "derivation_rules": "standard/1",
        "music": {"parts": [], "measures": bars}
    });
    if let Some(routes) = routes {
        value["music"]["routes"] = serde_json::to_value(routes)
            .map_err(|error| Fault::new(INVALID_JSON, "/music/routes", error.to_string()))?;
    }
    let mut ctx = Context::new(crate::input::Source::default());
    Document::process(&mut value, &Default::default(), &mut ctx)?;
    ctx.check_references();
    ctx.first_error()?;
    let mut document: Document = serde_json::from_value(value)
        .map_err(|error| crate::decode::invalid(&Default::default(), error.to_string()))?;
    crate::index::build_measures(&[], &mut document.music.measures, &mut ctx);
    ctx.first_error()?;
    crate::canonical::normalize_cuts(&mut document, &mut ctx);
    ctx.first_error()?;
    let topology = topology::Topology::build(&document, &ctx.index)
        .map_err(|errors| errors.into_iter().next().expect("a reported error"))?;
    let mut route = topology.walk_with_passes(
        &ctx.index,
        &super::walk::Switches::default(),
        selectors,
        &mut super::walk::WalkBudget::new(None),
    )?;
    route.jumps = topology.jumps.into();
    Ok((ctx.index, route))
}

/// Why a section boundary is at its cut.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum BoundaryCause {
    /// The start or end of the score.
    ScoreEdge,
    /// A change of the time signature of the measure.
    MeterChange,
    /// A written barline.
    Barline,
    /// A repeat boundary; index into [RouteModel::repeats](crate::RouteModel::repeats).
    Repeat(usize),
    /// An ending boundary: repeat index and ending index.
    Ending(usize, usize),
    /// A jump target.
    Target,
    /// A jump; index into [RouteModel::jumps](crate::RouteModel::jumps).
    Jump(usize),
}

/// A cut at which the written topology divides the score into sections.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SectionBoundary {
    /// Where the boundary is.
    pub cut: RouteCut,
    /// Why it is there.
    pub cause: BoundaryCause,
}

impl Score {
    /// Section cuts come from the written topology. Consult the corresponding
    /// reading's transitions to determine whether a control executed.
    pub(crate) fn section_boundaries(&self) -> BTreeSet<SectionBoundary> {
        let index = self.index();
        let routes = self.routes();
        let count = index.measures().len();
        let mut cuts = BTreeSet::new();
        let mut add = |cut, cause| {
            cuts.insert(SectionBoundary { cut, cause });
        };
        for measure in [0, count] {
            add(RouteCut::start(measure), BoundaryCause::ScoreEdge);
        }
        for (i, repeat) in routes.repeats().iter().enumerate() {
            if routes.strophic == Some(i) {
                continue;
            }
            for at in repeat.range(index) {
                add(at.joined(index), BoundaryCause::Repeat(i));
            }
            for (j, ending) in repeat.endings.iter().enumerate() {
                for measure in [ending.first, ending.last + 1] {
                    add(RouteCut::start(measure), BoundaryCause::Ending(i, j));
                }
            }
        }
        let section_cut = |cut: RouteCut| {
            (cut.offset == Rational::ZERO || cut.offset == index.measures()[cut.measure].length)
                .then(|| cut.joined(index))
        };
        for (i, row) in routes.jumps().iter().enumerate() {
            if let Some(at) = section_cut(row.from) {
                add(at, BoundaryCause::Jump(i));
            }
        }
        let Document { music, .. } = self.document();
        if let Some(routes) = &music.routes {
            for target in routes.target.as_deref().unwrap_or(&[]) {
                if let Some(at) = index
                    .cut(&target.at)
                    .map(RouteCut::from)
                    .and_then(section_cut)
                {
                    add(at, BoundaryCause::Target);
                }
            }
        }
        for (i, bars) in index.measures().windows(2).enumerate() {
            if bars[0].meter != bars[1].meter {
                add(RouteCut::start(i + 1), BoundaryCause::MeterChange);
            }
        }
        for (measure, bar) in music.measures.iter().enumerate() {
            for row in bar.barlines.as_deref().unwrap_or(&[]) {
                if row
                    .style
                    .is_none_or(|style| style == crate::schema::BarlineKind::Regular)
                {
                    continue;
                }
                let cut = row.at.as_deref().map_or_else(
                    || RouteCut::end(index, measure),
                    |at| {
                        index
                            .local_cut(measure, at.parse().unwrap())
                            .unwrap()
                            .into()
                    },
                );
                add(cut.joined(index), BoundaryCause::Barline);
            }
        }
        cuts
    }

    /// Neighbouring route visits whose written short bars complete a
    /// nominal bar of either meter.
    pub(crate) fn short_measure_pairs(&self) -> BTreeSet<(usize, usize)> {
        short_measure_pairs(self.index(), self.routes().printed())
    }
}

fn short_measure_pairs(index: &Index, route: &Reading) -> BTreeSet<(usize, usize)> {
    let bars = index.measures();
    route
        .visits
        .windows(2)
        .filter_map(|pair| {
            let (left, right) = (pair[0].measure, pair[1].measure);
            let lengths = [bars[left].length, bars[right].length];
            let nominal = [
                bars[left].meter.nominal_length()?,
                bars[right].meter.nominal_length()?,
            ];
            let completes = lengths[0] < nominal[0]
                && lengths[1] < nominal[1]
                && nominal.contains(&lengths[0].checked_add(lengths[1]).ok()?);
            completes.then_some((left, right))
        })
        .collect()
}
