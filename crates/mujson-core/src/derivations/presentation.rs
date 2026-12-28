use super::*;
use crate::codes::*;
use crate::{RecordKind, RouteCut};

impl Inputs<'_> {
    pub(super) fn global_style(&self) -> Option<&GlobalStyle> {
        self.document.appearance.as_ref()?.global.as_ref()
    }

    pub(super) fn part_property<'a, T>(
        &'a self,
        part: Option<&str>,
        local: impl FnOnce(&'a PartStyle) -> Option<T>,
        global: impl FnOnce(&'a GlobalStyle) -> Option<T>,
    ) -> Option<T> {
        part.and_then(|name| self.named_style(name))
            .and_then(local)
            .or_else(|| self.global_style().and_then(global))
    }

    pub(super) fn part_name(&self, index: usize) -> Option<&str> {
        self.document.music.parts[index].id.as_deref()
    }
}

fn parts<'a, 'score>(
    input: &'a Inputs<'score>,
) -> impl Iterator<Item = (Option<&'a str>, DerivationAddress)> + use<'a, 'score> {
    input
        .document
        .music
        .parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            let name = part.id.as_deref();
            (name, input.address(&format!("/music/parts/{i}")))
        })
}

pub(super) fn part_notation_policy(input: &Inputs<'_>) -> Values {
    let global = input.global_style();
    let policy = json!({
        "stem_policy": global.and_then(|row| row.stem_policy).unwrap_or_default(),
        "beam_policy": global.and_then(|row| row.beam_policy).unwrap_or_default()
    });
    parts(input)
        .map(|(_, name)| prediction(name, json!(policy)))
        .collect()
}

fn merge_style(base: &Value, local: &Value) -> Value {
    Value::Object(
        base.as_object()
            .into_iter()
            .chain(local.as_object())
            .flatten()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

pub(super) fn harmony_style(input: &Inputs<'_>) -> Values {
    let global = input
        .global_style()
        .and_then(|row| row.harmony_style.as_ref())
        .map_or_else(|| json!({}), |style| json!(style));
    let mut result = Vec::new();
    for (_, name) in parts(input) {
        emit(&mut result, name, &global);
    }
    for direction in directions(input).filter(|row| row.kind == IndicationKind::Harmony) {
        let staff = default_staff(input, &direction);
        let part = staff
            .and_then(|staff| input.index().name(staff)?.part)
            .and_then(|i| input.part_name(i));
        let local = part
            .and_then(|name| input.named_style::<PartStyle>(name))
            .and_then(|row| row.harmony_style.as_ref())
            .map(|style| json!(style));
        emit(
            &mut result,
            direction.address(input),
            merge_style(&global, local.as_ref().unwrap_or(&Value::Null)),
        );
    }
    result
}

pub(super) fn multi_rest(input: &Inputs<'_>) -> Values {
    let policy = input
        .global_style()
        .and_then(|row| row.multi_rest)
        .unwrap_or_default();
    parts(input)
        .map(|(_, name)| prediction(name, json!(policy)))
        .collect()
}

pub(crate) fn resolve_pedal_style(
    global: Option<PedalStyle>,
    part: Option<PedalStyle>,
    local: Option<PedalStyle>,
) -> PedalStyle {
    local.or(part).or(global).unwrap_or_default()
}

pub(crate) fn effective_pedal_style(input: &Inputs<'_>, name: &str, part: &str) -> PedalStyle {
    resolve_pedal_style(
        input.global_style().and_then(|row| row.pedal_style),
        input
            .named_style::<PartStyle>(part)
            .and_then(|row| row.pedal_style),
        input
            .named_style::<PedalAppearance>(name)
            .and_then(|row| row.style),
    )
}

pub(crate) fn effective_pedal_release(input: &Inputs<'_>, name: &str, part: &str) -> bool {
    input
        .named_style::<PedalAppearance>(name)
        .and_then(|row| row.print_release)
        .or_else(|| {
            input.part_property(
                Some(part),
                |row| row.pedal_print_release,
                |row| row.pedal_print_release,
            )
        })
        .unwrap_or(true)
}

fn pedals(
    input: &Inputs<'_>,
    value: impl Fn(Option<&GlobalStyle>, Option<&PartStyle>) -> Value,
) -> Values {
    let global = input.global_style();
    let mut result: Values = parts(input)
        .map(|(_, name)| prediction(name, json!(value(global, None))))
        .collect();
    for (i, row) in input
        .document
        .music
        .spans
        .iter()
        .flat_map(|spans| spans.pedal.iter().flatten())
        .enumerate()
    {
        let part = input.named_style(&row.part);
        emit(
            &mut result,
            input.address(&format!("/music/spans/pedal/{i}")),
            value(global, part),
        );
    }
    result
}

pub(super) fn pedal_style(input: &Inputs<'_>) -> Values {
    pedals(input, |global, part| {
        json!(resolve_pedal_style(
            global.and_then(|row| row.pedal_style),
            part.and_then(|row| row.pedal_style),
            None,
        ))
    })
}

pub(super) fn pedal_print_release(input: &Inputs<'_>) -> Values {
    pedals(input, |global, part| {
        json!(part
            .and_then(|row| row.pedal_print_release)
            .or(global.and_then(|row| row.pedal_print_release))
            .unwrap_or(true))
    })
}

pub(super) fn tuplet_bracket_shape(input: &Inputs<'_>) -> Values {
    let mut result: Values = parts(input)
        .map(|(_, name)| {
            prediction(
                name,
                json!(input
                    .global_style()
                    .and_then(|row| row.tuplet_bracket_shape)
                    .unwrap_or_default()),
            )
        })
        .collect();
    for tuplet in super::notation::tuplets(input) {
        let part = tuplet
            .head
            .position
            .part
            .and_then(|part| input.part_name(part));
        emit(
            &mut result,
            tuplet.address(input),
            input
                .part_property(
                    part,
                    |row| row.tuplet_bracket_shape,
                    |row| row.tuplet_bracket_shape,
                )
                .unwrap_or_default(),
        );
    }
    result
}

#[derive(Default)]
struct Indication<'a> {
    kind: IndicationKind,
    id: Option<&'a str>,
    staff: Option<&'a str>,
    scope: Option<&'a str>,
    part: Option<&'a str>,
    from: Option<&'a str>,
    top: Option<&'a str>,
    text: Option<&'a str>,
    return_to: Option<&'a str>,
    sign: Option<&'a str>,
    figures: &'a [Figure],
    pointer: String,
    cut: Option<RouteCut>,
}

impl Indication<'_> {
    fn address(&self, input: &Inputs<'_>) -> DerivationAddress {
        input.address(&self.pointer)
    }
}
const DIRECTIONS: &[IndicationKind] = &[
    IndicationKind::FiguredBass,
    IndicationKind::Dynamic,
    IndicationKind::Text,
    IndicationKind::Harmony,
    IndicationKind::Tempo,
    IndicationKind::Rehearsal,
];

fn directions<'a, 'score>(
    input: &'a Inputs<'score>,
) -> impl Iterator<Item = Indication<'a>> + use<'a, 'score> {
    input
        .document
        .music
        .measures
        .iter()
        .enumerate()
        .flat_map(move |(measure, bar)| {
            let mut rows: Vec<_> = bar
                .directions
                .iter()
                .flat_map(Directions::records)
                .collect();
            rows.sort_by_key(|row| DIRECTIONS.iter().position(|&kind| kind == row.kind));
            rows.into_iter().map(move |row| Indication {
                kind: row.kind,
                id: row.id,
                staff: row.staff,
                scope: row.scope,
                text: row.text,
                return_to: row.return_to,
                figures: row.figures,
                pointer: format!(
                    "/music/measures/{measure}/directions/{}/{}",
                    row.kind, row.row
                ),
                cut: Some(input.index().cut_in_measure(measure, row.at)),
                ..Indication::default()
            })
        })
}

fn spans<'a, 'score>(
    input: &'a Inputs<'score>,
) -> impl Iterator<Item = Indication<'a>> + use<'a, 'score> {
    input.document.music.spans.iter().flat_map(|spans| {
        macro_rules! table {
            ($kind:ident: $variant:ident, $row:ident $(, $field:ident: $value:expr)*) => {
                spans.$kind.iter().flatten().enumerate().map(|(i, $row)| Indication {
                    kind: IndicationKind::$variant, pointer: format!("/music/spans/{}/{i}", stringify!($kind)),
                    $($field: $value,)* ..Indication::default()
                })
            };
        }
        // These are the span kinds used by one or more presentation rules.
        table!(arpeggio: Arpeggio, row, from: Some(&row.bottom), top: Some(&row.top))
            .chain(table!(glissando: Glissando, row, from: Some(&row.from)))
            .chain(table!(hairpin: Hairpin, row, from: Some(&row.from), scope: row.scope.as_deref()))
            .chain(table!(hammer_on: HammerOn, row, from: Some(&row.from)))
            .chain(table!(line: Line, row, id: row.id.as_deref(), from: Some(&row.from),
                scope: row.scope.as_deref(), text: row.text.as_deref()))
            .chain(table!(octave_line: OctaveLine, row, staff: Some(&row.staff), sign: Some(&row.sign)))
            .chain(table!(pedal: Pedal, row, part: Some(&row.part)))
            .chain(table!(pull_off: PullOff, row, from: Some(&row.from)))
            .chain(table!(slide: Slide, row, from: Some(&row.from)))
            .chain(table!(voice_leading: VoiceLeading, row, from: Some(&row.from)))
    })
}

fn route_signs<'a>(input: &Inputs<'a>) -> impl Iterator<Item = Indication<'a>> {
    input.document.music.routes.iter().flat_map(|routes| {
        (0..routes.target.as_ref().map_or(0, Vec::len))
            .map(|i| Indication {
                kind: IndicationKind::Target,
                pointer: format!("/music/routes/target/{i}"),
                ..Indication::default()
            })
            .chain(
                (0..routes.jump.as_ref().map_or(0, Vec::len)).map(|i| Indication {
                    kind: IndicationKind::Jump,
                    pointer: format!("/music/routes/jump/{i}"),
                    ..Indication::default()
                }),
            )
    })
}

fn ordinary_staff<'a>(input: &'a Inputs<'_>, part: usize, last: bool) -> Option<&'a str> {
    let staves = input.cache.ordinary_staves.get(part)?;
    if last { staves.last() } else { staves.first() }.map(String::as_str)
}

fn default_staff<'a>(input: &'a Inputs<'_>, row: &Indication<'a>) -> Option<&'a str> {
    let index = input.index();
    if matches!(
        row.kind,
        IndicationKind::Tempo
            | IndicationKind::Rehearsal
            | IndicationKind::Target
            | IndicationKind::Jump
    ) {
        return ordinary_staff(input, 0, false);
    }
    if row.kind == IndicationKind::Pedal {
        return ordinary_staff(input, index.name(row.part?)?.part?, true);
    }
    if let Some(staff) = row.staff {
        return Some(staff);
    }
    if let Some(at) = row.from {
        let name = at.split('@').next().unwrap();
        if let Some(staff) = index
            .written_position(name)
            .and_then(|at| at.staff)
            .and_then(|rank| input.staff(rank))
        {
            return Some(staff);
        }
    }
    let Some(scope) = row.scope else {
        return ordinary_staff(input, 0, false);
    };
    let entry = index.name(scope)?;
    match entry.kind {
        RecordKind::Part => ordinary_staff(input, entry.part?, false),
        RecordKind::Voice => input.document.music.parts[entry.part?]
            .voices
            .iter()
            .find(|row| row.id.as_deref() == Some(scope))
            .map(|row| row.staff.as_str()),
        _ => Some(scope),
    }
}

fn paired_trill_side(input: &Inputs<'_>, row: &Indication<'_>) -> Option<Placement> {
    let name = row.id?;
    let style = input.named_style::<SpanStyle>(name)?;
    if row.kind != IndicationKind::Line
        || style.line_type != Some(LineType::Wavy)
        || row.text.is_some()
        || style
            .spread
            .as_ref()
            .is_some_and(|pieces| !pieces.is_empty())
        || input
            .named_styles::<SpanEndStyle>(name)
            .any(|(_, end)| end.line_end.is_some_and(|end| end != LineEnd::None))
    {
        return None;
    }
    let staff = input
        .named_style::<DisplayStaff>(name)
        .map(|row| row.staff.as_str())
        .or_else(|| default_staff(input, row))?;
    let cut = input.index().cut(row.from?)?;
    super::notation::trill_side(input, cut.into(), input.index().rank(staff))
}

pub(super) fn single_staff_with_lyrics(input: &Inputs<'_>, part: &crate::schema::Part) -> bool {
    part.staves.len() == 1
        && part.id.as_deref().is_some_and(|name| {
            input
                .document
                .lyrics
                .iter()
                .flat_map(|table| &table.0)
                .any(|(part, rows)| part == name && !rows.is_empty())
        })
}

fn placement(input: &Inputs<'_>, row: &Indication<'_>) -> Option<Placement> {
    if let Some(side) = paired_trill_side(input, row) {
        return Some(side);
    }
    match row.kind {
        IndicationKind::Text
        | IndicationKind::Harmony
        | IndicationKind::Tempo
        | IndicationKind::Rehearsal
        | IndicationKind::Slide
        | IndicationKind::Glissando => Some(Placement::Above),
        IndicationKind::FiguredBass | IndicationKind::Pedal => Some(Placement::Below),
        IndicationKind::Line | IndicationKind::Hairpin | IndicationKind::Dynamic => {
            let part = default_staff(input, row)
                .and_then(|staff| input.index().name(staff)?.part)
                .and_then(|part| input.document.music.parts.get(part));
            let upper = part.is_some_and(|part| single_staff_with_lyrics(input, part));
            Some(if upper {
                Placement::Above
            } else {
                Placement::Below
            })
        }
        _ => None,
    }
}

pub(super) fn direction_display_staff(input: &Inputs<'_>) -> Values {
    directions(input)
        .chain(spans(input).filter(|row| {
            !matches!(
                row.kind,
                IndicationKind::Slur
                    | IndicationKind::Tie
                    | IndicationKind::Tremolo
                    | IndicationKind::Arpeggio
                    | IndicationKind::NonArpeggiate
            )
        }))
        .chain(route_signs(input))
        .map(|row| prediction(row.address(input), json!(default_staff(input, &row))))
        .collect()
}

pub(super) fn direction_placement(input: &Inputs<'_>) -> Values {
    directions(input)
        .chain(spans(input))
        .filter_map(|row| {
            Some(prediction(
                row.address(input),
                json!(placement(input, &row)?),
            ))
        })
        .collect()
}

pub(super) fn octave_line_placement(input: &Inputs<'_>) -> Values {
    spans(input)
        .filter(|row| row.kind == IndicationKind::OctaveLine)
        .map(|row| {
            let shift = super::pitch::octave_shift(row.sign.unwrap());
            prediction(
                row.address(input),
                json!(if shift < 0 {
                    Placement::Above
                } else {
                    Placement::Below
                }),
            )
        })
        .collect()
}

pub(super) fn arpeggio_unbroken(input: &Inputs<'_>) -> Values {
    spans(input)
        .filter(|row| row.kind == IndicationKind::Arpeggio)
        .map(|row| {
            let staff = |name| input.index().written_position(name).and_then(|at| at.staff);
            prediction(
                row.address(input),
                json!(staff(row.from.unwrap()) != staff(row.top.unwrap())),
            )
        })
        .collect()
}

pub(super) fn ranks(pins: &[Option<usize>]) -> (Vec<usize>, Vec<(usize, &'static str)>) {
    let count = pins.len();
    let mut taken = vec![false; count];
    let mut ranks = vec![None; count];
    let mut faults = Vec::new();
    for (i, &pin) in pins.iter().enumerate() {
        let Some(pin) = pin else { continue };
        let rank = pin - 1;
        let fault = if count < 2 {
            "\"order\" ranks objects on one side of a note or staff, and this one is alone there."
        } else if rank >= count {
            "\"order\" is higher than the number of objects on this side."
        } else if taken[rank] {
            "Another object on this side has the same \"order\"."
        } else {
            taken[rank] = true;
            ranks[i] = Some(rank);
            continue;
        };
        faults.push((i, fault));
    }
    let mut free = (0..count).filter(|&rank| !taken[rank]);
    let ranks = ranks
        .into_iter()
        .map(|rank| rank.unwrap_or_else(|| free.next().unwrap()))
        .collect();
    (ranks, faults)
}

/// The explicit ranks that cannot be.
pub(crate) fn pin_faults(input: &Inputs<'_>) -> Vec<crate::Fault> {
    let mut faults = Vec::new();
    stacks(input, &mut faults);
    faults
}

pub(super) fn stacking_order(input: &Inputs<'_>) -> Values {
    stacks(input, &mut Vec::new())
}

fn direction_columns<'a>(
    input: &'a Inputs<'_>,
    row: &Indication<'a>,
) -> Option<(&'a str, Placement, [bool; 2])> {
    let staff = input
        .addressed_style::<DisplayStaff>(&row.pointer)
        .map(|row| row.staff.as_str())
        .or_else(|| default_staff(input, row))?;
    let side = input
        .addressed_style::<DirectionStyle>(&row.pointer)
        .and_then(|row| row.placement)
        .or_else(|| placement(input, row))?;
    let mut sides = [true, false];
    if row.kind == IndicationKind::FiguredBass {
        sides = [false; 2];
        for (i, _) in row.figures.iter().enumerate() {
            let figure_side = input
                .named_styles::<BassFigureStyle>(input.id_at(&row.pointer).unwrap_or_default())
                .find(|(_, style)| style.figure as usize == i + 1)
                .and_then(|(_, style)| style.placement)
                .unwrap_or(side);
            sides[usize::from(figure_side != side)] = true;
        }
    }
    Some((staff, side, sides))
}

pub(crate) fn direction_stack_groups(input: &Inputs<'_>) -> Vec<crate::interop::DirectionStack> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for row in directions(input) {
        let Some((staff, side, sides)) = direction_columns(input, &row) else {
            continue;
        };
        let kind = DIRECTIONS
            .iter()
            .position(|&kind| kind == row.kind)
            .unwrap();
        let name = input.id_at(&row.pointer).filter(|_| !sides[0] || !sides[1]);
        for (i, below) in [side == Placement::Below, side != Placement::Below]
            .into_iter()
            .enumerate()
        {
            if sides[i] {
                groups
                    .entry((row.cut.unwrap(), staff, below))
                    .or_default()
                    .push((kind, name.map(str::to_owned)));
            }
        }
    }
    groups
        .into_iter()
        .filter(|(_, rows)| rows.len() > 1)
        .map(|((_, _, below), mut rows)| {
            rows.sort_by_key(|row| row.0);
            crate::interop::DirectionStack {
                below,
                members: rows.into_iter().map(|(_, name)| name).collect(),
            }
        })
        .collect()
}

/// The earliest longest increasing subsequence fills the free ranks.
pub(crate) fn stacking_pins(order: &[usize]) -> impl Iterator<Item = (usize, u32)> + '_ {
    let mut seen = vec![false; order.len()];
    let valid = order.iter().all(|&rank| {
        seen.get_mut(rank)
            .is_some_and(|seen| !std::mem::replace(seen, true))
    });
    let order = if valid { order } else { &[] };
    let mut suffix = vec![0; order.len()];
    let mut tails = Vec::new();
    for (i, &rank) in order.iter().enumerate().rev() {
        let reversed = order.len() - rank;
        let depth = tails.partition_point(|&last| last < reversed);
        if depth == tails.len() {
            tails.push(reversed);
        } else {
            tails[depth] = reversed;
        }
        suffix[i] = depth + 1;
    }
    let mut remaining = tails.len();
    let mut last = None;
    order
        .iter()
        .copied()
        .enumerate()
        .filter_map(move |(i, rank)| {
            if remaining > 0 && suffix[i] == remaining && last.is_none_or(|last| rank > last) {
                last = Some(rank);
                remaining -= 1;
                None
            } else {
                Some((rank, (i + 1) as u32))
            }
        })
}

fn stacks(input: &Inputs<'_>, faults: &mut Vec<crate::Fault>) -> Values {
    let mut result = super::notation::mark_stacks(input, faults);
    let mut stacks = BTreeMap::<_, Vec<_>>::new();
    let mut primary = BTreeMap::<_, (usize, usize, bool)>::new();
    for row in directions(input) {
        let Some((staff, side, sides)) = direction_columns(input, &row) else {
            continue;
        };
        let style = input.addressed_style::<DirectionStyle>(&row.pointer);
        let kind = DIRECTIONS
            .iter()
            .position(|&kind| kind == row.kind)
            .unwrap();
        let pin = style.and_then(|row| row.order).map(|rank| rank as usize);
        let component = usize::from(
            row.kind == IndicationKind::Tempo && row.text.is_some_and(|text| text != "${auto}")
                || row.kind == IndicationKind::Dynamic && row.return_to.is_some(),
        );
        let opposite = side.opposite();
        primary.insert(row.pointer.clone(), (component, 0, sides[0]));
        for (i, side) in [side, opposite].into_iter().enumerate() {
            if sides[i] {
                stacks
                    .entry((row.cut.unwrap(), staff, side))
                    .or_default()
                    .push((kind, row.pointer.clone(), pin, i == 0));
            }
        }
    }
    for mut rows in stacks.into_values() {
        rows.sort_by_key(|row| row.0);
        let pins: Vec<_> = rows.iter().map(|row| row.2).collect();
        let (ranks, invalid) = ranks(&pins);
        for (i, reason) in invalid {
            let (at, _) = input
                .named_styles::<DirectionStyle>(input.id_at(&rows[i].1).unwrap_or_default())
                .next()
                .unwrap();
            faults.push(crate::Fault::new(
                INVALID_DIRECTION_ORDER,
                format!("/appearance/direction/{at}/order"),
                reason,
            ));
        }
        for ((_, name, _, on_primary), rank) in rows.into_iter().zip(ranks) {
            let (_, primary_rank, has_primary) = primary.get_mut(&name).unwrap();
            if on_primary || !*has_primary {
                *primary_rank = rank;
            }
        }
    }
    for (name, (component, rank, _)) in primary {
        emit(&mut result, input.address(&name), (component, rank));
    }
    result
}
