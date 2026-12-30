use super::*;
use rhythm::VoiceReader;

pub(super) struct Shift {
    to: Position,
    semitones: i32,
}

pub(super) fn side(raw: Option<&str>) -> Option<Placement> {
    match raw {
        Some("up" | "above") => Some(Placement::Above),
        Some("down" | "below") => Some(Placement::Below),
        _ => None,
    }
}

impl Reader<'_, '_> {
    pub(super) fn print_hooks(&mut self, n: Xml<'_, '_>, id: &str) {
        for (end, kind, height) in [
            (SpanEndpoint::Start, "beginHookType", "beginHookHeight"),
            (SpanEndpoint::End, "endHookType", "endHookHeight"),
        ] {
            let Some(shape) = value(n, kind) else {
                continue;
            };
            let hook = match shape {
                "1" | "2" if value(n, height).is_some_and(|h| h.starts_with('-')) => LineEnd::Up,
                "1" | "2" => LineEnd::Down,
                "3" => LineEnd::Both,
                _ => continue,
            };
            push(
                &mut self.out.appearance.span_end,
                SpanEndStyle {
                    of: id.into(),
                    end,
                    color: None,
                    size: None,
                    line_end: Some(hook),
                },
            );
        }
    }

    pub(super) fn address(&mut self, pos: Position) -> String {
        pos.address(&mut self.out.measures, &self.out.names)
    }

    pub(super) fn line_end(&self, node: Xml<'_, '_>, start: Position) -> Result<Position> {
        let Position { bar, at: beat } = start;
        let loc = child(node, "next")
            .and_then(|n| child(n, "location"))
            .ok_or_else(|| at(node, UNSUP, "Check where this line ends"))?;
        if value(loc, "staves").is_some_and(|s| s != "0")
            && node.attribute("type") == Some("Ottava")
        {
            return Err(at(loc, UNSUP, "An octave line must stay on the same staff"));
        }
        let delta = number::<i32>(loc, "measures", INVALID)?.unwrap_or(0);
        let mut m = bar
            .checked_add_signed(delta as isize)
            .ok_or_else(|| at(node, INVALID, "This line ends before the score"))?;
        let mut q = xml::add(
            loc,
            beat,
            context::whole(loc, value(loc, "fractions").unwrap_or("0"))?,
        )?;
        while m > 0 && m <= self.input.lengths.len() && q < Rational::ZERO {
            m -= 1;
            q = xml::add(loc, q, self.input.lengths[m])?;
        }
        while m < self.out.measures.len() && q > self.input.lengths[m] {
            q = xml::sub(loc, q, self.input.lengths[m])?;
            m += 1;
        }
        if m == self.input.lengths.len() && q == Rational::ZERO && m > 0 {
            m -= 1;
            q = self.input.lengths[m];
        }
        if m >= self.input.lengths.len()
            || q < Rational::ZERO
            || (Position { bar: m, at: q }) <= start
        {
            return Err(at(node, UNSUP, "Check the end of the line"));
        }
        // The end immediately before a bar is on the left of the cut.
        // Do not move a start across a route boundary.
        if q == Rational::ZERO && m > bar {
            return Ok(Position {
                bar: m - 1,
                at: self.input.lengths[m - 1],
            });
        }
        Ok(Position { bar: m, at: q })
    }

    pub(super) fn octave(&self, staff: usize, pos: Position) -> i32 {
        self.carry
            .octaves
            .range(..=(staff, pos))
            .next_back()
            .filter(|((s, _), line)| *s == staff && pos < line.to)
            .map_or(0, |(_, line)| line.semitones)
    }

    pub(super) fn octave_line(
        &mut self,
        node: Xml<'_, '_>,
        staff: usize,
        from: Position,
    ) -> Result<()> {
        let Some(sign) = child(node, "Ottava") else {
            return Ok(());
        };
        let (label, semitones) = match value(sign, "subtype") {
            Some("8va") => ("8va", 12),
            Some("8vb") => ("8vb", -12),
            Some("15ma") => ("15ma", 24),
            Some("15mb") => ("15mb", -24),
            Some("22ma") => ("22ma", 36),
            Some("22mb") => ("22mb", -36),
            _ => {
                return Err(at(
                    sign,
                    UNSUP,
                    "Check the direction and size of this octave line",
                ))
            }
        };

        if child(node, "next")
            .and_then(|next| child(next, "location"))
            .is_some_and(|loc| elements(loc).next().is_none())
        {
            self.warn(
                sign,
                SOURCE_REPAIRED,
                "Left out an octave line that begins and ends at the same position",
            );
            return Ok(());
        }
        let to = self.line_end(node, from)?;
        // Earlier lines on this staff are disjoint, so only the last
        // one starting before this end can overlap the new line.
        let lines = &mut self.carry.octaves;
        if lines
            .range(..(staff, to))
            .next_back()
            .is_some_and(|((s, _), line)| *s == staff && from < line.to)
        {
            return Err(at(sign, UNSUP, "Two octave lines cover the same notes"));
        }
        // Even a hidden octave line changes the sound of the written pitch.
        lines.insert((staff, from), Shift { to, semitones });
        if !self.input.staffs[staff].tab && !hidden(node) && !hidden(sign) {
            let mut line = OctaveLine::new(
                self.address(from),
                self.address(to),
                label.into(),
                self.input.staffs[staff].id.clone(),
            );
            let placement = placement::stated(sign);
            let face = self.face(sign);
            if placement.is_some() || !face.is_plain() {
                let id = self.out.names.fresh("ms-octave");
                let mut style = SpanStyle::new(id.clone());
                style.placement = placement;
                face.span(&mut style);
                push(&mut self.out.appearance.span, style);
                line.id = Some(id);
            }
            push(&mut self.out.signs.octave_line, line);
        }
        Ok(())
    }
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn range_sign(&mut self, n: Xml<'a, 'i>, c: &VoiceReader) -> Result<()> {
        let Some(sign) = n
            .attribute("type")
            .and_then(|kind| elements(n).find(|s| s.has_tag_name(kind)))
        else {
            return Ok(());
        };
        let host = if hidden(n) { n } else { sign };
        if self.omit_sign(host, c.staff) {
            return Ok(());
        }
        if sign.has_tag_name("PartialLyricsLine") {
            self.warn(
                sign,
                SOURCE_REPAIRED,
                "Left out the continuation without an attached syllable",
            );
            return Ok(());
        }

        if sign.has_tag_name("Pedal") {
            return self.pedal(n, sign, c);
        }
        if sign.has_tag_name("TextLine") || sign.has_tag_name("GradualTempoChange") {
            return self.text_line(n, sign, c);
        }
        self.hairpin(n, sign, c)
    }

    pub(super) fn print_line(
        &mut self,
        sign: Xml<'_, '_>,
        cursor: &VoiceReader,
        from: Position,
        to: Position,
        label: String,
    ) {
        let staff = cursor.staff;
        let face = self.face(sign);
        let id = self.out.names.fresh("ms-line");
        self.print_side(sign, &id, staff, true);
        push(
            &mut self.out.appearance.span,
            SpanStyle {
                line_type: Some(match value(sign, "lineStyle") {
                    Some("solid") => LineType::Solid,
                    Some("dotted") => LineType::Dotted,
                    _ => LineType::Dashed,
                }),
                placement: None,
                font: face.font().filter(|_| !label.is_empty()),
                color: face.color,
                enclosure: face.enclosure.filter(|_| !label.is_empty()),
                ..SpanStyle::new(id.clone())
            },
        );
        self.print_hooks(sign, &id);
        let row = mujson_core::schema::Line {
            id: Some(id),
            from: self.address(from),
            to: self.address(to),
            scope: (!sign.has_tag_name("GradualTempoChange"))
                .then(|| self.input.staffs[staff].id.clone()),
            text: (!label.is_empty()).then_some(label),
        };
        push(&mut self.out.signs.line, row);
    }
}
