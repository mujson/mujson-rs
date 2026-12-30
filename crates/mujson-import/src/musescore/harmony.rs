//! A root is a tonal pitch class. Rootless labels use the same analysis
//! option as an exported harmony with an empty root-step.
use super::*;

fn chord_name(raw: &str) -> Option<String> {
    spelling(raw.parse().ok()?).map(|(name, _)| name)
}

fn figure_sign(raw: &str) -> Option<&'static str> {
    match raw {
        "1" => Some("𝄫"),
        "2" => Some("♭"),
        "3" => Some("♮"),
        "4" => Some("♯"),
        "5" => Some("𝄪"),
        "6" => Some("+"),
        _ => None,
    }
}

impl Reader<'_, '_> {
    pub(super) fn harmony(&mut self, n: Xml<'_, '_>, c: &rhythm::VoiceReader) {
        let info = child(n, "harmonyInfo").unwrap_or(n);
        let name = value(info, "name").unwrap_or_default();
        let Some(mut label) = value(info, "root").and_then(chord_name) else {
            if matches!(name.trim(), "N.C." | "N.C" | "NC") {
                self.no_chord(n, c, name);
                return;
            }
            if name.trim().is_empty() {
                return;
            }
            if self.input.options.analysis_labels == crate::AnalysisLabels::Drop {
                self.warn(
                    n,
                    MUSESCORE_PRINT_LOSS,
                    format!("Left out the analysis label {name:?} because it gives no chord root"),
                );
            } else {
                self.point_words(n, c.staff, c.position(), printed(name));
            }
            return;
        };
        label.push_str(name);
        if let Some(bass) = value(info, "base")
            .or_else(|| value(info, "bass"))
            .and_then(chord_name)
        {
            label.push('/');
            label.push_str(&bass);
        }
        let Some(chord) = mujson_core::canonical_harmony(&label) else {
            self.warn(
                n,
                SOURCE_REPAIRED,
                "Kept the unfamiliar chord symbol as printed words",
            );
            self.point_words(n, c.staff, c.position(), printed(&label));
            return;
        };
        self.chord(n, c, chord, None);
    }

    fn no_chord(&mut self, n: Xml<'_, '_>, c: &rhythm::VoiceReader, name: &str) {
        self.chord(n, c, "N.C.".into(), (name != "N.C.").then(|| printed(name)));
    }

    fn chord(
        &mut self,
        n: Xml<'_, '_>,
        c: &rhythm::VoiceReader,
        chord: String,
        ink: Option<String>,
    ) {
        let id = self.out.names.fresh("ms-harmony");
        self.display_side(n, &id, c.staff, false);
        push(
            &mut self.out.measures[c.bar]
                .directions
                .get_or_insert_with(Directions::default)
                .harmony,
            Harmony {
                id: Some(id),
                at: local(c.cursor.at),
                staff: self.input.staffs[c.staff].id.clone(),
                value: chord,
                text: ink,
                times: None,
                of: None,
            },
        );
    }

    pub(super) fn figures(&mut self, n: Xml<'_, '_>, c: &rhythm::VoiceReader) {
        let mut figures = Vec::new();
        for row in children(n, "FiguredBassItem") {
            let sign = |tag| value(row, tag).and_then(figure_sign).map(str::to_owned);
            if ["prefix", "suffix"].iter().any(|&tag| {
                value(row, tag).is_some_and(|raw| raw != "0" && figure_sign(raw).is_none())
            }) {
                self.warn(
                    n,
                    MUSESCORE_PRINT_LOSS,
                    "Left out the unsupported sign beside a bass figure",
                );
            }
            if child(row, "brackets").is_some_and(|b| b.attributes().any(|a| a.value() != "0")) {
                self.warn(
                    n,
                    MUSESCORE_PRINT_LOSS,
                    "Kept the figures without parentheses around individual signs",
                );
            }
            let f = Figure {
                prefix: sign("prefix"),
                number: value(row, "digit").map(str::to_owned),
                suffix: sign("suffix"),
                extend: None,
            };
            if f.prefix.is_some() || f.number.is_some() || f.suffix.is_some() {
                figures.push(f)
            }
        }
        if figures.is_empty() {
            self.warn(n, SOURCE_REPAIRED, "Left out the empty bass figure");
            return;
        }
        let id = self.out.names.fresh("ms-bass");
        let face = self.face(n);
        let font = face.font();
        if !face.is_plain() {
            for figure in 1..=figures.len() {
                push(
                    &mut self.out.appearance.bass_figure,
                    BassFigureStyle {
                        of: id.clone(),
                        figure: figure as u32,
                        font: font.clone(),
                        color: face.color.clone(),
                        enclosure: face.enclosure.clone(),
                        ..BassFigureStyle::default()
                    },
                );
            }
        }
        self.display_side(n, &id, c.staff, false);
        push(
            &mut self.out.measures[c.bar]
                .directions
                .get_or_insert_with(Directions::default)
                .figured_bass,
            FiguredBass {
                id: Some(id),
                at: local(c.cursor.at),
                staff: self.input.staffs[c.staff].id.clone(),
                figures,
                times: None,
                of: None,
            },
        );
    }
}
