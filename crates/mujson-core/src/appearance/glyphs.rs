use super::*;
use crate::derivations::{basic, notation, pitch};
use crate::printed_text::{PrintRun, PrintedText};
use crate::schema::{self, AppearanceRow::*, Mark, MarkDetail, TimeForm};
use crate::semantic::Head;

const ACCIDENTALS: [&str; 5] = [
    "accidentalDoubleFlat",
    "accidentalFlat",
    "accidentalNatural",
    "accidentalSharp",
    "accidentalDoubleSharp",
];

// Keys are the default glyphs. The default itself is always accepted.
// Bravura 1.482 supplies evidence for many of these spellings. Some
// same-symbol forms are separate SMuFL entries, and size variants are omitted.
const ALTERNATES: &[(&str, &[&str])] = &[
    ("accidentalDoubleFlat", &["accidentalDoubleFlatJoinedStems"]),
    ("accidentalDoubleSharp", &["accidentalSharpSharp"]),
    ("articAccentAbove", &["articAccentAboveRossini"]),
    ("articAccentBelow", &["articAccentBelowRossini"]),
    ("articStaccatissimoWedgeAbove", &["articStaccatissimoAbove"]),
    ("articStaccatissimoWedgeBelow", &["articStaccatissimoBelow"]),
    (
        "breathMarkComma",
        &["breathMarkTick", "breathMarkUpbow", "breathMarkSalzedo"],
    ),
    (
        "caesura",
        &[
            "caesuraCurved",
            "caesuraShort",
            "caesuraSingleStroke",
            "caesuraThick",
        ],
    ),
    ("cClef", &["cClefFrench", "cClefFrench20C", "cClefSquare"]),
    ("coda", &["codaJapanese", "codaSquare"]),
    ("fClef", &["fClefFrench", "fClef19thCentury"]),
    ("fermataShortAbove", &["fermataShortHenzeAbove"]),
    ("fermataShortBelow", &["fermataShortHenzeBelow"]),
    ("fermataLongAbove", &["fermataLongHenzeAbove"]),
    ("fermataLongBelow", &["fermataLongHenzeBelow"]),
    ("gClef8vb", &["gClef8vbFrench", "gClef8vbOld"]),
    (
        "noteheadDoubleWhole",
        &["noteheadDoubleWholeAlt", "noteheadDoubleWholeSquare"],
    ),
    ("noteheadDiamondBlack", &["noteheadDiamondBlackOld"]),
    ("noteheadDiamondHalf", &["noteheadDiamondHalfOld"]),
    ("noteheadDiamondWhole", &["noteheadDiamondWholeOld"]),
    (
        "noteheadDiamondDoubleWhole",
        &["noteheadDiamondDoubleWholeOld"],
    ),
    (
        "pluckedSnapPizzicatoAbove",
        &["pluckedSnapPizzicatoAboveGerman"],
    ),
    (
        "pluckedSnapPizzicatoBelow",
        &["pluckedSnapPizzicatoBelowGerman"],
    ),
    (
        "segno",
        &["segnoJapanese", "segnoSerpent1", "segnoSerpent2"],
    ),
    (
        "unpitchedPercussionClef1",
        &["unpitchedPercussionClef1Alt", "unpitchedPercussionClef2"],
    ),
];

fn equivalent(base: &str, name: &str) -> bool {
    name == base
        || ALTERNATES
            .iter()
            .any(|&(glyph, alternatives)| glyph == base && alternatives.contains(&name))
}

fn accidental(alter: i32) -> Option<&'static str> {
    ACCIDENTALS.get(usize::try_from(alter + 2).ok()?).copied()
}

fn accidental_name(name: &str) -> Option<&'static str> {
    accidental(match name {
        "flat_flat" => -2,
        "flat" => -1,
        "natural" => 0,
        "sharp" => 1,
        "double_sharp" => 2,
        _ => return None,
    })
}

pub(super) fn check(
    styles: &[Row<'_>],
    input: &Inputs<'_>,
    index: &Index,
    notices: &mut crate::budget::Findings<(String, String)>,
    errors: &mut Vec<Fault>,
) {
    let mut sides = None;
    let mut accidentals = None;
    let mut check = |row: &Row<'_>| -> Result<()> {
        let document = input.document;
        let hidden = match row.style {
            AccidentalStyle(style) => {
                let head = Head::named(index, row.of).unwrap();
                row.require(
                    head.head.pitch.is_some(),
                    REF,
                    "of",
                    "An unpitched note has no accidental.",
                )?;
                let alter = input.pitches().heads[head.head.pointer.as_str()]
                    .displayed
                    .map(|pitch| pitch.alter);
                row.require(
                    style.with_natural != Some(true) || matches!(alter, Some(-1 | 1)),
                    INVALID_ACCIDENTAL_WITH_NATURAL,
                    "with_natural",
                    "\"with_natural\" is only for a note with one sharp or one flat, and this one has none.",
                )?;
                if let Some(glyph) = &style.smufl {
                    let base = default_glyph(row, input, &mut sides);
                    row.require(
                        style.with_natural != Some(true)
                            && base.is_some_and(|base| equivalent(&base, glyph)),
                        INVALID_ACCIDENTAL_SMUFL,
                        "smufl",
                        format!(
                            "The glyph {} does not show the accidental of this note. \"smufl\" chooses \
                             another drawing of the same sign.",
                            message::quote(glyph)
                        ),
                    )?;
                }
                let printed = accidentals.get_or_insert_with(|| {
                    pitch::accidental_requirements(input)
                        .into_iter()
                        .filter_map(|(pointer, _, printed)| printed.then_some(pointer))
                        .collect::<BTreeSet<_>>()
                });
                style.courtesy != Some(true) && !printed.contains(head.head.pointer.as_str())
            }
            BarlineStyle(_) => {
                let measure: usize = row.target_path.split('/').nth(3).unwrap().parse().unwrap();
                document.music.measures[measure].barlines.as_ref().unwrap()[targets::ordinal(row)]
                    .style
                    == Some(crate::schema::BarlineKind::None)
            }
            OssiaStyle(style) => {
                let part: usize = row.target_path.split('/').nth(3).unwrap().parse().unwrap();
                document.music.parts[part].ossia.as_ref().unwrap()[targets::ordinal(row)]
                    .text
                    .is_none()
                    && style.font.is_some()
            }
            TimeFormStyle(style) => {
                matches!(
                    style.form.as_ref(),
                    Some(TimeForm::Name(schema::TimeFormName::None))
                ) && (style.color.is_some() || style.size.is_some() || style.font.is_some())
            }
            MeasureStyle(style) => {
                let i = targets::ordinal(row);
                let label = style.text.clone();
                label
                    .unwrap_or_else(|| basic::label(document, index, i))
                    .is_empty()
                    && (style.color.is_some()
                        || style.size.is_some()
                        || style.font.is_some()
                        || style.enclosure.is_some())
            }
            PartLabelStyle(style) => {
                let name = document.music.parts[targets::ordinal(row)].name.as_ref();
                if style.label == crate::schema::PartLabelKind::Abbreviation {
                    name.is_none_or(|name| name.abbreviation.is_none())
                } else {
                    name.is_none_or(|name| name.text.as_deref() == Some(""))
                }
            }
            SpanEndStyle(style) => {
                if targets::kind(row) == Some(crate::schema::IndicationKind::Pedal)
                    && style.end == crate::schema::SpanEndpoint::End
                {
                    let pedal = &document
                        .music
                        .spans
                        .as_ref()
                        .unwrap()
                        .pedal
                        .as_ref()
                        .unwrap()[targets::ordinal(row)];
                    !presentation::effective_pedal_release(input, row.of, &pedal.part)
                } else {
                    false
                }
            }
            EndingStyle(style) => {
                (style.print_label == Some(false) && style.font.is_some())
                    || (style.print_bracket == Some(false) && style.line_end.is_some())
            }
            _ => false,
        };
        let smufl = match row.style {
            NoteheadStyle(style) => style.smufl.as_deref(),
            ClefStyle(style) => style.smufl.as_deref(),
            MarkStyle(style) => style.smufl.as_deref(),
            OrnamentAccidentalStyle(style) => style.smufl.as_deref(),
            RouteSignStyle(style) => style.smufl.as_deref(),
            _ => None,
        };
        if let Some(glyph) = smufl {
            let base = default_glyph(row, input, &mut sides);
            row.require(
                base.is_some_and(|base| equivalent(&base, glyph)),
                INVALID_APPEARANCE_SMUFL,
                "smufl",
                format!(
                    "The glyph {} shows another sign than the one written at {}. \"smufl\" chooses \
                     another drawing of the same sign.",
                    message::quote(glyph),
                    message::quote(row.of)
                ),
            )?;
        }
        if hidden {
            notices.push((row.at.clone(), row.of.to_owned()));
        }
        Ok(())
    };
    errors.extend(styles.iter().filter_map(|row| check(row).err()));
    if styles
        .iter()
        .any(|row| matches!(row.style, NoteheadStyle(_) | EventStyle(_)))
    {
        errors.extend(check_shared_heads(styles, input).err());
    }
}

/// The side of each mark by the name of its owner and its kind, when it is asked for.
pub(crate) type MarkSides<'a> = Option<BTreeMap<(&'a str, schema::MarkKind), schema::Placement>>;

/// The glyph that a row prints without `smufl` (presentation, Section 2.4), when it has one.
pub(super) fn default_glyph<'a>(
    row: &Row<'_>,
    input: &'a Inputs<'_>,
    sides: &mut MarkSides<'a>,
) -> Option<String> {
    let (document, index) = (input.document, input.index());
    let head = || Head::named(index, row.of);
    match row.style {
        AccidentalStyle(_) => {
            let pitch = input.pitches().heads[head()?.head.pointer.as_str()].displayed?;
            accidental(pitch.alter).map(str::to_owned)
        }
        NoteheadStyle(style) => {
            let head = head()?;
            let kind = input.rhythm(head.item).written_type()?;
            let shape = style
                .shape
                .unwrap_or_else(|| basic::notehead(input, input.head(head.item, head.head).note));
            let filled = style.filled.unwrap_or_else(|| basic::filled(kind));
            notehead_glyph(kind, shape, filled).map(str::to_owned)
        }
        ClefStyle(style) => clef(targets::clef_at(style, &document.music, index)?),
        MarkStyle(style) => {
            let mark = targets::mark(row, document, index, style.mark)?;
            let side = style.placement.or_else(|| {
                let sides = sides.get_or_insert_with(|| notation::mark_sides(input));
                sides.get(&(row.of, style.mark)).copied()
            });
            mark_glyph(style.mark, side.unwrap_or(schema::Placement::Above), mark)
        }
        OrnamentAccidentalStyle(style) => {
            let mark = targets::mark(row, document, index, style.mark)?;
            let lower = style.auxiliary == schema::AuxiliarySide::Lower;
            accidental_name(mark.auxiliary_accidental(lower)?).map(str::to_owned)
        }
        RouteSignStyle(_) => route_glyph(targets::route_text(row, document)?).map(str::to_owned),
        _ => None,
    }
}

fn check_shared_heads(styles: &[Row<'_>], input: &Inputs<'_>) -> Result<()> {
    for (_, names) in notation::shared_head_groups(input) {
        let Some(first) = names.first() else { continue };
        let ink = |name| {
            let head = input.addressed_style::<crate::schema::NoteheadStyle>(name);
            let event = input.addressed_style::<crate::schema::EventStyle>(name);
            (
                head.and_then(|row| row.color.as_deref())
                    .or_else(|| event.and_then(|row| row.color.as_deref())),
                head.and_then(|row| row.bracketed.as_deref()),
            )
        };
        for name in names.iter().skip(1) {
            if ink(name) != ink(first) {
                // One of the two has a row, in which the difference is written.
                let row = [name, first].into_iter().find_map(|head| {
                    styles.iter().find(|row| {
                        matches!(row.style, NoteheadStyle(_) | EventStyle(_))
                            && input.id_at(head) == Some(row.of)
                    })
                });
                return Err(row.expect("styled head").error(
                    SHARED_NOTEHEAD_STYLE_CONFLICT,
                    "",
                    "This notehead is printed for two voices at once. Its colour and brackets must be the same \
                     in both.",
                ));
            }
        }
    }
    Ok(())
}

/// The default SMuFL glyph of a head with this written value, shape and fill,
/// when one is determinable.
pub(crate) fn notehead_glyph(
    kind: schema::WrittenValue,
    shape: schema::NoteheadShape,
    filled: bool,
) -> Option<&'static str> {
    match (shape, kind, filled) {
        (schema::NoteheadShape::Normal, schema::WrittenValue::Breve, false) => {
            Some("noteheadDoubleWhole")
        }
        (schema::NoteheadShape::Normal, schema::WrittenValue::Whole, false) => {
            Some("noteheadWhole")
        }
        (schema::NoteheadShape::Normal, schema::WrittenValue::Whole, true) => {
            Some("noteheadWholeFilled")
        }
        (schema::NoteheadShape::Normal, _, true) => Some("noteheadBlack"),
        (
            schema::NoteheadShape::Normal,
            schema::WrittenValue::Long | schema::WrittenValue::Maxima,
            false,
        ) => None,
        (schema::NoteheadShape::Normal, _, false) => Some("noteheadHalf"),
        (schema::NoteheadShape::Diamond, schema::WrittenValue::Breve, false) => {
            Some("noteheadDiamondDoubleWhole")
        }
        (schema::NoteheadShape::Diamond, schema::WrittenValue::Whole, false) => {
            Some("noteheadDiamondWhole")
        }
        (schema::NoteheadShape::Diamond, schema::WrittenValue::Half, false) => {
            Some("noteheadDiamondHalf")
        }
        (schema::NoteheadShape::Diamond, _, true) => Some("noteheadDiamondBlack"),
        _ => None,
    }
}

fn clef(row: &schema::Clef) -> Option<String> {
    let family = match row.name {
        crate::schema::ClefKind::Treble | crate::schema::ClefKind::FrenchViolin => "g",
        crate::schema::ClefKind::Bass
        | crate::schema::ClefKind::BaritoneF
        | crate::schema::ClefKind::SubBass => "f",
        crate::schema::ClefKind::Alto
        | crate::schema::ClefKind::Tenor
        | crate::schema::ClefKind::Soprano
        | crate::schema::ClefKind::MezzoSoprano
        | crate::schema::ClefKind::BaritoneC => "c",
        crate::schema::ClefKind::Percussion => return Some("unpitchedPercussionClef1".into()),
    };
    let octave = match (family, row.octave.unwrap_or_default()) {
        (_, 0) => "",
        (_, -1) => "8vb",
        ("g" | "f", 1) => "8va",
        ("g" | "f", -2) => "15mb",
        ("g" | "f", 2) => "15ma",
        _ => return None,
    };
    Some(format!("{family}Clef{octave}"))
}

fn mark_glyph(
    name: crate::schema::MarkKind,
    side: crate::schema::Placement,
    mark: &Mark,
) -> Option<String> {
    let side = side.display_name();
    let articulated = |stem| Some(format!("artic{stem}{side}"));
    let fixed = |glyph: &str| Some(glyph.to_owned());
    match name {
        crate::schema::MarkKind::Accent => articulated("Accent"),
        crate::schema::MarkKind::Staccato => articulated("Staccato"),
        crate::schema::MarkKind::Tenuto => articulated("Tenuto"),
        crate::schema::MarkKind::Staccatissimo => articulated("StaccatissimoWedge"),
        crate::schema::MarkKind::DetachedLegato => articulated("TenutoStaccato"),
        crate::schema::MarkKind::Spiccato => articulated("StaccatissimoStroke"),
        crate::schema::MarkKind::Stress => articulated("Stress"),
        crate::schema::MarkKind::Unstress => articulated("Unstress"),
        crate::schema::MarkKind::SoftAccent => articulated("SoftAccent"),
        crate::schema::MarkKind::StrongAccent => fixed("articMarcatoAbove"),
        crate::schema::MarkKind::StrongAccentDown => fixed("articMarcatoBelow"),
        crate::schema::MarkKind::BreathMark => fixed("breathMarkComma"),
        crate::schema::MarkKind::Caesura => fixed("caesura"),
        crate::schema::MarkKind::UpBow => fixed("stringsUpBow"),
        crate::schema::MarkKind::DownBow => fixed("stringsDownBow"),
        crate::schema::MarkKind::OpenString => fixed("brassMuteOpen"),
        crate::schema::MarkKind::SnapPizzicato => Some(format!("pluckedSnapPizzicato{side}")),
        crate::schema::MarkKind::ThumbPosition => fixed("stringsThumbPosition"),
        crate::schema::MarkKind::Stopped => fixed("brassMuteClosed"),
        crate::schema::MarkKind::Harmonic => fixed("stringsHarmonic"),
        crate::schema::MarkKind::Trill => fixed("ornamentTrill"),
        crate::schema::MarkKind::Mordent => fixed("ornamentMordent"),
        crate::schema::MarkKind::InvertedMordent => fixed("ornamentShortTrill"),
        crate::schema::MarkKind::Turn | crate::schema::MarkKind::DelayedTurn => {
            fixed("ornamentTurn")
        }
        crate::schema::MarkKind::InvertedTurn | crate::schema::MarkKind::DelayedInvertedTurn => {
            fixed("ornamentTurnInverted")
        }
        crate::schema::MarkKind::VerticalTurn => fixed("ornamentTurnUp"),
        crate::schema::MarkKind::InvertedVerticalTurn => fixed("ornamentTurnUpS"),
        crate::schema::MarkKind::Schleifer => fixed("ornamentSchleifer"),
        crate::schema::MarkKind::Haydn => fixed("ornamentHaydn"),
        crate::schema::MarkKind::AccidentalMark => {
            let Mark::Detail(mark) = mark else {
                return None;
            };
            let MarkDetail::AccidentalMark(mark) = mark.as_ref() else {
                return None;
            };
            accidental_name(&mark.accidental).map(str::to_owned)
        }
        crate::schema::MarkKind::Fermata => {
            let shape = if let Mark::Detail(mark) = mark {
                if let MarkDetail::Fermata(row) = mark.as_ref() {
                    row.shape
                } else {
                    None
                }
            } else {
                None
            };
            let shape = match shape {
                Some(crate::schema::FermataShape::Short) => "Short",
                Some(crate::schema::FermataShape::VeryShort) => "VeryShort",
                Some(crate::schema::FermataShape::Long) => "Long",
                Some(crate::schema::FermataShape::VeryLong) => "VeryLong",
                _ => "",
            };
            Some(format!("fermata{shape}{side}"))
        }
        _ => None,
    }
}

fn route_glyph(text: &str) -> Option<&'static str> {
    let text = PrintedText::parse(text).ok()?;
    let mut signs = text.runs().iter().filter_map(|run| match run {
        PrintRun::Glyph(glyph) => ["segno", "coda"]
            .into_iter()
            .find(|base| equivalent(base, glyph.name)),
        _ => None,
    });
    let glyph = signs.next()?;
    signs.next().is_none().then_some(glyph)
}

/// The notation represented by a named glyph, without automatic layout.
#[derive(Clone, Debug)]
pub struct PrintedMark {
    /// The ordinary, undelayed reading of this sign.
    pub mark: Mark,
    /// The side encoded by the glyph, if it has separate forms.
    pub side: Option<schema::Placement>,
    /// The explicit glyph choice needed to keep a non-default form.
    pub smufl: Option<&'static str>,
}

/// Reverse the notation glyph rules used to check mark appearance rows.
pub fn mark_from_glyph(name: &str) -> Option<PrintedMark> {
    use std::{collections::BTreeMap, sync::OnceLock};
    static SIGNS: OnceLock<BTreeMap<String, PrintedMark>> = OnceLock::new();
    let table = SIGNS.get_or_init(|| {
        let mut signs = BTreeMap::new();
        let mut register = |mark: Mark| {
            use schema::Placement::{Above, Below};
            for side in [Above, Below] {
                let Some(base) = mark_glyph(mark.kind(), side, &mark) else {
                    continue;
                };
                for (raw, variant) in std::iter::once((base.as_str(), None)).chain(
                    ALTERNATES
                        .iter()
                        .filter(|(k, _)| *k == base)
                        .flat_map(|(_, names)| names.iter().map(|&s| (s, Some(s)))),
                ) {
                    let position = if base.ends_with("Above") {
                        Some(Above)
                    } else if base.ends_with("Below") {
                        Some(Below)
                    } else {
                        None
                    };
                    signs.entry(raw.to_owned()).or_insert_with(|| PrintedMark {
                        mark: mark.clone(),
                        side: position,
                        smufl: variant,
                    });
                }
            }
        };
        for word in schema::MarkKind::WORDS {
            let kind = word.parse().expect("a schema mark");
            if !matches!(
                kind,
                schema::MarkKind::DelayedTurn | schema::MarkKind::DelayedInvertedTurn
            ) {
                register(Mark::Bare(kind));
            }
        }
        for word in schema::FermataShape::WORDS {
            let shape = word.parse().expect("a schema fermata shape");
            register(Mark::Detail(Box::new(MarkDetail::Fermata(
                schema::Fermata { shape: Some(shape) },
            ))));
        }
        signs
    });
    table.get(name).cloned()
}

#[cfg(test)]
mod tests {
    use super::mark_from_glyph;
    use crate::schema::{MarkKind, Placement};

    #[test]
    fn wedge_and_plain_are_staccatissimo_but_the_stroke_is_spiccato() {
        for (suffix, side) in [("Above", Placement::Above), ("Below", Placement::Below)] {
            for (variant, expected) in [
                ("Wedge", MarkKind::Staccatissimo),
                ("", MarkKind::Staccatissimo),
                ("Stroke", MarkKind::Spiccato),
            ] {
                let name = format!("articStaccatissimo{variant}{suffix}");
                let printed = mark_from_glyph(&name).unwrap();
                assert_eq!(printed.mark.kind(), expected);
                assert_eq!(printed.side, Some(side));
                assert_eq!(printed.smufl, variant.is_empty().then_some(name.as_str()));
            }
        }
    }
}
