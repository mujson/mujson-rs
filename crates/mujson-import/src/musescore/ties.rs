use super::*;

/// Offsets are relative to the owning track, even for notes drawn on another staff.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Place {
    pub staff: i32,
    pub voice: i32,
    pub bar: i32,
    pub beat: Rational,
    pub head: i32,
    pub grace: Option<i32>,
}

impl Place {
    /// Attach the musical address at the voice boundary, or at the anchor
    /// for errors raised later when matching the two ends of a curve.
    pub(super) fn locate(
        self,
        mut error: crate::ImportError,
        fallback: (usize, usize),
    ) -> crate::ImportError {
        if let Some(first) = error.diagnostics.first_mut() {
            first.location.get_or_insert(fallback);
            first.message.insert_str(
                0,
                &format!(
                    "Check measure {}, staff {}, voice {}. ",
                    self.bar + 1,
                    self.staff + 1,
                    self.voice + 1
                ),
            );
        }
        error
    }

    pub(super) fn target(mut self, loc: Xml<'_, '_>) -> Result<Self> {
        for (field, tag) in [
            (&mut self.staff, "staves"),
            (&mut self.voice, "voices"),
            (&mut self.bar, "measures"),
            (&mut self.head, "notes"),
        ] {
            *field = field
                .checked_add(number(loc, tag, INVALID)?.unwrap_or(0))
                .ok_or_else(|| at(loc, INVALID, "This line points outside the score"))?;
        }
        self.beat = xml::add(
            loc,
            self.beat,
            context::whole(loc, value(loc, "fractions").unwrap_or("0"))?,
        )?;
        self.grace = number(loc, "grace", INVALID)?;
        Ok(self)
    }
}

type Site = (usize, usize);

struct Tip {
    style: Option<TieStyle>,
    here: Place,
    other: Place,
    pitch: i32,
    name: String,
    site: Site,
}

impl Tip {
    fn unresolved(&self, end: bool) -> crate::ImportError {
        let direction = if end { "end" } else { "beginning" };
        let error = xml::failure(
            UNSUP,
            Some(self.site),
            format!(
                "Check the {direction} of the tie. There is no matching endpoint of this \
         pitch at the written position"
            ),
        );
        self.here.locate(error, self.site)
    }
}

#[derive(Default)]
pub(super) struct Links {
    ends: BTreeMap<Place, Tip>,
    silent: BTreeSet<Place>,
    removed: BTreeSet<Place>,
    replacements: BTreeMap<Place, (i32, String)>,
    incoming: BTreeSet<Place>,
    starts: Vec<Tip>,
}

impl Links {
    // A forward address is sufficient on a suppressed end when there is
    // just one printed attack. A written reverse address must still agree.
    pub(super) fn expect_ends(&mut self, note: Xml<'_, '_>, pos: Place) -> Result<()> {
        for next in children(note, "Spanner")
            .filter(|s| s.attribute("type") == Some("Tie"))
            .filter_map(|s| child(s, "next"))
        {
            self.incoming
                .insert(pos.target(child(next, "location").unwrap_or(next))?);
        }
        Ok(())
    }

    pub(super) fn intended_end(&self, place: Place) -> bool {
        self.incoming.contains(&place)
    }

    pub(super) fn redirect(&mut self, place: Place, name: String, note: Xml<'_, '_>) -> Result<()> {
        self.replacements
            .insert(place, (integer(note, "pitch")?, name));
        Ok(())
    }

    pub(super) fn omit(&mut self, node: Xml<'_, '_>, pos: Place) -> Result<()> {
        self.removed.insert(pos);
        self.silent.insert(pos);
        for next in children(node, "Spanner")
            .filter(|s| s.attribute("type") == Some("Tie"))
            .filter_map(|s| child(s, "next"))
        {
            self.silent
                .insert(pos.target(child(next, "location").unwrap_or(next))?);
        }
        Ok(())
    }

    pub(super) fn head(
        &mut self,
        node: Xml<'_, '_>,
        pos: Place,
        names: &SourceNames<'_>,
    ) -> Result<Option<String>> {
        let mut id = None;
        for sp in children(node, "Spanner").filter(|s| s.attribute("type") == Some("Tie")) {
            if child(sp, "Tie").is_some_and(hidden) {
                if let Some(next) = child(sp, "next") {
                    self.silent
                        .insert(pos.target(child(next, "location").unwrap_or(next))?);
                }
                continue;
            }
            let name = marks::note_id(&mut id, names);
            if let Some(next) = child(sp, "next") {
                let loc = child(next, "location").unwrap_or(next);
                let target = pos.target(loc)?;
                if target.staff < 0
                    || target.bar < 0
                    || !(0..4).contains(&target.voice)
                    || target.head < 0
                {
                    return Err(at(node, UNSUP, "The tie points outside the score"));
                }
                if target == pos {
                    return Err(at(node, UNSUP, "The tie returns to its own note"));
                }
                let style = child(sp, "Tie").and_then(tie_style);
                self.incoming.insert(target);
                self.starts.push(Tip {
                    style,
                    here: pos,
                    other: target,
                    name: name.clone(),
                    pitch: integer(node, "pitch")?,
                    site: xml::location(node),
                });
            }
            if let Some(prev) = child(sp, "prev") {
                let other = pos.target(child(prev, "location").unwrap_or(prev))?;
                let end = Tip {
                    style: None,
                    here: pos,
                    other,
                    name: name.clone(),
                    pitch: integer(node, "pitch")?,
                    site: xml::location(node),
                };
                if self.ends.insert(pos, end).is_some() {
                    return Err(at(node, UNSUP, "Two ties end on the same head"));
                }
            }
        }
        Ok(id)
    }

    pub(super) fn resolve(
        &mut self,
        origins: &mut Origins,
        look: &mut Appearance,
        notices: &mut Vec<Diagnostic>,
        spans: &mut Spans,
    ) -> Result<()> {
        for mut start in self.starts.drain(..) {
            if self.silent.contains(&start.other) {
                if self.removed.contains(&start.other) {
                    let at = start.here;
                    let message = format!(
                        "Left out the tie starting in measure {}, staff {}, voice {}. \
                         Its hidden end has no unambiguous printed note at the same pitch and time",
                        at.bar + 1,
                        at.staff + 1,
                        at.voice + 1
                    );
                    let info = Diagnostic::new(
                        HIDDEN_NOTE_MARK_DROPPED,
                        mujson_core::Severity::Info,
                        "",
                        message,
                    );
                    notices.push(info.with_location(start.site));
                }
                continue;
            }
            let mut end = if let Some(end) = self.ends.remove(&start.other) {
                end
            } else if let Some((_, name)) = self
                .replacements
                .get(&start.other)
                .filter(|(pitch, _)| *pitch == start.pitch)
            {
                Tip {
                    style: None,
                    here: start.other,
                    other: start.here,
                    pitch: start.pitch,
                    name: name.clone(),
                    site: start.site,
                }
            } else {
                return Err(start.unresolved(true));
            };
            // The reverse location addresses the same start, including
            // the head within the chord and any grace index.
            if start.pitch != end.pitch || end.other != start.here {
                return Err(start.unresolved(true));
            }
            for tip in [&mut start, &mut end] {
                if let Some((_, id)) = self.replacements.get(&tip.here) {
                    tip.name.clone_from(id);
                }
            }
            connect(spans, start, end, origins, look);
        }
        if let Some(end) = self
            .ends
            .values()
            .find(|t| !self.silent.contains(&t.here) && !self.silent.contains(&t.other))
        {
            return Err(end.unresolved(false));
        }
        Ok(())
    }
}

impl Reader<'_, '_> {
    // When an octave line changes register between tied chords, an end
    // can still point to the old printed height. As for an orphaned
    // MusicXML start, require the same sounding pitch at the written cut.
    // The reciprocal address fixes the destination chord and track.
    pub(super) fn octave_tie_end(
        &mut self,
        here: Place,
        index: usize,
        seen: &[Xml<'_, '_>],
        heads: &mut [Head],
    ) {
        let Some(end) = self.carry.ties.ends.get(&here) else {
            return;
        };
        let source = end.other;
        if source.staff != here.staff
            || source.voice != here.voice
            || source.grace.is_some()
            || source.bar < 0
            || (source.bar, source.beat) >= (here.bar, here.beat)
        {
            return;
        }
        let prior = self.octave(
            source.staff as usize,
            Position {
                bar: source.bar as usize,
                at: source.beat,
            },
        );
        let current = self.octave(
            here.staff as usize,
            Position {
                bar: here.bar as usize,
                at: here.beat,
            },
        );
        if prior == current {
            return;
        }
        let note = seen[index];
        let Some(pitch) = end
            .pitch
            .checked_add(prior)
            .and_then(|v| v.checked_sub(current))
        else {
            return;
        };
        let mut candidates = seen.iter().copied().enumerate().filter(|(_, h)| {
            value(*h, "pitch").and_then(|v| v.parse::<i32>().ok()) == Some(pitch)
                && value(*h, "tpc") == value(note, "tpc")
                && !children(*h, "Spanner")
                    .any(|s| s.attribute("type") == Some("Tie") && child(s, "prev").is_some())
        });
        let Some((j, _)) = candidates.next() else {
            return;
        };
        if candidates.next().is_some() {
            return;
        }
        let target = marks::name(&mut heads[j], &self.out.names);
        self.carry
            .ties
            .ends
            .get_mut(&here)
            .expect("recorded tie end")
            .name = target;
        self.warn(
            note,
            SOURCE_REPAIRED,
            format!(
                "In measure {}, staff {}, moved the tie end to the only head of the same \
         sounding pitch across the octave change",
                here.bar + 1,
                here.staff + 1
            ),
        );
    }
}

fn connect(spans: &mut Spans, start: Tip, end: Tip, origins: &mut Origins, look: &mut Appearance) {
    let from = start.name;
    let to = end.name;
    origins.tie(
        spans.tie.as_ref().map_or(0, Vec::len),
        (from.clone(), to.clone()),
        crate::common::notices::TieOrigin {
            location: start.site,
            mixed_cue: None,
        },
    );
    if let Some(mut style) = start.style {
        style.of = from.clone();
        style.to = to.clone();
        push(&mut look.tie, style);
    }
    push(&mut spans.tie, Tie { from, to });
}

fn tie_style(n: Xml<'_, '_>) -> Option<TieStyle> {
    let (placement, line_type) = curves::arc(n);
    let color = notes::note_color(n);
    (placement.is_some() || line_type.is_some() || color.is_some()).then(|| TieStyle {
        of: String::new(),
        to: String::new(),
        placement,
        line_type,
        color,
        size: None,
        print_start: None,
        dash_length: None,
        space_length: None,
        segments: None,
    })
}
