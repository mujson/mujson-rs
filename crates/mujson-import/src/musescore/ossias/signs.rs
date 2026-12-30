// Core 5.3 and 10.8. Note-anchored signs follow the original head ids.
// For cuts, decide ownership before the source staff disappears. The core
// checks both endpoints and the exact offsets, including partial bars.
use super::*;

impl Plan {
    pub(super) fn signs(
        &self,
        doc: &mut Document,
        voices: &[String],
        whole: bool,
        removed: &mut BTreeSet<String>,
        losses: &mut Losses,
    ) -> std::result::Result<(), Reason> {
        self.bar_signs(&mut doc.music.measures, voices, whole, removed, losses)?;
        let music = &mut doc.music;
        let direct = |s: &str| self.owns(s, whole);
        let Some(spans) = &mut music.spans else {
            return Ok(());
        };
        let bar_of = |cut: &str| {
            let (id, offset) = cut.split_once('@').unwrap_or((cut, "0"));
            music
                .measures
                .iter()
                .position(|m| m.id.as_deref() == Some(id))
                .map(|i| i + usize::from(offset == "end"))
        };
        let passage = |cut: &str| bar_of(cut).and_then(|i| self.at(i));
        if let Some(rows) = &mut spans.hairpin {
            rows.retain_mut(|p| {
                let Some(lane) = self.lane_index(p.scope.as_deref(), voices, whole) else {
                    return true;
                };
                if let Some(r) = passage(&p.from) {
                    p.scope = Some(r.voices[lane].clone());
                    return true;
                }
                losses.insert(
                    "Left out a hairpin outside the ossia so it does not change the main voice",
                );
                removed.extend(p.id.clone());
                false
            });
        }
        for p in spans.octave_line.iter_mut().flatten() {
            if p.staff == self.staff {
                let Some(r) = passage(&p.from) else {
                    return Err("an octave line begins outside the ossia");
                };
                p.staff.clone_from(&r.staff);
            }
        }
        if let Some(rows) = &mut spans.line {
            let mut seen = BTreeSet::new();
            for p in rows.iter().filter(|p| {
                p.scope.as_ref() == Some(&self.host_staff) || p.scope.as_ref() == Some(&self.host)
            }) {
                seen.insert((p.from.clone(), p.to.clone(), p.text.clone()));
            }
            rows.retain_mut(|p| {
                if !p.scope.as_deref().is_some_and(direct) {
                    return true;
                }
                // A position line is not one of the spans allowed by 10.8.
                losses
                    .insert("Combined printed text lines from the extra staff with the main staff");
                if !seen.insert((p.from.clone(), p.to.clone(), p.text.clone())) {
                    removed.extend(p.id.clone());
                    return false;
                }
                p.scope = Some(self.host_staff.clone());
                true
            });
        }
        Ok(())
    }

    fn bar_signs(
        &self,
        measures: &mut [Measure],
        voices: &[String],
        whole: bool,
        removed: &mut BTreeSet<String>,
        losses: &mut Losses,
    ) -> std::result::Result<(), Reason> {
        let direct = |s: &str| self.owns(s, whole);
        for (m, bar) in measures.iter_mut().enumerate() {
            let run = self.at(m);
            // The passage shares the host's meter, key and barlines. Never
            // overwrite a different host context merely to remove the staff.
            if let Some(ctx) = &mut bar.context {
                if let Some(keys) = &mut ctx.key {
                    for k in keys
                        .iter()
                        .filter(|k| k.scope.as_deref().is_some_and(direct))
                    {
                        if !keys.iter().any(|h| {
                            h.at == k.at
                                && h.key == k.key
                                && h.scope
                                    .as_ref()
                                    .is_none_or(|s| s == &self.host || s == &self.host_staff)
                        }) {
                            return Err("its key signature differs from the main staff");
                        }
                    }
                    keys.retain(|k| !k.scope.as_deref().is_some_and(direct));
                }
                if let Some(times) = &mut ctx.time {
                    for t in times.iter().filter(|t| direct(&t.scope)) {
                        if !times.iter().any(|h| {
                            (h.scope == self.host || h.scope == self.host_staff) && h.time == t.time
                        }) {
                            return Err("its meter differs from the main staff");
                        }
                    }
                    times.retain(|t| !direct(&t.scope));
                }
            }
            if let Some(bars) = &mut bar.barlines {
                bars.retain_mut(|r| {
                    if !r.scope.as_deref().is_some_and(direct) {
                        return true;
                    }
                    losses.insert("Combined barlines from the extra staff with the main staff");
                    r.scope = Some(self.host_staff.clone());
                    true
                });
            }
            if let Some(d) = &mut bar.directions {
                self.directions(d, run, voices, whole, removed, losses);
            }
        }
        Ok(())
    }

    // A voice-specific instruction follows its original lane. A staff or
    // part instruction uses the leading voice to stay inside the reading.
    fn lane_index(&self, scope: Option<&str>, voices: &[String], whole: bool) -> Option<usize> {
        let id = scope?;
        if self.owns(id, whole) {
            return Some(0);
        }
        voices.iter().position(|v| v == id)
    }

    fn directions(
        &self,
        d: &mut Directions,
        run: Option<&Passage>,
        voices: &[String],
        whole: bool,
        removed: &mut BTreeSet<String>,
        losses: &mut Losses,
    ) {
        if let Some(rows) = &mut d.dynamic {
            rows.retain_mut(|dy| {
                let Some(lane) = self.lane_index(dy.scope.as_deref(), voices, whole) else {
                    return true;
                };
                if let Some(p) = run {
                    dy.scope = Some(p.voices[lane].clone());
                    return true;
                }
                losses.insert(
                    "Left out dynamics outside the ossia so they do not change the main voice",
                );
                removed.extend(dy.id.clone());
                false
            });
        }
        // These three records can name an ordinary staff only. Compare the
        // actual sign at its cut, independently of source order and ids.
        macro_rules! host {
            ($rows:expr, $row:ident, $key:expr, $message:literal) => {
                if let Some(rows) = &mut $rows {
                    let mut seen = Vec::new();
                    for $row in rows.iter().filter(|a| a.staff == self.host_staff) {
                        seen.push(($row.at.clone().unwrap_or_else(|| "0".into()), $key));
                    }
                    rows.retain_mut(|$row| {
                        if $row.staff != self.staff {
                            return true;
                        }
                        losses.insert($message);
                        let key = ($row.at.clone().unwrap_or_else(|| "0".into()), $key);
                        if seen.contains(&key) {
                            removed.extend($row.id.clone());
                            return false;
                        }
                        seen.push(key);
                        $row.staff.clone_from(&self.host_staff);
                        true
                    });
                }
            };
        }
        host!(
            d.text, t, t.text.clone(),
            "Combined words from the extra staff with the main staff, keeping identical words at the same moment once"
        );
        host!(
            d.harmony,
            h,
            (h.value.clone(), h.text.clone()),
            "Combined chord symbols from the extra staff with the main staff"
        );
        host!(
            d.figured_bass,
            b,
            b.figures.clone(),
            "Combined figured bass from the extra staff with the main staff"
        );
    }
}
