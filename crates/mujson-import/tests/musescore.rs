use mujson_core::schema::Item;
use mujson_import::{import_bytes, import_bytes_with_options, HiddenNotes, ImportOptions};

fn source(content: &str) -> String {
    format!(
        r#"<museScore version="4.60"><Score><Part><Staff/></Part><Staff id="1">{content}</Staff></Score></museScore>"#
    )
}

fn read(voice: &str) -> mujson_import::Imported {
    let file = source(&format!("<Measure><voice>{voice}</voice></Measure>"));
    import_bytes(file.as_bytes()).unwrap()
}

#[test]
fn distinguishes_versions_by_the_score_root() {
    for version in ["1.24", "2.06", "3.02"] {
        let text = format!(r#"<museScore version="{version}"><Score/></museScore>"#);
        let e = import_bytes(text.as_bytes()).unwrap_err();
        assert_eq!(e.code(), "UNSUPPORTED_MUSESCORE_VERSION");
        assert!(matches!(
            e.diagnostics[0].origin,
            mujson_core::DiagnosticOrigin::MuseScore { member: None }
        ));
        assert!(e.diagnostics[0].message.contains("MuseScore 4"));
    }
}

#[test]
fn keeps_written_rests_dots_and_the_fraction_before_a_voice() {
    let imported=read("<location><fractions>1/8</fractions></location><Rest><durationType>quarter</durationType><dots>1</dots></Rest>");
    let items = &imported.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0[0]
        .1;
    assert!(matches!(&items[0],Item::Space(s) if s.space=="1/2"));
    assert!(matches!(&items[1],Item::Note(n) if n.note=="rest" && n.dots==Some(1)));
}

#[test]
fn follows_both_ends_of_a_tie_across_a_barline() {
    let xml = source(
        r#"
 <Measure><voice><Chord><durationType>whole</durationType><Note>
 <pitch>65</pitch><tpc>13</tpc>
 <Spanner type="Tie"><Tie><up>down</up><lineType>1</lineType></Tie><next><location><measures>1</measures></location></next></Spanner>
 </Note></Chord></voice></Measure>
 <Measure><voice><Chord><durationType>whole</durationType><Note>
 <pitch>65</pitch><tpc>13</tpc>
 <Spanner type="Tie"><prev><location><measures>-1</measures></location></prev></Spanner>
 </Note></Chord></voice></Measure>"#,
    );
    let doc = import_bytes(xml.as_bytes()).unwrap();
    let music = &doc.score.document().music;
    let rows = music.spans.as_ref().unwrap().tie.as_ref().unwrap();
    assert_eq!(rows.len(), 1);
    assert_ne!(rows[0].from, rows[0].to);
    let style = &doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .tie
        .as_ref()
        .unwrap()[0];
    assert_eq!(style.placement, Some(mujson_core::schema::Placement::Below));
    assert_eq!(style.line_type, Some(mujson_core::schema::LineType::Dotted));
    assert_eq!(style.to, rows[0].to);
}

#[test]
fn refuses_a_new_sign_at_its_source_position() {
    let xml = source("<Measure><voice>\n<UnknownSign/></voice></Measure>");
    let err = import_bytes(xml.as_bytes()).unwrap_err();
    assert_eq!(err.code(), "UNSUPPORTED_MUSESCORE_ELEMENT");
    assert_eq!(err.diagnostics[0].location, Some((2, 1)));
}

#[test]
fn a_hidden_sounding_head_requires_an_explicit_choice() {
    let xml=source("<Measure><voice><Chord><durationType>whole</durationType><Note><visible>0</visible><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>");
    let error = import_bytes(xml.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "HIDDEN_NON_CUE_NOTE");
    let mut options = ImportOptions::default();
    options.hidden_notes = HiddenNotes::Show;
    let imported = import_bytes_with_options(xml.as_bytes(), options).unwrap();
    assert!(imported
        .source_notices
        .iter()
        .any(|n| n.code == "HIDDEN_NOTE_SHOWN"));
    options.hidden_notes = HiddenNotes::Drop;
    let dropped = import_bytes_with_options(xml.as_bytes(), options).unwrap();
    assert!(dropped
        .source_notices
        .iter()
        .any(|n| n.code == "HIDDEN_NOTE_REMOVED"));
}

#[test]
fn ratios_survive_invisible_numbers() {
    let score=read("<Tuplet><visible>0</visible><actualNotes>3</actualNotes><normalNotes>2</normalNotes><baseNote>eighth</baseNote></Tuplet><Rest><durationType>quarter</durationType></Rest><Rest><durationType>eighth</durationType></Rest><endTuplet/><Rest><durationType>half</durationType><dots>1</dots></Rest>");
    let bar = &score.score.document().music.measures[0];
    assert!(
        matches!(&bar.voices.as_ref().unwrap().0[0].1[0],Item::Tuplet(t) if t.tuplet=="3:2" && t.items.len()==2)
    );
}

#[test]
fn play_and_layout_notices_are_grouped_and_repeat_signs_read() {
    let out=read("<Marker><text><sym>segno</sym></text><label>segno</label></Marker><Rest><eid/><durationType>measure</durationType><duration>4/4</duration><page-offset/><page-offset/><play>1</play><play>0</play></Rest>");
    let count = |code| out.source_notices.iter().filter(|x| x.code == code).count();
    assert_eq!(count("IGNORED_MUSESCORE_LAYOUT"), 1);
    assert_eq!(count("IGNORED_MUSESCORE_PLAYBACK"), 1);
    assert_eq!(
        out.score
            .document()
            .music
            .routes
            .as_ref()
            .unwrap()
            .target
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn honors_initial_length_and_counts_only_regular_bars() {
    let text = source(
        r#"<Measure len="1/8"><irregular>1</irregular><voice><TimeSig><sigN>3</sigN><sigD>4</sigD></TimeSig><Rest><durationType>measure</durationType><duration>1/8</duration></Rest></voice></Measure><Measure><voice><Rest><durationType>measure</durationType><duration>3/4</duration></Rest></voice></Measure>"#,
    );
    let score = import_bytes(text.as_bytes()).unwrap();
    let bars = &score.score.document().music.measures;
    assert_eq!(bars[0].length.as_deref(), Some("1/2"));
    assert_eq!(bars[0].numbered, Some(false));
    assert_eq!(bars[0].time.as_deref(), Some("3/4"));
    assert_eq!(bars[1].length, None);
}

#[test]
fn normalizes_title_without_losing_text_after_a_font_change() {
    let file = source(
        r#"<VBox><Text><style>title</style><text>Study <b>in</b> thirds</text></Text></VBox><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>"#,
    );
    let doc = import_bytes(file.as_bytes()).unwrap();
    let pages = doc.score.document().page_texts.as_deref().unwrap();
    assert_eq!(pages[0].text, "Study **in** thirds");
}

#[test]
fn reads_a_grace_group_without_moving_the_main_note() {
    let score=read("<Chord><acciaccatura/><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Chord><durationType>whole</durationType><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>");
    let rows = score.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap();
    assert!(
        matches!(&rows.0[0].1[0],Item::Note(n) if n.graces.as_ref().is_some_and(|g|g.len()==1))
    );
}

#[test]
fn a_second_voice_can_supply_the_printed_copy() {
    let xml=source("<Measure><voice><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><visible>0</visible></Note></Chord></voice><voice><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>");
    let doc = import_bytes(xml.as_bytes()).unwrap();
    assert!(doc
        .source_notices
        .iter()
        .any(|n| n.code == "HIDDEN_NOTE_REMOVED"));
}

#[test]
fn distinguishes_the_concert_spelling_from_the_written_spelling() {
    let xml = source(
        r#"<Measure><voice><Chord><durationType>whole</durationType>
 <Note><pitch>66</pitch><tpc>8</tpc><tpc2>20</tpc2></Note>
 </Chord></voice></Measure>"#,
    );
    for (file, expected) in [
        (&xml, "F#4"),
        (
            &xml.replace("<Score>", "<Score><concertPitch>1</concertPitch>"),
            "Gb4",
        ),
    ] {
        let data = import_bytes(file.as_bytes()).unwrap();
        let rows = data.score.document().music.measures[0]
            .voices
            .as_ref()
            .unwrap();
        assert!(matches!(&rows.0[0].1[0],Item::Note(n) if n.note==expected));
    }
}

#[test]
fn refuses_a_tab_staff_without_a_tuning() {
    let file = source("<Measure/>").replace(
        "<Part><Staff/>",
        r#"<Part><Staff><StaffType group="tablature"/></Staff>"#,
    );
    assert_eq!(
        import_bytes(file.as_bytes()).unwrap_err().code(),
        "UNSUPPORTED_MUSESCORE_STAFF"
    );
}

#[test]
fn reads_common_time_and_a_mid_measure_key_change() {
    let score=read("<TimeSig><subtype>1</subtype><sigN>4</sigN><sigD>4</sigD></TimeSig><Rest><durationType>half</durationType></Rest><KeySig><concertKey>-1</concertKey></KeySig><Rest><durationType>half</durationType></Rest>");
    let doc = score.score.document();
    let ctx = doc.music.measures[0].context.as_ref().unwrap();
    assert_eq!(ctx.key.as_ref().unwrap()[0].at.as_deref(), Some("2"));
    assert!(doc.appearance.as_ref().unwrap().time_form.is_some());
}

#[test]
fn keeps_a_two_note_tremolo_at_half_the_written_length() {
    let score=read("<Chord><durationType>whole</durationType><duration>1/2</duration><TremoloTwoChord><subtype>c16</subtype></TremoloTwoChord><Note><pitch>67</pitch><tpc>15</tpc></Note></Chord><Chord><durationType>whole</durationType><duration>1/2</duration><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>");
    let doc = score.score.document();
    let span = &doc.music.spans.as_ref().unwrap().tremolo.as_ref().unwrap()[0];
    assert!(span.to.is_some());
    assert_eq!(span.slashes, 2);
}

#[test]
fn an_interval_from_the_instrument_keeps_concert_pitches_and_keys() {
    let doc=source("<Measure><voice><KeySig><concertKey>-2</concertKey></KeySig><Chord><durationType>whole</durationType><Note><pitch>58</pitch><tpc>12</tpc><tpc2>14</tpc2></Note></Chord></voice></Measure>").replace("</Part>","<Instrument><transposeChromatic>-2</transposeChromatic><transposeDiatonic>-1</transposeDiatonic></Instrument></Part>");
    let score = mujson_import::import_musescore_bytes(doc.as_bytes()).unwrap();
    let bar = &score.score.document().music.measures[0];
    let context = bar.context.as_ref().unwrap();
    assert_eq!(context.transpose.as_ref().unwrap()[0].transpose, "-M2");
    assert_eq!(context.key.as_ref().unwrap()[0].key, ["Bb", "Eb"]);
    assert!(matches!(&bar.voices.as_ref().unwrap().0[0].1[0],Item::Note(n) if n.note=="Bb3"));
}

#[test]
fn an_end_clef_changes_the_next_bar_and_keeps_its_octave() {
    let xml=source("<Measure><voice><Rest><durationType>measure</durationType></Rest><Clef><concertClefType>G8vb</concertClefType><transposingClefType>G8vb</transposingClefType></Clef></voice></Measure><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>");
    let doc = import_bytes(xml.as_bytes()).unwrap();
    let row = &doc.score.document().music.measures[1]
        .context
        .as_ref()
        .unwrap()
        .clef
        .as_ref()
        .unwrap()[0];
    assert!(row.at.is_none());
    assert_eq!(row.octave, Some(-1));
}

#[test]
fn a_backward_move_can_place_a_sign_before_the_current_cursor() {
    let reader=read("<Rest><durationType>half</durationType></Rest><location><fractions>-1/4</fractions></location><KeySig><concertKey>1</concertKey></KeySig><location><fractions>1/4</fractions></location><Rest><durationType>half</durationType></Rest>");
    let bar = &reader.score.document().music.measures[0];
    assert_eq!(
        bar.context.as_ref().unwrap().key.as_ref().unwrap()[0]
            .at
            .as_deref(),
        Some("1")
    );
}

#[test]
fn the_musicxml_api_remains_format_specific() {
    let file = source(
        "<Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>",
    );
    assert!(mujson_import::import_musicxml_bytes(file.as_bytes()).is_err());
    assert!(mujson_import::import_musescore_bytes(file.as_bytes()).is_ok());
}

#[test]
fn a_tie_can_address_another_voice_by_its_position() {
    let xml = source(
        r#"<Measure><voice>
 <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc>
 <Spanner type="Tie"><Tie/><next><location><voices>1</voices><fractions>1/2</fractions></location></next></Spanner></Note></Chord>
 </voice><voice><location><fractions>1/2</fractions></location>
 <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc>
 <Spanner type="Tie"><prev><location><voices>-1</voices><fractions>-1/2</fractions></location></prev></Spanner></Note></Chord>
 </voice></Measure>"#,
    );
    let doc = import_bytes(xml.as_bytes()).unwrap();
    assert_eq!(
        doc.score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .tie
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn silent_hidden_heads_leave_time_and_count_excess_notices() {
    let chord = "<Chord><durationType>64th</durationType><Note><visible>0</visible><play>0</play><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let doc = read(&chord.repeat(64));
    let notices: Vec<_> = doc
        .source_notices
        .iter()
        .filter(|n| n.code == "HIDDEN_NOTE_REMOVED")
        .collect();
    assert_eq!(notices.len(), 33);
    assert!(notices.last().unwrap().message.contains("64 in all"));
}

#[test]
fn equal_heads_are_merged_with_a_notice() {
    let note = "<Note><pitch>60</pitch><tpc>14</tpc></Note>";
    let out = read(&format!(
        "<Chord><durationType>whole</durationType>{note}{note}</Chord>"
    ));
    assert!(out
        .source_notices
        .iter()
        .any(|finding| finding.code == "SOURCE_REPAIRED"));
}

#[test]
fn ignores_a_hidden_repeat_of_the_active_clef() {
    let out = read("<Clef><concertClefType>G</concertClefType><visible>0</visible></Clef><Rest><durationType>measure</durationType></Rest>");
    assert!(out
        .source_notices
        .iter()
        .any(|n| n.code == "IGNORED_HIDDEN_NOTATION"));
}

#[test]
fn section_pickup_resets_the_number_before_the_first_counted_bar() {
    let xml = source(
        r#"<Measure><voice><Rest><durationType>measure</durationType></Rest><LayoutBreak><subtype>section</subtype></LayoutBreak></voice></Measure>
    <Measure len="1/4"><irregular>1</irregular><voice><Rest><durationType>quarter</durationType></Rest></voice></Measure>
    <Measure><noOffset>3</noOffset><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>"#,
    );
    let doc = import_bytes(xml.as_bytes()).unwrap();
    let bars = &doc.score.document().music.measures;
    assert_eq!(bars[1].number_from, Some(0));
    assert_eq!(bars[2].number_from, Some(4));
}

#[test]
fn trailing_location_is_measured_from_the_last_real_tuplet_item() {
    let out = read("<Tuplet><actualNotes>3</actualNotes><normalNotes>2</normalNotes><baseNote>eighth</baseNote></Tuplet><Rest><durationType>quarter</durationType></Rest><endTuplet/><location><fractions>1/3</fractions></location><Rest><durationType>half</durationType></Rest>");
    let bar = &out.score.document().music.measures[0];
    let items = &bar.voices.as_ref().unwrap().0[0].1;
    assert!(matches!(&items[0],Item::Tuplet(t) if matches!(t.items.last(),Some(Item::Space(_)))));
    assert!(matches!(&items[1],Item::Space(s) if s.space=="1"));
}

#[test]
fn after_graces_are_in_printed_order_on_the_preceding_beat() {
    use mujson_core::schema::Grace;
    let score=read("<Chord><grace16after/><durationType>16th</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>
    <Chord><grace16after/><durationType>16th</durationType><Note><pitch>67</pitch><tpc>15</tpc></Note></Chord>
    <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>");
    let bar = &score.score.document().music.measures[0];
    let Item::Note(host) = &bar.voices.as_ref().unwrap().0[0].1[0] else {
        panic!("missing host")
    };
    let group = host.tail_graces.as_ref().unwrap();
    assert!(matches!(&group[0],Grace::Note(n) if n.note=="G4"));
    assert!(matches!(&group[1],Grace::Note(n) if n.note=="C5"));
}

#[test]
fn a_pitch_match_does_not_override_a_contradictory_return_address() {
    let file = source(
        r#"<Measure><voice>
      <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc>
        <Spanner type="Tie"><Tie/><next><location><fractions>1/2</fractions></location></next></Spanner>
      </Note></Chord>
      <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc>
        <Spanner type="Tie"><prev><location><fractions>-1/4</fractions></location></prev></Spanner>
      </Note></Chord>
    </voice></Measure>"#,
    );
    let error = import_bytes(file.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "UNSUPPORTED_MUSESCORE_CONTENT");
    assert!(matches!(
        error.diagnostics[0].origin,
        mujson_core::DiagnosticOrigin::MuseScore { member: None }
    ));
}

fn printed_case(source: &str) -> mujson_import::Imported {
    read(&format!("<Chord><durationType>whole</durationType>{source}<Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"))
}

fn imported_note(imported: &mujson_import::Imported) -> &mujson_core::schema::Note {
    let events = &imported.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0;
    let Item::Note(n) = &events[0].1[0] else {
        panic!("expected a note")
    };
    n
}

#[test]
fn octave_line_raises_sound_and_keeps_printed_range() {
    let row = printed_case("");
    assert_eq!(imported_note(&row).note, "C4");
    let row = read(
        r#"<Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location><fractions>1</fractions></location></next></Spanner><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"#,
    );
    assert_eq!(imported_note(&row).note, "C5");
    let lines = row
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .octave_line
        .as_ref()
        .unwrap();
    assert_eq!(lines[0].sign, "8va");
}

#[test]
fn explicit_slur_side_follows_the_start_across_the_bar() {
    let file = source(
        r#"<Measure><voice><Chord><durationType>whole</durationType><Spanner type="Slur"><Slur><up>down</up></Slur><next><location><measures>1</measures></location></next></Spanner><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>
    <Measure><voice><Rest><durationType>measure</durationType><Spanner type="Slur"><prev><location><measures>-1</measures></location></prev></Spanner></Rest></voice></Measure>"#,
    );
    let imported = import_bytes(file.as_bytes()).unwrap();
    let d = imported.score.document();
    let row = &d.music.spans.as_ref().unwrap().slur.as_ref().unwrap()[0];
    let style = &d.appearance.as_ref().unwrap().span.as_ref().unwrap()[0];
    assert_eq!(row.id.as_deref(), Some(style.of.as_str()));
    assert_eq!(style.placement, Some(mujson_core::schema::Placement::Below));
}

#[test]
fn arpeggio_arrows_can_cover_a_single_head() {
    let r = printed_case("<Arpeggio><subtype>1</subtype></Arpeggio>");
    let row = &r
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .arpeggio
        .as_ref()
        .unwrap()[0];
    assert_eq!(row.top, row.bottom);
    assert_eq!(row.direction.as_deref(), Some("up"));
}

#[test]
fn non_arpeggiate_must_have_a_second_head() {
    let file=source("<Measure><voice><Chord><durationType>whole</durationType><Arpeggio><subtype>3</subtype></Arpeggio><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>");
    assert_eq!(
        import_bytes(file.as_bytes()).unwrap_err().code(),
        "UNSUPPORTED_MUSESCORE_CONTENT"
    );
}

#[test]
fn a_single_chord_tremolo_preserves_the_value() {
    for (sign, n) in [("r8", 1), ("r16", 2), ("r32", 3)] {
        let d = printed_case(&format!(
            "<TremoloSingleChord><subtype>{sign}</subtype></TremoloSingleChord>"
        ));
        let row = &d
            .score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .tremolo
            .as_ref()
            .unwrap()[0];
        assert_eq!(row.slashes, n);
        assert!(row.to.is_none());
        assert_eq!(imported_note(&d).r#type.as_str(), "1");
    }
}

#[test]
fn explicit_accidental_and_finger_changes_follow_the_head() {
    let d=read("<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Accidental><role>1</role><bracket>1</bracket><subtype>accidentalNatural</subtype></Accidental><Fingering><text>2-3</text><placement>below</placement></Fingering></Note></Chord>");
    let note = imported_note(&d);
    assert_eq!(note.fingering.as_deref(), Some("2-3"));
    let ink = d.score.document().appearance.as_ref().unwrap();
    let a = &ink.accidental.as_ref().unwrap()[0];
    assert_eq!(a.courtesy, Some(true));
    assert_eq!(a.bracketed.as_deref(), Some("round"));
    assert_eq!(ink.fingering.as_ref().unwrap()[0].of, a.of);
}

#[test]
fn automatic_accidental_creates_no_appearance_claim() {
    let d=read("<Chord><durationType>whole</durationType><Note><pitch>61</pitch><tpc>21</tpc><Accidental><subtype>accidentalSharp</subtype></Accidental></Note></Chord>");
    assert!(d
        .score
        .document()
        .appearance
        .as_ref()
        .is_none_or(|a| a.accidental.is_none()));
}

#[test]
fn hidden_articulation_does_not_change_the_printed_mark() {
    let d=printed_case("<Articulation><subtype>articStaccatoBelow</subtype></Articulation><Articulation><visible>0</visible><subtype>articAccentAbove</subtype></Articulation>");
    let marks = imported_note(&d).marks.as_ref().unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].kind(), mujson_core::schema::MarkKind::Staccato);
}

#[test]
fn an_auxiliary_accidental_stays_with_its_ornament() {
    let d=printed_case("<Ornament><subtype>ornamentTurn</subtype><Accidental><subtype>accidentalFlat</subtype><placement>above</placement></Accidental></Ornament>");
    assert_eq!(
        imported_note(&d).marks.as_ref().unwrap()[0].kind(),
        mujson_core::schema::MarkKind::Turn
    );
}

#[test]
fn a_trill_extension_is_a_wavy_line_at_the_trill() {
    let r = read(
        r#"<Spanner type="Trill"><Trill><subtype>trill</subtype></Trill><next><location><fractions>1</fractions></location></next></Spanner><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"#,
    );
    assert_eq!(
        r.score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .line
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        imported_note(&r).marks.as_ref().unwrap()[0].kind(),
        mujson_core::schema::MarkKind::Trill
    );
}

#[test]
fn a_fermata_on_a_rest_and_a_breath_after_it_share_the_rest() {
    let d=read("<Fermata><subtype>fermataAbove</subtype></Fermata><Rest><durationType>measure</durationType></Rest><Breath><symbol>breathMarkComma</symbol></Breath>");
    assert_eq!(imported_note(&d).marks.as_ref().unwrap().len(), 2);
}

#[test]
fn let_ring_and_its_explicit_side_belong_to_one_head() {
    let doc=read("<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><LaissezVib><up>down</up></LaissezVib></Note></Chord>");
    let head = imported_note(&doc);
    assert_eq!(
        head.marks.as_ref().unwrap()[0].kind(),
        mujson_core::schema::MarkKind::LetRing
    );
    let style = &doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .mark
        .as_ref()
        .unwrap()[0];
    assert_eq!(style.placement, Some(mujson_core::schema::Placement::Below));
}

#[test]
fn a_chord_line_scoop_has_no_invented_end_pitch() {
    let doc = printed_case("<ChordLine><subtype>4</subtype></ChordLine>");
    assert_eq!(
        imported_note(&doc).marks.as_ref().unwrap()[0].kind(),
        mujson_core::schema::MarkKind::Scoop
    );
}

#[test]
fn glissando_slide_and_voice_leading_have_distinct_ends() {
    for (tag, subtype) in [("NoteLine", ""), ("Glissando", "0"), ("Glissando", "1")] {
        let r = read(&format!(
            r#"<Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc>
        <Spanner type="{tag}"><{tag}><subtype>{subtype}</subtype><glissandoShowText>0</glissandoShowText></{tag}><next><location><fractions>1/2</fractions></location></next></Spanner></Note></Chord>
        <Chord><durationType>half</durationType><Note><pitch>62</pitch><tpc>16</tpc><Spanner type="{tag}"><prev><location><fractions>-1/2</fractions></location></prev></Spanner></Note></Chord>"#
        ));
        let s = r.score.document().music.spans.as_ref().unwrap();
        assert_eq!(s.voice_leading.is_some(), tag == "NoteLine");
        assert_eq!(s.slide.is_some(), subtype == "0");
        assert_eq!(s.glissando.is_some(), subtype == "1");
    }
}

#[test]
fn a_hidden_octave_shift_changes_pitch_but_leaves_no_printed_line() {
    let r = read(
        r#"<Spanner type="Ottava"><Ottava><subtype>8vb</subtype><visible>0</visible></Ottava><next><location><fractions>1</fractions></location></next></Spanner><Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"#,
    );
    assert_eq!(imported_note(&r).note, "C3");
    assert!(r.score.document().music.spans.is_none());
}

#[test]
fn hidden_signs_are_omitted_even_when_their_line_start_is_present() {
    let d = read(
        r#"<Chord><durationType>half</durationType><Spanner type="Slur"><Slur><visible>0</visible></Slur><next><location><fractions>1/2</fractions></location></next></Spanner><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Rest><durationType>half</durationType><Spanner type="Slur"><prev><location><fractions>-1/2</fractions></location></prev></Spanner></Rest>"#,
    );
    assert!(d.score.document().music.spans.is_none());
    assert!(d
        .source_notices
        .iter()
        .any(|d| d.code == "IGNORED_HIDDEN_NOTATION"));
}

#[test]
fn an_incomplete_curve_does_not_choose_a_nearby_end() {
    let file = source(
        r#"<Measure><voice><Chord><durationType>whole</durationType><Spanner type="Slur"><Slur/></Spanner><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>"#,
    );
    let err = import_bytes(file.as_bytes()).unwrap_err();
    assert_eq!(err.code(), "UNSUPPORTED_MUSESCORE_CONTENT");
    assert!(err.diagnostics[0].location.is_some());
}

#[test]
fn a_caesura_is_attached_to_the_previous_item() {
    let d=read("<Rest><durationType>measure</durationType></Rest><Breath><symbol>caesura</symbol></Breath>");
    assert_eq!(
        imported_note(&d).marks.as_ref().unwrap()[0].kind(),
        mujson_core::schema::MarkKind::Caesura
    );
}

#[test]
fn an_exact_forward_address_is_enough_for_a_slur_to_a_rest() {
    let doc = read(
        r#"<Chord><durationType>half</durationType><Spanner type="Slur"><Slur/><next><location><fractions>1/2</fractions></location></next></Spanner><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Rest><durationType>half</durationType></Rest>"#,
    );
    let spans = doc.score.document().music.spans.as_ref().unwrap();
    let slur = &spans.slur.as_ref().unwrap()[0];
    assert_ne!(slur.from, slur.to);
}

#[test]
fn the_note_at_the_octave_line_end_keeps_its_register() {
    let doc = read(
        r#"<Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location><fractions>1/2</fractions></location></next></Spanner><Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"#,
    );
    let events = &doc.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0[0]
        .1;
    assert!(matches!(&events[0], Item::Note(n) if n.note == "C5"));
    assert!(matches!(&events[1], Item::Note(n) if n.note == "C4"));
}

#[test]
fn an_articulation_glyph_on_a_head_has_the_same_meaning_as_a_chord_sign() {
    let source = read("<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Symbol><name>articTenutoAbove</name></Symbol></Note></Chord>");
    let expected = printed_case("<Articulation><subtype>articTenutoAbove</subtype></Articulation>");
    assert_eq!(imported_note(&source).marks, imported_note(&expected).marks);
}

#[test]
fn the_final_barline_and_the_last_rest_can_each_have_a_fermata() {
    let doc = read("<Fermata><subtype>fermataAbove</subtype></Fermata><Rest><durationType>measure</durationType></Rest><Fermata><subtype>fermataAbove</subtype></Fermata>");
    let bar = &doc.score.document().music.measures[0];
    assert_eq!(imported_note(&doc).marks.as_ref().unwrap().len(), 1);
    let line = &bar.barlines.as_ref().unwrap()[0];
    assert_eq!(line.marks.as_ref().unwrap().len(), 1);
}

#[test]
fn a_pause_symbol_on_the_lowest_head_marks_the_chord_once() {
    let doc = read("<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Symbol><name>fermataBelow</name></Symbol></Note><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord>");
    let voices = doc.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap();
    let Item::Chord(chord) = &voices.0[0].1[0] else {
        panic!("expected chord")
    };
    assert_eq!(chord.marks.as_ref().unwrap().len(), 1);
    assert!(chord.chord.iter().all(|head| head.marks.is_none()));
}

#[test]
fn a_tie_can_continue_on_the_only_equal_pitch_in_an_octave_shifted_chord() {
    let doc = read(
        r#"
        <Chord><durationType>half</durationType><Note><pitch>72</pitch><tpc>14</tpc>
        <Spanner type="Tie"><Tie/><next><location><fractions>1/2</fractions><notes>1</notes></location></next></Spanner></Note></Chord>
        <Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location><fractions>1/2</fractions></location></next></Spanner>
        <Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note>
        <Note><pitch>72</pitch><tpc>14</tpc><Spanner type="Tie"><prev><location><fractions>-1/2</fractions><notes>-1</notes></location></prev></Spanner></Note></Chord>"#,
    );
    let music = &doc.score.document().music;
    let Item::Chord(chord) = &music.measures[0].voices.as_ref().unwrap().0[0].1[1] else {
        panic!("expected chord")
    };
    let tie = &music.spans.as_ref().unwrap().tie.as_ref().unwrap()[0];
    assert_eq!(chord.chord[0].id.as_ref(), Some(&tie.to));
    assert!(doc
        .source_notices
        .iter()
        .any(|d| d.code == "SOURCE_REPAIRED"));
}

#[test]
fn staccatissimo_and_spiccato_follow_the_printed_sign_on_either_side() {
    use mujson_core::schema::MarkKind;
    for side in ["Above", "Below"] {
        for (variant, expected) in [
            ("", MarkKind::Staccatissimo),
            ("Wedge", MarkKind::Staccatissimo),
            ("Stroke", MarkKind::Spiccato),
        ] {
            let doc = printed_case(&format!(
                "<Articulation><subtype>articStaccatissimo{variant}{side}</subtype></Articulation>"
            ));
            let mark = &imported_note(&doc).marks.as_ref().unwrap()[0];
            assert_eq!(mark.kind(), expected);
            let style = doc
                .score
                .document()
                .appearance
                .as_ref()
                .and_then(|look| look.mark.as_ref())
                .and_then(|rows| rows.first());
            let plain = format!("articStaccatissimo{side}");
            assert_eq!(
                style.and_then(|m| m.smufl.as_deref()),
                (variant.is_empty()).then_some(plain.as_str())
            );
        }
    }
}

#[test]
fn a_tick_after_a_rest_retains_its_breath_glyph() {
    let doc = read(concat!(
        "<Rest>",
        "<durationType>measure</durationType></Rest><Breath><symbol>breathMarkTick</symbol></Breath>"
    ));
    let row = &doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .mark
        .as_ref()
        .unwrap()[0];
    assert_eq!(row.smufl.as_deref(), Some("breathMarkTick"));
}

#[test]
fn a_single_compound_sign_can_print_two_articulations() {
    use mujson_core::schema::MarkKind;
    let doc =
        printed_case("<Articulation><subtype>articMarcatoTenutoAbove</subtype></Articulation>");
    let marks = imported_note(&doc).marks.as_ref().unwrap();
    assert_eq!(
        marks.iter().map(|m| m.kind()).collect::<Vec<_>>(),
        [MarkKind::Tenuto, MarkKind::StrongAccent]
    );
}

#[test]
fn very_short_and_very_long_are_separate_fermata_shapes() {
    use mujson_core::schema::{FermataShape, Mark, MarkDetail};
    for (name, shape) in [
        ("VeryShort", FermataShape::VeryShort),
        ("VeryLong", FermataShape::VeryLong),
    ] {
        let doc = read(&format!("<Fermata><subtype>fermata{name}Above</subtype></Fermata><Rest><durationType>measure</durationType></Rest>"));
        let Mark::Detail(detail) = &imported_note(&doc).marks.as_ref().unwrap()[0] else {
            panic!("missing shape")
        };
        assert!(matches!(detail.as_ref(), MarkDetail::Fermata(f) if f.shape == Some(shape)));
    }
}

#[test]
fn joins_syllables_and_preserves_a_printed_verse_number_and_extender() {
    let doc = read(concat!(
        "<Chord><durationType>half</durationType><Lyrics><syllabic>begin</syllabic>",
        "<text>2. flo</text></Lyrics><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>",
        "<Chord><durationType>half</durationType>",
        "<Lyrics><syllabic>end</syllabic><ticks_f>1/4</ticks_f><text>wer</text></Lyrics>",
        "<Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>"
    ));
    let word = &doc.score.document().lyrics.as_ref().unwrap().0[0].1[0].words[0].0;
    assert_eq!(word[0].text, "2. flo");
    assert_eq!(word[1].extender, Some(true));
}

#[test]
fn preserves_the_language_of_each_verse() {
    let doc = printed_case(
        r#"<Lyrics><no>1</no><text xml:lang="fr">oui</text></Lyrics><Lyrics><text xml:lang="de">ja</text></Lyrics>"#,
    );
    let lines = &doc.score.document().lyrics.as_ref().unwrap().0[0].1;
    assert_eq!(lines[0].language.as_deref(), Some("de"));
    assert_eq!(lines[1].language.as_deref(), Some("fr"));
}

#[test]
fn hidden_dynamics_and_lyrics_are_counted_separately() {
    let doc = read(concat!(
        "<Dynamic><visible>0</visible><subtype>pp</subtype></Dynamic><Chord>",
        "<durationType>whole</durationType><Lyrics><visible>0</visible>",
        "<text>a</text></Lyrics><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>"
    ));
    assert!(doc.score.document().lyrics.is_none());
    assert!(doc.score.document().music.measures[0].directions.is_none());
    assert!(doc.source_notices.len() >= 2);
}

#[test]
fn keeps_words_around_a_voice_dynamic() {
    let doc = read(concat!(
        "<Dynamic><subtype>p</subtype><voiceAssignment>currentVoiceOnly</voiceAssignment>",
        "<text>sempre &lt;sym&gt;dynamicPiano&lt;/sym&gt;</text></Dynamic><Rest>",
        "<durationType>measure</durationType></Rest>"
    ));
    let mark = &doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .dynamic
        .as_ref()
        .unwrap()[0];
    assert_eq!(mark.value.as_deref(), Some("p"));
    assert!(mark.text.as_ref().unwrap().to_string().contains("sempre"));
    assert_eq!(
        mark.scope.as_ref(),
        doc.score.document().music.parts[0].voices[0].id.as_ref()
    );
}

fn line_case(kind: &str, body: &str) -> mujson_import::Imported {
    read(&format!(
        r#"<Spanner type="{kind}"><{kind}>{body}</{kind}><next><location><fractions>1/2</fractions></location></next></Spanner><Rest><durationType>measure</durationType></Rest>"#
    ))
}

#[test]
fn crescendo_wedges_and_lettered_lines_are_distinct() {
    let wedge = line_case("HairPin", "<subtype>0</subtype>");
    assert!(wedge
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .hairpin
        .is_some());
    let line = line_case(
        "HairPin",
        "<subtype>2</subtype><beginText>cresc.</beginText>",
    );
    assert!(line
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .line
        .is_some());
    let words = line_case(
        "HairPin",
        "<subtype>3</subtype><lineVisible>0</lineVisible>",
    );
    assert!(words.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .is_some());
}

#[test]
fn a_pedal_without_a_line_prints_the_release_sign() {
    let doc = line_case("Pedal", "<lineVisible>0</lineVisible>");
    assert_eq!(
        doc.score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .pedal
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        doc.score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .pedal
            .as_ref()
            .unwrap()[0]
            .style,
        Some(mujson_core::schema::PedalStyle::Sign)
    );
}

#[test]
fn an_explicit_hyphen_can_cross_to_a_different_voice() {
    let file = source(concat!(
        "<Measure><voice><Chord><durationType>whole</durationType>",
        "<Lyrics><syllabic>begin</syllabic><text>mor</text></Lyrics>",
        "<Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>",
        "<Measure><voice/><voice><Chord><durationType>whole</durationType>",
        "<Lyrics><syllabic>end</syllabic><text>ning</text></Lyrics>",
        "<Note><pitch>62</pitch><tpc>16</tpc></Note></Chord></voice></Measure>"
    ));
    let doc = import_bytes(file.as_bytes()).unwrap();
    let line = &doc.score.document().lyrics.as_ref().unwrap().0[0].1[0];
    assert_eq!(line.words[0].0.len(), 2);
}

#[test]
fn transparent_pedals_do_not_leave_a_release_sign() {
    let doc = line_case(
        "Pedal",
        r#"<color r="0" g="0" b="0" a="0"/><lineVisible>0</lineVisible>"#,
    );
    assert!(doc
        .score
        .document()
        .music
        .spans
        .as_ref()
        .is_none_or(|s| s.pedal.is_none()));
}

#[test]
fn coincident_syllables_keep_the_hyphen_of_either_copy() {
    let doc = read(concat!(
        "<Chord><durationType>half</durationType><Lyrics><text>Sun</text></Lyrics>",
        "<Lyrics><syllabic>begin</syllabic><text>Sun</text></Lyrics>",
        "<Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Chord>",
        "<durationType>half</durationType><Lyrics><syllabic>end</syllabic>",
        "<text>day</text></Lyrics><Note><pitch>62</pitch><tpc>16</tpc></Note></Chord>"
    ));
    let line = &doc.score.document().lyrics.as_ref().unwrap().0[0].1[0];
    assert_eq!(line.words.len(), 1);
    assert_eq!(line.words[0].0.len(), 2);
}

#[test]
fn overlapping_pedals_have_no_guessed_release() {
    let file = source(
        r#"<Measure><voice><Spanner type="Pedal"><Pedal/><next><location><fractions>3/4</fractions></location></next></Spanner><location><fractions>1/4</fractions></location><Spanner type="Pedal"><Pedal/><next><location><fractions>1/2</fractions></location></next></Spanner><Rest><durationType>half</durationType></Rest></voice></Measure>"#,
    );
    let error = import_bytes(file.as_bytes()).unwrap_err();
    assert!(error.diagnostics[0].message.contains("overlap"));
}

#[test]
fn a_sloping_pedal_hook_and_the_next_start_form_one_change() {
    let doc = read(
        r#"<Spanner type="Pedal"><Pedal><endHookType>2</endHookType></Pedal><next><location><fractions>1/2</fractions></location></next></Spanner><Rest><durationType>half</durationType></Rest><Spanner type="Pedal"><Pedal/><next><location><fractions>1/2</fractions></location></next></Spanner><Rest><durationType>half</durationType></Rest>"#,
    );
    let pedals = doc
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .pedal
        .as_ref()
        .unwrap();
    assert_eq!(pedals.len(), 1);
    assert_eq!(pedals[0].changes.as_ref().unwrap().len(), 1);
}

#[test]
fn adjacent_piano_glyphs_before_an_italic_word_are_one_dynamic() {
    let doc = read(concat!(
        "<Dynamic><subtype>other-dynamics</subtype><text><sym>dynamicPiano</sym>",
        "<sym>dynamicPiano</sym><i>dolce</i></text></Dynamic><Rest>",
        "<durationType>measure</durationType></Rest>"
    ));
    let dynamic = &doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .dynamic
        .as_ref()
        .unwrap()[0];
    assert_eq!(dynamic.value.as_deref(), Some("pp"));
    assert!(dynamic.text.as_ref().unwrap().to_string().contains("dolce"));
}

#[test]
fn dynamics_at_different_engraved_sites_keep_their_multiplicity() {
    let source = read(concat!(
        "<Dynamic><subtype>f</subtype><direction>up</direction></Dynamic>",
        "<Dynamic><subtype>f</subtype><direction>down</direction></Dynamic>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let signs = source.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert_eq!(signs.dynamic.as_ref().unwrap().len(), 2);
}

#[test]
fn music_font_initial_of_an_ordinary_word_has_no_playing_level() {
    let doc = read(concat!(
        "<Dynamic><subtype>other-dynamics</subtype><text>",
        "<sym>dynamicSforzando</sym><i>morz.</i></text></Dynamic>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let signs = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert!(signs.dynamic.is_none());
    let words = &signs.text.as_ref().unwrap()[0];
    assert_eq!(words.text, "smorz.");
    let styles = doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .direction
        .as_ref()
        .unwrap();
    let row = styles
        .iter()
        .find(|r| Some(&r.of) == words.id.as_ref())
        .unwrap();
    assert_eq!(row.font.as_ref().unwrap().style.as_deref(), Some("italic"));
}

#[test]
fn an_explicit_pair_of_pass_levels_stays_one_printed_instruction() {
    let doc = read(concat!(
        "<Dynamic><subtype>pp</subtype><text>first <sym>dynamicForte</sym>, second ",
        "<sym>dynamicPiano</sym><sym>dynamicPiano</sym></text></Dynamic>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let signs = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert!(signs.dynamic.is_none());
    let text = &signs.text.as_ref().unwrap()[0].text;
    assert!(text.contains("first") && text.contains("second"));
}

#[test]
fn a_wedge_can_print_a_dynamic_at_either_end() {
    let file=source(concat!(
        r#"<Measure><voice><Spanner type="HairPin"><HairPin><placement>below</placement>"#,
        "<beginText>&lt;sym&gt;dynamicMezzo&lt;/sym&gt;&lt;sym&gt;dynamicForte&lt;/sym&gt;</beginText>",
        "<endText><sym>dynamicPiano</sym><sym>dynamicPiano</sym></endText>",
        "</HairPin><next><location><measures>1</measures></location></next></Spanner>",
        "<Rest><durationType>measure</durationType></Rest></voice></Measure>",
        "<Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>"
    ));
    let doc = import_bytes(file.as_bytes()).unwrap();
    let section = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    let marks = section.dynamic.as_ref().unwrap();
    assert_eq!(marks[0].value.as_deref(), Some("mf"));
    assert_eq!(marks[1].value.as_deref(), Some("pp"));
    assert_eq!(marks[1].at.as_deref(), Some("end"));
    let look = doc.score.document().appearance.as_ref().unwrap();
    let mark = look
        .direction
        .as_ref()
        .unwrap()
        .iter()
        .find(|r| Some(&r.of) == marks[0].id.as_ref())
        .unwrap();
    assert_eq!(mark.placement, Some(mujson_core::schema::Placement::Below));
    assert!(section.text.is_none());
}

#[test]
fn a_parallel_singer_does_not_displace_the_next_printed_verse() {
    let file = source(concat!(
        "<Measure><voice><Chord><durationType>whole</durationType>",
        "<Lyrics><text>first</text></Lyrics><Lyrics><no>1</no><text>second</text></Lyrics>",
        "<Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice>",
        "<voice><Chord><durationType>whole</durationType>",
        "<Lyrics><text>parallel</text></Lyrics>",
        "<Note><pitch>62</pitch><tpc>16</tpc></Note></Chord></voice></Measure>"
    ));
    let doc = import_bytes(file.as_bytes()).unwrap();
    let lines = &doc.score.document().lyrics.as_ref().unwrap().0[0].1;
    let firsts: Vec<_> = lines
        .iter()
        .map(|line| line.words[0].0[0].text.as_str())
        .collect();
    assert_eq!(firsts, ["first", "second", "parallel"]);
}

#[test]
fn words_made_bold_by_the_author_do_not_set_a_level() {
    let source = read(concat!(
        "<Dynamic><subtype>other-dynamics</subtype><velocity>41</velocity>",
        "<text><b>dolce</b></text></Dynamic>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let signs = source.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert!(signs.dynamic.is_none());
    let words = &signs.text.as_ref().unwrap()[0];
    assert_eq!(words.text, "dolce");
    let styles = source
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .direction
        .as_ref()
        .unwrap();
    let row = styles
        .iter()
        .find(|r| Some(&r.of) == words.id.as_ref())
        .unwrap();
    assert_eq!(row.font.as_ref().unwrap().weight.as_deref(), Some("bold"));
}

#[test]
fn the_two_inputs_omit_a_pedal_with_zero_alpha() {
    let xml=br##"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Test</part-name></score-part></part-list><part id="P1">
        <measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
        <direction><direction-type><pedal color="#00000000" type="start" line="no" sign="yes"/></direction-type></direction>
        <note><rest/><duration>4</duration><type>whole</type></note>
        <direction><direction-type><pedal color="#00000000" type="stop" line="no" sign="yes"/></direction-type></direction>
        </measure></part></score-partwise>"##;
    let doc = import_bytes(xml).unwrap();
    assert!(doc
        .score
        .document()
        .music
        .spans
        .as_ref()
        .is_none_or(|s| s.pedal.is_none()));
}

#[test]
fn the_printed_metronome_wins_over_playback_and_keeps_parentheses() {
    let doc = read(concat!(
        "<Tempo><tempo>0.5</tempo><text>Allegro (<sym>metNoteQuarterUp</sym>",
        "<sym>metAugmentationDot</sym> = 96)</text></Tempo>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let marks = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .tempo
        .as_ref()
        .unwrap();
    assert_eq!(marks[0].beat.as_deref(), Some("4."));
    assert_eq!(marks[0].bpm.as_ref().unwrap().as_u64(), Some(96));
    assert_eq!(marks[0].text.as_deref(), Some("Allegro (${auto})"));
}

#[test]
fn an_equation_of_beats_does_not_need_a_playback_rate() {
    let doc = read(concat!(
        "<StaffText><text><sym>metNote8thUp</sym> = <sym>metNoteQuarterUp</sym></text></StaffText>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let marks = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .tempo
        .as_ref()
        .unwrap();
    assert_eq!(marks[0].beat.as_deref(), Some("8"));
    assert_eq!(marks[0].equals.as_deref(), Some("4"));
    assert!(marks[0].bpm.is_none());
}

#[test]
fn printed_words_do_not_infer_rates_or_a_second_dynamic() {
    let doc = read(concat!(
        "<Tempo><tempo>2</tempo><text>a tempo</text></Tempo>",
        "<Tempo><visible>0</visible><tempo>3</tempo><text>Quick</text></Tempo>",
        "<Expression><text>plus <sym>dynamicPiano</sym> encore</text></Expression>",
        "<Dynamic><subtype>pp</subtype></Dynamic><Rest><durationType>measure</durationType></Rest>"
    ));
    let signs = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert!(signs.tempo.is_none());
    let words = signs.text.as_ref().unwrap();
    assert_eq!(words.len(), 2);
    assert!(words.iter().any(|w| w.text == "a tempo"));
    assert!(words
        .iter()
        .any(|w| w.text == "plus ${dynamicPiano} encore"));
    assert_eq!(signs.dynamic.as_ref().unwrap().len(), 1);
    assert!(doc
        .source_notices
        .iter()
        .any(|n| n.message.contains("2 unprinted playback tempo")));
}

#[test]
fn harmony_and_figures_follow_the_cursor_and_the_printed_stack() {
    let doc = read(concat!(
        "<Rest><durationType>half</durationType></Rest>",
        "<Harmony><harmonyInfo><root>19</root><name>7</name></harmonyInfo></Harmony>",
        "<Harmony><harmonyInfo><name>3</name></harmonyInfo></Harmony>",
        "<FiguredBass><FiguredBassItem><digit>6</digit></FiguredBassItem>",
        "<FiguredBassItem><prefix>4</prefix><digit>3</digit></FiguredBassItem></FiguredBass>",
        "<Rest><durationType>half</durationType></Rest>"
    ));
    let signs = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    let chord = &signs.harmony.as_ref().unwrap()[0];
    assert_eq!(chord.value, "B7");
    assert_eq!(chord.at.as_deref(), Some("2"));
    assert!(signs.text.is_none());
    let figures = &signs.figured_bass.as_ref().unwrap()[0].figures;
    assert_eq!(figures[0].number.as_deref(), Some("6"));
    assert_eq!(figures[1].prefix.as_deref(), Some("♯"));
}

#[test]
fn a_text_line_can_have_two_labels_and_an_invisible_rule() {
    let doc = read(concat!(
 r#"<Spanner type="GradualTempoChange"><GradualTempoChange>"#,
 "<lineVisible>0</lineVisible><beginText>rit.</beginText><endText>Lent</endText>",
 "</GradualTempoChange><next><location><fractions>1/2</fractions></location></next></Spanner>",
 "<Rest><durationType>measure</durationType></Rest>"));
    let rows = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap();
    assert!(rows
        .iter()
        .any(|r| r.text == "Lent" && r.at.as_deref() == Some("2")));
    assert!(rows.iter().any(|r| r.text == "rit." && r.at.is_none()));
}

#[test]
fn rehearsal_and_technique_keep_the_ink_and_only_stated_placement() {
    let doc = read(concat!(
 "<RehearsalMark><text>A</text></RehearsalMark>",
 "<PlayTechAnnotation><placement>below</placement><text><i>trem.</i></text></PlayTechAnnotation>",
 "<Symbol><name>keyboardPedalPed</name></Symbol>",
 "<Rest><durationType>measure</durationType></Rest>"));
    let signs = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert_eq!(signs.rehearsal.as_ref().unwrap()[0].text, "A");
    let words = signs.text.as_ref().unwrap();
    let trem = words.iter().find(|w| w.text == "trem.").unwrap();
    let styles = doc
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .direction
        .as_ref()
        .unwrap();
    let style = styles
        .iter()
        .find(|r| Some(&r.of) == trem.id.as_ref())
        .unwrap();
    assert_eq!(
        style.font.as_ref().unwrap().style.as_deref(),
        Some("italic")
    );
    assert!(words.iter().any(|w| w.text == "${keyboardPedalPed}"));
    assert!(doc
        .source_notices
        .iter()
        .any(|n| n.message.contains("pedal duration")));
}

#[test]
fn an_intervening_verse_frame_has_no_measure_address() {
    let file = source(concat!(
        "<TBox><Text><text>Dedication</text></Text></TBox>",
        "<Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>",
        "<TBox><Text><text>Verse three</text></Text></TBox>"
    ));
    let doc = import_bytes(file.as_bytes()).unwrap();
    let score = doc.score.document();
    assert_eq!(score.page_texts.as_ref().unwrap()[0].text, "Dedication");
    assert!(score.music.measures[0].directions.is_none());
    assert!(doc
        .source_notices
        .iter()
        .any(|n| n.message.contains("Verse three")));
}

#[test]
fn a_line_with_no_closing_cut_keeps_only_its_opening_words() {
    let doc = read(concat!(
        r#"<Spanner type="TextLine"><TextLine>"#,
        "<beginText>poco</beginText><endText>sub.</endText>",
        "</TextLine></Spanner><Rest><durationType>measure</durationType></Rest>"
    ));
    let lines = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "poco");
    assert!(doc
        .source_notices
        .iter()
        .any(|entry| entry.code == "MUSESCORE_PRINT_LOSS"));
}

#[test]
fn tempo_staff_and_technique_labels_are_complete_at_a_shared_cut() {
    let doc = read(concat!(
 "<SystemText><text>Chorus</text></SystemText>",
 "<StaffText><text>u.c.</text></StaffText>",
 "<PlayTechAnnotation><playTechType>tremolo</playTechType><text>trem.</text></PlayTechAnnotation>",
 "<Tempo><type>tempoPrimo</type><text>Tempo I</text></Tempo>",
 "<StaffText><visible>0</visible><text>Do not print</text></StaffText>",
 "<Rest><durationType>measure</durationType></Rest>"));
    let signs = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    let words = signs.text.as_ref().unwrap();
    assert_eq!(words.len(), 4);
    for expected in ["Chorus", "u.c.", "trem.", "Tempo I"] {
        assert!(words.iter().any(|w| w.text == expected));
    }
    assert!(signs.tempo.is_none());
    assert!(doc
        .source_notices
        .iter()
        .any(|e| e.code == "MUSESCORE_WORDS_CANDIDATE"));
}

#[test]
fn a_chord_without_a_root_does_not_make_an_implied_tonic() {
    let file = source(concat!(
        "<Measure><voice><Harmony><harmonyInfo><name>3</name></harmonyInfo></Harmony>",
        "<Harmony><harmonyInfo><name>NC</name></harmonyInfo></Harmony>",
        "<Rest><durationType>measure</durationType></Rest></voice></Measure>"
    ));
    let mut options = ImportOptions::default();
    options.analysis_labels = mujson_import::AnalysisLabels::KeepAsText;
    let read = import_bytes_with_options(file.as_bytes(), options).unwrap();
    let marks = read.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert_eq!(marks.harmony.as_ref().unwrap()[0].value, "N.C.");
    assert_eq!(marks.text.as_ref().unwrap()[0].text, "3");
}

#[test]
fn a_tempo_interval_is_not_reduced_to_its_lowest_rate() {
    let doc = read(concat!(
        "<Tempo><tempo>2.1</tempo><text><sym>metNoteQuarterUp</sym> = 84 – 108</text></Tempo>",
        "<Rest><durationType>measure</durationType></Rest>"
    ));
    let marks = doc.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap();
    assert!(marks.tempo.is_none());
    assert!(marks.text.as_ref().unwrap()[0].text.contains("84 – 108"));
}

fn styled_score(style: &str, voice: &str) -> mujson_import::Imported {
    let padding = if voice.contains("<Chord>") {
        ""
    } else {
        "<Rest><durationType>measure</durationType></Rest>"
    };
    let xml = source(&format!(
        "<Measure><voice>{voice}{padding}</voice></Measure>"
    ))
    .replace("<Score>", &format!("<Score><Style>{style}</Style>"));
    import_bytes(xml.as_bytes()).unwrap()
}

#[test]
fn words_inherit_the_printed_size_weight_and_slant_of_their_kind() {
    let result=styled_score("<tempoFontSize>12</tempoFontSize><tempoFontStyle>1</tempoFontStyle><expressionFontStyle>2</expressionFontStyle>",
        "<Tempo><text>Allegro molto</text></Tempo><Expression><text>lunga</text></Expression>");
    let doc = result.score.document();
    let marks = doc.appearance.as_ref().unwrap().direction.as_ref().unwrap();
    let signs = doc.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap();
    for (token, style, weight, size) in [
        ("Allegro molto", None, Some("bold"), Some("large")),
        ("lunga", Some("italic"), None, None),
    ] {
        let item = signs.iter().find(|r| r.text == token).unwrap();
        let row = marks
            .iter()
            .find(|r| Some(&r.of) == item.id.as_ref())
            .unwrap();
        let font = row.font.as_ref().unwrap();
        assert_eq!(
            (
                font.style.as_deref(),
                font.weight.as_deref(),
                font.size.as_deref()
            ),
            (style, weight, size)
        );
        assert_eq!(
            row.placement,
            (token == "lunga").then_some(mujson_core::schema::Placement::Below)
        );
    }
}

#[test]
fn sheet_name_object_and_runs_override_in_that_order() {
    let imported = styled_score(
        r#"<user5Name>Editorial</user5Name><user5FontStyle>3</user5FontStyle>
        <user5FontSize>18</user5FontSize><user5Align>right,baseline</user5Align>
        <user5Color r="15" g="42" b="130" a="255"/><user5FrameType>1</user5FrameType>"#,
        r#"<StaffText><style>Editorial</style><placement>below</placement><bold>0</bold>
        <size>14</size><text><font size="12"/>con <b>fuoco</b></text></StaffText>"#,
    );
    let doc = imported.score.document();
    let mark = &doc.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap()[0];
    assert_eq!(mark.text, "con **fuoco**");
    let row = &doc.appearance.as_ref().unwrap().direction.as_ref().unwrap()[0];
    let font = row.font.as_ref().unwrap();
    assert_eq!(font.style.as_deref(), Some("italic"));
    assert_eq!(font.size.as_deref(), Some("large"));
    assert_eq!(font.weight, None);
    assert_eq!(row.color.as_deref(), Some("#0F2A82"));
    assert_eq!(row.alignment.as_deref(), Some("right"));
    assert_eq!(row.enclosure.as_deref(), Some("rectangle"));
}

#[test]
fn normal_overrides_cancel_the_inherited_style_and_do_not_create_empty_rows() {
    let result=styled_score("<tempoFontSize>12</tempoFontSize><tempoFontStyle>1</tempoFontStyle><tempoPlacement>0</tempoPlacement>",
        "<StaffText><style>tempo</style><size>10</size><bold>0</bold><text>Allegro</text></StaffText>");
    assert!(result
        .score
        .document()
        .appearance
        .as_ref()
        .is_none_or(|a| a.direction.is_none()));
}

#[test]
fn the_source_line_number_selects_the_lyric_font_before_verse_sorting() {
    let result=styled_score("<lyricsEvenFontStyle>2</lyricsEvenFontStyle><lyricsOddFontStyle>1</lyricsOddFontStyle>",
        "<Chord><durationType>whole</durationType><Lyrics><no>1</no><text>two</text></Lyrics><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>");
    let doc = result.score.document();
    let row = &doc.appearance.as_ref().unwrap().lyric.as_ref().unwrap()[0];
    assert_eq!(row.line, 1);
    let font = row.font.as_ref().unwrap();
    assert_eq!(font.style.as_deref(), Some("italic"));
    assert_eq!(font.weight, None);
}

#[test]
fn a_box_and_an_inline_reset_survive_in_a_rehearsal_label() {
    let result=styled_score("<rehearsalMarkFontStyle>1</rehearsalMarkFontStyle><rehearsalMarkFrameType>1</rehearsalMarkFrameType>",
        "<RehearsalMark><text>A&lt;b/&gt;1</text></RehearsalMark>");
    let doc = result.score.document();
    let mark = &doc.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .rehearsal
        .as_ref()
        .unwrap()[0];
    assert_eq!(mark.text, "**A**1");
    assert_eq!(
        doc.appearance.as_ref().unwrap().direction.as_ref().unwrap()[0]
            .enclosure
            .as_deref(),
        Some("rectangle")
    );
}

#[test]
fn the_archive_style_is_read_before_an_inline_sheet_and_a_local_reset() {
    // Two short, stored ZIP entries. Text and style are separate documents.
    let score=source("<Measure><voice><Tempo><italic>0</italic><text>Allegro</text></Tempo><Rest><durationType>measure</durationType></Rest></voice></Measure>").replace("<Score>","<Score><Style><tempoFontSize>16</tempoFontSize></Style>");
    let css="<museScore version='4.60'><Style><tempoFontSize>10</tempoFontSize><tempoFontStyle>3</tempoFontStyle><tempoFrameType>1</tempoFrameType></Style></museScore>";
    let bytes = score_archive(&score, css);
    let imported = import_bytes(&bytes).unwrap();
    let row = &imported
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .direction
        .as_ref()
        .unwrap()[0];
    assert_eq!(row.enclosure.as_deref(), Some("rectangle"));
    let font = row.font.as_ref().unwrap();
    assert_eq!(font.style, None);
    assert_eq!(font.weight.as_deref(), Some("bold"));
    assert_eq!(font.size.as_deref(), Some("x_large"));
    let err = import_bytes(&score_archive(&score, "<Style>")).unwrap_err();
    assert!(
        matches!(&err.diagnostics[0].origin, mujson_core::DiagnosticOrigin::MuseScore{member:Some(name)}if name=="score_style.mss")
    );
}

fn score_archive(score: &str, css: &str) -> Vec<u8> {
    let mut body = Vec::new();
    let mut index = Vec::new();
    for (name, raw) in [("main.mscx", score), ("score_style.mss", css)] {
        let offset = body.len() as u32;
        let size = raw.len() as u32;
        let mut stamp = Vec::new();
        for field in [20u16, 0, 0, 0, 0] {
            stamp.extend(field.to_le_bytes());
        }
        for field in [crc32fast::hash(raw.as_bytes()), size, size] {
            stamp.extend(field.to_le_bytes());
        }
        stamp.extend((name.len() as u16).to_le_bytes());
        stamp.extend(0u16.to_le_bytes());
        body.extend(*b"PK\x03\x04");
        body.extend(&stamp);
        body.extend(name.as_bytes());
        body.extend(raw.as_bytes());
        index.extend(*b"PK\x01\x02");
        index.extend(20u16.to_le_bytes());
        index.extend(stamp);
        index.extend([0; 10]);
        index.extend(offset.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let start = body.len() as u32;
    let size = index.len() as u32;
    body.extend(index);
    body.extend(*b"PK\x05\x06");
    body.extend([0; 4]);
    body.extend([2, 0, 2, 0]);
    body.extend(size.to_le_bytes());
    body.extend(start.to_le_bytes());
    body.extend([0; 2]);
    body
}

#[test]
fn the_beginning_and_end_of_a_text_line_have_independent_fonts() {
    let source=styled_score("<textLineFontStyle>2</textLineFontStyle>",
       "<Spanner type='TextLine'><TextLine><beginText>poco</beginText><endText>subito</endText><endFontStyle>1</endFontStyle></TextLine><next><location><fractions>1/2</fractions></location></next></Spanner>");
    let style = source.score.document().appearance.as_ref().unwrap();
    let before = style.span.as_ref().unwrap()[0].font.as_ref().unwrap();
    assert_eq!(before.style.as_deref(), Some("italic"));
    let after = style.direction.as_ref().unwrap()[0].font.as_ref().unwrap();
    assert_eq!(after.style, None);
    assert_eq!(after.weight.as_deref(), Some("bold"));
}

#[test]
fn a_box_name_resolves_to_its_own_style_followed_by_inline_text() {
    let doc=source("<VBox><Text><style>poet</style><text>by &lt;i&gt;A&lt;/i&gt;</text></Text></VBox><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure>").replace("<Score>","<Score><Style><lyricistFontStyle>1</lyricistFontStyle><lyricistFontSize>15</lyricistFontSize></Style>");
    let score = import_bytes(doc.as_bytes()).unwrap();
    let page = score.score.document().page_texts.as_ref().unwrap();
    assert_eq!(page[0].text, "by *A*");
    let row = &score
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .page_text
        .as_ref()
        .unwrap()[0];
    let face = row.font.as_ref().unwrap();
    assert_eq!(face.weight.as_deref(), Some("bold"));
    assert_eq!(face.size.as_deref(), Some("x_large"));
}

#[test]
fn explicit_natural_without_a_user_role_is_still_printed() {
    let result=read("<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Accidental><subtype>accidentalNatural</subtype></Accidental></Note></Chord>");
    assert_eq!(
        result
            .score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .accidental
            .as_ref()
            .unwrap()[0]
            .courtesy,
        Some(true)
    );
}

#[test]
fn a_required_hidden_accidental_reappears_without_a_reminder() {
    let result=read("<Chord><durationType>whole</durationType><Note><pitch>61</pitch><tpc>21</tpc><Accidental><visible>0</visible><subtype>accidentalSharp</subtype></Accidental></Note></Chord>");
    assert!(result
        .source_notices
        .iter()
        .any(|r| r.code == "RESTORED_REQUIRED_ACCIDENTAL"));
    assert!(result
        .score
        .document()
        .appearance
        .as_ref()
        .is_none_or(|a| a.accidental.is_none()));
}

#[test]
fn hidden_redundant_accidental_is_reported() {
    let result=read("<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc><Accidental><visible>0</visible><subtype>accidentalNatural</subtype></Accidental></Note></Chord>");
    assert!(result
        .source_notices
        .iter()
        .any(|r| r.code == "IGNORED_HIDDEN_ACCIDENTAL"));
}

#[test]
fn explicitly_written_sides_survive_even_when_normal_for_words() {
    use mujson_core::schema::Placement;
    let result=styled_score("<staffTextPlacement>0</staffTextPlacement><user1Name>Foot</user1Name><user1Placement>1</user1Placement>",
         "<StaffText><style>Foot</style><text>one</text></StaffText><StaffText><style>Foot</style><placement>above</placement><text>two</text></StaffText><StaffText><direction>up</direction><text>three</text></StaffText>");
    let doc = result.score.document();
    let rows = doc.appearance.as_ref().unwrap().direction.as_ref().unwrap();
    let words = doc.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap();
    for (word, placement) in [
        ("one", Placement::Below),
        ("two", Placement::Above),
        ("three", Placement::Above),
    ] {
        let at = words.iter().find(|r| r.text == word).unwrap();
        let style = rows.iter().find(|r| Some(&r.of) == at.id.as_ref()).unwrap();
        assert_eq!(style.placement, Some(placement))
    }
}

#[test]
fn the_default_side_inherited_from_a_named_style_is_omitted() {
    let result=styled_score("<staffTextPlacement>1</staffTextPlacement><user1Name>Top</user1Name><user1Placement>0</user1Placement>",
     "<StaffText><style>Top</style><text>one</text></StaffText><StaffText><placement>below</placement><text>two</text></StaffText>");
    let doc = result.score.document();
    let rows = doc.appearance.as_ref().unwrap().direction.as_ref().unwrap();
    let first = doc.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap()[0]
        .id
        .as_ref()
        .unwrap();
    assert!(rows.iter().all(|r| r.of != *first || r.placement.is_none()));
    assert!(rows
        .iter()
        .any(|r| r.placement == Some(mujson_core::schema::Placement::Below)));
}

fn visits(bars: &str) -> Vec<usize> {
    let raw = source(bars);
    let score = import_bytes(raw.as_bytes()).unwrap().score;
    score
        .routes()
        .printed()
        .visits()
        .iter()
        .map(|r| r.measure + 1)
        .collect()
}

const EMPTY: &str = "<voice><Rest><durationType>measure</durationType></Rest></voice>";
#[test]
fn a_section_limits_the_implicit_repeat_start() {
    let doc=format!("<Measure>{EMPTY}<LayoutBreak><subtype>section</subtype></LayoutBreak></Measure><Measure>{EMPTY}<endRepeat>3</endRepeat></Measure>");
    assert_eq!(visits(&doc), [1, 2, 2, 2]);
}

#[test]
fn volta_ends_at_the_left_edge_of_the_next_bar() {
    let doc=format!("<Measure><startRepeat/>{EMPTY}</Measure><Measure><endRepeat>2</endRepeat><voice><Spanner type='Volta'><Volta><beginText>1.</beginText><endings>1</endings><endHookType>1</endHookType></Volta><next><location><measures>1</measures></location></next></Spanner><Rest><durationType>measure</durationType></Rest></voice></Measure><Measure><voice><Spanner type='Volta'><Volta><beginText>2.</beginText><endings>2</endings></Volta><next><location><fractions>1</fractions></location></next></Spanner><Rest><durationType>measure</durationType></Rest></voice></Measure>");
    assert_eq!(visits(&doc), [1, 2, 1, 3]);
}

#[test]
fn an_unprinted_ending_cannot_silently_change_the_passes() {
    let doc = source(&format!(
        "<Measure><startRepeat/>{EMPTY}</Measure>
         <Measure><endRepeat>2</endRepeat><voice>
           <Spanner type='Volta'><Volta><visible>0</visible><endings>1</endings></Volta>
           <next><location><measures>1</measures></location></next></Spanner>
           <Rest><durationType>measure</durationType></Rest></voice></Measure>
         <Measure>{EMPTY}</Measure>"
    ));
    let failure = import_bytes(doc.as_bytes()).unwrap_err();
    assert_eq!(failure.diagnostics[0].message, "No part prints this ending");
}

#[test]
fn the_printed_return_wins_over_the_playback_label() {
    let doc=format!("<Measure>{EMPTY}</Measure><Measure>{EMPTY}<Marker><label>fine</label><text>Fine</text></Marker></Measure><Measure>{EMPTY}<Jump><text>D.C. al Fine</text><jumpTo>segno</jumpTo><playUntil>fine</playUntil></Jump></Measure>");
    assert_eq!(visits(&doc), [1, 2, 3, 1, 2]);
}

#[test]
fn measure_repeat_needs_written_notes() {
    let doc=source(&format!("<Measure>{EMPTY}</Measure><Measure><voice><MeasureRepeat><durationType>measure</durationType></MeasureRepeat></voice></Measure>"));
    assert_eq!(
        import_bytes(doc.as_bytes()).unwrap_err().code(),
        "UNSUPPORTED_MUSESCORE_CONTENT"
    );
}

#[test]
fn the_passes_are_not_guessed_from_a_custom_label() {
    let raw=source("<Measure><endRepeat>3</endRepeat><voice><Spanner type='Volta'><Volta><beginText>1. and 2.</beginText><endings>1</endings></Volta><next><location><measures>1</measures></location></next></Spanner><Rest><durationType>measure</durationType></Rest></voice></Measure><Measure><voice><Spanner type='Volta'><Volta><beginText>3.</beginText><endings>3</endings></Volta><next><location><fractions>1</fractions></location></next></Spanner><Rest><durationType>measure</durationType></Rest></voice></Measure>");
    assert_eq!(
        import_bytes(raw.as_bytes()).unwrap_err().code(),
        "INVALID_ROUTE_ENDING"
    );
}
#[test]
fn a_named_target_and_a_return_can_belong_to_different_staves() {
    let raw=format!("<museScore version='4.60'><Score><Part><Staff id='1'/><Staff id='2'/></Part><Staff id='1'><Measure>{EMPTY}</Measure><Measure>{EMPTY}</Measure><Measure>{EMPTY}<Jump><text>D.S.</text><jumpTo>segno</jumpTo><playUntil>end</playUntil></Jump></Measure></Staff><Staff id='2'><Measure>{EMPTY}</Measure><Measure>{EMPTY}<Marker><label>segno</label><text><sym>segno</sym></text></Marker></Measure><Measure>{EMPTY}</Measure></Staff></Score></museScore>");
    let out = import_bytes(raw.as_bytes()).unwrap();
    let visits: Vec<_> = out
        .score
        .routes()
        .printed()
        .visits()
        .iter()
        .map(|r| r.measure + 1)
        .collect();
    assert_eq!(visits, [1, 2, 3, 2, 3]);
}
#[test]
fn hidden_return_is_not_a_printed_jump() {
    let out=read("<Jump><visible>0</visible><text>D.C.</text><jumpTo>start</jumpTo></Jump><Rest><durationType>measure</durationType></Rest>");
    assert!(out.score.document().music.routes.is_none());
    assert!(out
        .source_notices
        .iter()
        .any(|e| e.code == "IGNORED_HIDDEN_NOTATION"));
}

#[test]
fn vocal_family_places_a_staff_dynamic_above_without_lyrics() {
    let raw=source("<Measure><voice><Dynamic><subtype>p</subtype></Dynamic><Rest><durationType>measure</durationType></Rest></voice></Measure>").replace("<Part><Staff/>","<Part><Staff/><Instrument><instrumentId>voice.soprano</instrumentId></Instrument>");
    let result = import_bytes(raw.as_bytes()).unwrap();
    assert_eq!(
        result
            .score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .direction
            .as_ref()
            .unwrap()[0]
            .placement,
        Some(mujson_core::schema::Placement::Above)
    );
}

#[test]
fn distinguishes_small_events_and_individual_heads() {
    let source=read("<Chord><durationType>quarter</durationType><small>1</small><StemDirection>down</StemDirection><dots>1</dots><Note><pitch>60</pitch><tpc>14</tpc><headType>half</headType><dotPosition>up</dotPosition><parentheses>1</parentheses></Note></Chord><Rest><durationType>eighth</durationType><small>1</small></Rest>");
    let look = source.score.document().appearance.as_ref().unwrap();
    assert_eq!(look.event.as_ref().unwrap().len(), 2);
    assert_eq!(look.notehead.as_ref().unwrap()[0].filled, Some(false));
    assert_eq!(look.dot.as_ref().unwrap().len(), 1);
    assert_eq!(look.stem.as_ref().unwrap().len(), 1);
}

#[test]
fn the_whole_beam_decides_the_side_when_the_chord_disagrees() {
    let n="<Chord><durationType>eighth</durationType><StemDirection>down</StemDirection><Note><pitch>71</pitch><tpc>19</tpc></Note></Chord>";
    let source=read(&format!("<Beam><StemDirection>up</StemDirection></Beam>{n}{n}<Chord><durationType>eighth</durationType><BeamMode>no</BeamMode><Note><pitch>71</pitch><tpc>19</tpc></Note></Chord>"));
    let look = source.score.document().appearance.as_ref().unwrap();
    assert_eq!(look.beam.as_ref().unwrap()[0].depth, Some(0));
    let stems = look.stem.as_ref().unwrap();
    assert_eq!(stems.len(), 2);
    assert!(stems
        .iter()
        .all(|s| s.direction == Some(mujson_core::schema::StemDirection::Up)));
}

#[test]
fn the_tuplet_ratio_side_and_bracket_are_independent() {
    let source=read("<Tuplet><actualNotes>3</actualNotes><normalNotes>2</normalNotes><baseNote>eighth</baseNote><direction>down</direction><bracketType>1</bracketType><numberType>1</numberType></Tuplet><Rest><durationType>quarter</durationType></Rest><endTuplet/>");
    let row = &source
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .tuplet
        .as_ref()
        .unwrap()[0];
    assert_eq!(row.print_bracket, Some(true));
    assert_eq!(row.number.as_deref(), Some("ratio"));
    assert_eq!(row.placement, Some(mujson_core::schema::Placement::Below));
}

#[test]
fn the_meter_keeps_its_beat_groups_when_the_printed_text_is_free() {
    let source=read("<TimeSig><sigN>4</sigN><sigD>4</sigD><textN>12</textN><textD>8</textD><Groups><Node pos='16' action='273'/></Groups></TimeSig><Rest><durationType>measure</durationType></Rest><BarLine><subtype>double</subtype></BarLine>");
    let doc = source.score.document();
    let t = &doc.appearance.as_ref().unwrap().time_form.as_ref().unwrap()[0];
    assert_eq!(doc.music.measures[0].time.as_deref(), Some("4/4"));
    assert_eq!(t.grouping.as_deref(), Some("2+2/4"));
    assert!(t.form.is_none());
    assert!(source
        .source_notices
        .iter()
        .any(|d| d.code == "MUSESCORE_PRINT_LOSS"));
    assert_eq!(doc.music.measures[0].barlines.as_ref().unwrap().len(), 1);
}

#[test]
fn the_staff_keeps_its_size_and_the_meter_can_be_silent_on_the_page() {
    let input=source("<Measure><voice><TimeSig><visible>0</visible><sigN>3</sigN><sigD>4</sigD></TimeSig><Rest><durationType>half</durationType></Rest></voice></Measure>").replace("<Part><Staff/>","<Part><Staff><StaffType><small>1</small></StaffType></Staff>");
    let imported = import_bytes(input.as_bytes()).unwrap();
    let a = imported.score.document().appearance.as_ref().unwrap();
    assert_eq!(
        a.staff.as_ref().unwrap()[0].size,
        Some(mujson_core::schema::NotationSize::Cue)
    );
    assert!(matches!(
        a.time_form.as_ref().unwrap()[0].form,
        Some(mujson_core::schema::TimeForm::Name(
            mujson_core::schema::TimeFormName::None
        ))
    ));
}

#[test]
fn an_explicit_join_after_a_break_is_limited_by_both_flags() {
    let note = |mode: &str| short_chord("16th", &format!("<BeamMode>{mode}</BeamMode>"));
    let source = read(&[note("begin"), note("mid"), note("begin16"), note("end")].concat());
    let look = source.score.document().appearance.as_ref().unwrap();
    let depths = look
        .beam
        .as_ref()
        .unwrap()
        .iter()
        .map(|r| r.depth.unwrap())
        .collect::<Vec<_>>();
    assert_eq!(depths, [0, 2, 1, 2]);
}

#[test]
fn the_beam_of_a_tail_does_not_reach_the_next_attacks_graces() {
    let n = |kind: &str| {
        format!("<Chord>{kind}<durationType>16th</durationType><BeamMode>mid</BeamMode><Note><pitch>71</pitch><tpc>19</tpc></Note></Chord>")
    };
    let main="<Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let input = format!("{main}{}{}{main}", n("<grace16after/>"), n("<grace16/>"));
    let score = read(&input);
    assert!(score
        .score
        .document()
        .appearance
        .iter()
        .flat_map(|a| a.beam.iter().flatten())
        .all(|b| b.depth == Some(0)));
}

#[test]
fn an_unmarked_beam_is_not_frozen_by_the_export() {
    let n="<Chord><durationType>eighth</durationType><Note><pitch>71</pitch><tpc>19</tpc></Note></Chord>";
    let source = read(&format!("{n}{n}"));
    assert!(source
        .score
        .document()
        .appearance
        .iter()
        .all(|l| l.beam.is_none() && l.stem.is_none()));
}

#[test]
fn a_hidden_stem_and_an_explicit_fill_survive_on_the_carrier() {
    let source=read("<Chord><durationType>quarter</durationType><Stem><visible>0</visible></Stem><Note><pitch>71</pitch><tpc>19</tpc><headType>quarter</headType></Note><Note><pitch>60</pitch><tpc>14</tpc><parentheses>both</parentheses></Note></Chord>");
    let look = source.score.document().appearance.as_ref().unwrap();
    let stem = &look.stem.as_ref().unwrap()[0];
    assert_eq!(
        stem.direction,
        Some(mujson_core::schema::StemDirection::None)
    );
    assert!(look
        .notehead
        .as_ref()
        .unwrap()
        .iter()
        .any(|h| h.of == stem.of && h.bracketed.as_deref() == Some("round")));
    assert!(look
        .notehead
        .as_ref()
        .unwrap()
        .iter()
        .any(|h| h.of != stem.of && h.filled == Some(true)));
}

#[test]
fn brackets_across_parts_keep_the_written_join() {
    let xml = r#"<museScore version="4.60"><Score><Part><Staff id="1"><bracket type="0" span="2"/><barLineSpan>1</barLineSpan></Staff></Part><Part><Staff id="2"/></Part><Staff id="1"><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure></Staff><Staff id="2"><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure></Staff></Score></museScore>"#;
    let score = import_bytes(xml.as_bytes()).unwrap();
    let row = &score
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .part_group
        .as_ref()
        .unwrap()[0];
    assert_eq!(row.join_barlines, Some(true));
    assert_eq!(row.parts.len(), 2);
}

#[test]
fn an_explicit_join_can_reach_over_the_bar_but_not_over_a_silent_gap() {
    let n = |mode: &str| {
        format!("<Chord><durationType>eighth</durationType><BeamMode>{mode}</BeamMode><Note><pitch>71</pitch><tpc>19</tpc></Note></Chord>")
    };
    let src=source(&format!("<Measure len='1/8'><voice>{}</voice></Measure><Measure><voice>{}<Rest><durationType>eighth</durationType></Rest>{}</voice></Measure>",n("begin"),n("mid"),n("mid")));
    let out = import_bytes(src.as_bytes()).unwrap();
    let depths = out
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .beam
        .as_ref()
        .unwrap()
        .iter()
        .map(|b| b.depth.unwrap())
        .collect::<Vec<_>>();
    assert_eq!(depths, [0, 1, 0]);
}

fn written_joins(input: &str) -> Vec<u32> {
    let imported = read(input);
    imported
        .score
        .document()
        .appearance
        .iter()
        .flat_map(|a| a.beam.iter().flatten())
        .map(|b| b.depth.unwrap())
        .collect()
}

#[test]
fn a_hand_join_survives_even_when_the_automatic_group_matches() {
    let meter="<TimeSig><sigN>4</sigN><sigD>4</sigD><Groups><Node pos='8' action='273'/></Groups></TimeSig>";
    let q = short_chord("eighth", "");
    let joined = short_chord("eighth", "<BeamMode>mid</BeamMode>");
    assert!(written_joins(&format!("{meter}{q}{q}{q}{q}")).is_empty());
    assert_eq!(written_joins(&format!("{meter}{q}{joined}{q}{q}")), [1]);
}

#[test]
fn the_meter_writes_only_the_cuts_that_change_the_derived_depth() {
    let n="<Chord><durationType>16th</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let source=read(&format!("<TimeSig><sigN>6</sigN><sigD>8</sigD><Groups><Node pos='4' action='529'/><Node pos='8' action='32'/></Groups></TimeSig>{}",n.repeat(12)));
    let doc = source.score.document();
    let edges = doc.appearance.as_ref().unwrap().beam.as_ref().unwrap();
    let depths: Vec<_> = edges.iter().map(|edge| edge.depth.unwrap()).collect();
    assert_eq!(depths, [0, 1, 2]);
}

#[test]
fn an_explicit_join_cannot_reach_through_a_space() {
    let n="<Chord><durationType>eighth</durationType><BeamMode>mid</BeamMode><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let source = read(&format!(
        "{n}<location><fractions>1/8</fractions></location>{n}{n}"
    ));
    let edges = source
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .beam
        .as_ref()
        .unwrap();
    assert_eq!(edges[1].depth, Some(0));
    assert_eq!(edges[2].depth, Some(1));
}

#[test]
fn the_beam_survives_the_preview_of_the_following_measure() {
    let n="<Chord><durationType>eighth</durationType><BeamMode>mid</BeamMode><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let file=source(&format!("<Measure><voice>{}</voice></Measure><Measure><voice>{n}<Rest><durationType>eighth</durationType></Rest></voice></Measure>",n.repeat(8)));
    let result = import_bytes(file.as_bytes()).unwrap();
    let edges = result
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .beam
        .as_ref()
        .unwrap();
    assert_eq!(edges[8].depth, Some(1));
}

#[test]
fn the_dragged_beam_decides_each_stem_at_the_head() {
    use mujson_core::schema::StemDirection;
    let n="<Chord><durationType>eighth</durationType><Note><pitch>64</pitch><tpc>18</tpc></Note></Chord>";
    let result=read(&format!("<Beam><StemDirection>down</StemDirection><Fragment><y1>-2</y1><y2>7</y2></Fragment></Beam>{n}{n}"));
    let stems = result
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .stem
        .as_ref()
        .unwrap();
    assert_eq!(stems[0].direction, Some(StemDirection::Up));
    assert_eq!(stems[1].direction, Some(StemDirection::Down));
}

#[test]
fn a_double_barline_on_every_staff_belongs_to_the_measure() {
    let bar="<Measure><voice><Rest><durationType>measure</durationType></Rest><BarLine><subtype>double</subtype></BarLine></voice></Measure>";
    let file = format!(
        r#"<museScore version="4.60"><Score><Part><Staff/></Part><Part><Staff/></Part><Staff id="1">{bar}</Staff><Staff id="2">{bar}</Staff></Score></museScore>"#
    );
    let result = import_bytes(file.as_bytes()).unwrap();
    let lines = result.score.document().music.measures[0]
        .barlines
        .as_ref()
        .unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].scope, None);
}

#[test]
fn the_two_short_bars_restore_the_eighth_note_grid() {
    let n="<Chord><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let pulse = "<TimeSig><sigN>2</sigN><sigD>4</sigD><Groups><Node pos='8' action='272'/></Groups></TimeSig>";
    let short = "<Rest><durationType>16th</durationType></Rest>";
    let bar = format!("<Measure><voice>{}</voice></Measure>", n.repeat(4));
    let case=source(&format!("<Measure len='1/16'><voice>{pulse}{short}</voice></Measure>{bar}<Measure len='7/16'><voice>{}</voice></Measure>{bar}",short.repeat(7)));
    let result = import_bytes(case.as_bytes()).unwrap();
    let doc = result.score.document();
    let rows = doc.appearance.as_ref().unwrap().beam.as_ref().unwrap();
    let depths: Vec<_> = rows.iter().map(|b| b.depth.unwrap()).collect();
    assert_eq!(depths, [0]);
}

#[test]
fn the_middle_of_a_sextuplet_uses_its_written_eighths() {
    let n="<Chord><durationType>eighth</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";
    let start="<TimeSig><sigN>2</sigN><sigD>4</sigD><Groups><Node pos='8' action='272'/></Groups></TimeSig>";
    let tuplet="<Tuplet><actualNotes>6</actualNotes><normalNotes>4</normalNotes><baseNote>eighth</baseNote></Tuplet>";
    let result = read(&format!("{start}{tuplet}{}<endTuplet/>", n.repeat(6)));
    let styles = result.score.document().appearance.as_ref().unwrap();
    let edges = styles.beam.as_ref().unwrap();
    assert_eq!(edges.len(), 1);
    assert!(edges.iter().all(|edge| edge.depth == Some(1)));
}

#[test]
fn a_chord_can_override_the_meter_at_a_dot() {
    let note = "<Note><pitch>64</pitch><tpc>18</tpc></Note>";
    let sig = "<TimeSig><sigN>3</sigN><sigD>2</sigD><Groups><Node pos='6' action='273'/></Groups></TimeSig>";
    for (mode, depth) in [("", 0), ("<BeamMode>mid</BeamMode>", 1)] {
        let result=read(&format!("{sig}<Chord><durationType>eighth</durationType><dots>1</dots>{note}</Chord><Chord><durationType>16th</durationType>{mode}{note}</Chord>"));
        let styles = result.score.document().appearance.as_ref().unwrap();
        assert_eq!(styles.beam.as_ref().unwrap()[0].depth, Some(depth));
    }
}

fn single_voice(items: &str) -> String {
    source(&format!("<Measure><voice>{items}</voice></Measure>"))
}

const MIDDLE_C: &str =
    "<Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>";

#[test]
fn the_octave_scan_refuses_an_invalid_pitch_at_the_note() {
    let sign = r#"<Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location><measures>1</measures></location></next></Spanner>"#;
    let input = single_voice(&format!("{sign}\n{}", MIDDLE_C.replace("60", "2147483647")));
    let e = import_bytes(input.as_bytes()).unwrap_err();
    assert_eq!(e.diagnostics[0].code, "INVALID_MUSESCORE");
    assert_eq!(e.diagnostics[0].location.unwrap().0, 2);
}

#[test]
fn the_last_concert_pitch_setting_selects_both_clef_and_spelling() {
    let score=single_voice(&MIDDLE_C.replace("</tpc>","</tpc><tpc2>26</tpc2>"))
        .replace("<Staff/>","<Staff><defaultConcertClef>G</defaultConcertClef><defaultTransposingClef>F</defaultTransposingClef></Staff>");
    for (embedded, pitch) in [
        ("", "C4"),
        ("<Style><concertPitch>0</concertPitch></Style>", "B#3"),
    ] {
        let data = score_archive(
            &score.replace("<Score>", &format!("<Score>{embedded}")),
            "<Style><concertPitch>1</concertPitch></Style>",
        );
        let imported = import_bytes(&data).unwrap();
        let data = String::from_utf8(mujson_core::write(&imported.score)).unwrap();
        assert!(data.contains(pitch), "{data}");
        assert_eq!(data.contains("bass"), !embedded.is_empty());
    }
}

fn covered_note(signs: &str, partner: &str) -> String {
    let ink = MIDDLE_C.replace("<Note>", &format!("<Note>{partner}"));
    let hidden = MIDDLE_C.replace("whole", "half").replace(
        "<Note>",
        &format!("<noStem>1</noStem><Note><visible>0</visible>{signs}"),
    );
    source(&format!(
        "<Measure><voice>{hidden}</voice><voice>{ink}</voice></Measure>"
    ))
}

#[test]
fn the_printed_coverage_of_a_muted_note_is_the_same_as_a_playing_one() {
    let a = import_bytes(covered_note("", "").as_bytes()).unwrap();
    let b = import_bytes(covered_note("", "<play>0</play>").as_bytes()).unwrap();
    assert_eq!(mujson_core::write(&a.score), mujson_core::write(&b.score));
}

#[test]
fn a_printed_finger_survives_the_removal_of_the_duplicate() {
    let sheet = covered_note("<Fingering><text>2</text></Fingering>", "");
    let d = import_bytes(sheet.as_bytes()).unwrap();
    assert!(String::from_utf8(mujson_core::write(&d.score))
        .unwrap()
        .contains("fingering"));
}

#[test]
fn unsupported_cursor_moves_and_empty_chords_cannot_lose_time() {
    for tag in ["voices", "staves", "measures"] {
        let file = single_voice(&format!("<location><{tag}>1</{tag}></location>{MIDDLE_C}"));
        assert!(import_bytes(file.as_bytes()).is_err());
    }
    for file in [single_voice("<Chord><durationType>whole</durationType></Chord>"),source(&format!("<Measure><multiMeasureRest>1</multiMeasureRest><voice>{MIDDLE_C}</voice></Measure><Measure><voice>{MIDDLE_C}</voice></Measure>"))]{
        assert!(import_bytes(file.as_bytes()).is_err());
    }
}

#[test]
fn a_zero_length_octave_line_has_a_notice() {
    let score = read(&format!(
        r#"<Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location/></next></Spanner>{MIDDLE_C}"#
    ));
    assert!(score
        .source_notices
        .iter()
        .any(|d| d.message.contains("octave")));
}

#[test]
fn notes_use_one_name_whether_the_mark_is_a_curve_or_finger() {
    let file = read(&MIDDLE_C.replace("</Note>", "<Fingering><text>2</text></Fingering></Note>"));
    let data = String::from_utf8(mujson_core::write(&file.score)).unwrap();
    assert!(data.contains("ms-note"));
}

fn tied_copy(partner: &str) -> mujson_import::Imported {
    import_bytes(tie_input(partner).as_bytes()).unwrap()
}
fn tie_input(partner: &str) -> String {
    let a=MIDDLE_C.replace("whole","half").replace("</Note>",r#"<Spanner type="Tie"><Tie/><next><location><fractions>1/2</fractions></location></next></Spanner></Note>"#);
    let b=MIDDLE_C.replace("whole","half").replace("<Note>","<noStem>1</noStem><Note><visible>0</visible>").replace("</Note>",r#"<Spanner type="Tie"><prev><location><fractions>-1/2</fractions></location></prev></Spanner></Note>"#);
    let file = source(&format!(
        "<Measure><voice>{a}\n{b}</voice><voice>{partner}</voice></Measure>"
    ));
    file
}
#[test]
fn the_printed_unison_takes_the_tie_end_of_a_suppressed_copy() {
    let d = tied_copy(&format!(
        "<Rest><durationType>half</durationType></Rest>{}",
        MIDDLE_C.replace("whole", "half")
    ));
    assert_eq!(
        d.score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .tie
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_cover_that_began_earlier_cannot_take_a_tie_endpoint() {
    let d = tied_copy(MIDDLE_C);
    assert!(d
        .source_notices
        .iter()
        .any(|e| e.message.contains("tie") && e.location.unwrap().0 == 1));
}

#[test]
fn a_curve_from_a_removed_chord_needs_a_printed_anchor() {
    let f=covered_note("", "").replace("<noStem>",r#"<Spanner type="Slur"><Slur/><next><location><fractions>1/2</fractions></location></next></Spanner><noStem>"#)
 .replace("</voice><voice>","<Chord><durationType>half</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice><voice>");
    let d = import_bytes(f.as_bytes()).unwrap();
    assert!(String::from_utf8(mujson_core::write(&d.score))
        .unwrap()
        .contains("\"slur\""));
}

#[test]
fn the_score_reports_unread_ink_by_its_printed_role() {
    let out = read(&format!(
        r#"<Tempo><text>Allegro<sup>2</sup></text></Tempo><BarLine><barLineSpanFrom>1</barLineSpanFrom><barLineSpanTo>2</barLineSpanTo></BarLine>{}"#,
        MIDDLE_C.replace(
            "</Note>",
            "<Parenthesis/><Parenthesis></Parenthesis></Note>"
        )
    ));
    let n = out
        .source_notices
        .iter()
        .map(|d| d.message.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    for word in ["raised", "parentheses", "barline"] {
        assert!(n.contains(word), "{n}");
    }
    assert!(!n.contains("Parenthesis"));
}

#[test]
fn appearance_loss_is_counted_even_inside_a_run_of_printed_text() {
    let s = read(&format!(
        "<StaffText><text>x<sup>2</sup><u>y</u></text></StaffText>{MIDDLE_C}"
    ));
    assert!(s
        .source_notices
        .iter()
        .any(|d| d.message.contains("raised")));
    assert!(s
        .source_notices
        .iter()
        .any(|d| d.message.contains("underlining")));
}

#[test]
fn a_change_of_tremolo_stroke_style_has_a_notice() {
    let q = read(&MIDDLE_C.replace("</Chord>", "<strokeStyle>1</strokeStyle></Chord>"));
    assert!(q
        .source_notices
        .iter()
        .any(|d| d.message.contains("strokes")));
}

#[test]
fn a_voice_entering_after_a_beam_does_not_turn_it_over() {
    let short = MIDDLE_C.replace("whole", "eighth");
    let a = short.replace("<Note>", "<StemDirection>down</StemDirection><Note>");
    let half = MIDDLE_C.replace("whole", "half");
    let late = "<Rest><durationType>quarter</durationType></Rest>";
    let src = source(&format!(
        "<Measure><voice>{a}{short}</voice><voice>{late}{half}</voice></Measure>"
    ));
    let out = import_bytes(src.as_bytes()).unwrap();
    let stems = out
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .stem
        .as_ref()
        .unwrap();
    assert!(stems
        .iter()
        .all(|s| s.direction == Some(mujson_core::schema::StemDirection::Down)));
}

#[test]
fn the_middle_stem_is_not_fixed_when_the_sloping_beam_could_cross_its_head() {
    let note = MIDDLE_C.replace("whole", "eighth");
    let s = read(&format!(
        "<Beam><Fragment><y1>-50</y1><y2>50</y2></Fragment></Beam>{note}{note}{note}"
    ));
    let stems = s
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .stem
        .as_ref()
        .unwrap();
    assert_eq!(stems.len(), 2);
}

#[test]
fn a_sign_for_the_current_voice_keeps_its_side_even_if_only_rests_appear_in_the_other() {
    let dyno="<Dynamic><subtype>p</subtype><voiceAssignment>currentVoiceOnly</voiceAssignment></Dynamic>";
    let s=source(&format!("<Measure><voice>{dyno}{MIDDLE_C}</voice><voice><Rest><durationType>whole</durationType></Rest></voice></Measure>")).replace("<Part>","<Part><trackName>Piano</trackName><Instrument><instrumentId>keyboard.piano</instrumentId></Instrument>");
    let result = import_bytes(s.as_bytes()).unwrap();
    assert!(String::from_utf8(mujson_core::write(&result.score))
        .unwrap()
        .contains("\"placement\": \"above\""));
}

#[test]
fn visible_ink_without_a_unique_same_attack_reports_its_own_line() {
    let a = covered_note("\n<Fingering><text>3</text></Fingering>", "");
    // Make the copy enter late; the longer note accounts for the sound only.
    let a = a.replacen(
        "<voice><Chord>",
        "<voice><Rest><durationType>half</durationType></Rest><Chord>",
        1,
    );
    let read = import_bytes(a.as_bytes()).unwrap();
    assert!(read
        .source_notices
        .iter()
        .any(|d| d.code == "HIDDEN_NOTE_MARK_DROPPED" && d.location.unwrap().0 == 2));
}

#[test]
fn a_new_instrument_and_clef_keep_the_view_chosen_in_the_score_sheet() {
    let next="<InstrumentChange><Instrument><transposeDiatonic>-1</transposeDiatonic><transposeChromatic>-2</transposeChromatic></Instrument></InstrumentChange>";
    let change="<Clef><concertClefType>G</concertClefType><transposingClefType>F</transposingClefType></Clef>";
    let c = MIDDLE_C.replace("</tpc>", "</tpc><tpc2>26</tpc2>");
    let file=source(&format!("<Measure><voice>{MIDDLE_C}</voice></Measure><Measure><voice>{next}{change}{c}</voice></Measure>"));
    for (flag, written) in [(0, "B#3"), (1, "C4")] {
        let zip = score_archive(
            &file,
            &format!("<Style><concertPitch>{flag}</concertPitch></Style>"),
        );
        let doc = import_bytes(&zip).unwrap();
        let music = &doc.score.document().music;
        assert!(
            matches!(&music.measures[1].voices.as_ref().unwrap().0[0].1[0],Item::Note(n) if n.note==written)
        );
        assert_eq!(
            music.measures[1]
                .context
                .as_ref()
                .unwrap()
                .transpose
                .as_ref()
                .unwrap()[0]
                .transpose,
            "-M2"
        );
    }
}

#[test]
fn a_printed_dot_on_a_hidden_copy_is_read_once_on_its_host() {
    let src = covered_note("", "").replacen(
        "<noStem>",
        "<Articulation><subtype>articStaccatoAbove</subtype></Articulation><noStem>",
        1,
    );
    let out = import_bytes(src.as_bytes()).unwrap();
    let json = String::from_utf8(mujson_core::write(&out.score)).unwrap();
    assert_eq!(json.matches("staccato").count(), 1);
}

#[test]
fn a_slide_is_not_rewritten_as_a_slide_on_another_voice() {
    let half = MIDDLE_C.replace("whole", "half");
    let from=half.replace("</Note>",r#"<Spanner type="Glissando"><Glissando><subtype>1</subtype></Glissando><next><location><fractions>1/2</fractions></location></next></Spanner></Note>"#).replace("<pitch>60","<pitch>62").replace("<tpc>14","<tpc>16");
    let copy = half.replace("<Note>", "<noStem>1</noStem><Note><visible>0</visible>");
    let cover = format!("<Rest><durationType>half</durationType></Rest>{half}");
    for (a, b) in [
        (&cover, format!("{from}{copy}")),
        (&format!("{from}{copy}"), cover.clone()),
    ] {
        let input = source(&format!(
            "<Measure><voice>{a}</voice><voice>{b}</voice></Measure>"
        ));
        let read = import_bytes(input.as_bytes()).unwrap();
        assert!(read
            .source_notices
            .iter()
            .any(|d| d.message.contains("Glissando") && d.message.contains("measure 1")));
        assert!(!String::from_utf8(mujson_core::write(&read.score))
            .unwrap()
            .contains("glissando"));
    }
}

#[test]
fn the_forward_tie_can_still_reach_the_printed_copy_without_a_back_pointer() {
    let source=tie_input(&format!("<Rest><durationType>half</durationType></Rest>{}",MIDDLE_C.replace("whole","half"))).replace(r#"<Spanner type="Tie"><prev><location><fractions>-1/2</fractions></location></prev></Spanner>"#,"");
    let result = import_bytes(source.as_bytes()).unwrap();
    assert_eq!(
        result
            .score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .tie
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_hidden_endpoint_between_two_printed_attacks_does_not_break_the_chain() {
    let n = MIDDLE_C.replace("whole", "quarter");
    let start = r#"<Spanner type="Tie"><Tie/><next><location><fractions>1/4</fractions></location></next></Spanner>"#;
    let end = r#"<Spanner type="Tie"><prev><location><fractions>-1/4</fractions></location></prev></Spanner>"#;
    let hidden = n.replace("<Note>", "<noStem>1</noStem><Note><visible>0</visible>");
    let voice = format!(
        "{}{}{}",
        n.replace("</Note>", &format!("{start}</Note>")),
        hidden.replace("</Note>", &format!("{end}{start}</Note>")),
        n.replace("</Note>", &format!("{end}</Note>"))
    );
    let sheet=source(&format!("<Measure><voice>{voice}</voice><voice><Rest><durationType>quarter</durationType></Rest>{n}</voice></Measure>"));
    let data = import_bytes(sheet.as_bytes()).unwrap();
    let spans = data
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .tie
        .as_ref()
        .unwrap();
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].to, spans[1].from);
}

#[test]
fn the_printed_copy_takes_the_syllable_once_in_either_voice_order() {
    let source =
        covered_note("", "").replacen("<noStem>", "<Lyrics><text>sing</text></Lyrics><noStem>", 1);
    let (start, voices) = source.split_once("<voice>").unwrap();
    let (hidden, rest) = voices.split_once("</voice><voice>").unwrap();
    let (printed, end) = rest.split_once("</voice>").unwrap();
    let reversed = format!("{start}<voice>{printed}</voice><voice>{hidden}</voice>{end}");
    for input in [source, reversed] {
        let out = import_bytes(input.as_bytes()).unwrap();
        let data = String::from_utf8(mujson_core::write(&out.score)).unwrap();
        assert_eq!(data.matches("\"sing\"").count(), 1);
    }
}

#[test]
fn a_muted_turn_and_its_playback_voice_have_the_same_reading_in_both_formats() {
    let written = covered_note("", "<play>0</play>")
        .replace(
            "<Note><play>",
            "<Ornament><subtype>ornamentTurn</subtype></Ornament><Note><play>",
        )
        .replacen(
            "<pitch>60</pitch><tpc>14</tpc>",
            "<pitch>62</pitch><tpc>16</tpc>",
            1,
        );
    let export = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list><part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
    <note print-object="no"><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>half</type></note>
    <backup><duration>2</duration></backup>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>whole</type><notations><ornaments><turn/></ornaments></notations></note>
    </measure></part></score-partwise>"#;
    for input in [&written[..], export] {
        let out = import_bytes(input.as_bytes()).unwrap();
        let data = String::from_utf8(mujson_core::write(&out.score)).unwrap();
        assert_eq!(data.matches("\"C4\"").count(), 1);
        assert!(data.contains("turn"));
        assert!(!data.contains("\"D4\""));
    }
}

#[test]
fn a_manual_side_of_an_articulation_survives_even_when_the_automatic_side_would_agree() {
    for (anchor, expected) in [("0", "above"), ("1", "below")] {
        let sign=format!("<Articulation><subtype>articStaccatoAbove</subtype><anchor>{anchor}</anchor></Articulation>");
        let out = read(&MIDDLE_C.replace("<Note>", &format!("{sign}<Note>")));
        let data = String::from_utf8(mujson_core::write(&out.score)).unwrap();
        assert!(
            data.contains(&format!("\"placement\": \"{expected}\"")),
            "{data}"
        );
        assert!(!out
            .source_notices
            .iter()
            .any(|d| d.code == "MUSESCORE_PRINT_LOSS"));
    }
}

#[test]
fn playback_and_note_parentheses_already_read_are_not_print_losses() {
    let xml = format!(
        "<Tempo><followText>1</followText><text>Allegro</text></Tempo>{}",
        MIDDLE_C.replace(
            "<Note>",
            "<Note><parentheses>both</parentheses><Parenthesis/><Parenthesis/>"
        )
    );
    let out = read(&xml);
    assert!(!out
        .source_notices
        .iter()
        .any(|d| d.code == "MUSESCORE_PRINT_LOSS"));
}

#[test]
fn dropping_a_hidden_grace_reports_the_missing_tie_once_at_that_attack() {
    let grace=MIDDLE_C.replace("<Chord>","<Chord><appoggiatura/>").replace("whole","eighth").replace("<Note>",r#"<Note><visible>0</visible><Spanner type="Tie"><Tie/><next><location><grace>-1</grace></location></next></Spanner>"#);
    let file = single_voice(&format!("{grace}{MIDDLE_C}"));
    assert_eq!(
        import_bytes(file.as_bytes()).unwrap_err().code(),
        "HIDDEN_NON_CUE_NOTE"
    );
    let mut options = ImportOptions::default();
    options.hidden_notes = HiddenNotes::Drop;
    let out = import_bytes_with_options(file.as_bytes(), options).unwrap();
    let at: Vec<_> = out
        .source_notices
        .iter()
        .filter(|x| x.message.contains("hidden note in") || x.message.contains("tie attached"))
        .collect();
    assert_eq!(at.len(), 1, "{at:?}");
    assert!(at[0].message.contains("measure 1, staff 1, voice 1"));
    assert!(at[0].message.contains("tie"));
    assert!(at[0].location.is_some());
    assert!(!String::from_utf8(mujson_core::write(&out.score))
        .unwrap()
        .contains("\"tie\""));
}

#[test]
fn an_articulation_direction_wins_over_the_anchor_and_automatic_anchors_stay_automatic() {
    for (anchor, direction, expected) in [
        ("0", "down", Some("below")),
        ("1", "up", Some("above")),
        ("2", "auto", None),
    ] {
        let tags=format!("<Articulation><subtype>articStaccatoAbove</subtype><direction>{direction}</direction><anchor>{anchor}</anchor></Articulation>");
        let r = read(&MIDDLE_C.replace("<Note>", &format!("{tags}<Note>")));
        let look = r
            .score
            .document()
            .appearance
            .as_ref()
            .and_then(|a| a.mark.as_ref());
        assert_eq!(
            look.and_then(|rows| rows[0].placement).map(|p| p.as_str()),
            expected
        );
    }
}

#[test]
fn a_colour_without_a_frame_has_no_print_loss() {
    let source=source(&format!("<Measure><voice><StaffText><frameBgColor r=\"255\" g=\"255\" b=\"255\" a=\"255\"/><text>poco</text></StaffText>{MIDDLE_C}</voice></Measure>"));
    let out = import_bytes(source.as_bytes()).unwrap();
    assert!(!out
        .source_notices
        .iter()
        .any(|d| d.code == "MUSESCORE_PRINT_LOSS"));
}

#[test]
fn a_loss_of_print_names_the_detail_and_counts_only_the_visible_items() {
    let xml= MIDDLE_C.replace("<Note>", "<Note><mirror>left</mirror>").replace("</Note>", "</Note><Note><visible>0</visible><play>0</play><pitch>71</pitch><tpc>19</tpc><mirror>right</mirror></Note>");
    let out = read(&xml);
    let loss = out
        .source_notices
        .iter()
        .find(|x| x.code == "MUSESCORE_PRINT_LOSS")
        .unwrap();
    assert_eq!(
        loss.message,
        "Left out details of the print: noteheads moved across the stem (1)"
    );
}

fn short_chord(value: &str, extra: &str) -> String {
    format!("<Chord><durationType>{value}</durationType>{extra}<Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>")
}

fn bar_with(items: &str) -> String {
    format!("<Measure><voice>{items}</voice></Measure>")
}

#[test]
fn an_inner_break_at_a_thirty_second_leaves_two_beams() {
    let plain = short_chord("32nd", "");
    let joined = short_chord("32nd", "<BeamMode>begin32</BeamMode>");
    let imported = read(&format!("{plain}{joined}"));
    let look = imported.score.document().appearance.as_ref().unwrap();
    assert_eq!(look.beam.as_ref().unwrap()[0].depth, Some(2));
}

#[test]
fn the_first_cross_staff_beam_keeps_its_side() {
    let first = short_chord("eighth", "<staffMove>1</staffMove>");
    let last = short_chord("eighth", "");
    let body = bar_with(&format!(
        "<Beam><crossStaffMove>1</crossStaffMove></Beam>{first}{last}"
    ));
    let other = bar_with("<Rest><durationType>measure</durationType></Rest>");
    let file = source(&body)
        .replace("<Part><Staff/>", "<Part><Staff/><Staff/>")
        .replace(
            "</Score>",
            &format!("<Staff id='2'>{other}</Staff></Score>"),
        );
    let imported = import_bytes(file.as_bytes()).unwrap();
    let look = imported.score.document().appearance.as_ref().unwrap();
    assert_eq!(
        look.cross_staff_beam.as_ref().unwrap()[0].placement,
        Some(mujson_core::schema::Placement::Below)
    );
}

#[test]
fn the_local_meter_stretches_the_voice_into_the_global_measure() {
    let local = concat!(
        "<TimeSig><sigN>3</sigN><sigD>4</sigD>",
        "<stretchN>3</stretchN><stretchD>4</stretchD></TimeSig>"
    );
    let imported = read(&format!("{local}{}", short_chord("quarter", "").repeat(3)));
    let m = &imported.score.document().music.measures[0];
    assert_eq!(m.time.as_deref(), Some("4/4"));
    assert_eq!(
        m.context.as_ref().unwrap().time.as_ref().unwrap()[0].time,
        "3/4"
    );
    assert_eq!(m.voices.as_ref().unwrap().0[0].1.len(), 3);
}

#[test]
fn the_two_hooks_of_the_same_printed_line_point_in_opposite_directions() {
    use mujson_core::schema::LineEnd;
    let imported = read(concat!(
        "<Spanner type='TextLine'><TextLine><beginText>poco</beginText>",
        "<beginHookType>1</beginHookType><beginHookHeight>-1</beginHookHeight>",
        "<endHookType>2</endHookType></TextLine>",
        "<next><location><fractions>1/2</fractions></location></next></Spanner>"
    ));
    let ends = imported
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .span_end
        .as_ref()
        .unwrap();
    assert_eq!(ends.len(), 2);
    assert_eq!(ends[0].of, ends[1].of);
    assert_eq!(ends[0].line_end, Some(LineEnd::Up));
    assert_eq!(ends[1].line_end, Some(LineEnd::Down));
}

#[test]
fn a_system_instruction_is_printed_once_at_the_current_beat() {
    let text = "<SystemText><text>quasi lontano</text></SystemText>";
    let q = short_chord("quarter", "");
    let imported = read(&format!("{q}{text}{q}"));
    let rows = imported.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, "quasi lontano");
    assert_eq!(rows[0].at.as_deref(), Some("1"));
}

#[test]
fn an_instrument_change_begins_at_the_chord_after_the_old_instrument() {
    let change = concat!(
        "<InstrumentChange><Instrument><transposeDiatonic>-1</transposeDiatonic>",
        "<transposeChromatic>-2</transposeChromatic></Instrument></InstrumentChange>"
    );
    let q = short_chord("quarter", "");
    let imported = read(&format!("{q}{change}{q}"));
    let ctx = imported.score.document().music.measures[0]
        .context
        .as_ref()
        .unwrap();
    let trans = ctx.transpose.as_ref().unwrap();
    assert_eq!(trans.last().unwrap().at.as_deref(), Some("1"));
}

#[test]
fn a_bad_pitch_in_the_preview_has_the_voice_address_once() {
    let input = single_voice(&MIDDLE_C.replace("60", "190"));
    let err = import_bytes(input.as_bytes()).unwrap_err();
    assert_eq!(
        err.diagnostics[0]
            .message
            .matches("measure 1, staff 1, voice 1")
            .count(),
        1
    );
}

#[test]
fn the_slur_moves_the_grace_to_the_first_attack_after_the_barline() {
    let slur="<Spanner type='Slur'><Slur/><next><location><measures>1</measures><fractions>-3/4</fractions></location></next></Spanner>";
    let grace = short_chord("eighth", &format!("<grace8after/>{slur}"));
    let silent = short_chord(
        "quarter",
        "<small>1</small><visible>0</visible><play>0</play>",
    )
    .replace("<pitch>", "<play>0</play><pitch>");
    let first = bar_with(&format!(
        "<Rest><durationType>half</durationType><dots>1</dots></Rest>{grace}{silent}"
    ));
    let second=bar_with(&MIDDLE_C.replace("<Note>","<Spanner type='Slur'><prev><location><measures>-1</measures><fractions>3/4</fractions><grace>0</grace></location></prev></Spanner><Note>"));
    let imported = import_bytes(source(&format!("{first}{second}")).as_bytes()).unwrap();
    let m = &imported.score.document().music.measures;
    assert!(
        matches!(&m[1].voices.as_ref().unwrap().0[0].1[0],Item::Note(n) if n.graces.as_ref().is_some_and(|g|g.len()==1))
    );
    assert!(imported
        .source_notices
        .iter()
        .any(|d| d.message.contains("slur across the barline")));
}

#[test]
fn an_octave_sign_in_a_later_voice_also_covers_the_first_voice() {
    let line = r#"<Spanner type="Ottava"><Ottava><subtype>8va</subtype></Ottava><next><location><measures>1</measures></location></next></Spanner>"#;
    let input = |pitch| {
        let hidden = MIDDLE_C
            .replace("60", pitch)
            .replace("<Note>", "<noStem>1</noStem><Note><visible>0</visible>");
        source(&format!(
            "<Measure><voice>{hidden}</voice><voice>{line}{MIDDLE_C}</voice></Measure>"
        ))
    };
    assert_eq!(
        import_bytes(input("72").as_bytes()).unwrap_err().code(),
        "HIDDEN_NON_CUE_NOTE"
    );
    let out = import_bytes(input("60").as_bytes()).unwrap();
    assert!(String::from_utf8(mujson_core::write(&out.score))
        .unwrap()
        .contains("C5"));
}

#[test]
fn a_tuplet_of_spaces_includes_its_leading_move() {
    let rest = "<Rest><visible>0</visible><durationType>eighth</durationType></Rest>";
    let input=single_voice(&format!("<location><fractions>1/12</fractions></location><Tuplet><actualNotes>3</actualNotes><normalNotes>2</normalNotes><baseNote>eighth</baseNote></Tuplet>{rest}{rest}<endTuplet/>{}{}",MIDDLE_C.replace("whole","half"),MIDDLE_C.replace("whole","quarter")));
    let out = import_bytes(input.as_bytes()).unwrap();
    let items = &out.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0[0]
        .1;
    assert!(matches!(&items[0],Item::Space(s) if s.space=="1"));
    assert!(matches!(&items[1],Item::Note(n) if n.note=="C4"));
}

#[test]
fn a_hidden_attack_does_not_extend_a_tremolo_to_a_printed_chord() {
    let src = covered_note("", "").replacen(
        "<noStem>",
        "<TremoloSingleChord><subtype>r16</subtype></TremoloSingleChord><noStem>",
        1,
    );
    let out = import_bytes(src.as_bytes()).unwrap();
    assert!(!String::from_utf8(mujson_core::write(&out.score))
        .unwrap()
        .contains("tremolo"));
    assert!(out
        .source_notices
        .iter()
        .any(|d| d.code == "HIDDEN_NOTE_MARK_DROPPED"
            && d.message.contains("tremolo")
            && d.message.contains("measure 1, staff 1, voice 1")));
}

#[test]
fn a_hidden_dot_and_its_printed_twin_have_only_one_style() {
    let sign =
        "<Articulation><subtype>articStaccatoAbove</subtype><anchor>1</anchor></Articulation>";
    let src = covered_note("", "").replace("<Chord>", &format!("<Chord>{sign}"));
    let out = import_bytes(src.as_bytes()).unwrap();
    assert_eq!(
        out.score
            .document()
            .appearance
            .as_ref()
            .unwrap()
            .mark
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn hidden_lyrics_fill_only_missing_verses() {
    for (verse, word, conflict) in [(1, "extra", false), (0, "main", false), (0, "extra", true)] {
        let input = covered_note("", "")
            .replacen("<Chord>", "<Chord><Lyrics><text>main</text></Lyrics>", 1)
            .replacen(
                "<noStem>",
                &format!("<Lyrics><no>{verse}</no><text>{word}</text></Lyrics><noStem>"),
                1,
            );
        let out = import_bytes(input.as_bytes()).unwrap();
        let data = String::from_utf8(mujson_core::write(&out.score)).unwrap();
        assert_eq!(data.matches("main").count(), 1);
        assert_eq!(data.contains("extra"), verse == 1);
        assert_eq!(
            out.source_notices
                .iter()
                .any(|d| d.message.contains("different words")),
            conflict
        );
    }
}

#[test]
fn a_line_break_in_the_visibility_field_keeps_the_same_hidden_note_policy() {
    let src = single_voice(
        &MIDDLE_C.replace("<Note>", "<noStem>1</noStem><Note><visible>\n 0 </visible>"),
    );
    assert_eq!(
        import_bytes(src.as_bytes()).unwrap_err().code(),
        "HIDDEN_NON_CUE_NOTE"
    );
}

#[test]
fn a_tie_uses_the_original_grace_number_after_a_silent_grace() {
    let grace = MIDDLE_C
        .replace("whole", "eighth")
        .replace("<Chord>", "<Chord><appoggiatura/>");
    let silent = grace.replace("<Note>", "<Note><visible>0</visible><play>0</play>");
    let printed = grace.replace(
        "</Note>",
        "<Spanner type='Tie'><Tie/><next><location/></next></Spanner></Note>",
    );
    let main = MIDDLE_C.replace(
        "</Note>",
        "<Spanner type='Tie'><prev><location><grace>1</grace></location></prev></Spanner></Note>",
    );
    let score = read(&format!("{silent}{printed}{main}"));
    assert_eq!(
        score
            .score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .tie
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn the_dropped_tie_reports_the_score_member_and_the_printed_start() {
    let half = MIDDLE_C.replace("whole", "half");
    let start=half.replace("</Note>",r#"<Spanner type="Tie"><Tie/><next><location><fractions>1/2</fractions></location></next></Spanner></Note>"#);
    let end = half.replace("<Note>", "<Note><visible>0</visible><play>0</play>");
    let input = single_voice(&format!("{start}{end}"));
    let archive = score_archive(&input, "<museScore><Style/></museScore>");
    let out = import_bytes(&archive).unwrap();
    let row = out
        .source_notices
        .iter()
        .find(|r| r.code == "HIDDEN_NOTE_MARK_DROPPED" && r.message.contains("tie"))
        .unwrap();
    assert!(
        matches!(&row.origin,mujson_core::DiagnosticOrigin::MuseScore{member:Some(name)} if name=="main.mscx")
    );
    assert!(row.message.contains("measure 1, staff 1, voice 1") && row.location.is_some());
}
