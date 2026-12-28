//! Optional font and layout claims carried by printed XML records.
use super::*;
use mujson_core::codes::*;
use mujson_core::{PrintRun, PrintedText};

fn label_runs<'a, 'i>(node: Xml<'a, 'i>) -> impl Iterator<Item = Xml<'a, 'i>> {
    elements(node).filter(|row| !xml::hidden(*row))
}

fn display_label(node: Xml<'_, '_>) -> Result<PrintedText> {
    let mut text = PrintedText::default();
    if xml::hidden(node) {
        return Ok(text);
    }
    for row in label_runs(node) {
        let raw = row.text().unwrap_or("");
        if row.has_tag_name("display-text") {
            append(&mut text, raw, notation::text_emphasis(row));
        } else if row.has_tag_name("accidental-text") {
            let glyph = row.attribute("smufl").or_else(|| match raw.trim() {
                "flat" => Some("accidentalFlat"),
                "sharp" => Some("accidentalSharp"),
                "natural" => Some("accidentalNatural"),
                "double-flat" | "flat-flat" => Some("accidentalDoubleFlat"),
                "double-sharp" => Some("accidentalDoubleSharp"),
                "sharp-sharp" => Some("accidentalSharpSharp"),
                _ => None,
            });
            let glyph = glyph.and_then(mujson_core::printed_glyph).ok_or_else(|| {
                at(
                    row,
                    UNKNOWN_PRINTED_GLYPH,
                    "Check the accidental printed in this name",
                )
            })?;
            text.push_glyph(glyph);
        }
    }
    Ok(text.tidy())
}

fn plain_name(text: &PrintedText) -> String {
    let mut plain = String::new();
    for row in text.runs() {
        match row {
            PrintRun::Text { text, .. } => plain.push_str(text),
            PrintRun::Glyph(glyph) => plain.push_str(match glyph.name {
                "accidentalFlat" => "♭",
                "accidentalSharp" => "♯",
                "accidentalNatural" => "♮",
                "accidentalDoubleFlat" => "𝄫",
                "accidentalDoubleSharp" => "𝄪",
                "accidentalSharpSharp" => "♯♯",
                _ => "",
            }),
            PrintRun::Auto => {}
        }
    }
    plain
}

pub(super) fn part_name(
    node: Xml<'_, '_>,
    part: &str,
    out: &mut Output,
) -> Result<Option<PartName>> {
    let name = child(node, "part-name");
    let mut value = name
        .and_then(|row| row.text())
        .unwrap_or("")
        .trim()
        .to_owned();
    let mut text = name.filter(|row| xml::hidden(*row)).map(|_| String::new());
    let mut abbreviation = super::value(node, "part-abbreviation").map(xml::text);
    for (tag, label) in [
        ("part-name-display", "name"),
        ("part-abbreviation-display", "abbreviation"),
    ] {
        let Some(display) = child(node, tag) else {
            continue;
        };
        let printed = display_label(display)?;
        if label == "name" {
            if value.is_empty() {
                value = plain_name(&printed);
            }
            text = Some(printed.to_string());
        } else {
            abbreviation = Some(printed.to_string());
        }
        let runs: Vec<_> = label_runs(display).collect();
        if let Some(&first) = runs.first().filter(|_| !xml::hidden(display)) {
            let common = |name| {
                let expected = word_attribute(first, name)?;
                runs.iter()
                    .skip(1)
                    .all(|&row| word_attribute(row, name) == Some(expected))
                    .then_some(expected)
            };
            let size = common("font-size")
                .map(|raw| font_size(first, raw))
                .transpose()?;
            let color = common("color").map(str::to_owned);
            let alignment = common("halign").map(str::to_owned);
            for &row in runs.iter().filter(|_| runs.len() > 1) {
                if ["font-size", "color", "halign", "font-family"]
                    .into_iter()
                    .any(|attr| row.has_attribute(attr) && common(attr).is_none())
                {
                    out.notices.push(xml::notice(
                        row,
                        MUSICXML_PRINTED_RUN_STYLE_LOSS,
                        "Used one style for the whole part name",
                    ));
                }
            }
            if size.is_some() || color.is_some() || alignment.is_some() {
                push(
                    &mut out.appearance.part_label,
                    PartLabelStyle {
                        of: part.into(),
                        label: label.parse().expect("supported Part label kind"),
                        enclosure: None,
                        alignment,
                        language: None,
                        color,
                        size: None,
                        font: size.map(|size| Font {
                            style: None,
                            weight: None,
                            size: Some(size),
                        }),
                    },
                );
            }
        }
    }
    Ok((!value.is_empty()).then_some(PartName {
        value,
        text,
        abbreviation,
    }))
}

pub(super) fn measure_label(node: Xml<'_, '_>, part: &str, measure: &mut Measure) -> Result<()> {
    let name = child(node, "part-name-display");
    let abbreviation = child(node, "part-abbreviation-display");
    if name.is_some() || abbreviation.is_some() {
        let labels = &mut measure
            .context
            .get_or_insert_with(MeasureContext::default)
            .label;
        push(
            labels,
            Label {
                at: None,
                part: part.into(),
                name: name
                    .map(display_label)
                    .transpose()?
                    .map_or_else(|| "${auto}".into(), |text| text.to_string()),
                abbreviation: abbreviation
                    .map(display_label)
                    .transpose()?
                    .map(|text| text.to_string()),
            },
        );
    }
    Ok(())
}

pub(crate) fn word_attribute<'a>(node: Xml<'a, '_>, field: &str) -> Option<&'a str> {
    xml::formatted(node, field)
        .or_else(|| {
            node.ancestors()
                .skip(1)
                .find_map(|ancestor| ancestor.attribute(field))
        })
        .or_else(|| {
            let root = node.document().root_element();
            child(root, "defaults")
                .and_then(|defaults| child(defaults, "word-font"))
                .and_then(|word_font| word_font.attribute(field))
        })
}

pub(super) fn font(node: Xml<'_, '_>, include_emphasis: bool) -> Result<Option<Font>> {
    let style = include_emphasis
        .then(|| xml::formatted(node, "font-style"))
        .flatten()
        .map(str::to_owned);
    let weight = include_emphasis
        .then(|| xml::formatted(node, "font-weight"))
        .flatten()
        .map(str::to_owned);
    let size = xml::formatted(node, "font-size")
        .map(|raw| font_size(node, raw))
        .transpose()?;
    Ok(if style.is_some() || weight.is_some() || size.is_some() {
        Some(Font {
            style,
            weight,
            size,
        })
    } else {
        None
    })
}

pub(super) fn font_size(node: Xml<'_, '_>, raw: &str) -> Result<String> {
    const SIZES: [(&str, f64); 7] = [
        ("xx_small", 0.6),
        ("x_small", 0.75),
        ("small", 8.0 / 9.0),
        ("medium", 1.0),
        ("large", 1.2),
        ("x_large", 1.5),
        ("xx_large", 2.0),
    ];
    let name = raw.replace('-', "_");
    if SIZES.iter().any(|(size, _)| *size == name) {
        return Ok(name);
    }
    let medium = child(node.document().root_element(), "defaults")
        .and_then(|defaults| child(defaults, "word-font"))
        .and_then(|font| font.attribute("font-size"))
        .and_then(positive_number)
        .unwrap_or(12.0);
    let size = positive_number(raw).ok_or_else(|| {
        at(
            node,
            INVALID_MUSICXML_APPEARANCE,
            "Give the font size in positive points or use a named size",
        )
    })?;
    let relative = size / medium;
    let (name, _) = SIZES
        .iter()
        .min_by(|(_, first), (_, second)| {
            (relative - first)
                .abs()
                .total_cmp(&(relative - second).abs())
        })
        .expect("all seven CSS sizes");
    Ok((*name).into())
}

fn positive_number(raw: &str) -> Option<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

pub(super) fn page_credits(
    root: Xml<'_, '_>,
    source_names: &names::SourceNames<'_>,
    out: &mut Output,
) -> Result<Vec<PageText>> {
    let mut result = Vec::new();
    let mut first_blank = None;
    let height = child(root, "defaults")
        .and_then(|defaults| child(defaults, "page-layout"))
        .and_then(|layout| value(layout, "page-height"))
        .and_then(positive_number);
    for credit in children(root, "credit") {
        let kinds: Vec<_> = children(credit, "credit-type")
            .filter_map(|row| row.text())
            .map(|value| value.trim().replace([' ', '-'], "_"))
            .collect();
        if !kinds.is_empty() && kinds.iter().all(|kind| kind == "page_number") {
            out.notices.push(xml::notice(
                credit,
                MUSICXML_PAGE_NUMBER_DROPPED,
                "Left out a page number produced by layout",
            ));
            continue;
        }
        let role = kinds
            .first()
            .filter(|first| kinds.iter().all(|kind| kind == *first))
            .map(String::as_str)
            .filter(|&value| {
                matches!(
                    value,
                    "title"
                        | "subtitle"
                        | "composer"
                        | "lyricist"
                        | "arranger"
                        | "rights"
                        | "part_name"
                )
            })
            .unwrap_or("other");
        let page = credit
            .attribute("page")
            .map(|raw| {
                raw.parse::<u32>()
                    .ok()
                    .filter(|&index| index > 0)
                    .ok_or_else(|| {
                        at(
                            credit,
                            INVALID_MUSICXML_PAGE,
                            "Give the page number as a whole number greater than zero",
                        )
                    })
            })
            .transpose()?
            .filter(|&page| page != 1);
        let visible = |row: &Xml<'_, '_>| {
            matches!(row.tag_name().name(), "credit-words" | "credit-symbol") && !xml::hidden(*row)
        };
        let absolute =
            |row: &Xml<'_, '_>| row.has_attribute("default-x") || row.has_attribute("default-y");
        let raw: Vec<_> = elements(credit).collect();
        let bounds = raw
            .iter()
            .position(visible)
            .zip(raw.iter().rposition(visible));
        let interior_spaces = bounds.is_some_and(|(first, last)| {
            let runs = raw[first..=last].iter().filter(|row| visible(row));
            runs.clone().any(|row| row.has_tag_name("credit-symbol"))
                && runs.clone().any(|row| row.has_tag_name("credit-words"))
                && runs.skip(1).all(|row| !absolute(row))
        });
        let mut blank = false;
        let mut runs = Vec::new();
        for (index, row) in raw.into_iter().enumerate() {
            if row.has_tag_name("credit-words")
                && mujson_core::blank_printed_text(row.text().unwrap_or(""))
                && !(interior_spaces
                    && bounds.is_some_and(|(first, last)| first < index && index < last)
                    && row.text().is_some_and(|text| !text.is_empty())
                    && visible(&row)
                    && !absolute(&row))
            {
                blank = true;
                first_blank.get_or_insert(row);
            } else if visible(&row) {
                runs.push(row);
            }
        }
        if runs.is_empty() && blank {
            out.notices.push(xml::notice(
                credit,
                EMPTY_CREDIT_DROPPED,
                "Left out a credit containing only blank words",
            ));
        }
        let mixed = runs.iter().any(|row| row.has_tag_name("credit-symbol"))
            && runs.iter().any(|row| row.has_tag_name("credit-words"))
            && runs.iter().skip(1).all(|row| !absolute(row));
        let groups: Vec<_> = if mixed {
            vec![runs]
        } else {
            runs.into_iter().map(|row| vec![row]).collect()
        };
        for group in groups {
            let Some(&first) = group.first() else {
                continue;
            };
            let mut inscription = mujson_core::PrintedText::default();
            for run in group {
                let raw = run.text().unwrap_or("");
                if run.has_tag_name("credit-symbol") {
                    let glyph = mujson_core::printed_glyph(raw.trim()).ok_or_else(|| {
                        at(
                            run,
                            UNKNOWN_PRINTED_GLYPH,
                            "Choose a known music symbol for this page credit",
                        )
                    })?;
                    inscription.push_glyph(glyph);
                } else {
                    append(&mut inscription, raw, mujson_core::Emphasis::Plain);
                }
            }
            let text = inscription.to_string();
            if text.is_empty() {
                continue;
            }
            let font = font(first, true)?;
            let enclosure = xml::formatted(first, "enclosure")
                .filter(|&value| value != "none")
                .map(str::to_owned);
            let area = height.and_then(|height| {
                // A run without a position of its own follows the one before it.
                let y = xml::formatted(first, "default-y")?
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())?;
                let area = if y < height / 2.0 { "foot" } else { "head" };
                (area != mujson_core::interop::default_page_text_area(role)).then(|| area.into())
            });
            let alignment = xml::formatted(first, "halign")
                .or_else(|| xml::formatted(first, "justify"))
                .map(str::to_owned);
            let valign = match xml::formatted(first, "valign") {
                Some("baseline") => {
                    out.notices.push(xml::notice(
                        first,
                        MUSICXML_PAGE_BASELINE_LOSS,
                        "Aligned the bottom of the page text with the requested baseline",
                    ));
                    Some("bottom".into())
                }
                Some("middle") | None => None,
                Some(value) => Some(value.into()),
            };
            let language = first
                .attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
                .map(str::to_owned);
            let color = xml::formatted(first, "color").map(str::to_owned);
            let style = font.is_some()
                || enclosure.is_some()
                || area.is_some()
                || alignment.is_some()
                || valign.is_some()
                || language.is_some()
                || color.is_some()
                || page.is_some();
            let id = source_names.authored(first).map(str::to_owned).or_else(|| {
                style.then(|| source_names.generated(format!("page-text-{}", result.len() + 1)))
            });
            if style {
                push(
                    &mut out.appearance.page_text,
                    PageTextStyle {
                        of: id.clone().expect("style target"),
                        page,
                        area,
                        valign,
                        enclosure,
                        alignment,
                        language,
                        color,
                        size: None,
                        font,
                    },
                );
            }
            out.origins.record(
                format!("/page_texts/{}", result.len()),
                id.as_deref(),
                first,
            );
            result.push(PageText {
                id,
                role: role.parse().expect("supported credit role"),
                text,
            });
        }
        if child(credit, "credit-image").is_some() {
            out.notices.push(xml::notice(
                credit,
                MUSICXML_CREDIT_IMAGE_LOSS,
                "Left out a credit image",
            ));
        }
    }
    if let Some(first) = first_blank {
        out.notices.push(xml::notice(
            first,
            IGNORED_EMPTY_CREDIT_WORDS,
            "Left out blank page-credit words",
        ));
    }
    Ok(result)
}

pub(super) fn append(
    text: &mut mujson_core::PrintedText,
    raw: &str,
    emphasis: mujson_core::Emphasis,
) {
    let mut start = 0;
    for (offset, character) in raw.char_indices() {
        if let Some(glyph) = mujson_core::interop::printed_glyph_at(character) {
            text.push_text(&raw[start..offset], emphasis);
            text.push_glyph(glyph);
            start = offset + character.len_utf8();
        }
    }
    text.push_text(&raw[start..], emphasis);
}
