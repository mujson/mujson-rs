//! Pair strokes by part and pedal kind. A slanted hook meeting the next
//! stroke marks a change. A vertical release stays a separate printed end.
use super::*;
pub(super) struct Stroke<'a, 'i> {
    node: Xml<'a, 'i>,
    part: String,
    from: Position,
    to: Position,
    kind: PedalKind,
    style: PedalStyle,
    release: bool,
    change: bool,
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn pedal(
        &mut self,
        host: Xml<'a, 'i>,
        n: Xml<'a, 'i>,
        c: &rhythm::VoiceReader,
    ) -> Result<()> {
        let start = child(n, "beginText").map(visible_text);
        let label = start.as_deref().unwrap_or("").to_ascii_lowercase();
        let kind = if label.contains("sost") {
            PedalKind::Sostenuto
        } else if label.contains("una corda") || label.contains("una c.") {
            PedalKind::Soft
        } else {
            PedalKind::Damper
        };
        let line = value(n, "lineVisible") != Some("0");
        let sign = start.as_ref().is_none_or(|t| !t.is_empty());
        let style = match (line, sign) {
            (true, true) => PedalStyle::SignBracket,
            (true, false) => PedalStyle::Bracket,
            (false, true) => PedalStyle::Sign,
            (false, false) => {
                self.warn(
                    n,
                    SOURCE_REPAIRED,
                    "Left out the pedal with neither sign nor line",
                );
                return Ok(());
            }
        };
        let from = c.position();
        let to = self.line_end(host, c.position())?;
        let release = child(n, "endText").map_or(!line, |t| !visible_text(t).is_empty());
        let change = value(n, "endHookType") == Some("2");
        if !label.is_empty()
            && !matches!(
                label.as_str(),
                "ped." | "ped" | "pedal" | "<sym>keyboardpedalped</sym>"
            )
        {
            self.warn(
                n,
                SOURCE_REPAIRED,
                format!("Kept the pedal instruction without the extra label {label:?}"),
            );
        }
        self.pending.pedals.push(Stroke {
            node: n,
            part: self.input.staffs[c.staff].part.clone(),
            from,
            to,
            kind,
            style,
            release,
            change,
        });
        Ok(())
    }

    pub(super) fn finish_pedals(&mut self) -> Result<()> {
        let mut strokes = std::mem::take(&mut self.pending.pedals);
        strokes.sort_by_key(|s| (s.part.clone(), s.kind, s.from, s.to));
        let mut strokes = strokes.into_iter().peekable();
        while let Some(mut s) = strokes.next() {
            let mut changes = None;
            while let Some(next) = strokes.peek() {
                if s.part != next.part || s.kind != next.kind {
                    break;
                }
                if s.from == next.from
                    && s.to == next.to
                    && s.style == next.style
                    && s.release == next.release
                {
                    self.warn(
                        next.node,
                        SOURCE_REPAIRED,
                        "Kept one copy of this pedal on the two staves",
                    );
                    strokes.next();
                    continue;
                }
                if next.from < s.to {
                    return Err(at(
                        next.node,
                        UNSUP,
                        format!(
                            "Two pedals of this kind overlap in measure {} of part {}",
                            next.from.bar + 1,
                            s.part
                        ),
                    ));
                }
                if !s.change || next.from != s.to || s.style != next.style {
                    break;
                }
                push(
                    &mut changes,
                    PedalChange {
                        id: None,
                        at: self.address(s.to),
                    },
                );
                s.to = next.to;
                s.change = next.change;
                s.release = next.release;
                strokes.next();
            }
            let id = self.out.names.fresh("ms-pedal");
            let face = self.face(s.node);
            if let Some(side) =
                placement::Side::for_object(s.node, face.side.or(Some(Placement::Below)), true)
            {
                self.pending.sides.insert(id.clone(), side);
            }
            let index = self.out.signs.pedal.as_ref().map_or(0, Vec::len);
            self.out
                .origins
                .record(format!("/music/spans/pedal/{index}"), Some(&id), s.node);
            let span = Pedal {
                id: Some(id.clone()),
                from: self.address(s.from),
                to: self.address(s.to),
                kind: s.kind,
                part: s.part,
                after_graces: None,
                changes,
            };
            let words = span.kind == PedalKind::Soft && s.style != PedalStyle::Bracket;
            push(&mut self.out.signs.pedal, span);
            push(
                &mut self.out.appearance.pedal,
                PedalAppearance {
                    of: id,
                    placement: None,
                    style: Some(s.style),
                    print_release: Some(s.release),
                    enclosure: face.enclosure.clone().filter(|_| words),
                    color: face.color.clone(),
                    size: None,
                    font: face.font().filter(|_| words),
                },
            );
        }
        Ok(())
    }
}
