use super::marks::name;
use super::*;
pub(super) fn finger(reader: &mut Reader<'_, '_>, n: Xml<'_, '_>, h: &mut Head) {
    if tablature::is_number(n) {
        return;
    }
    let Some(raw) = value(n, "text") else { return };
    if raw.lines().filter(|l| !l.trim().is_empty()).count() > 1 {
        reader.warn(
            n,
            SOURCE_REPAIRED,
            "Kept the finger numbers in order without their line breaks",
        );
    }
    let Some(entries) = crate::common::fingers::entries(raw) else {
        reader.warn(
            n,
            SOURCE_REPAIRED,
            format!("Left out the fingering {raw:?}. Use only the digits 0 to 5"),
        );
        return;
    };
    for (token, bracketed) in entries {
        let place = lines::side(value(n, "placement"));
        let before = h
            .fingering
            .as_deref()
            .map_or(0, |t| t.split_whitespace().count());
        let face = reader.face(n);
        let font = face.font();
        if place.is_some() || bracketed || !face.is_plain() {
            let mut row = FingeringStyle::new(name(h, &reader.out.names), before as u32 + 1);
            row.placement = place;
            row.font = font;
            row.color = face.color;
            row.enclosure = face.enclosure;
            row.bracketed = bracketed.then(|| "round".into());
            push(&mut reader.out.appearance.fingering, row);
        }
        let string = h.fingering.get_or_insert_with(String::new);
        if !string.is_empty() {
            string.push(' ');
        }
        string.push_str(token);
    }
}
