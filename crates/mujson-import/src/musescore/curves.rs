use super::*;
use std::collections::BTreeSet;
use ties::Place;

// A start asks for a destination (targets). Its printed name goes in
// anchors. Reverse pointers (tips) disambiguate several ends at one place.
#[derive(Default)]
pub(super) struct Curves<'a, 'i> {
    tips: BTreeMap<(&'a str, Place, Place), Vec<String>>,
    starts: Vec<(Xml<'a, 'i>, Place, Place, String)>,
    anchors: BTreeMap<(bool, Place), String>,
    targets: BTreeSet<(bool, Place)>,
    rests: BTreeSet<String>,
    pub(super) omitted_anchors: BTreeSet<Place>,
}

impl<'a, 'i> Curves<'a, 'i> {
    // The destination may precede the start in staff order and need not
    // repeat the address. Distinguish the chord from its first head.
    pub(super) fn collect_targets(&mut self, host: Xml<'_, '_>, here: Place) -> Result<()> {
        for sp in children(host, "Spanner") {
            let Some(kind @ ("Slur" | "NoteLine" | "Glissando")) = sp.attribute("type") else {
                continue;
            };
            if hidden(sp)
                || elements(sp)
                    .find(|e| e.has_tag_name(kind))
                    .is_none_or(hidden)
            {
                continue;
            }
            if let Some(next) = child(sp, "next") {
                let dest = here.target(child(next, "location").unwrap_or(next))?;
                self.targets.insert((kind == "Slur", dest));
            }
        }
        Ok(())
    }

    pub(super) fn record(
        &mut self,
        host: Xml<'a, 'i>,
        here: Place,
        id: &mut Option<String>,
        names: &SourceNames<'_>,
    ) -> Result<()> {
        let key = (!host.has_tag_name("Note"), here);
        if self.targets.contains(&key) {
            let name = marks::note_id(id, names);
            self.anchors.insert(key, name.clone());
            if host.has_tag_name("Rest") {
                self.rests.insert(name);
            }
        }
        for sp in children(host, "Spanner")
            .filter(|n| matches!(n.attribute("type"), Some("Slur" | "NoteLine" | "Glissando")))
        {
            let kind = sp.attribute("type").unwrap();
            let start = elements(sp).find(|e| e.has_tag_name(kind));

            if start.is_some_and(hidden) || hidden(sp) {
                continue;
            }
            let name = marks::note_id(id, names);

            self.anchors.insert(key, name.clone());
            if host.has_tag_name("Rest") {
                self.rests.insert(name.clone());
            }
            if let Some(sign) = start {
                let Some(next) = child(sp, "next") else {
                    return Err(at(sign, UNSUP, "This curve needs a written end"));
                };
                let dest = here.target(child(next, "location").unwrap_or(next))?;
                if child(next, "location").is_none_or(|p| child(p, "grace").is_none())
                    && dest == here
                    && here.grace.is_none()
                {
                    return Err(at(sign, UNSUP, "This slur returns to the same event"));
                }
                self.starts.push((sign, here, dest, name.clone()));
            }
            if let Some(prev) = child(sp, "prev") {
                let other = here.target(child(prev, "location").unwrap_or(prev))?;
                self.tips.entry((kind, other, here)).or_default().push(name);
            }
        }
        Ok(())
    }
}

impl Reader<'_, '_> {
    fn curve_style(&mut self, sign: Xml<'_, '_>) -> Option<String> {
        let kind = sign.tag_name().name();
        let (placement, line_type) = arc(sign);
        let color = notes::note_color(sign);
        let face = self.face(sign);
        let label = kind == "Glissando" && value(sign, "glissandoShowText") != Some("0");
        if placement.is_some()
            || line_type.is_some()
            || color.is_some()
            || label && !face.is_plain()
        {
            let name = self.out.names.fresh("ms-curve");
            let mut style = SpanStyle::new(name.clone());
            style.placement = placement;
            style.line_type = line_type;
            style.color = color;
            if label {
                face.span(&mut style)
            }
            push(&mut self.out.appearance.span, style);
            Some(name)
        } else {
            None
        }
    }

    pub(super) fn finish_curves(&mut self) -> Result<()> {
        for (sign, here, other, from) in std::mem::take(&mut self.carry.curves.starts) {
            let kind = sign.tag_name().name();
            let from = self
                .carry
                .curves
                .anchors
                .get(&(kind == "Slur", here))
                .cloned()
                .unwrap_or(from);
            let end = self
                .carry
                .curves
                .tips
                .get_mut(&(kind, here, other))
                .and_then(Vec::pop)
                .or_else(|| {
                    self.carry
                        .curves
                        .anchors
                        .get(&(kind == "Slur", other))
                        .cloned()
                });
            let Some(to) = end else {
                if self.carry.curves.omitted_anchors.contains(&other) {
                    self.warn(
                        sign,
                        HIDDEN_NOTE_MARK_DROPPED,
                        format!(
                            "Left out the {kind} ending on a hidden note in measure {}, staff {}, voice {}",
                            other.bar + 1, other.staff + 1, other.voice + 1
                        ),
                    );
                    continue;
                }
                return Err(here.locate(
                    at(sign, UNSUP, "Check where this curve ends"),
                    xml::location(sign),
                ));
            };
            if from == to {
                return Err(at(sign, UNSUP, "The curve has the same head at both ends"));
            }
            if kind == "Slur"
                && self.carry.curves.rests.contains(&from)
                && self.carry.curves.rests.contains(&to)
            {
                return Err(at(sign, UNSUP, "One end of this slur must be a note"));
            }
            let id = self.curve_style(sign);
            match kind {
                "Slur" => {
                    let index = self.out.signs.slur.as_ref().map_or(0, Vec::len);
                    self.out.origins.record(
                        format!("/music/spans/slur/{index}"),
                        id.as_deref(),
                        sign,
                    );
                    push(
                        &mut self.out.signs.slur,
                        Slur {
                            id,
                            ..Slur::new(from, to)
                        },
                    );
                }
                "NoteLine" => push(
                    &mut self.out.signs.voice_leading,
                    VoiceLeading { id, from, to },
                ),
                _ => {
                    let text = (value(sign, "glissandoShowText") != Some("0"))
                        .then(|| value(sign, "text").unwrap_or("gliss.").to_owned());
                    if value(sign, "subtype") == Some("1") {
                        push(
                            &mut self.out.signs.glissando,
                            Glissando { id, from, to, text },
                        );
                    } else {
                        push(&mut self.out.signs.slide, Slide { id, from, to, text });
                    }
                }
            }
        }
        Ok(())
    }
}

// The printed arc uses the same side and pen on slurs and ties.
// Both long and short dashes export as dashed.
pub(super) fn arc(n: Xml<'_, '_>) -> (Option<Placement>, Option<LineType>) {
    let side = lines::side(value(n, "up")).or_else(|| placement::stated(n));
    let pen = match value(n, "lineType") {
        Some("0") => Some(LineType::Solid),
        Some("1") => Some(LineType::Dotted),
        Some("2" | "3") => Some(LineType::Dashed),
        _ => None,
    };
    (side, pen)
}
