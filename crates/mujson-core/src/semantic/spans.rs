use super::Head;
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::index::time;
use crate::input::child;
use crate::routes::RouteCut;
use crate::scalar::{beam_levels, written_duration};
use crate::{Diagnostic, Index, Rational, RecordKind, RouteModel};

use crate::schema::{IndicationKind, LineType, Pedal, PedalKind, PedalStyle, Spans};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

fn path(kind: IndicationKind, i: usize) -> String {
    format!("/music/spans/{kind}/{i}")
}

pub(crate) fn written(document: &crate::Document, ctx: &mut Context<'_>) -> Result<Tremolos> {
    let Some(spans) = &document.music.spans else {
        return Ok(Tremolos::new());
    };
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    let index = &ctx.index;
    let hairpins = spans.hairpin.iter().flatten().map(|row| {
        (
            IndicationKind::Hairpin,
            INVALID_HAIRPIN_SPAN,
            row.from.as_str(),
            row.to.as_str(),
            row.scope.as_deref(),
            None,
            None,
        )
    });
    let pedals = spans.pedal.iter().flatten().map(|row| {
        (
            IndicationKind::Pedal,
            INVALID_PEDAL_SPAN,
            row.from.as_str(),
            row.to.as_str(),
            Some(row.part.as_str()),
            row.after_graces,
            Some(row),
        )
    });
    let octaves = spans.octave_line.iter().flatten().map(|row| {
        (
            IndicationKind::OctaveLine,
            INVALID_OCTAVE_LINE,
            row.from.as_str(),
            row.to.as_str(),
            Some(row.staff.as_str()),
            row.after_graces,
            None,
        )
    });
    for (i, (kind, code, from, to, scope, after_graces, pedal)) in hairpins
        .enumerate()
        .chain(pedals.enumerate())
        .chain(octaves.enumerate())
    {
        let from = RouteCut::from(index.cut(from).unwrap());
        let to = RouteCut::from(index.cut(to).unwrap());
        let at = path(kind, i);
        if from.joined(index) >= to.joined(index) {
            return Err(Diagnostic::error(
                code,
                &at,
                "The end must be later than the start",
            ));
        }
        crate::canonical::require_grace_at(ctx, after_graces, scope, from.into(), &at)?;
        if kind != IndicationKind::Hairpin {
            groups
                .entry((kind, scope, pedal.map(|row| row.kind)))
                .or_default()
                .push((from.joined(index), to.joined(index), i));
        }
        if let Some(pedal) = pedal {
            pedal_changes(pedal, from, to, &at, index)?;
        }
    }
    for ((kind, _, _), mut intervals) in groups {
        intervals.sort_unstable();
        let mut end = RouteCut::default();
        for (from, to, i) in intervals {
            if from < end {
                ctx.diagnostics.push(Diagnostic::error(
                    if kind == IndicationKind::Pedal {
                        OVERLAPPING_PEDAL_SPANS
                    } else {
                        OVERLAPPING_OCTAVE_LINES
                    },
                    &path(kind, i),
                    "State spans in the same scope cannot overlap",
                ));
            }
            end = end.max(to);
        }
    }
    tremolos(spans, document, ctx)
}

fn pedal_changes(
    row: &Pedal,
    from: RouteCut,
    to: RouteCut,
    path: &str,
    index: &Index,
) -> Result<()> {
    let (from, to) = (from.joined(index), to.joined(index));
    let mut seen = BTreeSet::new();
    for (i, change) in row.changes.iter().flatten().enumerate() {
        let path = child(&child(path, "changes"), i);
        if row.kind == PedalKind::Soft {
            return Err(Diagnostic::error(
                INVALID_SOFT_PEDAL_CHANGE,
                &path,
                "A soft pedal cannot have a change",
            ));
        }
        let at = RouteCut::from(index.cut(&change.at).unwrap()).joined(index);
        if at <= from || at >= to || !seen.insert(at) {
            return Err(Diagnostic::error(
                INVALID_SPAN_SEGMENT,
                &path,
                "A pedal change requires a distinct cut strictly inside the span",
            ));
        }
    }
    Ok(())
}

pub(crate) fn routed(document: &crate::Document, routes: &RouteModel, ctx: &mut Context<'_>) {
    let Some(spans) = &document.music.spans else {
        return;
    };
    let index = &ctx.index;
    let wavy: BTreeSet<_> = document
        .appearance
        .iter()
        .flat_map(|appearance| appearance.span.iter().flatten())
        .filter(|row| row.line_type == Some(LineType::Wavy))
        .map(|row| row.of.as_str())
        .collect();
    macro_rules! endpoints {
        ($kind:ident: $variant:ident) => {
            spans.$kind.iter().flatten().enumerate().map(|(i, row)| {
                (
                    IndicationKind::$variant,
                    i,
                    row.id.as_deref(),
                    row.from.as_str(),
                    row.to.as_str(),
                )
            })
        };
    }
    for (kind, i, id, from, to) in endpoints!(glissando: Glissando)
        .chain(endpoints!(slide: Slide))
        .chain(endpoints!(hammer_on: HammerOn))
        .chain(endpoints!(pull_off: PullOff))
        .chain(endpoints!(voice_leading: VoiceLeading))
        .chain(endpoints!(slur: Slur))
        .chain(endpoints!(line: Line))
    {
        let at = path(kind, i);
        let endpoint = |name: &str| {
            if kind == IndicationKind::Line {
                (index.cut(name).expect("checked cut"), 0, None)
            } else {
                let end = name.ends_with("@end");
                let head = Head::named(index, name.strip_suffix("@end").unwrap_or(name))
                    .expect("checked span head");
                let at = index.note_point(name).expect("checked span endpoint");
                let order = if end && !at.grace_end {
                    i64::MIN
                } else {
                    head.head.grace_order.saturating_mul(2) + i64::from(at.grace_end)
                };
                (at, order, Some(head))
            }
        };
        let (from, from_order, front) = endpoint(from);
        let (to, to_order, back) = endpoint(to);
        let a = (RouteCut::from(from).joined(index), from_order);
        let b = (RouteCut::from(to).joined(index), to_order);
        let valid = match kind {
            IndicationKind::Line if a.0 == b.0 => {
                from == to && id.is_some_and(|id| wavy.contains(id))
            }
            IndicationKind::Line => {
                a.0 < b.0
                    && routes
                        .views(index)
                        .any(|view| view.route.reaches_in_order(from.into(), to.into()))
            }
            // A span between notes joins two different heads.
            _ if front.zip(back).is_some_and(|(a, b)| a.head.id == b.head.id) => false,
            IndicationKind::Slur => {
                from.part == to.part
                    && (a < b
                        || routes.views(index).any(|view| {
                            let (front, back) = (front.unwrap(), back.unwrap());
                            let first = view
                                .route
                                .occurrences_to(front.cut().measure)
                                .find(|&(i, _)| front.selected(&view, i));
                            let last = view
                                .route
                                .occurrences_to(back.cut().measure)
                                .filter(|&(i, _)| back.selected(&view, i))
                                .last();
                            first.zip(last).is_some_and(|((i, _), (j, _))| i < j)
                        }))
            }
            IndicationKind::VoiceLeading => from.part == to.part && a.0 < b.0,
            _ => a < b,
        };
        if !valid {
            ctx.diagnostics.push(Diagnostic::error(
                if kind == IndicationKind::Slur {
                    INVALID_SLUR
                } else {
                    INVALID_NOTATION_SPAN
                },
                &at,
                "Span endpoints violate their written or routed order",
            ));
        }
    }
    pedal_styles(document, spans, ctx);
}

fn pedal_styles(document: &crate::Document, spans: &Spans, ctx: &mut Context<'_>) {
    let Some(appearance) = &document.appearance else {
        for (i, row) in spans.pedal.iter().flatten().enumerate() {
            check_pedal_style(row, i, PedalStyle::DEFAULT, ctx);
        }
        return;
    };
    let local: BTreeMap<_, _> = appearance
        .pedal
        .iter()
        .flatten()
        .filter_map(|row| Some((row.of.as_str(), row.style?)))
        .collect();
    let parts: BTreeMap<_, _> = appearance
        .part
        .iter()
        .flatten()
        .filter_map(|row| Some((row.of.as_str(), row.pedal_style?)))
        .collect();
    for (i, row) in spans.pedal.iter().flatten().enumerate() {
        let style = crate::derivations::presentation::resolve_pedal_style(
            appearance.global.as_ref().and_then(|row| row.pedal_style),
            parts.get(row.part.as_str()).copied(),
            row.id.as_deref().and_then(|id| local.get(id).copied()),
        );
        check_pedal_style(row, i, style, ctx);
    }
}

fn check_pedal_style(row: &Pedal, i: usize, style: PedalStyle, ctx: &mut Context<'_>) {
    if row.kind != PedalKind::Soft
        && row.changes.as_ref().is_some_and(|rows| !rows.is_empty())
        && style == PedalStyle::DEFAULT
    {
        ctx.diagnostics.push(Diagnostic::error(
            INVALID_PEDAL_CHANGE_STYLE,
            &path(IndicationKind::Pedal, i),
            "A pedal with changes requires bracket or sign_bracket",
        ));
    }
}

pub(crate) fn arpeggios(document: &mut crate::Document, ctx: &mut Context<'_>) -> Result<()> {
    let Some(spans) = &mut document.music.spans else {
        return Ok(());
    };
    let index = &ctx.index;
    let mut used = BTreeSet::new();
    let mut swaps = Vec::new();
    let key = |head: Head<'_>| {
        let degree = head.head.pitch?.diatonic();
        Some((head.head.position.staff?, Reverse(degree)))
    };
    let directed = spans
        .arpeggio
        .iter_mut()
        .flatten()
        .enumerate()
        .map(|(i, row)| (IndicationKind::Arpeggio, i, &mut row.bottom, &mut row.top));
    let blocked = spans
        .non_arpeggiate
        .iter_mut()
        .flatten()
        .enumerate()
        .map(|(i, row)| {
            (
                IndicationKind::NonArpeggiate,
                i,
                &mut row.bottom,
                &mut row.top,
            )
        });
    for (kind, i, bottom_name, top_name) in directed.chain(blocked) {
        let at = path(kind, i);
        let error = || {
            Diagnostic::error(
                INVALID_ARPEGGIO_TARGET,
                &at,
                "An arpeggio requires a distinct group of pitched heads in one Part and onset",
            )
        };
        let head = |name| Head::named(index, name).ok_or_else(error);
        let (bottom, top) = (head(bottom_name)?, head(top_name)?);
        let a = bottom.head.position;
        let b = top.head.position;
        if a.part != b.part
            || bottom.cut() != top.cut()
            || a.side != b.side
            || bottom.head.grace_order != top.head.grace_order
        {
            return Err(error());
        }
        let (low, high) = (key(bottom).ok_or_else(error)?, key(top).ok_or_else(error)?);
        let members = index.measures()[a.measure]
            .voices
            .iter()
            .flat_map(|v| {
                v.items
                    .iter()
                    .filter(move |item| item.onset == a.offset)
                    .flat_map(move |item| {
                        item.heads.iter().map(move |head| Head {
                            voice: v,
                            item,
                            head,
                        })
                    })
            })
            .filter(|head| {
                let p = head.head.position;
                p.part == a.part
                    && p.side == a.side
                    && head.head.grace_order == bottom.head.grace_order
                    && key(*head).is_some_and(|k| (low.min(high)..=low.max(high)).contains(&k))
            });
        for head in members {
            if !used.insert(head.head.pointer.as_str()) {
                return Err(error());
            }
        }
        // From the bottom up: lower staff first, then lower diatonic step;
        // heads at the same staff and step count upward in written order.
        if (low, Reverse(a)) < (high, Reverse(b)) {
            swaps.push((at, bottom_name, top_name));
        }
    }
    for (at, bottom, top) in swaps {
        std::mem::swap(bottom, top);
        ctx.notice("equivalent_spelling", &at);
    }
    Ok(())
}

/// A row of a span table that says the same as an earlier one.
pub struct DoubledSpan {
    /// The name of the table in `music.spans`.
    pub table: String,
    /// The first of the equal rows.
    pub first: usize,
    /// The row that repeats it.
    pub row: usize,
}

/// The exact doubles (presentation, Section 6.3): rows of one table that are
/// equal without their names and that `appearance` does not tell apart. The
/// records are compared as they stand; the reader compares their canonical form.
pub fn doubles(document: &crate::Document) -> Vec<DoubledSpan> {
    use crate::order::idless;
    let json = |value: serde_json::Result<Value>| value.expect("records serialize");
    let tables = json(serde_json::to_value(&document.music.spans));
    let mut styles = None;
    let mut found = Vec::new();
    for (table, rows) in tables.as_object().into_iter().flatten() {
        let rows = rows.as_array().expect("span table");
        let mut equal = BTreeMap::<_, Vec<_>>::new();
        for (i, row) in rows.iter().enumerate() {
            equal.entry(idless(row)).or_default().push(i);
        }
        for group in equal.into_values().filter(|group| group.len() > 1) {
            let styles = styles.get_or_insert_with(|| {
                let mut styles = BTreeMap::<String, String>::new();
                let tables = json(serde_json::to_value(&document.appearance));
                for (table, rows) in tables.as_object().into_iter().flatten() {
                    for row in rows.as_array().into_iter().flatten() {
                        let mut row = row.as_object().expect("appearance row").clone();
                        if let Some(Value::String(of)) = row.shift_remove("of") {
                            let style = format!("{table} {}\n", Value::Object(row));
                            styles.entry(of).or_default().push_str(&style);
                        }
                    }
                }
                styles
            });
            let mut seen = BTreeMap::new();
            for row in group {
                let style = rows[row]["id"].as_str().and_then(|id| styles.get(id));
                let first = *seen.entry(style).or_insert(row);
                if first != row {
                    found.push(DoubledSpan {
                        table: table.clone(),
                        first,
                        row,
                    });
                }
            }
        }
    }
    found
}

#[derive(Clone, Copy)]
pub(crate) struct StrokePattern {
    pub(super) step: Rational,
    pub(super) count: u32,
    pub(super) member: u32,
    pub(super) stride: u32,
}

pub(crate) type Tremolos = BTreeMap<String, StrokePattern>;

fn tremolos(spans: &Spans, document: &crate::Document, ctx: &Context<'_>) -> Result<Tremolos> {
    let mut patterns = BTreeMap::new();
    let index = &ctx.index;
    for (i, row) in spans.tremolo.iter().flatten().enumerate() {
        let at = path(IndicationKind::Tremolo, i);
        let invalid = || {
            Diagnostic::error(
            INVALID_MEASURED_TREMOLO, &at,
            "Tremolo requires ordinary representative heads, matching adjacent members, and an exact subdivision",
        )
        };
        let mut members = Vec::new();
        for name in [Some(row.from.as_str()), row.to.as_deref()]
            .into_iter()
            .flatten()
        {
            let head = Head::named(index, name).ok_or_else(invalid)?;
            if head.item.grace.is_some()
                || head.item.representative != head.head.position.head
                || head.item.heads.iter().any(|h| h.cue)
                || patterns.contains_key(&head.item.pointer)
            {
                return Err(invalid());
            }
            members.push(head);
        }
        let from = members[0];
        let written = |head: Head<'_>| {
            let row = document
                .rhythm_at(&head.item.pointer)
                .expect("indexed tremolo");
            (row.written_type().unwrap(), row.dots())
        };
        let (kind, dots) = written(from);
        let mut length = from.item.duration;
        if let Some(&to) = members.get(1) {
            let end = RouteCut {
                measure: from.cut().measure,
                offset: from.item.end,
            };
            if from.head.kind != RecordKind::Note
                || from.voice.name != to.voice.name
                || end.joined(index) != to.cut().joined(index)
                || from.item.enclosing_scale != to.item.enclosing_scale
                || written(to) != (kind, dots)
                || from.item.duration != to.item.duration
            {
                return Err(invalid());
            }
            length = time(length.checked_add(to.item.duration), &at)?;
        }
        let multiplier = 1 << (u32::from(row.slashes) + beam_levels(kind));
        let count = time(
            written_duration(kind, dots).checked_mul(Rational::new(multiplier, 1).unwrap()),
            &at,
        )?
        .whole()
        .filter(|n| (2..=262_144).contains(n))
        .ok_or_else(invalid)? as u32;
        let step = time(
            length.checked_div(Rational::new(i64::from(count), 1).unwrap()),
            &at,
        )?;
        let stride = members.len() as u32;
        for (member, head) in members.into_iter().enumerate() {
            if patterns
                .insert(
                    head.item.pointer.clone(),
                    StrokePattern {
                        step,
                        count,
                        member: member as u32,
                        stride,
                    },
                )
                .is_some()
            {
                return Err(invalid());
            }
        }
    }
    Ok(patterns)
}
