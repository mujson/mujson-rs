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

pub(super) fn finish(
    parts: &[Part],
    measures: &mut [Measure],
    ctx: &mut Context<'_>,
) -> Result<()> {
    let mut clefs = BTreeSet::new();
    for (measure, row) in measures.iter_mut().enumerate() {
        let path = child("/music/measures", measure);
        ctx.measure.clone_from(&row.id);
        barlines(&mut row.barlines, measure, &path, ctx)?;
        if let Some(context) = &mut row.context {
            let path = child(&path, "context");
            context_tables(context, measure, &path, &mut clefs, ctx)?;
            label_defaults(context, parts, &child(&path, "label"))?;
            if context.clef.is_none()
                && context.key.is_none()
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
                        let at = ctx
                            .index
                            .local_position(measure, row.at.as_deref(), ZERO)
                            .ok_or_else(|| {
                                Diagnostic::error(
                                    $code,
                                    &child(&path, i),
                                    "Direction cut exceeds the measure length",
                                )
                            })?;
                        if row.at.as_deref().is_some_and(|at| at != "end")
                            && at.offset == ctx.index.measures[measure].length
                        {
                            row.at = Some("end".into());
                            ctx.notice("equivalent_spelling", &child(&child(&path, i), "at"));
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
    Ok(())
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
fn label_defaults(context: &MeasureContext, parts: &[Part], path: &str) -> Result<()> {
    for (i, row) in context.label.iter().flatten().enumerate() {
        let named = parts
            .iter()
            .any(|part| part.id.as_ref() == Some(&row.part) && part.name.is_some());
        let text = PrintedText::parse(&row.name).expect("checked text");
        if text.has_auto() && !named {
            return Err(Diagnostic::error(
                PRINTED_TEXT_AUTO_UNAVAILABLE,
                &child(&child(path, i), "name"),
                "This part has no name for ${auto}",
            ));
        }
    }
    Ok(())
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
) -> Result<()> {
    macro_rules! table {
        ($table:ident, $type:ident, $row:ident, $scope:expr, $after_graces:expr, $omit:expr) => {
            if let Some(rows) = &mut context.$table {
                let read: fn(&crate::schema::$type) -> ContextRecord<'_> = |$row| ContextRecord {
                    at: $row.at.as_deref(),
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
                )?;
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
        Some(row.staff.as_str()),
        row.after_graces,
        false
    );
    table!(key, Key, row, row.scope.as_deref(), None, false);
    table!(
        transpose,
        Transpose,
        row,
        Some(row.part.as_str()),
        None,
        row.transpose == "+P1" && row.key_signature.is_none()
    );
    table!(label, Label, row, Some(row.part.as_str()), None, false);
    Ok(())
}

fn context_table<T>(
    rows: &mut Vec<T>,
    measure: usize,
    kind: crate::schema::ContextKind,
    path: &str,
    clefs: &mut BTreeSet<String>,
    ctx: &mut Context<'_>,
    read: impl for<'a> Fn(&'a T) -> ContextRecord<'a>,
) -> Result<()> {
    let length = ctx.index.measures[measure].length;
    let mut seen = BTreeSet::new();
    let mut omit = Vec::new();
    for (i, row) in rows.iter().map(&read).enumerate() {
        let path = child(path, i);
        let invalid =
            |field, message| Diagnostic::error(INVALID_CONTEXT, &child(&path, field), message);
        let at = ctx
            .index
            .local_position(measure, row.at, ZERO)
            .filter(|at| at.offset < length)
            .ok_or_else(|| {
                invalid(
                    "at",
                    "Context changes must be before the written measure end",
                )
            })?;
        let explicit = row.at.is_some();
        let zero = at.offset == Rational::ZERO;
        if zero && explicit && kind != crate::schema::ContextKind::Clef {
            return Err(invalid("at", "Omit at for a change at the barline"));
        }
        if !seen.insert((at.offset, explicit, row.scope)) {
            return Err(Diagnostic::error(
                INVALID_CONTEXT,
                &path,
                "Duplicate context row at this cut and scope",
            ));
        }
        if row.after_graces == Some(true) {
            if !explicit {
                return Err(invalid(
                    "after_graces",
                    r#"Use at: "0" for a clef after leading graces"#,
                ));
            }
            require_grace_at(ctx, row.after_graces, row.scope, at, &path)?;
        }
        if measure == 0 && zero {
            if kind == crate::schema::ContextKind::Label {
                return Err(Diagnostic::error(
                    INVALID_CONTEXT,
                    &path,
                    "Write the initial label as the Part name",
                ));
            }
            if row.omit {
                ctx.notice("fixed_default", &child(&path, "transpose"));
                omit.push(i);
            }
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
                return Err(Diagnostic::error(
                    INVALID_CONTEXT,
                    &child(&child(path, i), "at"),
                    "A clef after the barline requires a preceding clef",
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
    if kind != crate::schema::ContextKind::Clef {
        sorted(rows, path, ctx, |row, index| {
            let row = read(row);
            (
                index.cut_in_measure(measure, row.at),
                index.scope_rank(row.scope),
            )
        });
    }
    Ok(())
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
        return Err(Diagnostic::error(
            INVALID_AFTER_GRACES,
            &child(path, "after_graces"),
            "No preceding grace at this cut in the required scope",
        ));
    }
    Ok(())
}

fn barlines(
    rows: &mut Option<Vec<Barline>>,
    measure: usize,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let Some(list) = rows else { return Ok(()) };
    let path = child(path, "barlines");
    let length = ctx.index.measures[measure].length;
    let mut places = BTreeMap::new();
    let mut interior = BTreeMap::<Rational, Vec<Scope>>::new();
    for (i, row) in list.iter_mut().enumerate() {
        let here = child(&path, i);
        let at = ctx
            .index
            .local_position(measure, row.at.as_deref(), Cut::End)
            .ok_or_else(|| {
                Diagnostic::error(
                    INVALID_BARLINE,
                    &here,
                    "Barline cut exceeds the measure length",
                )
            })?;
        let scope = ctx.index.scope_rank(row.scope.as_deref());
        if places
            .insert((at.offset, scope), row.style.is_some())
            .is_some()
        {
            return Err(Diagnostic::error(
                DUPLICATE_BARLINE_PLACE,
                &here,
                "A scope may have only one barline at a cut",
            ));
        }
        if at.offset == length && row.at.take().is_some() {
            ctx.notice("equivalent_spelling", &child(&here, "at"));
        }
        if at.offset > Rational::ZERO && at.offset < length {
            if row.style == Some(crate::schema::BarlineKind::None) {
                return Err(Diagnostic::error(
                    INVALID_BARLINE,
                    &here,
                    "An interior barline must be printed",
                ));
            }
            interior.entry(at.offset).or_default().push(scope);
        }
    }
    crossed_barlines(ctx, measure, &interior);
    let mut omitted = Vec::new();
    for (i, row) in list.iter().enumerate() {
        let (part, level, _) = ctx.index.scope_rank(row.scope.as_deref());
        let score = places.get(&(length, (None, 0, 0)));
        let wide = match (part, level) {
            (None, _) => None,
            (Some(owner), 1) => places
                .iter()
                .find_map(|(&(at, (p, l, _)), style)| {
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
            ctx.notice("unreferenced_barline", &child(&path, i));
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
    Ok(())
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
                    ctx.diagnostics.push(Diagnostic::error(
                        CROSSED_INTERIOR_BARLINE,
                        &head.pointer,
                        "Split the item at the interior barline",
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
                ctx.diagnostics.push(Diagnostic::error(
                    INVALID_TUPLET_BARLINE,
                    item.pointer.as_str(),
                    "A tuplet crosses an interior barline",
                ));
            }
        }
    }
}
