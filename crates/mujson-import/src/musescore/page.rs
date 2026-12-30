//! Staff declarations count staves, but a group in the document counts parts.
use super::*;
use common::push;
impl Reader<'_, '_> {
    pub(super) fn groups(&mut self, source: Xml<'_, '_>) {
        let staves: Vec<_> = children(source, "Part")
            .flat_map(|p| children(p, "Staff"))
            .collect();
        let mut spans = Vec::new();
        if let Some(n) = staves
            .iter()
            .find(|n| value(**n, "barLineSpan").is_some_and(|v| v != "0"))
        {
            let unusual = staves.iter().enumerate().any(|(i, d)| {
                value(*d, "barLineSpan").is_some_and(|v| v != "0")
                    && i + 1 == self.input.staffs[i].first + self.input.staffs[i].count
            });
            if unusual
                && !staves
                    .iter()
                    .any(|n| children(*n, "bracket").any(|b| b.attribute("type") == Some("0")))
            {
                self.warn(
                    *n,
                    MUSESCORE_PRINT_LOSS,
                    "Used the usual barline joins where a join spans parts without a bracket",
                );
            }
        }
        for (i, &n) in staves.iter().enumerate() {
            let here = &self.input.staffs[i];
            if child(n, "StaffType").is_some_and(|s| value(s, "small") == Some("1")) {
                push(
                    &mut self.out.appearance.staff,
                    StaffStyle {
                        of: here.id.clone(),
                        size: Some(NotationSize::Cue),
                        color: None,
                    },
                );
            }
            for b in children(n, "bracket") {
                let symbol = match b.attribute("type") {
                    Some("0") => "bracket",
                    Some("1") => "brace",
                    Some("2") => "square",
                    _ => continue,
                };
                if b.attribute("visible") == Some("0") {
                    continue;
                }
                let Some(last) = b
                    .attribute("span")
                    .and_then(|v| v.parse::<usize>().ok())
                    .and_then(|v| v.checked_sub(1))
                    .and_then(|len| i.checked_add(len))
                else {
                    continue;
                };
                let Some(end) = self.input.staffs.get(last) else {
                    continue;
                };
                if i != here.first || last + 1 != end.first + end.count || here.part == end.part {
                    continue;
                }
                if spans
                    .iter()
                    .any(|&(a, z)| (a == i && z == last) || (a < i && i <= z && z < last))
                {
                    self.out.notices.push(xml::notice(
                        b,
                        MUSESCORE_PRINT_LOSS,
                        "Kept one bracket where two part groups overlap",
                    ));
                    continue;
                }
                let parts = (i..=last)
                    .filter(|&j| self.input.staffs[j].first == j)
                    .map(|j| self.input.staffs[j].part.clone())
                    .collect();
                let joined =
                    (i..last).all(|j| value(staves[j], "barLineSpan").is_some_and(|v| v != "0"));
                push(
                    &mut self.out.appearance.part_group,
                    PartGroup {
                        parts,
                        symbol: symbol.into(),
                        join_barlines: joined.then_some(true),
                    },
                );
                spans.push((i, last));
            }
        }
    }

    pub(super) fn common_barlines(&mut self) {
        let scopes: Vec<_> = self.input.staffs.iter().map(|t| t.id.as_str()).collect();
        for m in &mut self.out.measures {
            let Some(rows) = m.barlines.as_mut() else {
                continue;
            };
            let sets = common::copies::common_copies(
                &scopes,
                rows,
                |r| r.scope.as_deref(),
                |a, b| {
                    a.id.is_none()
                        && b.id.is_none()
                        && a.marks.is_none()
                        && common::copies::same_barline(a, b)
                },
            );
            common::copies::fold_groups(rows, sets, |r| r.scope = None);
        }
    }

    pub(super) fn barline(&mut self, line: &rhythm::VoiceReader, n: Xml<'_, '_>) {
        let style = match value(n, "subtype") {
            _ if hidden(n) => BarlineKind::None,
            Some("double") => BarlineKind::LightLight,
            Some("end") => BarlineKind::LightHeavy,
            Some("dotted") => BarlineKind::Dotted,
            Some("dashed") => BarlineKind::Dashed,
            Some("heavy") => BarlineKind::Heavy,
            Some("reverse-end") => BarlineKind::HeavyLight,
            Some("double-heavy") => BarlineKind::HeavyHeavy,
            _ => return,
        };
        let track = &self.input.staffs[line.staff];
        let at = if line.cursor.at >= self.input.lengths[line.bar] {
            None
        } else if line.cursor.at == Rational::ZERO {
            Some("0".into())
        } else {
            self.warn(
                n,
                MUSESCORE_PRINT_LOSS,
                "Left out a barline inside a measure because it is unclear where the music divides",
            );
            return;
        };
        let rows = &mut self.out.measures[line.bar].barlines;
        if let Some(row) = rows
            .iter_mut()
            .flatten()
            .find(|r| r.at == at && r.scope.as_ref() == Some(&track.id))
        {
            row.style = Some(style);
        } else {
            push(
                rows,
                Barline {
                    id: None,
                    at,
                    scope: Some(track.id.clone()),
                    marks: None,
                    style: Some(style),
                },
            );
        }
    }
}
