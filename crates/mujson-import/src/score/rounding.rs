//! A complete printed tuplet can prove a finer clock than XML's tick grid.
use super::*;
use mujson_core::written_value_duration;

struct Member<'a, 'i> {
    node: Xml<'a, 'i>,
    duration: Rational,
    ideal: Rational,
    scale: Rational,
    normal_span: Rational,
    voice: Option<&'a str>,
}

fn member<'a, 'i>(node: Xml<'a, 'i>, divisions: u32) -> Option<Member<'a, 'i>> {
    let modification = child(node, "time-modification")?;
    let slot = |name| {
        value(modification, name)?
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=64).contains(n))
    };
    let actual = slot("actual-notes")?;
    let normal = slot("normal-notes")?;
    let scale = Rational::new(i64::from(normal), actual).ok()?;
    let written = rhythm::written_type(value(node, "type")?)?;
    let dots = children(node, "dot").count().try_into().ok()?;
    let written = written_value_duration(written, dots)?;
    let normal_unit = match value(modification, "normal-type") {
        Some(kind) => written_value_duration(
            rhythm::written_type(kind)?,
            children(modification, "normal-dot")
                .count()
                .try_into()
                .ok()?,
        )?,
        None => written,
    };
    let duration = raw_duration(node, divisions)?;
    let ideal = written.checked_mul(scale).ok()?;
    let difference = duration.checked_sub(ideal).ok()?;
    let ticks = difference
        .checked_mul(Rational::new(i64::from(divisions), 1).ok()?)
        .ok()?;
    if ticks <= Rational::new(-1, 1).ok()? || ticks >= Rational::ONE {
        return None;
    }
    Some(Member {
        node,
        duration,
        ideal,
        scale,
        normal_span: normal_unit
            .checked_mul(Rational::new(i64::from(normal), 1).ok()?)
            .ok()?,
        voice: value(node, "voice"),
    })
}

fn raw_duration(node: Xml<'_, '_>, divisions: u32) -> Option<Rational> {
    let ticks = value(node, "duration")?
        .parse::<i64>()
        .ok()
        .filter(|&value| value > 0)?;
    Rational::new(ticks, divisions).ok()
}

fn signs<'a, 'i>(node: Xml<'a, 'i>, kind: &'static str) -> impl Iterator<Item = Xml<'a, 'i>> {
    children(node, "notations")
        .flat_map(|group| children(group, "tuplet"))
        .filter(move |sign| sign.attribute("type") == Some(kind))
}

/// Return source-duration substitutions only when the group has a unique
/// printed extent and its end meets the following source grid exactly.
pub(super) fn prove(
    measure: Xml<'_, '_>,
    divisions: u32,
    nominal: Option<Rational>,
    notices: &mut Vec<Diagnostic>,
) -> BTreeMap<usize, Rational> {
    if !children(measure, "note").any(|row| child(row, "time-modification").is_some()) {
        return BTreeMap::new();
    }
    let mut rows = Vec::new();
    let mut cursor = Rational::ZERO;
    let mut divisions = divisions;
    for node in elements(measure) {
        if node.has_tag_name("attributes") {
            divisions = value(node, "divisions")
                .and_then(|raw| raw.parse().ok())
                .unwrap_or(divisions);
        }
        rows.push((node, cursor, divisions));
        if matches!(node.tag_name().name(), "backup" | "forward")
            || node.has_tag_name("note")
                && child(node, "grace").is_none()
                && child(node, "chord").is_none()
        {
            let Some(duration) = raw_duration(node, divisions) else {
                return BTreeMap::new();
            };
            let next = if node.has_tag_name("backup") {
                cursor.checked_sub(duration)
            } else {
                cursor.checked_add(duration)
            };
            let Ok(next) = next else {
                return BTreeMap::new();
            };
            cursor = next;
        }
    }
    let mut edits = BTreeMap::new();
    let mut index = 0;
    while index < rows.len() {
        if let Some((end, proven)) = prove_group(&rows, index, cursor, nominal) {
            notices.push(xml::notice(rows[index].0, SOURCE_REPAIRED,
                "A complete printed tuplet and its boundary prove exact timing within one tick per member"));
            edits.extend(proven);
            index = end;
        } else {
            index += 1;
        }
    }
    edits
}

type Rows<'a, 'i> = [(Xml<'a, 'i>, Rational, u32)];
type Edits = Vec<(usize, Rational)>;

fn prove_group(
    rows: &Rows<'_, '_>,
    index: usize,
    final_cut: Rational,
    nominal: Option<Rational>,
) -> Option<(usize, Edits)> {
    let (begin, start, divisions) = rows[index];
    if !begin.has_tag_name("note")
        || child(begin, "chord").is_some()
        || child(begin, "grace").is_some()
    {
        return None;
    }
    let mut opening = signs(begin, "start");
    let sign = opening.next().filter(|_| opening.next().is_none())?;
    if child(sign, "tuplet-actual").is_some() || child(sign, "tuplet-normal").is_some() {
        return None;
    }
    let number = sign.attribute("number").unwrap_or("1");
    let first = member(begin, divisions)?;
    let mut edits = Vec::new();
    let mut ideal_end = start;
    let mut last_ideal = None;
    let mut corrected = false;
    let mut closed = false;
    let mut hidden_run = true;
    let mut contradictory_move = false;
    for (offset, &(node, position, resolution)) in rows[index..].iter().enumerate() {
        if closed && !(node.has_tag_name("note") && child(node, "chord").is_some()) {
            return finish_group(
                rows,
                index + offset,
                final_cut,
                nominal,
                ideal_end,
                corrected,
                edits,
            );
        }
        if resolution != divisions {
            return None;
        }
        match node.tag_name().name() {
            "note" if child(node, "grace").is_none() => {
                hidden_run &= xml::hidden(node) && child(node, "cue").is_some();
                if contradictory_move && !hidden_run {
                    return None;
                }
                let next = member(node, divisions)?;
                if next.scale != first.scale
                    || next.voice != first.voice
                    || (offset != 0 && signs(node, "start").next().is_some())
                {
                    return None;
                }
                if child(node, "chord").is_some() {
                    if last_ideal != Some(next.ideal) {
                        return None;
                    }
                } else {
                    ideal_end = ideal_end.checked_add(next.ideal).ok()?;
                    last_ideal = Some(next.ideal);
                }
                if next.ideal != next.duration {
                    edits.push((next.node.range().start, next.ideal));
                    corrected = true;
                }
                if let Some(stop) = signs(node, "stop").next() {
                    let extent = ideal_end.checked_sub(start).ok()?;
                    if stop.attribute("number").unwrap_or("1") != number
                        || extent != first.normal_span
                    {
                        return None;
                    }
                    closed = true;
                }
            }
            "backup" | "forward" => {
                let target = rows.get(index + offset + 1).map_or(final_cut, |row| row.1);
                let before = position.checked_sub(ideal_end).ok()?;
                let after = target.checked_sub(ideal_end).ok()?;
                let magnitude = |n: Rational| {
                    if n < Rational::ZERO {
                        Rational::ZERO.checked_sub(n).ok()
                    } else {
                        Some(n)
                    }
                };
                let tick = Rational::new(1, divisions).ok()?;
                let crosses = before > Rational::ZERO && after < Rational::ZERO
                    || before < Rational::ZERO && after > Rational::ZERO;
                if magnitude(after)? >= magnitude(before)? || crosses && magnitude(after)? >= tick {
                    // A hidden cue run can overrun its independent printed
                    // voice before a writer corrects the cursor. Require an
                    // earlier visible duration proving the group's exact end.
                    let written_end = start.checked_add(first.normal_span).ok()?;
                    let external_end = rows[..index].iter().any(|&(other, onset, resolution)| {
                        other.has_tag_name("note")
                            && !xml::hidden(other)
                            && child(other, "cue").is_none()
                            && child(other, "grace").is_none()
                            && child(other, "chord").is_none()
                            && value(other, "voice") != first.voice
                            && onset >= start
                            && raw_duration(other, resolution)
                                .and_then(|duration| onset.checked_add(duration).ok())
                                == Some(written_end)
                    });
                    if !hidden_run || !external_end {
                        return None;
                    }
                    contradictory_move = true;
                }
                edits.push((node.range().start, Rational::ZERO));
            }
            "attributes"
                if elements(node).all(|row| row.has_tag_name("clef")) && !contradictory_move =>
            {
                hidden_run = false;
            }
            "note" | "attributes" | "barline" => return None,
            _ if !contradictory_move => {
                hidden_run = false;
            }
            _ => return None,
        }
    }
    closed
        .then(|| {
            finish_group(
                rows,
                rows.len(),
                final_cut,
                nominal,
                ideal_end,
                corrected,
                edits,
            )
        })
        .flatten()
}

fn finish_group(
    rows: &Rows<'_, '_>,
    index: usize,
    final_cut: Rational,
    nominal: Option<Rational>,
    ideal_end: Rational,
    corrected: bool,
    mut edits: Edits,
) -> Option<(usize, Edits)> {
    if !corrected {
        return None;
    }
    let Some(&(node, position, divisions)) = rows.get(index) else {
        return (ideal_end == final_cut || nominal == Some(ideal_end)).then_some((index, edits));
    };
    if position == ideal_end {
        return Some((index, edits));
    }
    if nominal == Some(ideal_end)
        && position == final_cut
        && rows[index..]
            .iter()
            .all(|(node, _, _)| matches!(node.tag_name().name(), "direction" | "barline" | "print"))
    {
        return Some((rows.len(), edits));
    }
    let movements: Vec<_> = rows[index..]
        .iter()
        .take_while(|(node, _, _)| matches!(node.tag_name().name(), "backup" | "forward"))
        .collect();
    if !movements.is_empty() {
        let next = index + movements.len();
        let target = rows.get(next).map_or(final_cut, |row| row.1);
        if target >= Rational::ZERO && raw_duration(node, divisions).is_some() {
            let movement = if target < ideal_end {
                "backup"
            } else {
                "forward"
            };
            let delta = if target < ideal_end {
                ideal_end.checked_sub(target)
            } else {
                target.checked_sub(ideal_end)
            }
            .ok()?;
            let representative = movements
                .iter()
                .position(|(row, _, _)| row.has_tag_name(movement));
            if representative.is_some() || delta == Rational::ZERO {
                edits.extend(movements.iter().enumerate().map(|(index, (row, _, _))| {
                    (
                        row.range().start,
                        if Some(index) == representative {
                            delta
                        } else {
                            Rational::ZERO
                        },
                    )
                }));
                return Some((next, edits));
            }
        }
    }
    None
}
