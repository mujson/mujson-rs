//! Translate chord symbols when their pitch spelling and modifiers fit MuJSON.
use super::*;

pub(super) enum Content {
    Chord(String, Option<String>, Option<SymbolStyle>),
    Text(String),
}

/// The parts of a chord symbol that `use-symbols` prints as signs.
#[derive(Clone, Copy, Default)]
pub(super) struct SymbolStyle {
    major_seventh: bool,
    minor: bool,
    diminished: bool,
    half_diminished: bool,
    augmented: bool,
}

impl SymbolStyle {
    fn of(quality: &str) -> Option<Self> {
        let half_diminished = quality == "m7b5";
        let style = Self {
            major_seventh: quality.contains("maj") || quality.contains("Maj"),
            minor: quality.starts_with('m') && !quality.starts_with("maj") && !half_diminished,
            diminished: quality.starts_with("dim"),
            half_diminished,
            augmented: quality.starts_with("aug"),
        };
        (style.major_seventh
            || style.minor
            || style.diminished
            || style.half_diminished
            || style.augmented)
            .then_some(style)
    }

    pub(super) fn write(self, of: String) -> HarmonyStyle {
        let sign = |used: bool, sign: &str| used.then(|| sign.to_owned());
        HarmonyStyle {
            of,
            major_seventh: sign(self.major_seventh, "triangle"),
            minor: sign(self.minor, "minus"),
            diminished: sign(self.diminished, "circle"),
            half_diminished: sign(self.half_diminished, "slashed_circle"),
            augmented: sign(self.augmented, "plus"),
            note_names: None,
        }
    }
}

pub(super) fn analysis_label<'a>(node: Xml<'a, '_>) -> Option<&'a str> {
    let step = child(child(node, "root")?, "root-step")?;
    let kind = child(node, "kind")?;
    (step.attribute("text") == Some("") && kind.text().map(str::trim) == Some("none"))
        .then(|| kind.attribute("text"))
        .flatten()
        .filter(|label| !label.trim().is_empty() && !matches!(*label, "N.C." | "N.C" | "NC"))
}

fn suffix(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "major" => "",
        "minor" => "m",
        "augmented" => "aug",
        "diminished" => "dim",
        "dominant" => "7",
        "major-seventh" => "maj7",
        "minor-seventh" => "m7",
        "diminished-seventh" => "dim7",
        "augmented-seventh" => "aug7",
        "half-diminished" => "m7b5",
        "major-minor" => "mMaj7",
        "suspended-second" => "sus2",
        "suspended-fourth" => "sus4",
        "major-sixth" => "6",
        "minor-sixth" => "m6",
        "dominant-ninth" => "9",
        "major-ninth" => "maj9",
        "minor-ninth" => "m9",
        "dominant-11th" => "11",
        "major-11th" => "maj11",
        "minor-11th" => "m11",
        "dominant-13th" => "13",
        "major-13th" => "maj13",
        "minor-13th" => "m13",
        "power" => "5",
        _ => return None,
    })
}

fn alteration(raw: Option<&str>) -> Option<&'static str> {
    Some(match raw.unwrap_or("0").parse::<f64>().ok()? {
        -2.0 => "bb",
        -1.0 => "b",
        0.0 => "",
        1.0 => "#",
        2.0 => "##",
        _ => return None,
    })
}

fn pitch(node: Xml<'_, '_>, step: &'static str, alter: &'static str) -> Option<String> {
    let step = value(node, step).filter(|step| step.len() == 1 && "CDEFGAB".contains(step))?;
    Some(format!("{step}{}", alteration(value(node, alter))?))
}

fn raw_label(node: Xml<'_, '_>, modifiers: &str) -> String {
    let mut label = String::new();
    for row in elements(node) {
        let printed_step = |step| {
            child(row, step).map_or("", |node| {
                node.attribute("text").or_else(|| node.text()).unwrap_or("")
            })
        };
        match row.tag_name().name() {
            "root" => {
                label.push_str(printed_step("root-step"));
                label.push_str(alteration(value(row, "root-alter")).unwrap_or(""));
            }
            "kind" => {
                let name = row.text().unwrap_or("").trim();
                label.push_str(
                    row.attribute("text")
                        .unwrap_or(suffix(name).unwrap_or(name)),
                );
                label.push_str(modifiers);
            }
            "bass" => {
                label.push('/');
                label.push_str(printed_step("bass-step"));
                label.push_str(alteration(value(row, "bass-alter")).unwrap_or(""));
            }
            "function" => label.push_str(row.text().unwrap_or("")),
            _ => {}
        }
    }
    label
}

/// The label as printed text, with the characters of music fonts as glyphs.
fn printed(label: &str) -> String {
    let mut text = mujson_core::PrintedText::default();
    common::pages::append(&mut text, label.trim(), mujson_core::Emphasis::Plain);
    text.to_string()
}

pub(super) fn read(node: Xml<'_, '_>, notices: &mut Vec<Diagnostic>) -> Result<Content> {
    if let Some(frame) = child(node, "frame") {
        notices.push(xml::notice(
            frame,
            MUSICXML_FRET_DIAGRAM_LOSS,
            "Left out the fret diagram of a chord symbol; MuJSON has none",
        ));
    }
    if let Some(chord) = chord(node)? {
        return Ok(chord);
    }
    notices.push(xml::notice(
        node,
        MUSICXML_HARMONY_AS_TEXT,
        "MuJSON cannot write this chord symbol. Kept its printed name as text",
    ));
    Ok(Content::Text(printed(&raw_label(node, ""))))
}

fn chord(node: Xml<'_, '_>) -> Result<Option<Content>> {
    let mut kinds = children(node, "kind");
    let Some(kind) = kinds.next().filter(|_| kinds.next().is_none()) else {
        return Ok(None);
    };
    if children(node, "root").count() > 1 {
        return Ok(None);
    }
    let raw = kind.text().unwrap_or("").trim();
    if child(node, "function").is_some() {
        return Ok(None);
    }
    if raw == "none"
        && kind
            .attribute("text")
            .is_none_or(|text| matches!(text, "N.C." | "NC" | "N.C"))
    {
        return Ok(Some(Content::Chord(
            "N.C.".into(),
            kind.attribute("text").map(xml::text),
            None,
        )));
    }
    let Some(quality) = suffix(raw) else {
        return Ok(None);
    };
    let Some(root) = child(node, "root").and_then(|row| pitch(row, "root-step", "root-alter"))
    else {
        return Ok(None);
    };
    let mut modifiers = Vec::new();
    let mut hidden = 0;
    for degree in children(node, "degree") {
        let degree_value = xml::required(degree, "degree-value")?;
        let degree_type = xml::required(degree, "degree-type")?;
        let number = degree_value
            .text()
            .and_then(|raw| raw.trim().parse::<u8>().ok())
            .ok_or_else(|| {
                at(
                    degree_value,
                    INVALID_MUSICXML_HARMONY,
                    "Give the degree of this chord as a whole number",
                )
            })?;
        let prefix = match degree_type.text().map(str::trim) {
            Some("add") => "add",
            Some("alter") => "",
            Some("subtract") => "omit",
            _ => return Ok(None),
        };
        let row = xml::required(degree, "degree-alter")?;
        let Some(alter) = alteration(row.text().map(str::trim)) else {
            return Ok(None);
        };
        match (
            degree_value.attribute("text"),
            degree_type.attribute("text"),
        ) {
            (None, None) => {}
            (Some(""), Some("")) if alter.is_empty() => hidden += 1,
            _ => {
                return Err(at(
                    degree,
                    UNSUPPORTED_MUSICXML_HARMONY_DEGREE_TEXT,
                    "MuJSON cannot print separate text for a chord degree. Remove the text \
                     attributes on degree-value and degree-type",
                ));
            }
        }
        modifiers.push(format!("{prefix}{alter}{number}"));
    }
    if hidden > 0
        && (hidden != modifiers.len()
            || !kind.has_attribute("text")
            || kind.attribute("use-symbols") == Some("yes"))
    {
        return Err(at(
            kind,
            UNSUPPORTED_MUSICXML_HARMONY_DEGREE_TEXT,
            "To hide chord degrees, hide them all and give the whole suffix as text",
        ));
    }
    let modifiers = if modifiers.is_empty() {
        String::new()
    } else {
        format!("({})", modifiers.join(","))
    };
    let bass = if let Some(row) = child(node, "bass") {
        let Some(pitch) = pitch(row, "bass-step", "bass-alter") else {
            return Ok(None);
        };
        format!("/{pitch}")
    } else {
        String::new()
    };
    let symbol = format!("{root}{quality}{modifiers}{bass}");
    let value = if let Some(inversion) = child(node, "inversion").filter(|_| bass.is_empty()) {
        let index = inversion.text().unwrap_or("").trim().parse().map_err(|_| {
            at(
                inversion,
                INVALID_MUSICXML_HARMONY,
                "Number the inversion of this chord with a whole number starting at zero",
            )
        })?;
        mujson_core::interop::harmony_with_inversion(&symbol, index)
    } else {
        mujson_core::canonical_harmony(&symbol)
    };
    let Some(value) = value else {
        return Ok(None);
    };
    let text = match kind.attribute("use-symbols") {
        Some("yes") => {
            // An altered fifth can make another chord of it, which has its own signs.
            let printed = if value.contains("m7b5") {
                "m7b5"
            } else {
                quality
            };
            let style = SymbolStyle::of(printed);
            let text = style.is_none().then(|| xml::text(&value));
            return Ok(Some(Content::Chord(value, text, style)));
        }
        _ if kind.has_attribute("text") => Some(printed(&raw_label(
            node,
            if hidden > 0 { "" } else { &modifiers },
        ))),
        Some("no") => Some(xml::text(&value)),
        _ => None,
    };
    Ok(Some(if text.as_ref().is_some_and(String::is_empty) {
        Content::Text(String::new())
    } else {
        Content::Chord(value, text, None)
    }))
}
