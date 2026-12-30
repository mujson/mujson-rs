use super::*;

impl Plan {
    pub(super) fn words(
        &self,
        doc: &mut Document,
        source: &Score,
        whole: bool,
    ) -> std::result::Result<(), Reason> {
        let Some(lines) = &mut doc.lyrics else {
            return Ok(());
        };
        let Some(i) = lines.0.iter().position(|(id, _)| id == &self.part) else {
            return Ok(());
        };
        let mut removed = if whole {
            lines.0.remove(i).1
        } else if self.part == self.host {
            self.separate(&mut lines.0[i].1, source, &mut doc.appearance)?
        } else {
            return Ok(());
        };
        if removed.is_empty() {
            return Ok(());
        }
        let Some((_, rows)) = lines.0.iter_mut().find(|(id, _)| id == &self.host) else {
            lines.0.push((self.host.clone(), removed));
            return Ok(());
        };
        let mut to = rows.len();
        if let Some(n) = self.verse {
            if removed.len() != 1 || n == 0 || n as usize > rows.len() {
                return Err("there is no matching lyric line for this pass");
            }
            to = n as usize - 1;
        }
        let here: BTreeSet<_> = removed
            .iter()
            .flat_map(|line| &line.words)
            .flat_map(|w| &w.0)
            .map(|t| t.note_id.clone())
            .collect();
        if let Some(styles) = doc.appearance.as_mut().and_then(|a| a.lyric.as_mut()) {
            for row in styles {
                if here.contains(&row.of) {
                    row.line += to as u32
                }
            }
        }
        if self.verse.is_some() {
            let mut origin = removed.pop().unwrap();
            let line = &mut rows[to];
            let sequence = sequence(source);
            if line.language != origin.language {
                return Err("the verse uses a different language");
            }
            line.words.append(&mut origin.words);
            line.words
                .sort_by_key(|word| sequence.get(&word.0[0].note_id));
        } else {
            self.choice_passes(rows, &mut removed, source);
            rows.append(&mut removed)
        }
        Ok(())
    }
}

// A choice changes the notes, not the verse. Appending a default lyric
// line would number it after all the original verses (core 13.3) and can
// even create an extra strophic repeat (13.5).
impl Plan {
    fn choice_passes(&self, host: &mut [LyricLine], extra: &mut [LyricLine], score: &Score) {
        let mut numbers = BTreeMap::new();
        for row in extra {
            let language = row.language.as_deref().map(str::to_ascii_lowercase);
            let k = numbers.entry(language).or_insert(0_u32);
            *k += 1;
            let mut matching = host.iter_mut().filter(|l| same_language(l, row));
            let Some(main) = matching.nth((*k - 1) as usize) else {
                continue;
            };
            if *k == 1
                && matching.next().is_none()
                && score.document().music.routes.is_some()
                && main.times.is_none()
            {
                // With a written repeat and one verse the original singer
                // sang on every pass. A second row changes both defaults.
                let printed = score.readings().next().unwrap();
                let passes: BTreeSet<_> = self
                    .runs
                    .iter()
                    .flat_map(|r| r.bars.clone())
                    .flat_map(|m| printed.route.visits_to(m))
                    .filter_map(|v| v.printed_pass(None))
                    .collect();
                if passes.len() > 1 {
                    main.times = Some(passes.into_iter().collect());
                }
            }
            row.times = Some(main.times.clone().unwrap_or_else(|| vec![*k]));
        }
    }

    // The small staff may already belong to this part. Lines under it can
    // precede the host's lines because they were collected top to bottom.
    fn separate(
        &self,
        rows: &mut Vec<LyricLine>,
        score: &Score,
        appearance: &mut Option<Appearance>,
    ) -> std::result::Result<Vec<LyricLine>, Reason> {
        let music = &score.document().music;
        let voices: BTreeSet<_> = music
            .parts
            .iter()
            .flat_map(|p| &p.voices)
            .filter(|v| v.staff == self.staff)
            .filter_map(|v| v.id.as_deref())
            .collect();
        let mut heads = BTreeMap::new();
        for (m, bar) in music.measures.iter().enumerate() {
            for (voice, units) in bar.voices.iter().flat_map(|v| &v.0) {
                if voices.contains(voice.as_str()) {
                    positions_of(units, m, &mut heads);
                }
            }
        }
        let mut small = Vec::new();
        let mut remap = BTreeMap::new();
        for (i, mut line) in std::mem::take(rows).into_iter().enumerate() {
            let words = std::mem::take(&mut line.words);
            let mut cue = line.clone();
            for w in words {
                let on_cue = |s: &Syllable| heads.contains_key(&s.note_id);
                let extra = on_cue(&w.0[0]);
                if w.0.iter().any(|s| on_cue(s) != extra) {
                    return Err("a single word is shared between the two staves");
                }
                let (out, number) = if extra {
                    (&mut cue, small.len() + 1)
                } else {
                    (&mut line, rows.len() + 1)
                };
                if number != i + 1 {
                    for t in &w.0 {
                        remap.insert((i as u32 + 1, t.note_id.clone()), number as u32);
                    }
                }
                out.words.push(w);
            }
            if !cue.words.is_empty() {
                small.push(cue);
            }
            if !line.words.is_empty() {
                rows.push(line);
            }
        }
        for r in appearance
            .iter_mut()
            .flat_map(|a| a.lyric.iter_mut().flatten())
        {
            if let Some(&n) = remap.get(&(r.line, r.of.clone())) {
                r.line = n;
            }
        }
        Ok(small)
    }
}

fn same_language(a: &LyricLine, b: &LyricLine) -> bool {
    a.language
        .as_deref()
        .unwrap_or_default()
        .eq_ignore_ascii_case(b.language.as_deref().unwrap_or_default())
}

fn sequence(score: &Score) -> BTreeMap<String, (usize, usize)> {
    let mut positions = BTreeMap::new();
    for (i, b) in score.document().music.measures.iter().enumerate() {
        for (_, units) in b.voices.iter().flat_map(|u| &u.0) {
            positions_of(units, i, &mut positions);
        }
    }
    positions
}

fn positions_of(items: &[Item], m: usize, index: &mut BTreeMap<String, (usize, usize)>) {
    for item in items {
        let next = (m, index.len());
        match item {
            Item::Note(n) => {
                if let Some(id) = &n.id {
                    index.insert(id.clone(), next);
                }
            }
            Item::Chord(c) => {
                for h in &c.chord {
                    if let Some(id) = &h.id {
                        index.insert(id.clone(), next);
                    }
                }
            }
            Item::Tuplet(g) => positions_of(&g.items, m, index),
            Item::Space(_) => {}
        }
    }
}

// An empty verse staff can print a rest instead of a sung line. Only the
// host's own syllables and their checked extenders identify such a silence.
pub(super) fn include_rests(
    score: &Score,
    guest: &Track<'_, '_>,
    host: &Track<'_, '_>,
    number: u32,
    passages: &mut Vec<Range<usize>>,
) {
    let Some((_, lines)) = score
        .document()
        .lyrics
        .iter()
        .flat_map(|l| &l.0)
        .find(|(part, _)| part == &host.part)
    else {
        return;
    };
    let positions = sequence(score);
    let mut other = BTreeSet::new();
    let mut sung = BTreeSet::new();
    let line = number as usize - 1;
    let measures: BTreeMap<_, _> = score
        .document()
        .music
        .measures
        .iter()
        .enumerate()
        .filter_map(|(i, m)| Some((m.id.as_deref()?, i)))
        .collect();
    let ends: BTreeMap<_, _> = score
        .derive(mujson_core::DerivationRule::LyricExtenderEnd)
        .into_iter()
        .filter_map(|p| {
            let last = p.value[1]["measure_id"]["name"].as_str()?;
            let bar = *measures.get(last)?;
            Some((p.address.pointer, bar))
        })
        .collect();
    for (i, row) in lines.iter().enumerate() {
        for (j, word) in row.words.iter().enumerate() {
            for (k, s) in word.0.iter().enumerate() {
                let Some(&(bar, _)) = positions.get(&s.note_id) else {
                    continue;
                };
                if i != line {
                    other.insert(bar);
                } else {
                    sung.insert(bar);
                    if s.extender == Some(true) {
                        let path = format!("/lyrics/{}/{i}/words/{j}/{k}", host.part);
                        if let Some(&end) = ends.get(&path) {
                            sung.extend(bar..=end);
                        }
                    }
                }
            }
        }
    }
    let silence = |i: usize| {
        other.contains(&i)
            && !sung.contains(&i)
            && children(guest.bars[i], "voice")
                .flat_map(|v| children(v, "Rest"))
                .any(|r| value(r, "durationType") == Some("measure") && !hidden(r))
    };
    for bars in passages.iter_mut() {
        while bars.start > 0 && silence(bars.start - 1) {
            bars.start -= 1;
        }
        while bars.end < guest.bars.len() && silence(bars.end) {
            bars.end += 1;
        }
    }
    passages.dedup_by(|b, a| {
        if a.end >= b.start {
            a.end = a.end.max(b.end);
            true
        } else {
            false
        }
    });
}
