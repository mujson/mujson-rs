//! Inscriptions on a staff. The cursor gives the printed position, even
//! for system instructions. A playback annotation never supplies missing ink.
use super::*;
use mujson_core::PrintedText;
use rhythm::VoiceReader;

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn omit_sign(&mut self, sign: Xml<'a, 'i>, staff: usize) -> bool {
        let clear = child(sign, "color").is_some_and(|ink| ink.attribute("a") == Some("0"));
        if !hidden(sign) && !clear {
            return false;
        }
        let key = (
            self.input.staffs[staff].part.clone(),
            match sign.tag_name().name() {
                "HairPin" => "hairpins",
                "Dynamic" => "dynamic marks",
                "Pedal" => "pedal marks",
                "Expression" => "expressions",
                "Tempo" => "tempo marks",
                "StaffText" | "Sticking" | "SystemText" => "text items",
                "Harmony" => "chord names",
                "Ottava" => "octave lines",
                "Lyrics" => "lyric syllables",
                "GradualTempoChange" => "tempo changes",
                "Breath" => "breath marks",
                "Fermata" => "fermatas",
                "RehearsalMark" => "rehearsal marks",
                _ => "signs",
            }
            .to_owned(),
        );
        self.pending.omitted.entry(key).or_insert((sign, 0)).1 += 1;
        true
    }

    pub(super) fn display_side(
        &mut self,
        n: Xml<'_, '_>,
        id: &str,
        staff: usize,
        show_staff: bool,
    ) {
        self.print_side(n, id, staff, false);
        if let Some(style) = self.appearance(n, id) {
            push(&mut self.out.appearance.direction, style);
        }
        let track = &self.input.staffs[staff];
        if show_staff && track.first != staff {
            push(
                &mut self.out.appearance.display_staff,
                DisplayStaff {
                    of: id.into(),
                    staff: track.id.clone(),
                },
            );
        }
    }

    pub(super) fn point_words(
        &mut self,
        n: Xml<'_, '_>,
        staff: usize,
        Position { bar: m, at: q }: Position,
        text: String,
    ) {
        if text.is_empty() {
            return;
        }
        let id = self.out.names.fresh("ms-words");
        self.display_side(n, &id, staff, false);
        push(
            &mut self.out.measures[m]
                .directions
                .get_or_insert_with(Directions::default)
                .text,
            TextDirection {
                id: Some(id),
                at: local(q),
                staff: self.input.staffs[staff].id.clone(),
                text,
                times: None,
                of: None,
            },
        );
    }
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn inscription_words(
        &mut self,
        n: Xml<'a, 'i>,
        tag: &'static str,
    ) -> Result<PrintedText> {
        let Some(run) = child(n, tag) else {
            return Ok(PrintedText::default());
        };
        let ink = self.inscription_text(n, run)?;
        if ink.is_empty() && child(run, "sym").is_some() {
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                "This run contains no printable glyph",
            );
        }
        Ok(ink)
    }

    pub(super) fn inscription(&mut self, n: Xml<'a, 'i>, c: &VoiceReader) -> Result<()> {
        if self.omit_sign(n, c.staff) {
            if n.has_tag_name("Tempo") && child(n, "tempo").is_some() {
                self.unprinted_rate(n, c.staff);
            }
            return Ok(());
        }
        match n.tag_name().name() {
            "Harmony" => self.harmony(n, c),
            "FiguredBass" => self.figures(n, c),
            "Symbol" => return self.symbol(n, c),
            _ => {
                let text = self.inscription_words(n, "text")?;
                if text.is_empty() {
                    if n.has_tag_name("Tempo") && child(n, "tempo").is_some() {
                        self.unprinted_rate(n, c.staff);
                    }
                    self.warn(
                        n,
                        MUSESCORE_PRINT_LOSS,
                        "Left out a marking with no printed words",
                    );
                } else if n.has_tag_name("RehearsalMark") {
                    let id = self.out.names.fresh("ms-rehearsal");
                    self.display_side(n, &id, c.staff, true);
                    push(
                        &mut self.out.measures[c.bar]
                            .directions
                            .get_or_insert_with(Directions::default)
                            .rehearsal,
                        Rehearsal {
                            id: Some(id),
                            at: local(c.cursor.at),
                            text: text.to_string(),
                            times: None,
                            of: None,
                        },
                    );
                } else {
                    self.words(n, c, text)?;
                }
            }
        }
        Ok(())
    }

    fn unprinted_rate(&mut self, n: Xml<'a, 'i>, staff: usize) {
        let key = (
            self.input.staffs[staff].part.clone(),
            "playback tempo settings without a printed rate".to_owned(),
        );
        self.pending.omitted.entry(key).or_insert((n, 0)).1 += 1;
    }

    fn words(&mut self, n: Xml<'a, 'i>, c: &VoiceReader, text: PrintedText) -> Result<()> {
        let raw = visible_text(child(n, "text").unwrap_or(n));
        if self.printed_control(n, c, &raw, &text) {
            return Ok(());
        }
        if let Some(mut mark) = metronome::read(&text, c.cursor.at) {
            let id = self.out.names.fresh("ms-tempo");
            self.display_side(n, &id, c.staff, true);
            mark.id = Some(id);
            push(
                &mut self.out.measures[c.bar]
                    .directions
                    .get_or_insert_with(Directions::default)
                    .tempo,
                mark,
            );
            return Ok(());
        }
        if n.has_tag_name("Tempo") && child(n, "tempo").is_some() {
            self.unprinted_rate(n, c.staff);
        }
        // A words run may quote a dynamic glyph (e.g. "plus p encore").
        // Like MusicXML words, it does not set a second level at this cut.
        if crate::common::words::soft_pedal(&raw) {
            self.warn(
                n,
                MUSESCORE_WORDS_CANDIDATE,
                "These words may call for the soft pedal. Kept them as text",
            );
        }
        if let Some(candidate) =
            crate::common::words::timing(&crate::common::words::normalize(&raw))
        {
            let meaning = crate::common::words::timing_description(candidate);
            self.warn(
                n,
                MUSESCORE_WORDS_CANDIDATE,
                format!(
                    "The printed words {raw:?} may indicate {meaning}. Kept the words for review"
                ),
            );
        }
        self.point_words(n, c.staff, c.position(), text.to_string());
        Ok(())
    }

    fn symbol(&mut self, n: Xml<'a, 'i>, c: &VoiceReader) -> Result<()> {
        let name = value(n, "name").unwrap_or_default();
        if matches!(name, "segno" | "coda" | "codaSquare" | "segnoSerpent1") {
            self.glyph_control(n, c, name);
        } else if let Some(g) = mujson_core::printed_glyph(name) {
            let mut text = PrintedText::default();
            text.push_glyph(g);
            if matches!(
                name,
                "keyboardPedalPed" | "keyboardPedalUp" | "keyboardPedalSost"
            ) {
                self.warn(
                    n,
                    MUSESCORE_PRINT_LOSS,
                    "Kept the isolated pedal glyph without assuming a pedal duration",
                );
            }
            if let (Some(level), custom) = crate::common::dynamics::score_text(&text) {
                return self.level(n, c, c.position(), level, custom);
            }
            self.point_words(n, c.staff, c.position(), text.to_string());
        } else {
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                format!("Left out the unattached symbol {name:?} with no printable form"),
            );
        }
        Ok(())
    }

    pub(super) fn attached_symbols(&mut self, host: Xml<'a, 'i>, c: &VoiceReader) -> Result<()> {
        for n in children(host, "Symbol") {
            if marks::head_symbol(n).is_none() && !self.omit_sign(n, c.staff) {
                self.symbol(n, c)?;
            }
        }
        Ok(())
    }

    pub(super) fn text_line(
        &mut self,
        host: Xml<'a, 'i>,
        n: Xml<'a, 'i>,
        c: &VoiceReader,
    ) -> Result<()> {
        let from = c.position();
        let opening = self.inscription_words(n, "beginText")?;
        let label = opening.to_string();
        let end = self.inscription_words(n, "endText")?.to_string();
        if self.printed_control(n, c, &label, &opening) {
            return Ok(());
        }
        let Ok(to) = self.line_end(host, c.position()) else {
            self.point_words(n, c.staff, from, label);
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                "Left out the line and any closing words because its end is missing or out of range",
            );
            return Ok(());
        };
        if value(n, "lineVisible") == Some("0") {
            self.point_words(n, c.staff, from, label);
        } else {
            self.print_line(n, c, from, to, label);
        }
        self.point_words(child(n, "endText").unwrap_or(n), c.staff, to, end);
        if let Some(run) = child(n, "continueText").filter(|run| !visible_text(*run).is_empty()) {
            self.warn(
                n,
                IGNORED_MUSESCORE_LAYOUT,
                format!(
                    "Left out the words {:?} at a system break",
                    visible_text(run)
                ),
            );
        }
        Ok(())
    }
}
impl Reader<'_, '_> {
    pub(super) fn frame_notices(&mut self, source: Xml<'_, '_>) {
        // A box between systems has no beat. Putting its verse in the
        // previous or next bar would give it a musical address it never had.
        for staff in children(source, "Staff") {
            let mut bar = 0;
            for item in elements(staff) {
                if item.has_tag_name("Measure") {
                    bar += 1;
                    continue;
                }
                if bar == 0 || !matches!(item.tag_name().name(), "VBox" | "TBox" | "HBox") {
                    continue;
                }
                for row in children(item, "Text").filter(|r| !hidden(*r)) {
                    if let Some(ink) = child(row, "text")
                        .map(visible_text)
                        .filter(|s| !s.is_empty())
                    {
                        let sample: String = ink.chars().take(40).collect();
                        self.warn(row, MUSESCORE_PRINT_LOSS,
                            format!("Omitted the text frame after measure {bar} ({sample:?}). It has no beat in the score"),
                        );
                    }
                }
            }
        }
    }
}
