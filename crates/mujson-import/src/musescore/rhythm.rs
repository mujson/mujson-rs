use super::cursor::{Cursor, Duration, Kind};
use super::*;
use crate::common::playback::{Event, Sound};
use crate::xml::{add, div};

pub(super) struct VoiceReader<'p, 'a, 'i> {
    pub(super) copies: &'p mut hidden_notes::Preview<'a, 'i>,
    pub(super) voice_side: Option<StemDirection>,
    lane: beams::Lane,
    grace_lane: beams::Lane,
    pub staff: usize,
    pub bar: usize,
    pub(super) voice: usize,
    pub cursor: Cursor,
    tremolo: Option<(String, u8)>,
    graces: Vec<Grace>,
    tail: Vec<Grace>,
    pub(super) pending: Vec<(Mark, Option<Placement>, Option<&'static str>)>,
}

pub(super) enum Sign {
    Line,
    Direction,
    Fermata,
    Capo,
    Text,
    Dynamic,
}

/// Both a normal voice and a second view use this dispatch.
pub(super) fn instruction(node: Xml<'_, '_>) -> Option<Sign> {
    match node.tag_name().name() {
        "Spanner"
            if matches!(
                node.attribute("type"),
                Some("HairPin" | "Pedal" | "PartialLyricsLine" | "TextLine" | "GradualTempoChange")
            ) =>
        {
            Some(Sign::Line)
        }
        "Breath" | "Fermata" | "Spanner" if !hidden(node) => Some(Sign::Direction),
        "Symbol" if value(node, "name").is_some_and(|name| name.starts_with("fermata")) => {
            Some(Sign::Fermata)
        }
        "Capo" => Some(Sign::Capo),
        "Expression" | "Sticking" | "StaffText" | "SystemText" | "Tempo" | "PlayTechAnnotation"
        | "RehearsalMark" | "Symbol" | "Harmony" | "FiguredBass" => Some(Sign::Text),
        "Dynamic" => Some(Sign::Dynamic),
        _ => None,
    }
}
pub(super) fn written(node: Xml<'_, '_>) -> Result<(WrittenValue, Option<u8>)> {
    let kind = match value(node, "durationType") {
        Some("measure") if node.has_tag_name("Rest") => "measure",
        Some("longa") => "long",
        Some(name) => common::durations::written_type(name)
            .ok_or_else(|| at(node, UNSUP, "This written note value cannot be read"))?,
        None => {
            return Err(at(
                node,
                INVALID,
                "Give this note or rest a written duration",
            ))
        }
    };
    let dots = number::<u8>(node, "dots", INVALID)?;
    if dots.unwrap_or(0) > 8 {
        return Err(at(node, INVALID, "Check the number of dots"));
    }
    Ok((
        kind.parse()
            .map_err(|_| at(node, INVALID, "Check this note value"))?,
        dots,
    ))
}

pub(super) fn pitch(shift: i32, node: Xml<'_, '_>, concert_view: bool) -> Result<(i32, String)> {
    let midi = integer(node, "pitch")?;
    let concert = integer(node, "tpc")?;
    let written = number::<i32>(node, "tpc2", INVALID)?;
    // An alternate spelling in the same pitch class is the spelling on the page.
    let tpc = written
        .filter(|_| !concert_view)
        .filter(|x| x.rem_euclid(12) == concert.rem_euclid(12))
        .unwrap_or(concert);
    let bad = || at(node, INVALID, "Check the spelling and octave of this pitch");
    if !(0..=127).contains(&midi) {
        return Err(bad());
    }
    let (name, semitones) = spelling(tpc).ok_or_else(bad)?;
    // Check the source value before shifting it, even during playback review.
    let sound = midi
        .checked_add(shift)
        .filter(|n| (0..=127).contains(n))
        .ok_or_else(bad)?;
    let base = sound - semitones;
    if base % 12 != 0 {
        return Err(bad());
    }
    Ok((sound, format!("{name}{}", base / 12 - 1)))
}

pub(super) fn grace(node: Xml<'_, '_>) -> Option<(&'static str, bool, bool)> {
    elements(node).find_map(|x| {
        Some(match x.tag_name().name() {
            "acciaccatura" => ("8", true, false),
            "appoggiatura" => ("8", false, false),
            "grace4" => ("4", false, false),
            "grace16" => ("16", false, false),
            "grace32" => ("32", false, false),
            "grace8after" => ("8", false, true),
            "grace16after" => ("16", false, true),
            "grace32after" => ("32", false, true),
            _ => return None,
        })
    })
}

impl<'p, 'a, 'i: 'a> VoiceReader<'p, 'a, 'i> {
    pub(super) fn new(
        staff: usize,
        bar: usize,
        voice: usize,
        cursor: Cursor,
        copies: &'p mut hidden_notes::Preview<'a, 'i>,
    ) -> Self {
        Self {
            copies,
            voice_side: None,
            lane: beams::Lane::default(),
            grace_lane: beams::Lane::default(),
            staff,
            bar,
            voice,
            cursor,
            tremolo: None,
            graces: vec![],
            tail: vec![],
            pending: vec![],
        }
    }
    pub(super) fn read(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        voice: Xml<'a, 'i>,
    ) -> Result<Vec<Item>> {
        self.voice_side = placement::voice_index(voice).map(|i| {
            if i % 2 == 0 {
                StemDirection::Up
            } else {
                StemDirection::Down
            }
        });
        let mut nodes = elements(voice);
        // Trailing cursor moves need no space after the last item.
        let mut items = Vec::new();
        self.group(reader, &mut nodes, &mut items)?;
        self.cursor.finish()?;
        self.cursor.at = self.cursor.beat;
        if !self.pending.is_empty() {
            self.close_marks(reader, voice, &mut items)?;
        }
        if self.tremolo.is_some() {
            return Err(at(
                voice,
                UNSUP,
                "The two-note tremolo lacks its second chord",
            ));
        }
        if !self.graces.is_empty() || !self.tail.is_empty() {
            return Err(at(voice, UNSUP, "Check the main note of the grace group"));
        }
        std::mem::take(&mut self.lane).finish_measure(reader, self);
        Ok(items)
    }

    pub(super) fn position(&self) -> Position {
        Position {
            bar: self.bar,
            at: self.cursor.at,
        }
    }

    pub(super) fn place(&self, head: usize, grace: Option<i32>) -> ties::Place {
        ties::Place {
            staff: self.staff as i32,
            voice: self.voice as i32,
            bar: self.bar as i32,
            beat: self.cursor.at,
            head: head as i32,
            grace,
        }
    }
    pub(super) fn scan(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        voice: Xml<'a, 'i>,
        events: &mut Vec<hidden_notes::Attack<'a, 'i>>,
    ) -> Result<()> {
        let mut first = None;
        for node in elements(voice) {
            let time = self.cursor.step(node)?;
            let (index, duration, paired) = match time.kind {
                Kind::Grace { index, .. } => (Some(index), Rational::ZERO, false),
                Kind::Timed(t) => (None, t.duration, t.paired),
                _ => continue,
            };
            let place = self.place(0, index);
            if index.is_none() {
                reader.carry.curves.collect_targets(node, place)?;
                // A rest can start a slur. Its printed end may already
                // have been visited in another staff. Reserve the anchor
                // here, in source order, before assigning any note IDs.
                if node.has_tag_name("Rest") && !hidden(node) {
                    reader
                        .carry
                        .curves
                        .record(node, place, &mut None, &reader.out.names)?;
                }
            }
            let begin = events.len();
            if node.has_tag_name("Chord") {
                self.scan_chord(reader, node, place, duration, events)?;
            }
            if paired {
                if let Some(start) = first.take() {
                    cover_pair(events, start, self.cursor.at);
                } else {
                    first = Some(begin)
                }
            }
        }
        self.cursor.finish()
    }

    fn scan_chord(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        mut place: ties::Place,
        duration: Rational,
        events: &mut Vec<hidden_notes::Attack<'a, 'i>>,
    ) -> Result<()> {
        let ornament = ornamented(node);
        let shift = reader.octave(self.staff, self.position());
        let staff = self.destination(reader, node)?.unwrap_or(self.staff);
        let track = &reader.input.staffs[staff];
        let table = track.kit_at(self.position());
        let printed = !hidden(node);
        let printed_stem = printed && !notes::suppressed_stem(node) && !notes::stemless(node);
        let playback = value(node, "play") != Some("0");
        let end = add(node, self.cursor.at, duration)?;
        for (head, note) in children(node, "Note").enumerate() {
            place.head = head as i32;
            reader.carry.curves.collect_targets(note, place)?;
            reader.carry.ties.expect_ends(note, place)?;
            let joined = |side| {
                children(note, "Spanner")
                    .any(|s| s.attribute("type") == Some("Tie") && child(s, side).is_some())
            };
            let (sound, spelling) = if let Some(table) = table {
                let key = table.sound(note)?.key();
                (Sound::Kit(staff, key), key.1.to_string())
            } else {
                let (sound, spelling) = pitch(shift, note, reader.input.sheet.concert)?;
                (Sound::Pitch(sound), spelling)
            };
            events.push(Event {
                head: Some((staff, spelling)),
                printed_stem,
                note: (note, place),
                sound,
                start: self.cursor.at,
                end,
                printed: printed && !hidden(note),
                grace: place.grace.is_some(),
                voice: self.staff * 4 + self.voice,
                tie_start: joined("next"),
                tie_stop: joined("prev"),
                ornament,
                tremolo: None,
                playback: value(note, "play") != Some("0") && playback,
            });
        }
        Ok(())
    }

    /// On closing a tuplet, true means its leading space belongs inside
    /// the group and must be removed from the enclosing list.
    fn group(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        nodes: &mut impl Iterator<Item = Xml<'a, 'i>>,
        items: &mut Vec<Item>,
    ) -> Result<bool> {
        while let Some(node) = nodes.next() {
            let step = self.cursor.step(node)?;
            if let Some(gap) = step.gap {
                self.lane.gap();
                items.push(space(gap));
            }
            match step.kind {
                Kind::Open {
                    actual,
                    normal,
                    level,
                } => {
                    let mut group = vec![];
                    let prefix = self.group(reader, nodes, &mut group)?;
                    if prefix && matches!(items.last(), Some(Item::Space(_))) {
                        items.pop();
                    }
                    self.tuplet(reader, node, level, &mut group);
                    if group.iter().all(|i| matches!(i, Item::Space(_))) {
                        items.append(&mut group)
                    } else {
                        items.push(Item::Tuplet(Tuplet {
                            tuplet: format!("{actual}:{normal}"),
                            items: group,
                        }));
                    }
                }
                Kind::Close {
                    pad,
                    prefix,
                    length,
                } => {
                    if let Some(pad) = pad {
                        if prefix {
                            items.insert(0, space(pad));
                        } else {
                            items.push(space(pad));
                        }
                    }
                    if items.iter().all(|i| matches!(i, Item::Space(_))) {
                        *items = vec![space(length)]
                    }
                    return Ok(prefix);
                }
                Kind::Skip => {
                    std::mem::take(&mut self.lane).finish(reader);
                    reader
                        .carry
                        .curves
                        .omitted_anchors
                        .insert(self.place(0, None));
                }
                Kind::ShortRest(length) => self.short_rest(reader, node, items, length)?,
                Kind::Grace {
                    name,
                    slash,
                    after,
                    index,
                } => self.grace(reader, node, name, slash, after, index)?,
                Kind::Timed(t) => self.event(reader, node, items, t)?,
                Kind::Sign => self.sign(reader, node, items)?,
            }
        }
        Ok(false)
    }
    fn sign(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        items: &mut [Item],
    ) -> Result<()> {
        match instruction(node) {
            None if node.has_tag_name("BarLine") => reader.barline(self, node),
            None if matches!(
                node.tag_name().name(),
                "TimeSig" | "KeySig" | "Clef" | "InstrumentChange"
            ) =>
            {
                reader.sign(node, self)?;
            }
            Some(Sign::Line) => {
                reader.range_sign(node, self)?;
            }
            Some(Sign::Direction) => {
                self.direction(reader, node, items)?;
            }
            Some(Sign::Fermata) => {
                if !reader.omit_sign(node, self.staff) {
                    self.direction(reader, node, items)?;
                }
            }
            Some(Sign::Capo) => {
                if !reader.omit_sign(node, self.staff) {
                    let text = value(node, "text").map(printed).unwrap_or_else(|| {
                        format!("Capo {}", value(node, "fretPosition").unwrap_or("1"))
                    });
                    reader.point_words(node, self.staff, self.position(), text);
                    reader.warn(
                        node, IGNORED_MUSESCORE_PLAYBACK,
                        "Kept the capo mark as text and the printed fret numbers. Check the capo before playback",
                    );
                }
            }
            Some(Sign::Text) => reader.inscription(node, self)?,
            Some(Sign::Dynamic) => reader.dynamic(node, self)?,
            _ => (),
        }
        Ok(())
    }
    fn tuplet(
        &mut self,
        reader: &mut Reader<'_, '_>,
        node: Xml<'_, '_>,
        level: u32,
        group: &mut [Item],
    ) {
        let blank = hidden(node) || value(node, "numberType") == Some("2");
        let face = reader.face(node);
        let placement = lines::side(value(node, "direction")).filter(|_| !hidden(node));
        let bracket = match value(node, "bracketType") {
            _ if hidden(node) => Some(false),
            Some("1") => Some(true),
            Some("2") => Some(false),
            _ => None,
        };
        let number = match value(node, "numberType").filter(|_| !blank) {
            Some("0") => Some("actual".into()),
            Some("1") => Some("ratio".into()),
            _ => None,
        };
        let font = face.font().filter(|_| !blank);
        if blank || bracket.is_some() || number.is_some() || placement.is_some() || !face.is_plain()
        {
            if let Some(id) = anchor(group, &reader.out.names) {
                push(
                    &mut reader.out.appearance.tuplet,
                    TupletStyle {
                        of: id,
                        depth: level,
                        enclosure: face.enclosure,
                        number,
                        text: blank.then(String::new),
                        print_bracket: bracket,
                        bracket_shape: None,
                        placement,
                        color: face.color,
                        size: None,
                        font,
                    },
                );
            }
        }
    }
    fn grace(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        kind: &str,
        slash: bool,
        after: bool,
        index: i32,
    ) -> Result<()> {
        let mut heads = self.heads(reader, node, Some(index))?;
        reader.syllables(node, self, None)?;
        if !heads.is_empty() {
            if after && self.tail.is_empty() && !self.graces.is_empty()
                || !after && self.graces.is_empty() && !self.tail.is_empty()
            {
                // A tail and the next attack have separate lists. There
                // is no join across the boundary even in one XML voice.
                std::mem::take(&mut self.grace_lane).finish_graces(reader, !after);
            }
            self.grace_lane
                .observe(reader, node, &mut heads, kind.parse().unwrap(), None, None);
            let marks = self.event_signs(reader, node, &mut heads, Some(index))?;
            let mut g = grace_item(
                heads,
                kind.parse().unwrap(),
                number(node, "dots", INVALID)?,
                slash.then_some(true),
            );
            if let Grace::Chord(c) = &mut g {
                c.marks = marks;
            }
            if after {
                self.tail.push(g)
            } else {
                self.graces.push(g)
            }
        }

        Ok(())
    }
    fn event(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        items: &mut Vec<Item>,
        timed: Duration,
    ) -> Result<()> {
        let Duration {
            kind,
            dots,
            duration,
            scale,
            paired,
            tuplets,
        } = timed;
        std::mem::take(&mut self.grace_lane)
            .finish_graces(reader, !self.tail.is_empty() && self.graces.is_empty());
        let mut heads = if node.has_tag_name("Rest") {
            if hidden(node) {
                vec![]
            } else {
                let mut rest = Head::new("rest".into());
                rest.staff = self.moved(reader, node)?;
                notes::event(reader, node, &mut rest, false);
                vec![rest]
            }
        } else {
            self.heads(reader, node, None)?
        };
        let onset = div(node, self.cursor.at, self.cursor.stretch)?;
        let meter = reader.carry.beat_cuts[self.staff]
            .as_ref()
            .map(|g| g.at(onset, reader.input.bar_flags[self.bar]));
        let end = add(node, self.cursor.at, duration)?;
        if self.voice_side.is_some() && !heads.is_empty() && node.has_tag_name("Chord") {
            reader
                .pending
                .activity
                .sound(self.voice, self.cursor.at, end);
        }
        self.lane.observe(
            reader,
            node,
            &mut heads,
            kind,
            meter.map(|onset| (onset, tuplets)),
            Some(self.cursor.at..end),
        );
        if heads.is_empty() {
            reader
                .carry
                .curves
                .omitted_anchors
                .insert(self.place(0, None));
        }
        let host = heads.first_mut().filter(|h| h.note != "rest");
        reader.syllables(node, self, host)?;
        if paired {
            self.pair(reader, node, child(node, "TremoloTwoChord"), &mut heads)?;
        }
        if heads.is_empty() {
            if !self.graces.is_empty() || !self.tail.is_empty() {
                self.detached(reader, node, duration)?;
            }
            if !self.graces.is_empty() || !self.tail.is_empty() {
                return Err(at(
                    node,
                    UNSUP,
                    "The grace notes would lose their hidden main note",
                ));
            }
            items.push(Item::Space(Space {
                space: div(node, duration, scale)?.to_string(),
            }));
        } else {
            let graces = take(&mut self.graces);
            // After-graces precede their host in the file, farthest first.
            // A tie still addresses the original index. Reverse only the
            // finished group, after its heads have acquired their IDs.
            self.tail.reverse();
            let tail = take(&mut self.tail);
            let marks = self.event_signs(reader, node, &mut heads, None)?;
            let mut item = event_item(heads, kind, dots, graces, tail);
            if let Item::Chord(c) = &mut item {
                c.marks = marks;
            }
            items.push(item);
        }
        Ok(())
    }
    /// The export can put an after-grace group at the end of a bar on a
    /// silent, hidden cue. Keep it only when the printed slur supplies the host.
    fn detached(
        &mut self,
        reader: &mut Reader<'_, '_>,
        node: Xml<'_, '_>,
        duration: Rational,
    ) -> Result<()> {
        if !self.graces.is_empty()
            || self.tail.is_empty()
            || value(node, "small") != Some("1")
            || add(node, self.cursor.at, duration)? != reader.input.lengths[self.bar]
            || self.bar + 1 >= reader.out.measures.len()
        {
            return Ok(());
        }
        let Some(first) = node.prev_sibling_element() else {
            return Ok(());
        };
        let mut ends = children(first, "Spanner")
            .filter(|s| {
                s.attribute("type") == Some("Slur") && child(*s, "Slur").is_some_and(|x| !hidden(x))
            })
            .filter_map(|s| child(child(s, "next")?, "location"));
        let Some(site) = ends.next() else {
            return Ok(());
        };
        if ends.next().is_some()
            || value(site, "measures") != Some("1")
            || child(site, "staves").is_some()
        {
            return Ok(());
        }
        let to = add(
            node,
            self.cursor.at,
            context::whole(site, value(site, "fractions").unwrap_or("0"))?,
        )?;
        if to != Rational::ZERO {
            return Ok(());
        }
        let v = self
            .voice
            .checked_add_signed(number::<i32>(site, "voices", INVALID)?.unwrap_or(0) as isize);
        let Some(id) = v.and_then(|v| reader.input.staffs[self.staff].voices.get(v)) else {
            return Ok(());
        };
        reader.carry.grace_links.push((
            self.bar + 1,
            id.clone(),
            std::mem::take(&mut self.tail),
            xml::location(node),
        ));
        Ok(())
    }

    fn short_rest(
        &self,
        reader: &mut Reader<'_, '_>,
        node: Xml<'_, '_>,
        items: &mut Vec<Item>,
        exact: Rational,
    ) -> Result<()> {
        if hidden(node) {
            items.push(Item::Space(Space {
                space: exact.to_string(),
            }));
        } else {
            let (name, n) = common::durations::value_and_dots(exact).ok_or_else(|| {
                at(
                    node,
                    UNSUP,
                    "The actual duration of this rest has no single written value",
                )
            })?;
            reader.warn(
                node,
                SOURCE_REPAIRED,
                "Used the explicit length of a rest with a different written value",
            );
            let rest = Head {
                staff: self.moved(reader, node)?,
                ..Head::new("rest".into())
            };
            items.push(event_item(
                vec![rest],
                name.parse().unwrap(),
                (n != 0).then_some(n),
                None,
                None,
            ));
        }

        Ok(())
    }

    fn pair(
        &mut self,
        reader: &mut Reader<'_, '_>,
        node: Xml<'_, '_>,
        start: Option<Xml<'_, '_>>,
        heads: &mut [Head],
    ) -> Result<()> {
        let head = heads.first_mut().ok_or_else(|| {
            at(
                node,
                UNSUP,
                "Both halves of a two-note tremolo need printed notes",
            )
        })?;
        let id = marks::name(head, &reader.out.names);
        if let Some(first) = start {
            if self.tremolo.is_some() {
                return Err(at(
                    node,
                    INVALID,
                    "Complete this tremolo before starting another one",
                ));
            }
            let slashes = match value(first, "subtype") {
                Some("c8") => 1,
                Some("c16") => 2,
                Some("c32") => 3,
                Some("c64") => 4,
                _ => {
                    return Err(at(
                        first,
                        UNSUP,
                        "Check the number of strokes for this two-note tremolo",
                    ))
                }
            };
            self.tremolo = Some((id, slashes));
        } else if let Some((from, slashes)) = self.tremolo.take() {
            push(
                &mut reader.out.signs.tremolo,
                Tremolo {
                    id: None,
                    from,
                    to: Some(id),
                    slashes,
                },
            );
        }
        Ok(())
    }

    fn destination(&self, reader: &Reader<'_, '_>, node: Xml<'_, '_>) -> Result<Option<usize>> {
        let shift = number::<i32>(node, "staffMove", INVALID)?.unwrap_or(0);
        if shift == 0 {
            return Ok(None);
        }
        let home = &reader.input.staffs[self.staff];
        let dest = self
            .staff
            .checked_add_signed(shift as isize)
            .filter(|i| (home.first..home.first + home.count).contains(i))
            .ok_or_else(|| at(node, INVALID, "Move this note to a staff in the same part"))?;
        Ok(Some(dest))
    }

    fn moved(&self, reader: &Reader<'_, '_>, node: Xml<'_, '_>) -> Result<Option<String>> {
        Ok(self
            .destination(reader, node)?
            .map(|i| reader.input.staffs[i].id.clone()))
    }

    fn keep_head(
        &self,
        reader: &mut Reader<'a, 'i>,
        note: Xml<'a, 'i>,
        place: ties::Place,
    ) -> Result<bool> {
        if !self.copies.actions.contains_key(&note.range().start) {
            return Ok(true);
        }
        let site = format!(
            "measure {}, staff {}, voice {}",
            self.bar + 1,
            self.staff + 1,
            self.voice + 1
        );
        if let Some(reason) = self.copies.removal(note)? {
            reader.carry.curves.omitted_anchors.insert(place);
            if !self.copies.redirected_heads.contains(&note.range().start) {
                reader.carry.ties.omit(note, place)?;
            }
            reader.warn(
                note,
                HIDDEN_NOTE_REMOVED,
                self.copies.message(note, reason, &site),
            );
            return Ok(false);
        }
        reader.warn(
            note,
            HIDDEN_NOTE_SHOWN,
            format!("Printed a hidden note in {site}"),
        );
        Ok(true)
    }

    fn heads(
        &mut self,
        reader: &mut Reader<'a, 'i>,
        node: Xml<'a, 'i>,
        grace: Option<i32>,
    ) -> Result<Vec<Head>> {
        let staff = self.moved(reader, node)?;
        if child(node, "Note").is_none() {
            return Err(at(node, INVALID, "A chord must contain at least one note"));
        }
        let mut heads = vec![];
        let mut seen = Vec::new();
        let mut by_pitch = BTreeMap::new();
        let shift = reader.octave(self.staff, self.position());
        let target = self.destination(reader, node)?.unwrap_or(self.staff);
        let here = self.position();
        let mut stops = vec![];
        for (n, note) in children(node, "Note").enumerate() {
            let place = self.place(n, grace);
            if !self.keep_head(reader, note, place)? {
                continue;
            }
            let (spelling, default_head) =
                if let Some(table) = reader.input.staffs[target].kit_at(here) {
                    let row = table.sound(note)?;
                    let index = reader.drum(target, here, row, note)?;
                    let drum = &reader.out.drums[index];
                    (
                        drum.id.clone(),
                        Some(drum.notehead.unwrap_or(NoteheadShape::Normal)),
                    )
                } else {
                    (pitch(shift, note, reader.input.sheet.concert)?.1, None)
                };
            let string = reader.input.strings.get(&note.range().start).copied();
            let printed = if reader.input.staffs[target].tab {
                None
            } else {
                tablature::printed_number(note)?
            };
            let key = (spelling.clone(), string.or(printed.map(|p| p.0)));

            if let Some(&old) = by_pitch.get(&key) {
                // Staff and string are properties of the chord here. Ties and explicit
                // accidental choices belong to a head and must agree as well.
                let repair = crate::common::heads::duplicate(
                    reader.input.sites.at(note),
                    same_claims(old, note),
                    UNSUP,
                    || {
                        format!(
                        "Two heads of {spelling} have different signs. Separate them into voices"
                    )
                    },
                )?;
                reader.out.notices.push(repair);
                continue;
            }
            by_pitch.insert(key, note);
            seen.push(note);
            let id = reader.carry.ties.head(note, place, &reader.out.names)?;
            if id.is_some() && !reader.carry.octaves.is_empty() && grace.is_none() {
                stops.push((heads.len(), place));
            }
            let mut head = Head::new(spelling);
            head.id = id;
            head.staff = staff.clone();
            head.string = string;
            if let Some((number, sign)) = printed {
                tablature::number_style(reader, number, sign, &mut head);
            }

            self.head_signs(reader, note, place, &mut head, default_head.is_some())?;
            self.copies.restore_heads(reader, note, &mut head)?;
            notes::head(
                reader,
                note,
                &mut head,
                grace.is_some(),
                default_head,
                self.copies.partners.get(&note.range().start).copied(),
            )?;
            heads.push(head);
        }
        if let Some(index) = mujson_core::representative_head(
            heads.iter().map(|h| reader.out.engraved_pitch(&h.note)),
        ) {
            notes::event(reader, node, &mut heads[index], grace.is_some());
            notes::stem(reader, node, &mut heads[index], grace.is_some());
        }
        if heads.len() > 1 {
            for (index, place) in stops {
                reader.octave_tie_end(place, index, &seen, &mut heads);
            }
        }
        Ok(heads)
    }
}

fn same_claims(first: Xml<'_, '_>, second: Xml<'_, '_>) -> bool {
    fn claims<'a, 'i: 'a>(head: Xml<'a, 'i>) -> impl Iterator<Item = Xml<'a, 'i>> {
        elements(head).filter(|n| {
            !matches!(
                n.tag_name().name(),
                "eid"
                    | "pitch"
                    | "tpc"
                    | "tpc2"
                    | "mirror"
                    | "offset"
                    | "autoplace"
                    | "color"
                    | "visible"
            ) && !(n.has_tag_name("NoteDot") && !hidden(*n))
        })
    }
    claims(first)
        .map(|t| t.document().input_text()[t.range()].trim())
        .eq(claims(second).map(|t| t.document().input_text()[t.range()].trim()))
}

fn take<T>(rows: &mut Vec<T>) -> Option<Vec<T>> {
    (!rows.is_empty()).then(|| std::mem::take(rows))
}

fn event_item(
    mut heads: Vec<Head>,
    kind: WrittenValue,
    dots: Option<u8>,
    graces: Option<Vec<Grace>>,
    tail_graces: Option<Vec<Grace>>,
) -> Item {
    if heads.len() == 1 {
        let h = heads.remove(0);
        Item::Note(Note {
            id: h.id,
            staff: h.staff,
            dots,
            cue: h.cue,
            marks: h.marks,
            fingering: h.fingering,
            string: h.string,
            graces,
            tail_graces,
            ..Note::new(h.note, kind)
        })
    } else {
        Item::Chord(Chord {
            dots,
            graces,
            tail_graces,
            ..Chord::new(kind, heads)
        })
    }
}

fn grace_item(
    mut heads: Vec<Head>,
    kind: WrittenValue,
    dots: Option<u8>,
    slash: Option<bool>,
) -> Grace {
    if heads.len() == 1 {
        let h = heads.remove(0);
        Grace::Note(GraceNote {
            id: h.id,
            staff: h.staff,
            dots,
            marks: h.marks,
            fingering: h.fingering,
            string: h.string,
            slash,
            ..GraceNote::new(h.note, kind)
        })
    } else {
        Grace::Chord(GraceChord {
            dots,
            slash,
            ..GraceChord::new(kind, heads)
        })
    }
}

/// Appearance rows for nested tuplets use the first event and the nesting level.
fn anchor(items: &mut [Item], names: &SourceNames<'_>) -> Option<String> {
    for item in items {
        let slot = match item {
            Item::Note(n) => &mut n.id,
            Item::Chord(c) => &mut c.chord.first_mut()?.id,
            Item::Tuplet(t) => {
                if let Some(id) = anchor(&mut t.items, names) {
                    return Some(id);
                } else {
                    continue;
                }
            }
            Item::Space(_) => continue,
        };
        return Some(marks::note_id(slot, names));
    }
    None
}

fn space(length: Rational) -> Item {
    Item::Space(Space {
        space: length.to_string(),
    })
}
fn cover_pair(events: &mut [hidden_notes::Attack<'_, '_>], first: usize, at: Rational) {
    let lo = events.get(first).map_or(at, |n| n.start);
    let hi = events.last().map_or(at, |n| n.end);
    for e in &mut events[first..] {
        e.tremolo = Some((lo, hi));
    }
}

fn ornamented(node: Xml<'_, '_>) -> bool {
    elements(node).any(|sign| {
        !hidden(sign)
            && (matches!(
                value(sign, "subtype"),
                Some(
                    "ornamentShortTrill"
                        | "ornamentTrill"
                        | "ornamentTurn"
                        | "ornamentTurnInverted"
                        | "ornamentMordent"
                        | "ornamentPrall"
                        | "ornamentSchleifer"
                        | "ornamentShake"
                        | "ornamentTurnSlash"
                )
            ) || sign.has_tag_name("Spanner")
                && sign.attribute("type") == Some("Trill")
                && child(sign, "next").is_some())
    })
}
