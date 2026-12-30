use mujson_core::schema::{Item, OssiaKind, OssiaSide};
use mujson_import::import_bytes;

const MAIN:&str="<Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
const ALT:&str="<Chord><durationType>quarter</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>";
const EMPTY: &str = "<Rest><durationType>measure</durationType></Rest>";
const SMALL: &str = "<StaffType><small>1</small></StaffType><cutaway>1</cutaway>";

fn song(parts: &[(&str, &str, &str, Vec<&str>)]) -> mujson_core::Score {
    imported(parts).score
}

fn imported(parts: &[(&str, &str, &str, Vec<&str>)]) -> mujson_import::Imported {
    let mut decl = String::new();
    let mut data = String::new();
    for (i, (name, key, flags, ms)) in parts.iter().enumerate() {
        decl+=&format!("<Part><Staff>{flags}</Staff><trackName>{name}</trackName><Instrument><instrumentId>{key}</instrumentId></Instrument></Part>");
        data += &format!("<Staff id='{}'>", i + 1);
        for a in ms {
            data += &format!("<Measure><voice>{a}</voice></Measure>");
        }
        data += "</Staff>"
    }
    let f = format!("<museScore version='4.60'><Score>{decl}{data}</Score></museScore>");
    import_bytes(
        f.replace("<voice><startRepeat/>", "<startRepeat/><voice>")
            .replace(
                "<endRepeat>3</endRepeat></voice>",
                "</voice><endRepeat>3</endRepeat>",
            )
            .replace(
                "<endRepeat>2</endRepeat></voice>",
                "</voice><endRepeat>2</endRepeat>",
            )
            .as_bytes(),
    )
    .unwrap()
}

#[test]
fn the_whole_staff_has_one_host_but_each_passage_is_a_separate_choice() {
    let score = song(&[
        (
            "Voice",
            "voice.soprano",
            SMALL,
            vec![EMPTY, ALT, EMPTY, EMPTY, ALT, EMPTY],
        ),
        ("Singer", "voice.tenor", "", vec![MAIN; 6]),
    ]);
    let part = &score.document().music.parts[0];
    let groups = part.ossia.as_ref().unwrap();
    assert_eq!(groups.len(), 2);
    assert_ne!(groups[0].staves[0].id, groups[1].staves[0].id);
    assert!(groups.iter().all(|q| q.kind == OssiaKind::Choice
        && q.text.is_none()
        && q.staves[0].host == part.staves[0].id.as_ref().unwrap().as_str()));
    assert_eq!(score.readings().count(), 4);
    let main = part.voices[0].id.as_ref().unwrap();
    let alternative = part.voices[1].id.as_ref().unwrap();
    assert_eq!(
        score.document().music.measures[0]
            .voices
            .as_ref()
            .unwrap()
            .0
            .len(),
        1
    );
    let view = score.readings().next().unwrap();
    assert!(view.selects_head(2, main, 0, 0));
    assert!(!view.selects_head(2, alternative, 0, 0));
    assert!(score
        .readings()
        .any(|r| !r.selects_head(2, main, 0, 0) && r.selects_head(2, alternative, 0, 0)));
}

#[test]
fn the_ossia_keeps_the_printed_rests_and_its_host_may_pause_inside() {
    let cue = format!("<Rest><durationType>quarter</durationType></Rest>{ALT}{ALT}{ALT}");
    let label = format!("<StaffText><text>Oppure:</text></StaffText>{MAIN}{MAIN}{MAIN}{MAIN}");
    let four = ALT.repeat(4);
    let normal = MAIN.repeat(4);
    let score = song(&[
        (
            "Main",
            "keyboard.piano",
            "",
            vec![&label, EMPTY, &normal, MAIN, MAIN, MAIN, MAIN],
        ),
        (
            "Other",
            "keyboard.piano",
            SMALL,
            vec![&cue, &four, &four, EMPTY, EMPTY, EMPTY, EMPTY],
        ),
    ]);
    let g = &score.document().music.parts[0].ossia.as_ref().unwrap()[0];
    assert_eq!(g.text.as_deref(), Some("Oppure:"));
    let v = &score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0;
    assert!(v
        .iter()
        .any(|(_, events)| matches!(&events[0],Item::Note(h)if h.note=="rest")));
    let style = &score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .ossia
        .as_ref()
        .unwrap()[0];
    assert_eq!(style.side, Some(OssiaSide::Below));
}
#[test]
fn a_cue_cannot_pick_between_two_singers() {
    let old = song(&[
        ("Small", "voice.vocals", SMALL, vec![ALT, EMPTY, EMPTY]),
        ("X", "voice.soprano", "", vec![MAIN; 3]),
        ("Y", "voice.alto", "", vec![MAIN; 3]),
    ]);
    assert!(old.document().music.parts.iter().all(|p| p.ossia.is_none()));
}

#[test]
fn full_size_or_simply_playing_alone_does_not_make_an_alternative() {
    for (label, family, flags, host) in [
        ("Flute", "wind.flute", SMALL, MAIN),
        ("Other", "keyboard.piano", SMALL, EMPTY),
        ("Voice", "keyboard.piano", "<cutaway>1</cutaway>", MAIN),
        ("Verse 2", "keyboard.piano", SMALL, MAIN),
        (
            "Small",
            "keyboard.piano",
            "<StaffType><small>1</small></StaffType>",
            MAIN,
        ),
    ] {
        let score = song(&[
            (label, family, flags, vec![EMPTY, ALT, EMPTY]),
            ("Main", "keyboard.piano", "", vec![MAIN, host, MAIN]),
        ]);
        assert_eq!(score.document().music.parts.len(), 2, "{label}");
    }
}

#[test]
fn a_change_of_host_between_passages_keeps_the_entire_staff() {
    let score = song(&[
        (
            "Side",
            "voice.soprano",
            SMALL,
            vec![ALT, EMPTY, EMPTY, ALT, EMPTY],
        ),
        (
            "A",
            "voice.soprano",
            "",
            vec![MAIN, MAIN, EMPTY, EMPTY, EMPTY],
        ),
        (
            "B",
            "voice.soprano",
            "",
            vec![EMPTY, MAIN, MAIN, MAIN, MAIN],
        ),
    ]);
    assert_eq!(score.document().music.parts.len(), 3);
    assert!(score
        .document()
        .music
        .parts
        .iter()
        .all(|p| p.ossia.is_none()));
}

#[test]
fn a_numeral_in_the_name_can_assign_a_full_size_staff_only_with_a_repeat() {
    let a = format!("<startRepeat/>{MAIN}");
    let main = format!("{MAIN}<endRepeat>3</endRepeat>");
    let oss = format!("<StaffText><text>Ossia</text></StaffText>{ALT}");
    let score = song(&[
        ("Voice", "voice.vocals", "", vec![&a, &main, MAIN]),
        ("Voice (v.2)", "voice.vocals", "", vec![EMPTY, &oss, EMPTY]),
    ]);
    let part = &score.document().music.parts[0];
    let g = &part.ossia.as_ref().unwrap()[0];
    assert_eq!(g.kind, OssiaKind::Merge);
    let main = part.voices[0].id.as_ref().unwrap();
    let member = part.voices[1].id.as_ref().unwrap();
    let view = score.readings().next().unwrap();
    for (i, step) in view
        .route
        .visits()
        .iter()
        .enumerate()
        .filter(|(_, r)| r.measure == 1)
    {
        assert_eq!(
            view.selects_head(i + 1, main, 0, 0),
            step.printed_pass(None) != Some(2)
        );
        assert_eq!(
            view.selects_head(i + 1, member, 0, 0),
            step.printed_pass(None) == Some(2)
        );
    }
}

#[test]
fn the_label_of_an_ordinary_instrument_is_not_a_cue() {
    let score = song(&[
        ("Ossia", "wind.flute", "", vec![ALT, EMPTY, EMPTY]),
        ("Flute", "wind.flute", "", vec![MAIN; 3]),
    ]);
    assert_eq!(score.document().music.parts.len(), 2);
}

#[test]
fn an_unprinted_spacer_does_not_replace_the_beginning_of_the_measure() {
    let displaced = format!("<location><fractions>1/4</fractions></location>{ALT}");
    let pair = format!("{MAIN}{MAIN}");
    let score = song(&[
        (
            "Small",
            "voice.vocals",
            SMALL,
            vec![EMPTY, &displaced, EMPTY],
        ),
        ("Singer", "voice.soprano", "", vec![MAIN, &pair, MAIN]),
    ]);
    let part = &score.document().music.parts[0];
    let host = part.voices[0].id.as_deref().unwrap();
    let alt = part.voices[1].id.as_deref().unwrap();
    let alternate = score.readings().nth(1).unwrap();
    assert!(alternate.selects_head(2, host, 0, 0));
    assert!(!alternate.selects_head(2, host, 1, 0));
    assert!(alternate.selects_head(2, alt, 1, 0));
}

#[test]
fn the_name_of_a_part_can_cover_two_overlapping_passes() {
    let a = format!("<startRepeat/>{MAIN}");
    let last = format!("{MAIN}<endRepeat>3</endRepeat>");
    let score = song(&[
        ("Singer", "voice.vocals", "", vec![&a, MAIN, &last]),
        ("Verse 2", "voice.vocals", "", vec![EMPTY, ALT, EMPTY]),
        ("Verse 3", "voice.vocals", "", vec![ALT, ALT, EMPTY]),
    ]);
    let group = &score.document().music.parts[0];
    assert_eq!(group.ossia.as_ref().unwrap().len(), 2);
    let read = score.readings().next().unwrap();
    let mut checked = 0;
    for (n, visit) in read.route.visits().iter().enumerate() {
        if visit.measure != 1 {
            continue;
        }
        let mask: Vec<_> = group
            .voices
            .iter()
            .map(|t| read.selects_head(n + 1, t.id.as_deref().unwrap(), 0, 0))
            .collect();
        assert_eq!(mask.iter().filter(|v| **v).count(), 1);
        assert_eq!(mask[0], visit.printed_pass(None) == Some(1));
        checked += 1;
    }
    assert_eq!(checked, 3);
}

#[test]
fn a_head_in_an_unrelated_staff_keeps_the_ordinary_part_and_its_notice() {
    let f=format!("<museScore version='4.60'><Score><Part><Staff/><Instrument><instrumentId>voice.soprano</instrumentId></Instrument></Part><Part><Staff>{SMALL}</Staff><Instrument><instrumentId>wind.flute</instrumentId></Instrument></Part><Staff id='1'><Measure><voice>{MAIN}</voice></Measure><Measure><voice>{MAIN}</voice></Measure><Measure><voice>{MAIN}</voice></Measure></Staff><Staff id='2'><Measure><voice>{EMPTY}</voice></Measure><Measure><voice>{ALT}</voice></Measure><Measure><voice>{EMPTY}</voice></Measure></Staff></Score></museScore>");
    let out = import_bytes(f.as_bytes()).unwrap();
    assert!(out
        .source_notices
        .iter()
        .any(|a| a.message.contains("ordinary staff")));
    assert_eq!(out.score.document().music.parts.len(), 2)
}

#[test]
fn a_label_on_the_host_does_not_assign_a_pass_to_the_other_staff() {
    let declared = format!("<StaffText><text>3rd. Verse</text></StaffText>{MAIN}");
    let score = song(&[
        ("Voice", "voice.singer", "", vec![&declared, MAIN, MAIN]),
        ("Cue", "voice.singer", SMALL, vec![EMPTY, ALT, EMPTY]),
    ]);
    assert_eq!(score.document().music.parts.len(), 2);
}
#[test]
fn an_ossia_can_replace_the_first_syllable_without_rewriting_the_word() {
    let syllable = |position: &str, word: &str| {
        MAIN.replace(
            "</Chord>",
            &format!("<Lyrics><syllabic>{position}</syllabic><text>{word}</text></Lyrics></Chord>"),
        )
    };
    let first = syllable("begin", "ha");
    let last = syllable("end", "lo");
    let score = song(&[
        ("Main", "voice.soprano", "", vec![&first, &last, MAIN]),
        ("Small", "voice.alto", SMALL, vec![ALT, EMPTY, EMPTY]),
    ]);
    let music = &score.document().music;
    assert_eq!(music.parts.len(), 1);
    let voice = music.parts[0].voices[0].id.as_deref().unwrap();
    let word = &score.document().lyrics.as_ref().unwrap().0[0].1[0].words[0];
    assert_eq!(word.0.len(), 2);
    let mut heard = Vec::new();
    for reading in score.readings() {
        assert!(reading.selects_head(2, voice, 0, 0));
        heard.push(reading.selects_head(1, voice, 0, 0));
    }
    assert_eq!(heard, [true, false]);
}

#[test]
fn a_late_instrumental_cue_cannot_use_another_instruments_music() {
    let keys = vec![MAIN, MAIN, EMPTY, EMPTY, EMPTY];
    let score = song(&[
        ("Piano", "keyboard.piano", "", keys),
        (
            "Cue",
            "keyboard.piano",
            SMALL,
            vec![ALT, EMPTY, EMPTY, ALT, EMPTY],
        ),
        ("Oboe", "wind.oboe", "", vec![MAIN; 5]),
    ]);
    assert_eq!(score.document().music.parts.len(), 3);
}

#[test]
fn a_rest_replaces_only_the_pass_without_a_syllable() {
    let lyric = |n: u32| format!("<Lyrics><no>{n}</no><text>la</text></Lyrics>");
    let sung = |words: String| MAIN.replace("</Chord>", &format!("{words}</Chord>"));
    let first = format!("<startRepeat/>{}", sung(lyric(0) + &lyric(1)));
    let last = format!("{MAIN}<endRepeat>3</endRepeat>");
    let solo = sung(lyric(0));
    let both = sung(lyric(0) + &lyric(1));
    for (bar, expected) in [(&solo, false), (&both, true)] {
        let score = song(&[
            ("Singer", "voice.vocals", "", vec![&first, bar, MAIN, &last]),
            (
                "Verse 2",
                "voice.vocals",
                "",
                vec![EMPTY, EMPTY, ALT, EMPTY],
            ),
        ]);
        let part = &score.document().music.parts[0];
        let main = part.voices[0].id.as_deref().unwrap();
        assert!(part.ossia.is_some());
        let read = score.readings().next().unwrap();
        for (i, v) in read.route.visits().iter().enumerate() {
            if v.measure == 1 {
                assert_eq!(
                    read.selects_head(i + 1, main, 0, 0),
                    expected || v.printed_pass(None) != Some(2)
                );
            }
            if v.measure == 0 {
                assert!(read.selects_head(i + 1, main, 0, 0));
            }
        }
    }
}

#[test]
fn the_ossia_voice_owns_its_hairpin_and_not_the_host() {
    let wedge = r#"<Spanner type="HairPin"><HairPin><subtype>0</subtype></HairPin><next><location><fractions>1/4</fractions></location></next></Spanner>"#;
    let alt = format!("{wedge}{ALT}");
    let score = song(&[
        ("Voice", "voice.soprano", SMALL, vec![EMPTY, &alt, EMPTY]),
        ("Singer", "voice.tenor", "", vec![MAIN; 3]),
    ]);
    let m = &score.document().music;
    assert_eq!(m.parts.len(), 1);
    let hairpin = &m.spans.as_ref().unwrap().hairpin.as_ref().unwrap()[0];
    assert_eq!(hairpin.scope, m.parts[0].voices[1].id);
}

#[test]
fn words_move_once_but_an_empty_staff_cannot_change_the_host_dynamic() {
    let words = "<StaffText><text>lento assai</text></StaffText>";
    let p = "<Dynamic><voiceAssignment>currentVoiceOnly</voiceAssignment><subtype>p</subtype></Dynamic>";
    let first = format!("{words}{p}{EMPTY}");
    let alt = format!("{words}{p}{ALT}");
    let host = format!("{words}{MAIN}");
    let result = imported(&[
        ("Voice", "voice.soprano", SMALL, vec![&first, &alt, EMPTY]),
        ("Singer", "voice.tenor", "", vec![&host, MAIN, MAIN]),
    ]);
    assert!(result
        .source_notices
        .iter()
        .any(|d| d.code == "MUSESCORE_PRINT_LOSS" && d.message.contains("dynamics")));
    assert!(result
        .source_notices
        .iter()
        .any(|d| d.code == "MUSESCORE_PRINT_LOSS" && d.message.contains("words")));
    let m = &result.score.document().music;
    assert_eq!(m.parts.len(), 1);
    for b in &m.measures[..2] {
        let d = b.directions.as_ref().unwrap();
        let text = d.text.as_ref().unwrap();
        assert_eq!(text.len(), 1);
        assert_eq!(text[0].staff, m.parts[0].voices[0].staff);
    }
    assert!(m.measures[0].directions.as_ref().unwrap().dynamic.is_none());
    assert_eq!(
        m.measures[1]
            .directions
            .as_ref()
            .unwrap()
            .dynamic
            .as_ref()
            .unwrap()[0]
            .scope,
        m.parts[0].voices[1].id
    );
}

#[test]
fn a_melisma_carries_the_verse_over_an_empty_staff() {
    let a=MAIN.replace("quarter","whole").replace("</Chord>","<Lyrics><text>a</text></Lyrics><Lyrics><no>1</no><ticks_f>1/1</ticks_f><text>b</text></Lyrics></Chord>");
    let first = format!("<startRepeat/>{a}");
    let other = MAIN.replace("</Chord>", "<Lyrics><text>c</text></Lyrics></Chord>");
    let last = format!("{MAIN}<endRepeat>3</endRepeat>");
    let score = song(&[
        (
            "Singer",
            "voice.vocals",
            "",
            vec![&first, &other, MAIN, &last],
        ),
        (
            "Verse 2",
            "voice.vocals",
            "",
            vec![EMPTY, EMPTY, ALT, EMPTY],
        ),
    ]);
    let music = &score.document().music;
    assert_eq!(music.parts.len(), 1);
    let voice = music.parts[0].voices[0].id.as_deref().unwrap();
    let read = score.readings().next().unwrap();
    for (i, v) in read.route.visits().iter().enumerate() {
        if v.measure == 1 {
            assert!(read.selects_head(i + 1, voice, 0, 0));
        }
    }
}

#[test]
fn an_octave_belongs_to_the_member_staff_and_a_position_line_moves_to_the_host_once() {
    let extra = format!(
        r#"<Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location><fractions>1/4</fractions></location></next></Spanner><Spanner type="TextLine"><TextLine><beginText>legato</beginText></TextLine><next><location><fractions>1/4</fractions></location></next></Spanner>{ALT}"#
    );
    let doc = imported(&[
        ("Voice", "voice.soprano", SMALL, vec![EMPTY, &extra, EMPTY]),
        ("Singer", "voice.tenor", "", vec![MAIN; 3]),
    ]);
    assert!(doc
        .source_notices
        .iter()
        .any(|d| d.message.contains("text lines")));
    let m = &doc.score.document().music;
    let spans = m.spans.as_ref().unwrap();
    assert_eq!(m.parts.len(), 1);
    let small = &m.parts[0].voices[1];
    assert_eq!(spans.octave_line.as_ref().unwrap()[0].staff, small.staff);
    assert_eq!(
        spans.line.as_ref().unwrap()[0].scope.as_ref(),
        Some(&m.parts[0].voices[0].staff)
    );
}

#[test]
fn the_words_of_a_choice_sing_on_the_same_pass_as_the_main_line() {
    let main = sung(MAIN, "<Lyrics><text>la</text></Lyrics>");
    let other = sung(
        ALT,
        "<Lyrics><placement>above</placement><text>oh</text></Lyrics>",
    );
    let score = song(&[
        ("Main", "voice.soprano", "", vec![MAIN, &main, MAIN]),
        ("Small", "voice.alto", SMALL, vec![EMPTY, &other, EMPTY]),
    ]);
    let part = &score.document().music.parts[0];
    let rows = &score.document().lyrics.as_ref().unwrap().0[0].1;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].times, None);
    assert_eq!(rows[0].words.len(), 1);
    assert_eq!(rows[1].times.as_deref(), Some([1].as_slice()));
    let alternative = &rows[1].words[0].0[0];
    assert_eq!(alternative.text, "oh");
    let styles = score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .lyric
        .as_ref()
        .unwrap();
    let style = styles.iter().find(|r| r.of == alternative.note_id).unwrap();
    assert_eq!(style.line, 2);
    let mut heard = Vec::new();
    for reading in score.readings() {
        assert_eq!(reading.route.visits().len(), 3);
        heard.push(reading.selects_head(2, part.voices[1].id.as_deref().unwrap(), 0, 0));
    }
    assert_eq!(heard, [false, true]);
}

fn sung(chord: &str, lyrics: &str) -> String {
    chord.replace("</Chord>", &format!("{lyrics}</Chord>"))
}

fn verses(chord: &str, n: usize) -> String {
    let words = (0..n)
        .map(|k| format!("<Lyrics><no>{k}</no><text>la</text></Lyrics>"))
        .collect::<String>();
    sung(chord, &words)
}

fn under_repeat(main: usize, guest: usize) -> mujson_core::Score {
    let start = format!("<startRepeat/>{MAIN}");
    let last = format!("{MAIN}<endRepeat>2</endRepeat>");
    let sung = verses(MAIN, main);
    let alternative = verses(ALT, guest);
    song(&[
        ("Main", "voice.soprano", "", vec![&start, &sung, &last]),
        (
            "Small",
            "voice.alto",
            SMALL,
            vec![EMPTY, &alternative, EMPTY],
        ),
    ])
}

#[test]
fn the_two_small_lines_take_the_two_written_passes_in_order() {
    let score = under_repeat(2, 2);
    let rows = &score.document().lyrics.as_ref().unwrap().0[0].1;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].times, None);
    assert_eq!(rows[1].times, None);
    assert_eq!(rows[2].times.as_deref(), Some([1].as_slice()));
    assert_eq!(rows[3].times.as_deref(), Some([2].as_slice()));
    for reading in score.readings() {
        assert_eq!(reading.route.visits().len(), 6);
    }
}

#[test]
fn the_small_staff_has_no_words_for_a_missing_second_verse() {
    let score = under_repeat(2, 1);
    let rows = &score.document().lyrics.as_ref().unwrap().0[0].1;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].words.len(), 1);
    assert_eq!(rows[2].times.as_deref(), Some([1].as_slice()));
    for reading in score.readings() {
        assert_eq!(reading.route.visits().len(), 6);
    }
}

#[test]
fn one_line_under_a_repeat_sings_on_each_pass_with_either_staff() {
    let score = under_repeat(1, 1);
    let rows = &score.document().lyrics.as_ref().unwrap().0[0].1;
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row.times.as_deref(), Some([1, 2].as_slice()));
    }
}

#[test]
fn a_choice_is_not_a_third_verse_in_a_song_without_repeat_signs() {
    let text = verses(MAIN, 2);
    let cue = verses(ALT, 1);
    let score = song(&[
        ("Main", "voice.soprano", "", vec![MAIN, &text, MAIN]),
        ("Small", "voice.alto", SMALL, vec![EMPTY, &cue, EMPTY]),
    ]);
    let r = mujson_core::interop::strophic_repeat(&score).unwrap();
    assert_eq!(r.rounds, 2);
    assert_eq!(r.measures, [1, 1]);
}

#[test]
fn a_small_staff_in_the_same_part_does_not_make_a_strophic_repeat() {
    let main = verses(MAIN, 1);
    let small = sung(
        ALT,
        "<Lyrics><placement>above</placement><text>lo</text></Lyrics>",
    );
    let raw=format!("<museScore version='4.60'><Score>
    <Part><Staff>{SMALL}</Staff><Staff/><Instrument><instrumentId>voice.soprano</instrumentId></Instrument></Part>
    <Staff id='1'><Measure><voice>{EMPTY}</voice></Measure><Measure><voice>{small}</voice></Measure><Measure><voice>{EMPTY}</voice></Measure></Staff>
    <Staff id='2'><Measure><voice>{MAIN}</voice></Measure><Measure><voice>{main}</voice></Measure><Measure><voice>{MAIN}</voice></Measure></Staff>
    </Score></museScore>");
    let score = import_bytes(raw.as_bytes()).unwrap().score;
    let d = score.document();
    let rows = &d.lyrics.as_ref().unwrap().0[0].1;
    assert_eq!(rows[0].words[0].0[0].text, "la");
    assert_eq!(rows[1].words[0].0[0].text, "lo");
    assert_eq!(rows[1].times.as_deref(), Some([1].as_slice()));
    assert_eq!(score.readings().count(), 2);
    assert!(mujson_core::interop::strophic_repeat(&score).is_none());
    let alt = &rows[1].words[0].0[0].note_id;
    let style = d
        .appearance
        .as_ref()
        .unwrap()
        .lyric
        .as_ref()
        .unwrap()
        .iter()
        .find(|r| &r.of == alt)
        .unwrap();
    assert_eq!(style.line, 2);
}

#[test]
fn player_numbers_distinguish_members_of_an_ensemble() {
    for (one, two) in [
        ("Violin I", "Violin II"),
        ("Violin Ⅰ", "Violin Ⅱ"),
        ("Violin I", "Violin Ⅱ"),
        ("Violin I", "Violin I &amp; II"),
        ("Flute 1, 2", "Flute 2"),
        ("Flute 1", "Flute 2"),
        ("Soprano 1", "Soprano II"),
    ] {
        let parts = imported(&[
            (one, "strings.violin", "", vec![MAIN; 3]),
            (two, "strings.violin", SMALL, vec![ALT, EMPTY, EMPTY]),
        ]);
        assert_eq!(parts.score.document().music.parts.len(), 2);
    }
}
#[test]
fn every_converted_staff_names_its_host_and_passage() {
    let song = imported(&[
        ("Violin", "strings.violin", "", vec![MAIN; 3]),
        ("Ossia", "strings.violin", SMALL, vec![ALT, EMPTY, EMPTY]),
    ]);
    assert_eq!(song.score.document().music.parts.len(), 1);
    assert!(song
        .source_notices
        .iter()
        .any(|d| d.code == "MUSESCORE_OSSIA_READ"
            && d.message.contains("staff 2")
            && d.message.contains("staff 1")
            && d.message.contains("measure 1")));
}

#[test]
fn a_small_staff_can_hide_when_empty_without_using_cutaway() {
    let staff = "<StaffType><small>1</small></StaffType>";
    let flags = format!("{staff}<hideWhenEmpty>on</hideWhenEmpty>");
    let score = song(&[
        (
            "Voice",
            "voice.soprano",
            &flags,
            vec![EMPTY, ALT, EMPTY, EMPTY, ALT, EMPTY],
        ),
        ("Singer", "voice.tenor", "", vec![MAIN; 6]),
    ]);
    assert_eq!(
        score.document().music.parts[0]
            .ossia
            .as_ref()
            .unwrap()
            .len(),
        2
    );
    let score = song(&[
        (
            "Voice",
            "voice.soprano",
            staff,
            vec![EMPTY, ALT, EMPTY, EMPTY, ALT, EMPTY],
        ),
        ("Singer", "voice.tenor", "", vec![MAIN; 6]),
    ]);
    assert_eq!(score.document().music.parts.len(), 2);
}
