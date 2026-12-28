use super::*;
use crate::{time_signatures, GraceAttachment, ItemKind, RecordKind};

pub(super) fn note_staff(input: &Inputs<'_>) -> Values {
    let mut result = Vec::new();
    for (voice, item, head) in input.heads().filter(|(_, item, _)| item.grace.is_none()) {
        // The prediction for the staff field removes the local choice.
        emit(
            &mut result,
            input.address(&head.pointer),
            input.staff(voice.staff),
        );
        debug_assert!(item.representative.is_some());
    }
    result
}

pub(super) fn grace_staff(input: &Inputs<'_>) -> Values {
    let mut result = Vec::new();
    for (voice, item, head) in input.heads() {
        let Some(GraceAttachment::Before(host) | GraceAttachment::After(host)) = item.grace else {
            continue;
        };
        let host = &voice.items[host];
        let staff = host
            .representative
            .and_then(|i| host.heads[i].position.staff);
        emit(
            &mut result,
            input.address(&head.pointer),
            staff.and_then(|rank| input.staff(rank)),
        );
    }
    result
}

fn measures(
    input: &Inputs<'_>,
    value: impl Fn(usize, &crate::MeasureIndex) -> Option<Value>,
) -> Values {
    input
        .index()
        .measures()
        .iter()
        .enumerate()
        .filter_map(|(i, measure)| Some(prediction(input.measure(i), json!(value(i, measure)?))))
        .collect()
}

pub(super) fn measure_meter(input: &Inputs<'_>) -> Values {
    measures(input, |_, m| Some(json!(m.meter.to_string())))
}

/// The time signature of a staff in a measure.
fn signature(input: &Inputs<'_>, measure: usize, staff: &str) -> DerivationAddress {
    let subpart = DerivationSubpart::Signature {
        staff: staff.into(),
        offset: "0".into(),
        after_barline: false,
    };
    input.address_as(&format!("/music/measures/{measure}"), Some(subpart))
}

/// One value for each staff with a name in each measure.
pub(super) fn meter_in_force(input: &Inputs<'_>) -> Values {
    let mut staves = Vec::new();
    for part in &input.document.music.parts {
        let ossias = part.ossia.iter().flatten().flat_map(|row| &row.staves);
        staves.extend(part.staves.iter().filter_map(|staff| staff.id.as_deref()));
        staves.extend(ossias.filter_map(|staff| staff.id.as_deref()));
    }
    let mut result = Vec::new();
    for (i, measure) in input.index().measures().iter().enumerate() {
        for &staff in &staves {
            let meter = measure.meter_on(input.index().rank(staff));
            result.push(prediction(
                signature(input, i, staff),
                json!(meter.to_string()),
            ));
        }
    }
    result
}

pub(super) fn time_form(input: &Inputs<'_>) -> Values {
    measures(input, |i, m| {
        let row = &input.document.music.measures[i];
        let rows = row.context.as_ref().and_then(|row| row.time.as_ref());
        (row.time.is_some() || rows.is_some()).then(|| {
            json!(if m.meter.nominal_length().is_some() {
                "fraction"
            } else {
                "none"
            })
        })
    })
}

pub(super) fn measure_count(input: &Inputs<'_>) -> Values {
    measures(input, |i, _| {
        let right =
            input.document.music.measures[i].align == Some(crate::schema::MeasureAlignment::Right);
        Some(json!(crate::index::default_count(right)))
    })
}

pub(super) fn measure_duration(input: &Inputs<'_>) -> Values {
    measures(input, |_, m| {
        Some(json!(fraction(m.meter.nominal_length()?)))
    })
}

pub(super) fn measure_number(input: &Inputs<'_>) -> Values {
    measures(input, |_, m| Some(json!(m.number)))
}

/// The label printed for a measure without one of its own.
pub(crate) fn label(document: &crate::Document, index: &Index, i: usize) -> String {
    let row = &document.music.measures[i];
    let right = row.align == Some(MeasureAlignment::Right);
    let counted = row.numbered;
    if counted.unwrap_or_else(|| crate::index::default_count(right)) {
        index.measures()[i].number.to_string()
    } else {
        String::new()
    }
}

pub(super) fn measure_label(input: &Inputs<'_>) -> Values {
    measures(input, |i, _| {
        Some(json!(label(input.document, input.index(), i)))
    })
}

/// One value for each staff with a name in each measure that prints a time signature there.
pub(super) fn beat_grouping(input: &Inputs<'_>) -> Values {
    let measures = input.document.music.measures.iter();
    let mut result = Vec::new();
    for (i, (measure, bar)) in measures.zip(input.index().measures()).enumerate() {
        for staff in (input.document.music.parts.iter()).flat_map(|part| &part.staves) {
            let Some(staff) = staff.id.as_deref() else {
                continue;
            };
            let scopes = time_signatures::wider(input.document, input.index(), Some(staff));
            let rank = input.index().rank(staff);
            let meter = bar.meter_on(rank);
            if input.tablatures().shows_another(rank)
                || time_signatures::written(measure, scopes).is_none()
                || meter.nominal_length().is_none()
            {
                continue;
            }
            let groups = crate::index::default_groups(meter).to_string();
            result.push(prediction(signature(input, i, staff), json!(groups)));
        }
    }
    result
}

fn item_values(input: &Inputs<'_>, value: impl Fn(&ItemIndex) -> Rational) -> Values {
    let mut result = Vec::new();
    for (_, voice) in input.voices() {
        for item in voice
            .items
            .iter()
            .filter(|item| item.grace.is_none() && item.kind != ItemKind::Tuplet)
        {
            emit(
                &mut result,
                input.address(&item.pointer),
                fraction(value(item)),
            );
        }
    }
    result
}

pub(super) fn duration(input: &Inputs<'_>) -> Values {
    item_values(input, |item| item.duration)
}

pub(super) fn position(input: &Inputs<'_>) -> Values {
    item_values(input, |item| item.onset)
}

fn lyric_syllable(line: &LyricLine, path: &str, name: &str) -> String {
    line.syllables()
        .find(|(_, _, row)| row.note_id == name)
        .map_or_else(
            || path.to_owned(),
            |(word, syllable, _)| format!("{path}/words/{word}/{syllable}"),
        )
}

pub(super) fn lyric_extender_end(input: &Inputs<'_>) -> Values {
    let extents = input.lyric_extents;
    let lines: BTreeMap<_, _> = input
        .document
        .lyric_records()
        .map(|(part, i, row)| {
            (
                crate::input::child(&crate::input::child("/lyrics", part), i),
                row,
            )
        })
        .collect();
    let mut result = Vec::new();
    for (line, extents) in extents {
        for (name, extent) in extents {
            let Some(start) = input.index().written_position(name) else {
                continue;
            };
            let Some(voice) = input.index().measures()[extent.measure]
                .voices
                .iter()
                .find(|voice| Some(input.index().rank(&voice.name)) == start.voice)
            else {
                continue;
            };
            let item = &voice.items[extent.item];
            if let Some(head) = item.representative.and_then(|i| item.heads.get(i)) {
                emit(
                    &mut result,
                    input.address(&lyric_syllable(lines[line], line, name)),
                    json!([
                        input.address(&head.pointer),
                        {"measure_id": input.measure(extent.measure), "offset": item.end}
                    ]),
                );
            }
        }
    }
    result
}

fn page(input: &Inputs<'_>, value: impl Fn(PageRole) -> &'static str) -> Values {
    input
        .document
        .page_texts
        .iter()
        .flatten()
        .enumerate()
        .map(|(i, row)| {
            let path = format!("/page_texts/{i}");
            prediction(input.address(&path), json!(value(row.role)))
        })
        .collect()
}

/// The page area a page text of this `role` is printed in by default
/// (the `page_text_area` rule); unknown roles use the area of `other`.
pub fn default_page_text_area(role: &str) -> &'static str {
    page_text_area_for_role(role.parse().unwrap_or(PageRole::Other))
}

fn page_text_area_for_role(role: PageRole) -> &'static str {
    match role {
        PageRole::Rights => "foot",
        _ => "head",
    }
}

pub(super) fn page_text_area(input: &Inputs<'_>) -> Values {
    page(input, page_text_area_for_role)
}

pub(super) fn page_text_alignment(input: &Inputs<'_>) -> Values {
    page(input, |role| match role {
        PageRole::Composer => "right",
        PageRole::Lyricist | PageRole::Arranger => "left",
        _ => "center",
    })
}

pub(crate) fn filled(kind: WrittenValue) -> bool {
    !matches!(
        kind,
        WrittenValue::Half
            | WrittenValue::Whole
            | WrittenValue::Breve
            | WrittenValue::Long
            | WrittenValue::Maxima
    )
}

pub(super) fn notehead_filled(input: &Inputs<'_>) -> Values {
    input
        .heads()
        .filter(|(_, _, head)| head.kind != RecordKind::Rest)
        .filter_map(|(_, item, head)| {
            Some(prediction(
                input.address(&head.pointer),
                json!(filled(input.rhythm(item).written_type()?)),
            ))
        })
        .collect()
}

pub(super) fn fret(input: &Inputs<'_>) -> Values {
    input
        .heads()
        .filter_map(|(_, _, head)| {
            let tablature = input.tablatures().own_or_beside(head.position.staff?)?;
            let fret = tablature.fret(head)?;
            Some(prediction(input.address(&head.pointer), json!(fret)))
        })
        .collect()
}

/// Whether the string number of a head is printed without a written choice; none on a tablature
/// and without a string.
pub(crate) fn prints_string(input: &Inputs<'_>, head: &crate::HeadIndex) -> Option<bool> {
    let staff = head.position.staff?;
    let on_tablature = input.tablatures().own(staff).is_some();
    head.string.filter(|_| !on_tablature)?;
    Some(input.tablatures().beside(staff).is_none())
}

pub(super) fn string_print(input: &Inputs<'_>) -> Values {
    input
        .heads()
        .filter_map(|(_, _, head)| {
            let printed = prints_string(input, head)?;
            Some(prediction(input.address(&head.pointer), json!(printed)))
        })
        .collect()
}

/// The shape of a head that names this in `note`, without a written one.
pub(crate) fn notehead(input: &Inputs<'_>, note: &str) -> NoteheadShape {
    let instrument = input.index().instruments.get(note);
    instrument.map_or(NoteheadShape::Normal, |row| row.notehead)
}

pub(super) fn notehead_shape(input: &Inputs<'_>) -> Values {
    input
        .heads()
        .filter(|(_, _, head)| head.kind != RecordKind::Rest)
        .map(|(_, item, head)| {
            let shape = notehead(input, input.head(item, head).note);
            prediction(input.address(&head.pointer), json!(shape.as_str()))
        })
        .collect()
}

pub(super) fn unpitched_staff_position(input: &Inputs<'_>) -> Values {
    input
        .heads()
        .filter_map(|(_, item, head)| {
            let instrument = input.index().instruments.get(input.head(item, head).note)?;
            Some(prediction(
                input.address(&head.pointer),
                json!(instrument.position),
            ))
        })
        .collect()
}
