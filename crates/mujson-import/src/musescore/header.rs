use super::*;

pub(super) fn metadata(root: Xml<'_, '_>) -> Metadata {
    let mut data = Metadata::default();
    for tag in children(root, "metaTag") {
        let Some(text) = tag
            .text()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            continue;
        };
        match tag.attribute("name").unwrap_or("") {
            "workTitle" => data.title = Some(text),
            "movementTitle" => data.movement_title = Some(text),
            "workNumber" => data.work_number = Some(text),
            "movementNumber" => data.movement_number = Some(text),
            "source" => data.source = Some(text),
            "copyright" => push(&mut data.rights, Rights { kind: None, text }),
            role @ ("composer" | "lyricist" | "poet" | "translator" | "arranger") => push(
                &mut data.creators,
                Creator {
                    role: Some(role.into()),
                    text,
                },
            ),
            _ => (),
        }
    }
    data
}

impl Reader<'_, '_> {
    pub(super) fn texts(&mut self, root: Xml<'_, '_>) -> Result<Option<Vec<PageText>>> {
        let mut rows = None;
        for staff in children(root, "Staff") {
            for frame in elements(staff)
                .take_while(|x| !x.has_tag_name("Measure"))
                .filter(|x| matches!(x.tag_name().name(), "VBox" | "TBox" | "HBox"))
            {
                for row in children(frame, "Text").filter(|n| !hidden(*n)) {
                    let role = match value(row, "style") {
                        Some("title") => PageRole::Title,
                        Some("subtitle") => PageRole::Subtitle,
                        Some("composer") => PageRole::Composer,
                        Some("poet") => PageRole::Lyricist,
                        _ => PageRole::Other,
                    };
                    let Some(run) = child(row, "text") else {
                        continue;
                    };
                    let text = self.inscription_text(row, run)?.to_string();
                    if !text.is_empty() {
                        let face = self.face(row);
                        let font = face.font();
                        let default = match role {
                            PageRole::Composer => "right",
                            PageRole::Lyricist => "left",
                            _ => "center",
                        };
                        let styled = !face.is_plain();
                        let alignment = face.alignment.filter(|h| h != default);
                        let mut id = None;
                        if styled || alignment.is_some() || face.valign.is_some() {
                            let name = self.out.names.fresh("ms-page");
                            push(
                                &mut self.out.appearance.page_text,
                                PageTextStyle {
                                    of: name.clone(),
                                    font,
                                    color: face.color,
                                    enclosure: face.enclosure,
                                    alignment,
                                    valign: face.valign,
                                    page: None,
                                    area: None,
                                    language: None,
                                    size: None,
                                },
                            );
                            id = Some(name);
                        }
                        push(&mut rows, PageText { id, role, text });
                    }
                }
            }
        }
        Ok(rows)
    }
}
fn name(part: Xml<'_, '_>) -> Option<PartName> {
    let instrument = child(part, "Instrument");
    let printed = |key| {
        child(part, key)
            .or_else(|| child(instrument?, key))
            .map(visible_text)
            .filter(|s| !s.is_empty())
    };
    let long = printed("longName");
    let label = long.clone().or_else(|| printed("trackName"))?;
    Some(PartName {
        value: label,
        text: long.as_deref().map(super::printed),
        abbreviation: printed("shortName").as_deref().map(super::printed),
    })
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn parts(&mut self, source: Xml<'a, 'i>) -> Result<Vec<Part>> {
        let mut parts = vec![];
        let mut content = BTreeMap::new();
        for staff in children(source, "Staff") {
            let id = staff
                .attribute("id")
                .ok_or_else(|| at(staff, INVALID, "Give each staff a number"))?;
            if content.insert(id, staff).is_some() {
                return Err(at(staff, INVALID, "Two staves have the same number"));
            }
        }
        for (i, p) in children(source, "Part").enumerate() {
            if i >= common::MAX_PARTS {
                return Err(at(p, mujson_core::codes::RESOURCE_LIMIT, "Too many parts"));
            }
            let part = common::names::part_name(i, &self.out.names);
            for (tag, label) in [("longName", "name"), ("shortName", "abbreviation")] {
                let Some(run) = child(p, tag)
                    .or_else(|| child(child(p, "Instrument")?, tag))
                    .filter(|n| !visible_text(*n).is_empty())
                else {
                    continue;
                };
                let face = self.face(run);
                let font = face.font();
                if !face.is_plain() || face.alignment.is_some() {
                    push(
                        &mut self.out.appearance.part_label,
                        PartLabelStyle {
                            of: part.clone(),
                            label: label.parse().expect("part label"),
                            font,
                            color: face.color,
                            enclosure: face.enclosure,
                            alignment: face.alignment,
                            language: None,
                            size: None,
                        },
                    );
                }
            }
            parts.push(self.part_staves(p, part, &mut content)?);
        }
        if parts.is_empty() || !content.is_empty() {
            return Err(at(source, INVALID, "Check the parts and their staves"));
        }
        Ok(parts)
    }
    fn staff_bars(
        &mut self,
        p: Xml<'a, 'i>,
        decl: Xml<'a, 'i>,
        content: &mut BTreeMap<&'a str, Xml<'a, 'i>>,
    ) -> Result<(Xml<'a, 'i>, Vec<Xml<'a, 'i>>)> {
        let serial = (self.input.staffs.len() + 1).to_string();
        let key = decl.attribute("id").unwrap_or(&serial);
        let staff = content.remove(key).ok_or_else(|| {
            at(
                decl,
                INVALID,
                format!("The music of staff {key} is missing"),
            )
        })?;
        if value(p, "show") == Some("0") || value(decl, "show") == Some("0") {
            if staff.descendants().any(|e| e.has_tag_name("Note")) {
                return Err(at(
                    staff,
                    UNSUPPORTED_MUSESCORE_STAFF,
                    format!("Staff {key} is hidden and contains notes. Show it before importing"),
                ));
            }
            self.warn(
                staff,
                IGNORED_HIDDEN_STAFF,
                format!("Kept the rests of hidden staff {key}"),
            );
        }
        for measure in
            children(staff, "Measure").filter(|b| child(*b, "multiMeasureRest").is_some())
        {
            if let Some(note) = measure
                .descendants()
                .find(|x| x.has_tag_name("Note") || x.has_tag_name("Chord"))
            {
                return Err(at(
                    note,
                    INVALID,
                    "A copy of a multi-measure rest contains music. Check the original measures",
                ));
            }
        }
        let bars: Vec<_> = children(staff, "Measure")
            .filter(|m| child(*m, "multiMeasureRest").is_none())
            .collect();
        if bars.is_empty()
            || self
                .input
                .staffs
                .first()
                .is_some_and(|s| s.bars.len() != bars.len())
        {
            return Err(at(
                staff,
                INVALID,
                format!("Check the number of measures on staff {key}"),
            ));
        }
        if bars.len() > common::MAX_MEASURES {
            return Err(at(
                bars[common::MAX_MEASURES],
                mujson_core::codes::RESOURCE_LIMIT,
                "Too many measures on this staff",
            ));
        }
        Ok((staff, bars))
    }

    fn part_staves(
        &mut self,
        p: Xml<'a, 'i>,
        part: String,
        content: &mut BTreeMap<&'a str, Xml<'a, 'i>>,
    ) -> Result<Part> {
        let first = self.input.staffs.len();
        let count = children(p, "Staff").count();
        if !(1..=usize::from(common::MAX_STAVES)).contains(&count) {
            return Err(at(p, INVALID, "Give this part between one and 256 staves"));
        }
        let mut staves = vec![];
        let mut voices = vec![];
        for (n, decl) in children(p, "Staff").enumerate() {
            let (staff, bars) = self.staff_bars(p, decl, content)?;
            let id = common::names::staff(&part, (n + 1) as u16, &self.out.names);
            let size = bars
                .iter()
                .map(|b| children(*b, "voice").count())
                .max()
                .unwrap_or(1)
                .max(1);
            if size > 4 {
                return Err(at(
                    staff,
                    INVALID,
                    "A MuseScore staff has at most four voices",
                ));
            }
            let mut ids = vec![];
            for _ in 0..size {
                let voice = common::names::voice_name(&part, voices.len(), &self.out.names);
                ids.push(voice.clone());
                voices.push(Voice {
                    id: Some(voice),
                    staff: id.clone(),
                });
            }
            let vocal = child(p, "Instrument")
                .and_then(|n| value(n, "instrumentId"))
                .map(|id| id.starts_with("voice."));
            let kit = percussion::kit(decl, p, &bars)?;
            let lines = kit.as_ref().map(|kit| kit.lines).filter(|n| *n != 5);
            let tablature = self.tuning(decl, p, &bars)?;
            self.input.staffs.push(Track {
                tab: tablature.is_some(),
                showing: false,
                extra_rhythm: child(decl, "StaffType")
                    .is_some_and(|n| value(n, "durations") == Some("1"))
                    || bars
                        .iter()
                        .any(|b| b.descendants().any(|n| n.has_tag_name("TabDurationSymbol"))),
                kit,
                vocal,
                id: id.clone(),
                part: part.clone(),
                bars,
                voices: ids,
                first,
                count,
            });
            staves.push(Staff {
                id: Some(id),
                lines,
                tablature,
            });
            self.initial(decl, p, n)?;
        }
        Ok(Part {
            id: Some(part),
            name: name(p),
            instruments: None,
            staves,
            ossia: None,
            voices,
        })
    }
}
