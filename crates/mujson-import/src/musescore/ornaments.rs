//! An auxiliary accidental changes the ornament, not the pitch of its host.
use super::*;
// Names used by the ornament palette for auxiliary-note patterns
// which MusicXML represents by approach, departure and long.
pub(super) fn kind(n: Xml<'_, '_>, raw: &str) -> Result<MarkKind> {
    match raw {
        "ornamentPrallUp"
        | "ornamentPrallDown"
        | "ornamentUpPrall"
        | "ornamentLinePrall"
        | "ornamentPrecompMordentUpperPrefix"
        | "ornamentTremblement" => Ok(MarkKind::InvertedMordent),
        "ornamentUpMordent" | "ornamentDownMordent" | "ornamentPrallMordent" => {
            Ok(MarkKind::Mordent)
        }
        "ornamentPrecompSlide" => Ok(MarkKind::Schleifer),
        "ornamentTurnSlash" => Ok(MarkKind::Turn),
        _ => mujson_core::interop::mark_from_glyph(raw)
            .map(|g| g.mark.kind())
            .ok_or_else(|| at(n, UNSUP, format!("Check this ornament ({raw})"))),
    }
}

pub(super) fn ornament(n: Xml<'_, '_>, kind: MarkKind) -> Result<Mark> {
    let mut upper = None;
    let mut lower = None;
    for a in children(n, "Accidental").filter(|a| !hidden(*a)) {
        let symbol = match value(a, "subtype") {
            Some("accidentalSharp") => "sharp",
            Some("accidentalFlat") => "flat",
            Some("accidentalNatural") => "natural",
            Some("accidentalDoubleFlat") => "flat_flat",
            Some("accidentalDoubleSharp") => "double_sharp",
            _ => return Err(at(a, UNSUP, "Check this auxiliary accidental")),
        };
        let slot = if value(a, "placement") != Some("above") {
            &mut lower
        } else {
            &mut upper
        };
        if slot.replace(symbol.to_owned()).is_some() {
            return Err(at(
                a,
                UNSUP,
                "Only one accidental can be printed for this auxiliary note",
            ));
        }
    }
    let raw = value(n, "subtype").unwrap_or("");
    let (long, approach, departure) = match raw {
        "ornamentUpPrall" | "ornamentUpMordent" => (true, Some(Placement::Below), None),
        "ornamentDownMordent" | "ornamentLinePrall" | "ornamentPrecompMordentUpperPrefix" => {
            (true, Some(Placement::Above), None)
        }
        "ornamentPrallUp" => (true, None, Some(Placement::Above)),
        "ornamentPrallDown" => (true, None, Some(Placement::Below)),
        "ornamentPrallMordent" | "ornamentTremblement" => (true, None, None),
        _ => (false, None, None),
    };
    let slash = raw == "ornamentTurnSlash";
    if upper.is_none() && lower.is_none() && !long && !slash {
        return Ok(Mark::Bare(kind));
    }
    let terms = match kind {
        MarkKind::Trill => MarkDetail::Trill(Trill {
            lower_accidental: lower,
            accidental: upper,
            ..Trill::default()
        }),
        MarkKind::Turn | MarkKind::InvertedTurn => {
            let args = Turn {
                slash: slash.then_some(true),
                accidental: upper,
                lower_accidental: lower,
                ..Turn::default()
            };
            if kind == MarkKind::Turn {
                MarkDetail::Turn(args)
            } else {
                MarkDetail::InvertedTurn(args)
            }
        }
        MarkKind::Mordent | MarkKind::InvertedMordent => {
            let args = Mordent {
                accidental: upper,
                lower_accidental: lower,
                long: long.then_some(true),
                approach,
                departure,
                ..Mordent::default()
            };
            if kind == MarkKind::Mordent {
                MarkDetail::Mordent(args)
            } else {
                MarkDetail::InvertedMordent(args)
            }
        }
        _ => {
            return Err(at(
                n,
                UNSUP,
                "This ornament cannot carry an auxiliary accidental",
            ))
        }
    };
    Ok(Mark::Detail(Box::new(terms)))
}
