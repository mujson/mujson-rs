//! Small scores for the printed properties of a drum set.
use mujson_import::{import_bytes, Imported};

const BLOCK: &str = r#"<Drum pitch="38"><name>Wood block</name><line>3</line>
    <head>normal</head><stem>2</stem><voice>1</voice></Drum>"#;
const HIT: &str =
    "<Chord><durationType>quarter</durationType><Note><pitch>38</pitch></Note></Chord>";

fn file(lines: u32, table: &str, body: &str) -> String {
    format!(
        r#"<museScore version="4.60"><Score><Part>
      <Staff><StaffType group="percussion"><lines>{lines}</lines></StaffType></Staff>
      <Instrument><useDrumset>1</useDrumset>{table}</Instrument></Part>
      <Staff id="1"><Measure><voice>{body}</voice></Measure></Staff></Score></museScore>"#
    )
}

fn kit(lines: u32, table: &str, body: &str) -> Imported {
    import_bytes(file(lines, table, body).as_bytes()).unwrap()
}

fn print(score: &Imported) -> String {
    let bytes = mujson_core::write(&score.score);
    let read = mujson_core::read(&bytes).unwrap();
    assert_eq!(bytes, mujson_core::write(&read.score));
    String::from_utf8(bytes).unwrap()
}

#[test]
fn the_drum_line_counts_from_the_top_of_the_actual_staff() {
    for (lines, pos) in [(1, -3), (3, 1), (5, 5)] {
        let out = kit(lines, BLOCK, HIT);
        let part = &out.score.document().music.parts[0];
        assert_eq!(part.staves[0].lines.unwrap_or(5), lines);
        let drums = part.instruments.as_ref().unwrap();
        assert_eq!(drums[0].position, pos);
        assert!(print(&out).contains(r#""name": "percussion""#));
    }
}

#[test]
fn two_keys_at_the_same_position_keep_two_instruments_and_appear_together() {
    let table = format!(
        "{BLOCK}{}{}",
        BLOCK.replace("38", "40"),
        BLOCK.replace("38", "42")
    );
    let hit = HIT.replace("</Chord>", "<Note><pitch>40</pitch></Note></Chord>");
    let out = kit(5, &table, &hit);
    let drums = out.score.document().music.parts[0]
        .instruments
        .as_ref()
        .unwrap();
    assert_eq!(drums.len(), 2);
    assert_ne!(drums[0].id, drums[1].id);
    assert_eq!(drums[0].position, drums[1].position);
    let score = print(&out);
    assert!(score.contains("\"chord\":"));
    for drum in drums {
        assert!(score.contains(&format!(r#""note": "{}""#, drum.id)))
    }
}

#[test]
fn every_unknown_key_gets_one_notice_and_one_unnamed_instrument() {
    let voices = format!("{HIT}{HIT}{}</voice><voice>{HIT}", HIT.replace("38", "57"));
    for table in ["", r#"<Drum pitch="42"><line>2</line></Drum>"#] {
        let out = kit(1, table, &voices);
        let part = &out.score.document().music.parts[0];
        let drums = part.instruments.as_ref().unwrap();
        assert_eq!(drums.len(), 2);
        assert!(drums
            .iter()
            .all(|d| d.name.is_none() && d.notehead.is_none() && d.position == 0));
        assert_eq!(part.voices.len(), 2);
        let fallback = out
            .source_notices
            .iter()
            .filter(|n| n.message.contains("staff 1, drum key"))
            .collect::<Vec<_>>();
        assert_eq!(fallback.len(), 2);
        assert!(fallback.iter().all(|n| n.message.contains("measure 1")));
        assert_eq!(
            print(&out)
                .matches(&format!(r#""note": "{}""#, drums[0].id))
                .count(),
            3
        );
    }
}

#[test]
fn one_note_can_replace_the_shape_but_not_the_identity_of_its_drum() {
    let table = BLOCK.replace("normal", "cross");
    let changed = HIT.replace(
        "<pitch>",
        r#"<head>diamond</head><headType>half</headType><small>1</small>
        <Symbol><name>noteheadParenthesisLeft</name></Symbol>
        <Symbol><name>noteheadParenthesisRight</name></Symbol><pitch>"#,
    );
    let out = kit(5, &table, &format!("{HIT}{changed}"));
    let data = print(&out);
    for expected in [
        r#""notehead": "x""#,
        r#""shape": "diamond""#,
        r#""filled": false"#,
        r#""bracketed": "round""#,
        r#""size": "cue""#,
    ] {
        assert!(data.contains(expected), "{expected}: {data}");
    }
    assert_eq!(data.matches(r#""note": "wood_block""#).count(), 2);
    assert!(!data.contains("\"stem\":"));
}

#[test]
fn the_observed_voice_and_the_written_stem_win_over_kit_defaults() {
    let hand = HIT.replace("<Chord>", "<Chord><StemDirection>up</StemDirection>");
    let out = kit(5, BLOCK, &format!("{HIT}{hand}</voice><voice>{HIT}"));
    let t = print(&out);
    assert_eq!(t.matches(r#""note": "wood_block""#).count(), 3);
    assert_eq!(t.matches(r#""direction": "up""#).count(), 1);
    assert!(!t.contains(r#""direction": "down""#));
    assert!(t.contains(r#""P1-v2": ["#));
}

#[test]
fn instrument_changes_select_the_table_at_the_attack_in_every_voice() {
    let next = BLOCK.replace("Wood block", "Rim").replace(">3<", ">6<");
    let line =
        format!("{HIT}<InstrumentChange><Instrument>{next}</Instrument></InstrumentChange>{HIT}");
    for voices in [
        format!("{HIT}{HIT}</voice><voice>{line}"),
        format!("{line}</voice><voice>{HIT}{HIT}"),
    ] {
        let out = kit(5, BLOCK, &voices);
        let t = print(&out);
        assert_eq!(t.matches(r#""note": "wood_block""#).count(), 2);
        assert_eq!(t.matches(r#""note": "rim""#).count(), 2);
        assert!(t.contains(r#""position": 2"#));
    }
}

#[test]
fn a_pitch_staff_with_a_bass_clef_does_not_consult_an_unused_playback_table() {
    let score = file(5, BLOCK, &HIT.replace("</Note>", "<tpc>16</tpc></Note>"))
        .replace("group=\"percussion\"", "group=\"pitched\"")
        .replace("</StaffType>", "</StaffType><defaultClef>F</defaultClef>");
    let value = print(&import_bytes(score.as_bytes()).unwrap());
    assert!(value.contains(r#""note": "D2""#));
    assert!(!value.contains("\"instruments\":"));
}

#[test]
fn drum_notes_need_no_pitch_spelling_or_transposed_key_signature() {
    let v=file(3,BLOCK,&format!("<KeySig><concertKey>3</concertKey></KeySig>{HIT}"))
        .replace("<Instrument>","<Instrument><transposeChromatic>-2</transposeChromatic><transposeDiatonic>-1</transposeDiatonic>");
    let out = import_bytes(v.as_bytes()).unwrap();
    let t = print(&out);
    assert!(t.contains(r#""note": "wood_block""#));
    assert!(!t.contains("\"key\":"));
    assert!(out
        .source_notices
        .iter()
        .any(|d| d.message.contains("key signature")));
}

#[test]
fn sticking_roll_graces_and_accents_keep_their_own_places() {
    let grace = HIT.replace(
        "<durationType>quarter",
        "<acciaccatura/><durationType>eighth",
    );
    let roll = HIT.replace(
        "<Chord>",
        "<Chord><TremoloSingleChord><subtype>r16</subtype></TremoloSingleChord>",
    );
    let word = |name| format!("<Sticking><text>{name}</text></Sticking>");
    let accent = HIT.replace(
        "<Note>",
        "<Articulation><subtype>articAccentAbove</subtype></Articulation><Note>",
    );
    let t = print(&kit(
        5,
        BLOCK,
        &format!("{}{grace}{roll}{}{accent}", word("R"), word("L")),
    ));
    for label in [
        r#""text": "R""#,
        r#""at": "1""#,
        r#""text": "L""#,
        r#""placement": "below""#,
        "graces",
        "accent",
        r#""slashes": 2"#,
    ] {
        assert!(t.contains(label), "{label}: {t}");
    }
}

#[test]
fn a_tie_joins_two_strokes_of_the_same_instrument() {
    let start=HIT.replace("<pitch>",r#"<Spanner type="Tie"><Tie/><next><location><fractions>1/4</fractions></location></next></Spanner><pitch>"#);
    let stop=HIT.replace("<pitch>",r#"<Spanner type="Tie"><prev><location><fractions>-1/4</fractions></location></prev></Spanner><pitch>"#);
    let t = print(&kit(5, BLOCK, &format!("{start}{stop}")));
    assert!(t.contains(r#""tie": [{"from": "ms-note", "to": "ms-note-2"}]"#));
}

#[test]
fn out_of_range_positions_and_missing_keys_on_the_note_report_the_place() {
    for f in [
        file(1, &BLOCK.replace(">3<", ">33<"), HIT),
        file(3, BLOCK, &HIT.replace("<pitch>38</pitch>", "")),
    ] {
        let e = import_bytes(f.as_bytes()).unwrap_err();
        assert!(e.diagnostics[0].location.is_some());
    }
}

#[test]
fn two_brackets_are_ink_even_when_playback_also_calls_the_stroke_a_ghost() {
    let extra = HIT.replace(
        "<pitch>",
        r#"<ghost>1</ghost>
        <Symbol><name>noteheadParenthesisLeft</name></Symbol>
        <Symbol><name>noteheadParenthesisRight</name></Symbol><pitch>"#,
    );
    let muted = HIT.replace("<pitch>", "<ghost>1</ghost><pitch>");
    let out = print(&kit(5, BLOCK, &format!("{extra}{muted}")));
    assert_eq!(out.matches(r#""bracketed": "round""#).count(), 1);
}

#[test]
fn grace_notes_may_use_a_different_drum_and_keep_their_own_key() {
    let table = format!(
        "{BLOCK}{}",
        BLOCK.replace("38", "42").replace("Wood block", "Bell")
    );
    let grace = HIT
        .replace("<Chord>", "<Chord><acciaccatura/>")
        .replace(">38<", ">42<")
        .replace("quarter", "eighth");
    let score = print(&kit(5, &table, &format!("{grace}{HIT}")));
    assert!(score.contains(r#""note": "bell", "type": "8", "slash": true"#));
    assert!(score.contains(r#""note": "wood_block", "type": "4", "graces": ["#));
}

#[test]
fn the_two_voices_do_not_share_a_drum_just_because_the_heads_look_the_same() {
    let table = format!(
        "{BLOCK}{}",
        BLOCK.replace("38", "42").replace("Wood block", "Key")
    );
    let out = kit(
        5,
        &table,
        &format!("{HIT}</voice><voice>{}", HIT.replace("38", "42")),
    );
    let doc = print(&out);
    assert!(doc.contains(r#""note": "wood_block""#));
    assert!(doc.contains(r#""note": "key""#));
    assert_eq!(out.score.document().music.parts[0].voices.len(), 2);
}

#[test]
fn the_actual_line_count_and_not_the_name_of_a_preset_sets_the_position() {
    let text = file(3, BLOCK, HIT).replace("<lines>", "<name>perc5Line</name><lines>");
    let out = import_bytes(text.as_bytes()).unwrap();
    let part = &out.score.document().music.parts[0];
    assert_eq!(part.staves[0].lines, Some(3));
    assert_eq!(part.instruments.as_ref().unwrap()[0].position, 1);
}

#[test]
fn an_accidental_on_a_drum_does_not_change_the_key_or_its_head() {
    let note = HIT.replace(
        "<pitch>",
        "<Accidental><subtype>accidentalFlat</subtype></Accidental><pitch>",
    );
    let out = kit(5, BLOCK, &note);
    assert!(print(&out).contains(r#""note": "wood_block""#));
    assert!(out
        .source_notices
        .iter()
        .any(|d| d.message.contains("accidental")));
}

#[test]
fn a_playback_copy_must_use_the_same_table_row_and_numeric_key() {
    let half = HIT.replace("quarter", "half");
    let hidden = half
        .replace("<Chord>", "<Chord><noStem>1</noStem>")
        .replace("<Note>", "<Note><visible>0</visible>");
    let rest = "<Rest><durationType>half</durationType></Rest>";
    let first = HIT.replace("quarter", "whole").replace(">38<", ">038<");
    let next = BLOCK.replace("Wood block", "Snare").replace(">3<", ">2<");
    let change = format!("<InstrumentChange><Instrument>{next}</Instrument></InstrumentChange>");
    let input = |change: &str| {
        file(
            5,
            BLOCK,
            &format!("{first}</voice><voice>{rest}{change}{hidden}"),
        )
    };
    let same = read_music(&input(""));
    assert!(same
        .source_notices
        .iter()
        .any(|d| d.code == "HIDDEN_NOTE_REMOVED"));
    let pair = input(&change);
    assert_eq!(
        import_bytes(pair.as_bytes()).unwrap_err().code(),
        "HIDDEN_NON_CUE_NOTE"
    );
    let mut options = mujson_import::ImportOptions::default();
    options.hidden_notes = mujson_import::HiddenNotes::Show;
    let both = mujson_import::import_bytes_with_options(pair.as_bytes(), options).unwrap();
    assert!(print(&both).contains("snare"));
}

#[test]
fn a_disabled_set_does_not_replace_the_pitched_clef() {
    let sound = HIT.replace("</Note>", "<tpc>16</tpc></Note>");
    let switch = |flag, kind| {
        format!("<InstrumentChange><Instrument><useDrumset>{flag}</useDrumset>{BLOCK}</Instrument></InstrumentChange><Clef><concertClefType>{kind}</concertClefType></Clef>")
    };
    let body = format!(
        "{sound}{}{}{}{sound}",
        switch(1, "PERC"),
        HIT,
        switch(0, "F")
    );
    let src = file(5, "", &body)
        .replace("group=\"percussion\"", "group=\"pitched\"")
        .replacen(
            "<useDrumset>1</useDrumset>",
            "<useDrumset>0</useDrumset>",
            1,
        );
    let t = print(&read_music(&src));
    assert_eq!(t.matches("\"note\": \"D2\"").count(), 2);
    assert_eq!(t.matches("\"note\": \"wood_block\"").count(), 1);
    assert!(t.contains("bass"));
}
fn read_music(src: &str) -> Imported {
    import_bytes(src.as_bytes()).unwrap()
}

#[test]
fn the_current_clef_can_turn_a_table_off_and_back_on() {
    let d = HIT.replace("</Note>", "<tpc>16</tpc></Note>");
    let at = |key| format!("<Clef><concertClefType>{key}</concertClefType></Clef>");
    let body = format!("{HIT}{}{d}{}{HIT}", at("F"), at("PERC"));
    let read = kit(5, BLOCK, &body);
    let out = print(&read);
    assert_eq!(out.matches(r#""note": "D2""#).count(), 1);
    assert_eq!(out.matches(r#""note": "wood_block""#).count(), 2);
}

#[test]
fn the_printed_kit_can_begin_at_a_later_clef_without_an_instrument_change() {
    let bass = HIT.replace("</Note>", "<tpc>16</tpc></Note>");
    let music = format!("{bass}<Clef><concertClefType>PERC</concertClefType></Clef>{HIT}");
    let score = file(5, BLOCK, &music)
        .replace("group=\"percussion\"", "group=\"pitched\"")
        .replace("</StaffType>", "</StaffType><defaultClef>F</defaultClef>");
    let output = print(&read_music(&score));
    assert!(output.contains("\"note\": \"D2\"") && output.contains("\"note\": \"wood_block\""));
}
