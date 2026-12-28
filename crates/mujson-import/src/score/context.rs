use super::*;
use mujson_core::codes::*;
use mujson_core::schema::{Clef, Key, Transpose};

const CONTEXT: &str = INVALID_MUSICXML_ATTRIBUTES;

pub(super) fn staff_number(node: Xml<'_, '_>, source: Option<&str>) -> Result<u16> {
    bounded_staff_number(
        node,
        source.unwrap_or("1"),
        "Give the staff number as a whole number greater than zero",
    )
}

pub(super) fn bounded_staff_number(
    node: Xml<'_, '_>,
    source: &str,
    invalid: &'static str,
) -> Result<u16> {
    let exceeded = || {
        at(
            node,
            RESOURCE_LIMIT,
            "This staff number is too large to import",
        )
    };
    match source.parse::<u16>() {
        Ok(number @ 1..=MAX_STAVES) => Ok(number),
        Ok(0) => Err(at(node, INVALID_MUSICXML_STAFF, invalid)),
        Ok(_) => Err(exceeded()),
        Err(error)
            if error.kind() == &std::num::IntErrorKind::PosOverflow
                && source
                    .strip_prefix('+')
                    .unwrap_or(source)
                    .bytes()
                    .all(|byte| byte.is_ascii_digit()) =>
        {
            Err(exceeded())
        }
        Err(_) => Err(at(node, INVALID_MUSICXML_STAFF, invalid)),
    }
}

pub(super) fn meter(node: Xml<'_, '_>) -> Result<Meter> {
    if child(node, "senza-misura").is_some() {
        return Meter::parse("senza_misura")
            .map_err(|error| at(node, INVALID_MUSICXML_METER, error));
    }
    let mut groups = Vec::new();
    let mut beats = None;
    for field in elements(node) {
        match field.tag_name().name() {
            "beats" if beats.is_none() => beats = field.text(),
            "beat-type" => {
                let left = beats.take().ok_or_else(|| {
                    at(
                        node,
                        INVALID_MUSICXML_METER,
                        "Give the number of beats in this time signature",
                    )
                })?;
                groups.push(format!("{left}/{}", field.text().unwrap_or("")));
            }
            "interchangeable" | "time-relation" => {}
            _ => {
                return Err(at(
                    field,
                    INVALID_MUSICXML_METER,
                    "The numbers in this time signature are out of order or incomplete. Pair each \
                     beat count with its beat value",
                ));
            }
        }
    }
    if beats.is_some() {
        return Err(at(
            node,
            INVALID_MUSICXML_METER,
            "Give the note value of each beat in this time signature",
        ));
    }
    Meter::parse(&groups.join("+")).map_err(|error| {
        if error == UNSUPPORTED_IRRATIONAL_METER {
            at(
                node,
                error,
                "MuJSON cannot write a beat whose denominator is not a power of two",
            )
        } else {
            at(node, INVALID_MUSICXML_METER, error)
        }
    })
}

pub(super) fn clef(
    node: Xml<'_, '_>,
    part: &str,
    position: Rational,
    names: &names::SourceNames<'_>,
) -> Result<Clef> {
    let sign = value(node, "sign");
    let line = value(node, "line");
    let name = match (sign, line) {
        (Some("G"), None | Some("2")) => ClefKind::Treble,
        (Some("G"), Some("1")) => ClefKind::FrenchViolin,
        (Some("F"), None | Some("4")) => ClefKind::Bass,
        (Some("F"), Some("3")) => ClefKind::BaritoneF,
        (Some("F"), Some("5")) => ClefKind::SubBass,
        (Some("C"), Some("1")) => ClefKind::Soprano,
        (Some("C"), Some("2")) => ClefKind::MezzoSoprano,
        (Some("C"), None | Some("3")) => ClefKind::Alto,
        (Some("C"), Some("4")) => ClefKind::Tenor,
        (Some("C"), Some("5")) => ClefKind::BaritoneC,
        // Its line has no meaning: the sign gives no pitch to any line.
        (Some("percussion"), _) => ClefKind::Percussion,
        _ => {
            return Err(at(
                node,
                UNSUPPORTED_MUSICXML_CLEF,
                "MuJSON has no such clef",
            ));
        }
    };
    Ok(Clef {
        name,
        at: if position == Rational::ZERO && node.attribute("after-barline") == Some("yes") {
            Some("0".into())
        } else {
            local(position)
        },
        staff: staff(part, staff_number(node, node.attribute("number"))?, names),
        after_graces: None,
        octave: number::<i8>(node, "clef-octave-change", CONTEXT)?.filter(|octave| *octave != 0),
    })
}

pub(super) fn key(
    node: Xml<'_, '_>,
    part: &str,
    position: Rational,
    transpose: (i16, i16),
    names: &names::SourceNames<'_>,
) -> Result<Key> {
    let mut key = Vec::new();
    if let Some(fifths) = number::<i8>(node, "fifths", INVALID_MUSICXML_KEY)? {
        let fifths =
            i32::from(fifths) + mujson_core::Transposition::fifths_shift(transpose.0, transpose.1);
        key = mujson_core::fifths_key(fifths).ok_or_else(|| {
            at(
                node,
                UNSUPPORTED_MUSICXML_KEY,
                "MuJSON cannot write this key signature after transposition. Check the key and \
                 the transposition of the part",
            )
        })?;
    } else {
        if transpose != (0, 0) {
            return Err(at(
                node,
                UNSUPPORTED_NONTRADITIONAL_KEY_TRANSPOSITION,
                "MuJSON cannot transpose a key signature written with individual accidentals. Use \
                 a key specified by its number of sharps or flats",
            ));
        }
        let steps = children(node, "key-step");
        let alters = children(node, "key-alter");
        if children(node, "key-step").count() != children(node, "key-alter").count() {
            return Err(at(
                node,
                INVALID_MUSICXML_KEY,
                "Give each note of this key signature its alteration in semitones",
            ));
        }
        for (step, alteration) in steps.zip(alters) {
            let step = step.text().unwrap_or("").trim();
            let alter = integral_alteration(alteration, INVALID_MUSICXML_KEY)?;
            key.push(spell(step, alter, alteration)?);
        }
    }
    let scope = match node.attribute("number") {
        Some(number) => staff(part, staff_number(node, Some(number))?, names),
        None => part.to_string(),
    };
    Ok(Key {
        at: local(position),
        scope: Some(scope),
        key,
    })
}

fn integral_alteration(node: Xml<'_, '_>, code: &'static str) -> Result<i8> {
    let value = xml::decimal(node, code)?;
    let integer = value.whole().ok_or_else(|| {
        at(
            node,
            UNSUPPORTED_MUSICXML_MICROTONE,
            "The alteration is a fraction of a semitone. MuJSON can write only whole semitones",
        )
    })?;
    i8::try_from(integer).map_err(|error| at(node, code, error.to_string()))
}

pub(super) fn spell(step: &str, alter: i8, node: Xml<'_, '_>) -> Result<String> {
    let accidental = mujson_core::accidental_spelling(i32::from(alter)).ok_or_else(|| {
        at(
            node,
            UNSUPPORTED_MUSICXML_PITCH,
            "MuJSON has no accidental for this alteration. Use a pitch spelling between double \
             flat and double sharp",
        )
    })?;
    if !mujson_core::interop::is_pitch_step(step) {
        return Err(at(
            node,
            INVALID_MUSICXML_PITCH,
            "Give this note a letter from A to G",
        ));
    }
    Ok(format!("{step}{accidental}"))
}

pub(super) fn transpose(
    node: Xml<'_, '_>,
    part: &str,
    at_pos: Rational,
) -> Result<(Transpose, (i16, i16))> {
    if node.attribute("number").is_some() || child(node, "double").is_some() {
        return Err(at(
            node,
            UNSUPPORTED_MUSICXML_TRANSPOSE,
            "MuJSON has one transposition for the whole part. Write it once without a staff \
             number or a <double> element",
        ));
    }
    let chromatic: i16 = number::<i8>(node, "chromatic", CONTEXT)?
        .map(i16::from)
        .ok_or_else(|| {
            at(
                node,
                INVALID_MUSICXML_TRANSPOSE,
                "Give the transposition in semitones, using zero if the part sounds as written",
            )
        })?;
    let octave = i16::from(number::<i8>(node, "octave-change", CONTEXT)?.unwrap_or(0));
    let sign = if chromatic < 0 { -1 } else { 1 };
    let diatonic = number::<i8>(node, "diatonic", CONTEXT)?
        .map(i16::from)
        .unwrap_or_else(|| {
            let steps = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
            sign * (steps[(chromatic.unsigned_abs() % 12) as usize] + chromatic.abs() / 12 * 7)
        });
    let diatonic = diatonic + 7 * octave;
    let chromatic = chromatic + 12 * octave;
    let interval = mujson_core::Transposition::interval_name(diatonic, chromatic)
        .map_err(|error| at(node, INVALID_MUSICXML_TRANSPOSE, error))?;
    Ok((
        Transpose {
            at: local(at_pos),
            part: part.into(),
            transpose: interval,
            key_signature: None,
        },
        (diatonic, chromatic),
    ))
}

pub(super) fn pitch(node: Xml<'_, '_>, transpose: (i16, i16)) -> Result<String> {
    concert_pitch(node, transpose).map(|(spelling, _)| spelling)
}

pub(super) fn concert_pitch(
    node: Xml<'_, '_>,
    transpose: (i16, i16),
) -> Result<(String, mujson_core::Pitch)> {
    let pitch = transposed_pitch(node, transpose)?;
    Ok((spelling(node, pitch)?, pitch))
}

pub(super) fn spelling(node: Xml<'_, '_>, pitch: mujson_core::Pitch) -> Result<String> {
    let alteration = i8::try_from(pitch.alteration())
        .map_err(|error| at(node, UNSUPPORTED_MUSICXML_PITCH, error.to_string()))?;
    let class = spell(pitch.letter(), alteration, node)?;
    Ok(format!("{class}{}", pitch.octave()))
}

pub(super) fn transposed_pitch(
    node: Xml<'_, '_>,
    transpose: (i16, i16),
) -> Result<mujson_core::Pitch> {
    pitch_of(node, ["step", "alter", "octave"], transpose)
}

/// The pitch in the elements for the step, the alteration and the octave, moved by the interval.
pub(super) fn pitch_of(
    node: Xml<'_, '_>,
    [step, alter, octave]: [&'static str; 3],
    transpose: (i16, i16),
) -> Result<mujson_core::Pitch> {
    let step = value(node, step).unwrap_or("");
    // MusicXML limits the octave to 0..9, but some writers go on below or above.
    let octave = number::<i8>(node, octave, INVALID_MUSICXML_PITCH)?
        .filter(|octave| (-2..=11).contains(octave))
        .ok_or_else(|| {
            at(
                node,
                INVALID_MUSICXML_PITCH,
                "Give the octave as a whole number from −2 to 11, usually 0 to 9",
            )
        })?;
    let alter = child(node, alter)
        .map(|alter| integral_alteration(alter, UNSUPPORTED_MUSICXML_PITCH))
        .transpose()?
        .unwrap_or(0);
    if !mujson_core::interop::is_pitch_step(step) {
        return Err(at(
            node,
            INVALID_MUSICXML_PITCH,
            "Give this note a letter from A to G",
        ));
    }
    let natural =
        mujson_core::Pitch::parse(&format!("{step}{octave}")).expect("checked step and octave");
    natural
        .transpose(transpose.0, transpose.1 + i16::from(alter))
        .ok_or_else(|| {
            at(
                node,
                INVALID_MUSICXML_PITCH,
                "After transposition this pitch falls outside the range MuJSON can write",
            )
        })
}

pub(super) fn merge_keys(parts: &[Part], out: &mut Output) {
    for (bar, row) in out.measures.iter_mut().enumerate() {
        let Some(keys) = row
            .context
            .as_mut()
            .and_then(|context| context.key.as_mut())
        else {
            continue;
        };
        let old_len = keys.len();
        let mut kept: Vec<_> = (0..old_len).collect();
        for part in parts {
            let staves: BTreeSet<_> = part
                .staves
                .iter()
                .filter(|staff| staff.tablature.is_none())
                .filter_map(|staff| staff.id.as_deref())
                .collect();
            widen_keys(keys, &mut kept, &staves, part.id.as_deref());
        }
        let parts: BTreeSet<_> = parts.iter().filter_map(|part| part.id.as_deref()).collect();
        widen_keys(keys, &mut kept, &parts, None);
        if kept.len() != old_len {
            out.origins
                .retain_rows(&format!("/music/measures/{bar}/context/key"), old_len, kept);
        }
    }
}

fn widen_keys(
    keys: &mut Vec<Key>,
    kept: &mut Vec<usize>,
    scopes: &BTreeSet<&str>,
    wider: Option<&str>,
) {
    if scopes.is_empty() {
        return;
    }
    let mut i = 0;
    while i < keys.len() {
        if !keys[i]
            .scope
            .as_deref()
            .is_some_and(|scope| scopes.contains(scope))
        {
            i += 1;
            continue;
        }
        let at = &keys[i].at;
        let matching: Vec<_> = keys
            .iter()
            .enumerate()
            .filter(|(_, key)| {
                &key.at == at
                    && key
                        .scope
                        .as_deref()
                        .is_some_and(|scope| scopes.contains(scope))
            })
            .collect();
        if matching.len() == scopes.len()
            && matching
                .iter()
                .map(|(_, key)| key.scope.as_deref().unwrap())
                .collect::<BTreeSet<_>>()
                == *scopes
            && matching.iter().all(|(_, key)| key.key == keys[i].key)
            && !keys
                .iter()
                .any(|key| &key.at == at && key.scope.as_deref() == wider)
        {
            let matching: Vec<_> = matching.into_iter().map(|(index, _)| index).collect();
            let mut matching = matching.into_iter();
            let first = matching.next().expect("at least one matching scope");
            for index in matching.rev() {
                keys.remove(index);
                kept.remove(index);
            }
            keys[first].scope = wider.map(str::to_owned);
        }
        i += 1;
    }
}

pub(super) fn part_groups(list: Xml<'_, '_>, parts: &[Part], out: &mut Output) {
    let mut open = BTreeMap::new();
    let mut closed = Vec::new();
    let mut index = 0;
    for row in elements(list) {
        if row.has_tag_name("score-part") {
            index += 1;
        } else if row.has_tag_name("part-group") {
            let number = row.attribute("number").unwrap_or("1");
            let prior = match row.attribute("type") {
                Some("start") => open.insert(number, (index, row)),
                Some("stop") => open.remove(number),
                _ => None,
            };
            if let Some((from, node)) = prior {
                closed.push((from, index, node));
            }
        }
    }
    closed.extend(open.into_values().map(|(from, node)| (from, index, node)));
    closed.sort_by_key(|(_, _, node)| node.range().start);
    let loss = |node, message| xml::notice(node, MUSICXML_PART_GROUP_LOSS, message);
    let mut kept = Vec::new();
    for (from, to, node) in closed {
        for name in elements(node).filter(|row| {
            matches!(
                row.tag_name().name(),
                "group-name"
                    | "group-abbreviation"
                    | "group-name-display"
                    | "group-abbreviation-display"
            )
        }) {
            out.notices.push(xml::notice(
                name,
                MUSICXML_PART_GROUP_NAME_LOSS,
                "Left out the name or abbreviation of the group of parts",
            ));
        }
        let symbol = value(node, "group-symbol").unwrap_or("none");
        let barline = value(node, "group-barline").unwrap_or("no");
        if to - from < 2 {
            if symbol != "none" || barline != "no" {
                out.notices.push(loss(
                    node,
                    "Left out the group around this single part. This leaves its own staff \
                     grouping intact",
                ));
            }
            continue;
        }
        if kept.iter().any(|&(first, end)| {
            (first, end) == (from, to)
                || first < from && from < end && end < to
                || from < first && first < to && to < end
        }) {
            out.notices.push(loss(
                node,
                "Left out this group of parts because it crosses or repeats an earlier group",
            ));
            continue;
        }
        if barline == "Mensurstrich" {
            out.notices.push(loss(
                child(node, "group-barline").unwrap_or(node),
                "Left out the barlines drawn only between staves",
            ));
        }
        let symbol = match symbol {
            "brace" | "bracket" | "square" => symbol,
            "line" => {
                out.notices.push(loss(
                    child(node, "group-symbol").unwrap_or(node),
                    "Used a square bracket instead of a line to group these parts",
                ));
                "square"
            }
            _ => {
                if barline == "yes" {
                    out.notices.push(loss(
                        node,
                        "Left out a group with no printed bracket or brace",
                    ));
                }
                continue;
            }
        };
        kept.push((from, to));
        out.origins.push(
            &mut out.appearance.part_group,
            "/appearance/part_group",
            PartGroup {
                parts: parts[from..to]
                    .iter()
                    .filter_map(|part| part.id.clone())
                    .collect(),
                symbol: symbol.into(),
                join_barlines: (barline == "yes").then_some(true),
            },
            |_| None,
            node,
        );
    }
}

pub(super) fn merge_part_copies(parts: &[Part], out: &mut Output) {
    for (bar, (measure, &length)) in out.measures.iter_mut().zip(&out.lengths).enumerate() {
        if let Some(rows) = &mut measure.barlines {
            let old_len = rows.len();
            let mut unique = Vec::<Barline>::with_capacity(old_len);
            let mut kept = Vec::with_capacity(old_len);
            for (index, mut row) in std::mem::take(rows).into_iter().enumerate() {
                if row.at.as_deref().and_then(|at| at.parse().ok()) == Some(length) {
                    row.at = None;
                }
                if !unique.contains(&row) {
                    unique.push(row);
                    kept.push(index);
                }
            }
            if kept.len() != old_len {
                out.origins
                    .retain_rows(&format!("/music/measures/{bar}/barlines"), old_len, kept);
            }
            *rows = unique;
        }
    }
    // When any Part has independent barlines, its entire written barline
    // table stays scoped. A uniform table can be shared across the score.
    let barline_names: BTreeSet<_> = out
        .measures
        .iter()
        .flat_map(|measure| measure.barlines.iter().flatten())
        .filter_map(|row| row.id.as_deref())
        .collect();
    let mut marks = BTreeMap::<_, Vec<_>>::new();
    for row in out
        .appearance
        .mark
        .iter()
        .flatten()
        .filter(|row| barline_names.contains(row.of.as_str()))
    {
        let mut style = row.clone();
        style.of.clear();
        marks.entry(row.of.as_str()).or_default().push(style);
    }
    let shared_barlines = out.measures.iter().all(|measure| {
        let rows = measure.barlines.as_deref().unwrap_or(&[]);
        common_copies(
            parts,
            rows,
            |row| row.scope.as_deref(),
            |first, second| {
                // A fermata written on a Part's barline applies to that
                // Part, even when the other Parts write matching fermatas.
                first.marks.is_none()
                    && same_barline(first, second)
                    && first.id.as_deref().and_then(|id| marks.get(id))
                        == second.id.as_deref().and_then(|id| marks.get(id))
            },
        )
        .iter()
        .map(Vec::len)
        .sum::<usize>()
            == rows.len()
    });
    if shared_barlines || parts.len() == 1 {
        for (bar, measure) in out.measures.iter_mut().enumerate() {
            let Some(rows) = &mut measure.barlines else {
                continue;
            };
            let groups = common_copies(
                parts,
                rows,
                |row| row.scope.as_deref(),
                |first, second| {
                    first.id.is_none() && second.id.is_none() && same_barline(first, second)
                },
            );
            let old_len = rows.len();
            let removed = fold_groups(rows, groups, |row| row.scope = None);
            if !removed.is_empty() {
                out.origins.retain_rows(
                    &format!("/music/measures/{bar}/barlines"),
                    old_len,
                    (0..old_len).filter(|index| !removed.contains(index)),
                );
            }
        }
    }
    if let Some(rows) = &mut out.appearance.time_form {
        // The row of a part with a time signature of its own there is about that one.
        let mut own = BTreeSet::new();
        for measure in &out.measures {
            let context = measure.context.iter();
            let times = context.flat_map(|context| context.time.iter().flatten());
            own.extend(times.map(|time| (measure.id.as_deref(), &*time.scope)));
        }
        let groups = common_copies(
            parts,
            rows,
            |row| row.scope.as_deref(),
            |first, second| {
                first.of == second.of
                    && [first, second].iter().all(|row| {
                        let scope = row.scope.as_deref().unwrap_or_default();
                        !own.contains(&(Some(&*row.of), scope))
                    })
                    && first.form == second.form
                    && first.alignment == second.alignment
                    && first.language == second.language
                    && first.color == second.color
                    && first.size == second.size
                    && first.font == second.font
            },
        );
        let old_len = rows.len();
        let removed = fold_groups(rows, groups, |row| row.scope = None);
        if !removed.is_empty() {
            out.origins.retain_rows(
                "/appearance/time_form",
                old_len,
                (0..old_len).filter(|index| !removed.contains(index)),
            );
        }
    }
}

fn same_barline(first: &Barline, second: &Barline) -> bool {
    first.at == second.at && first.style == second.style && first.marks == second.marks
}

fn common_copies<T>(
    parts: &[Part],
    rows: &[T],
    scope: impl Fn(&T) -> Option<&str>,
    same: impl Fn(&T, &T) -> bool,
) -> Vec<Vec<usize>> {
    let part_names: BTreeSet<_> = parts.iter().filter_map(|part| part.id.as_deref()).collect();
    let mut groups = Vec::new();
    let mut matched = BTreeSet::new();
    for (first, row) in rows.iter().enumerate() {
        if matched.contains(&first) || scope(row).is_none_or(|name| !part_names.contains(name)) {
            continue;
        }
        let indexes: Vec<_> = rows
            .iter()
            .enumerate()
            .skip(first)
            .filter_map(|(index, candidate)| {
                scope(candidate)
                    .filter(|name| part_names.contains(name))
                    .filter(|_| same(row, candidate))
                    .map(|_| index)
            })
            .collect();
        let scopes = indexes
            .iter()
            .filter_map(|&index| scope(&rows[index]))
            .collect::<BTreeSet<_>>();
        if indexes.len() == parts.len() && scopes == part_names {
            matched.extend(indexes.iter().copied());
            groups.push(indexes);
        }
    }
    groups
}

fn fold_groups<T>(
    rows: &mut Vec<T>,
    groups: Vec<Vec<usize>>,
    to_score: impl Fn(&mut T),
) -> BTreeSet<usize> {
    let mut removed = BTreeSet::new();
    for group in groups {
        to_score(&mut rows[group[0]]);
        removed.extend(group.into_iter().skip(1));
    }
    let mut index = 0;
    rows.retain(|_| {
        let keep = !removed.contains(&index);
        index += 1;
        keep
    });
    removed
}
