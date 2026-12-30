//! SMuFL signs in otherwise generic XML notation elements.
use super::*;

pub(super) struct Point<'a, 'i> {
    pub node: Xml<'a, 'i>,
    pub mark: Mark,
    pub kind: MarkKind,
    pub side: Option<Placement>,
    pub glyph: &'a str,
    pub whole_item: bool,
}

pub(super) fn generic(node: Xml<'_, '_>) -> bool {
    match node.tag_name().name() {
        "other-notation" => node.attribute("type") == Some("single"),
        "other-articulation" | "other-ornament" | "other-technical" => {
            node.has_attribute("smufl") && matches!(node.attribute("type"), None | Some("single"))
        }
        _ => false,
    }
}

pub(super) fn pedal(node: Xml<'_, '_>) -> bool {
    node.attribute("smufl")
        .is_some_and(|name| name.starts_with("keyboardPedal"))
}

pub(super) fn read<'a, 'i>(
    node: Xml<'a, 'i>,
    note: Xml<'_, '_>,
    out: &mut Vec<Diagnostic>,
) -> Result<Option<Point<'a, 'i>>> {
    let glyph = node.attribute("smufl").unwrap_or("");
    if pedal(node) {
        return Ok(None);
    }
    if node.has_tag_name("other-notation")
        && child(note, "grace").is_some()
        && child(note, "beam").is_some()
        && glyph.strip_prefix("textTuplet").is_some_and(|number| {
            let digit = number.strip_suffix("LongStem").unwrap_or(number);
            digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit()
        })
    {
        out.push(xml::notice(
            node,
            MUSICXML_GRACE_TUPLET_NUMBER_LOSS,
            "Left out the tuplet number drawn on the beam of the grace notes",
        ));
        return Ok(None);
    }
    let unsupported = || {
        at(
            node,
            UNSUPPORTED_MUSICXML_SMUFL_GLYPH,
            format!("MuJSON cannot print the symbol {glyph:?} in this position"),
        )
    };
    let (base, side) = if let Some(base) = glyph.strip_suffix("Above") {
        (base, Some(Placement::Above))
    } else if let Some(base) = glyph.strip_suffix("Below") {
        (base, Some(Placement::Below))
    } else {
        (glyph, None)
    };
    let raw = node.attribute("placement");
    let explicit = raw.and_then(|value| value.parse::<Placement>().ok());
    if xml::hidden(node)
        || raw.is_some() && explicit.is_none()
        || explicit
            .zip(side)
            .is_some_and(|(explicit, side)| explicit != side)
        || elements(node).next().is_some()
        || node.text().is_some_and(|text| !text.trim().is_empty())
    {
        return Err(unsupported());
    }
    let (kind, family) = match base {
        "articAccent" => (MarkKind::Accent, "other-articulation"),
        "articStaccato" => (MarkKind::Staccato, "other-articulation"),
        "articTenuto" => (MarkKind::Tenuto, "other-articulation"),
        "articStaccatissimo" | "articStaccatissimoWedge" | "articStaccatissimoStroke"
            if side.is_some() =>
        {
            let sign = mujson_core::interop::mark_from_glyph(glyph).ok_or_else(unsupported)?;
            (sign.mark.kind(), "other-articulation")
        }
        "articStaccatissimoWedge" => (MarkKind::Staccatissimo, "other-articulation"),
        "articTenutoStaccato" => (MarkKind::DetachedLegato, "other-articulation"),
        "articMarcato" if side == Some(Placement::Below) => {
            (MarkKind::StrongAccentDown, "other-articulation")
        }
        "articMarcato" => (MarkKind::StrongAccent, "other-articulation"),
        "articStress" => (MarkKind::Stress, "other-articulation"),
        "articUnstress" => (MarkKind::Unstress, "other-articulation"),
        "articSoftAccent" => (MarkKind::SoftAccent, "other-articulation"),
        "stringsUpBow" => (MarkKind::UpBow, "other-technical"),
        "stringsDownBow" => (MarkKind::DownBow, "other-technical"),
        "stringsThumbPosition" => (MarkKind::ThumbPosition, "other-technical"),
        "stringsHarmonic" => (MarkKind::Harmonic, "other-technical"),
        "pluckedSnapPizzicato" => (MarkKind::SnapPizzicato, "other-technical"),
        "ornamentTrill" => (MarkKind::Trill, "other-ornament"),
        "ornamentMordent" => (MarkKind::Mordent, "other-ornament"),
        "ornamentShortTrill" => (MarkKind::InvertedMordent, "other-ornament"),
        "ornamentTurn" => (MarkKind::Turn, "other-ornament"),
        "ornamentTurnInverted" => (MarkKind::InvertedTurn, "other-ornament"),
        "ornamentTurnUp" => (MarkKind::VerticalTurn, "other-ornament"),
        "ornamentTurnUpS" => (MarkKind::InvertedVerticalTurn, "other-ornament"),
        "ornamentSchleifer" => (MarkKind::Schleifer, "other-ornament"),
        "ornamentHaydn" => (MarkKind::Haydn, "other-ornament"),
        "fermata" | "fermataShort" | "fermataVeryShort" | "fermataLong" | "fermataVeryLong"
            if side.is_some() =>
        {
            (MarkKind::Fermata, "other-notation")
        }
        _ => return Err(unsupported()),
    };
    if !node.has_tag_name("other-notation") && !node.has_tag_name(family) {
        return Err(unsupported());
    }
    let mark = match base {
        "fermataShort" | "fermataVeryShort" | "fermataLong" | "fermataVeryLong" => {
            let shape = match base {
                "fermataShort" => FermataShape::Short,
                "fermataVeryShort" => FermataShape::VeryShort,
                "fermataLong" => FermataShape::Long,
                _ => FermataShape::VeryLong,
            };
            Mark::Detail(Box::new(MarkDetail::Fermata(Fermata {
                shape: Some(shape),
            })))
        }
        _ => Mark::Bare(kind),
    };
    Ok(Some(Point {
        node,
        mark,
        kind,
        side: explicit.or(side),
        glyph,
        whole_item: family == "other-articulation" || kind == MarkKind::Fermata,
    }))
}
