//! A printed note can cover a longer interval than the hidden copy. It can
//! take an attachment only at the same attack, and only if it is unambiguous.
use super::*;
use crate::common::playback::{Action, Review};
use ties::Place;

pub(super) type Attack<'a, 'i> = crate::common::playback::Event<'a, Anchor<'a, 'i>, usize>;

type Anchor<'a, 'i> = (Xml<'a, 'i>, Place);

#[derive(Default)]
pub(super) struct Preview<'a, 'i> {
    pub partners: BTreeMap<usize, Xml<'a, 'i>>,
    pub actions: BTreeMap<usize, Action>,
    pub redirected_heads: BTreeSet<usize>,
    pub moved_rows: BTreeSet<usize>,
    pub missing_ties: BTreeSet<usize>,
    pub lyrics: BTreeMap<usize, Vec<Xml<'a, 'i>>>,
    heads: BTreeMap<usize, Vec<Anchor<'a, 'i>>>,
    pub chords: BTreeMap<usize, Vec<Anchor<'a, 'i>>>,
}

pub(super) fn sign_name(n: Xml<'_, '_>) -> Option<&'static str> {
    Some(match n.tag_name().name() {
        "Fingering" => "fingering",
        "Accidental" => "accidental",
        "LaissezVib" => "let-ring mark",
        "Symbol" => "symbol",
        "Spanner" if n.attribute("type") == Some("Tie") || child(n, "prev").is_some() => {
            return None
        }
        "Spanner" if n.attribute("type") == Some("Glissando") => "slide",
        "Spanner" => "curve end",
        "Articulation" => "articulation",
        "Ornament" => "ornament",
        "Fermata" => "fermata",
        "Breath" => "breath mark",
        "TremoloSingleChord" | "TremoloTwoChord" => "tremolo",
        "Arpeggio" => "arpeggio",
        "ChordLine" => "chord line",
        "Tuplet" | "endTuplet" => "tuplet bracket",
        _ => return None,
    })
}

// A slur ends at an attack. Staccato dots can remain printed at that
// attack even when only the head is suppressed.
pub(super) fn printed_attack(sign: Xml<'_, '_>) -> bool {
    match sign.tag_name().name() {
        "Spanner" => sign.attribute("type") == Some("Slur"),
        "Articulation" => matches!(
            marks::glyph(sign),
            "articStaccatoAbove" | "articStaccatoBelow"
        ),
        _ => false,
    }
}

fn dropped(reader: &mut Reader<'_, '_>, sign: Xml<'_, '_>, place: Place) {
    if let Some(name) = sign_name(sign) {
        reader.warn(
            sign,
            HIDDEN_NOTE_MARK_DROPPED,
            format!(
                "Left out the {name} on a hidden note in measure {}, staff {}, voice {}",
                place.bar + 1,
                place.staff + 1,
                place.voice + 1
            ),
        );
    }
}

impl<'a, 'i: 'a> Preview<'a, 'i> {
    pub(super) fn removal(&self, n: Xml<'_, '_>) -> Result<Option<&'static str>> {
        match self.actions.get(&n.range().start) {
            Some(Action::Refuse) => Err(at(
                n,
                HIDDEN_NON_CUE_NOTE,
                "A hidden note can sound. Use --hidden-notes drop or show",
            )),
            Some(Action::Copy) => Ok(Some("the printed music already accounts for its sound")),
            Some(Action::Silent) => Ok(Some("it is silent")),
            Some(Action::Drop) => Ok(Some("you chose to leave out hidden notes")),
            _ => Ok(None),
        }
    }

    pub(super) fn message(&self, n: Xml<'_, '_>, reason: &str, site: &str) -> String {
        let mut message = format!("Left out a hidden note in {site} because {reason}");
        if self.missing_ties.contains(&n.range().start) {
            message.push_str(". Its tie is missing")
        }
        message
    }

    fn preserve(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        events: &[Attack<'a, 'i>],
        review: &Review<'_>,
    ) {
        let mut chords = BTreeMap::new();
        for e in events {
            let (note, place) = e.note;
            let chord = note.parent_element().expect("a note of a chord");
            let key = note.range().start;
            let offset = chord.range().start;
            if e.printed {
                chords.insert(offset, None);
                continue;
            }
            let action = review.decide(e, reader.input.options.hidden_notes);
            self.actions.insert(key, action);
            if !matches!(action, Action::Copy | Action::Silent | Action::Drop) {
                chords.insert(offset, None);
                continue;
            }
            let partner = review
                .printed
                .get(&(e.start, e.grace, e.sound))
                .copied()
                .flatten()
                .map(|j| events[j].note.0)
                .filter(|n| !e.grace && value(*n, "tpc") == value(note, "tpc"));
            let has_tie = |n| {
                children(n, "Spanner").any(|s| s.attribute("type") == Some("Tie") && !hidden(s))
            };
            if (reader.carry.ties.intended_end(place) || has_tie(note))
                && partner.is_none_or(has_tie)
            {
                self.missing_ties.insert(key);
            }
            let destination = partner.and_then(|n| n.parent_element());
            chords
                .entry(offset)
                .and_modify(|slot| {
                    if slot.is_some_and(|(_, _, dest)| dest != destination) {
                        *slot = Some((chord, place, None));
                    }
                })
                .or_insert(Some((chord, place, destination)));
            if let Some(target) = partner {
                self.redirected_heads.insert(key);
                self.heads
                    .entry(target.range().start)
                    .or_default()
                    .push((note, place));
            }
            for sign in elements(note).filter(|n| !hidden(*n)) {
                if partner.is_none()
                    || matches!(sign.tag_name().name(), "Symbol" | "LaissezVib" | "Spanner")
                {
                    dropped(reader, sign, place);
                }
            }
        }
        for (chord, mut place, destination) in chords.into_values().flatten() {
            place.head = 0;
            for sign in elements(chord).filter(|n| !hidden(*n)) {
                if destination.is_none() || !printed_attack(sign) {
                    dropped(reader, sign, place);
                }
            }
            if let Some(host) = destination {
                let key = host.range().start;
                self.chords.entry(key).or_default().push((chord, place));
                for row in children(chord, "Lyrics") {
                    self.moved_rows.insert(row.range().start);
                    self.lyrics.entry(key).or_default().push(row);
                }
            }
        }
    }

    pub(super) fn restore_heads(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        host: Xml<'a, 'i>,
        head: &mut Head,
    ) -> Result<()> {
        for (note, place) in self.heads.remove(&host.range().start).unwrap_or_default() {
            for sign in elements(note).filter(|n| !hidden(*n)) {
                match sign.tag_name().name() {
                    "Fingering" => fingering::finger(reader, sign, head),
                    "Accidental" if child(host, "Accidental").is_none() => {
                        accidentals::observe(reader, sign, head)
                    }
                    _ => (),
                }
            }
            if reader.carry.ties.intended_end(place)
                || children(note, "Spanner").any(|s| s.attribute("type") == Some("Tie"))
            {
                if self.missing_ties.contains(&note.range().start) {
                    reader.carry.ties.omit(note, place)?;
                } else {
                    let id = marks::name(head, &reader.out.names);
                    reader.carry.ties.head(note, place, &reader.out.names)?;
                    reader.carry.ties.redirect(place, id, note)?;
                }
            }
        }
        Ok(())
    }
}

impl<'a, 'i: 'a> Reader<'a, 'i> {
    // A staff-wide change also applies to the voices preceding it in the file.
    pub(super) fn staff_changes(
        &mut self,
        tracks: std::ops::Range<usize>,
        m: usize,
        stretch: &[Rational],
    ) -> Result<()> {
        for j in tracks.clone() {
            let bar = self.input.staffs[j].bars[m];
            if !bar.descendants().any(|e| {
                e.has_tag_name("Ottava")
                    || e.has_tag_name("InstrumentChange")
                    || e.has_tag_name("Clef") && self.input.staffs[j].kit.is_some()
            }) {
                continue;
            }
            let mut ratio = stretch[j];
            for v in children(bar, "voice") {
                let mut cursor = cursor::Cursor::new(ratio, self.input.lengths[m]);
                for n in elements(v) {
                    cursor.step(n)?;
                    let pos = Position {
                        bar: m,
                        at: cursor.at,
                    };
                    if n.has_tag_name("Clef") && value(n, "isCourtesy") != Some("1") {
                        if let (Some(kit), Some(kind)) =
                            (&mut self.input.staffs[j].kit, percussion::clef_type(n))
                        {
                            kit.clef(pos, kind);
                        }
                    } else if n.has_tag_name("InstrumentChange") {
                        if let (Some(kit), Some(inst)) =
                            (&mut self.input.staffs[j].kit, child(n, "Instrument"))
                        {
                            kit.change(pos, inst)?;
                        }
                    } else if n.has_tag_name("Spanner") && n.attribute("type") == Some("Ottava") {
                        self.octave_line(n, j, pos)?;
                    }
                }
                ratio = cursor.stretch;
            }
        }
        Ok(())
    }

    /// Playback copies may be in a different voice or staff of this part.
    /// Always scan the original printed rows, before --hidden-notes can reveal a head.
    pub(super) fn preview(
        &mut self,
        tracks: std::ops::Range<usize>,
        m: usize,
        stretch: &[Rational],
    ) -> Result<hidden_notes::Preview<'a, 'i>> {
        let mut copies = hidden_notes::Preview::default();
        self.staff_changes(tracks.clone(), m, stretch)?;
        let mut events = vec![];
        for j in tracks {
            let mut ratio = stretch[j];
            for (v, voice) in children(self.input.staffs[j].bars[m], "voice").enumerate() {
                let mut line = rhythm::VoiceReader::new(
                    j,
                    m,
                    v,
                    cursor::Cursor::new(ratio, self.input.lengths[m]),
                    &mut copies,
                );
                line.scan(self, voice, &mut events)
                    .map_err(|e| line.place(0, None).locate(e, xml::location(voice)))?;
                ratio = line.cursor.stretch;
            }
        }

        let review = crate::common::playback::prepare(&mut events, |_| vec![]);
        for &(hidden, printed) in &review.pairs {
            let from = events[hidden].note.0;
            copies
                .partners
                .insert(from.range().start, events[printed].note.0);
        }
        copies.preserve(self, &events, &review);
        Ok(copies)
    }
}
