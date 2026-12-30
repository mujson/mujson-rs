//! Signs at a measure boundary and inscriptions at a voice cursor.
use super::*;
use crate::common::words::{inscription_rule, Navigation};
use common::navigation::{self, Control, EndingClaim, Section};
use rhythm::VoiceReader;

fn control<'a, 'i>(
    node: Xml<'a, 'i>,
    pos: common::Position,
    kind: Navigation,
    inscription: Option<String>,
) -> Control<'a, 'i> {
    Control {
        pos,
        node,
        ink: None,
        kind,
        value: "",
        inscription,
        passes: None,
        display_staff: None,
        ordinal: 0,
        source_id: None,
    }
}

fn glyph(name: &str) -> Option<Navigation> {
    match name {
        "segno" | "segnoSerpent1" => Some(Navigation::Segno),
        "coda" | "codaSquare" => Some(Navigation::Coda),
        _ => None,
    }
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn printed_control(
        &mut self,
        n: Xml<'a, 'i>,
        c: &VoiceReader,
        raw: &str,
        text: &mujson_core::PrintedText,
    ) -> bool {
        let label = text.to_string();
        let kind =
            inscription_rule(raw).or_else(|| glyph(label.strip_prefix("${")?.strip_suffix('}')?));
        let Some(kind) = kind else { return false };
        self.pending.controls.push(control(
            n,
            common::Position {
                bar: c.bar,
                at: c.cursor.at,
            },
            kind,
            Some(label),
        ));
        true
    }

    pub(super) fn glyph_control(&mut self, n: Xml<'a, 'i>, c: &VoiceReader, name: &str) {
        if let Some(kind) = glyph(name) {
            self.pending.controls.push(control(
                n,
                common::Position {
                    bar: c.bar,
                    at: c.cursor.at,
                },
                kind,
                Some(format!("${{{name}}}")),
            ));
        }
    }

    fn instruction(&mut self, n: Xml<'a, 'i>, bar: usize) -> Result<()> {
        if hidden(n) {
            self.warn(
                n,
                IGNORED_HIDDEN_NOTATION,
                "Left out an unprinted navigation instruction",
            );
            return Ok(());
        }
        let ink = self.inscription_words(n, "text")?;
        let label = ink.to_string();
        let raw = child(n, "text").map(visible_text).unwrap_or_default();
        let symbol = child(n, "text")
            .and_then(|r| value(r, "sym"))
            .and_then(glyph);
        let kind = instruction_kind(n, &raw, &label, symbol);
        let Some(kind) = kind else {
            if !label.is_empty() {
                self.point_words(
                    n,
                    0,
                    Position {
                        bar,
                        at: self.input.lengths[bar],
                    },
                    label,
                );
            }
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                "Kept only the printed instruction. Its words do not identify a jump",
            );
            return Ok(());
        };
        let at = if kind.target() {
            Rational::ZERO
        } else {
            self.input.lengths[bar]
        };
        if n.has_tag_name("Jump") {
            let destination = value(n, "jumpTo");
            let expected = match kind {
                Navigation::DaCapo => "start",
                Navigation::DalSegno => "segno",
                _ => "",
            };
            let printed = raw.to_lowercase();
            let exit = if printed.contains("fine") {
                "fine"
            } else if printed.contains("coda") {
                "coda"
            } else {
                "end"
            };
            let resume = value(n, "continueAt").unwrap_or_default();
            if destination != Some(expected)
                || matches!(value(n, "playRepeats"), Some("1" | "true"))
                || value(n, "playUntil").is_some_and(|s| s != exit)
                || (exit == "coda" && resume != "codab")
                || (exit != "coda" && !resume.is_empty())
            {
                self.warn(n,SOURCE_REPAIRED,"Used the printed jump. Check the different playback settings for its return and exit");
            }
        }
        if matches!(kind, Navigation::Segno | Navigation::Coda) && symbol.is_none() {
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                "Kept this named target as printed words. Its playback label is not a printed sign",
            );
        }
        if label.is_empty() {
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                "Left out the navigation instruction that has no printed sign",
            );
            return Ok(());
        }
        let inscription = Some(label);
        self.pending
            .controls
            .push(control(n, common::Position { bar, at }, kind, inscription));
        Ok(())
    }

    fn bracket(&mut self, node: Xml<'a, 'i>, start: usize) -> Result<EndingClaim<'a, 'i>> {
        let source =
            child(node, "Volta").ok_or_else(|| at(node, INVALID, "Check this ending bracket"))?;
        let Position { bar, at: beat } = self.line_end(
            node,
            Position {
                bar: start,
                at: Rational::ZERO,
            },
        )?;
        // A bracket can stop at an attack within its last measure.
        // Like the export, keep the full measure containing that cut.
        let end = bar;
        if beat != self.input.lengths[bar] {
            self.warn(
                node,
                SOURCE_REPAIRED,
                format!("Extended the ending to the end of measure {}", bar + 1),
            );
        }
        let label = value(source, "endings")
            .ok_or_else(|| at(source, INVALID, "Give the pass numbers of the ending"))?;
        let times = label
            .split(',')
            .map(|s| {
                s.trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|v| *v != 0)
                    .ok_or_else(|| at(source, INVALID, "Give the pass numbers of the ending"))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut distinct = BTreeSet::new();
        if times.iter().any(|t| !distinct.insert(*t)) {
            return Err(at(
                source,
                INVALID_ROUTE_PASSES,
                "Give each ending a distinct set of passes",
            ));
        }
        Ok(EndingClaim {
            start,
            end,
            times,
            source,
            finish: None,
        })
    }

    fn regions(&mut self) -> Result<(Vec<Section<'a, 'i>>, Vec<EndingClaim<'a, 'i>>)> {
        let mut sections = vec![];
        let mut endings = BTreeMap::new();
        let mut implicit = 0;
        let mut stack = vec![];
        for bar in 0..self.out.measures.len() {
            let cell = self.input.staffs[0].bars[bar];
            if let Some(sign) = child(cell, "startRepeat") {
                stack.push((bar, sign));
            }
            if let Some(sign) = child(cell, "endRepeat") {
                let begin = stack.pop();
                let rounds = number::<u32>(cell, "endRepeat", INVALID)?
                    .unwrap_or(mujson_core::DEFAULT_REPEAT_ROUNDS);
                if rounds == 0 {
                    return Err(at(sign, INVALID, "Give a positive repeat count"));
                }
                if !stack.is_empty() {
                    self.warn(
                        sign,
                        NESTED_REPEATS,
                        "This inner repeat plays on each pass through the outer repeat",
                    );
                }
                sections.push(Section {
                    start: begin.map_or(implicit, |b| b.0),
                    end: bar,
                    rounds,
                    counted: sign.text().is_some(),
                    source: sign,
                    print_start: begin.is_some(),
                    replaced: false,
                    endings: vec![],
                });
                implicit = bar + 1;
            }
            if self.input.staffs.iter().any(|track| {
                track.bars[bar].descendants().any(|n| {
                    n.has_tag_name("LayoutBreak") && value(n, "subtype") == Some("section")
                })
            }) {
                implicit = bar + 1;
            }
            self.instructions(bar, &mut endings)?;
        }
        if let Some((_, n)) = stack.pop() {
            return Err(at(
                n,
                INVALID,
                "No repeat sign ends this repeat. Add the end or remove this start",
            ));
        }
        // A hidden part copy can share its passes with a printed
        // bracket on another staff. Check the combined claims.
        for ending in endings.values() {
            if hidden(ending.source) {
                return Err(at(ending.source, UNSUP, navigation::UNPRINTED_ENDING));
            }
        }
        Ok((sections, endings.into_values().collect()))
    }

    fn instructions(
        &mut self,
        bar: usize,
        endings: &mut BTreeMap<(usize, usize), EndingClaim<'a, 'i>>,
    ) -> Result<()> {
        // The score repeat belongs to the measure. An individual
        // bracket or instruction can be anchored to any staff.
        for track in 0..self.input.staffs.len() {
            let measure = self.input.staffs[track].bars[bar];
            for n in measure.descendants().filter(Node::is_element) {
                match n.tag_name().name() {
                    "Marker" | "Jump" => self.instruction(n, bar)?,
                    "Spanner"
                        if n.attribute("type") == Some("Volta") && child(n, "next").is_some() =>
                    {
                        let claim = self.bracket(n, bar)?;
                        let key = (claim.start, claim.end);
                        if let Some(old) = endings.get(&key) {
                            if old.times != claim.times {
                                return Err(at(
                                    n,
                                    INVALID_ROUTE_PASSES,
                                    "Two brackets over these measures name different passes",
                                ));
                            }
                            if !hidden(old.source) {
                                continue;
                            }
                        }
                        endings.insert(key, claim);
                    }
                    _ => (),
                }
            }
        }
        Ok(())
    }

    pub(super) fn read_routes(&mut self) -> Result<Option<Routes>> {
        let (mut ranges, endings) = self.regions()?;
        // Two is the ordinary repeat barline. With numbered endings
        // the pass set supplies the count, as for an uncounted barline.
        for region in &mut ranges {
            region.counted = region.rounds != mujson_core::DEFAULT_REPEAT_ROUNDS;
        }
        navigation::attach_endings(|_, index| (index + 1).to_string(), endings, &mut ranges)?;
        navigation::align(INVALID, &mut ranges)?;
        let mut routes = Routes::default();
        let mut plan = navigation::Plan {
            last_pass: "A repeat goes back at this jump. Took the jump after the last pass",
            wrong_pass: "Check on which passes the jump is taken",
            exit_code: UNSUP,
            exit_help: "Check the printed return and its exit",
            measures: &mut self.out.measures,
            appearance: &mut self.out.appearance,
            origins: &mut self.out.origins,
            notices: &mut self.out.notices,
        };
        let mut signs = BTreeMap::new();
        for section in ranges.into_iter().filter(|s| !s.replaced) {
            signs.insert((section.end, section.source.range().start), None);
            navigation::emit_repeat(
                section,
                &mut routes,
                &mut plan,
                &self.out.names,
                None,
                |v, id, look| {
                    ending_style(v, id, look, &self.input.sheet, &self.pending.text_faces)
                },
            )?;
        }
        let mut controls = std::mem::take(&mut self.pending.controls);
        controls.sort_by_key(|r| (r.pos, r.node.range().start));
        let mut unique = BTreeSet::new();
        controls.retain(|row| unique.insert((row.pos, row.kind, row.inscription.clone())));
        for (index, row) in controls.iter().enumerate() {
            signs.insert((row.pos.bar, row.node.range().start), Some(index));
        }
        for (i, key) in signs.into_values().enumerate() {
            if let Some(index) = key {
                controls[index].ordinal = i + 1;
            }
        }
        navigation::resolve(
            &controls,
            &self.input.lengths,
            &self.out.names,
            &mut plan,
            routes,
            |row, id| {
                let face = self.input.sheet.face(row.node, &self.pending.text_faces);
                let placement =
                    placement::stated(row.node).or(face.side.filter(|s| *s != Placement::Above));
                let font = face.font();
                Ok(
                    (placement.is_some() || font.is_some() || face.color.is_some()).then_some(
                        RouteSignStyle {
                            of: id,
                            placement,
                            font,
                            color: face.color,
                            alignment: None,
                            enclosure: face.enclosure,
                            language: None,
                            smufl: None,
                            size: None,
                        },
                    ),
                )
            },
        )
    }
}

fn ending_style(
    ending: &EndingClaim<'_, '_>,
    of: &str,
    look: &mut Appearance,
    sheet: &typeface::Sheet,
    runs: &BTreeMap<usize, typeface::Face>,
) -> Result<Option<String>> {
    let source = ending.source;
    let label = value(source, "beginText").map(str::to_owned);

    let face = sheet.face(source, runs);
    let font = face.font();
    let hook = match value(source, "endHookType") {
        Some("1" | "hook90") => LineEnd::Down,
        _ => LineEnd::None,
    };
    push(
        &mut look.ending,
        EndingStyle {
            of: of.to_owned(),
            line_end: Some(hook),
            print_bracket: None,
            print_label: label.is_none().then_some(false),
            enclosure: face.enclosure,
            alignment: None,
            language: None,
            placement: placement::stated(source).or(face.side.filter(|s| *s != Placement::Above)),
            color: face.color,
            size: None,
            font,
        },
    );
    Ok(label)
}

fn instruction_kind(
    n: Xml<'_, '_>,
    raw: &str,
    label: &str,
    symbol: Option<Navigation>,
) -> Option<Navigation> {
    if let Some(kind) = inscription_rule(raw) {
        return Some(kind);
    }
    // A font change can leave an additional sign in the private use
    // area after the command. The inscription retains the glyph.
    let words = child(n, "text")?
        .children()
        .filter(Node::is_text)
        .filter_map(|t| t.text())
        .collect::<String>();
    let letters = words
        .trim_end()
        .trim_end_matches(|c| matches!(c, '\u{e000}'..='\u{f8ff}'));
    if let Some(kind) = inscription_rule(letters) {
        return Some(kind);
    }
    if n.has_tag_name("Jump") {
        return None;
    }
    // A custom heading is a target, never a command solely because
    // it has a playback label. Standard coda signs face both ways.
    match value(n, "markerType").or_else(|| value(n, "label")) {
        Some("coda" | "tocoda") if symbol == Some(Navigation::Coda) => Some(Navigation::ToCoda),
        Some("codab" | "varcoda" | "codetta") if symbol.is_none() && !label.is_empty() => {
            Some(Navigation::Coda)
        }
        _ => symbol,
    }
}
