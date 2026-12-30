use super::*;
use rhythm::VoiceReader;

impl VoiceReader<'_, '_, '_> {
    pub(super) fn direction(
        &mut self,
        r: &mut Reader<'_, '_>,
        n: Xml<'_, '_>,
        items: &mut [Item],
    ) -> Result<()> {
        if n.has_tag_name("Spanner") {
            if let Some(tr) = child(n, "Trill").filter(|s| !hidden(*s)) {
                let end = r.line_end(n, self.position())?;
                let id = r.out.names.fresh("ms-trill");
                let line = mujson_core::schema::Line {
                    id: Some(id.clone()),
                    from: r.address(self.position()),
                    to: r.address(end),
                    scope: Some(r.input.staffs[self.staff].id.clone()),
                    text: None,
                };
                push(&mut r.out.signs.line, line);
                let mut style = SpanStyle::new(id);
                style.line_type = Some(LineType::Wavy);
                style.placement = placement::stated(tr);
                push(&mut r.out.appearance.span, style);
                let ornament = child(tr, "Ornament").unwrap_or(tr);
                let token = ornaments::ornament(ornament, MarkKind::Trill)?;
                self.pending.push((token, placement::stated(tr), None));
            }
            return Ok(());
        }
        let mark = marks::printed_mark(n)?;
        // The cursor is past the last event here. A pause at this cut
        // belongs to the barline even if the last note has its own pause.
        if mark.kind() == MarkKind::Fermata && self.cursor.at == r.input.lengths[self.bar] {
            let mut id = None;
            r.style_mark(n, &mut id, mark.kind());
            let lines = &mut r.out.measures[self.bar].barlines;
            let index = lines.as_ref().map_or(0, Vec::len);
            r.out.origins.record(
                format!("/music/measures/{}/barlines/{index}", self.bar),
                id.as_deref(),
                n,
            );
            push(
                lines,
                Barline {
                    id,
                    at: None,
                    scope: Some(r.input.staffs[self.staff].id.clone()),
                    marks: Some(vec![mark]),
                    style: None,
                },
            );
            return Ok(());
        }
        if n.has_tag_name("Breath") {
            if let Some((id, marks)) = last(items) {
                r.style_mark(n, id, mark.kind());
                marks::attach(marks, mark);
                return Ok(());
            }
        }
        self.pending.push((
            mark,
            lines::side(value(n, "placement")),
            marks::alternate(n),
        ));
        Ok(())
    }
}

impl VoiceReader<'_, '_, '_> {
    pub(super) fn close_marks(
        &mut self,
        reader: &mut Reader<'_, '_>,
        voice: Xml<'_, '_>,
        items: &mut [Item],
    ) -> Result<()> {
        for (m, side, alternate) in self.pending.drain(..) {
            if let Some((id, group)) = last(items).filter(|_| m.kind() == MarkKind::Fermata) {
                reader.mark_side(side, id, m.kind(), alternate);
                marks::attach(group, m);
            } else {
                reader.warn(
                    voice,
                    SOURCE_REPAIRED,
                    "Left out the sign with no printed event in this voice",
                );
            }
        }
        Ok(())
    }
}

fn last(items: &mut [Item]) -> Option<(&mut Option<String>, &mut Option<Vec<Mark>>)> {
    match items.last_mut()? {
        Item::Note(n) => Some((&mut n.id, &mut n.marks)),
        Item::Chord(c) => Some((&mut c.chord.first_mut()?.id, &mut c.marks)),
        Item::Tuplet(t) => last(&mut t.items),
        _ => None,
    }
}
