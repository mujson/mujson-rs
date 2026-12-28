use super::*;
use crate::codes::*;
use crate::index::WrittenRecord;
use crate::printed_text::PrintedText;
use crate::schema::{Barline, Measure, MeasureContext, Part};
use std::collections::{BTreeMap, BTreeSet};

macro_rules! direction_tables {
    ($operation:ident, $rows:ident) => {
        $operation!($rows, rehearsal, 0, INVALID_DIRECTION_POSITION, None);
        $operation!($rows, harmony, 1, INVALID_DIRECTION_POSITION, |row| Some(
            row.staff.as_str()
        ));
        $operation!($rows, figured_bass, 2, INVALID_DIRECTION_POSITION, |row| {
            Some(row.staff.as_str())
        });
        $operation!($rows, dynamic, 3, INVALID_DIRECTION_POSITION, |row| row
            .scope
            .as_deref());
        $operation!($rows, text, 4, INVALID_TEXT_ANNOTATION, |row| Some(
            row.staff.as_str()
        ));
        $operation!($rows, tempo, 5, INVALID_SCORE_TEMPO_POINT, None);
    };
}

pub(super) fn finish(parts: &[Part], measures: &mut [Measure], ctx: &mut Context<'_>) {
    let mut clefs = BTreeSet::new();
    for (measure, row) in measures.iter_mut().enumerate() {
        let path = child("/music/measures", measure);
        ctx.measure.clone_from(&row.id);
        barlines(&mut row.barlines, measure, &path, ctx);
        if let Some(context) = &mut row.context {
            let path = child(&path, "context");
            context_tables(context, measure, &path, &mut clefs, ctx);
            label_defaults(context, parts, &child(&path, "label"), ctx);
            if context.clef.is_none()
                && context.key.is_none()
                && context.time.is_none()
                && context.transpose.is_none()
                && context.label.is_none()
            {
                row.context = None;
            }
        }
        if let Some(rows) = &mut row.directions {
            macro_rules! resolve {
                ($rows:ident, $field:ident, $kind:literal, $code:expr, $($scope:tt)*) => {
                    let path = child(&child(&path, "directions"), stringify!($field));
                    for (i, row) in $rows.$field.iter_mut().flatten().enumerate() {
                        let at = ctx.index.local_position(measure, row.at.as_deref(), ZERO);
                        let Some(at) = at else {
                            let at = row.at.as_deref().unwrap_or_default();
                            let path = child(&path, i);
                            ctx.report(beyond_measure(&ctx.index, $code, &path, measure, at));
                            continue;
                        };
                        if row.at.as_deref().is_some_and(|at| at != "end")
                            && at.offset == ctx.index.measures[measure].length
                        {
                            let written = row.at.replace("end".into()).unwrap_or_default();
                            let path = child(&child(&path, i), "at");
                            crate::scalar::spelling_notice(
                                "equivalent_spelling",
                                &path,
                                &written,
                                "end",
                                ctx,
                            );
                        }
                        ctx.index.remember_name(
                            row.id.as_deref(),
                            WrittenRecord {
                                start: at,
                                end: None,
                                row: ($kind, i),
                            },
                        );
                    }
                };
            }
            direction_tables!(resolve, rows);
        }
    }
    ctx.measure = None;
}

pub(super) fn order_directions(measures: &mut [Measure], ctx: &mut Context<'_>) {
    macro_rules! scope {
        ($row:ident, None) => {
            None
        };
        ($row:ident, |$binding:ident| $expr:expr) => {{
            let $binding = $row;
            $expr
        }};
    }
    for (measure, bar) in measures.iter_mut().enumerate() {
        ctx.measure.clone_from(&bar.id);
        let Some(tables) = &mut bar.directions else {
            continue;
        };
        macro_rules! order {
            ($tables:ident, $field:ident, $kind:literal, $code:expr, $($scope:tt)*) => {
                if let Some(rows) = &mut $tables.$field {
                    let path = format!("/music/measures/{measure}/directions/{}", stringify!($field));
                    sorted(rows, &path, ctx, |row, index| {
                        (index.cut_in_measure(measure, row.at.as_deref()), index.scope_rank(scope!(row, $($scope)*)))
                    });
                    for (i, row) in rows.iter().enumerate() {
                        let start = ctx.index.cut_in_measure(measure, row.at.as_deref()).into();
                        let start = super::tables::scoped_cut(start, ctx.index.scope_rank(scope!(row, $($scope)*)));
                        ctx.index.remember_name(row.id.as_deref(), WrittenRecord { start, end: None, row: ($kind, i) });
                        ctx.index.rebase_name(row.id.as_deref(), &child(&path, i));
                    }
                }
            };
        }
        direction_tables!(order, tables);
    }
    ctx.measure = None;
}

pub(crate) fn clef_position(
    at: WrittenPosition,
    local: Option<&str>,
    after_graces: Option<bool>,
) -> WrittenPosition {
    if after_graces == Some(true) {
        at.with_side(CutSide::AfterGraces)
    } else if local == Some("0") {
        at.with_side(CutSide::AfterBarline)
    } else {
        at
    }
}

/// The default of a label's full name is the name of its part; a part without
/// a name has none to insert.
fn label_defaults(context: &MeasureContext, parts: &[Part], path: &str, ctx: &mut Context<'_>) {
    for (i, row) in context.label.iter().flatten().enumerate() {
        let named = parts
            .iter()
            .any(|part| part.id.as_ref() == Some(&row.part) && part.name.is_some());
        let text = PrintedText::parse(&row.name).expect("checked text");
        if text.has_auto() && !named {
            ctx.report(crate::scalar::no_default_text(
                child(&child(path, i), "name"),
                &format!("part {} has no \"name\"", message::quote(&row.part)),
            ));
        }
    }
}

struct ContextRecord<'a> {
    at: Option<&'a str>,
    scope: Option<&'a str>,
    after_graces: Option<bool>,
    omit: bool,
}

fn context_tables(
    context: &mut MeasureContext,
    measure: usize,
    path: &str,
    clefs: &mut BTreeSet<String>,
    ctx: &mut Context<'_>,
) {
    macro_rules! table {
        ($table:ident, $type:ident, $row:ident, $at:expr, $scope:expr, $after_graces:expr, $omit:expr) => {
            if let Some(rows) = &mut context.$table {
                let read: fn(&crate::schema::$type) -> ContextRecord<'_> = |$row| ContextRecord {
                    at: $at,
                    scope: $scope,
                    after_graces: $after_graces,
                    omit: $omit,
                };
                context_table(
                    rows,
                    measure,
                    crate::schema::ContextKind::$type,
                    &child(path, crate::schema::ContextKind::$type.table()),
                    clefs,
                    ctx,
                    read,
                );
                if rows.is_empty() {
                    context.$table = None;
                }
            }
        };
    }
    table!(
        clef,
        Clef,
        row,
        row.at.as_deref(),
        Some(row.staff.as_str()),
        row.after_graces,
        false
    );
    table!(
        key,
        Key,
        row,
        row.at.as_deref(),
        row.scope.as_deref(),
        None,
        false
    );
    table!(time, Time, row, None, Some(row.scope.as_str()), None, false);
    table!(
        transpose,
        Transpose,
        row,
        row.at.as_deref(),
        Some(row.part.as_str()),
        None,
        row.transpose == "+P1" && row.key_signature.is_none()
    );
    table!(
        label,
        Label,
        row,
        row.at.as_deref(),
        Some(row.part.as_str()),
        None,
        false
    );
}

fn context_table<T>(
    rows: &mut Vec<T>,
    measure: usize,
    kind: crate::schema::ContextKind,
    path: &str,
    clefs: &mut BTreeSet<String>,
    ctx: &mut Context<'_>,
    read: impl for<'a> Fn(&'a T) -> ContextRecord<'a>,
) {
    let errors = ctx.errors();
    let mut seen = BTreeMap::new();
    let mut omit = Vec::new();
    for (i, row) in rows.iter().map(&read).enumerate() {
        let place = (measure, i);
        let result = context_row(&row, place, kind, path, &mut seen, ctx);
        if ctx.attempt(result) == Some(true) {
            let path = child(&child(path, i), "transpose");
            crate::scalar::fixed_default(&path, "\"+P1\" at the start of the score", ctx);
            omit.push(i);
        }
    }
    if kind == crate::schema::ContextKind::Clef {
        clefs.extend(
            rows.iter()
                .map(&read)
                .filter(|row| row.at.is_none())
                .filter_map(|row| row.scope.map(str::to_owned)),
        );
        for (i, row) in rows.iter().map(&read).enumerate() {
            if row.at == Some("0") && !clefs.contains(row.scope.unwrap()) {
                ctx.report(Fault::new(
                    INVALID_CONTEXT,
                    child(&child(path, i), "at"),
                    format!(
                        "\"at\": \"0\" is a clef printed after the barline, and staff {} has no clef \
                         before it. Leave \"at\" out for the first clef.",
                        message::quote(row.scope.unwrap_or_default())
                    ),
                ));
            }
        }
        clefs.extend(
            rows.iter()
                .map(&read)
                .filter_map(|row| row.scope.map(str::to_owned)),
        );
    }
    remove_rows(rows, path, ctx, &omit);
    // A refused row may have no place in the measure.
    if kind != crate::schema::ContextKind::Clef && ctx.errors() == errors {
        sorted(rows, path, ctx, |row, index| {
            let row = read(row);
            (
                index.cut_in_measure(measure, row.at),
                index.scope_rank(row.scope),
            )
        });
    }
}

/// The places of the rows so far: offset, whether `at` is written, and scope.
type Places<'a> = BTreeMap<(Rational, bool, Option<&'a str>), usize>;

/// Checks a row of a context table at a measure and a row number. The result is whether the row
/// says nothing and is left out.
fn context_row<'a>(
    row: &ContextRecord<'a>,
    (measure, i): (usize, usize),
    kind: crate::schema::ContextKind,
    path: &str,
    seen: &mut Places<'a>,
    ctx: &Context<'_>,
) -> Result<bool> {
    use crate::schema::ContextKind;
    let table = path;
    let path = child(path, i);
    let noun = match kind {
        ContextKind::Clef => "clef",
        ContextKind::Key => "key signature",
        ContextKind::Time => "time signature",
        ContextKind::Transpose => "transposition",
        ContextKind::Label => "part name",
    };
    let invalid =
        |field, message: String| Fault::new(INVALID_CONTEXT, child(&path, field), message);
    let bar = &ctx.index.measures[measure];
    let at = ctx.index.local_position(measure, row.at, ZERO);
    let Some(at) = at.filter(|at| at.offset < bar.length) else {
        let message = format!(
            "The offset {} is not before the end of {}, which is {} long. A {noun} at the end of a \
             measure is written in the next one.",
            row.at.unwrap_or_default(),
            message::measure(Some(measure), bar.name.as_deref()),
            message::quarters(bar.length)
        );
        return Err(invalid("at", message));
    };
    let explicit = row.at.is_some();
    let zero = at.offset == Rational::ZERO;
    if zero && explicit && kind != ContextKind::Clef {
        let message = format!(
            "\"at\" is 0, the start of the measure. Leave it out: a {noun} without \"at\" stands there."
        );
        return Err(invalid("at", message));
    }
    if let Some(first) = seen.insert((at.offset, explicit, row.scope), i) {
        let scope = row
            .scope
            .map_or_else(|| "the whole score".into(), message::quote);
        let message = format!("This is the second {noun} at the same place for {scope}.");
        return Err(Fault::new(INVALID_CONTEXT, &path, message)
            .with_related(child(table, first), "the first one is here"));
    }
    if row.after_graces == Some(true) {
        if !explicit {
            let message =
                "A clef after the grace notes at the start of a measure needs \"at\": \"0\".";
            return Err(invalid("after_graces", message.into()));
        }
        require_grace_at(ctx, row.after_graces, row.scope, at, &path)?;
    }
    if measure == 0 && zero && kind == ContextKind::Label {
        let message =
            "The name of a part at the start of the score is the \"name\" of the part. A \
                       label only changes it later.";
        return Err(Fault::new(INVALID_CONTEXT, &path, message));
    }
    Ok(measure == 0 && zero && row.omit)
}

pub(super) fn order_clefs(measures: &mut [Measure], ctx: &mut Context<'_>) {
    for (measure, bar) in measures.iter_mut().enumerate() {
        let Some(rows) = bar.context.as_mut().and_then(|row| row.clef.as_mut()) else {
            continue;
        };
        ctx.measure.clone_from(&bar.id);
        let path = format!("/music/measures/{measure}/context/clef");
        sorted(rows, &path, ctx, |row, index| {
            let at = index.cut_in_measure(measure, row.at.as_deref()).into();
            (
                clef_position(at, row.at.as_deref(), row.after_graces),
                index.scope_rank(Some(&row.staff)),
            )
        });
    }
    ctx.measure = None;
}

pub(crate) fn require_grace_at(
    ctx: &Context<'_>,
    after_graces: Option<bool>,
    scope: Option<&str>,
    at: WrittenPosition,
    path: &str,
) -> Result<()> {
    if after_graces == Some(true) && !ctx.index.has_before_grace(at, scope) {
        let scope = scope.map_or_else(String::new, |scope| {
            format!(" in {}", message::quote(scope))
        });
        let message = format!(
            "\"after_graces\" is true, and there are no grace notes before a note at this place{scope}."
        );
        return Err(Fault::new(
            INVALID_AFTER_GRACES,
            child(path, "after_graces"),
            message,
        ));
    }
    Ok(())
}

fn barlines(rows: &mut Option<Vec<Barline>>, measure: usize, path: &str, ctx: &mut Context<'_>) {
    let Some(list) = rows else { return };
    let before = ctx.errors();
    let path = child(path, "barlines");
    let length = ctx.index.measures[measure].length;
    let mut places = BTreeMap::new();
    let mut interior = BTreeMap::<Rational, Vec<Scope>>::new();
    for (i, row) in list.iter_mut().enumerate() {
        let here = child(&path, i);
        let at = ctx
            .index
            .local_position(measure, row.at.as_deref(), Cut::End);
        let Some(at) = at else {
            let at = row.at.as_deref().unwrap_or_default();
            ctx.report(beyond_measure(
                &ctx.index,
                INVALID_BARLINE,
                &here,
                measure,
                at,
            ));
            continue;
        };
        let scope = ctx.index.scope_rank(row.scope.as_deref());
        if let Some(&(first, _)) = places.get(&(at.offset, scope)) {
            let message = format!(
                "This is the second barline at the same place for {}.",
                row.scope
                    .as_deref()
                    .map_or_else(|| "the whole score".into(), message::quote)
            );
            let error = Fault::new(DUPLICATE_BARLINE_PLACE, &here, message);
            ctx.report(error.with_related(child(&path, first), "the first one is here"));
            continue;
        }
        places.insert((at.offset, scope), (i, row.style.is_some()));
        if at.offset == length && row.at.take().is_some() {
            ctx.notice(
                "equivalent_spelling",
                child(&here, "at"),
                format_args!("A barline without \"at\" stands at the end of the measure. It can be left out."),
            );
        }
        if at.offset > Rational::ZERO && at.offset < length {
            if row.style == Some(crate::schema::BarlineKind::None) {
                ctx.report(Fault::new(
                    INVALID_BARLINE,
                    &here,
                    "This barline has the style \"none\" and stands inside the measure, where it means \
                     nothing. Leave it out, or give it a visible style.",
                ));
                continue;
            }
            interior.entry(at.offset).or_default().push(scope);
        }
    }
    crossed_barlines(ctx, measure, &interior);
    if ctx.errors() != before {
        return;
    }
    let mut omitted = Vec::new();
    for (i, row) in list.iter().enumerate() {
        let (part, level, _) = ctx.index.scope_rank(row.scope.as_deref());
        let score = places.get(&(length, (None, 0, 0))).map(|(_, style)| style);
        let wide = match (part, level) {
            (None, _) => None,
            (Some(owner), 1) => places
                .iter()
                .find_map(|(&(at, (p, l, _)), (_, style))| {
                    (at == length && p == Some(owner) && l == 0).then_some(style)
                })
                .or(score),
            _ => score,
        };
        if row.at.is_none()
            && row.style.is_none()
            && row.id.is_none()
            && row.marks.is_none()
            && !wide.copied().unwrap_or(false)
        {
            ctx.notice(
                "unreferenced_barline",
                child(&path, i),
                format_args!(
                    "This barline has no style, no mark and no name. The ordinary barline at the end \
                     of a measure is there without being written."
                ),
            );
            omitted.push(i);
        }
    }
    remove_rows(list, &path, ctx, &omitted);
    sorted(list, &path, ctx, |row, index| {
        let mut written = row.clone();
        written.id = None;
        (
            index.local_position(measure, row.at.as_deref(), Cut::End),
            index.scope_rank(row.scope.as_deref()),
            serde_json::to_vec(&written).expect("checked barline"),
        )
    });
    for (i, row) in list.iter().enumerate() {
        let start = ctx
            .index
            .local_position(measure, row.at.as_deref(), Cut::End)
            .expect("checked barline cut");
        let start = super::tables::scoped_cut(start, ctx.index.scope_rank(row.scope.as_deref()));
        ctx.index.remember_name(
            row.id.as_deref(),
            WrittenRecord {
                start,
                end: None,
                row: (BARLINES, i),
            },
        );
        ctx.index.rebase_name(row.id.as_deref(), &child(&path, i));
    }
    if list.is_empty() {
        *rows = None;
    }
}

fn crossed_barlines(
    ctx: &mut Context<'_>,
    measure: usize,
    interior: &BTreeMap<Rational, Vec<Scope>>,
) {
    use std::ops::Bound::Excluded;
    if interior.is_empty() {
        return;
    }
    for voice in &ctx.index.measures[measure].voices {
        let mut tuplet_staff = BTreeMap::<usize, BTreeSet<WrittenPosition>>::new();
        for item in &voice.items {
            if item.grace.is_some() {
                continue;
            }
            for head in &item.heads {
                for &parent in &item.tuplets {
                    // Only the scope fields matter for coverage.
                    let at = head.position;
                    tuplet_staff
                        .entry(parent)
                        .or_default()
                        .insert(WrittenPosition {
                            part: at.part,
                            staff: at.staff,
                            voice: at.voice,
                            ..WrittenPosition::default()
                        });
                }
                if interior
                    .range((Excluded(item.onset), Excluded(item.end)))
                    .any(|(_, cuts)| {
                        cuts.iter()
                            .any(|&cut| ctx.index.scope_covers(cut, head.position))
                    })
                {
                    ctx.diagnostics.push(Fault::new(
                        CROSSED_INTERIOR_BARLINE,
                        &head.pointer,
                        "This item goes across a barline inside the measure. Split it there and tie the notes.",
                    ));
                }
            }
        }
        for (parent, staves) in tuplet_staff {
            let item = &voice.items[parent];
            if interior
                .range((Excluded(item.onset), Excluded(item.end)))
                .any(|(_, cuts)| {
                    cuts.iter()
                        .any(|&cut| staves.iter().any(|&at| ctx.index.scope_covers(cut, at)))
                })
            {
                ctx.diagnostics.push(Fault::new(
                    INVALID_TUPLET_BARLINE,
                    item.pointer.as_str(),
                    "This tuplet goes across a barline inside the measure. End it there.",
                ));
            }
        }
    }
}
