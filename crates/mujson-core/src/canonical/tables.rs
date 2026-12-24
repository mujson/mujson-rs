use super::*;
use crate::codes::*;
use crate::index::WrittenRecord;
use crate::names::RecordKind;
use crate::order::idless;
use crate::schema::Spans;
use std::cmp::Reverse;
use std::collections::BTreeMap;

pub(super) fn music(music: &mut crate::schema::Music, ctx: &mut Context<'_>) {
    if let Some(spans) = &mut music.spans {
        macro_rules! order {
            ($kind:ident, $ty:ident, $row:ident, $index:ident, $id:expr, $start:expr, $end:expr $(, $scope:expr)?) => {
                if let Some(rows) = &mut spans.$kind {
                    order_span(rows, stringify!($kind), ctx, |$row: &crate::schema::$ty, $index| {
                        let anchors = ($start, $end);
                        let scope = None $(.or($scope))?;
                        ($id, anchors, scope)
                    });
                }
            };
        }
        // The macro keeps the heterogeneous tables in their declared order.
        macro_rules! note_span {
            ($kind:ident, $ty:ident) => {
                order!(
                    $kind,
                    $ty,
                    row,
                    index,
                    row.id.as_deref(),
                    note_or_cut(index, &row.from),
                    note_or_cut(index, &row.to)
                );
            };
        }
        order!(
            arpeggio,
            Arpeggio,
            row,
            index,
            row.id.as_deref(),
            note_or_cut(index, &row.bottom),
            note_or_cut(index, &row.top)
        );
        note_span!(glissando, Glissando);
        order!(
            hairpin,
            Hairpin,
            row,
            index,
            row.id.as_deref(),
            index.cut(&row.from),
            index.cut(&row.to),
            row.scope.as_deref()
        );
        note_span!(hammer_on, HammerOn);
        order!(
            line,
            Line,
            row,
            index,
            row.id.as_deref(),
            index.cut(&row.from),
            index.cut(&row.to),
            row.scope.as_deref()
        );
        order!(
            non_arpeggiate,
            NonArpeggiate,
            row,
            index,
            row.id.as_deref(),
            note_or_cut(index, &row.bottom),
            note_or_cut(index, &row.top)
        );
        order!(
            octave_line,
            OctaveLine,
            row,
            index,
            row.id.as_deref(),
            start_cut(index, &row.from, row.after_graces),
            index.cut(&row.to),
            Some(row.staff.as_str())
        );
        if let Some(pedals) = &mut spans.pedal {
            for (i, row) in pedals.iter_mut().enumerate() {
                if let Some(changes) = &mut row.changes {
                    sorted(
                        changes,
                        &format!("/music/spans/pedal/{i}/changes"),
                        ctx,
                        |row, index| index.cut(&row.at),
                    );
                }
            }
        }
        order!(
            pedal,
            Pedal,
            row,
            index,
            row.id.as_deref(),
            start_cut(index, &row.from, row.after_graces),
            index.cut(&row.to),
            Some(row.part.as_str())
        );
        if let Some(pedals) = &spans.pedal {
            for (i, row) in pedals.iter().enumerate() {
                for (j, change) in row.changes.iter().flatten().enumerate() {
                    let start = ctx.index.cut(&change.at).expect("validated cut");
                    let number = span_rank("pedal");
                    ctx.index.remember_name(
                        change.id.as_deref(),
                        WrittenRecord {
                            start,
                            end: None,
                            row: (number, j),
                        },
                    );
                    ctx.index.rebase_name(
                        change.id.as_deref(),
                        &format!("/music/spans/pedal/{i}/changes/{j}"),
                    );
                }
            }
        }
        note_span!(pull_off, PullOff);
        note_span!(slide, Slide);
        note_span!(slur, Slur);
        order!(
            tie,
            Tie,
            row,
            index,
            None,
            note_or_cut(index, &row.from),
            note_or_cut(index, &row.to)
        );
        order!(
            tremolo,
            Tremolo,
            row,
            index,
            row.id.as_deref(),
            note_or_cut(index, &row.from),
            row.to.as_deref().and_then(|to| note_or_cut(index, to))
        );
        note_span!(voice_leading, VoiceLeading);
    }
    if let Some(routes) = &mut music.routes {
        if let Some(rows) = &mut routes.repeat {
            for (i, row) in rows.iter_mut().enumerate() {
                let path = format!("/music/routes/repeat/{i}");
                if let Some(endings) = &mut row.endings {
                    sorted(endings, &child(&path, "endings"), ctx, |row, index| {
                        let measures = match row {
                            crate::schema::Ending::Counted(row) => &row.measures,
                            crate::schema::Ending::Open(row) => &row.measures,
                        };
                        range_at(measures, index)
                    });
                }
                if let Some(signs) = &mut row.signs {
                    sorted(signs, &child(&path, "signs"), ctx, |name, index| {
                        named_at(name, index)
                    });
                }
            }
            sorted(rows, "/music/routes/repeat", ctx, |row, index| {
                range_at(&row.measures, index)
            });
            for (i, row) in rows.iter().enumerate() {
                let (start, end) = range_at(&row.measures, &ctx.index);
                remember(
                    ctx,
                    row.id.as_deref(),
                    &child("/music/routes/repeat", i),
                    start,
                    end,
                    (ROUTES, i),
                    (None, 0, 0),
                );
            }
        }
        if let Some(rows) = &mut routes.target {
            sorted(rows, "/music/routes/target", ctx, |row, index| {
                (index.cut(&row.at), idless_typed(row))
            });
            for (i, row) in rows.iter().enumerate() {
                remember(
                    ctx,
                    row.id.as_deref(),
                    &child("/music/routes/target", i),
                    ctx.index.cut(&row.at),
                    None,
                    (ROUTES + 1, i),
                    (None, 0, 0),
                );
            }
        }
        if let Some(rows) = &mut routes.jump {
            sorted(rows, "/music/routes/jump", ctx, |row, index| {
                index.cut(&row.at)
            });
            for (i, row) in rows.iter().enumerate() {
                remember(
                    ctx,
                    row.id.as_deref(),
                    &child("/music/routes/jump", i),
                    ctx.index.cut(&row.at),
                    None,
                    (ROUTES + 2, i),
                    (None, 0, 0),
                );
            }
        }
    }
    if let Some(rows) = &mut music.omissions {
        for (i, row) in rows.iter_mut().enumerate() {
            use crate::schema::Omission;
            let path = child("/music/omissions", i);
            let signs = match row {
                Omission::Range(row) => &mut row.signs,
                Omission::Heads(row) => &mut row.signs,
            };
            if let Some(signs) = signs {
                sorted(signs, &child(&path, "signs"), ctx, |name, index| {
                    named_at(name, index)
                });
            }
            match row {
                Omission::Range(row) => sorted(
                    &mut row.voices,
                    &child(&path, "voices"),
                    ctx,
                    |name, index| index.rank(name),
                ),
                Omission::Heads(row) => sorted(
                    &mut row.heads,
                    &child(&path, "heads"),
                    ctx,
                    |name, index| named_at(name, index),
                ),
            }
        }
        sorted(rows, "/music/omissions", ctx, |row, index| {
            omission(row, index).0
        });
        for (i, row) in rows.iter().enumerate() {
            let (start, end) = omission(row, &ctx.index);
            let id = match row {
                crate::schema::Omission::Range(row) => row.id.as_deref(),
                crate::schema::Omission::Heads(row) => row.id.as_deref(),
            };
            remember(
                ctx,
                id,
                &child("/music/omissions", i),
                start,
                end,
                (OMISSIONS, i),
                (None, 0, 0),
            );
        }
    }
}

type Bounds = (Option<WrittenPosition>, Option<WrittenPosition>);

fn span_rank(kind: &str) -> usize {
    let table = Spans::FIELDS.iter().position(|name| *name == kind);
    SPANS + table.expect("span table")
}

fn order_span<T: serde::Serialize>(
    rows: &mut Vec<T>,
    kind: &str,
    ctx: &mut Context<'_>,
    read: impl for<'a> Fn(&'a T, &Index) -> (Option<&'a str>, Bounds, Option<&'a str>),
) {
    let path = child("/music/spans", kind);
    let number = span_rank(kind);
    sorted(rows, &path, ctx, |row, index| {
        let (_, (start, end), scope) = read(row, index);
        (start, end, index.scope_rank(scope), idless_typed(row))
    });
    for (i, row) in rows.iter().enumerate() {
        let (id, (start, end), scope) = read(row, &ctx.index);
        remember(
            ctx,
            id,
            &child(&path, i),
            start,
            end,
            (number, i),
            ctx.index.scope_rank(scope),
        );
    }
}

fn remember(
    ctx: &mut Context<'_>,
    id: Option<&str>,
    path: &str,
    start: Option<WrittenPosition>,
    end: Option<WrittenPosition>,
    row: (usize, usize),
    scope: Scope,
) {
    if let Some(start) = start {
        ctx.index.remember_name(
            id,
            WrittenRecord {
                start: scoped_cut(start, scope),
                end: end.map(|end| scoped_cut(end, scope)),
                row,
            },
        );
        ctx.index.rebase_name(id, path);
    }
}

fn idless_typed(row: &impl serde::Serialize) -> Vec<u8> {
    idless(&serde_json::to_value(row).expect("checked record"))
}

fn start_cut(index: &Index, cut: &str, after_graces: Option<bool>) -> Option<WrittenPosition> {
    let at = index.cut(cut)?;
    Some(if after_graces == Some(true) {
        at.with_side(CutSide::AfterGraces)
    } else {
        at
    })
}

fn note_or_cut(index: &Index, text: &str) -> Option<WrittenPosition> {
    index.note_point(text).or_else(|| index.cut(text))
}

#[derive(Default)]
pub(super) struct DeclarationRanks {
    pub staves: BTreeMap<usize, usize>,
    pub voices: BTreeMap<usize, usize>,
}

pub(super) fn declarations(
    music: &mut crate::schema::Music,
    ctx: &mut Context<'_>,
    ossia: &crate::OssiaModel,
) -> DeclarationRanks {
    let mut ranks = DeclarationRanks::default();
    if ossia.groups().is_empty() {
        return ranks;
    }
    let bounds = |row: &crate::schema::Ossia| {
        row.staves.iter().find_map(|member| {
            let group = &ossia.groups()[ossia.group_for_staff(member.id.as_deref()?)?];
            Some((group.from.into(), group.to.into()))
        })
    };
    for (i, part) in music.parts.iter_mut().enumerate() {
        let path = child("/music/parts", i);
        let Some(ossias) = &mut part.ossia else {
            continue;
        };
        let path_ossia = child(&path, "ossia");
        for (j, row) in ossias.iter_mut().enumerate() {
            let at = child(&path_ossia, j);
            if let Some(voices) = &mut row.main_voices {
                sorted(voices, &child(&at, "main_voices"), ctx, |name, index| {
                    index.rank(name)
                });
            }
            sorted(&mut row.staves, &child(&at, "staves"), ctx, |row, index| {
                index.rank(&row.host)
            });
        }
        sorted(ossias, &path_ossia, ctx, |row, index| {
            let host = row
                .staves
                .first()
                .map_or(usize::MAX, |staff| index.rank(&staff.host));
            (host, bounds(row))
        });
        let mut ossia_staves = BTreeMap::new();
        for (j, row) in ossias.iter().enumerate() {
            let path = child(&path_ossia, j);
            for (k, staff) in row.staves.iter().enumerate() {
                if let Some(id) = &staff.id {
                    ossia_staves.insert(id.clone(), (j, k));
                    ctx.index
                        .rebase_name(Some(id), &child(&child(&path, "staves"), k));
                }
            }
            if let Some((start, end)) = bounds(row) {
                remember(
                    ctx,
                    row.id.as_deref(),
                    &path,
                    Some(start),
                    Some(end),
                    (i, j),
                    (None, 0, 0),
                );
            } else {
                ctx.index.rebase_name(row.id.as_deref(), &path);
            }
        }
        let staff_order = ossias
            .iter()
            .flat_map(|row| &row.staves)
            .filter_map(|row| row.id.as_deref())
            .map(|name| ctx.index.rank(name));
        ranks.staves.extend(new_ranks(staff_order));
        let path = child(&path, "voices");
        sorted(&mut part.voices, &path, ctx, |row, _| {
            ossia_staves.get(&row.staff).copied()
        });
        for (j, row) in part.voices.iter().enumerate() {
            ctx.index.rebase_name(row.id.as_deref(), &child(&path, j));
        }
        let voice_order = part
            .voices
            .iter()
            .filter_map(|row| row.id.as_deref())
            .map(|name| ctx.index.rank(name));
        ranks.voices.extend(new_ranks(voice_order));
    }
    ranks
}

pub(super) fn voices(music: &mut crate::schema::Music, ctx: &mut Context<'_>) {
    for (i, measure) in music.measures.iter_mut().enumerate() {
        let path = child(&child("/music/measures", i), "voices");
        ctx.measure.clone_from(&measure.id);
        if let Some(rows) = &mut measure.voices {
            if !rows
                .0
                .iter()
                .map(|(name, _)| ctx.index.rank(name))
                .is_sorted()
            {
                ctx.notice(
                    "record_order",
                    &path,
                    format_args!("The voices are in another order here than in \"parts\"."),
                );
                rows.0.sort_by_key(|(name, _)| ctx.index.rank(name));
            }
        }
    }
    ctx.measure = None;
}

fn new_ranks(order: impl Iterator<Item = usize>) -> impl Iterator<Item = (usize, usize)> {
    let old: Vec<_> = order.collect();
    let mut sorted = old.clone();
    sorted.sort_unstable();
    old.into_iter().zip(sorted).filter(|(old, new)| old != new)
}

pub(super) fn appearance(
    appearance: &mut crate::schema::Appearance,
    music: &crate::schema::Music,
    ctx: &mut Context<'_>,
) -> Result<()> {
    for name in ctx.appearance_order.clone() {
        let path = child("/appearance", &name);
        match name.as_str() {
            "shared_stem" => {
                for (i, row) in appearance.shared_stem.iter_mut().flatten().enumerate() {
                    let key = |name| {
                        ctx.index
                            .written_position(name)
                            .map(|at| (at.part, at.voice))
                    };
                    if key(&row.items[0]) > key(&row.items[1]) {
                        let path = format!("{path}/{i}/items");
                        ctx.notice(
                            "record_order",
                            &path,
                            format_args!(
                                "The canonical form writes these two items in the other order."
                            ),
                        );
                        ctx.reorder_records(&path, &[1, 0]);
                        row.items.swap(0, 1);
                    }
                }
            }
            "span" => {
                for (i, row) in appearance.span.iter_mut().flatten().enumerate() {
                    segments(row.segments.as_mut(), &format!("{path}/{i}"), ctx)?;
                }
            }
            "tie" => {
                for (i, row) in appearance.tie.iter_mut().flatten().enumerate() {
                    segments(row.segments.as_mut(), &format!("{path}/{i}"), ctx)?;
                }
            }
            _ => {}
        }
        let rows = appearance.table(&name);
        let mut order: Vec<_> = (0..rows.len()).collect();
        if name == "part_group" {
            order.sort_by_cached_key(|&i| {
                let crate::schema::AppearanceRow::PartGroup(row) = rows[i] else {
                    unreachable!()
                };
                (ctx.index.rank(&row.parts[0]), Reverse(row.parts.len()))
            });
        } else {
            order.sort_by_cached_key(|&i| appearance_key(rows[i], music, &ctx.index));
        }
        if !order.iter().is_sorted() {
            ctx.notice(
                "record_order",
                &path,
                format_args!(
                    "The canonical form writes the rows of {} in another order.",
                    message::place(&path)
                ),
            );
            ctx.reorder_records(&path, &order);
            appearance.reorder(&name, &order);
        }
    }
    Ok(())
}

fn segments(
    rows: Option<&mut Vec<crate::schema::Segment>>,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let Some(rows) = rows else { return Ok(()) };
    let path = child(path, "segments");
    for (i, row) in rows.iter_mut().enumerate() {
        let path = child(&child(&path, i), "at");
        let text = &row.at;
        let (name, cut) = position(text)
            .map_err(|why| crate::scalar::position_error(INVALID_SPAN_SEGMENT, &path, text, why))?;
        let canonical = if let Some(at) = ctx.index.cut(text) {
            if at.offset == ctx.index.measures[at.measure].length {
                format!("{name}@end")
            } else if at.offset == Rational::ZERO {
                name.into()
            } else {
                format!("{name}@{}", at.offset)
            }
        } else if cut == ZERO
            && ctx.index.written_position(name).is_some()
            && ctx.index.measure_ordinal(name).is_none()
        {
            name.into()
        } else if cut == Cut::End && ctx.index.written_end(name).is_some() {
            format!("{name}@end")
        } else {
            let message = format!(
                "{} is no place in the score. Write a measure and an offset inside it, such as \
                 \"m1@2\", or a note, such as \"n1\" or \"n1@end\".",
                message::quote(text)
            );
            return Err(Fault::new(INVALID_SPAN_SEGMENT, &path, message));
        };
        if canonical != *text {
            let kind = if cut == ZERO {
                "zero_position_offset"
            } else {
                "equivalent_spelling"
            };
            let written = std::mem::replace(&mut row.at, canonical);
            crate::scalar::spelling_notice(kind, &path, &written, &row.at, ctx);
        }
    }
    sorted(rows, &path, ctx, |row, index| note_or_cut(index, &row.at));
    Ok(())
}

/// The kinds that `display_staff` addresses, in the order of rows at one place.
const DISPLAYED: [RecordKind; 8] = [
    RecordKind::Rehearsal,
    RecordKind::Target,
    RecordKind::Jump,
    RecordKind::Hairpin,
    RecordKind::Dynamic,
    RecordKind::Line,
    RecordKind::Tempo,
    RecordKind::Pedal,
];

/// The place of the object a row addresses, then the other keys of its address
/// (canonical, Section 3). A table uses the components its address has.
#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct AppearanceKey {
    at: Option<WrittenPosition>,
    /// The table and row in the file; the declaration when there is no position.
    file: (usize, usize),
    scope: Scope,
    to: Option<WrittenPosition>,
    number: u32,
    mark: &'static str,
    /// The second of two: `end`, `abbreviation`, `lower`, or a fermata below.
    second: bool,
}

pub(super) fn scoped_cut(mut at: WrittenPosition, scope: Scope) -> WrittenPosition {
    if at.item.is_none() {
        let (part, level, ordinal) = scope;
        at.part = part;
        at.scope = part.map(|_| (level, ordinal));
    }
    at
}

fn appearance_key(
    row: crate::schema::AppearanceRow<'_>,
    music: &crate::schema::Music,
    index: &Index,
) -> AppearanceKey {
    use crate::schema::AppearanceRow::*;
    let owner = match row {
        SharedStemStyle(row) => Some(row.items[0].as_str()),
        _ => row.of(),
    };
    let record = owner.and_then(|name| index.written.get(name));
    let mut key = AppearanceKey {
        at: record.map(|entry| entry.start),
        file: record.map_or_else(
            || (0, owner.map_or(usize::MAX, |name| index.rank(name))),
            |entry| entry.row,
        ),
        scope: (None, 0, 0),
        to: None,
        number: 0,
        mark: "",
        second: false,
    };
    match row {
        ClefStyle(style) => {
            let clef = crate::appearance::clef_at(style, music, index);
            key.at = index.cut(&style.of).map(|at| match clef {
                Some(clef) => {
                    super::local::clef_position(at, clef.at.as_deref(), clef.after_graces)
                }
                None => at,
            });
            key.scope = index.scope_rank(Some(&style.staff));
        }
        KeyStyle(style) => {
            key.at = index.cut(&style.of);
            key.scope = index.scope_rank(style.scope.as_deref());
        }
        DisplayStaff(_) => {
            let kind = owner
                .and_then(|name| index.name(name))
                .map(|name| name.kind);
            key.file.0 = DISPLAYED
                .iter()
                .position(|&known| Some(known) == kind)
                .unwrap_or(0);
        }
        // Declarations stand in the order of the file, whatever they contain.
        OssiaStyle(_) => key.at = None,
        TimeFormStyle(style) => key.scope = index.scope_rank(style.scope.as_deref()),
        TieStyle(style) => key.to = note_or_cut(index, &style.to),
        RepeatStyle(style) => key.to = index.written_position(&style.end),
        TupletStyle(style) => key.number = style.depth,
        HookStyle(style) => key.number = style.level,
        OtherArticulationStyle(style) => key.number = style.entry,
        FingeringStyle(style) => key.number = style.entry,
        LyricStyle(style) => key.number = style.line,
        BassFigureStyle(style) => key.number = style.figure,
        MarkStyle(style) => {
            key.number = style.order.unwrap_or_default();
            key.mark = style.mark.as_str();
            key.second = style.mark == crate::schema::MarkKind::Fermata
                && style.placement == Some(crate::schema::Placement::Below);
        }
        OrnamentAccidentalStyle(style) => {
            key.mark = style.mark.as_str();
            key.second = style.auxiliary == crate::schema::AuxiliarySide::Lower;
        }
        PartLabelStyle(style) => {
            key.second = style.label == crate::schema::PartLabelKind::Abbreviation;
        }
        SpanEndStyle(style) => {
            // `end` is an enumeration, never a name.
            key.second = style.end == crate::schema::SpanEndpoint::End;
            if key.second {
                key.at = record.and_then(|entry| entry.end).or(key.at);
            }
        }
        _ => {}
    }
    key
}

fn range_at(measures: &[String; 2], index: &Index) -> Bounds {
    (
        index.written_position(&measures[0]),
        index.written_end(&measures[1]),
    )
}

fn omission(row: &crate::schema::Omission, index: &Index) -> Bounds {
    match row {
        crate::schema::Omission::Heads(row) => (
            row.heads
                .iter()
                .filter_map(|name| index.written_position(name))
                .min(),
            row.heads
                .iter()
                .filter_map(|name| index.written_end(name))
                .max(),
        ),
        crate::schema::Omission::Range(row) => (index.cut(&row.from), index.cut(&row.to)),
    }
}

fn named_at(name: &str, index: &Index) -> (Option<WrittenPosition>, (usize, usize)) {
    index
        .written
        .get(name)
        .map_or((None, (0, 0)), |row| (Some(row.start), row.row))
}
