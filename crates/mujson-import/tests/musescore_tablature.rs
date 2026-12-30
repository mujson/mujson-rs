//! All pitches and string numbers below are chosen for the two open strings B3 and E4.
use mujson_core::schema::Item;
use mujson_import::{import_bytes, Imported};

const STAFF: &str = r#"<Staff id="1"/>"#;
const TAB: &str = r#"<Staff id="2"><StaffType group="tablature"><lines>2</lines></StaffType><defaultClef>TAB</defaultClef></Staff>"#;
const STRINGS: &str = "<StringData><string>59</string><string>64</string></StringData>";
const G: &str = "<pitch>67</pitch><tpc>15</tpc>";
const TAB_G: &str = "<pitch>67</pitch><tpc>15</tpc><string>1</string><fret>8</fret>";

fn bar(id: u8, note: &str) -> String {
    format!(
        r#"<Staff id="{id}"><Measure><voice><Chord><durationType>whole</durationType><Note>{note}</Note></Chord></voice></Measure></Staff>"#
    )
}
fn source(decls: &str, content: &str) -> String {
    format!(
        r#"<museScore version="4.60"><Score><Part>{decls}<Instrument>{STRINGS}</Instrument></Part>{content}</Score></museScore>"#
    )
}
fn read(s: &str) -> Imported {
    import_bytes(s.as_bytes()).unwrap()
}
fn single(note: &str) -> String {
    source(TAB, &bar(2, note))
}
fn pair(note: &str) -> String {
    source(
        &format!("{STAFF}{TAB}"),
        &format!("{}{}", bar(1, note), bar(2, TAB_G)),
    )
}
fn first(score: &Imported) -> (String, Option<u32>) {
    let Item::Note(n) = &score.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0[0]
        .1[0]
    else {
        panic!()
    };
    (n.note.clone(), n.string)
}

#[test]
fn string_order_survives_reentrant_tuning_and_transposition() {
    let file=single("<pitch>52</pitch><tpc>18</tpc><string>1</string><fret>0</fret>").replace(STRINGS,"<transposeChromatic>-12</transposeChromatic><StringData><string>64</string><string>59</string></StringData>");
    let score = read(&file);
    let tab = score.score.document().music.parts[0].staves[0]
        .tablature
        .as_ref()
        .unwrap();
    assert_eq!(tab.strings[0].0, "B2");
    assert_eq!(tab.strings[1].0, "E3");
    assert_eq!(first(&score).1, Some(2));
}
#[test]
fn same_sound_on_another_string_keeps_the_other_fret() {
    for (n, string) in [
        (TAB_G, 2),
        (
            "<pitch>67</pitch><tpc>15</tpc><string>0</string><fret>3</fret>",
            1,
        ),
    ] {
        assert_eq!(first(&read(&single(n))), ("G4".into(), Some(string)));
    }
}
#[test]
fn conflicting_frets_and_out_of_range_strings_have_a_place() {
    for n in [
        TAB_G.replace(">8<", ">7<"),
        TAB_G.replace(">1<", ">2<"),
        TAB_G.replace(">1<", ">-1<"),
    ] {
        let err = import_bytes(single(&n).as_bytes()).unwrap_err();
        assert_eq!(err.code(), "INVALID_STRING_NUMBER");
        assert!(err.to_string().contains("string"));
    }
}
#[test]
fn tuning_cannot_change_within_a_staff() {
    let f=single(TAB_G).replace("</Measure>","</Measure><Measure><voice><InstrumentChange><Instrument><StringData><string>57</string><string>64</string></StringData></Instrument></InstrumentChange></voice></Measure>");
    assert!(import_bytes(f.as_bytes())
        .unwrap_err()
        .to_string()
        .contains("tuning changes"));
}
#[test]
fn equal_rows_play_once_with_or_without_a_link() {
    for link in ["", "<linkedTo>1</linkedTo>"] {
        let f = pair(G).replace("<defaultClef>", &format!("{link}<defaultClef>"));
        let data = read(&f);
        let part = &data.score.document().music.parts[0];
        assert_eq!(part.voices.len(), 1);
        assert_eq!(
            part.staves[1].tablature.as_ref().unwrap().shows,
            part.staves[0].id
        );
        assert_eq!(first(&data).1, Some(2));
    }
}
#[test]
fn a_different_onset_or_duration_keeps_both_voices() {
    for upper in [
        bar(1, G).replace("whole", "half"),
        bar(1, G)
            .replace(
                "<Chord>",
                "<Rest><durationType>half</durationType></Rest><Chord>",
            )
            .replace("whole", "half"),
    ] {
        let input = source(
            &format!("{STAFF}{TAB}"),
            &format!("{upper}{}", bar(2, TAB_G)),
        );
        let data = read(&input);
        let part = &data.score.document().music.parts[0];
        assert_eq!(part.voices.len(), 2);
        assert_eq!(part.staves[1].tablature.as_ref().unwrap().shows, None);
    }
}
#[test]
fn only_an_inked_number_is_taken_from_an_ordinary_staff() {
    let position = format!("{G}<string>1</string><fret>8</fret>");
    assert_eq!(first(&read(&source(STAFF, &bar(1, &position)))).1, None);
    let printed =
        format!("{position}<Fingering><style>String Number</style><text>2</text></Fingering>");
    assert_eq!(first(&read(&source(STAFF, &bar(1, &printed)))).1, Some(2));
    let pair = read(&pair(&printed));
    assert_eq!(
        pair.score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .string
            .as_ref()
            .unwrap()[0]
            .print,
        Some(true)
    );
}
#[test]
fn only_relative_frets_set_the_capo() {
    for (fret, capo) in [(0, Some(2)), (2, None)] {
        let file = single(&format!(
            "<pitch>66</pitch><tpc>20</tpc><string>0</string><fret>{fret}</fret>"
        ))
        .replace(
            "<Chord>",
            "<Capo><fretPosition>2</fretPosition><text>Capo 2</text></Capo><Chord>",
        );
        let result = read(&file);
        assert_eq!(
            result.score.document().music.parts[0].staves[0]
                .tablature
                .as_ref()
                .unwrap()
                .capo,
            capo
        );
        assert!(result
            .source_notices
            .iter()
            .any(|d| d.message.contains("capo")));
    }
}
#[test]
fn each_print_loss_on_a_second_view_is_reported() {
    let input=pair(G).replace("<lines>","<useNumbers>0</useNumbers><upsideDown>1</upsideDown><onLines>0</onLines><durations>1</durations><lines>").replace(TAB_G,&format!("{TAB_G}<Fingering><text>4</text></Fingering>"));
    let score = read(&input);
    for term in [
        "letters",
        "reversed",
        "between the lines",
        "separate rhythm",
        "fingering",
    ] {
        assert_eq!(
            score
                .source_notices
                .iter()
                .filter(|d| d.message.contains(term))
                .count(),
            1,
            "{term}"
        );
    }
}

#[test]
fn the_two_strings_of_a_unison_are_not_duplicate_heads() {
    let source = single(TAB_G).replace(
        "</Note>",
        "</Note><Note><pitch>67</pitch><tpc>15</tpc><string>0</string><fret>3</fret></Note>",
    );
    let imported = read(&source);
    let Item::Chord(c) = &imported.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0[0]
        .1[0]
    else {
        panic!()
    };
    let mut strings: Vec<_> = c.chord.iter().filter_map(|n| n.string).collect();
    strings.sort();
    assert_eq!(strings, [1, 2]);
}

#[test]
fn a_link_never_overrides_a_different_pitch_or_cue_size() {
    for different in [
        G.replace("67", "64").replace("15", "18"),
        format!("{G}<small>1</small>"),
    ] {
        let doc =
            read(&pair(&different).replace("<defaultClef>", "<linkedTo>1</linkedTo><defaultClef>"));
        assert!(doc.score.document().music.parts[0].staves[1]
            .tablature
            .as_ref()
            .unwrap()
            .shows
            .is_none());
    }
}

#[test]
fn checks_a_grace_note_against_its_own_string() {
    let source=single(TAB_G).replace("<Chord>","<Chord><acciaccatura/><durationType>eighth</durationType><Note><pitch>67</pitch><tpc>15</tpc><string>1</string><fret>7</fret></Note></Chord><Chord>");
    assert_eq!(
        import_bytes(source.as_bytes()).unwrap_err().code(),
        "INVALID_STRING_NUMBER"
    );
}

#[test]
fn a_direction_only_on_the_second_view_has_a_notice() {
    let input = pair(G).replace(
        r#"<Staff id="2"><Measure><voice>"#,
        r#"<Staff id="2"><Measure><voice><StaffText><text>ma dolce</text></StaffText>"#,
    );
    let result = read(&input);
    assert_eq!(
        result
            .source_notices
            .iter()
            .filter(|n| n.message.contains("direction found only"))
            .count(),
        1
    );
}

#[test]
fn a_moved_fret_does_not_create_a_new_pitch() {
    let n = single(TAB_G).replace("8</fret>", "7</fret>");
    let err = import_bytes(n.as_bytes()).unwrap_err();
    assert!(err.to_string().contains("Measure 1, staff 1"));
    assert!(err.to_string().contains("fret 7 of string 2"));
}

#[test]
fn partial_or_duplicate_views_cannot_double_the_first_bar() {
    let next = |n: &str| {
        bar(2, n)
            .split_once("<Measure>")
            .unwrap()
            .1
            .split_once("</Staff>")
            .unwrap()
            .0
            .to_string()
    };
    let first = pair(G)
        .replace(
            "</Staff><Staff id=\"2\"><Measure>",
            &format!("<Measure>{}</Staff><Staff id=\"2\"><Measure>", next(G)),
        )
        .replace(
            "</Staff></Score>",
            &format!(
                "<Measure>{}</Staff></Score>",
                next(
                    &TAB_G
                        .replace(">67<", ">69<")
                        .replace(">15<", ">17<")
                        .replace(">8<", ">10<")
                )
            ),
        );
    let duplicate = source(
        &format!("{STAFF}{TAB}{}", TAB.replace("id=\"2", "id=\"3")),
        &format!("{}{}{}", bar(1, G), bar(2, TAB_G), bar(3, TAB_G)),
    );
    for f in [
        first.clone(),
        first.replace("<defaultClef>", "<linkedTo>1</linkedTo><defaultClef>"),
        duplicate,
    ] {
        let e = import_bytes(f.as_bytes()).unwrap_err();
        assert_eq!(e.code(), "UNSUPPORTED_MUSESCORE_TAB");
        assert!(e.diagnostics[0].location.is_some());
    }
}
fn hidden_on_tab() -> String {
    let other = bar(
        2,
        &TAB_G
            .replace(">67<", ">69<")
            .replace(">15<", ">17<")
            .replace(">8<", ">10<"),
    )
    .replace("<Chord>", "<Chord><noStem>1</noStem>")
    .replace("<Note>", "<Note><visible>0</visible>");
    let voice = other
        .split_once("<Measure>")
        .unwrap()
        .1
        .split_once("</Measure>")
        .unwrap()
        .0;
    pair(G).replacen(
        "</Measure></Staff></Score>",
        &format!("{voice}</Measure></Staff></Score>"),
        1,
    )
}
#[test]
fn hidden_attacks_are_reviewed_before_collapsing_a_view() {
    let input = hidden_on_tab();
    assert_eq!(
        import_bytes(input.as_bytes()).unwrap_err().code(),
        "HIDDEN_NON_CUE_NOTE"
    );
    let mut options = mujson_import::ImportOptions::default();
    options.hidden_notes = mujson_import::HiddenNotes::Show;
    let read = |s: &str| mujson_import::import_bytes_with_options(s.as_bytes(), options);
    assert_eq!(
        read(&input).unwrap_err().code(),
        "UNSUPPORTED_MUSESCORE_TAB"
    );
    assert_eq!(
        read(&input.replace(">10<", ">11<")).unwrap_err().code(),
        "INVALID_STRING_NUMBER"
    );
    let alone = single(TAB_G).replace("<Note>", "<Note><visible>0</visible>");
    assert_eq!(first(&read(&alone).unwrap()).1, Some(2));
    options.hidden_notes = mujson_import::HiddenNotes::Drop;
    let kept = mujson_import::import_bytes_with_options(input.as_bytes(), options).unwrap();
    assert!(kept
        .source_notices
        .iter()
        .any(|d| d.code == "HIDDEN_NOTE_REMOVED"));
}
#[test]
fn symbols_on_attacks_or_unmatched_rests_are_not_silently_removed() {
    for (tag,row) in [
      ("</Note>","<LaissezVib/>"),
      ("</Chord>","<TremoloSingleChord><subtype>r16</subtype></TremoloSingleChord>"),
      ("</Chord>","<Rest><durationType>half</durationType><Fermata><subtype>fermataAbove</subtype></Fermata></Rest>"),
    ]{
        let text=pair(G).replace("whole","half");
        let (a,b)=text.split_once(TAB_G).unwrap();
        let data=read(&format!("{a}{TAB_G}{}",b.replacen(tag,&if row.starts_with("<Rest"){format!("{tag}{row}")}else{format!("{row}{tag}")},1)));
        assert!(data.source_notices.iter().any(|x|x.code=="MUSESCORE_PRINT_LOSS" && x.message.contains("tablature")),"{row}");
    }
}
fn add_grace(input: &str, which: &str) -> String {
    input.replace("<Chord>",&format!("<Chord><{which}/><durationType>eighth</durationType><Note><pitch>69</pitch><tpc>17</tpc><string>1</string><fret>10</fret></Note></Chord><Chord>"))
}
#[test]
fn grace_order_side_value_and_slash_belong_to_the_attack() {
    let score = add_grace(&pair(G), "acciaccatura");
    for kind in ["grace8after", "appoggiatura", "grace16"] {
        let test = score.replacen("acciaccatura", kind, 1);
        assert_eq!(
            import_bytes(test.as_bytes()).unwrap_err().code(),
            "UNSUPPORTED_MUSESCORE_TAB"
        );
    }
    let ok = read(&score);
    assert_eq!(ok.score.document().music.parts[0].voices.len(), 1);
}
#[test]
fn a_double_chord_tremolo_is_not_two_plain_notes() {
    let two = |id, n: &str| {
        bar(id, n).replace("whole", "half").replace(
            "</voice>",
            &format!(
                "<Chord><durationType>half</durationType><Note>{}</Note></Chord></voice>",
                n.replace(">67<", ">69<")
                    .replace(">15<", ">17<")
                    .replace(">8<", ">10<")
            ),
        )
    };
    let tab = two(2, TAB_G)
        .replace(
            "half</durationType>",
            "whole</durationType><duration>1/2</duration>",
        )
        .replacen(
            "<Note>",
            "<TremoloTwoChord><subtype>c16</subtype></TremoloTwoChord><Note>",
            1,
        );
    let s = source(&format!("{STAFF}{TAB}"), &format!("{}{tab}", two(1, G)));
    assert_eq!(
        import_bytes(s.as_bytes()).unwrap_err().code(),
        "UNSUPPORTED_MUSESCORE_TAB"
    );
}
#[test]
fn printed_string_numbers_pair_unisons_before_deduplication() {
    let chord = |a: &str, b: &str| format!("{a}</Note><Note>{b}");
    let number =
        |k| format!("{G}<Fingering><style>String Number</style><text>{k}</text></Fingering>");
    let upper = chord(&number(1), &number(2));
    let lower = chord(TAB_G, &TAB_G.replace(">1<", ">0<").replace(">8<", ">3<"));
    let input = pair(&upper).replace(TAB_G, &lower);
    for s in [input, source(STAFF, &bar(1, &upper))] {
        let result = read(&s);
        let Item::Chord(c) = &result.score.document().music.measures[0]
            .voices
            .as_ref()
            .unwrap()
            .0[0]
            .1[0]
        else {
            panic!()
        };
        assert_eq!(
            c.chord.iter().map(|n| n.string).collect::<Vec<_>>(),
            [Some(1), Some(2)]
        );
    }
}
#[test]
fn a_line_count_disagrees_with_the_tuning_at_the_declaration() {
    for k in ["6", "0", "2147483647"] {
        let f = single(TAB_G)
            .replace("<lines>2", "<lines>\n")
            .replace("\n</lines>", &format!("{k}</lines>"));
        let data = read(&f);
        assert!(data
            .source_notices
            .iter()
            .any(|n| n.message.contains("line count") && n.location.is_some()));
    }
}
#[test]
fn the_direction_at_the_last_attack_is_indexed_by_measure() {
    let bar = |n| {
        format!("<Measure><voice><StaffText><text>p{n}</text></StaffText><Rest><durationType>measure</durationType></Rest></voice></Measure>")
    };
    let mut data = pair(G).replace(
        "</Measure></Staff>",
        &format!(
            "</Measure>{}</Staff>",
            (1..=128).map(bar).collect::<String>()
        ),
    );
    data = data.replace("p128</text>", "p127</text>");
    let i = data.rfind("p127</text>").unwrap();
    data.replace_range(i..i + 4, "last");
    let imported = read(&data);
    assert_eq!(
        imported
            .source_notices
            .iter()
            .filter(|n| n.message.contains("direction found only"))
            .count(),
        1
    );
}

#[test]
fn the_same_attack_in_different_parts_still_sounds_twice() {
    let score = source(STAFF, &format!("{}{}", bar(1, G), bar(2, TAB_G))).replace(
        "</Part>",
        &format!("</Part><Part>{TAB}<Instrument>{STRINGS}</Instrument></Part>"),
    );
    let data = read(&score);
    let music = &data.score.document().music;
    assert_eq!(music.parts.len(), 2);
    assert_eq!(
        music.parts[1].staves[0].tablature.as_ref().unwrap().shows,
        None
    );
}

#[test]
fn two_different_tab_rows_can_have_their_own_music() {
    let upper = TAB.replace("id=\"2", "id=\"1");
    let lower = TAB_G
        .replace(">67<", ">69<")
        .replace(">15<", ">17<")
        .replace(">8<", ">10<");
    let score = source(
        &format!("{upper}{TAB}"),
        &format!("{}{}", bar(1, TAB_G), bar(2, &lower)),
    );
    let data = read(&score);
    assert_eq!(data.score.document().music.parts[0].voices.len(), 2);
}

#[test]
fn frets_are_checked_on_printed_members_of_a_hidden_chord() {
    let s = single(TAB_G).replace("<Note>", "<Note><visible>0</visible>");
    let mut options = mujson_import::ImportOptions::default();
    options.hidden_notes = mujson_import::HiddenNotes::Show;
    let err = mujson_import::import_bytes_with_options(s.replace(">8<", ">7<").as_bytes(), options)
        .unwrap_err();
    assert_eq!(err.code(), "INVALID_STRING_NUMBER");
}
