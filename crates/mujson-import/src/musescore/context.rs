use super::*;
use crate::xml::mul;
use mujson_core::Meter;

pub(super) fn signature(node: Xml<'_, '_>) -> Result<(String, Rational)> {
    let n = integer(node, "sigN")?;
    let d = integer(node, "sigD")?;
    let time = format!("{n}/{d}");
    Meter::parse(&time).map_err(|why| at(node, INVALID, why))?;
    let stretch = fraction(
        node,
        &format!(
            "{}/{}",
            value(node, "stretchN").unwrap_or("1"),
            value(node, "stretchD").unwrap_or("1")
        ),
    )?;
    if stretch <= Rational::ZERO {
        return Err(at(
            node,
            INVALID,
            "Use a positive local time signature ratio",
        ));
    }
    // MuseScore writes local / global for a staff. The cursor and
    // locations use the common beat, so convert a written note by the inverse.
    Ok((time, crate::xml::div(node, Rational::ONE, stretch)?))
}

pub(super) fn whole(node: Xml<'_, '_>, raw: &str) -> Result<Rational> {
    mul(node, fraction(node, raw)?, Rational::new(4, 1).unwrap())
}

fn clef(node: Xml<'_, '_>, kind: &str, staff: String, at_pos: Option<String>) -> Result<Clef> {
    let (base, octave) = match kind {
        "G8vb" | "G8vbp" => ("G", Some(-1)),
        "G8va" => ("G", Some(1)),
        "F8vb" => ("F", Some(-1)),
        "F8va" => ("F", Some(1)),
        "G15ma" => ("G", Some(2)),
        "F15mb" => ("F", Some(-2)),
        _ => (kind, None),
    };
    let name = match base {
        "PERC" | "PERC2" => ClefKind::Percussion,
        "G" => ClefKind::Treble,
        "F" => ClefKind::Bass,
        "C1" => ClefKind::Soprano,
        "C2" => ClefKind::MezzoSoprano,
        "C3" => ClefKind::Alto,
        "C4" => ClefKind::Tenor,
        "C5" => ClefKind::BaritoneC,
        "F3" => ClefKind::BaritoneF,
        "F5" => ClefKind::SubBass,
        "G1" => ClefKind::FrenchViolin,
        _ => {
            return Err(at(
                node,
                UNSUPPORTED_MUSESCORE_STAFF,
                format!("This staff uses a clef that cannot be read yet ({kind})"),
            ))
        }
    };
    Ok(Clef {
        name,
        staff,
        at: at_pos,
        octave,
        after_graces: None,
    })
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn initial(&mut self, decl: Xml<'a, 'i>, part: Xml<'a, 'i>, n: usize) -> Result<()> {
        let track = self.input.staffs.last().unwrap();
        if self.out.measures.is_empty() {
            self.out.measures.push(Measure::default());
        }
        let ctx = self.out.measures[0]
            .context
            .get_or_insert_with(MeasureContext::default);
        let has_header = track.bars[0]
            .descendants()
            .any(|e| e.has_tag_name("Clef") && value(e, "isHeader") == Some("1"));
        if !has_header && !track.tab {
            let kind = if track
                .kit_at(Position {
                    bar: 0,
                    at: Rational::ZERO,
                })
                .is_some()
            {
                "PERC"
            } else {
                (!self.input.sheet.concert)
                    .then(|| value(decl, "defaultTransposingClef"))
                    .flatten()
                    .or_else(|| value(decl, "defaultConcertClef"))
                    .or_else(|| value(decl, "defaultTransposingClef"))
                    .or_else(|| value(decl, "defaultClef"))
                    .or_else(|| {
                        child(part, "Instrument").and_then(|i| {
                            (!self.input.sheet.concert)
                                .then(|| value(i, "transposingClef"))
                                .flatten()
                                .or_else(|| value(i, "concertClef"))
                                .or_else(|| value(i, "transposingClef"))
                        })
                    })
                    .unwrap_or("G")
            };
            push(&mut ctx.clef, clef(decl, kind, track.id.clone(), None)?);
        }
        if n == 0 {
            if let Some(instrument) = child(part, "Instrument") {
                transpose(ctx, &track.part, instrument, None)?;
            }
        }
        Ok(())
    }

    pub(super) fn bars(&mut self) -> Result<Vec<common::positions::BarNumber>> {
        let bars = &self.input.staffs[0].bars;
        self.out.measures.resize(bars.len(), Measure::default());
        let mut meter = "4/4".to_owned();
        let mut next = 1i32;
        let mut origin = Rational::ZERO;
        let mut facts = Vec::with_capacity(bars.len());
        for (i, &node) in bars.iter().enumerate() {
            let bar = &mut self.out.measures[i];
            bar.id = Some(common::names::measure_name(i, &self.out.names));
            let mut global = None;
            let mut len = None;
            for track in &self.input.staffs {
                let cell = track.bars[i];
                if let Some(raw) = cell.attribute("len") {
                    let length = whole(cell, raw)?;
                    if len.replace(length).is_some_and(|v| v != length) {
                        return Err(at(
                            cell,
                            UNSUP,
                            "The staves give different lengths for the same measure",
                        ));
                    }
                }
                for sig in children(cell, "voice")
                    .flat_map(elements)
                    .filter(|x| x.has_tag_name("TimeSig") && value(*x, "isCourtesy") != Some("1"))
                {
                    let (time, stretch) = signature(sig)?;
                    if stretch == Rational::ONE
                        && global.replace(time.clone()).is_some_and(|x| x != time)
                    {
                        return Err(at(
                            sig,
                            UNSUP,
                            "Check the conflicting time signatures on these staves",
                        ));
                    }
                }
            }
            if i == 0 || global.is_some() {
                meter = global.unwrap_or(meter);
                bar.time = Some(meter.clone());
            }
            let nominal = Meter::parse(&meter)
                .ok()
                .and_then(|m| m.nominal_length())
                .ok_or_else(|| at(node, INVALID, "Check this time signature"))?;
            let length = len.unwrap_or(nominal);
            self.input.bar_flags.push(beats::phase(origin));
            origin = crate::xml::add(node, origin, length)?;
            self.input.lengths.push(length);
            bar.length = len.map(|x| x.to_string());
            // A section starts its own count unless the break opts out.
            // Apply this before the new section's pickup and number offset.
            let restart = i > 0
                && bars[i - 1].descendants().any(|sign| {
                    sign.has_tag_name("LayoutBreak")
                        && value(sign, "subtype") == Some("section")
                        && value(sign, "startWithMeasureOne") != Some("0")
                });
            if restart {
                next = 1;
            }
            let implicit = value(node, "irregular") == Some("1");
            let delta = number::<i32>(node, "noOffset", INVALID)?.unwrap_or(0);
            next = next
                .checked_add(delta)
                .ok_or_else(|| at(node, INVALID, "The measure number is too large"))?;
            facts.push(common::positions::BarNumber {
                short: length < nominal,
                implicit,
                unprinted: false,
                number: if restart && implicit {
                    Some(i64::from(next) - 1)
                } else {
                    (!implicit).then_some(next.into())
                },
                text: None,
                site: self.input.sites.at(node),
            });
            if !implicit {
                next = next
                    .checked_add(1)
                    .ok_or_else(|| at(node, INVALID, "The measure number is too large"))?;
            }
        }
        Ok(facts)
    }

    pub(super) fn sign(&mut self, node: Xml<'_, '_>, line: &mut rhythm::VoiceReader) -> Result<()> {
        let mut m = line.bar;
        let mut pos = line.cursor.at;
        if value(node, "isCourtesy") == Some("1") {
            return Ok(());
        }
        if pos == self.input.lengths[m] {
            m += 1;
            pos = Rational::ZERO;
        }
        if m == self.out.measures.len() {
            return Ok(());
        }
        let place = Position { bar: m, at: pos };
        if self.input.staffs[line.staff].tab && matches!(node.tag_name().name(), "Clef" | "KeySig")
        {
            return Ok(());
        }
        match node.tag_name().name() {
            "TimeSig" => self.meter_change(node, line, m),
            "KeySig" => self.key_change(node, line.staff, place),
            "Clef" => self.clef_change(node, line, place),
            "InstrumentChange" => self.instrument_change(node, line.staff, place),
            _ => Ok(()),
        }
    }

    fn meter_change(
        &mut self,
        node: Xml<'_, '_>,
        line: &mut rhythm::VoiceReader,
        m: usize,
    ) -> Result<()> {
        let track = &self.input.staffs[line.staff];
        let current = &mut self.out.measures[m];
        let ctx = current.context.get_or_insert_with(MeasureContext::default);
        let (time, stretch) = signature(node)?;
        self.carry.beat_cuts[line.staff] = beats::Cuts::read(node);
        let written = stretch != Rational::ONE || current.time.is_some();
        if written {
            if child(node, "textN").is_some() || child(node, "textD").is_some() {
                self.out.notices.push(xml::notice(
                    node,
                    MUSESCORE_PRINT_LOSS,
                    "Kept the meter without its custom numerator or denominator",
                ));
            }
            let form = time_form(node, &time);
            let grouping = self.carry.beat_cuts[line.staff]
                .as_ref()
                .and_then(|meter| meter.grouping(&time));
            if form.is_some() || grouping.is_some() {
                let scope = if stretch == Rational::ONE {
                    track.part.clone()
                } else {
                    track.id.clone()
                };
                time_style(
                    common::names::measure_name(m, &self.out.names),
                    scope,
                    form,
                    grouping,
                    &mut self.out.appearance,
                );
            }
        }
        if stretch != Rational::ONE {
            push(
                &mut ctx.time,
                Time {
                    scope: track.id.clone(),
                    time,
                },
            );
        }
        Ok(())
    }

    fn key_change(&mut self, node: Xml<'_, '_>, staff: usize, place: Position) -> Result<()> {
        let Position { bar: m, at: pos } = place;
        let track = &self.input.staffs[staff];

        let ctx = self.out.measures[m]
            .context
            .get_or_insert_with(MeasureContext::default);
        let cut = local(pos);
        if hidden(node) {
            self.warn(
                node,
                HIDDEN_KEY_CHANGE_DROPPED,
                format!(
                    "Left out a hidden key change on staff {}, measure {}",
                    staff + 1,
                    m + 1
                ),
            );
            return Ok(());
        }
        if track.kit_at(place).is_some() {
            if value(node, "concertKey")
                .or_else(|| value(node, "accidental"))
                .is_some_and(|v| v != "0")
            {
                self.warn(
                    node,
                    MUSESCORE_PRINT_LOSS,
                    "Left out the key signature on a percussion staff",
                );
            }
            return Ok(());
        }
        // Early 4.x templates store the displayed signature directly.
        let key_tag = if child(node, "concertKey").is_some() {
            "concertKey"
        } else {
            "accidental"
        };
        let fifths = number::<i32>(node, key_tag, INVALID)?.unwrap_or(0);
        if child(node, "custom").is_some() && value(node, "mode") != Some("none") {
            return Err(at(
                node,
                UNSUP,
                "This custom key signature needs individual accidentals",
            ));
        }
        if child(node, key_tag).is_none() && value(node, "mode") != Some("none") {
            return Err(at(
                node,
                INVALID,
                "Give the key signature in sharps or flats, or select no key signature",
            ));
        }
        let key = mujson_core::fifths_key(fifths).ok_or_else(|| {
            at(
                node,
                UNSUP,
                "Check the number of sharps or flats in this key",
            )
        })?;
        push(
            &mut ctx.key,
            Key {
                scope: Some(track.id.clone()),
                at: cut,
                key,
            },
        );
        Ok(())
    }

    fn clef_change(
        &mut self,
        node: Xml<'_, '_>,
        line: &rhythm::VoiceReader,
        place: Position,
    ) -> Result<()> {
        let Position { bar: m, at: pos } = place;
        let track = &self.input.staffs[line.staff];
        let (earlier, current) = self.out.measures.split_at_mut(m);
        let ctx = current[0]
            .context
            .get_or_insert_with(MeasureContext::default);
        let cut = local(pos);
        let primary = if self.input.sheet.concert {
            "concertClefType"
        } else {
            "transposingClefType"
        };
        let kind = value(node, primary)
            .or_else(|| value(node, "concertClefType"))
            .or_else(|| value(node, "transposingClefType"))
            .ok_or_else(|| at(node, INVALID, "Choose the clef for this staff"))?;
        let kind = if track.kit_at(place).is_some() {
            "PERC"
        } else {
            kind
        };
        let mut row = clef(node, kind, track.id.clone(), cut)?;
        let rows = ctx.clef.get_or_insert_with(Vec::new);
        if hidden(node) {
            let active = rows
                .iter()
                .rev()
                .chain(
                    earlier
                        .iter()
                        .rev()
                        .filter_map(|bar| bar.context.as_ref())
                        .flat_map(|ctx| ctx.clef.iter().flatten().rev()),
                )
                .find(|c| c.staff == row.staff);
            if active.is_some_and(|c| c.name == row.name && c.octave == row.octave) {
                self.warn(
                    node,
                    IGNORED_HIDDEN_NOTATION,
                    format!(
                        "Left out a repeated hidden clef on staff {}, measure {}",
                        line.staff + 1,
                        m + 1
                    ),
                );
                return Ok(());
            }
            return Err(at(node, UNSUP, "Show the hidden clef before importing"));
        }
        // A small clef before the barline can be followed by a full system header.
        if pos == Rational::ZERO
            && (m == 0 && value(node, "isHeader") != Some("1") || line.bar == m)
            && rows.iter().any(|c| {
                c.staff == track.id
                    && c.at.is_none()
                    && (m == 0 || c.name != row.name || c.octave != row.octave)
            })
        {
            row.at = Some("0".into());
        }
        if let Some(previous) = rows.iter().find(|c| c.staff == row.staff && c.at == row.at) {
            if *previous != row {
                return Err(at(node, UNSUP, "Two different clefs coincide"));
            }
        } else {
            rows.push(row);
        }
        Ok(())
    }

    fn instrument_change(
        &mut self,
        node: Xml<'_, '_>,
        staff: usize,
        place: Position,
    ) -> Result<()> {
        let Position { bar: m, at: pos } = place;
        let track = &self.input.staffs[staff];

        let ctx = self.out.measures[m]
            .context
            .get_or_insert_with(MeasureContext::default);
        let cut = local(pos);
        if let Some(inst) = child(node, "Instrument") {
            if let Some(label) = child(node, "text")
                .filter(|_| !hidden(node))
                .map(visible_text)
                .filter(|s| !s.is_empty())
            {
                if pos == Rational::ZERO && m == 0 {
                    return Err(at(
                        node,
                        UNSUP,
                        "Set this instrument name on the part at the beginning of the score",
                    ));
                }
                push(
                    &mut ctx.label,
                    Label {
                        part: track.part.clone(),
                        at: cut.clone(),
                        name: printed(&label),
                        abbreviation: None,
                    },
                );
            }
            transpose(ctx, &track.part, inst, cut)?;
        }
        Ok(())
    }
    pub(super) fn normalize_context(&mut self) {
        for bar in &mut self.out.measures {
            if let Some(ctx) = &mut bar.context {
                if let Some(intervals) = &mut ctx.transpose {
                    let mut seen = BTreeSet::new();
                    intervals.retain(|row| {
                        seen.insert((row.part.clone(), row.at.clone(), row.transpose.clone()))
                    });
                }
                if let Some(keys) = &mut ctx.key {
                    if keys.len() == self.input.staffs.len()
                        && !keys.is_empty()
                        && keys
                            .iter()
                            .all(|k| k.at == keys[0].at && k.key == keys[0].key)
                    {
                        keys.truncate(1);
                        keys[0].scope = None;
                    }
                }
                if *ctx == MeasureContext::default() {
                    bar.context = None;
                }
            }
        }
    }
}

fn time_form(node: Xml<'_, '_>, time: &str) -> Option<TimeForm> {
    if hidden(node) {
        return Some(TimeForm::Name(TimeFormName::None));
    }
    match value(node, "subtype") {
        Some("1") if time == "4/4" => Some(TimeForm::Name(TimeFormName::Common)),
        Some("2") if time == "2/2" => Some(TimeForm::Name(TimeFormName::Cut)),
        _ => None,
    }
}

fn time_style(
    of: String,
    scope: String,
    form: Option<TimeForm>,
    grouping: Option<String>,
    appearance: &mut Appearance,
) {
    let rows = appearance.time_form.get_or_insert_with(Vec::new);
    if !rows
        .iter()
        .any(|r| r.of == of && r.scope.as_ref() == Some(&scope))
    {
        rows.push(TimeFormStyle {
            of,
            scope: Some(scope),
            form,
            grouping,
            alignment: None,
            language: None,
            color: None,
            size: None,
            font: None,
        });
    }
}
fn transpose(
    ctx: &mut MeasureContext,
    part: &str,
    inst: Xml<'_, '_>,
    at_pos: Option<String>,
) -> Result<()> {
    let ds = number::<i8>(inst, "transposeDiatonic", INVALID)?.unwrap_or(0);
    let cs = number::<i8>(inst, "transposeChromatic", INVALID)?.unwrap_or(0);
    if ds != 0
        || cs != 0
        || inst
            .parent()
            .is_some_and(|n| n.has_tag_name("InstrumentChange"))
    {
        let transpose = mujson_core::Transposition::interval_name(ds.into(), cs.into())
            .map_err(|e| at(inst, INVALID, e))?;
        push(
            &mut ctx.transpose,
            Transpose {
                part: part.into(),
                at: at_pos,
                transpose,
                key_signature: None,
            },
        );
    }
    Ok(())
}
