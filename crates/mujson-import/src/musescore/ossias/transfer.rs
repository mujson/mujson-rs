use super::*;

impl Plan {
    pub(super) fn transfer(
        &self,
        d: &mut Document,
        source: &Score,
        losses: &mut Losses,
    ) -> std::result::Result<(), Reason> {
        let (voices, whole, mut word_ids) = self.declare(d)?;
        self.signs(d, &voices, whole, &mut word_ids, losses)?;
        self.reassign(&mut d.music, &voices);
        self.restyle(d.appearance.as_mut().unwrap(), whole, &word_ids);
        self.passes(d, source)?;
        self.words(d, source, whole)
    }

    fn declare(
        &self,
        d: &mut Document,
    ) -> std::result::Result<(Vec<String>, bool, BTreeSet<String>), Reason> {
        let music = &mut d.music;
        let part = music
            .parts
            .iter_mut()
            .find(|p| p.id.as_ref() == Some(&self.part))
            .ok_or("its part is missing")?;
        let mut voices = vec![];
        part.voices.retain(|v| {
            if v.staff == self.staff {
                voices.push(v.id.clone().unwrap());
                false
            } else {
                true
            }
        });
        let whole = part.staves.len() == 1;
        if whole {
            music.parts.retain(|p| p.id.as_ref() != Some(&self.part))
        } else {
            part.staves.retain(|s| s.id.as_ref() != Some(&self.staff));
        }
        let host = music
            .parts
            .iter_mut()
            .find(|p| p.id.as_ref() == Some(&self.host))
            .ok_or("the singing part is missing")?;
        let appearance = d.appearance.get_or_insert_with(Appearance::default);
        let mut word_ids = BTreeSet::new();
        for r in &self.runs {
            let mut word = None;
            for m in r.bars.clone() {
                let Some(text) = music.measures[m]
                    .directions
                    .as_mut()
                    .and_then(|d| d.text.as_mut())
                else {
                    continue;
                };
                text.retain(|a| {
                    if (a.staff == self.staff || a.staff == self.host_staff)
                        && m == r.bars.start
                        && lead(&a.text)
                        && word.as_ref().is_none_or(|t| t == &a.text)
                    {
                        word = Some(a.text.clone());
                        if let Some(id) = &a.id {
                            word_ids.insert(id.clone());
                        }
                        return false;
                    }
                    true
                })
            }
            push(
                &mut host.ossia,
                Ossia {
                    id: Some(r.group.clone()),
                    kind: if self.verse.is_some() {
                        OssiaKind::Merge
                    } else {
                        OssiaKind::Choice
                    },
                    staves: vec![OssiaStaff {
                        id: Some(r.staff.clone()),
                        host: self.host_staff.clone(),
                    }],
                    main_voices: None,
                    text: word.or_else(|| self.title.clone()),
                },
            );
            for v in &r.voices {
                host.voices.push(Voice {
                    id: Some(v.clone()),
                    staff: r.staff.clone(),
                });
            }
            if self.below || !self.small || !r.clef {
                push(
                    &mut appearance.ossia,
                    OssiaStyle {
                        of: r.group.clone(),
                        side: self.below.then_some(OssiaSide::Below),
                        size: (!self.small).then_some(NotationSize::Full),
                        print_clef: (!r.clef).then_some(false),
                        print_key: (!r.clef).then_some(false),
                        barline_link: None,
                        enclosure: None,
                        color: None,
                        font: None,
                    },
                );
            }
        }
        Ok((voices, whole, word_ids))
    }
    pub(super) fn owns(&self, id: &str, whole: bool) -> bool {
        id == self.staff || whole && id == self.part
    }

    // Every appearance has its own declaration and voice names, so even
    // a later passage in the same lane has an independent choice.
    fn reassign(&self, music: &mut Music, voices: &[String]) {
        for (m, b) in music.measures.iter_mut().enumerate() {
            let run = self.at(m);
            if let Some(rows) = &mut b.voices {
                rows.0.retain_mut(|(name, _)| {
                    let Some(i) = voices.iter().position(|v| v == name) else {
                        return true;
                    };
                    let Some(r) = run else { return false };
                    name.clone_from(&r.voices[i]);
                    true
                });
            }
            if let Some(ct) = &mut b.context {
                if let Some(a) = &mut ct.clef {
                    a.retain_mut(|t| {
                        if t.staff != self.staff {
                            return true;
                        }
                        if let Some(g) = run {
                            t.staff = g.staff.clone();
                            true
                        } else {
                            false
                        }
                    })
                }
            }
        }
    }
    fn restyle(&self, appearance: &mut Appearance, whole: bool, word_ids: &BTreeSet<String>) {
        let direct = |t: &str| self.owns(t, whole);
        if let Some(rows) = &mut appearance.staff {
            rows.retain(|t| t.of != self.staff)
        }
        if let Some(rows) = &mut appearance.time_form {
            rows.retain(|t| !t.scope.as_deref().is_some_and(direct))
        }
        if let Some(rows) = &mut appearance.part_label {
            rows.retain(|t| !whole || t.of != self.part)
        }
        if let Some(rows) = &mut appearance.direction {
            rows.retain(|t| !word_ids.contains(&t.of))
        }
        if let Some(rows) = &mut appearance.span {
            rows.retain(|t| !word_ids.contains(&t.of))
        }
        if let Some(rows) = &mut appearance.display_staff {
            rows.retain_mut(|t| {
                if t.staff == self.staff {
                    t.staff.clone_from(&self.host_staff);
                }
                !word_ids.contains(&t.of)
            })
        }
    }
}

pub(super) fn lead(raw: &str) -> bool {
    let s = raw.trim().to_lowercase();
    matches!(
        s.trim_end_matches(['.', ':']),
        "ossia" | "oppure" | "or" | "facilité" | "facilite" | "facile"
    ) || s.starts_with("ossia ")
        || s.starts_with("ossia\n")
}
