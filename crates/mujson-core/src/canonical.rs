//! Finish checks and serialization choices that need the written index.
mod local;
pub(crate) use local::{clef_position, require_grace_at};
mod signatures;
mod tables;

use crate::codes::DUPLICATE_SPAN;
use crate::decode::Wire;
use crate::decode::{Context, Refused, Result};
use crate::derivations::{Cache, Inputs};
use crate::index::{CutSide, WrittenPosition};
use crate::names::Index;
use crate::scalar::{position, Cut, Rational};
use crate::{input::child, message, Fault};

type Scope = (Option<usize>, u8, usize);

// The first table number of each container in the order of the canonical file.
// The directions of a measure have 0 to 5 (`direction_tables!`).
const BARLINES: usize = 6;
const SPANS: usize = 7;
const ROUTES: usize = SPANS + crate::schema::Spans::FIELDS.len();
const OMISSIONS: usize = ROUTES + crate::schema::Routes::FIELDS.len();

pub(crate) fn normalize_cuts(document: &mut crate::Document, ctx: &mut Context<'_>) {
    for (path, code, keep_zero) in std::mem::take(&mut ctx.cuts) {
        let field = document
            .global_position_mut(&path)
            .expect("position field retains its address");
        let text = field.as_str();
        let Some(at) = ctx.index.cut(text) else {
            let (name, cut) = position(text).expect("checked position");
            let measure = ctx.index.measure_ordinal(name).expect("checked measure");
            ctx.report(beyond_measure(&ctx.index, code, &path, measure, cut));
            continue;
        };
        let (measure, _) = position(text).expect("checked position");
        let (canonical, kind) = if at.offset == ctx.index.measures[at.measure].length {
            (format!("{measure}@end"), "equivalent_spelling")
        } else if at.offset == Rational::ZERO && !keep_zero {
            (measure.to_owned(), "zero_position_offset")
        } else if text.contains('@') {
            (format!("{measure}@{}", at.offset), "equivalent_spelling")
        } else {
            continue;
        };
        if canonical != text {
            let written = std::mem::replace(field, canonical);
            crate::scalar::spelling_notice(kind, &path, &written, field, ctx);
        }
    }
}

/// The error of a cut after the end of its measure.
fn beyond_measure(
    index: &Index,
    code: &'static str,
    path: &str,
    measure: usize,
    cut: impl std::fmt::Display,
) -> Fault {
    let bar = &index.measures[measure];
    let name = message::measure(Some(measure), bar.name.as_deref());
    let length = message::quarters(bar.length);
    let message = format!(
        "The offset {cut} is after the end of {name}, which is {length} long. Write an offset up to \
         {}, or \"end\".",
        bar.length
    );
    Fault::new(code, path, message)
}

/// The checks of the relations between records. `ctx.sound()?` ends a step that the next one builds
/// on; the checks of one step report their errors together.
pub(crate) fn finish(
    document: &mut crate::Document,
    ctx: &mut Context<'_>,
) -> std::result::Result<(crate::RouteModel, crate::semantic::lyrics::Extents), Refused> {
    normalize_cuts(document, ctx);
    local::finish(&document.music.parts, &mut document.music.measures, ctx);
    ctx.sound()?;
    local::order_clefs(&mut document.music.measures, ctx);
    let tremolos = crate::semantic::spans::written(document, ctx);
    // What follows needs the ends of the spans, which are sound, and not their extents.
    let errors = ctx.errors();
    crate::appearance::normalize_text(document, ctx);
    crate::semantic::directions::compare_texts(document, ctx);
    crate::semantic::lyrics::normalize(document, ctx);
    let ossias = crate::OssiaModel::build(document, ctx);
    let mut ossias = ctx.attempt(ossias).ok_or(Refused)?;
    if ctx.errors() > errors {
        return Err(Refused);
    }
    // Ossia extents determine their final declaration order. Finish the written
    // head table in that order before routes name heads, keeping notice order.
    let notices = std::mem::take(&mut ctx.notices);
    let ranks = tables::declarations(&mut document.music, ctx, &ossias);
    let declaration_notices = std::mem::replace(&mut ctx.notices, notices);
    if !ranks.staves.is_empty() || !ranks.voices.is_empty() {
        ctx.index.rerank(&ranks.staves, &ranks.voices);
        // Of the rows ordered before, only clefs can stand on an ossia staff.
        local::order_clefs(&mut document.music.measures, ctx);
    }
    crate::semantic::spans::arpeggios(document, ctx);
    ctx.index.finish_heads();
    ossias.rebase_addresses(document, &ctx.original);
    let mut routes = crate::RouteModel::build(document, ossias, ctx)?;
    let extents = crate::semantic::check(document, &mut routes, &tremolos, ctx);
    let extents = ctx.attempt(extents).ok_or(Refused)?;
    routes.canonicalize_repeat_counts(document.music.routes.as_mut(), ctx);
    let music = &mut document.music;
    local::order_directions(&mut music.measures, ctx);
    ctx.notices.append(declaration_notices);
    tables::voices(music, ctx);
    signatures::check(music, ctx);
    crate::tablature::check(music, ctx);
    tables::music(music, ctx);
    let keys = routes.ossias().check_written_keys(&ctx.index, music);
    ctx.attempt(keys);
    let pitches = crate::derivations::check_written_pitches(music, &ctx.index, &routes);
    ctx.attempt(pitches);
    let appearance = finish_appearance(document, &routes, &extents, ctx);
    ctx.attempt(appearance);
    routes.rebase_addresses(document, &ctx.original);
    let doubles = if ctx.refuses() {
        crate::semantic::spans::doubles(document)
    } else {
        let cache = Cache::new(document, &ctx.index);
        let input = Inputs::from_records(document, &ctx.index, &routes, &extents, &cache);
        crate::semantic::spans::effective_doubles(&input)
    };
    for double in doubles {
        let table = double.table;
        let error = Fault::new(
            DUPLICATE_SPAN,
            format!("/music/spans/{table}/{}", double.row),
            "This span is there twice: another one has the same fields and the same look.",
        );
        ctx.diagnostics.push(error.with_related(
            format!("/music/spans/{table}/{}", double.first),
            "first written here",
        ));
    }
    Ok((routes, extents))
}

fn finish_appearance(
    document: &mut crate::Document,
    routes: &crate::RouteModel,
    extents: &crate::semantic::lyrics::Extents,
    ctx: &mut Context<'_>,
) -> Result<()> {
    if ctx.appearance_order.iter().all(|table| table == "global") {
        return Ok(());
    }
    if !ctx.refuses() {
        crate::appearance::check(document, routes, extents, ctx)?;
    }
    if let Some(appearance) = &mut document.appearance {
        tables::appearance(appearance, &document.music, ctx)?;
    }
    Ok(())
}

fn remove_rows<T>(rows: &mut Vec<T>, path: &str, ctx: &mut Context<'_>, remove: &[usize]) {
    if remove.is_empty() {
        return;
    }
    let keep: Vec<_> = (0..rows.len())
        .filter(|i| remove.binary_search(i).is_err())
        .collect();
    ctx.reorder_records(path, &keep);
    for &i in remove.iter().rev() {
        rows.remove(i);
    }
}

fn sorted<T, K: Ord>(
    rows: &mut Vec<T>,
    path: &str,
    ctx: &mut Context<'_>,
    mut key: impl FnMut(&T, &Index) -> K,
) {
    let keys: Vec<_> = rows.iter().map(|row| key(row, &ctx.index)).collect();
    if !keys.iter().is_sorted() {
        ctx.notice(
            "record_order",
            path,
            format_args!(
                "The canonical form writes the entries of {} in another order.",
                message::place(path)
            ),
        );
        let mut order: Vec<_> = (0..rows.len()).collect();
        order.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
        ctx.reorder_records(path, &order);
        let mut old: Vec<_> = std::mem::take(rows).into_iter().map(Some).collect();
        rows.extend(
            order
                .into_iter()
                .map(|old_index| old[old_index].take().unwrap()),
        );
    }
}

const ZERO: Cut = Cut::Offset(Rational::ZERO);
