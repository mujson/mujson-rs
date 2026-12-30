use mujson_core::schema::{Placement, Slur};
use mujson_core::{read, write};
use mujson_import::{
    import_musicxml_bytes, import_musicxml_bytes_with_options, AnalysisLabels, ImportOptions,
    PageTextsFromMetadata, SourceWithoutBeams, VoiceHomeStaff,
};

fn partwise(measures: &str) -> String {
    format!(
        r#"<score-partwise version="4.0">
          <work><work-title>Test score</work-title></work>
          <part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
          <part id="P1">{measures}</part>
        </score-partwise>"#
    )
}

const HEADER: &str = r#"<attributes><divisions>12</divisions>
  <time><beats>4</beats><beat-type>4</beat-type></time>
  <clef><sign>G</sign><line>2</line></clef>
</attributes>"#;

#[test]
fn the_hidden_sharp_required_by_a_written_pitch_is_restored() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
        <note><pitch><step>C</step><alter>1</alter><octave>4</octave></pitch>
        <duration>48</duration><type>whole</type><accidental print-object="no">sharp</accidental></note></measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(result
        .source_notices
        .iter()
        .any(|n| n.code == "RESTORED_REQUIRED_ACCIDENTAL"));
    assert!(result
        .score
        .document()
        .appearance
        .as_ref()
        .is_none_or(|a| a.accidental.is_none()));
}

#[test]
fn distributes_stacked_fingering_from_the_highest_chord_head() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type>
            <notations><technical><fingering>5
2</fingering></technical></notations></note>
          <note><chord/><pitch><step>E</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let bar = &imported.score.document().music.measures[0];
    let mujson_core::schema::Item::Chord(chord) = &bar.voices.as_ref().unwrap().0[0].1[0] else {
        panic!("pitched chord expected");
    };
    assert_eq!(
        chord
            .chord
            .iter()
            .map(|head| (head.note.as_str(), head.fingering.as_deref()))
            .collect::<Vec<_>>(),
        [("C4", Some("2")), ("E4", Some("5"))]
    );
    assert!(!imported
        .source_notices
        .iter()
        .any(|row| row.code == "MUSICXML_FINGERING_STACK_LOSS"));
}

#[test]
fn a_source_chord_with_two_voices_has_one_shared_stem() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="upper"><pitch><step>E</step><octave>5</octave></pitch>
            <duration>12</duration><voice>1</voice><type>quarter</type><stem>down</stem></note>
          <note id="lower"><chord/><pitch><step>G</step><octave>4</octave></pitch>
            <duration>12</duration><voice>2</voice><type>quarter</type><stem>down</stem></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let look = imported.score.document().appearance.as_ref().unwrap();
    let [stem] = look.shared_stem.as_deref().unwrap() else {
        panic!("one stem crossing two written voices expected");
    };
    assert_eq!(stem.items, ["upper", "lower"]);
    assert!(look.stem.is_none());
}

#[test]
fn reports_an_alternative_candidate_in_the_first_measure() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type><lyric><text>Ah</text></lyric></note>
          <note><chord/><pitch><step>E</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(result
        .source_notices
        .iter()
        .any(|d| d.code == "MUSICXML_OSSIA_CANDIDATE"));
}

#[test]
fn harmony_keeps_written_bass_and_symbol_style() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <harmony><root><root-step>F</root-step><root-alter>1</root-alter></root>
            <kind>major</kind><inversion>2</inversion></harmony>
          <harmony><root><root-step>B</root-step></root>
            <kind use-symbols="yes">half-diminished</kind></harmony>
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = result.score.document();
    let chords = document.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .harmony
        .as_ref()
        .unwrap();
    assert_eq!(chords[0].value, "F#/C#");
    let styles = document
        .appearance
        .as_ref()
        .unwrap()
        .harmony_style
        .as_ref()
        .unwrap();
    assert_eq!(Some(styles[0].of.as_str()), chords[1].id.as_deref());
    assert_eq!(styles[0].half_diminished.as_deref(), Some("slashed_circle"));
}

#[test]
fn a_harmony_degree_altered_both_ways_stays_one_chord() {
    let harmony = |alters: [i8; 2]| {
        let degrees = alters.map(|alter| {
            format!(
                "<degree><degree-value>9</degree-value><degree-alter>{alter}</degree-alter>
                 <degree-type>alter</degree-type></degree>"
            )
        });
        let source = partwise(&format!(
            r#"<measure number="1">{HEADER}
              <harmony><root><root-step>C</root-step></root><kind>dominant</kind>{}</harmony>
              <note><rest measure="yes"/><duration>48</duration></note>
            </measure>"#,
            degrees.concat()
        ));
        let result = import_musicxml_bytes(source.as_bytes()).unwrap();
        let as_text = result
            .source_notices
            .iter()
            .any(|row| row.code == "MUSICXML_HARMONY_AS_TEXT");
        let directions = result.score.document().music.measures[0]
            .directions
            .as_ref()
            .unwrap();
        let chord = directions
            .harmony
            .as_ref()
            .map(|rows| rows[0].value.clone());
        (chord, as_text)
    };
    assert_eq!(harmony([1, -1]), (Some("C7(b9,#9)".into()), false));
    assert_eq!(harmony([1, 1]), (None, true));
}

#[test]
fn pins_written_order_of_ornaments_on_one_head() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="note"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type>
            <notations><ornaments><trill-mark/><inverted-mordent/><mordent/></ornaments></notations>
          </note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = imported.score.document().appearance.as_ref().unwrap();
    let marks = appearance.mark.as_ref().unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].of, "note");
    assert_eq!(marks[0].order, Some(3));
}

#[test]
fn a_styled_lyric_undertie_does_not_report_separate_text_style_loss() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type>
            <lyric><text>là</text><text font-family="Leland Text">&#xE551;</text><text>où</text></lyric>
          </note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(!imported
        .source_notices
        .iter()
        .any(|notice| notice.code == "MUSICXML_PRINTED_RUN_STYLE_LOSS"));
    let bytes = write(&imported.score);
    assert!(std::str::from_utf8(&bytes)
        .unwrap()
        .contains("${lyricsElision}"));
}

#[test]
fn staff_local_arpeggios_at_the_same_cut_stay_independent() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="upper"><pitch><step>C</step><octave>5</octave></pitch>
            <duration>48</duration><voice>1</voice><type>whole</type><staff>1</staff>
            <notations><arpeggiate/></notations></note>
          <backup><duration>48</duration></backup>
          <note id="lower"><pitch><step>C</step><octave>3</octave></pitch>
            <duration>48</duration><voice>2</voice><type>whole</type><staff>2</staff>
            <notations><arpeggiate/></notations></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let spans = imported.score.document().music.spans.as_ref().unwrap();
    let arpeggios = spans.arpeggio.as_ref().unwrap();
    assert_eq!(arpeggios.len(), 2);
    assert_eq!(arpeggios[0].bottom, "upper");
    assert_eq!(arpeggios[0].top, "upper");
    assert_eq!(arpeggios[1].bottom, "lower");
    assert_eq!(arpeggios[1].top, "lower");
}

#[test]
fn keeps_written_solid_line_and_fingering_side() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction><direction-type>
            <bracket type="start" line-type="solid" line-end="none"/>
          </direction-type></direction>
          <note id="finger"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type>
            <notations><technical><fingering placement="below" default-x="1" default-y="2" relative-x="3" relative-y="4">2</fingering></technical></notations></note>
          <direction><direction-type>
            <bracket type="stop" line-end="none"/>
          </direction-type></direction>
          <note><rest/><duration>36</duration><type>half</type><dot/></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = imported.score.document().appearance.as_ref().unwrap();
    assert_eq!(
        appearance.span.as_ref().unwrap()[0]
            .line_type
            .map(mujson_core::schema::LineType::as_str),
        Some("solid")
    );
    let finger = &appearance.fingering.as_ref().unwrap()[0];
    assert_eq!(finger.of, "finger");
    assert_eq!(finger.entry, 1);
    assert_eq!(
        finger.placement.map(mujson_core::schema::Placement::as_str),
        Some("below")
    );
}

#[test]
fn refuses_written_grace_playback_timing_at_its_source() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><grace steal-time-following="20"/><pitch><step>D</step><octave>4</octave></pitch>
            <type>eighth</type></note>
          <note><pitch><step>E</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "UNSUPPORTED_MUSICXML_GRACE_TIMING");
    let (line, column) = error.diagnostics[0].location.unwrap();
    assert!(source.lines().nth(line - 1).unwrap()[column - 1..].starts_with("<grace "));
}

#[test]
fn copies_authored_names_and_creates_names_for_referenced_heads() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="first"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><tie type="start"/>
            <notations><tied type="start"/></notations></note>
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><tie type="stop"/>
            <notations><tied type="stop"/></notations></note>
          <note><pitch><step>E</step><octave>4</octave></pitch>
            <duration>24</duration><type>half</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = result.score.document();
    let spans = document.music.spans.as_ref().unwrap();
    let ties = spans.tie.as_ref().unwrap();
    assert_eq!(ties[0].from, "first");
    assert_eq!(ties[0].to, "P1-n2");
    let bytes = write(&result.score);
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("P1-n3"));
    assert_eq!(write(&read(&bytes).unwrap().score), bytes);
}

#[test]
fn source_options_apply_to_the_records() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <harmony><function>I</function><kind>major</kind></harmony>
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><voice>1</voice><staff>2</staff></note>
          <note><pitch><step>D</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><voice>1</voice><staff>1</staff></note>
          <note><pitch><step>E</step><octave>4</octave></pitch>
            <duration>24</duration><type>half</type><voice>1</voice><staff>1</staff></note>
        </measure>"#
    ));
    let default = import_musicxml_bytes(source.as_bytes()).unwrap();
    let mut options = ImportOptions::default();
    options.voice_home_staff = VoiceHomeStaff::First;
    options.analysis_labels = AnalysisLabels::KeepAsText;
    options.source_without_beams = SourceWithoutBeams::Derive;
    options.page_texts_from_metadata = PageTextsFromMetadata::No;
    let chosen = import_musicxml_bytes_with_options(source.as_bytes(), options).unwrap();
    let default = default.score.document();
    let chosen = chosen.score.document();
    assert_eq!(default.music.parts[0].voices[0].staff, "P1-s1");
    assert_eq!(chosen.music.parts[0].voices[0].staff, "P1-s2");
    assert_eq!(default.page_texts.as_ref().unwrap()[0].text, "Test score");
    assert!(chosen.page_texts.is_none());
    assert!(default.appearance.as_ref().unwrap().part.is_some());
    assert!(chosen.appearance.is_none());
    let directions = chosen.music.measures[0].directions.as_ref().unwrap();
    assert_eq!(directions.text.as_ref().unwrap()[0].text, "I");
}

#[test]
fn interprets_timing_and_reports_hidden_rests() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note print-object="no"><rest/><duration>12</duration><type>quarter</type></note>
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration><type>quarter</type></note>
          <note><rest/><duration>24</duration><type>half</type></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert_eq!(imported.source_notices[0].code, "HIDDEN_RESTS_REMOVED");
    let text = String::from_utf8(write(&imported.score)).unwrap();
    assert!(text.contains(r#"{"space": "1"}"#));
    assert!(!text.contains("\"dur\""));
}

#[test]
fn timewise_parts_share_the_same_measure() {
    let source = format!(
        r#"<score-timewise version="4.0">
          <part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
          <measure number="1"><part id="P1">{HEADER}
            <note><rest measure="yes"/><duration>48</duration></note>
          </part></measure>
        </score-timewise>"#
    );
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert_eq!(result.score.document().music.measures.len(), 1);
}

#[test]
fn imports_metronome_inscription_and_compares_core_output() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction placement="above"><direction-type><words>Allegro</words></direction-type>
          <direction-type><metronome><beat-unit>quarter</beat-unit><beat-unit-dot/><per-minute>120</per-minute></metronome></direction-type></direction>
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let canonical = write(&result.score);
    let tempo = &result.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .tempo
        .as_ref()
        .unwrap()[0];
    assert_eq!(tempo.beat.as_deref(), Some("4."));
    assert_eq!(tempo.text.as_deref(), Some("Allegro ${auto}"));
    assert_eq!(write(&read(&canonical).unwrap().score), canonical);
}

#[test]
fn joined_metronome_keeps_parentheses_and_authored_spacing() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction placement="above">
            <direction-type><words font-weight="bold">Andantino  </words></direction-type>
            <direction-type><metronome parentheses="yes">
              <beat-unit>quarter</beat-unit><per-minute>72</per-minute>
            </metronome></direction-type>
          </direction>
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = imported.score.document();
    let tempo = &document.music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .tempo
        .as_ref()
        .unwrap()[0];
    assert_eq!(tempo.text.as_deref(), Some("**Andantino**  (${auto})"));
    let style = &document
        .appearance
        .as_ref()
        .unwrap()
        .direction
        .as_ref()
        .unwrap()[0];
    assert_eq!(style.bracketed, None);
}

#[test]
fn courtesy_is_written_only_for_an_explicit_unnecessary_accidental() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><accidental cautionary="yes">sharp</accidental></note>
          <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><accidental size="cue">sharp</accidental></note>
          <note><rest/><duration>24</duration><type>half</type></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let styles = imported
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .accidental
        .as_ref()
        .unwrap();
    assert_eq!(styles.len(), 1);
    assert_eq!(styles[0].of, "P1-n2");
    assert_eq!(styles[0].courtesy, Some(true));
    assert_eq!(
        styles[0]
            .size
            .map(mujson_core::schema::NotationSize::as_str),
        Some("cue")
    );
    assert!(!String::from_utf8(write(&imported.score))
        .unwrap()
        .contains("P1-n1"));
}

#[test]
fn identical_slur_stops_can_close_two_distinct_starts() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><notations><slur type="start"/></notations></note>
          <note><pitch><step>D</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><notations><slur type="start"/></notations></note>
          <note><pitch><step>E</step><octave>4</octave></pitch>
            <duration>24</duration><type>half</type>
            <notations><slur type="stop"/><slur type="stop"/></notations></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let slurs = imported
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .slur
        .as_ref()
        .unwrap();
    assert_eq!(slurs.len(), 2);
    assert_eq!((&*slurs[0].from, &*slurs[0].to), ("P1-n1", "P1-n3"));
    assert_eq!((&*slurs[1].from, &*slurs[1].to), ("P1-n2", "P1-n3"));
}

#[test]
fn measured_tremolo_keeps_color_and_uses_stem_placement_and_one_duration_factor() {
    let source = partwise(&format!(
        r##"<measure number="1">{HEADER}
          <note id="first"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>12</duration><type>half</type>
            <time-modification><actual-notes>2</actual-notes><normal-notes>1</normal-notes></time-modification>
            <notations><ornaments><tremolo type="start" color="#123456" placement="above">3</tremolo></ornaments></notations></note>
          <note id="second"><pitch><step>E</step><octave>4</octave></pitch>
            <duration>12</duration><type>half</type>
            <time-modification><actual-notes>2</actual-notes><normal-notes>1</normal-notes></time-modification>
            <notations><ornaments><tremolo type="stop" placement="below">3</tremolo></ornaments></notations></note>
          <note id="P1-tremolo1"><pitch><step>G</step><octave>4</octave></pitch>
            <duration>24</duration><type>half</type></note>
        </measure>"##
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let positions = imported.score.derive(mujson_core::DerivationRule::Position);
    let at = |name| {
        positions
            .iter()
            .find(|row| row.address.name.as_deref() == Some(name))
            .unwrap()
            .value
            .as_str()
            .unwrap()
    };
    assert_eq!(at("second"), "1/1");
    assert_eq!(at("P1-tremolo1"), "2/1");
    let document = imported.score.document();
    let tremolo = &document
        .music
        .spans
        .as_ref()
        .unwrap()
        .tremolo
        .as_ref()
        .unwrap()[0];
    assert_eq!(tremolo.slashes, 3);
    assert_ne!(tremolo.id.as_deref(), Some("P1-tremolo1"));
    let appearance = document.appearance.as_ref().unwrap().span.as_ref().unwrap();
    let [style] = appearance.as_slice() else {
        panic!("one tremolo style");
    };
    assert_eq!(Some(style.of.as_str()), tremolo.id.as_deref());
    assert_eq!(style.color.as_deref(), Some("#123456"));
    assert_eq!(style.placement, None);
    let parsed = roxmltree::Document::parse(&source).unwrap();
    let locations = parsed
        .descendants()
        .filter(|row| row.has_tag_name("tremolo"))
        .map(|row| {
            let at = parsed.text_pos_at(row.range().start);
            Some((at.row as usize, at.col as usize))
        })
        .collect::<Vec<_>>();
    let notices = imported
        .source_notices
        .iter()
        .filter(|notice| notice.code == "MUSICXML_TREMOLO_PLACEMENT_LOSS")
        .map(|notice| notice.location)
        .collect::<Vec<_>>();
    assert_eq!(notices, locations);
    assert!(!String::from_utf8(write(&imported.score))
        .unwrap()
        .contains("\"tuplet\""));
}

#[test]
fn refuses_a_printed_tuplet_in_a_voice_with_only_hidden_members() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><rest measure="yes"/><duration>48</duration><voice>1</voice></note>
          <backup><duration>48</duration></backup>
          <note print-object="no"><rest/><duration>4</duration><voice>2</voice><type>eighth</type>
            <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>
            <notations><tuplet type="start" bracket="yes"/></notations></note>
          <note print-object="no"><rest/><duration>8</duration><voice>2</voice><type>quarter</type>
            <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>
            <notations><tuplet type="stop"/></notations></note>
        </measure>"#
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "UNSUPPORTED_TUPLET_CONTENT");
}

#[test]
fn rejects_a_dtd_subset_before_tree_parsing() {
    let error =
        import_musicxml_bytes(b"<!DOCTYPE score-partwise [<!ENTITY x 'test'>]><score-partwise/>")
            .unwrap_err();
    assert_eq!(error.code(), "UNSUPPORTED_XML_DTD");
}

#[test]
fn rejects_container_corruption_before_reading_the_score() {
    let source = include_bytes!("data/duplicate.mxl");
    assert_eq!(
        import_musicxml_bytes(source).unwrap_err().code(),
        "INVALID_MXL"
    );
}

#[test]
fn written_grace_beams_do_not_turn_on_automatic_beams_for_measured_notes() {
    let source = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list><part id="P1">
<measure number="1"><attributes><divisions>2</divisions><time><beats>1</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><grace/><pitch><step>A</step><octave>4</octave></pitch><type>eighth</type><beam number="1">begin</beam></note>
<note><grace/><pitch><step>B</step><octave>4</octave></pitch><type>eighth</type><beam number="1">end</beam></note>
<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><type>eighth</type></note>
<note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><type>eighth</type></note>
</measure></part></score-partwise>"#;
    let score = import_musicxml_bytes(source.as_bytes()).unwrap().score;
    let style = score.document().appearance.as_ref().unwrap();
    let policy = style.part.as_ref().unwrap()[0].beam_policy;
    assert_eq!(policy, Some(mujson_core::schema::BeamPolicy::None));
    let depths: Vec<_> = style.beam.iter().flatten().map(|b| b.depth).collect();
    assert_eq!(depths, [Some(1)]);
    let dropped = mujson_core::drop_derived(&score).unwrap().score;
    let a = dropped.document().appearance.as_ref().unwrap();
    assert_eq!(
        a.beam
            .as_ref()
            .unwrap()
            .iter()
            .map(|b| b.depth)
            .collect::<Vec<_>>(),
        [Some(1)]
    );
}

#[test]
fn keeps_source_joins_and_breaks_until_drop_derived() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
             <duration>6</duration><type>eighth</type><beam number="1">begin</beam></note>
          <note><pitch><step>D</step><octave>4</octave></pitch>
             <duration>6</duration><type>eighth</type><beam number="1">end</beam></note>
          <note><pitch><step>E</step><octave>4</octave></pitch>
             <duration>6</duration><type>eighth</type></note>
          <note><pitch><step>F</step><octave>4</octave></pitch>
             <duration>6</duration><type>eighth</type></note>
          <note><rest/><duration>24</duration><type>half</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = result.score.document().appearance.as_ref().unwrap();
    let depths: Vec<_> = appearance
        .beam
        .iter()
        .flatten()
        .map(|beam| beam.depth)
        .collect();
    // The third and fourth eighths both start anew inside a group of four.
    assert_eq!(depths, [Some(0), Some(1), Some(0), Some(0)]);
    let dropped = mujson_core::drop_derived(&result.score).unwrap();
    let rows = dropped
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .beam
        .as_ref()
        .unwrap();
    assert_eq!(
        rows.iter().map(|row| row.depth).collect::<Vec<_>>(),
        [Some(0), Some(0)]
    );
}

#[test]
fn a_written_join_on_the_lower_pair_also_needs_the_break_above_it() {
    let source = partwise(
        r#"<measure number="1">
          <attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
            <staves>3</staves>
            <clef number="1"><sign>G</sign><line>2</line></clef>
            <clef number="2"><sign>G</sign><line>2</line></clef>
            <clef number="3"><sign>F</sign><line>4</line></clef>
          </attributes>
          <note><pitch><step>C</step><octave>5</octave></pitch>
            <duration>2</duration><voice>1</voice><type>eighth</type><staff>1</staff></note>
          <note><pitch><step>D</step><octave>5</octave></pitch>
            <duration>2</duration><voice>1</voice><type>eighth</type><staff>2</staff>
            <beam number="1">begin</beam></note>
          <note><pitch><step>E</step><octave>4</octave></pitch>
            <duration>1</duration><voice>1</voice><type>16th</type><staff>3</staff>
            <beam number="1">end</beam></note>
          <note><rest/><duration>1</duration><voice>1</voice><type>16th</type><staff>3</staff></note>
          <note><rest/><duration>2</duration><voice>1</voice><type>eighth</type><staff>3</staff></note>
          <note><rest/><duration>8</duration><voice>1</voice><type>half</type><staff>3</staff></note>
        </measure>"#,
    );
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = result.score.document().appearance.as_ref().unwrap();
    let depths: Vec<_> = appearance
        .beam
        .iter()
        .flatten()
        .map(|row| row.depth)
        .collect();
    assert_eq!(depths, [Some(0), Some(0), Some(1)]);
    let dropped = mujson_core::drop_derived(&result.score).unwrap();
    let appearance = dropped.score.document().appearance.as_ref().unwrap();
    let kept: Vec<_> = appearance.beam.iter().flatten().map(|b| b.depth).collect();
    assert_eq!(kept, [Some(0), Some(1)]);
}

#[test]
fn command_writes_the_score_from_a_deflated_mxl() {
    use std::path::Path;
    use std::process::Command;

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/piano11-deflated.mxl");
    let bytes = std::fs::read(&source).unwrap();
    let mut options = ImportOptions::default();
    options.source_without_beams = SourceWithoutBeams::Derive;
    let expected = import_musicxml_bytes_with_options(&bytes, options).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mujson-import"))
        .arg(&source)
        .args(["--source-without-beams", "derive"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, write(&expected.score));
}

#[test]
fn keeps_hidden_tuplet_time_as_anonymous_spaces_and_lowers_the_bracket() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note print-object="no"><rest/><duration>4</duration><type>eighth</type>
            <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>
            <notations><tuplet type="start" bracket="no"/></notations></note>
          <note><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><type>eighth</type>
            <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification></note>
          <note print-object="no"><rest/><duration>4</duration><type>eighth</type>
            <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>
            <notations><tuplet type="stop"/></notations></note>
          <note><rest/><duration>36</duration><type>half</type><dot/></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = result.score.document();
    let [mujson_core::schema::Item::Tuplet(group), _] =
        document.music.measures[0].voices.as_ref().unwrap().0[0]
            .1
            .as_slice()
    else {
        panic!("one tuplet and a rest")
    };
    assert_eq!(group.tuplet, "3:2");
    assert!(matches!(
        group.items.as_slice(),
        [
            mujson_core::schema::Item::Space(_),
            mujson_core::schema::Item::Note(_),
            mujson_core::schema::Item::Space(_)
        ]
    ));
    let styles = document
        .appearance
        .as_ref()
        .unwrap()
        .tuplet
        .as_ref()
        .unwrap();
    assert_eq!(styles[0].of, "P1-n2");
    assert_eq!(styles[0].print_bracket, Some(false));
}

#[test]
fn keeps_one_barline_fermata_with_two_printed_sides() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><rest measure="yes"/><duration>48</duration></note>
          <barline location="right"><bar-style>light-heavy</bar-style>
            <fermata type="upright"/><fermata type="inverted"/>
          </barline>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = result.score.document();
    let row = &document.music.measures[0].barlines.as_ref().unwrap()[0];
    assert_eq!(row.marks.as_ref().unwrap().len(), 1);
    let marks = document.appearance.as_ref().unwrap().mark.as_ref().unwrap();
    assert_eq!(marks[0].of, row.id.as_deref().unwrap());
    assert_eq!(
        marks
            .iter()
            .map(|mark| mark.placement.map(mujson_core::schema::Placement::as_str))
            .collect::<Vec<_>>(),
        [Some("above"), Some("below")]
    );
}

#[test]
fn matching_barline_fermatas_keep_their_part_scope() {
    let bar = format!(
        r#"<measure number="1">{HEADER}
          <note><rest measure="yes"/><duration>48</duration></note>
          <barline location="right"><bar-style>light-heavy</bar-style><fermata/></barline>
        </measure>"#
    );
    let source = format!(
        r#"<score-partwise version="4.0">
          <part-list>
            <score-part id="P1"><part-name>Flute</part-name></score-part>
            <score-part id="P2"><part-name>Oboe</part-name></score-part>
          </part-list>
          <part id="P1">{bar}</part><part id="P2">{bar}</part>
        </score-partwise>"#
    );
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let barlines = result.score.document().music.measures[0]
        .barlines
        .as_ref()
        .unwrap();
    let scopes: Vec<_> = barlines.iter().map(|line| line.scope.as_deref()).collect();
    assert_eq!(scopes, [Some("P1"), Some("P2")]);
}

#[test]
fn reads_an_ornaments_auxiliary_accidentals_and_coalesces_duplicate_ornaments() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><type>whole</type>
            <notations><ornaments><turn/><accidental-mark placement="above">natural</accidental-mark>
              <accidental-mark placement="below">sharp</accidental-mark>
              <trill-mark/><trill-mark/>
            </ornaments></notations></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let text = String::from_utf8(write(&result.score)).unwrap();
    assert!(text.contains(r#""turn": {"lower_accidental": "sharp", "accidental": "natural"}"#));
    assert!(result
        .source_notices
        .iter()
        .any(|row| row.code == "DUPLICATE_MUSICXML_MARK"));
}

#[test]
fn uses_route_adjacent_short_bars_for_numbering() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><rest/><duration>36</duration><type>half</type><dot/></note>
          <barline location="right"><repeat direction="backward"/></barline>
        </measure>
        <measure number="2"><note><rest/><duration>12</duration><type>quarter</type></note></measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let bars = &imported.score.document().music.measures;
    assert_eq!(bars[0].length.as_deref(), Some("3"));
    assert_eq!(bars[0].align, None);
    assert_eq!(bars[1].length.as_deref(), Some("1"));
    assert_eq!(
        bars[1]
            .align
            .map(mujson_core::schema::MeasureAlignment::as_str),
        Some("right")
    );
    assert_eq!(bars[1].numbered, Some(true));
    assert!(imported
        .source_notices
        .iter()
        .any(|notice| notice.code == "IMPLIED_REPEAT_START"));
}

#[test]
fn the_label_of_a_measure_is_written_where_it_is_not_its_number() {
    let rest = r#"<note><rest measure="yes"/><duration>48</duration></note>"#;
    let bars = [
        r#"number="0" implicit="yes""#,
        r#"number="1""#,
        r#"number="X1""#,
        r#"number="2" text="A""#,
        r#"number="2a""#,
        r#"number="X2" implicit="yes" text="B""#,
        r#"number="4""#,
    ];
    let measures: String = (bars.iter().enumerate())
        .map(|(index, head)| {
            let header = if index == 0 { HEADER } else { "" };
            format!("<measure {head}>{header}{rest}</measure>")
        })
        .collect();
    let imported = import_musicxml_bytes(partwise(&measures).as_bytes()).unwrap();
    let document = imported.score.document();
    let numbered: Vec<_> = (document.music.measures.iter())
        .map(|bar| bar.numbered)
        .collect();
    let no = Some(false);
    assert_eq!(numbered, [no, None, no, None, None, no, None]);
    let rows = document.appearance.as_ref().unwrap().measure.as_ref();
    let labels: Vec<_> = (rows.unwrap().iter())
        .map(|row| (&*row.of, row.text.as_deref().unwrap()))
        .collect();
    assert_eq!(labels, [("xml-m4", "A"), ("xml-m5", "2a")]);
}

#[test]
fn a_number_printed_at_an_uncounted_measure_stays_printed() {
    let full = r#"<note><rest measure="yes"/><duration>48</duration></note>"#;
    let short = r#"<note><rest/><duration>12</duration><type>quarter</type></note>"#;
    let imported = import_musicxml_bytes(
        partwise(&format!(
            r#"<measure number="5">{HEADER}{short}</measure>
            <measure number="6">{full}</measure>
            <measure number="6">{full}</measure>
            <measure number="7">{full}</measure>"#
        ))
        .as_bytes(),
    )
    .unwrap();
    let document = imported.score.document();
    let bars: Vec<_> = (document.music.measures.iter())
        .map(|bar| (bar.number_from, bar.numbered))
        .collect();
    let plain = (None, None);
    assert_eq!(
        bars,
        [(Some(5), Some(true)), plain, (None, Some(false)), plain]
    );
    let rows = document.appearance.as_ref().unwrap().measure.as_ref();
    let labels: Vec<_> = (rows.unwrap().iter())
        .map(|row| (&*row.of, row.text.as_deref().unwrap()))
        .collect();
    assert_eq!(labels, [("xml-m3", "${auto}")]);
}

#[test]
fn the_opus_of_a_work_is_left_out_with_a_notice() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}<note><rest measure="yes"/><duration>48</duration></note></measure>"#
    ))
    .replace("</work>", r#"<opus xmlns:xlink="http://www.w3.org/1999/xlink" xlink:href="op.xml"/></work>"#);
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let notice = (imported.source_notices.iter())
        .find(|notice| notice.code == "IGNORED_MUSICXML_SEMANTICS")
        .unwrap();
    assert!(notice.message.contains("work/opus"), "{}", notice.message);
}

#[test]
fn leaves_a_source_ordinal_for_sound_and_keeps_mixed_dynamic_ink() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction placement="above"><direction-type><words>Andante</words></direction-type><sound tempo="76"/></direction>
          <direction placement="below"><direction-type><dynamics><p/><other-dynamics> dolce</other-dynamics></dynamics></direction-type></direction>
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let dynamic = &imported.score.document().music.measures[0]
        .directions
        .as_ref()
        .unwrap()
        .dynamic
        .as_ref()
        .unwrap()[0];
    assert_eq!(dynamic.id.as_deref(), Some("P1-direction3"));
    assert_eq!(dynamic.value.as_deref(), Some("p"));
    assert_eq!(dynamic.text.as_deref(), Some("${auto} dolce"));
    assert!(imported
        .source_notices
        .iter()
        .any(|notice| notice.code == "MUSICXML_DYNAMIC_TEXT_RETAINED"));
}

#[test]
fn restores_exact_duration_of_a_complete_printed_tuplet() {
    let source = partwise(
        r#"<measure number="1">
          <attributes><divisions>1024</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
          <note><rest/><duration>683</duration><type>quarter</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><notations><tuplet type="start"/></notations></note>
          <note><rest/><duration>682</duration><type>quarter</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification></note>
          <note><rest/><duration>683</duration><type>quarter</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><notations><tuplet type="stop"/></notations></note>
        </measure>"#,
    );
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let canonical = String::from_utf8(write(&imported.score)).unwrap();
    assert!(canonical.contains(r#""tuplet": "3:2""#));
    assert_eq!(
        mujson_core::interop::measure_timings(&imported.score)[0]
            .length
            .to_string(),
        "2"
    );
    let incomplete = source.replace("<tuplet type=\"stop\"/>", "");
    assert!(import_musicxml_bytes(incomplete.as_bytes()).is_err());
}

#[test]
fn attaches_bar_end_graces_only_when_the_next_host_is_proved() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><rest measure="yes"/><duration>48</duration></note>
          <note><grace/><pitch><step>D</step><octave>4</octave></pitch><type>eighth</type>
            <notations><slur type="start" number="1"/></notations></note>
        </measure>
        <measure number="2"><note><pitch><step>C</step><octave>4</octave></pitch>
          <duration>48</duration><type>whole</type>
          <notations><slur type="stop" number="1"/></notations></note></measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let canonical = String::from_utf8(write(&result.score)).unwrap();
    assert!(canonical.contains("\"graces\""));
    assert!(!canonical.contains("\"tail_graces\""));
    assert!(result
        .source_notices
        .iter()
        .any(|row| row.code == "SOURCE_REPAIRED"));
    let unpaired = source.replace("<slur type=\"stop\" number=\"1\"/>", "");
    assert_eq!(
        import_musicxml_bytes(unpaired.as_bytes())
            .unwrap_err()
            .code(),
        "UNSUPPORTED_MUSICXML_GRACE_ATTACHMENT"
    );
}

#[test]
fn fine_uses_the_first_arrival_after_the_return() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><rest measure="yes"/><duration>48</duration></note>
          <direction><direction-type><words>Fine</words></direction-type><sound fine="yes"/></direction>
          <barline location="right"><repeat direction="backward"/></barline>
        </measure>
        <measure number="2">
          <note><rest measure="yes"/><duration>48</duration></note>
          <direction><direction-type><words>D.C.</words></direction-type><sound dacapo="yes"/></direction>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let routes = imported.score.document().music.routes.as_ref().unwrap();
    let fine = &routes.jump.as_ref().unwrap()[0];
    assert_eq!(fine.times.as_deref(), Some(&[3][..]));
    assert_eq!(fine.text.as_deref(), Some("Fine"));
}

#[test]
fn keeps_coincident_numbered_lyrics_on_their_authored_sides() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration>
            <voice>upper</voice><type>whole</type><lyric number="verse" placement="above"><text>sun</text></lyric></note>
          <backup><duration>48</duration></backup>
          <note><pitch><step>E</step><octave>4</octave></pitch><duration>48</duration>
            <voice>lower</voice><type>whole</type><lyric number="verse" placement="below"><text>rain</text></lyric></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let bytes = write(&imported.score);
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.contains(r#""note_id": "P1-n1", "text": "sun""#));
    assert!(text.contains(r#""note_id": "P1-n2", "text": "rain""#));
    assert!(imported
        .source_notices
        .iter()
        .any(|notice| notice.code == "MUSICXML_PARALLEL_LYRIC_LINES"));
    assert_eq!(write(&read(&bytes).unwrap().score), bytes);
}

#[test]
fn a_printed_fermata_on_a_removed_rest_needs_a_host() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note print-object="no"><rest/><duration>24</duration><type>half</type>
            <notations><fermata type="upright"/></notations></note>
          <note><rest/><duration>24</duration><type>half</type></note>
        </measure>"#
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "UNSUPPORTED_HIDDEN_REST_MARK");
}

#[test]
fn same_cut_before_grace_can_start_a_slur_to_another_voice() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="finish"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><voice>1</voice><type>whole</type>
            <notations><slur type="stop"/></notations></note>
          <backup><duration>48</duration></backup>
          <note id="grace"><grace/><pitch><step>E</step><octave>4</octave></pitch>
            <voice>2</voice><type>eighth</type><notations><slur type="start"/></notations></note>
          <note><pitch><step>G</step><octave>4</octave></pitch>
            <duration>48</duration><voice>2</voice><type>whole</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let spans = result.score.document().music.spans.as_ref().unwrap();
    let slur = &spans.slur.as_ref().unwrap()[0];
    assert_eq!((&*slur.from, &*slur.to), ("grace", "finish"));
}

#[test]
fn removed_voice_reserves_its_source_ordinal() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note print-object="no"><rest measure="yes"/><duration>48</duration><voice>1</voice></note>
          <backup><duration>48</duration></backup>
          <note><pitch><step>G</step><octave>4</octave></pitch>
            <duration>48</duration><voice>2</voice><type>whole</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let voices = &result.score.document().music.parts[0].voices;
    assert_eq!(voices.len(), 1);
    assert_eq!(voices[0].id.as_deref(), Some("P1-v2"));
}

#[test]
fn lyric_emphasis_is_written_on_the_syllable_style() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type>
            <lyric><text font-style="italic">Word</text></lyric></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = result.score.document();
    let style = &document
        .appearance
        .as_ref()
        .unwrap()
        .lyric
        .as_ref()
        .unwrap()[0];
    assert_eq!(
        style.font.as_ref().unwrap().style.as_deref(),
        Some("italic")
    );
    let canonical = String::from_utf8(write(&result.score)).unwrap();
    assert!(canonical.contains(r#""text": "Word""#));
}

#[test]
fn print_heights_pin_only_the_direction_that_moves() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction placement="above" id="words"><direction-type>
            <words default-y="10">legato</words></direction-type></direction>
          <direction placement="above" id="level"><direction-type>
            <dynamics default-y="20"><p/></dynamics></direction-type></direction>
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = result.score.document().appearance.as_ref().unwrap();
    let pins: Vec<_> = appearance
        .direction
        .iter()
        .flatten()
        .filter_map(|row| row.order.map(|rank| (row.of.as_str(), rank)))
        .collect();
    assert_eq!(pins, [("level", 2)]);
}

#[test]
fn note_type_size_and_breath_glyph_are_independent_print_claims() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="note"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type size="cue">whole</type>
            <notations><articulations><breath-mark>tick</breath-mark></articulations></notations>
          </note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = result.score.document().appearance.as_ref().unwrap();
    assert_eq!(
        appearance.event.as_ref().unwrap()[0]
            .size
            .map(mujson_core::schema::NotationSize::as_str),
        Some("cue")
    );
    let mark = &appearance.mark.as_ref().unwrap()[0];
    assert_eq!(
        (mark.of.as_str(), mark.smufl.as_deref()),
        ("note", Some("breathMarkTick"))
    );
}

#[test]
fn hidden_primary_beam_endpoint_leaves_surviving_notes_unbeamed() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch>
            <duration>6</duration><type>eighth</type><beam number="1">begin</beam></note>
          <note id="middle"><pitch><step>D</step><octave>4</octave></pitch>
            <duration>6</duration><type>eighth</type><beam number="1">continue</beam></note>
          <note print-object="no"><cue/><pitch><step>E</step><octave>4</octave></pitch>
            <duration>6</duration><type>eighth</type><beam number="1">end</beam></note>
          <note><rest/><duration>24</duration><type>half</type></note>
          <note><rest/><duration>6</duration><type>eighth</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = result.score.document().appearance.as_ref().unwrap();
    assert!(appearance
        .beam
        .iter()
        .flatten()
        .any(|row| row.of == "middle" && row.depth == Some(0)));
    assert!(result
        .source_notices
        .iter()
        .any(|row| row.code == "MUSICXML_BEAM_ENDPOINT_LOSS"));
}

#[test]
fn explicit_fine_pass_counts_exclude_skipped_ending_arrivals() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <barline location="left"><repeat direction="forward"/></barline>
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>
        <measure number="2">
          <barline location="left"><ending number="1" type="start"/></barline>
          <note><rest measure="yes"/><duration>48</duration></note>
          <barline location="right"><ending number="1" type="stop"/><repeat direction="backward"/></barline>
        </measure>
        <measure number="3">
          <barline location="left"><ending number="2" type="start"/></barline>
          <note><rest measure="yes"/><duration>48</duration></note>
          <direction><direction-type><words>Fine</words></direction-type><sound fine="yes" time-only="2"/></direction>
          <barline location="right"><ending number="2" type="stop"/></barline>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let route = imported.score.routes().printed();
    assert_eq!(
        route
            .jump_arrivals()
            .next()
            .unwrap()
            .arrivals
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [1]
    );
    let jumps = imported
        .score
        .document()
        .music
        .routes
        .as_ref()
        .unwrap()
        .jump
        .as_ref()
        .unwrap();
    assert_eq!(jumps[0].times, None);
    let unreachable = source.replace("time-only=\"2\"", "time-only=\"3\"");
    let refusal = import_musicxml_bytes(unreachable.as_bytes()).unwrap_err();
    assert_eq!(refusal.code(), "UNVERIFIED_MUSICXML_ROUTE_EXIT");
    assert!(refusal.diagnostics[0].location.is_some());
}

#[test]
fn equal_numbered_staff_keys_widen_to_the_score() {
    let source = partwise(&format!(
        r#"<measure number="1">{}
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#,
        HEADER.replace("</attributes>", "<staves>2</staves><key number=\"1\"><fifths>1</fifths></key><key number=\"2\"><fifths>1</fifths></key></attributes>")
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let keys = imported.score.document().music.measures[0]
        .context
        .as_ref()
        .unwrap()
        .key
        .as_ref()
        .unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].scope, None);
    assert_eq!(keys[0].key, ["F#"]);
}

#[test]
fn out_of_range_transpose_reports_a_located_refusal() {
    let source = partwise(&format!(
        r#"<measure number="1">{}
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#,
        HEADER.replace(
            "</attributes>",
            "<transpose><diatonic>0</diatonic><chromatic>127</chromatic></transpose></attributes>"
        )
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "INVALID_MUSICXML_TRANSPOSE");
    assert!(error.diagnostics[0].location.is_some());
}

#[test]
fn notes_after_backup_use_transposition_at_their_written_cut() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note id="first"><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><voice>1</voice><type>half</type></note>
          <attributes><transpose><diatonic>1</diatonic><chromatic>2</chromatic></transpose></attributes>
          <note id="later"><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><voice>1</voice><type>half</type></note>
          <backup><duration>48</duration></backup>
          <note id="backup"><pitch><step>E</step><octave>4</octave></pitch><duration>24</duration><voice>2</voice><type>half</type></note>
          <note id="after"><pitch><step>E</step><octave>4</octave></pitch><duration>24</duration><voice>2</voice><type>half</type></note>
        </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let bar = &imported.score.document().music.measures[0];
    let voices = &bar.voices.as_ref().unwrap().0;
    let pitches: Vec<_> = voices
        .iter()
        .flat_map(|(_, voice)| voice)
        .map(|item| match item {
            mujson_core::schema::Item::Note(note) => note.note.as_str(),
            _ => panic!("expected independent notes"),
        })
        .collect();
    assert_eq!(pitches, ["C4", "D4", "E4", "F#4"]);
}

#[test]
fn refuses_non_multi_rest_measure_style_at_the_source_element() {
    for tag in ["measure-repeat", "beat-repeat", "slash"] {
        let header = HEADER.replace(
            "</attributes>",
            &format!("<measure-style><{tag} type=\"start\"/></measure-style></attributes>"),
        );
        let source = partwise(&format!(
            r#"<measure number="1">{header}
            <note><rest measure="yes"/><duration>48</duration></note>
        </measure>"#
        ));
        let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
        assert_eq!(error.code(), "UNSUPPORTED_MUSICXML_MEASURE_STYLE");
        assert!(error.diagnostics[0].location.is_some());
    }
}

#[test]
fn exact_integer_decimal_alterations_import_as_pitch_and_key() {
    let header = HEADER.replace(
        "</attributes>",
        "<key><key-step>B</key-step><key-alter>-1.000</key-alter></key></attributes>",
    );
    let source = partwise(&format!(
        r#"<measure number="1">{header}
        <note><pitch><step>F</step><alter>1.0</alter><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
    </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let bytes = String::from_utf8(write(&imported.score)).unwrap();
    assert!(bytes.contains("\"note\": \"F#4\""));
    assert!(bytes.contains("\"key\": [\"Bb\"]"));
}

#[test]
fn source_head_ids_reserve_staff_voice_and_measure_names() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
      <note id="P1-s1"><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration><type>quarter</type></note>
      <note id="P1-v1"><pitch><step>D</step><octave>4</octave></pitch><duration>12</duration><type>quarter</type></note>
      <note id="xml-m1"><pitch><step>E</step><octave>4</octave></pitch><duration>24</duration><type>half</type></note>
      <barline location="right"><repeat direction="backward"/></barline>
    </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let music = &imported.score.document().music;
    assert_eq!(music.parts[0].staves[0].id.as_deref(), Some("P1-s1-2"));
    assert_eq!(music.parts[0].voices[0].id.as_deref(), Some("P1-v1-2"));
    assert_eq!(music.parts[0].voices[0].staff, "P1-s1-2");
    assert_eq!(music.measures[0].id.as_deref(), Some("xml-m1-2"));
    let bytes = String::from_utf8(write(&imported.score)).unwrap();
    for name in ["P1-s1", "P1-v1", "xml-m1"] {
        assert!(bytes.contains(&format!("\"id\": \"{name}\"")));
    }
}

#[test]
fn merges_identical_chord_heads_and_refuses_conflicting_copies() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
      <note id="held"><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
      <note default-x="3"><chord/><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
      <note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
    </measure>"#
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(imported
        .source_notices
        .iter()
        .any(|row| row.code == "SOURCE_REPAIRED"
            && row.message.contains("same notehead twice")
            && row.location.is_some()));
    let bar = &imported.score.document().music.measures[0];
    let mujson_core::schema::Item::Chord(chord) = &bar.voices.as_ref().unwrap().0[0].1[0] else {
        panic!("expected chord")
    };
    assert_eq!(chord.chord.len(), 2);
    let conflicting = source.replace(
        r#"<note default-x="3"><chord/><pitch><step>C"#,
        "<note color=\"#101010\"><chord/><pitch><step>C",
    );
    let refusal = import_musicxml_bytes(conflicting.as_bytes()).unwrap_err();
    assert_eq!(refusal.code(), "INVALID_MUSICXML_CHORD");
    assert!(refusal.diagnostics[0].location.is_some());
}

#[test]
fn hidden_signs_leave_the_same_score_as_absent_signs() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><type>half</type>START</note>
          <note><pitch><step>D</step><octave>4</octave></pitch><duration>24</duration><type>half</type>STOP</note>
        </measure>"#
    ));
    let read = |start: &str, stop: &str| {
        let xml = source.replace("START", start).replace("STOP", stop);
        write(&import_musicxml_bytes(xml.as_bytes()).unwrap().score)
    };
    let plain = read("", "");
    let start = r#"<notations print-object="no"><slur type="start"/><fermata/>
        <technical><bend/></technical><arpeggiate/></notations>"#;
    let stop = r#"<notations><slur type="stop"/></notations>"#;
    assert_eq!(read(start, stop), plain);
    assert_eq!(
        read(
            r#"<notations><slur type="start"/></notations>"#,
            &stop.replace("<notations>", r#"<notations print-object="no">"#)
        ),
        plain
    );
}

#[test]
fn a_printed_trill_line_can_end_on_a_hidden_note() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>5</octave></pitch><duration>48</duration><voice>1</voice><type>whole</type>
          <notations><ornaments><trill-mark/><wavy-line type="start"/></ornaments></notations></note>
          <backup><duration>48</duration></backup>
          <note print-object="no"><cue/><pitch><step>C</step><octave>5</octave></pitch><duration>24</duration><voice>2</voice><type>half</type></note>
          <note print-object="no"><cue/><pitch><step>D</step><octave>5</octave></pitch><duration>24</duration><voice>2</voice><type>half</type>
          <notations><ornaments><wavy-line type="stop"/></ornaments></notations></note>
        </measure>"#
    ));
    let read = import_musicxml_bytes(source.as_bytes()).unwrap();
    let score = String::from_utf8(write(&read.score)).unwrap();
    assert!(score.contains(r#""line_type": "wavy""#));
}

#[test]
fn hiding_a_written_tie_applies_the_rule_for_playback_ties_alone() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><tie type="start"/><type>half</type>START</note>
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><tie type="stop"/><type>half</type>STOP</note>
        </measure>"#
    ));
    let refusal = |start: &str, stop: &str| {
        let xml = source.replace("START", start).replace("STOP", stop);
        import_musicxml_bytes(xml.as_bytes())
            .unwrap_err()
            .code()
            .to_owned()
    };
    let hidden = r#"<notations print-object="no"><tied type="start"/></notations>"#;
    let printed = r#"<notations><tied type="stop"/></notations>"#;
    assert_eq!(refusal("", ""), "UNSUPPORTED_MUSICXML_TIE_SEMANTICS");
    assert_eq!(refusal(hidden, printed), refusal("", ""));
}

#[test]
fn two_stops_of_one_slur_can_have_different_control_points() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><type>half</type>
          <notations><slur type="start"/></notations></note>
          <note><pitch><step>D</step><octave>4</octave></pitch><duration>24</duration><type>half</type>
          <notations><slur type="stop" bezier-y="10"/><slur type="stop" bezier-y="-8"/></notations></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(result
        .source_notices
        .iter()
        .any(|row| row.code == "SOURCE_REPAIRED"));
}

#[test]
fn an_empty_staff_can_be_hidden_but_a_note_needs_its_staff_lines() {
    let source = partwise(
        r#"<measure number="1"><attributes><divisions>1</divisions>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <staff-details print-object="no"/></attributes>
        <note><rest measure="yes"/><duration>4</duration></note></measure>"#,
    );
    let read = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(read
        .source_notices
        .iter()
        .any(|row| row.code == "IGNORED_HIDDEN_STAFF"));
    let live = source
        .replace(
            r#"<rest measure="yes"/>"#,
            "<pitch><step>C</step><octave>4</octave></pitch>",
        )
        .replace("</duration>", "</duration><type>whole</type>");
    assert_eq!(
        import_musicxml_bytes(live.as_bytes()).unwrap_err().code(),
        "UNSUPPORTED_MUSICXML_PRINT_OBJECT"
    );
}

#[test]
fn hidden_articulations_need_no_printed_copy_in_the_chord() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><type>whole</type>
        <notations><articulations><staccato/></articulations></notations></note>
      <note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>48</duration><type>whole</type>
        <notations print-object="no"><articulations><staccato/></articulations></notations></note>
      <note><chord/><pitch><step>G</step><octave>4</octave></pitch><duration>48</duration><type>whole</type>
        <notations print-object="no"><articulations><staccato/></articulations></notations></note>
    </measure>"#
    ));
    assert!(import_musicxml_bytes(source.as_bytes()).is_ok());
    let wrong = source.replacen("<staccato/>", "<tenuto/>", 1);
    let read = import_musicxml_bytes(wrong.as_bytes()).unwrap();
    assert!(read
        .source_notices
        .iter()
        .any(|notice| notice.code == "IGNORED_HIDDEN_NOTATION"
            && notice.message.contains("staccato signs in part P1 (2)")));
}

#[test]
fn rechecking_appearance_reports_each_route_notice_once() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction placement="above" id="words"><direction-type>
            <words default-y="10">legato</words></direction-type></direction>
          <direction placement="above" id="level"><direction-type>
            <dynamics default-y="20"><p/></dynamics></direction-type></direction>
          <note time-only="2"><pitch><step>C</step><octave>4</octave></pitch>
            <duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    let appearance = result.score.document().appearance.as_ref().unwrap();
    assert!(appearance
        .direction
        .as_ref()
        .unwrap()
        .iter()
        .any(|row| row.order.is_some()));
    assert_eq!(
        result
            .core_notices
            .iter()
            .filter(|row| row.code == "NOTE_TIMES_EXCEED_ROUTE")
            .count(),
        1
    );
    assert!(!result
        .core_notices
        .iter()
        .any(|row| row.code == "NONCANONICAL_INPUT"));
}

#[test]
fn merging_an_identical_chord_head_preserves_its_source_name_and_style() {
    for (first, duplicate) in [("", r#" id="kept""#), (r#" id="kept""#, "")] {
        let source = partwise(&format!(
            r##"<measure number="1">{HEADER}
            <note{first} color="#123456"><pitch><step>C</step><octave>4</octave></pitch>
              <duration>48</duration><type>whole</type></note>
            <note{duplicate} color="#123456"><chord/><pitch><step>C</step><octave>4</octave></pitch>
              <duration>48</duration><type>whole</type></note>
            </measure>"##
        ));
        let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
        let doc = imported.score.document();
        let [mujson_core::schema::Item::Note(note)] =
            doc.music.measures[0].voices.as_ref().unwrap().0[0]
                .1
                .as_slice()
        else {
            panic!("one merged head")
        };
        assert_eq!(note.id.as_deref(), Some("kept"));
        assert_eq!(
            doc.appearance.as_ref().unwrap().event.as_ref().unwrap()[0].of,
            "kept"
        );
    }
}

#[test]
fn two_source_names_on_an_identical_chord_head_are_refused_in_musicxml() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
        <note id="first"><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
        <note id="other"><chord/><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "INVALID_MUSICXML_CHORD");
    assert_eq!(
        error.diagnostics[0].origin,
        mujson_core::DiagnosticOrigin::MusicXml
    );
    assert!(error.diagnostics[0].location.is_some());
}

#[test]
fn after_graces_at_a_transposition_change_use_the_old_pitch_state() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
        <note id="first"><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><type>half</type></note>
        <note id="tail"><grace steal-time-previous="0"/><pitch><step>C</step><octave>4</octave></pitch><type>eighth</type></note>
        <note id="second-tail"><grace/><pitch><step>E</step><octave>4</octave></pitch>
          <tie type="start"/><type>eighth</type><notations><tied type="start"/></notations></note>
        <attributes><transpose><diatonic>1</diatonic><chromatic>2</chromatic></transpose></attributes>
        <note id="later"><pitch><step>D</step><octave>4</octave></pitch><duration>24</duration>
          <tie type="stop"/><type>half</type><notations><tied type="stop"/></notations></note>
        </measure>"#
    ));
    let result = import_musicxml_bytes(source.as_bytes()).unwrap();
    use mujson_core::schema::{Grace, Item};
    let voice = &result.score.document().music.measures[0]
        .voices
        .as_ref()
        .unwrap()
        .0[0]
        .1;
    let [Item::Note(first), Item::Note(later)] = voice.as_slice() else {
        panic!("two main notes")
    };
    let [Grace::Note(tail), Grace::Note(second_tail)] = first.tail_graces.as_deref().unwrap()
    else {
        panic!("two tail graces")
    };
    assert_eq!(
        [
            tail.note.as_str(),
            second_tail.note.as_str(),
            later.note.as_str()
        ],
        ["C4", "E4", "E4"]
    );
    let ties = result
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .tie
        .as_ref()
        .unwrap();
    let [tie] = ties.as_slice() else {
        panic!("one repitched tie")
    };
    assert_eq!(
        (tie.from.as_str(), tie.to.as_str()),
        ("second-tail", "later")
    );
    let written = result
        .score
        .derive(mujson_core::DerivationRule::WrittenPitch)
        .into_iter()
        .map(|row| (row.address.name.unwrap(), row.value))
        .collect::<std::collections::BTreeMap<_, _>>();
    for (id, pitch) in [("tail", "C4"), ("second-tail", "E4"), ("later", "D4")] {
        assert_eq!(written[id], pitch);
    }
}

#[test]
fn guitar_technique_spans_use_authored_ids_and_reserve_generated_names() {
    for (tag, id, expected) in [
        ("hammer-on", "", "P1-hammer-on1-2"),
        ("hammer-on", r#" id="hammer""#, "hammer"),
        ("pull-off", r#" id="pull""#, "pull"),
    ] {
        let source = partwise(&format!(
            r##"<measure number="1">{HEADER}
            <note id="P1-hammer-on1"><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><type>half</type>
              <notations><technical><{tag}{id} type="start" color="#123456">H</{tag}></technical></notations></note>
            <note><pitch><step>D</step><octave>4</octave></pitch><duration>24</duration><type>half</type>
              <notations><technical><{tag} type="stop"/></technical></notations></note>
            </measure>"##
        ));
        let result = import_musicxml_bytes(source.as_bytes()).unwrap();
        let doc = result.score.document();
        let spans = doc.music.spans.as_ref().unwrap();
        let actual = if tag == "hammer-on" {
            spans.hammer_on.as_ref().unwrap()[0].id.as_deref()
        } else {
            spans.pull_off.as_ref().unwrap()[0].id.as_deref()
        };
        assert_eq!(actual, Some(expected));
        assert_eq!(
            doc.appearance.as_ref().unwrap().span.as_ref().unwrap()[0].of,
            expected
        );
    }
}

#[test]
fn a_label_of_a_hammer_on_or_pull_off_is_kept_where_it_is_not_the_usual_one() {
    for (tag, text, label) in [
        ("hammer-on", "H", None),
        ("hammer-on", "", None),
        ("hammer-on", "T", Some("T")),
        ("pull-off", "P", None),
        ("pull-off", "H", Some("H")),
    ] {
        let source = partwise(&format!(
            r#"<measure number="1">{HEADER}
            <note><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><type>half</type>
              <notations><technical><{tag} type="start">{text}</{tag}></technical></notations></note>
            <note><pitch><step>D</step><octave>4</octave></pitch><duration>24</duration><type>half</type>
              <notations><technical><{tag} type="stop"/></technical></notations></note>
            </measure>"#
        ));
        let result = import_musicxml_bytes(source.as_bytes()).unwrap();
        let appearance = result.score.document().appearance.as_ref();
        let row = appearance.and_then(|appearance| appearance.span.as_ref()?.first());
        assert_eq!(
            row.and_then(|row| row.text.as_deref()),
            label,
            "{tag} {text}"
        );
    }
}

#[test]
fn structural_count_budgets_are_classified_as_resource_limits() {
    let parts: String = (0..257)
        .map(|id| format!(r#"<score-part id="P{id}"><part-name>Flute</part-name></score-part>"#))
        .collect();
    for source in [
        format!("<score-partwise><part-list>{parts}</part-list></score-partwise>"),
        partwise(&"<measure/>".repeat(16_385)),
        partwise(&format!(
            r#"<measure number="1">{}</measure>"#,
            HEADER.replace("</attributes>", "<staves>257</staves></attributes>")
        )),
    ] {
        let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
        assert_eq!(error.code(), "RESOURCE_LIMIT");
        assert_eq!(
            error.diagnostics[0].category(),
            Some(mujson_core::DiagnosticCategory::ResourceLimit)
        );
        assert!(error.diagnostics[0].location.is_some());
    }
}

#[test]
fn invalid_source_pitch_is_reported_at_the_pitch_element() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
        <note><pitch><step>H</step><octave>4</octave></pitch><duration>48</duration><type>whole</type></note>
        </measure>"#
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(error.code(), "INVALID_MUSICXML_PITCH");
    assert_eq!(
        error.diagnostics[0].origin,
        mujson_core::DiagnosticOrigin::MusicXml
    );
    assert!(error.diagnostics[0].location.is_some());
}

/// The pointer leads into the made score, and the location into the source that the origin names.
#[test]
fn each_place_of_a_refusal_has_a_pointer_into_the_score_and_a_location_in_the_source() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
        <note><pitch><step>C</step><octave>4</octave></pitch><duration>24</duration><tie type="start"/><type>half</type><notations><tied type="start"/></notations></note>
        <note><rest/><duration>24</duration><type>half</type></note>
        </measure>
        <measure number="2">
        <note><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration><tie type="stop"/><type>whole</type><notations><tied type="stop"/></notations></note>
        </measure>"#
    ));
    let error = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    let row = &error.diagnostics[0];
    assert_eq!(row.origin, mujson_core::DiagnosticOrigin::MusicXml);
    let line = |location: Option<(usize, usize)>| {
        let (line, column) = location.unwrap();
        &source.lines().nth(line - 1).unwrap()[column - 1..]
    };
    assert!(
        line(row.location).starts_with("<tied type=\"start\""),
        "{row:?}"
    );
    let related: Vec<_> = row.related.iter().map(|place| &place.pointer).collect();
    assert_eq!(related.len(), 2);
    for (pointer, measure) in related.iter().zip(["0", "1"]) {
        assert!(pointer.starts_with(&format!("/music/measures/{measure}/voices/")));
    }
    assert!(row
        .related
        .iter()
        .all(|place| line(place.location).starts_with("<note>")));

    // Where the place in the source is not known, the text says where the pointer leads.
    let mut made = row.clone();
    made.related[1].location = None;
    let shown = made.display("song.musicxml").to_string();
    let shown: Vec<_> = shown.lines().collect();
    assert!(shown[1].starts_with("  --> song.musicxml:"));
    assert!(shown[3].starts_with("    --> song.musicxml:"));
    assert!(shown[5].starts_with("    --> (the score made from it) /music/measures/1/"));
}

#[test]
fn locates_a_core_span_refusal_in_the_source_direction() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <direction><direction-type><octave-shift type="down" number="1"/></direction-type></direction>
          <note><rest measure="yes"/><duration>48</duration></note>
        </measure>
        <measure number="2">
          <direction><direction-type><octave-shift type="down" number="2"/></direction-type></direction>
          <note><rest measure="yes"/><duration>48</duration></note>
          <direction><direction-type><octave-shift type="stop" number="1"/></direction-type></direction>
          <direction><direction-type><octave-shift type="stop" number="2"/></direction-type></direction>
        </measure>"#
    ));
    let start = source
        .find("<octave-shift type=\"down\" number=\"2\"")
        .unwrap();
    let location = (
        source[..start].lines().count(),
        source[..start].lines().last().unwrap().len() + 1,
    );
    let mut member = Vec::new();
    let mut directory = Vec::new();
    const SCORE: &str = "score.xml";
    const MANIFEST: &[u8] =
        b"<container><rootfiles><rootfile full-path='score.xml'/></rootfiles></container>";
    for (name, body) in [
        ("META-INF/container.xml", MANIFEST),
        (SCORE, source.as_bytes()),
    ] {
        let offset = u32::try_from(member.len()).unwrap().to_le_bytes();
        let size = u32::try_from(body.len()).unwrap().to_le_bytes();
        let name_len = u16::try_from(name.len()).unwrap().to_le_bytes();
        let crc = !body.iter().fold(u32::MAX, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| {
                (crc >> 1) ^ (0xedb8_8320 * (crc & 1))
            })
        });
        let mut header = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        header.extend_from_slice(&crc.to_le_bytes());
        header.extend_from_slice(&size);
        header.extend_from_slice(&size);
        header.extend_from_slice(&name_len);
        header.extend_from_slice(&[0; 2]);

        member.extend_from_slice(b"PK\x03\x04");
        member.extend_from_slice(&header);
        member.extend_from_slice(name.as_bytes());
        member.extend_from_slice(body);

        directory.extend_from_slice(b"PK\x01\x02");
        directory.extend_from_slice(&[20, 0]);
        directory.extend_from_slice(&header);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&offset);
        directory.extend_from_slice(name.as_bytes());
    }
    let dir_size = u32::try_from(directory.len()).unwrap().to_le_bytes();
    let dir_offset = u32::try_from(member.len()).unwrap().to_le_bytes();
    member.extend(directory);
    member.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00\x02\x00\x02\x00");
    member.extend_from_slice(&dir_size);
    member.extend_from_slice(&dir_offset);
    member.extend_from_slice(&[0; 2]);

    for (bytes, origin) in [
        (source.as_bytes(), mujson_core::DiagnosticOrigin::MusicXml),
        (
            member.as_slice(),
            mujson_core::DiagnosticOrigin::Mxl {
                member: Some(SCORE.into()),
            },
        ),
    ] {
        let error = import_musicxml_bytes(bytes).unwrap_err();
        let row = error
            .diagnostics
            .iter()
            .find(|row| row.code == "OVERLAPPING_OCTAVE_LINES")
            .unwrap_or_else(|| panic!("{error:?}"));
        assert_eq!(row.pointer, "/music/spans/octave_line/1");
        assert_eq!(row.location, Some(location));
        assert_eq!(row.origin, origin);
    }
}

/// The first part's lyric lines as texts, words separated by spaces and
/// syllables by hyphens, with the notices of an import.
fn lyric_lines(notes: &str) -> (Vec<String>, Vec<&'static str>) {
    let (lines, codes, _) = imported_lyrics(notes);
    (lines, codes)
}

/// The same with the number of measures played.
fn imported_lyrics(notes: &str) -> (Vec<String>, Vec<&'static str>, usize) {
    // A second part: in the score of one part, cue notes are played.
    let measure = format!(r#"<measure number="1">{HEADER}{notes}</measure>"#);
    let rest = r#"<note><rest measure="yes"/><duration>48</duration></note>"#;
    let second = format!(r#"</part><part id="P2"><measure number="1">{HEADER}{rest}</measure>"#);
    let source = partwise(&format!("{measure}{second}")).replace(
        "</part-list>",
        r#"<score-part id="P2"><part-name>Piano</part-name></score-part></part-list>"#,
    );
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let lines = imported
        .score
        .document()
        .lyrics
        .iter()
        .flat_map(|table| &table.0[0].1);
    let lines = lines.map(|line| {
        let words = line.words.iter().map(|word| {
            let syllables: Vec<_> = word.0.iter().map(|row| row.text.as_str()).collect();
            syllables.join("-")
        });
        words.collect::<Vec<_>>().join(" ")
    });
    let mut codes: Vec<_> = imported.source_notices.iter().map(|row| row.code).collect();
    codes.retain(|code| code.contains("LYRIC"));
    let visits = imported.score.routes().printed().visits().len();
    (lines.collect(), codes, visits)
}

/// A quarter note with syllables given as (line, syllabic, text).
fn syllables(cue: bool, voice: u8, rows: &[(u8, &str, &str)]) -> String {
    let lyrics: String = rows
        .iter()
        .map(|(line, part, text)| {
            format!(
                r#"<lyric number="{line}"><syllabic>{part}</syllabic><text>{text}</text></lyric>"#
            )
        })
        .collect();
    let cue = if cue { "<cue/>" } else { "" };
    format!(
        "<note>{cue}<pitch><step>C</step><octave>5</octave></pitch><duration>12</duration>\
         <voice>{voice}</voice><type>quarter</type>{lyrics}</note>"
    )
}

#[test]
fn words_under_cue_notes_are_kept_in_their_line() {
    let back = "<backup><duration>12</duration></backup>";
    let rest = syllables(false, 1, &[]).repeat(2);
    // The second verse goes from a note to a cue note, in one word.
    let first = syllables(false, 1, &[(1, "begin", "Glo"), (2, "begin", "Gna")]);
    let second = syllables(false, 1, &[(1, "end", "ry")]);
    let cue = syllables(true, 2, &[(2, "end", "de")]);
    assert_eq!(
        lyric_lines(&format!("{first}{second}{back}{cue}{rest}")),
        (vec!["Glo-ry".into(), "Gna-de".into()], vec![])
    );
    // Both notes of a moment end the word: the sounding one comes first.
    let both = syllables(false, 1, &[(1, "end", "ry"), (2, "end", "de")]);
    assert_eq!(
        lyric_lines(&format!("{first}{both}{back}{cue}{rest}")),
        (
            vec!["Glo-ry".into(), "Gna-de de".into()],
            vec!["MUSICXML_CUE_LYRIC_DIVIDED"]
        )
    );
}

#[test]
fn a_line_only_under_cue_notes_is_kept_and_makes_no_verse() {
    let back = "<backup><duration>12</duration></backup>";
    let first = syllables(false, 1, &[(1, "single", "Oh")]);
    let cue = syllables(true, 2, &[(2, "single", "Ah")]);
    let rest = syllables(false, 1, &[]).repeat(3);
    let (lines, codes, visits) = imported_lyrics(&format!("{first}{back}{cue}{rest}"));
    assert_eq!(lines, ["Oh", "Ah"]);
    assert!(codes.is_empty());
    assert_eq!(visits, 1);
}

/// One part whose measures hold a whole note with the given syllables, as
/// (line, language, text); the notices about sparse lyric lines.
fn sparse_lines(barline: &str, measures: &[&[(u8, &str, &str)]]) -> Vec<mujson_core::Diagnostic> {
    let measures: String = measures
        .iter()
        .enumerate()
        .map(|(i, rows)| {
            let header = if i == 0 { HEADER } else { "" };
            let end = if i + 1 == measures.len() { barline } else { "" };
            let lyrics: String = rows
                .iter()
                .map(|(line, language, text)| {
                    format!(
                        r#"<lyric number="{line}"><syllabic>single</syllabic><text xml:lang="{language}">{text}</text></lyric>"#
                    )
                })
                .collect();
            format!(
                "<measure number=\"{}\">{header}\n<note><pitch><step>C</step><octave>5</octave></pitch>\
                 <duration>48</duration><voice>1</voice><type>whole</type>{lyrics}</note>{end}</measure>",
                i + 1
            )
        })
        .collect();
    let imported = import_musicxml_bytes(partwise(&measures).as_bytes()).unwrap();
    let mut notices = imported.source_notices;
    notices.retain(|row| row.code == "MUSICXML_SPARSE_LYRIC_LINE");
    notices
}

const ONE: &[(u8, &str, &str)] = &[(1, "de", "la")];
const TWO: &[(u8, &str, &str)] = &[(1, "de", "la"), (2, "de", "lo")];

#[test]
fn a_lyric_line_with_few_words_that_makes_the_score_repeat_is_reported() {
    let notices = sparse_lines("", &[ONE, TWO, ONE, &[]]);
    let [notice] = &notices[..] else {
        panic!("one notice: {notices:?}");
    };
    assert_eq!(notice.severity, mujson_core::Severity::Warning);
    assert_eq!(notice.pointer, "/lyrics/P1/1");
    assert!(notice.location.is_some());
    assert_eq!(
        notice.message,
        "Lyric line 2 has words in 1 measure (from note P1-n2), the longest line of its language \
         in 3, and makes measures 1 to 3 play 2 times; check whether it is a verse"
    );
    // It adds a round to those of two real verses.
    let three = &[(1, "de", "la"), (2, "de", "lo"), (3, "de", "li")];
    let notices = sparse_lines("", &[TWO, three, TWO]);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].message.contains("line 3") && notices[0].message.contains("play 3 times"));
}

#[test]
fn a_lyric_line_with_words_in_half_the_measures_is_a_verse() {
    assert!(sparse_lines("", &[ONE, TWO, TWO, ONE]).is_empty());
}

#[test]
fn a_short_lyric_line_that_adds_no_round_is_not_reported() {
    // A text that only goes on in the second line makes no verses.
    let second = &[(2, "de", "lo")];
    assert!(sparse_lines("", &[ONE, ONE, ONE, second]).is_empty());
    // A written repeat gives its own rounds.
    let repeat = r#"<barline location="right"><repeat direction="backward" times="2"/></barline>"#;
    assert!(sparse_lines(repeat, &[ONE, TWO, ONE]).is_empty());
    // The other language has two whole verses.
    let french = &[(1, "de", "la"), (3, "fr", "là"), (4, "fr", "où")];
    let both = &[
        (1, "de", "la"),
        (2, "de", "lo"),
        (3, "fr", "là"),
        (4, "fr", "où"),
    ];
    assert!(sparse_lines("", &[french, both, french]).is_empty());
}

/// Four quarters; each pair of attributes makes a slur from the first to the last note.
fn slurs<const N: usize>(copies: [(&str, &str); N]) -> String {
    let marks = |kind: &str| -> String {
        (1..)
            .zip(copies)
            .map(|(number, (id, look))| {
                let id = if kind == "start" { id } else { "" };
                format!(r#"<slur type="{kind}" number="{number}" {id} {look}/>"#)
            })
            .collect()
    };
    let note = |marks: &str| {
        format!(
            "<note><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration>\
             <type>quarter</type><notations>{marks}</notations></note>"
        )
    };
    let (start, stop, plain) = (note(&marks("start")), note(&marks("stop")), note(""));
    partwise(&format!(
        "<measure number=\"1\">{HEADER}{start}\n{plain}{plain}{stop}</measure>"
    ))
}

#[test]
fn a_slur_written_twice_is_merged_and_keeps_a_source_name() {
    let red = "color=\"#FF0000\"";
    for (copies, name) in [
        ([(r#"id="kept""#, red), ("", red)], Some("kept")),
        ([("", red), (r#"id="kept""#, red)], Some("kept")),
        ([(r#"id="kept""#, ""), ("", "")], Some("kept")),
        (
            [(r#"id="twice""#, red), (r#"id="twice""#, red)],
            Some("twice"),
        ),
        ([("", ""), ("", "")], None),
    ] {
        let imported = import_musicxml_bytes(slurs(copies).as_bytes()).unwrap();
        let document = imported.score.document();
        let [slur] = document
            .music
            .spans
            .as_ref()
            .unwrap()
            .slur
            .as_deref()
            .unwrap()
        else {
            panic!("one slur")
        };
        if name.is_some() {
            assert_eq!(slur.id.as_deref(), name);
        }
        let styles = document
            .appearance
            .iter()
            .flat_map(|a| a.span.iter().flatten());
        let styled: Vec<_> = styles.map(|row| row.of.as_str()).collect();
        if copies[0].1.is_empty() {
            assert!(styled.is_empty());
        } else {
            assert_eq!(styled, [slur.id.as_deref().unwrap()]);
        }
        let notices: Vec<_> = imported
            .source_notices
            .iter()
            .filter(|row| row.code == "SOURCE_REPAIRED")
            .collect();
        let [notice] = notices.as_slice() else {
            panic!("one notice")
        };
        assert!(notice.location.is_some());
    }
}

#[test]
fn slurs_that_differ_are_both_kept() {
    for looks in [
        ["placement=\"above\"", "placement=\"below\""],
        ["", "line-type=\"dashed\""],
        ["color=\"#FF0000\"", "color=\"#00FF00\""],
    ] {
        let source = slurs(looks.map(|look| ("", look)));
        let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
        let document = imported.score.document();
        let spans = document.music.spans.as_ref().unwrap();
        assert_eq!(spans.slur.as_ref().unwrap().len(), 2);
        // A side that the source leaves open stays open.
        let sides = |look: &&str| look.contains("placement") || look.contains("orientation");
        let styles = document.appearance.iter().flat_map(|a| &a.span).flatten();
        assert_eq!(
            styles.filter(|row| row.placement.is_some()).count(),
            looks.iter().filter(|look| sides(look)).count()
        );
    }
    // Two source names: neither can be given up, and the format takes one slur.
    let source = slurs([(r#"id="one""#, ""), (r#"id="two""#, "")]);
    let refusal = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(refusal.code(), "DUPLICATE_SPAN");
    assert!(refusal.diagnostics[0].location.is_some());
}

/// The sides of the slurs that are kept, and the notices about them.
fn slur_sides<const N: usize>(looks: [&str; N]) -> (Vec<Option<Placement>>, Vec<String>) {
    let source = slurs(looks.map(|look| ("", look)));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = imported.score.document();
    let slurs = document
        .music
        .spans
        .as_ref()
        .unwrap()
        .slur
        .as_ref()
        .unwrap();
    let styles: Vec<_> = document
        .appearance
        .iter()
        .flat_map(|a| &a.span)
        .flatten()
        .collect();
    let side = |slur: &Slur| {
        let style = styles.iter().find(|row| Some(&row.of) == slur.id.as_ref());
        style.and_then(|row| row.placement)
    };
    let mut sides: Vec<_> = slurs.iter().map(side).collect();
    sides.sort();
    let notices = imported.source_notices.into_iter();
    let notices = notices.filter(|row| row.code == "SOURCE_REPAIRED");
    (sides, notices.map(|row| row.message).collect())
}

const ABOVE: &str = "placement=\"above\"";
const BELOW: &str = "orientation=\"under\"";
const DRAWN_ABOVE: &str = "bezier-x=\"10\" bezier-y=\"12.5\"";
const DRAWN_BELOW: &str = "bezier-x=\"10\" bezier-y=\"-12.5\"";

#[test]
fn a_slur_without_a_side_lies_opposite_the_one_with_the_same_ends_that_states_its_side() {
    let both = vec![Some(Placement::Above), Some(Placement::Below)];
    for (looks, message) in [
        ([ABOVE, ""], "Slur number 2 has the same ends as another one and states no side; the other one is above, so it is below"),
        (["", ABOVE], "Slur number 1 has the same ends as another one and states no side; the other one is above, so it is below"),
        ([BELOW, ""], "Slur number 2 has the same ends as another one and states no side; the other one is below, so it is above"),
    ] {
        assert_eq!(slur_sides(looks), (both.clone(), vec![message.to_owned()]));
    }
    // Two that state one side count as one.
    assert_eq!(slur_sides([ABOVE, "", ABOVE]).0, both);
    // Nothing tells the sides of these.
    assert_eq!(
        slur_sides(["", "color=\"#FF0000\""]),
        (vec![None, None], vec![])
    );
    assert_eq!(slur_sides([""]), (vec![None], vec![]));
}

#[test]
fn a_slur_without_a_side_takes_the_side_that_its_shape_shows() {
    let both = vec![Some(Placement::Above), Some(Placement::Below)];
    let shown = "states no side; its shape (bezier-y) shows it, so it is";
    let (sides, notices) = slur_sides([ABOVE, DRAWN_BELOW]);
    assert_eq!(sides, both);
    assert!(notices[0].contains(&format!("{shown} below")));
    let (sides, notices) = slur_sides([DRAWN_ABOVE, DRAWN_BELOW]);
    assert_eq!((sides, notices.len()), (both, 2));
    // The shape goes before the side of the other slur: here they are one slur written twice.
    let (sides, notices) = slur_sides([ABOVE, DRAWN_ABOVE]);
    assert_eq!(sides, [Some(Placement::Above)]);
    assert!(notices[0].contains(&format!("{shown} above")));
    assert_eq!(
        notices[1],
        "Kept one copy of the slur between these two notes"
    );
    // A slur alone on its ends keeps its side open.
    assert_eq!(slur_sides([DRAWN_ABOVE]), (vec![None], vec![]));
}

#[test]
fn a_third_slur_without_a_side_is_merged_with_the_one_on_its_side_by_the_rules() {
    for looks in [[ABOVE, "", BELOW], ["", BELOW, ABOVE], [BELOW, ABOVE, ""]] {
        let (sides, notices) = slur_sides(looks);
        assert_eq!(sides, [Some(Placement::Above), Some(Placement::Below)]);
        assert_eq!(notices, ["Kept one copy of the repeated slur"]);
    }
}

#[test]
fn a_hairpin_written_twice_is_reported_at_its_second_start() {
    let wedges = |kind: &str| -> String {
        [("1", ""), ("2", r#" id="kept""#)]
            .map(|(number, id)| {
                let id = if kind == "stop" { "" } else { id };
                format!(
                    "<direction><direction-type><wedge type=\"{kind}\" number=\"{number}\"{id}/>\
                     </direction-type></direction>\n"
                )
            })
            .concat()
    };
    let note = "<note><pitch><step>C</step><octave>4</octave></pitch><duration>48</duration>\
                <type>whole</type></note>";
    let source = partwise(&format!(
        "<measure number=\"1\">{HEADER}\n{}{note}{}</measure>",
        wedges("crescendo"),
        wedges("stop")
    ));
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let spans = imported.score.document().music.spans.as_ref().unwrap();
    let [hairpin] = spans.hairpin.as_deref().unwrap() else {
        panic!("one hairpin")
    };
    assert_eq!(hairpin.id.as_deref(), Some("kept"));
    let line = 1 + source[..source.find("number=\"2\"").unwrap()]
        .matches('\n')
        .count();
    let notice = imported
        .source_notices
        .iter()
        .find(|row| row.message == "Kept one copy of the repeated hairpin")
        .unwrap();
    assert_eq!(notice.location.unwrap().0, line);
}

#[test]
fn derived_values_and_the_names_made_for_them_are_left_out_when_asked() {
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}
          <note><pitch><step>E</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><stem>up</stem></note>
          <note id="own"><pitch><step>F</step><octave>4</octave></pitch>
            <duration>12</duration><type>quarter</type><stem>up</stem></note>
          <note><pitch><step>E</step><octave>5</octave></pitch>
            <duration>24</duration><type>half</type><stem>up</stem></note>
        </measure>"#
    ));
    let import = |drop_derived| {
        let mut options = ImportOptions::default();
        options.drop_derived = drop_derived;
        import_musicxml_bytes_with_options(source.as_bytes(), options).unwrap()
    };
    let names = |imported: &mujson_import::Imported| -> Vec<Option<String>> {
        let bar = &imported.score.document().music.measures[0];
        let items = &bar.voices.as_ref().unwrap().0[0].1;
        items
            .iter()
            .map(|item| match item {
                mujson_core::schema::Item::Note(note) => note.id.clone(),
                _ => panic!("notes expected"),
            })
            .collect()
    };
    let stems = |imported: &mujson_import::Imported| {
        let appearance = imported.score.document().appearance.as_ref().unwrap();
        let rows = appearance.stem.iter().flatten();
        rows.map(|row| row.of.clone()).collect::<Vec<_>>()
    };
    let full = import(false);
    assert_eq!(full.dropped_values, 0);
    assert_eq!(stems(&full), ["P1-n1", "own", "P1-n3"]);
    let short = import(true);
    assert_eq!(short.dropped_values, 2);
    assert_eq!(stems(&short), ["P1-n3"]);
    // A name of the source stays, one that the importer made for a reference goes with it.
    assert_eq!(
        names(&short),
        [None, Some("own".into()), Some("P1-n3".into())]
    );
    assert_eq!(short.source_notices, full.source_notices);
}

#[test]
fn notices_point_into_the_score_that_is_given_out() {
    let note = |more: &str| {
        format!(
            r#"<note><pitch><step>C</step><octave>5</octave></pitch>
            <duration>4</duration><type>eighth</type>
            <time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>
            {more}</note>"#
        )
    };
    let start = r#"<beam number="1">begin</beam><notations><tuplet type="start" bracket="no" line-shape="straight"/></notations>"#;
    let stop = r#"<beam number="1">end</beam><notations><tuplet type="stop"/></notations>"#;
    let source = partwise(&format!(
        r#"<measure number="1">{HEADER}{}{}{}
          <note><rest/><duration>36</duration><type>half</type><dot/></note></measure>"#,
        note(start),
        note(r#"<beam number="1">continue</beam>"#),
        note(stop),
    ));
    for drop_derived in [false, true] {
        let mut options = ImportOptions::default();
        options.drop_derived = drop_derived;
        let imported = import_musicxml_bytes_with_options(source.as_bytes(), options).unwrap();
        // The importer keeps the shape of a bracket that is not printed, which gives a notice.
        assert_eq!(imported.core_notices.is_empty(), drop_derived);
        let again = read(&write(&imported.score)).unwrap();
        assert_eq!(imported.core_notices, again.notices);
    }
}

#[test]
fn the_program_prints_its_version_and_that_of_the_format() {
    for flag in ["--version", "-V"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_mujson-import"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "mujson-import {} (MuJSON format version {})\n",
                env!("CARGO_PKG_VERSION"),
                mujson_core::FORMAT_VERSION
            )
        );
    }
}

#[test]
fn the_stroke_means_spiccato_and_the_plain_staccatissimo_preserves_its_outline() {
    use mujson_core::schema::{Item, MarkKind};
    for side in ["Above", "Below"] {
        for (form, expected) in [
            ("", MarkKind::Staccatissimo),
            ("Wedge", MarkKind::Staccatissimo),
            ("Stroke", MarkKind::Spiccato),
        ] {
            let glyph = format!("articStaccatissimo{form}{side}");
            let source = partwise(&format!(
                r#"<measure number="1">{HEADER}
                <note><pitch><step>C</step><octave>4</octave></pitch>
                <duration>48</duration><type>whole</type><notations><articulations>
                <other-articulation smufl="{glyph}"/></articulations></notations>
                </note></measure>"#
            ));
            let doc = import_musicxml_bytes(source.as_bytes()).unwrap();
            let score = doc.score.document();
            let Item::Note(note) = &score.music.measures[0].voices.as_ref().unwrap().0[0].1[0]
            else {
                panic!("expected a note")
            };
            assert_eq!(note.marks.as_ref().unwrap()[0].kind(), expected);
            let style = &score.appearance.as_ref().unwrap().mark.as_ref().unwrap()[0];
            assert_eq!(
                style.smufl.as_deref(),
                form.is_empty().then_some(glyph.as_str())
            );
            assert_eq!(
                style.placement,
                Some(side.to_ascii_lowercase().parse().unwrap())
            );
        }
    }
}
