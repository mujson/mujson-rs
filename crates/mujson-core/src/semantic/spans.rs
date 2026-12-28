use super::Head;
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::derivations::Inputs;
use crate::drop_derived::{without_derived, STANDARD};
use crate::index::time;
use crate::input::child;
use crate::routes::RouteCut;
use crate::scalar::{beam_levels, written_duration};
use crate::{message, Fault, Index, Rational, RecordKind, RouteModel};

use crate::schema::{IndicationKind, LineType, Pedal, PedalKind, PedalStyle, Spans};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

fn path(kind: IndicationKind, i: usize) -> String {
    format!("/music/spans/{kind}/{i}")
}

pub(crate) fn written(document: &crate::Document, ctx: &mut Context<'_>) -> Tremolos {
    let Some(spans) = &document.music.spans else {
        return Tremolos::new();
    };
    let mut groups = BTreeMap::<_, Vec<_>>::new();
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
        let index = &ctx.index;
        let names = [from, to].map(message::quote);
        let from = RouteCut::from(index.cut(from).unwrap());
        let to = RouteCut::from(index.cut(to).unwrap());
        let at = path(kind, i);
        if from.joined(index) >= to.joined(index) {
            let noun = kind.noun();
            let message = format!(
                "This {noun} goes from {} to {}. Its end must be later than its start.",
                names[0], names[1]
            );
            ctx.report(Fault::new(code, &at, message));
            continue;
        }
        let grace = crate::canonical::require_grace_at(ctx, after_graces, scope, from.into(), &at);
        ctx.attempt(grace);
        let index = &ctx.index;
        if kind != IndicationKind::Hairpin {
            groups
                .entry((kind, scope, pedal.map(|row| row.kind)))
                .or_default()
                .push((from.joined(index), to.joined(index), i));
        }
        if let Some(pedal) = pedal {
            for error in pedal_changes(pedal, from, to, &at, index) {
                ctx.report(error);
            }
        }
    }
    for ((kind, _, _), mut intervals) in groups {
        intervals.sort_unstable();
        let mut end = RouteCut::default();
        let mut last = 0;
        for (from, to, i) in intervals {
            if from < end {
                let noun = kind.noun();
                let error = Fault::new(
                    if kind == IndicationKind::Pedal {
                        OVERLAPPING_PEDAL_SPANS
                    } else {
                        OVERLAPPING_OCTAVE_LINES
                    },
                    path(kind, i),
                    format!("This {noun} begins before another one at the same place has ended."),
                );
                ctx.diagnostics
                    .push(error.with_related(path(kind, last), format!("overlaps this {noun}")));
            }
            if to > end {
                (end, last) = (to, i);
            }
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
) -> Vec<Fault> {
    let (from, to) = (from.joined(index), to.joined(index));
    let mut seen = BTreeMap::new();
    let mut errors = Vec::new();
    let changes = child(path, "changes");
    for (i, change) in row.changes.iter().flatten().enumerate() {
        let path = child(&changes, i);
        if row.kind == PedalKind::Soft {
            errors.push(Fault::new(
                INVALID_SOFT_PEDAL_CHANGE,
                &path,
                "A soft pedal has no changes. End this pedal, and begin another one.",
            ));
            continue;
        }
        let at = RouteCut::from(index.cut(&change.at).unwrap()).joined(index);
        let written = message::quote(&change.at);
        if at <= from || at >= to {
            let message = format!(
                "The pedal change at {written} is not inside the pedal, which goes from {} to {}.",
                message::quote(&row.from),
                message::quote(&row.to)
            );
            errors.push(Fault::new(INVALID_SPAN_SEGMENT, &path, message));
        } else if let Some(&first) = seen.get(&at) {
            let message = format!("This is the second pedal change at {written}.");
            errors.push(
                Fault::new(INVALID_SPAN_SEGMENT, &path, message)
                    .with_related(child(&changes, first), "the first one is here"),
            );
        } else {
            seen.insert(at, i);
        }
    }
    errors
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
    for (kind, i, id, row_from, row_to) in endpoints!(glissando: Glissando)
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
        let (from, from_order, front) = endpoint(row_from);
        let (to, to_order, back) = endpoint(row_to);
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
            // A span between notes joins two different heads, of which one end of a slur may be
            // a rest.
            _ if front.zip(back).is_some_and(|(a, b)| {
                a.head.id == b.head.id || [a, b].iter().all(|end| end.head.kind == RecordKind::Rest)
            }) =>
            {
                false
            }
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
            let noun = kind.noun();
            let same_part = !matches!(kind, IndicationKind::Slur | IndicationKind::VoiceLeading)
                || from.part == to.part;
            let one_head = front.zip(back).is_some_and(|(a, b)| a.head.id == b.head.id);
            let names = [row_from, row_to].map(message::quote);
            let rests = front
                .zip(back)
                .is_some_and(|(a, b)| [a, b].iter().all(|end| end.head.kind == RecordKind::Rest));
            let message = if rests {
                format!("This {noun} joins two rests. One of its ends must be a note.")
            } else if one_head {
                format!("This {noun} begins and ends at one note. It must join two different ones.")
            } else if !same_part {
                format!("This {noun} joins notes of two parts. Both must be in the same part.")
            } else if kind == IndicationKind::Line && a.0 == b.0 {
                format!(
                    "This {noun} begins and ends at one place, {}. Only a wavy line may have no length.",
                    names[0]
                )
            } else {
                format!(
                    "This {noun} goes from {} to {}, and its end does not come after its start.",
                    names[0], names[1]
                )
            };
            ctx.diagnostics.push(Fault::new(
                if kind == IndicationKind::Slur {
                    INVALID_SLUR
                } else {
                    INVALID_NOTATION_SPAN
                },
                &at,
                message,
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
        ctx.diagnostics.push(Fault::new(
            INVALID_PEDAL_CHANGE_STYLE,
            path(IndicationKind::Pedal, i),
            format!(
                "This pedal has changes, and they are printed only in a bracket. Its style is {}; \
                 set \"pedal_style\", or \"style\" for this pedal, to {} or {}.",
                message::quote(style.as_str()),
                message::quote(PedalStyle::Bracket.as_str()),
                message::quote(PedalStyle::SignBracket.as_str())
            ),
        ));
    }
}

pub(crate) fn arpeggios(document: &mut crate::Document, ctx: &mut Context<'_>) {
    let Some(spans) = &mut document.music.spans else {
        return;
    };
    let mut errors = Vec::new();
    let index = &ctx.index;
    let mut used = BTreeMap::new();
    let mut swaps = Vec::new();
    let key = |head: Head<'_>| {
        let degree = head.head.level?.diatonic();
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
        let noun = kind.noun();
        let error = |message: String| Fault::new(INVALID_ARPEGGIO_TARGET, &at, message);
        let placed = |name: &str| {
            let head = Head::named(index, name)?;
            Some((head, key(head)?))
        };
        let names = [bottom_name.as_str(), top_name.as_str()];
        let ends = names.map(placed);
        let [Some((bottom, low)), Some((top, high))] = ends else {
            let wrong = usize::from(ends[0].is_some());
            errors.push(error(format!(
                "{} is no note. The ends of {} are notes.",
                message::quote(names[wrong]),
                message::a(&noun)
            )));
            continue;
        };
        let a = bottom.head.position;
        let b = top.head.position;
        if a.part != b.part
            || bottom.cut() != top.cut()
            || a.side != b.side
            || bottom.head.grace_order != top.head.grace_order
        {
            errors.push(error(format!(
                "{} and {} are not played together. The ends of {} are notes of one part that begin \
                 at the same time.",
                message::quote(names[0]),
                message::quote(names[1]),
                message::a(&noun)
            )));
            continue;
        }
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
        let members: Vec<_> = members.map(|head| head.head.pointer.as_str()).collect();
        if let Some(other) = members.iter().find_map(|member| used.get(member)) {
            let message = format!("A note of this {noun} is already in another one.");
            errors.push(error(message).with_related(other, "the other one"));
            continue;
        }
        used.extend(members.into_iter().map(|member| (member, at.clone())));
        // From the bottom up: lower staff first, then lower diatonic step;
        // heads at the same staff and step count upward in written order.
        if (low, Reverse(a)) < (high, Reverse(b)) {
            swaps.push((at, bottom_name, top_name));
        }
    }
    for (at, bottom, top) in swaps {
        std::mem::swap(bottom, top);
        ctx.notice(
            "equivalent_spelling",
            &at,
            format_args!(
                "\"bottom\" is the upper note here and \"top\" the lower one. The canonical form \
                 exchanges them."
            ),
        );
    }
    for error in errors {
        ctx.report(error);
    }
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
/// equal without their names and that `appearance` does not tell apart, as the
/// records stand.
pub(crate) fn doubles(document: &crate::Document) -> Vec<DoubledSpan> {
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

/// The doubles by the effective values of a checked document: those that are left when no value
/// is written that holds anyway.
pub(crate) fn effective_doubles(input: &Inputs<'_>) -> Vec<DoubledSpan> {
    if alike(input.document) && input.document.derivation_rules == STANDARD {
        doubles(&without_derived(input).0)
    } else {
        doubles(input.document)
    }
}

/// The doubles of a document that is not checked yet: those of the records as they stand, or, when
/// there are none, those by the effective values, if the document is valid but for them.
pub fn doubled_spans(document: &crate::Document) -> Vec<DoubledSpan> {
    let written = doubles(document);
    if !written.is_empty() || !alike(document) {
        return written;
    }
    let Err(refusal) = crate::check(document.clone()) else {
        return written;
    };
    let place = |pointer: &str| {
        let (table, row) = pointer.strip_prefix("/music/spans/")?.split_once('/')?;
        Some((table.to_owned(), row.parse().ok()?))
    };
    let found = refusal.diagnostics.iter();
    let found = found.filter(|error| error.code == DUPLICATE_SPAN);
    found
        .filter_map(|error| {
            let (table, row) = place(&error.pointer)?;
            let (_, first) = place(&error.related.first()?.pointer)?;
            Some(DoubledSpan { table, first, row })
        })
        .collect()
}

/// Whether two spans have the same content but for what may be derived. Few scores have such spans,
/// and only those need the derived values.
fn alike(document: &crate::Document) -> bool {
    let spans = json!(document.music.spans);
    let mut tables = spans.as_object().into_iter().flatten();
    tables.any(|(_, rows)| {
        let mut seen = BTreeSet::new();
        let mut rows = rows.as_array().into_iter().flatten();
        rows.any(|row| {
            let mut row = row.as_object().expect("a span").clone();
            row.retain(|field, _| !["id", "text", "times", "of"].contains(&field.as_str()));
            !seen.insert(Value::Object(row).to_string())
        })
    })
}

#[derive(Clone, Copy)]
pub(crate) struct StrokePattern {
    pub(super) step: Rational,
    pub(super) count: u32,
    pub(super) member: u32,
    pub(super) stride: u32,
}

pub(crate) type Tremolos = BTreeMap<String, StrokePattern>;

fn tremolos(spans: &Spans, document: &crate::Document, ctx: &mut Context<'_>) -> Tremolos {
    let mut patterns = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for (i, row) in spans.tremolo.iter().flatten().enumerate() {
        let at = path(IndicationKind::Tremolo, i);
        let strokes = strokes(row, &at, document, &ctx.index, &owners);
        for (pointer, stroke) in ctx.attempt(strokes).into_iter().flatten() {
            owners.insert(pointer.clone(), at.clone());
            patterns.insert(pointer, stroke);
        }
    }
    patterns
}

/// The strokes of one tremolo, for each of its items. `owners` has the items of the others.
fn strokes(
    row: &crate::schema::Tremolo,
    at: &str,
    document: &crate::Document,
    index: &Index,
    owners: &BTreeMap<String, String>,
) -> Result<Vec<(String, StrokePattern)>> {
    let error = |message: String| Fault::new(INVALID_MEASURED_TREMOLO, at, message);
    let mut members = Vec::<Head<'_>>::new();
    for name in [Some(row.from.as_str()), row.to.as_deref()]
        .into_iter()
        .flatten()
    {
        let shown = message::quote(name);
        let Some(head) = Head::named(index, name) else {
            return Err(error(format!("{shown} is not a note of a voice.")));
        };
        let item = head.item;
        if item.grace.is_some() {
            return Err(error(format!(
                "{shown} is a grace note. A tremolo is on ordinary notes."
            )));
        }
        if item.representative != head.head.position.head {
            return Err(error(format!(
                "{shown} is not the lowest note of its chord. A tremolo names a chord by its lowest \
                 note."
            )));
        }
        if item.heads.iter().any(|head| head.cue) {
            return Err(error(format!(
                "{shown} is a cue note, which cannot have a tremolo."
            )));
        }
        if let Some(other) = owners.get(&item.pointer) {
            return Err(error(format!("{shown} is already in another tremolo."))
                .with_related(other, "the other tremolo"));
        }
        if members
            .first()
            .is_some_and(|first| first.item.pointer == item.pointer)
        {
            return Err(error(
                "This tremolo begins and ends at one note or chord.".into(),
            ));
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
        if from.voice.name != to.voice.name || end.joined(index) != to.cut().joined(index) {
            return Err(error(format!(
                "{} does not follow {} in the same voice. A tremolo is between two notes next to each \
                 other.",
                message::quote(row.to.as_deref().unwrap_or_default()),
                message::quote(&row.from)
            )));
        }
        if from.item.enclosing_scale != to.item.enclosing_scale
            || written(to) != (kind, dots)
            || from.item.duration != to.item.duration
        {
            return Err(error(
                "The two notes of this tremolo have different lengths. They need the same value, dots \
                 and tuplet."
                    .into(),
            ));
        }
        length = time(length.checked_add(to.item.duration), at)?;
    }
    let multiplier = 1 << (u32::from(row.slashes) + beam_levels(kind));
    let count = time(
        written_duration(kind, dots).checked_mul(Rational::new(multiplier, 1).unwrap()),
        at,
    )?;
    let whole = count.whole().filter(|n| (2..=262_144).contains(n));
    let count = whole.ok_or_else(|| {
        error(format!(
            "With {} this tremolo would have {count} strokes. It needs a whole number of at least 2.",
            message::count(row.slashes.into(), "slash", "slashes")
        ))
    })? as u32;
    let step = time(
        length.checked_div(Rational::new(i64::from(count), 1).unwrap()),
        at,
    )?;
    let stride = members.len() as u32;
    let strokes = members.into_iter().enumerate().map(|(member, head)| {
        let stroke = StrokePattern {
            step,
            count,
            member: member as u32,
            stride,
        };
        (head.item.pointer.clone(), stroke)
    });
    Ok(strokes.collect())
}
