use super::*;
use mujson_core::RouteCut;

pub(super) type Pair<'r, 'a, 'i> = (&'r Endpoint<'a, 'i>, &'r Endpoint<'a, 'i>);

struct Mark<'r, 'a, 'i> {
    row: &'r Endpoint<'a, 'i>,
    cut: Position,
    instant: Position,
    phase: i64,
}

pub(super) fn same_stop(left: Xml<'_, '_>, right: Xml<'_, '_>) -> bool {
    xml::hidden(left) == xml::hidden(right) && xml::same_element(left, right)
}

/// The side to which a slur is curved: its two control points lie on one side of its ends.
fn drawn_side(start: Xml<'_, '_>, stop: Xml<'_, '_>) -> Option<Placement> {
    let [start, stop] =
        [start, stop].map(|row| row.attribute("bezier-y")?.trim().parse::<f64>().ok());
    let (start, stop) = start.zip(stop)?;
    if start > 0.0 && stop > 0.0 {
        Some(Placement::Above)
    } else if start < 0.0 && stop < 0.0 {
        Some(Placement::Below)
    } else {
        None
    }
}

/// The side of a slur that states none, and the reason, from the sides that all the slurs with its
/// ends state. Where the others state one side only, they were turned away from this one.
pub(super) fn side_among(
    start: Xml<'_, '_>,
    stop: Xml<'_, '_>,
    stated: &[Option<Placement>],
) -> Option<(Placement, &'static str)> {
    if stated.len() < 2 {
        return None;
    }
    if let Some(side) = drawn_side(start, stop) {
        return Some((side, "its shape (bezier-y) shows it"));
    }
    let mut others = stated.iter().flatten();
    let other = others.next()?;
    if others.any(|side| side != other) {
        return None;
    }
    Some(match other {
        Placement::Above => (Placement::Below, "the other one is above"),
        Placement::Below => (Placement::Above, "the other one is below"),
    })
}

pub(super) fn written_key(cut: Position, phase: i64, lengths: &[Rational]) -> (Position, i64) {
    let cut = if lengths.get(cut.bar) == Some(&cut.at) {
        Position {
            bar: cut.bar + 1,
            at: Rational::ZERO,
        }
    } else {
        cut
    };
    (cut, phase)
}

pub(super) fn pair<'r, 'a, 'i>(
    endpoints: &'r [Endpoint<'a, 'i>],
    grace_cuts: &BTreeMap<usize, (Position, i64)>,
    out: &mut Output,
) -> Result<Vec<Pair<'r, 'a, 'i>>> {
    let mut marks = Vec::new();
    for row in endpoints.iter().filter(|row| row.kind == Kind::Slur) {
        let (cut, phase) = grace_cuts
            .get(&row.serial)
            .copied()
            .unwrap_or((row.position, 0));
        let (instant, _) = written_key(cut, phase, &out.lengths);
        marks.push(Mark {
            row,
            cut,
            instant,
            phase,
        });
    }
    marks.sort_by_key(|mark| {
        (
            mark.instant,
            mark.phase,
            mark.row.start,
            mark.row.node.range().start,
        )
    });
    let mut active = BTreeMap::<_, BTreeSet<usize>>::new();
    let mut pairs = BTreeSet::new();
    let mut written = BTreeMap::<usize, usize>::new();
    let mut redundant = BTreeSet::new();
    let mut same_head_stops = BTreeMap::<_, usize>::new();
    let mut source_starts = BTreeMap::<_, BTreeSet<_>>::new();
    for mark in &marks {
        if mark.row.start {
            source_starts
                .entry(mark.row.number)
                .or_default()
                .insert(mark.row.node.range().start);
        } else {
            *same_head_stops
                .entry((mark.row.serial, mark.row.number))
                .or_default() += 1;
        }
    }

    let mut stops_at_instant = BTreeMap::<_, Vec<usize>>::new();
    for (index, mark) in marks.iter().enumerate() {
        let number = mark.row.number;
        let open = active.entry(number).or_default();
        if mark.row.start {
            open.insert(index);
            continue;
        }
        let remaining = same_head_stops
            .get_mut(&(mark.row.serial, number))
            .expect("counted stop");
        let stops = stops_at_instant.entry((mark.instant, number)).or_default();
        if let Some(front) = choose(&marks, index, open, *remaining, false)? {
            open.remove(&front);
            written.insert(index, front);
            stops.push(index);
            pairs.insert((front, index));
            *remaining -= 1;
        } else if stops.iter().any(|&prior| {
            let at = marks[prior].row.node.range().start;
            let to = mark.row.node.range().start;
            let front = &marks[written[&prior]];
            (front.instant, front.phase) < (mark.instant, mark.phase)
                && same_stop(marks[prior].row.node, mark.row.node)
                && !(at < to
                    && source_starts
                        .get(number)
                        .is_some_and(|starts| starts.range(at..to).next().is_some()))
        }) {
            redundant.insert(index);
            out.notices.push(xml::notice(
                mark.row.node,
                SOURCE_REPAIRED,
                "Left out a second end of this slur at the same time",
            ));
        }
    }
    if written.len() + redundant.len() < marks.iter().filter(|mark| !mark.row.start).count() {
        active.clear();
        let mut by_bar = BTreeMap::<_, Vec<_>>::new();
        for (index, mark) in marks.iter().enumerate() {
            by_bar.entry(mark.cut.bar).or_default().push(index);
        }
        for visit in &out.route_visits {
            for &index in by_bar.get(&visit.measure).into_iter().flatten() {
                let mark = &marks[index];
                let cut = RouteCut {
                    measure: mark.cut.bar,
                    offset: mark.cut.at,
                };
                if !visit.reaches(cut, mark.phase >= i64::MIN / 4) || redundant.contains(&index) {
                    continue;
                }
                let open = active.entry(mark.row.number).or_default();
                if mark.row.start {
                    open.insert(index);
                } else if let Some(front) = written.get(&index) {
                    open.remove(front);
                } else if let Some(front) = choose(&marks, index, open, 1, true)? {
                    open.remove(&front);
                    pairs.insert((front, index));
                }
            }
        }
    }

    let used_starts = pairs
        .iter()
        .map(|(front, _)| *front)
        .collect::<BTreeSet<_>>();
    let used_stops = pairs.iter().map(|(_, back)| *back).collect::<BTreeSet<_>>();
    for (index, mark) in marks.iter().enumerate() {
        if !mark.row.start && !used_stops.contains(&index) && !redundant.contains(&index) {
            return Err(at(
                mark.row.node,
                INVALID_MUSICXML_SLUR,
                "This slur ends without a matching start. Check its number and first note",
            ));
        }
    }
    for (index, mark) in marks.iter().enumerate() {
        if mark.row.start && !used_starts.contains(&index) {
            return Err(at(
                mark.row.node,
                INVALID_MUSICXML_SLUR,
                "This slur starts but never ends. Mark its last note",
            ));
        }
    }
    let mut matched_copies = BTreeMap::<_, Vec<_>>::new();
    for (front, back) in &pairs {
        let row = marks[*back].row;
        if same_head_stops[&(row.serial, row.number)] == 0 {
            matched_copies
                .entry((row.serial, row.number))
                .or_default()
                .push((*front, row.node));
        }
    }
    for group in matched_copies.values().filter(|group| group.len() > 1) {
        if group
            .iter()
            .map(|(front, _)| front)
            .collect::<BTreeSet<_>>()
            .len()
            == group.len()
        {
            let source = group
                .iter()
                .map(|(_, node)| *node)
                .min_by_key(|row| row.range().start)
                .expect("matched repeated stops");
            out.notices.push(xml::notice(
                source,
                SOURCE_REPAIRED,
                "Used the repeated stop signs on this note to end the matching slurs",
            ));
        }
    }
    Ok(pairs
        .into_iter()
        .map(|(a, b)| (marks[a].row, marks[b].row))
        .collect())
}

fn choose(
    marks: &[Mark<'_, '_, '_>],
    index: usize,
    open: &BTreeSet<usize>,
    remaining_stops: usize,
    routed: bool,
) -> Result<Option<usize>> {
    let stop = &marks[index];
    let key = (stop.instant, stop.phase);
    let mut best = None;
    let mut candidates = Vec::new();
    for &front in open {
        let start = &marks[front];
        let start_key = (start.instant, start.phase);
        if start.row.serial == stop.row.serial || start_key == key || !routed && start_key > key {
            continue;
        }
        let rank = (
            start.row.scope.0 == stop.row.scope.0,
            start.row.scope.1 == stop.row.scope.1,
        );
        if best.is_none_or(|best| rank > best) {
            candidates.clear();
            best = Some(rank);
        }
        if best == Some(rank) {
            candidates.push(front);
        }
    }
    if candidates.len() <= 1 {
        return Ok(candidates.first().copied());
    }
    if candidates.len() == remaining_stops {
        return Ok(candidates
            .into_iter()
            .min_by_key(|&front| marks[front].row.node.range().start));
    }
    // In the order of the document a number is free again after its stop: a start right before
    // this stop, with no other end of that number between them, is the one it ends.
    let place = |index: usize| marks[index].row.node.range().start;
    let number = |index: usize| marks[index].row.node.attribute("number").unwrap_or("1");
    let last = candidates
        .iter()
        .copied()
        .filter(|&front| number(front) == number(index) && place(front) < place(index))
        .max_by_key(|&front| place(front));
    if let Some(front) = last.filter(|&front| {
        !(0..marks.len()).any(|other| {
            number(other) == number(index)
                && place(front) < place(other)
                && place(other) < place(index)
        })
    }) {
        return Ok(Some(front));
    }
    let lines = candidates
        .iter()
        .take(6)
        .map(|&front| xml::location(marks[front].row.node).0)
        .collect::<Vec<_>>();
    Err(at(
        stop.row.node,
        INVALID_MUSICXML_SLUR,
        format!("This slur can end any of the slurs that begin on lines {lines:?}"),
    ))
}
