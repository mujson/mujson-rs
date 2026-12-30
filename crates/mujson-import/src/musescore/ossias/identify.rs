use super::*;

struct Row<'a> {
    staff: &'a str,
    part: &'a str,
    instrument: &'a str,
    small: bool,
    local: bool,
    number: Option<u32>,
    players: BTreeSet<u32>,
    passages: Vec<Range<usize>>,
    sparse: bool,
}

// A numbered verse prescribes a pass. A numbered player identifies an
// independent part, even when the editor has put it on a small staff.
fn players(label: &str) -> impl Iterator<Item = u32> + '_ {
    let romans = [
        "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII",
    ];
    let name = if verse(label).is_some() { "" } else { label };
    name.split(|c: char| !c.is_alphanumeric())
        .filter_map(move |word| {
            let upper = word.to_uppercase();
            if let Ok(c @ 'Ⅰ'..='Ⅻ') = upper.parse::<char>() {
                return Some(c as u32 - 'Ⅰ' as u32 + 1);
            }
            let digits = word.trim_start_matches(|c: char| !c.is_ascii_digit());
            romans
                .iter()
                .position(|&n| n == upper)
                .map(|i| i as u32 + 1)
                .or_else(|| digits.parse().ok().filter(|n| *n > 0))
        })
}

fn verse(label: &str) -> Option<u32> {
    let name = label.to_lowercase();
    let mut words = name
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .peekable();
    while let Some(t) = words.next() {
        if matches!(t, "verse" | "stanza" | "vers" | "strophe" | "v") {
            if let Some(n) = words.peek().and_then(|s| s.parse().ok()) {
                return Some(n);
            }
        }
        let digits = t.trim_end_matches(
            ["st", "nd", "rd", "th"]
                .iter()
                .find(|x| t.ends_with(**x))
                .copied()
                .unwrap_or(""),
        );
        if let Ok(n) = digits.parse() {
            if matches!(words.peek(), Some(&"verse" | &"stanza" | &"strophe")) {
                return Some(n);
            }
        }
    }
    None
}

fn has_note(m: Xml<'_, '_>) -> bool {
    children(m, "voice").any(|v| child(v, "Chord").is_some())
}

fn row<'a>(
    track: &'a Track<'_, '_>,
    n: Xml<'a, '_>,
    part: Xml<'a, '_>,
    hide_empty: bool,
) -> Row<'a> {
    let on = value(n, "hideWhenEmpty").or_else(|| value(part, "hideWhenEmpty"));
    let hidden = match on {
        Some("off") => false,
        Some("on") => true,
        _ => hide_empty,
    };
    let small = child(n, "StaffType").is_some_and(|t| value(t, "small") == Some("1"));
    let instrument = child(part, "Instrument");
    // An instrument change can turn an oboe part into a singer;
    // the syllables in the notation also identify vocal writing.
    let vocal = track.vocal == Some(true)
        || track
            .bars
            .iter()
            .any(|b| b.descendants().any(|c| c.has_tag_name("Lyrics")));
    let key = if vocal {
        "voice"
    } else {
        instrument
            .and_then(|t| value(t, "instrumentId"))
            .unwrap_or_default()
    };
    let labels = [
        value(part, "trackName"),
        value(part, "longName"),
        instrument.and_then(|i| value(i, "trackName")),
        instrument.and_then(|i| value(i, "longName")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let number = labels.iter().find_map(|s| verse(s));
    let players = labels.into_iter().flat_map(players).collect();
    let mut passages: Vec<Range<usize>> = Vec::new();
    let mut count = 0;
    for (m, b) in track.bars.iter().copied().enumerate() {
        if !has_note(b) {
            continue;
        }
        count += 1;
        if let Some(r) = passages.last_mut().filter(|r| r.end == m) {
            r.end += 1
        } else {
            passages.push(m..m + 1)
        }
    }
    Row {
        staff: &track.id,
        part: &track.part,
        instrument: key,
        small,
        number,
        players,
        local: value(n, "cutaway") == Some("1") || hidden,
        passages,
        sparse: count * 2 < track.bars.len(),
    }
}

impl Reader<'_, '_> {
    pub(super) fn plans(
        &self,
        source: Xml<'_, '_>,
        music: &Score,
        declarations: &[Xml<'_, '_>],
    ) -> Vec<(usize, std::result::Result<Plan, Reason>)> {
        if self.input.staffs.len() != declarations.len() {
            return Vec::new();
        }
        let mut rows = Vec::new();
        for p in children(source, "Part") {
            for n in children(p, "Staff") {
                rows.push(row(
                    &self.input.staffs[rows.len()],
                    n,
                    p,
                    self.input.sheet.hide_empty_staves,
                ))
            }
        }
        rows.iter()
            .enumerate()
            .filter(|(_, r)| {
                !r.passages.is_empty()
                    && (r.small && r.sparse || r.number.is_some() || r.local && r.sparse)
            })
            .map(|(i, _)| (i, self.plan(&rows, i, music)))
            .collect()
    }

    fn host_for(&self, rows: &[Row<'_>], idx: usize) -> std::result::Result<usize, Reason> {
        let row = &rows[idx];
        let mut target = None;
        // The entire staff must point to the same place. In a passage
        // a silent host bar does not interrupt the printed alternative.
        for span in &row.passages {
            let hosts: Vec<_> = rows
                .iter()
                .enumerate()
                .filter(|(i, t)| {
                    *i != idx
                        && !t.small
                        && t.number.is_none()
                        && t.instrument == row.instrument
                        && t.passages
                            .iter()
                            .any(|s| s.start < span.end && s.end > span.start)
                })
                .collect();
            let parts: BTreeSet<_> = hosts.iter().map(|(_, t)| t.part).collect();
            if parts.len() != 1 {
                return Err("there is no single matching part playing here");
            }
            let to = hosts
                .iter()
                .min_by_key(|(i, _)| idx.abs_diff(*i))
                .unwrap()
                .0;
            if row.part != rows[to].part
                && row.number.is_none()
                && !row.players.is_empty()
                && !rows[to].players.is_empty()
                && row.players != rows[to].players
            {
                return Err("the part names number different players");
            }
            if target.replace(to).is_some_and(|old| old != to) {
                return Err("the passages have different hosts");
            }
            if row.number.is_none() && declares_verse(&self.input.staffs[to], span) {
                return Err("a verse is named on the host but the small staff has no verse number of its own");
            }
        }
        target.ok_or("the extra staff has no passage")
    }
    fn plan(
        &self,
        rows: &[Row<'_>],
        idx: usize,
        music: &Score,
    ) -> std::result::Result<Plan, Reason> {
        let row = &rows[idx];
        let verse = row.number;
        if verse == Some(0) {
            return Err("verse numbers start at one");
        }
        if verse.is_none() && !(row.small && row.local && row.sparse) {
            return Err("there is no local small print or numbered pass");
        }
        if row.instrument.is_empty() {
            return Err("the family of the instrument is uncertain");
        }
        let to = self.host_for(rows, idx)?;
        let track = &self.input.staffs[idx];
        let mut passages = row.passages.clone();
        if let Some(n) = verse {
            verses::include_rests(music, track, &self.input.staffs[to], n, &mut passages);
        }
        let runs = passages
            .iter()
            .map(|bars| Passage {
                bars: bars.clone(),
                group: self.out.names.fresh("ms-ossia"),
                staff: self.out.names.fresh("ms-ossia-staff"),
                voices: track
                    .voices
                    .iter()
                    .map(|_| self.out.names.fresh("ms-ossia-voice"))
                    .collect(),
                clef: bars.start == 0
                    || track.bars[bars.start.saturating_sub(1)..=bars.start]
                        .iter()
                        .any(|b| {
                            b.descendants()
                                .any(|t| t.has_tag_name("Clef") && !hidden(t))
                        }),
            })
            .collect();
        let title = music
            .document()
            .music
            .parts
            .iter()
            .find(|p| p.id.as_deref() == Some(row.part))
            .and_then(|p| p.name.as_ref())
            .map(|n| n.value.trim())
            .filter(|s| super::transfer::lead(s))
            .map(str::to_owned);
        Ok(Plan {
            title,
            part: row.part.into(),
            host: rows[to].part.into(),
            staff: row.staff.into(),
            host_staff: rows[to].staff.into(),
            below: idx > to,
            small: row.small,
            verse,
            runs,
        })
    }
}

fn declares_verse(host: &Track<'_, '_>, bars: &Range<usize>) -> bool {
    host.bars[bars.start.saturating_sub(1)..=bars.start]
        .iter()
        .any(|m| {
            m.descendants()
                .filter(|e| e.has_tag_name("StaffText"))
                .any(|r| verse(&visible_text(r)).is_some())
        })
}
