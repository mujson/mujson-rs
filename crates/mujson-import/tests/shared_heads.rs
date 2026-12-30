use mujson_core::DerivationRule;
use mujson_import::import_bytes;

fn assert_both_printed(file: &str, count: usize) {
    let doc = import_bytes(file.as_bytes()).unwrap();
    let groups = doc.score.derive(DerivationRule::SharedNotehead);
    assert_eq!(
        groups
            .iter()
            .filter(|g| g.value.as_array().is_some_and(|group| group.len() == 2))
            .count(),
        count
    );
}

#[test]
fn the_two_stems_keep_their_voices_even_when_playback_is_off() {
    let score = |stem: &str| {
        format!(
            r#"<museScore version="4.60"><Score><Part><Staff/></Part><Staff id="1">
      <Measure><voice><Chord><durationType>quarter</durationType>
      <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice>
      <voice><Chord>{stem}<durationType>quarter</durationType>
      <Note><visible>0</visible><play>0</play><pitch>60</pitch><tpc>14</tpc></Note>
      </Chord></voice></Measure></Staff></Score></museScore>"#
        )
    };
    assert_both_printed(&score(""), 2);
    for hide in [
        "<noStem>1</noStem>",
        "<Stem><visible>0</visible></Stem>",
        "<visible>0</visible>",
    ] {
        assert_both_printed(&score(hide), 0);
    }
}

fn pair(stem: &str, attributes: &str, staff: &str) -> String {
    pair_with_partner(stem, attributes, staff, 1, "quarter")
}

fn pair_with_partner(
    stem: &str,
    attributes: &str,
    staff: &str,
    beats: usize,
    value: &str,
) -> String {
    format!(
        r#"<score-partwise version="4.0">
      <part-list><score-part id="P1"><part-name>Test</part-name></score-part></part-list>
      <part id="P1"><measure number="1"><attributes><divisions>1</divisions>
      <time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves></attributes>
      <note {attributes}><pitch><step>C</step><octave>4</octave></pitch>
      <duration>1</duration><voice>1</voice><type>quarter</type>{stem}<notehead>none</notehead>
      <staff>{staff}</staff></note><backup><duration>1</duration></backup>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>{beats}</duration>
      <voice>2</voice><type>{value}</type><stem>down</stem><staff>1</staff></note>
      </measure></part></score-partwise>"#
    )
}

#[test]
fn an_invisible_head_requires_a_stem_and_a_partner_on_its_display_staff() {
    let stem = "<stem>up</stem>";
    assert_both_printed(&pair(stem, "", "1"), 2);
    assert_both_printed(&pair(stem, "", "2"), 0);
    assert_both_printed(&pair(stem, r#"print-object="no""#, "1"), 0);
    for absent in [
        "",
        "<stem>none</stem>",
        r#"<stem print-object="no">up</stem>"#,
    ] {
        assert_both_printed(&pair(absent, "", "1"), 0);
    }
}

#[test]
fn the_same_voice_number_on_another_staff_can_print_the_head() {
    let source = r#"<museScore version="4.60"><Score><Part><Staff/><Staff/></Part>
        <Staff id="1"><Measure><voice><Chord><staffMove>1</staffMove>
        <durationType>half</durationType><Note><visible>0</visible><pitch>60</pitch>
        <tpc>14</tpc></Note></Chord></voice></Measure></Staff>
        <Staff id="2"><Measure><voice><Chord><durationType>half</durationType>
        <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure></Staff>
        </Score></museScore>"#;
    assert_both_printed(source, 2);
    // Without the move, playback can be accounted for, but there is no shared head.
    assert_both_printed(&source.replace("<staffMove>1</staffMove>", ""), 0);
}

#[test]
fn only_the_hidden_quarter_needs_an_open_head_beside_a_half() {
    let source = pair_with_partner("<stem>up</stem>", "", "1", 2, "half");
    let doc = import_bytes(source.as_bytes()).unwrap();
    let voices = &doc.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0;
    assert_eq!(voices.len(), 2);
    assert_both_printed(&source, 2);
    let looks = doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .notehead
        .as_ref()
        .unwrap();
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].filled, Some(false));
    assert!(looks[0].size.is_none() && looks[0].shape.is_none() && looks[0].smufl.is_none());
}

#[test]
fn the_shared_head_copies_size_shape_custom_glyph_and_printed_ink() {
    let source = pair("<stem>up</stem>", "", "1").replace(
        "<stem>down</stem>",
        r##"<stem>down</stem><notehead color="#008800" parentheses="yes" smufl="noteheadDiamondBlackOld">diamond</notehead>"##,
    ).replace("<type>quarter</type><stem>down", r#"<type size="cue">quarter</type><stem>down"#);
    assert_both_printed(&source, 2);
    let doc = import_bytes(source.as_bytes()).unwrap();
    let looks = doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .notehead
        .as_ref()
        .unwrap();
    assert_eq!(looks.len(), 2);
    for row in looks {
        assert_eq!(row.bracketed.as_deref(), Some("round"));
        assert_eq!(row.color.as_deref(), Some("#008800"));
    }
    let copied = looks.iter().find(|r| r.size.is_some()).unwrap();
    assert_eq!(copied.size, Some(mujson_core::schema::NotationSize::Cue));
    assert_eq!(
        copied.shape,
        Some(mujson_core::schema::NoteheadShape::Diamond)
    );
    assert_eq!(copied.smufl.as_deref(), Some("noteheadDiamondBlackOld"));
    assert!(copied.filled.is_none());
}

#[test]
fn an_explicit_fill_on_the_printed_note_wins_over_its_duration() {
    let source = pair_with_partner("<stem>up</stem>", "", "1", 2, "half").replace(
        "<stem>down</stem>",
        r#"<stem>down</stem><notehead filled="yes">normal</notehead>"#,
    );
    assert_both_printed(&source, 2);
    let doc = import_bytes(source.as_bytes()).unwrap();
    assert_eq!(
        doc.score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .notehead
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

fn two_voices(hidden: &str, printed: &str, signs: &str) -> String {
    format!(
        r#"<museScore version="4.60"><Score><Part><Staff/></Part><Staff id="1">
 <Measure><voice><Chord><durationType>{printed}</durationType>
 <Note><pitch>60</pitch><tpc>14</tpc>{signs}</Note></Chord></voice>
 <voice><Chord><durationType>{hidden}</durationType>
 <Note><visible>0</visible><pitch>60</pitch><tpc>14</tpc></Note>
 </Chord></voice></Measure></Staff></Score></museScore>"#
    )
}

#[test]
fn a_hidden_half_can_print_black_and_a_hidden_eighth_can_print_open() {
    for (small, ink, fill) in [("half", "quarter", true), ("eighth", "half", false)] {
        let source = two_voices(small, ink, "");
        assert_both_printed(&source, 2);
        let doc = import_bytes(source.as_bytes()).unwrap();
        let looks = doc
            .score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .notehead
            .as_ref()
            .unwrap();
        assert_eq!(looks.len(), 1);
        assert_eq!(looks[0].filled, Some(fill));
    }
}

#[test]
fn the_small_cross_is_shared_but_keeps_both_stems() {
    assert_both_printed(
        &two_voices("quarter", "quarter", "<head>cross</head><small>1</small>"),
        2,
    );
}

#[test]
fn changing_the_fill_does_not_merge_two_printed_heads() {
    let source = two_voices("eighth", "half", "").replace("<visible>0</visible>", "");
    assert_both_printed(&source, 0);
}

#[test]
fn matching_values_need_no_override_even_when_one_value_is_inferred() {
    let file = pair_with_partner("<stem>up</stem>", "", "1", 2, "half")
        .replace(
            "<duration>1</duration><voice>1</voice><type>quarter</type>",
            "<duration>2</duration><voice>1</voice>",
        )
        .replace("<backup><duration>1", "<backup><duration>2");
    assert_both_printed(&file, 2);
    let doc = import_bytes(file.as_bytes()).unwrap();
    assert!(doc
        .score
        .document()
        .appearance
        .as_ref()
        .is_none_or(|a| a.notehead.is_none()));
}

#[test]
fn the_printed_open_head_already_written_on_the_short_note_is_kept() {
    let source =
        two_voices("eighth", "half", "").replace("<pitch>", "<headType>half</headType><pitch>");
    assert_both_printed(&source, 2);
}

#[test]
fn the_printed_size_alone_can_require_an_override() {
    let file = pair("<stem>up</stem>", "", "1").replace(
        "<type>quarter</type><stem>up",
        r#"<type size="cue">quarter</type><stem>up"#,
    );
    assert_both_printed(&file, 2);
    let doc = import_bytes(file.as_bytes()).unwrap();
    let looks = doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .notehead
        .as_ref()
        .unwrap();
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].size, Some(mujson_core::schema::NotationSize::Full));
    assert!(looks[0].filled.is_none());
}
