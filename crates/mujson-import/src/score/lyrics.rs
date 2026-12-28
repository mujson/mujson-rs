//! Collect the syllables of each verse and join them into words.
use super::rhythm::SourceHead;
use super::*;
use mujson_core::codes::*;
use mujson_core::{Emphasis, NoteKind, PrintedText};

#[derive(Default)]
pub(super) struct Lyrics<'a, 'i> {
    lines: BTreeMap<&'a str, Vec<LyricClaim<'a, 'i>>>,
    lost: BTreeMap<&'a str, Vec<(Position, &'a str, Xml<'a, 'i>)>>,
}

fn verse<'a>(row: Xml<'a, '_>) -> &'a str {
    row.attribute("number")
        .or_else(|| row.attribute("name"))
        .unwrap_or("1")
}

fn lyric_language<'a>(
    lyric: Xml<'a, '_>,
    first_text: Option<Xml<'a, '_>>,
) -> Result<Option<String>> {
    let lang = ("http://www.w3.org/XML/1998/namespace", "lang");
    let explicit = first_text
        .and_then(|text| text.attribute(lang))
        .or_else(|| lyric.attribute(lang));
    if let Some(tag) = explicit {
        return Ok(Some(tag.to_owned()));
    }
    let defaults = child(lyric.document().root_element(), "defaults");
    let mut best = None::<(usize, &'a str)>;
    let mut conflict = false;
    for row in defaults
        .into_iter()
        .flat_map(|node| children(node, "lyric-language"))
    {
        let number = row.attribute("number");
        let name = row.attribute("name");
        if number.is_some_and(|number| number != lyric.attribute("number").unwrap_or("1"))
            || name.is_some() && name != lyric.attribute("name")
        {
            continue;
        }
        let tag = row.attribute(lang).ok_or_else(|| {
            at(
                row,
                INVALID_MUSICXML_LYRIC_LANGUAGE,
                "Give the language of these lyrics in the xml:lang attribute",
            )
        })?;
        let specificity = usize::from(number.is_some()) + usize::from(name.is_some());
        match best {
            Some((prior, _)) if specificity < prior => {}
            Some((prior, old)) if specificity == prior => {
                conflict |= !tag.eq_ignore_ascii_case(old)
            }
            _ => {
                best = Some((specificity, tag));
                conflict = false;
            }
        }
    }
    if conflict {
        return Err(at(
            lyric,
            INVALID_MUSICXML_LYRIC_LANGUAGE,
            "The file gives this verse two different languages. Choose one language for the verse",
        ));
    }
    Ok(best.map(|(_, tag)| tag.to_owned()))
}

struct LyricClaim<'a, 'i> {
    node: Xml<'a, 'i>,
    at: Position,
    voice: &'a str,
    staff: u16,
    language: Option<String>,
    syllable: Syllable,
    /// Whether every head of its item is a silent cue head.
    silent: bool,
    starts_word: bool,
    ends_word: bool,
    times: Option<Vec<u32>>,
    style: Option<LyricStyle>,
}

impl<'a, 'i> Lyrics<'a, 'i> {
    pub(super) fn mark_loss(&mut self, row: Xml<'a, 'i>, at: Position, voice: &'a str) {
        if !xml::hidden(row)
            && children(row, "text").any(|text| {
                !xml::hidden(text)
                    && text
                        .text()
                        .is_some_and(|ink| !mujson_core::blank_printed_text(ink))
            })
        {
            self.lost
                .entry(verse(row))
                .or_default()
                .push((at, voice, row));
        }
    }

    pub(super) fn observe(
        &mut self,
        head: &SourceHead<'a, 'i>,
        at_pos: Position,
        voice: &'a str,
        silent: bool,
        out: &mut Output,
        target: impl Fn() -> String,
    ) -> Result<bool> {
        let mut used = false;
        let mut seen = Vec::new();
        for row in children(head.xml, "lyric") {
            if seen.iter().any(|&old| xml::same_element(old, row)) {
                out.notices.push(xml::notice(
                    row,
                    DUPLICATE_MUSICXML_LYRIC,
                    "This note has the same syllable twice. Kept one copy",
                ));
                continue;
            }
            seen.push(row);
            if !xml::printed_lyric(head.xml, row) {
                out.notices.push(xml::notice(
                    row,
                    UNPRINTED_LYRIC_DROPPED,
                    "Left out an unprinted lyric",
                ));
                continue;
            }
            let is_arc = |text| matches!(text, "\u{203f}" | "\u{e550}" | "\u{e551}" | "\u{e552}");
            let unsupported_elision = elements(row).any(|piece| {
                let raw = piece
                    .text()
                    .unwrap_or("")
                    .trim_matches(|ch: char| ch.is_ascii_whitespace());
                if piece.has_tag_name("elision") {
                    piece.attribute("smufl").map_or_else(
                        || !raw.trim().is_empty() && !is_arc(raw),
                        |glyph| !glyph.starts_with("lyricsElision"),
                    )
                } else {
                    piece.has_tag_name("text")
                        && !is_arc(raw)
                        && raw.chars().any(|ch| matches!(ch, '\u{e550}' | '\u{e552}'))
                }
            });
            if unsupported_elision {
                self.mark_loss(row, at_pos, voice);
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_LYRIC_ELISION_LOSS,
                    "Left out this lyric because MuJSON cannot print the sign joining its \
                     syllables",
                ));
                continue;
            }
            let mut runs: Vec<_> = elements(row)
                .filter_map(|piece| match piece.tag_name().name() {
                    "text" if xml::hidden(piece) => {
                        out.notices.push(xml::notice(
                            piece,
                            UNPRINTED_LYRIC_DROPPED,
                            "Left out an unprinted lyric fragment",
                        ));
                        None
                    }
                    "text" => piece.text().map(|text| (piece, text)),
                    "elision" => Some((piece, "")),
                    _ => None,
                })
                .collect();
            let mut underscore = None;
            for (piece, raw) in runs.iter_mut().rev() {
                if piece.has_tag_name("elision") {
                    break;
                }
                let prefix = raw.trim_end_matches(|character: char| {
                    character == '_' || character.is_whitespace()
                });
                if raw[prefix.len()..].contains('_') {
                    underscore.get_or_insert(*piece);
                }
                if underscore.is_some() {
                    *raw = prefix;
                }
                if !prefix.is_empty() {
                    break;
                }
            }
            if let Some(piece) = underscore {
                out.notices.push(xml::notice(
                    piece,
                    MUSICXML_LYRIC_UNDERSCORE_EXTENDER,
                    "Read trailing underscores as a lyric extender",
                ));
            }
            let mut first_run: Option<Xml<'_, '_>> = None;
            let mut text = PrintedText::default();
            for (piece, raw) in runs {
                if piece.has_tag_name("elision") {
                    if piece.text().is_none_or(|raw| raw.trim().is_empty())
                        && !piece.has_attribute("smufl")
                    {
                        text.push_text(" ", Emphasis::Plain);
                    } else {
                        text.push_glyph(
                            mujson_core::printed_glyph("lyricsElision").expect("lyric glyph"),
                        );
                    }
                } else if !mujson_core::blank_printed_text(raw) {
                    // A standalone undertie is a separator, including when
                    // MusicXML writes it as a styled text run.
                    if !is_arc(raw.trim()) {
                        if let Some(first) = first_run {
                            if [
                                "font-family",
                                "font-size",
                                "font-style",
                                "font-weight",
                                "color",
                            ]
                            .iter()
                            .any(|&attr| first.attribute(attr) != piece.attribute(attr))
                            {
                                out.notices.push(xml::notice(
                                    piece,
                                    MUSICXML_PRINTED_RUN_STYLE_LOSS,
                                    "Used one style for all parts of this syllable",
                                ));
                            }
                        } else {
                            first_run = Some(piece);
                        }
                    }
                    let raw = if is_arc(raw.trim()) { raw.trim() } else { raw };
                    presentation::append(&mut text, raw, Emphasis::Plain);
                } else if raw.chars().all(char::is_whitespace) {
                    text.push_text(raw, Emphasis::Plain);
                }
            }
            let text = text.tidy().to_string();
            if text.is_empty() {
                continue;
            }
            if NoteKind::of(&head.head.note) == NoteKind::Rest {
                self.mark_loss(row, at_pos, voice);
                out.notices.push(xml::notice(
                    row,
                    MUSICXML_REST_LYRIC_LOSS,
                    "Left out this lyric because it stands under a rest",
                ));
                continue;
            }
            let number = verse(row);
            let first_text = child(row, "text");
            let language = lyric_language(row, first_text)?;
            let extender = (underscore.is_some()
                || child(row, "extend")
                    .is_some_and(|node| node.attribute("type").is_none_or(|kind| kind == "start")))
            .then_some(true);
            let times = row
                .attribute("time-only")
                .map(|raw| routes::passes(row, raw))
                .transpose()?;
            let font_node = first_text
                .filter(|text| {
                    text.attributes().any(|attr| {
                        matches!(attr.name(), "font-style" | "font-weight" | "font-size")
                    })
                })
                .unwrap_or(row);
            let font = presentation::font(font_node, true)?;
            let placement = row
                .attribute("placement")
                .map(|side| {
                    xml::vocabulary(
                        row,
                        "placement",
                        side,
                        INVALID_APPEARANCE_PROPERTIES,
                        side.parse(),
                    )
                })
                .transpose()?;
            let alignment = row
                .attribute("halign")
                .or_else(|| row.attribute("justify"))
                .or_else(|| first_text.and_then(|text| text.attribute("halign")))
                .map(str::to_owned);
            let color = row
                .attribute("color")
                .or_else(|| first_text.and_then(|text| text.attribute("color")))
                .map(str::to_owned);
            let id = target();
            let style =
                (font.is_some() || placement.is_some() || color.is_some() || alignment.is_some())
                    .then(|| LyricStyle {
                        of: id.clone(),
                        line: 0,
                        bracketed: None,
                        enclosure: None,
                        alignment,
                        placement,
                        color,
                        size: None,
                        font,
                    });
            let syllable = Syllable {
                note_id: id,
                extender,
                text,
            };
            let (starts_word, ends_word) = match value(row, "syllabic").unwrap_or("single") {
                "single" => (true, true),
                "begin" => (true, false),
                "middle" => (false, false),
                "end" => (false, true),
                _ => {
                    return Err(at(
                        row,
                        INVALID_MUSICXML_LYRIC,
                        "Mark this syllable as single, begin, middle or end",
                    ))
                }
            };
            self.lines.entry(number).or_default().push(LyricClaim {
                node: row,
                syllable,
                at: at_pos,
                voice,
                staff: head.staff,
                language,
                silent,
                starts_word,
                ends_word,
                times,
                style,
            });
            used = true;
        }
        Ok(used)
    }

    pub(super) fn finish(
        mut self,
        part: &str,
        homes: &BTreeMap<&str, (String, u16)>,
        out: &mut Output,
    ) -> Result<()> {
        let mut rows = Vec::new();
        let mut lines: Vec<_> = self.lines.into_iter().collect();
        lines.sort_by_key(|(_, claims)| claims.iter().map(|row| row.node.range().start).min());
        let number = |label: &str| label.parse::<u32>().ok().filter(|n| *n != 0);
        let mut numeric: Vec<_> = lines
            .iter_mut()
            .filter_map(|(label, claims)| number(label).map(|rank| (rank, std::mem::take(claims))))
            .collect();
        numeric.sort_by_key(|(rank, _)| *rank);
        // Named verses keep the slots in which the source first prints them.
        let mut numeric = numeric.into_iter();
        let mut parallel = Vec::new();
        let mut primary = Vec::new();
        let mut rounds = BTreeMap::<Option<String>, u32>::new();
        for (label, claims) in lines {
            let (label, claims) = if number(label).is_some() {
                let (_, claims) = numeric.next().expect("numbered verse slot");
                (verse(claims[0].node), claims)
            } else {
                (label, claims)
            };
            let language = claims
                .iter()
                .find_map(|claim| claim.language.as_ref())
                .cloned();
            let round = rounds
                .entry(language.as_ref().map(|lang| lang.to_ascii_lowercase()))
                .or_default();
            *round += 1;
            let mut locations = BTreeMap::<_, BTreeSet<_>>::new();
            let mut cuts = BTreeMap::new();
            let mut shared = None;
            for claim in &claims {
                locations.entry(claim.voice).or_default().insert((
                    claim.staff,
                    claim.node.attribute("placement") == Some("above"),
                ));
                // Words under a cue note are not sung beside those of a voice.
                if !claim.silent
                    && cuts
                        .insert(claim.at, claim.voice)
                        .is_some_and(|earlier| earlier != claim.voice)
                {
                    shared.get_or_insert(claim.node);
                }
            }
            let distinct = locations.values().all(|places| places.len() == 1)
                && locations.values().flatten().collect::<BTreeSet<_>>().len() == locations.len();
            if let Some(source) = shared {
                let message = if distinct {
                    "Two voices have the same verse number but print the words in different places. \
                     Gave each voice its own line"
                } else {
                    "Two voices sing at the same time under one lyric number; each voice was given a \
                     line of its own"
                };
                out.notices
                    .push(xml::notice(source, MUSICXML_PARALLEL_LYRIC_LINES, message));
                let mut by_voice = BTreeMap::<_, Vec<_>>::new();
                for claim in claims {
                    by_voice.entry(claim.voice).or_default().push(claim);
                }
                let mut lines: Vec<_> = by_voice.into_values().collect();
                lines.sort_by_key(|claims| homes.get(claims[0].voice).map(|(name, _)| name));
                let mut lines = lines.into_iter();
                primary.push((
                    label,
                    language.clone(),
                    lines.next().expect("parallel voices"),
                    None,
                ));
                parallel
                    .extend(lines.map(|claims| (label, language.clone(), claims, Some(*round))));
            } else {
                primary.push((label, language, claims, None));
            }
        }
        for (label, language, mut claims, parallel_round) in primary.into_iter().chain(parallel) {
            // Of two notes at one moment, one may end the word before the other's.
            claims.sort_by_key(|row| (row.at, row.starts_word, row.silent));
            claims.dedup_by(|a, b| {
                a.at == b.at
                    && a.syllable == b.syllable
                    && a.starts_word == b.starts_word
                    && a.ends_word == b.ends_word
                    && a.language == b.language
                    && a.times == b.times
                    && a.style == b.style
            });
            merge_printed_twice(&mut claims, out);
            let mut slots = BTreeSet::new();
            for claim in &claims {
                if !slots.insert((claim.at, claim.voice)) {
                    return Err(at(
                        claim.node,
                        LYRIC_SLOT_CONFLICT,
                        "Two syllables in this verse start at the same time in one voice. Give \
                         them separate verses",
                    ));
                }
            }
            let times = claims.first().and_then(|row| row.times.clone());
            let mut words = Vec::new();
            let mut pending = Vec::new();
            let voice = claims
                .first()
                .map(|row| row.voice)
                .filter(|&voice| claims.iter().all(|row| row.voice == voice));
            let losses = self.lost.entry(label).or_default();
            losses.sort_by_key(|(cut, _, row)| (*cut, row.range().start));
            let mut lost = losses
                .iter()
                .filter(|(_, lane, _)| voice.is_none_or(|voice| voice == *lane))
                .peekable();
            let mut broken = false;
            let mut after_cue = false;
            let mut previous = None;
            let mut before = None::<(_, &str)>;
            let mut last = None;
            let line = u32::try_from(rows.len() + 1).expect("bounded lyric count");
            let path = format!("/lyrics/{}/{}", super::source::escape(part), rows.len());
            if let Some(first) = claims.first() {
                out.origins.record(path.clone(), None, first.node);
            }
            for claim in claims {
                last = Some(claim.node);
                if claim.times != times {
                    return Err(at(
                        claim.node,
                        UNSUPPORTED_MUSICXML_LYRIC,
                        "Mark all syllables of this verse for the same passes through the repeat",
                    ));
                }
                while lost.peek().is_some_and(|(cut, _, row)| {
                    (*cut, row.range().start) < (claim.at, claim.node.range().start)
                }) {
                    let (_, _, row) = lost.next().expect("next loss");
                    apply_lyric_loss(*row, &mut broken, &mut pending, &mut words);
                }
                let mut starts_word = claim.starts_word;
                if !broken && starts_word != pending.is_empty() {
                    if claim.silent || after_cue {
                        divided(claim.node, out);
                    } else {
                        // The mark of the syllable before says whether a hyphen is printed
                        // between the two, and so whether they are one word.
                        let sung_on = previous.is_none_or(|(from, voice)| {
                            voice == claim.voice && goes_on(out, from, claim.at)
                        });
                        starts_word = pending.is_empty() || !sung_on;
                        let text = &claim.syllable.text;
                        let mark = syllabic(claim.starts_word, claim.ends_word);
                        let message = match &before {
                            None => format!(
                                "{text:?} is marked {mark:?}, but no syllable stands before it; \
                                 it begins a word"
                            ),
                            Some((earlier, sign)) if pending.is_empty() => format!(
                                "{text:?} is marked {mark:?}, but {earlier:?} before it is marked {sign:?}, \
                                 without a hyphen after it; {text:?} begins a word"
                            ),
                            Some((earlier, sign)) if starts_word => format!(
                                "{earlier:?} is marked {sign:?}, but {text:?} after it is marked {mark:?}, and \
                                 the music does not go on from one to the other; the word ends with {earlier:?}, \
                                 without a hyphen"
                            ),
                            Some((earlier, sign)) => format!(
                                "{earlier:?} is marked {sign:?}, with a hyphen after it, but {text:?} is marked \
                                 {mark:?}; the hyphen decides, so {text:?} belongs to the same word"
                            ),
                        };
                        out.notices
                            .push(xml::notice(claim.node, SOURCE_REPAIRED, message));
                    }
                }
                previous = Some((claim.at, claim.voice));
                before = Some((
                    claim.syllable.text.clone(),
                    syllabic(claim.starts_word, claim.ends_word),
                ));
                after_cue = claim.silent;
                if starts_word && !pending.is_empty() {
                    words.push(LyricWord(std::mem::take(&mut pending)));
                }
                if claim.starts_word || claim.ends_word {
                    broken = false;
                }
                out.origins.record(
                    format!("{path}/words/{}/{}", words.len(), pending.len()),
                    None,
                    claim.node,
                );
                pending.push(claim.syllable);
                if claim.ends_word {
                    words.push(LyricWord(std::mem::take(&mut pending)));
                }
                if let Some(mut style) = claim.style {
                    style.line = line;
                    out.origins.push(
                        &mut out.appearance.lyric,
                        "/appearance/lyric",
                        style,
                        |_| None,
                        claim.node,
                    );
                }
            }
            for (_, _, row) in lost {
                apply_lyric_loss(*row, &mut broken, &mut pending, &mut words);
            }
            if !pending.is_empty() {
                let last = last.expect("open word contains a syllable");
                if after_cue {
                    divided(last, out);
                } else {
                    let (text, sign) = before.expect("the last syllable");
                    out.notices.push(xml::notice(
                        last,
                        SOURCE_REPAIRED,
                        format!("{text:?} is marked {sign:?}, but no syllable follows in this lyric line; the \
                         word ends here, without a hyphen"),
                    ));
                }
                words.push(LyricWord(pending));
            }
            if !words.is_empty() {
                rows.push(LyricLine {
                    language,
                    times: times.or_else(|| parallel_round.map(|round| vec![round])),
                    of: None,
                    words,
                });
            }
        }
        if !rows.is_empty() {
            out.lyrics.push((part.into(), rows));
        }
        Ok(())
    }
}

/// The `syllabic` mark that says whether a syllable begins and ends a word.
fn syllabic(starts_word: bool, ends_word: bool) -> &'static str {
    match (starts_word, ends_word) {
        (true, true) => "single",
        (true, false) => "begin",
        (false, false) => "middle",
        (false, true) => "end",
    }
}

/// Merges syllables that one lyric line writes twice under one note, with the same text and
/// appearance. Such copies print on top of each other, so a hyphen after one of them counts.
fn merge_printed_twice(claims: &mut Vec<LyricClaim<'_, '_>>, out: &mut Output) {
    claims.dedup_by(|copy, first| {
        let same = copy.at == first.at
            && copy.syllable == first.syllable
            && copy.language == first.language
            && copy.times == first.times
            && copy.style == first.style;
        if same {
            first.starts_word &= copy.starts_word;
            first.ends_word &= copy.ends_word;
            out.notices.push(xml::notice(
                copy.node,
                DUPLICATE_MUSICXML_LYRIC,
                "This syllable appears twice with different word breaks. Kept one copy",
            ));
        }
        same
    });
}

/// Whether some way through the score plays on from one position to a later one without going
/// back. It may leave out measures between them, such as an ending of another pass.
fn goes_on(out: &Output, from: Position, to: Position) -> bool {
    out.route_visits.is_empty()
        || out.route_visits.iter().enumerate().any(|(index, first)| {
            first.measure == from.bar
                && (first.from..first.to).contains(&from.at)
                && out.route_visits[index..]
                    .windows(2)
                    .take_while(|pair| pair[0].measure < pair[1].measure)
                    .map(|pair| pair[1].measure)
                    .chain([from.bar])
                    .any(|bar| bar == to.bar)
        })
}

/// Report a word that a syllable under a cue note leaves without its beginning
/// or end: its syllables are kept, as words of their own.
fn divided(node: Xml<'_, '_>, out: &mut Output) {
    out.notices.push(xml::notice(
        node,
        MUSICXML_CUE_LYRIC_DIVIDED,
        "The syllables at a cue note form no complete word and were kept as separate words",
    ));
}

fn apply_lyric_loss(
    row: Xml<'_, '_>,
    broken: &mut bool,
    pending: &mut Vec<Syllable>,
    words: &mut Vec<LyricWord>,
) {
    match xml::value(row, "syllabic") {
        Some("begin" | "middle") => *broken = true,
        Some("end") => {
            *broken = false;
            if !pending.is_empty() {
                words.push(LyricWord(std::mem::take(pending)));
            }
        }
        _ => {}
    }
}
