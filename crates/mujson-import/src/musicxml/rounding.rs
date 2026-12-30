//! Exact times for a measure whose tick grid is too coarse for its written values.
//!
//! MusicXML counts durations in whole divisions, so a writer rounds the members of a tuplet that
//! its divisions cannot hold. The written value and the ratio of such a note say its exact
//! duration. Every movement of the cursor is then read so that it ends where the exact time
//! already has an onset or an end.
use super::*;
use mujson_core::written_value_duration;

struct Timed<'a, 'i> {
    node: Xml<'a, 'i>,
    raw: Rational,
    exact: Rational,
}

pub(super) fn raw_duration(node: Xml<'_, '_>, divisions: u32) -> Option<Rational> {
    let least = i64::from(node.has_tag_name("note"));
    let ticks = value(node, "duration")?
        .parse::<i64>()
        .ok()
        .filter(|&value| value >= least)?;
    Rational::new(ticks, divisions).ok()
}

/// The duration that the written value, the dots and the time modification give.
pub(super) fn written_duration(node: Xml<'_, '_>) -> Option<Rational> {
    let written = written_value_duration(
        common::durations::written_type(value(node, "type")?)?,
        children(node, "dot").count().try_into().ok()?,
    )?;
    let Some(modification) = child(node, "time-modification") else {
        return Some(written);
    };
    let slot = |name| {
        value(modification, name)?
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=64).contains(n))
    };
    let scale = Rational::new(i64::from(slot("normal-notes")?), slot("actual-notes")?).ok()?;
    written.checked_mul(scale).ok()
}

fn timed<'a, 'i>(node: Xml<'a, 'i>, divisions: u32) -> Option<Timed<'a, 'i>> {
    let raw = raw_duration(node, divisions)?;
    let rounded = |exact: &Rational| {
        let ticks = Rational::new(i64::from(divisions), 1).and_then(|n| exact.checked_mul(n));
        ticks.is_ok_and(|ticks| ticks.whole().is_none()) && near(raw, *exact, divisions, 1)
    };
    Some(Timed {
        node,
        raw,
        exact: written_duration(node).filter(rounded).unwrap_or(raw),
    })
}

/// Whether two times are less than so many ticks apart.
pub(super) fn near(a: Rational, b: Rational, divisions: u32, ticks: i64) -> bool {
    let apart = a.max(b).checked_sub(a.min(b));
    apart
        .and_then(|apart| Ok(apart < Rational::new(ticks, divisions)?))
        .unwrap_or(false)
}

fn tuplet_signs(node: Xml<'_, '_>, kind: &str) -> usize {
    children(node, "notations")
        .flat_map(|group| children(group, "tuplet"))
        .filter(|sign| sign.attribute("type") == Some(kind))
        .count()
}

/// Returns the exact durations of the notes and cursor movements of a measure whose divisions
/// cannot hold them, by source offset. A movement forward by a backup, or the reverse, is
/// negative. Without a single reading of all movements the measure is left as it is written.
pub(super) fn prove(
    measure: Xml<'_, '_>,
    divisions: u32,
    nominal: Option<Rational>,
    notices: &mut Vec<Diagnostic>,
) -> BTreeMap<usize, Rational> {
    let mut first = None;
    let edits = exact_times(measure, divisions, nominal, &mut first).unwrap_or_default();
    if let Some(first) = first.filter(|_| !edits.is_empty()) {
        notices.push(xml::notice(
            first,
            SOURCE_REPAIRED,
            "The divisions cannot hold the durations of this measure exactly; its written \
             values and tuplets give the exact times",
        ));
    }
    edits
}

fn exact_times<'a, 'i>(
    measure: Xml<'a, 'i>,
    mut divisions: u32,
    nominal: Option<Rational>,
    first: &mut Option<Xml<'a, 'i>>,
) -> Option<BTreeMap<usize, Rational>> {
    if !children(measure, "note").any(|row| child(row, "time-modification").is_some()) {
        return None;
    }
    let mut edits = BTreeMap::new();
    let mut known: BTreeSet<_> = nominal.into_iter().chain([Rational::ZERO]).collect();
    // Where the source counts itself to be, and where it is.
    let (mut counted, mut cursor) = (Rational::ZERO, Rational::ZERO);
    let mut note_end = Rational::ZERO;
    let mut leader: Option<Timed<'_, '_>> = None;
    // The notes of the open tuplet so far, and the rounded durations so far.
    let (mut open, mut members, mut rounded) = (0, 0, 0);
    // Whether the writer moves the cursor from its count or from the exact time.
    let mut by_count_moves = None;
    let mut rows = elements(measure).peekable();
    while let Some(node) = rows.next() {
        match node.tag_name().name() {
            "attributes" => {
                if let Some(raw) = value(node, "divisions") {
                    divisions = raw.parse().ok().filter(|&n| n > 0)?;
                }
            }
            "note" if child(node, "grace").is_none() => {
                let chord = child(node, "chord").is_some();
                let note = match &leader {
                    Some(leader) if chord => Timed {
                        node,
                        raw: raw_duration(node, divisions)?,
                        exact: leader.exact,
                    },
                    _ => timed(node, divisions)?,
                };
                if note.raw != note.exact {
                    first.get_or_insert(node);
                    edits.insert(node.range().start, note.exact);
                }
                if chord {
                    if leader.as_ref().is_some_and(|leader| leader.raw != note.raw) {
                        return None;
                    }
                    continue;
                }
                rounded += i64::from(note.raw != note.exact);
                counted = counted.checked_add(note.raw).ok()?;
                cursor = cursor.checked_add(note.exact).ok()?;
                note_end = cursor;
                known.insert(cursor);
                if open == 0 {
                    members = 0;
                }
                members += 1;
                open += tuplet_signs(node, "start");
                open = open.saturating_sub(tuplet_signs(note.node, "stop"));
                leader = Some(note);
            }
            "backup" | "forward" => {
                let mut run = vec![node];
                while let Some(next) =
                    rows.next_if(|next| matches!(next.tag_name().name(), "backup" | "forward"))
                {
                    run.push(next);
                }
                let distance = run.iter().try_fold(Rational::ZERO, |sum, &row| {
                    let step = raw_duration(row, divisions)?;
                    if row.has_tag_name("backup") {
                        sum.checked_sub(step).ok()
                    } else {
                        sum.checked_add(step).ok()
                    }
                })?;
                let by_count = counted.checked_add(distance).ok()?;
                let by_time = cursor.checked_add(distance).ok()?;
                // Within a tuplet, a small step between two notes only corrects the count.
                let drift = open > 0
                    && cursor == note_end
                    && near(distance, Rational::ZERO, divisions, members + 1)
                    && rows.peek().is_some_and(|next| {
                        next.has_tag_name("note")
                            && value(*next, "voice")
                                == leader.as_ref().and_then(|note| value(note.node, "voice"))
                    });
                let target = if drift {
                    cursor
                } else if by_count == by_time {
                    by_time
                } else if by_count.max(by_time) < Rational::ZERO
                    && near(by_count, Rational::ZERO, divisions, rounded + 1)
                {
                    Rational::ZERO
                } else if let Some(time) = landing(&known, by_count, by_time, divisions) {
                    if time == by_count || time == by_time {
                        by_count_moves = Some(time == by_count);
                    }
                    time
                } else if by_count_moves? {
                    by_count
                } else {
                    by_time
                };
                counted = by_count;
                if target != by_time {
                    let step = target.checked_sub(cursor).ok()?;
                    let step = if node.has_tag_name("backup") {
                        Rational::ZERO.checked_sub(step).ok()?
                    } else {
                        step
                    };
                    first.get_or_insert(node);
                    edits.insert(node.range().start, step);
                    edits.extend(
                        run[1..]
                            .iter()
                            .map(|row| (row.range().start, Rational::ZERO)),
                    );
                }
                cursor = target;
            }
            _ => {}
        }
    }
    Some(edits)
}

/// The one known time that a movement reaches, whether the writer counted rounded durations or
/// exact ones.
fn landing(
    known: &BTreeSet<Rational>,
    by_count: Rational,
    by_time: Rational,
    divisions: u32,
) -> Option<Rational> {
    let exactly = [by_count, by_time]
        .into_iter()
        .filter(|time| known.contains(time))
        .collect::<Vec<_>>();
    if let [time] = exactly[..] {
        return Some(time);
    }
    let mut close = known
        .iter()
        .filter(|&&time| near(time, by_count, divisions, 1) || near(time, by_time, divisions, 1));
    close.next().copied().filter(|_| close.next().is_none())
}
