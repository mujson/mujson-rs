//! Dynamics and changes of loudness in the written voice cursor.
use super::*;
use crate::common::dynamics::{interpret, separate_staffs, sustained, Run};
use rhythm::VoiceReader;

type Level<'a, 'i> = (Dynamic, Xml<'a, 'i>, usize);

#[derive(Default)]
pub(super) struct Dynamics<'a, 'i> {
    levels: BTreeMap<(Position, String), Vec<Level<'a, 'i>>>,
    wedges: Vec<(Hairpin, Xml<'a, 'i>, usize)>,
}

impl<'a, 'i> Reader<'a, 'i> {
    fn lane(&self, node: Xml<'_, '_>, c: &VoiceReader) -> Result<String> {
        let track = &self.input.staffs[c.staff];
        match value(node, "voiceAssignment") {
            Some("currentVoiceOnly") => track
                .voices
                .get(c.voice)
                .cloned()
                .ok_or_else(|| at(node, INVALID, "Check the voice for this dynamic")),
            Some("allInStaff") => Ok(track.id.clone()),
            Some("allVoices") | None => Ok(track.part.clone()),
            _ => Err(at(node, UNSUP, "Check which voices use this dynamic")),
        }
    }

    pub(super) fn dynamic(&mut self, n: Xml<'a, 'i>, c: &VoiceReader) -> Result<()> {
        if self.omit_sign(n, c.staff) {
            return Ok(());
        }
        let raw = value(n, "subtype").unwrap_or("");
        let text = child(n, "text")
            .map(|run| self.inscription_text(n, run))
            .transpose()?
            .unwrap_or_default();
        let base = mujson_core::dynamic_glyphs(raw).is_some();
        let (parsed, custom) = if text.is_empty() && base {
            interpret(&[Run::Standard(raw)])
        } else {
            crate::common::dynamics::score_text(&text)
        };
        // A custom label may print alternatives, e.g. one level per pass.
        // The palette subtype then describes just the last edited sign.
        let has_glyph = text
            .runs()
            .iter()
            .any(|r| matches!(r, mujson_core::PrintRun::Glyph(_)));
        let Some(level) = parsed.or((base && !has_glyph).then_some(raw)) else {
            self.warn(
                n,
                SOURCE_REPAIRED,
                "Read the dynamic marking without a single standard sign as printed words",
            );
            self.point_words(
                n,
                c.staff,
                c.position(),
                crate::common::dynamics::printed_words(&text),
            );
            return Ok(());
        };
        self.level(n, c, c.position(), level, custom)
    }

    pub(super) fn level(
        &mut self,
        n: Xml<'a, 'i>,
        c: &VoiceReader,
        pos: Position,
        level: &str,
        custom: Option<String>,
    ) -> Result<()> {
        let host = if n.has_tag_name("endText") {
            n.parent_element().unwrap_or(n)
        } else {
            n
        };
        let scope = self.lane(host, c)?;
        let key = (pos, scope.clone());
        let mark = Dynamic {
            id: None,
            return_to: None,
            at: local(pos.at),
            scope: Some(scope),
            value: Some(level.to_owned()),
            text: custom,
            times: None,
            of: None,
        };
        // A shared position is not an identity. Distinct signs may be
        // assigned to different voices or engraved exactly on top of one another.
        self.pending
            .dynamics
            .levels
            .entry(key)
            .or_default()
            .push((mark, n, c.staff));
        Ok(())
    }

    pub(super) fn hairpin(
        &mut self,
        n: Xml<'a, 'i>,
        sign: Xml<'a, 'i>,
        c: &VoiceReader,
    ) -> Result<()> {
        let from = c.position();
        let subtype = number::<u8>(sign, "subtype", INVALID)?.unwrap_or(0);
        if subtype > 3 {
            return Err(at(sign, UNSUP, "Check the kind of crescendo or diminuendo"));
        }
        let end = child(n, "next").and_then(|row| child(row, "location"));
        if end.is_some_and(|loc| elements(loc).next().is_none()) {
            self.warn(
                sign,
                SOURCE_REPAIRED,
                "Left out the hairpin with no printed length",
            );
            return Ok(());
        }
        let to = self.line_end(n, c.position())?;
        if subtype >= 2 {
            return self.dynamic_line(sign, c, from, to, subtype);
        }
        let row = Hairpin {
            id: None,
            from: self.address(from),
            to: self.address(to),
            kind: if subtype == 0 {
                HairpinKind::Crescendo
            } else {
                HairpinKind::Diminuendo
            },
            scope: Some(self.lane(sign, c)?),
            times: None,
            of: None,
            niente: (value(sign, "hairpinCircledTip") == Some("1")
                || value(sign, "circledTip") == Some("1"))
            .then_some(true),
        };
        for (tag, cut) in [("beginText", from), ("endText", to)] {
            if let Some(label) = child(sign, tag) {
                self.wedge_label(sign, label, c, cut)?;
            }
        }
        self.pending.dynamics.wedges.push((row, sign, c.staff));
        Ok(())
    }

    fn wedge_label(
        &mut self,
        sign: Xml<'a, 'i>,
        label: Xml<'a, 'i>,
        cursor: &VoiceReader,
        cut: Position,
    ) -> Result<()> {
        let text = self.inscription_text(sign, label)?;
        let host = if label.has_tag_name("endText") {
            label
        } else {
            sign
        };
        if let (Some(level), custom) = crate::common::dynamics::score_text(&text) {
            self.level(host, cursor, cut, level, custom)
        } else {
            self.point_words(host, cursor.staff, cut, text.to_string());
            Ok(())
        }
    }

    fn dynamic_line(
        &mut self,
        sign: Xml<'a, 'i>,
        cursor: &VoiceReader,
        from: Position,
        to: Position,
        kind: u8,
    ) -> Result<()> {
        let staff = cursor.staff;
        let term = match kind {
            2 => "cresc.",
            3 => "dim.",
            _ => return Err(at(sign, UNSUP, "Check the shape of this hairpin")),
        };
        let label = child(sign, "beginText")
            .map(|run| self.inscription_text(sign, run))
            .transpose()?
            .map(|t| t.to_string())
            .unwrap_or_else(|| term.into());
        if value(sign, "lineVisible") == Some("0") {
            self.point_words(sign, staff, from, label);
        } else {
            self.print_line(sign, cursor, from, to, label);
        }
        if let Some(last) = child(sign, "endText") {
            self.wedge_label(sign, last, cursor, to)?;
        }
        Ok(())
    }

    pub(super) fn finish_dynamics(&mut self) -> Result<()> {
        let Dynamics { levels, wedges } = std::mem::take(&mut self.pending.dynamics);
        for ((Position { bar, .. }, scope), claims) in levels {
            let split = self.split_by_staff(bar, &scope, &claims)?;
            for claim in claims {
                self.write_level(bar, &scope, claim, split);
            }
        }
        for (wedge, site, staff) in wedges {
            self.write_wedge(wedge, site, staff);
        }
        Ok(())
    }

    fn split_by_staff(&self, bar: usize, scope: &str, claims: &[Level<'a, 'i>]) -> Result<bool> {
        let mut staves = BTreeMap::<_, Vec<_>>::new();
        for (row, site, staff) in claims {
            staves.entry(*staff).or_default().push((row, *site));
        }
        let track = &self.input.staffs[claims[0].2];
        let split = scope == track.part
            && separate_staffs(
                track.count,
                staves.values().map(|rows| {
                    rows.iter()
                        .filter_map(|(r, _)| r.text.as_deref().or(r.value.as_deref()))
                }),
                claims.iter().map(|(r, _, _)| &r.times),
            );
        for signs in staves.values() {
            check_levels(bar, signs)?;
        }
        Ok(split)
    }

    fn write_level(
        &mut self,
        bar: usize,
        scope: &str,
        (mut mark, site, staff): Level<'a, 'i>,
        split: bool,
    ) {
        if split {
            mark.scope = Some(self.input.staffs[staff].id.clone());
            self.warn(
                site,
                SOURCE_REPAIRED,
                "Applied the different simultaneous dynamics to their own staves",
            );
        }
        let id = self.out.names.fresh("ms-dynamic");
        if mark.text.is_none() && site.has_tag_name("Dynamic") {
            self.music_sign(site);
        }
        self.display_side(
            site,
            &id,
            staff,
            !split && scope == self.input.staffs[staff].part,
        );
        mark.id = Some(id);
        let section = self.out.measures[bar]
            .directions
            .get_or_insert_with(Directions::default);
        let index = section.dynamic.as_ref().map_or(0, Vec::len);
        self.out.origins.record(
            format!("/music/measures/{bar}/directions/dynamic/{index}"),
            mark.id.as_deref(),
            site,
        );
        push(&mut section.dynamic, mark);
    }
    fn write_wedge(&mut self, mut wedge: Hairpin, site: Xml<'a, 'i>, staff: usize) {
        let id = self.out.names.fresh("ms-wedge");
        self.print_side(site, &id, staff, true);
        if wedge.scope.as_deref() == Some(&self.input.staffs[staff].part)
            && self.input.staffs[staff].first != staff
        {
            push(
                &mut self.out.appearance.display_staff,
                DisplayStaff {
                    of: id.clone(),
                    staff: self.input.staffs[staff].id.clone(),
                },
            );
        }
        wedge.id = Some(id);
        let index = self.out.signs.hairpin.as_ref().map_or(0, Vec::len);
        self.out.origins.record(
            format!("/music/spans/hairpin/{index}"),
            wedge.id.as_deref(),
            site,
        );
        push(&mut self.out.signs.hairpin, wedge);
    }
}

// A stress can accompany a level. Two different sustained levels
// at the same attack on a single staff cannot both apply.
fn check_levels(bar: usize, signs: &[(&Dynamic, Xml<'_, '_>)]) -> Result<()> {
    let mut levels = signs
        .iter()
        .filter_map(|(r, n)| r.value.as_deref().filter(|v| sustained(v)).map(|v| (v, *n)));
    if let Some((level, first)) = levels.next() {
        if levels.any(|(v, _)| v != level) {
            return Err(at(
                first,
                UNSUP,
                format!(
                    "Two different dynamic levels apply to the same staff in measure {}",
                    bar + 1
                ),
            ));
        }
    }
    Ok(())
}
