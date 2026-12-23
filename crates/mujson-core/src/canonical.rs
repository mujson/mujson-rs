//! Finish checks and serialization choices that need the written index.
mod local;
pub(crate) use local::{clef_position, require_grace_at};
mod signatures;
mod tables;

use crate::codes::DUPLICATE_SPAN;
use crate::decode::Wire;
use crate::decode::{Context, Result};
use crate::index::{CutSide, WrittenPosition};
use crate::names::Index;
use crate::scalar::{position, Cut, Rational};
use crate::{input::child, Diagnostic};

type Scope = (Option<usize>, u8, usize);

// The first table number of each container in the order of the canonical file.
// The directions of a measure have 0 to 5 (`direction_tables!`).
const BARLINES: usize = 6;
const SPANS: usize = 7;
const ROUTES: usize = SPANS + crate::schema::Spans::FIELDS.len();
const OMISSIONS: usize = ROUTES + crate::schema::Routes::FIELDS.len();

pub(crate) fn normalize_cuts(document: &mut crate::Document, ctx: &mut Context<'_>) -> Result<()> {
    for (path, code, keep_zero) in std::mem::take(&mut ctx.cuts) {
        let field = document
            .global_position_mut(&path)
            .expect("position field retains its address");
        let text = field.as_str();
        let at = ctx
            .index
            .cut(text)
            .ok_or_else(|| Diagnostic::error(code, &path, "Cut exceeds the measure length"))?;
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
            *field = canonical;
            ctx.notice(kind, &path);
        }
    }
    Ok(())
}

pub(crate) fn finish(
    document: &mut crate::Document,
    ctx: &mut Context<'_>,
) -> Result<(crate::RouteModel, crate::semantic::lyrics::Extents)> {
    normalize_cuts(document, ctx)?;
    local::finish(&document.music.parts, &mut document.music.measures, ctx)?;
    local::order_clefs(&mut document.music.measures, ctx);
    let tremolos = crate::semantic::spans::written(document, ctx)?;
    crate::appearance::normalize_text(document, ctx);
    crate::semantic::directions::compare_texts(document, ctx);
    crate::semantic::lyrics::normalize(document, ctx);
    let mut ossias = crate::OssiaModel::build(document, ctx)?;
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
    crate::semantic::spans::arpeggios(document, ctx)?;
    ctx.index.finish_heads();
    ossias.rebase_addresses(document, &ctx.original);
    let mut routes = crate::RouteModel::build(document, ossias, ctx)?;
    let extents = crate::semantic::check(document, &mut routes, &tremolos, ctx)?;
    routes.canonicalize_repeat_counts(document.music.routes.as_mut(), ctx);
    let music = &mut document.music;
    local::order_directions(&mut music.measures, ctx);
    ctx.notices.append(declaration_notices);
    tables::voices(music, ctx);
    signatures::check(music, ctx)?;
    tables::music(music, ctx);
    routes.ossias().check_written_keys(&ctx.index, music)?;
    crate::derivations::check_written_pitches(music, &ctx.index, &routes)?;
    finish_appearance(document, &routes, &extents, ctx)?;
    for double in crate::semantic::spans::doubles(document) {
        ctx.diagnostics.push(Diagnostic::error(
            DUPLICATE_SPAN,
            &format!("/music/spans/{}/{}", double.table, double.row),
            "The span repeats another one, which has the same fields and appearance",
        ));
    }
    routes.rebase_addresses(document, &ctx.original);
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
    if ctx.diagnostics.is_empty() {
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
        ctx.notice("record_order", path);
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
