use super::*;
use mujson_core::interop::mark_from_glyph;
use rhythm::VoiceReader;

pub(super) fn glyph<'a>(n: Xml<'a, '_>) -> &'a str {
    value(n, "subtype")
        .or_else(|| value(n, "symbol"))
        .or_else(|| value(n, "name"))
        .unwrap_or("")
}

// MuseScore exports these ligatures as separate instructions. The
// detached legato sign is itself one mark, including in the three-way sign.
fn compound(raw: &str) -> &'static [MarkKind] {
    use MarkKind::*;
    match raw.trim_end_matches("Above").trim_end_matches("Below") {
        "articAccentStaccato" => &[Staccato, Accent],
        "articMarcatoStaccato" => &[Staccato, StrongAccent],
        "articMarcatoTenuto" => &[Tenuto, StrongAccent],
        "articTenutoAccent" => &[Tenuto, Accent],
        "articSoftAccentStaccato" => &[Staccato, SoftAccent],
        "articSoftAccentTenuto" => &[Tenuto, SoftAccent],
        "articSoftAccentTenutoStaccato" => &[DetachedLegato, SoftAccent],
        "articStressAccent" => &[Stress, Accent],
        _ => &[],
    }
}

pub(super) fn head_symbol(n: Xml<'_, '_>) -> Option<MarkKind> {
    if !n.parent().is_some_and(|p| p.has_tag_name("Note")) {
        return None;
    }
    let raw = value(n, "name")?;
    if !raw.starts_with("artic") && !raw.starts_with("fermata") {
        return None;
    }
    mark_from_glyph(raw).map(|g| g.mark).map(|mark| mark.kind())
}

pub(super) fn printed_mark(n: Xml<'_, '_>) -> Result<Mark> {
    let raw = glyph(n);
    if let Some(bow) = raw.strip_suffix("Turned").and_then(mark_from_glyph) {
        return Ok(bow.mark);
    }
    if n.has_tag_name("Ornament") || raw.starts_with("ornament") || n.has_tag_name("Trill") {
        return super::ornaments::ornament(n, super::ornaments::kind(n, raw)?);
    }
    mark_from_glyph(raw).map(|g| g.mark).ok_or_else(|| {
        at(
            n,
            UNSUP,
            format!("Check this articulation or ornament ({raw})"),
        )
    })
}

pub(super) fn attach(marks: &mut Option<Vec<Mark>>, mark: Mark) {
    if marks
        .as_ref()
        .is_none_or(|ms| ms.iter().all(|m| m.kind() != mark.kind()))
    {
        push(marks, mark);
    }
}

impl Reader<'_, '_> {
    fn ornament_style(&mut self, host: Xml<'_, '_>, id: &mut Option<String>, kind: MarkKind) {
        for n in children(host, "Accidental").filter(|n| !hidden(*n)) {
            let Some(p) = lines::side(value(n, "placement")) else {
                continue;
            };
            let aux = if p == Placement::Above {
                AuxiliarySide::Upper
            } else {
                AuxiliarySide::Lower
            };
            let of = id
                .get_or_insert_with(|| self.out.names.fresh("ms-ornament"))
                .clone();
            let mut style = OrnamentAccidentalStyle::new(of, kind, aux);
            style.placement = Some(p);
            push(&mut self.out.appearance.ornament_accidental, style);
        }
    }

    pub(super) fn style_mark(
        &mut self,
        sign: Xml<'_, '_>,
        id: &mut Option<String>,
        kind: MarkKind,
    ) {
        // The palette glyph names the automatic variant. A staff anchor
        // of 0 or 1 fixes the printed side; an explicit direction wins.
        let side = lines::side(
            value(sign, "up")
                .or_else(|| value(sign, "placement"))
                .or_else(|| value(sign, "direction")),
        );
        let placement = side.or_else(|| match value(sign, "anchor") {
            Some("0") => Some(Placement::Above),
            Some("1") => Some(Placement::Below),
            _ => None,
        });
        self.mark_side(placement, id, kind, alternate(sign));
    }

    pub(super) fn mark_side(
        &mut self,
        side: Option<Placement>,
        id: &mut Option<String>,
        kind: MarkKind,
        alternate: Option<&str>,
    ) {
        if side.is_none() && alternate.is_none() {
            return;
        }
        let name = id
            .get_or_insert_with(|| self.out.names.fresh("ms-mark"))
            .clone();
        let mut style = MarkStyle::new(name, kind);
        // A non-default form that exists on one side only is itself a
        // choice of that side. Ordinary Above/Below palette names are automatic.
        style.placement = side.or_else(|| alternate.and_then(mark_from_glyph).and_then(|g| g.side));
        style.smufl = alternate.map(str::to_owned);
        push(&mut self.out.appearance.mark, style);
    }
}

pub(super) fn alternate(sign: Xml<'_, '_>) -> Option<&'static str> {
    mark_from_glyph(glyph(sign)).and_then(|g| g.smufl)
}

fn chord_mark(
    reader: &mut Reader<'_, '_>,
    sign: Xml<'_, '_>,
    head: &mut Head,
    one: bool,
    group: &mut Option<Vec<Mark>>,
) -> Result<()> {
    let raw = glyph(sign);
    if raw.ends_with("Turned") || raw == "brassMuteOpen" || raw.starts_with("articStressAccent") {
        reader.warn(
            sign,
            SOURCE_REPAIRED,
            format!("Kept the meaning of {raw} without its special palette form"),
        );
    }
    let parts = compound(raw);
    if !parts.is_empty() {
        for &kind in parts {
            let mark = Mark::Bare(kind);
            reader.style_mark(sign, &mut head.id, kind);
            attach(if one { &mut head.marks } else { group }, mark);
        }
        return Ok(());
    }
    let mark = if raw.starts_with("articMarcato") {
        let down = match value(sign, "direction") {
            Some("down") => true,
            Some("up") => false,
            _ => raw.ends_with("Below") && value(sign, "direction").is_none(),
        };
        Mark::Bare(if down {
            MarkKind::StrongAccentDown
        } else {
            MarkKind::StrongAccent
        })
    } else {
        printed_mark(sign)?
    };
    let kind = mark.kind();
    if sign.has_tag_name("Ornament") {
        reader.ornament_style(sign, &mut head.id, kind);
    }
    reader.style_mark(sign, &mut head.id, kind);
    if one || sign.has_tag_name("Ornament") {
        attach(&mut head.marks, mark)
    } else {
        attach(group, mark)
    }
    Ok(())
}

impl<'a, 'i: 'a> VoiceReader<'_, 'a, 'i> {
    pub(super) fn head_signs(
        &self,
        reader: &mut Reader<'a, 'i>,
        note: Xml<'a, 'i>,
        place: ties::Place,
        h: &mut Head,
        drum: bool,
    ) -> Result<()> {
        reader
            .carry
            .curves
            .record(note, place, &mut h.id, &reader.out.names)?;
        for sign in elements(note).filter(|n| n.has_tag_name("Accidental") || !hidden(*n)) {
            match sign.tag_name().name() {
                // On tablature the pitch spelling is for playback, only the fret is printed.
                "Accidental" if reader.input.staffs[self.staff].tab => (),
                "Accidental" if drum => {
                    if !hidden(sign) {
                        reader.warn(
                            sign,
                            MUSESCORE_PRINT_LOSS,
                            "Left out an accidental on an unpitched drum",
                        );
                    }
                }
                "Accidental" => super::accidentals::observe(reader, sign, h),
                "LaissezVib" => {
                    attach(&mut h.marks, Mark::Bare(MarkKind::LetRing));
                    reader.style_mark(sign, &mut h.id, MarkKind::LetRing);
                }
                "Fingering" => super::fingering::finger(reader, sign, h),
                _ => (),
            }
        }
        Ok(())
    }

    fn arpeggio_target(
        &self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        first: &mut Head,
    ) -> Result<()> {
        if first.note != "rest"
            && reader
                .pending
                .arps
                .iter()
                .rev()
                .take_while(|r| r.bar == self.bar)
                .any(|r| r.beat == self.cursor.at && r.staff < self.staff)
        {
            reader
                .pending
                .columns
                .entry((self.staff, self.bar, self.cursor.at))
                .or_default()
                .push((
                    integer(
                        child(node, "Note")
                            .ok_or_else(|| at(node, INVALID, "This chord needs a head"))?,
                        "pitch",
                    )?,
                    name(first, &reader.out.names),
                ));
        }
        Ok(())
    }

    pub(super) fn event_signs(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        heads: &mut [Head],
        grace: Option<i32>,
    ) -> Result<Option<Vec<Mark>>> {
        let here = self.place(0, grace);
        reader.attached_symbols(node, self)?;
        for note in children(node, "Note").filter(|n| !hidden(*n)) {
            reader.attached_symbols(note, self)?;
        }
        let mut group = None;
        let (first, others) = heads.split_first_mut().expect("printable item");
        if grace.is_none() {
            self.arpeggio_target(reader, node, first)?;
        }
        reader
            .carry
            .curves
            .record(node, here, &mut first.id, &reader.out.names)?;
        for glyph in children(node, "Note")
            .filter(|n| !hidden(*n))
            .flat_map(|n| children(n, "Symbol"))
            .filter(|n| !hidden(*n))
        {
            if let Some(kind) = head_symbol(glyph) {
                let marks = if others.is_empty() {
                    &mut first.marks
                } else {
                    &mut group
                };
                attach(marks, Mark::Bare(kind));
                reader.style_mark(glyph, &mut first.id, kind);
            }
        }
        let copies = self
            .copies
            .chords
            .remove(&node.range().start)
            .unwrap_or_default();
        for (host, place) in &copies {
            reader
                .carry
                .curves
                .record(*host, *place, &mut first.id, &reader.out.names)?;
        }
        let mut staccato = false;
        let dots = copies
            .into_iter()
            .flat_map(|(host, _)| children(host, "Articulation"))
            .filter(|n| hidden_notes::printed_attack(*n));
        let signs = elements(node).chain(dots);
        for sign in signs.filter(|n| !hidden(*n)) {
            match sign.tag_name().name() {
                "Articulation" | "Ornament" | "Fermata" | "Breath" => {
                    if hidden_notes::printed_attack(sign) && std::mem::replace(&mut staccato, true)
                    {
                        continue;
                    }
                    chord_mark(reader, sign, first, others.is_empty(), &mut group)?;
                }
                "TremoloSingleChord" => single(reader, sign, first)?,
                "Arpeggio" => {
                    let bottom = name(first, &reader.out.names);
                    let top = others
                        .last_mut()
                        .map_or_else(|| bottom.clone(), |h| name(h, &reader.out.names));
                    reader.pending.arps.push(arpeggios::Roll {
                        sign,
                        voice: self.voice,
                        staff: self.staff,
                        bar: self.bar,
                        beat: self.cursor.at,
                        bottom,
                        top,
                    });
                }
                "ChordLine" => attach(
                    if others.is_empty() {
                        &mut first.marks
                    } else {
                        &mut group
                    },
                    Mark::Bare(match value(sign, "subtype") {
                        Some("1") => MarkKind::Falloff,
                        Some("2") => MarkKind::Doit,
                        Some("3") => MarkKind::Plop,
                        Some("4") => MarkKind::Scoop,
                        _ => return Err(at(sign, UNSUP, "Check this chord line")),
                    }),
                ),
                _ => (),
            }
        }
        if grace.is_none() {
            for (m, place, alternate) in self.pending.drain(..) {
                reader.mark_side(place, &mut first.id, m.kind(), alternate);
                if others.is_empty() || m.kind() == MarkKind::Trill {
                    attach(&mut first.marks, m)
                } else {
                    attach(&mut group, m)
                }
            }
        }
        Ok(group)
    }
}

pub(super) fn name(head: &mut Head, names: &SourceNames<'_>) -> String {
    note_id(&mut head.id, names)
}

pub(super) fn note_id(id: &mut Option<String>, names: &SourceNames<'_>) -> String {
    id.get_or_insert_with(|| names.fresh("ms-note")).clone()
}

fn single(reader: &mut Reader<'_, '_>, sign: Xml<'_, '_>, head: &mut Head) -> Result<()> {
    let slashes = match value(sign, "subtype") {
        Some("r8") => 1,
        Some("r16") => 2,
        Some("r32") => 3,
        Some("r64") => 4,
        _ => {
            return Err(at(
                sign,
                UNSUP,
                "Check the number of strokes on this measured tremolo",
            ))
        }
    };
    push(
        &mut reader.out.signs.tremolo,
        Tremolo {
            id: None,
            from: name(head, &reader.out.names),
            to: None,
            slashes,
        },
    );
    Ok(())
}
