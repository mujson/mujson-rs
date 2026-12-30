//! Verse numbers order printed lines within a part. They say nothing about passes.
use super::*;
use rhythm::VoiceReader;

#[derive(Default)]
pub(super) struct Verses<'a, 'i>(BTreeMap<(String, u32), Vec<Claim<'a, 'i>>>);

struct Claim<'a, 'i> {
    row: Xml<'a, 'i>,
    cut: Position,
    lane: (usize, usize),
    starts: bool,
    ends: bool,
    token: Syllable,
    language: Option<String>,
}

fn has_line(row: Xml<'_, '_>) -> bool {
    value(row, "ticks_f")
        .or_else(|| value(row, "ticks"))
        .is_some_and(|s| !matches!(s.split('/').next(), Some("0" | "-1")))
}

impl<'a, 'i> Reader<'a, 'i> {
    pub(super) fn syllables(
        &mut self,
        host: Xml<'a, 'i>,
        pos: &mut VoiceReader<'_, 'a, 'i>,
        mut head: Option<&mut Head>,
    ) -> Result<()> {
        let extra = pos
            .copies
            .lyrics
            .remove(&host.range().start)
            .unwrap_or_default();
        let own = children(host, "Lyrics")
            .filter(|row| !pos.copies.moved_rows.contains(&row.range().start));
        let mut verses = BTreeMap::new();
        for row in own.chain(extra) {
            if self.omit_sign(row, pos.staff) {
                continue;
            }
            let Some(text) = child(row, "text") else {
                continue;
            };
            let raw = self.inscription_text(row, text)?.to_string();
            let clean = crate::common::singing::strip_extender(&raw);
            if clean.trim().is_empty() {
                continue;
            }
            let Some(h) = head.as_deref_mut() else {
                self.warn(
                    row,
                    SOURCE_REPAIRED,
                    "Left out the lyric without a printed main note",
                );
                continue;
            };
            let verse = number::<u32>(row, "no", INVALID)?.unwrap_or(0);
            if let Some(old) = verses
                .get(&verse)
                .filter(|_| pos.copies.moved_rows.contains(&row.range().start))
            {
                if old != clean {
                    self.warn(row, SOURCE_REPAIRED,format!(
                        "Kept the printed words in verse {} at measure {}, staff {}, voice {}. The hidden note has different words",
                        u64::from(verse)+1,pos.bar+1,pos.staff+1,pos.voice+1));
                }
                continue;
            }
            verses.insert(verse, clean.to_owned());
            let start = value(row, "syllabic").unwrap_or("single");
            if !matches!(start, "single" | "begin" | "middle" | "end") {
                return Err(at(row, UNSUP, "Check where the word breaks in this verse"));
            }
            let target = marks::name(h, &self.out.names);
            let underscore = raw[clean.len()..].contains('_');
            let line = has_line(row);
            let token = Syllable {
                note_id: target,
                extender: crate::common::singing::extender(underscore, line),
                text: clean.to_owned(),
            };
            let claim = Claim {
                row,
                cut: pos.position(),
                lane: (pos.staff, pos.voice),
                starts: matches!(start, "single" | "begin"),
                ends: matches!(start, "single" | "end"),
                token,
                language: text
                    .attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
                    .or_else(|| row.attribute(("http://www.w3.org/XML/1998/namespace", "lang")))
                    .or_else(|| value(row, "language"))
                    .map(str::to_owned),
            };
            let key = (self.input.staffs[pos.staff].part.clone(), verse);
            self.pending.verses.0.entry(key).or_default().push(claim);
        }
        Ok(())
    }

    pub(super) fn finish_lyrics(
        &mut self,
        source: Xml<'_, '_>,
        routes: Option<&Routes>,
    ) -> Result<Option<NamedRows<Vec<LyricLine>>>> {
        let visits = match routes {
            Some(plan) => mujson_core::interop::authored_reading(&self.out.measures, plan)
                .map_err(|e| self.out.origins.source_error(e, source))?
                .into_visits(),
            None => vec![],
        };
        let mut parts: BTreeMap<String, Vec<LyricLine>> = BTreeMap::new();
        let mut lines = Vec::new();
        for ((part, _), mut claims) in std::mem::take(&mut self.pending.verses.0) {
            claims.sort_by_key(|s| (s.cut, s.starts, s.lane));
            claims.dedup_by(|copy, first| {
                let same = copy.cut == first.cut
                    && copy.token == first.token
                    && copy.language == first.language
                    && value(copy.row, "placement") == value(first.row, "placement");
                if same {
                    crate::common::singing::merge_breaks(
                        &mut first.starts,
                        &mut first.ends,
                        (copy.starts, copy.ends),
                    );
                    self.warn(
                        copy.row,
                        SOURCE_REPAIRED,
                        "Kept one copy of the same printed syllable",
                    );
                }
                same
            });
            let mut visits = BTreeMap::new();
            for c in &claims {
                visits
                    .entry(c.cut)
                    .or_insert_with(BTreeSet::new)
                    .insert(c.lane);
            }
            let many = visits.values().any(|v| v.len() > 1);
            let mut groups = BTreeMap::<_, Vec<_>>::new();
            for c in claims {
                groups.entry(many.then_some(c.lane)).or_default().push(c);
            }
            for (index, group) in groups.into_values().enumerate() {
                lines.push((index, part.clone(), group));
            }
        }
        // Keep the first singer of each printed verse in verse order.
        // As in MusicXML, extra simultaneous singers follow those lines.
        lines.sort_by_key(|(index, _, _)| *index != 0);
        for (_, part, group) in lines {
            let verses = parts.entry(part.clone()).or_default();
            let verse = self.verse(&part, verses.len(), group, &visits)?;
            verses.push(verse);
        }
        Ok((!parts.is_empty()).then(|| NamedRows(parts.into_iter().collect())))
    }

    fn verse_language(claims: &[Claim<'_, '_>]) -> Result<Option<String>> {
        let mut language = None;
        let mut slots = BTreeSet::new();
        for c in claims {
            if !slots.insert((c.cut, c.lane)) {
                return Err(at(
                    c.row,
                    UNSUP,
                    "Two syllables in this verse start at the same time in one voice. Give them separate verses",
                ));
            }
            if let Some(lang) = &c.language {
                if language.as_ref().is_some_and(|old| old != lang) {
                    return Err(at(c.row, UNSUP, "Give each lyric line one language"));
                }
                language = Some(lang.clone());
            }
        }
        Ok(language)
    }

    fn verse(
        &mut self,
        part: &str,
        line: usize,
        claims: Vec<Claim<'a, 'i>>,
        visits: &[mujson_core::Visit],
    ) -> Result<LyricLine> {
        let mut words = vec![];
        let mut pending = vec![];
        let mut previous = None;
        let mut prior = None;
        let language = Self::verse_language(&claims)?;
        let path = format!("/lyrics/{part}/{line}");
        let mut last = None;
        for c in claims {
            // A consistent pair of hyphens can carry a word into a new
            // voice. Only a contradictory pair needs a continuity test.
            let starts = if c.starts == pending.is_empty() {
                c.starts
            } else {
                crate::common::singing::starts_word(
                    pending.is_empty(),
                    previous.is_none_or(|v| v == c.lane)
                        && prior.is_none_or(|from| {
                            crate::common::singing::goes_on(visits, from, c.cut)
                        }),
                )
            };
            if starts != c.starts {
                self.warn(
                    c.row,
                    SOURCE_REPAIRED,
                    format!(
                        "In measure {}, kept the word break printed after the previous syllable",
                        c.cut.bar + 1
                    ),
                );
            }
            if starts && !pending.is_empty() {
                words.push(LyricWord(std::mem::take(&mut pending)));
            }
            self.out.origins.record(
                format!("{path}/words/{}/{}", words.len(), pending.len()),
                None,
                c.row,
            );
            let side = placement::stated(c.row);
            let face = self.face(c.row);
            let font = face.font();
            if side.is_some()
                || !face.is_plain()
                || face.alignment.as_deref().is_some_and(|s| s != "left")
            {
                push(
                    &mut self.out.appearance.lyric,
                    LyricStyle {
                        of: c.token.note_id.clone(),
                        line: (line + 1) as u32,
                        placement: side,
                        font,
                        color: face.color,
                        enclosure: face.enclosure,
                        alignment: face.alignment.filter(|h| h != "left"),
                        ..LyricStyle::default()
                    },
                );
            }
            prior = Some(c.cut);
            previous = Some(c.lane);
            last = Some(c.row);
            pending.push(c.token);
            if c.ends {
                words.push(LyricWord(std::mem::take(&mut pending)));
            }
        }
        if !pending.is_empty() {
            self.warn(
                last.expect("open word"),
                SOURCE_REPAIRED,
                "The final syllable ends the word here",
            );
            words.push(LyricWord(pending));
        }
        Ok(LyricLine {
            words,
            language,
            times: None,
            of: None,
        })
    }
}
