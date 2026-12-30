use super::*;
use serde_json::{json, Value};

fn basic() -> Value {
    json!({
        "format_version": 0,
        "derivation_rules": "standard/1",
        "music": {
            "parts": [{"id":"part", "staves":[{"id":"staff"}], "voices":[{"id":"voice", "staff":"staff"}]}],
            "measures": [{"id":"first", "time":"4/4"}],
        }
    })
}

fn decode(document: &Value) -> Result<Read, Refusal> {
    read(&serde_json::to_vec(document).unwrap())
}

fn invalid(document: &Value, code: &str, pointer: &str) {
    let refusal = decode(document).unwrap_err();
    let diagnostic = &refusal.diagnostics[0];
    assert_eq!(
        (code, pointer),
        (diagnostic.code, diagnostic.pointer.as_str()),
        "{refusal}"
    );
}

#[test]
fn json_refuses_duplicate_keys_by_decoded_spelling_and_escapes_pointers() {
    let err = read(br#"{"a/b~": [{"key": 1, "ke\u0079": 2}]}"#).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "INVALID_JSON");
    assert_eq!(err.diagnostics[0].pointer, "/a~1b~0/0/key");
    assert!(err.diagnostics[0].location.is_some());
    assert_eq!(
        read(b"\xff").unwrap_err().diagnostics[0].code,
        "INVALID_ENCODING"
    );
    assert_eq!(
        read(b"{} {}").unwrap_err().diagnostics[0].code,
        "INVALID_JSON"
    );
}

#[test]
fn record_fields_are_whitelisted_non_null_and_required() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"note":"C4", "type":"4", "extra":false}]});
    invalid(
        &document,
        "INVALID_JSON",
        "/music/measures/0/voices/voice/0/extra",
    );
    let row = &mut document["music"]["measures"][0]["voices"]["voice"][0];
    row.as_object_mut().unwrap().remove("extra");
    row["dots"] = Value::Null;
    invalid(
        &document,
        "INVALID_JSON",
        "/music/measures/0/voices/voice/0/dots",
    );
    document["music"].as_object_mut().unwrap().remove("parts");
    invalid(&document, "INVALID_JSON", "/music/parts");
}

#[test]
fn header_checks_rule_set_spelling_and_preserves_unknown_rules() {
    let mut document = basic();
    document["derivation_rules"] = json!("com.example.house/3");
    let read = decode(&document).unwrap();
    assert_eq!(read.notices[0].kind, "unknown_derivation_rules");
    assert_eq!(read.notices[0].severity, Severity::Warning);
    assert_eq!(
        read.score.document().derivation_rules,
        "com.example.house/3"
    );
    document["derivation_rules"] = json!("standard/01");
    invalid(&document, "INVALID_DERIVATION_RULES", "/derivation_rules");
    document["format_version"] = json!(1);
    invalid(&document, "UNSUPPORTED_VERSION", "/format_version");
}

#[test]
fn declarations_keep_optional_names_and_detect_global_duplicates() {
    let mut document = basic();
    document["page_texts"] = json!([{"id":"part", "role":"title", "text":"Heading"}]);
    invalid(&document, "DUPLICATE_ID", "/music/parts/0/id");
    document["page_texts"][0]["id"] = json!("book.1");
    document["music"]["measures"][0]["voices"] = json!({"voice":[{"note":"C4", "type":"4"}]});
    let read = decode(&document).unwrap();
    assert!(read
        .notices
        .iter()
        .all(|notice| notice.kind == "field_order"));
    assert_eq!(
        read.score.index().name("book.1").unwrap().kind,
        RecordKind::PageText
    );
    assert_eq!(read.score.index().names().count(), 5);
    assert!(!String::from_utf8(write(&read.score))
        .unwrap()
        .contains("@record"));
    document["page_texts"][0]["id"] = json!("score");
    invalid(&document, "INVALID_ID", "/page_texts/0/id");
}

#[test]
fn table_references_check_target_kind_and_the_owning_part() {
    let mut document = basic();
    document["music"]["parts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"other", "staves":[{"id":"other.staff"}], "voices":[]}));
    document["music"]["parts"][0]["voices"][0]["staff"] = json!("other.staff");
    invalid(
        &document,
        "INVALID_STAFF_REFERENCE",
        "/music/parts/0/voices/0/staff",
    );
    document["music"]["parts"][0]["voices"][0]["staff"] = json!("staff");
    document["music"]["measures"][0]["voices"] = json!({"part":[]});
    invalid(
        &document,
        "INVALID_VOICE_REFERENCE",
        "/music/measures/0/voices/part",
    );
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"note.1", "note":"C4", "type":"4"}]});
    document["appearance"] = json!({"notehead":[{"of":"part", "filled":true}]});
    invalid(
        &document,
        "INVALID_APPEARANCE_REFERENCE",
        "/appearance/notehead/0/of",
    );
    document["appearance"]["notehead"][0]["of"] = json!("note.1");
    assert!(decode(&document).is_ok());
}

#[test]
fn scope_levels_vary_by_record_kind() {
    let mut document = basic();
    document["music"]["measures"][0]["context"] = json!({"key":[{"scope":"voice","key":[]}]});
    invalid(
        &document,
        "INVALID_SCOPE",
        "/music/measures/0/context/key/0/scope",
    );
    document["music"]["measures"][0]["context"]["key"][0]["scope"] = json!("staff");
    document["music"]["measures"][0]["directions"] =
        json!({"dynamic":[{"scope":"voice","value":"f"}]});
    assert!(decode(&document).is_ok());
    document["appearance"] = json!({"time_form":[{"of":"first","scope":"staff","form":"common"}]});
    assert!(decode(&document).is_ok());
    document["appearance"]["time_form"][0]["scope"] = json!("voice");
    invalid(&document, "INVALID_SCOPE", "/appearance/time_form/0/scope");
    document["appearance"]["time_form"][0]["scope"] = json!("score");
    invalid(&document, "INVALID_SCOPE", "/appearance/time_form/0/scope");
}

#[test]
fn rationals_cuts_and_ranges_follow_distinct_grammars() {
    let mut document = basic();
    document["music"]["measures"][0]["length"] = json!("02/-4");
    invalid(&document, "INVALID_DURATION", "/music/measures/0/length");
    document["music"]["measures"][0]["length"] = json!("-02/-4");
    document["music"]["routes"] = json!({"target":[{"at":"first@0","text":"Here"}]});
    let result = decode(&document).unwrap();
    assert!(result.notices.iter().any(|n| n.kind == "rational_spelling"));
    assert!(result
        .notices
        .iter()
        .any(|n| n.kind == "zero_position_offset"));
    let written: Value = serde_json::from_slice(&write(&result.score)).unwrap();
    assert_eq!(written["music"]["measures"][0]["length"], "1/2");
    assert_eq!(written["music"]["routes"]["target"][0]["at"], "first");
    document["music"]["routes"]["repeat"] = json!([{"measures":["last","first"]}]);
    document["music"]["measures"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"last"}));
    invalid(
        &document,
        "INVALID_REPEAT",
        "/music/routes/repeat/0/measures",
    );
}

#[test]
fn pass_lists_sort_refuse_repetition_and_require_existing_owners() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"a", "note":"C4", "type":"4", "times":[3,1], "of":["first","first"]}
    ]});
    invalid(
        &document,
        "INVALID_NOTE_REPEAT_OWNER",
        "/music/measures/0/voices/voice/0/of",
    );
    document["music"]["routes"] = json!({"repeat":[{"measures":["first","first"],"rounds":3}]});
    let result = decode(&document).unwrap();
    assert!(result
        .notices
        .iter()
        .any(|n| n.kind == "record_order" && n.pointer.ends_with("/times")));
    document["music"]["measures"][0]["voices"]["voice"][0]["times"] = json!([1, 1]);
    invalid(
        &document,
        "INVALID_NOTE_TIMES",
        "/music/measures/0/voices/voice/0/times",
    );
}

#[test]
fn printed_text_uses_the_listed_glyph_names_and_notices_point_at_the_input() {
    let mut document = basic();
    document["page_texts"] = json!([{"role":"title","text":" * A * ${4stringTabClef} "}]);
    let result = decode(&document).unwrap();
    assert_eq!(result.notices[0].pointer, "/page_texts/0/text");
    assert_eq!(result.notices[0].kind, "text_blanks");
    let row = &result.score.document().page_texts.as_ref().unwrap()[0];
    assert_eq!(row.text, "*A*  ${4stringTabClef}");
    document["page_texts"][0]["text"] = json!("${unknownGlyph}");
    invalid(&document, "UNKNOWN_PRINTED_GLYPH", "/page_texts/0/text");
    document["page_texts"][0]["text"] = json!("${auto}");
    invalid(
        &document,
        "PRINTED_TEXT_AUTO_UNAVAILABLE",
        "/page_texts/0/text",
    );
}

#[test]
fn exact_bpm_accepts_equivalent_decimal_but_refuses_binary64_loss() {
    let template = r#"{"format_version":0,"derivation_rules":"standard/1","music":{"parts":[{"staves":[{"id":"s"}],"voices":[]}],"measures":[{"time":"4/4","directions":{"tempo":[{"bpm":BPM}]}}]}}"#;
    let input = template.replace("BPM", "1.205e2");
    let result = read(input.as_bytes()).unwrap();
    assert_eq!(result.notices[0].kind, "equivalent_spelling");
    assert!(String::from_utf8(write(&result.score))
        .unwrap()
        .contains("\"bpm\": 120.5"));
    let input = template.replace("BPM", "123456789.123456789");
    let err = read(input.as_bytes()).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "INVALID_SCORE_TEMPO_POINT");
    assert_eq!(
        err.diagnostics[0].pointer,
        "/music/measures/0/directions/tempo/0/bpm"
    );
}

#[test]
fn mark_order_and_default_forms_are_canonical() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"C4","type":"4","marks":[{"fermata":{"shape":"normal"}}, "staccato"]}
    ]});
    let result = decode(&document).unwrap();
    let kinds: Vec<_> = result.notices.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, ["fixed_default", "record_order"]);
    let written: Value = serde_json::from_slice(&write(&result.score)).unwrap();
    assert_eq!(
        written["music"]["measures"][0]["voices"]["voice"][0]["marks"],
        json!(["staccato", "fermata"])
    );
}

#[test]
fn local_order_updates_name_addresses_without_using_names_as_tie_breaks() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] = json!({"dynamic":[
        {"id":"early-writer","at":"2","value":"f"},
        {"id":"later-writer","value":"mf"},
        {"id":"a","value":"p"}
    ]});
    let result = decode(&document).unwrap();
    assert!(result.notices.iter().any(|n| n.kind == "record_order"));
    let index = result.score.index();
    assert_eq!(
        index.name("later-writer").unwrap().pointer(),
        "/music/measures/0/directions/dynamic/0"
    );
    assert_eq!(
        index.name("a").unwrap().pointer(),
        "/music/measures/0/directions/dynamic/1"
    );
    assert_eq!(
        index.name("early-writer").unwrap().pointer(),
        "/music/measures/0/directions/dynamic/2"
    );
}

#[test]
fn barline_defaults_keep_names_and_scope_overrides() {
    let mut document = basic();
    document["music"]["measures"][0]["barlines"] = json!([
        {"style":"heavy"}, {"scope":"staff"}, {"id":"before","at":"0"}
    ]);
    let result = decode(&document).unwrap();
    let written: Value = serde_json::from_slice(&write(&result.score)).unwrap();
    assert_eq!(
        written["music"]["measures"][0]["barlines"],
        json!([
            {"id":"before","at":"0"}, {"style":"heavy"}, {"scope":"staff"}
        ])
    );
    document["music"]["measures"][0]["barlines"] = json!([{}]);
    let result = decode(&document).unwrap();
    assert_eq!(result.notices[0].kind, "unreferenced_barline");
    assert!(result.score.document().music.measures[0].barlines.is_none());
}

#[test]
fn writer_formats_records_and_groups_and_is_idempotent() {
    let source = br#"{
      "music":{"parts":[{"id":"p","staves":[{"id":"s"}],"voices":[{"id":"v","staff":"s"}]}],
      "measures":[{"id":"m","time":"4/4","voices":{"v":[
        {"note":"C4","type":"4","dots":0,"graces":[{"note":"D4","type":"16","slash":true}]},
        {"type":"4","chord":[{"note":"E4"},{"note":"G4"}]}
      ]}}]},
      "format_version":0,"derivation_rules":"standard/1",
      "page_texts":[{"role":"title","text":"A long inscription that crosses the normal object limit and is still written as a single record line"}]
    }"#;
    let result = read(source).unwrap();
    assert!(result
        .notices
        .iter()
        .any(|n| n.kind == "field_order" && n.pointer.is_empty()));
    let canonical = write(&result.score);
    let expected = r#"{
  "format_version": 0,
  "derivation_rules": "standard/1",
  "page_texts": [
    {"role": "title", "text": "A long inscription that crosses the normal object limit and is still written as a single record line"}
  ],
  "music": {
    "parts": [
      {"id": "p", "staves": [{"id": "s"}], "voices": [{"id": "v", "staff": "s"}]}
    ],
    "measures": [
      {
        "id": "m",
        "time": "4/4",
        "voices": {
          "v": [
            {"note": "C4", "type": "4", "graces": [
              {"note": "D4", "type": "16", "slash": true}
            ]},
            {"type": "4", "chord": [
              {"note": "E4"},
              {"note": "G4"}
            ]}
          ]
        }
      }
    ]
  }
}
"#;
    assert_eq!(std::str::from_utf8(&canonical).unwrap(), expected);
    let reopened = read(&canonical).unwrap();
    assert!(reopened.notices.is_empty(), "{:?}", reopened.notices);
    assert_eq!(write(&reopened.score), canonical);
    assert_eq!(
        write(&check(reopened.score.document().clone()).unwrap()),
        canonical
    );
}

#[test]
fn programmatically_built_name_tables_cannot_serialize_duplicates_away() {
    let mut document = decode(&basic()).unwrap().score.document().clone();
    document.music.measures[0].voices = Some(schema::NamedRows(vec![
        ("voice".into(), vec![]),
        ("voice".into(), vec![]),
    ]));
    let err = check(document).unwrap_err();
    assert_eq!(err.diagnostics[0].pointer, "/music/measures/0/voices/voice");
}

#[test]
fn scalar_only_appearance_keeps_deliberate_values_and_normalizes_colors() {
    let mut document = basic();
    document["page_texts"] = json!([{"id":"title", "role":"title", "text":"Heading"}]);
    document["appearance"] = json!({
        "page_text":[{"of":"title","page":1,"area":"head","color":"#ffbca100"}],
        "global":{"stem_policy":"standard","pedal_style":"bracket"},
    });
    let result = decode(&document).unwrap();
    let written: Value = serde_json::from_slice(&write(&result.score)).unwrap();
    assert_eq!(
        written["appearance"],
        json!({
            "global":{"pedal_style":"bracket"},
            "page_text":[{"of":"title","area":"head","color":"#BCA100"}],
        })
    );
    assert!(result
        .notices
        .iter()
        .any(|entry| entry.pointer == "/appearance/page_text/0/color"
            && entry.kind == "equivalent_spelling"));
    document["appearance"]["page_text"][0]["color"] = json!("#00112233");
    invalid(
        &document,
        "INVALID_APPEARANCE_PROPERTIES",
        "/appearance/page_text/0/color",
    );
}

#[test]
fn lyric_words_use_one_line_and_validate_language_and_target_kind() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"a","note":"C4","type":"4","graces":[{"id":"grace","note":"D4","type":"16"}]},
        {"id":"b","note":"D4","type":"4"},
    ]});
    document["lyrics"] = json!({"part":[{"language":"x-composer","words":[[{"note_id":"a","text":"first"},{"note_id":"b","text":"second"}]]}]});
    let result = decode(&document).unwrap();
    let bytes = String::from_utf8(write(&result.score)).unwrap();
    assert!(bytes.contains(
        "[{\"note_id\": \"a\", \"text\": \"first\"}, {\"note_id\": \"b\", \"text\": \"second\"}]"
    ));
    document["lyrics"]["part"][0]["words"][0][0]["note_id"] = json!("grace");
    invalid(
        &document,
        "INVALID_LYRIC_TARGET",
        "/lyrics/part/0/words/0/0/note_id",
    );
    document["lyrics"]["part"][0]["language"] = json!("en-a");
    invalid(
        &document,
        "INVALID_LYRIC_LANGUAGE",
        "/lyrics/part/0/language",
    );
}

#[test]
fn chord_symbols_keep_one_spelling_and_fingerings_are_bounded_components() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] =
        json!({"harmony":[{"staff":"staff", "value":"CΔ7(omit5,b9)/E"}]});
    let result = decode(&document).unwrap();
    let canonical: Value = serde_json::from_slice(&write(&result.score)).unwrap();
    assert_eq!(
        canonical["music"]["measures"][0]["directions"]["harmony"][0]["value"],
        "Cmaj7(omit5,b9)/E"
    );
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"note":"C4","type":"4","fingering":"1  2"}]});
    invalid(
        &document,
        "INVALID_FINGERING",
        "/music/measures/0/voices/voice/0/fingering",
    );
}

#[test]
fn lengths_and_numbering_follow_written_measures() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first", "time":"2/4+3/8", "length":"1/2", "align":"right"},
        {"id":"second", "length":"7/2", "number_from":12},
        {"id":"third", "length":"5", "numbered":false},
        {"id":"free", "time":"senza_misura", "length":"3/2"},
        {"id":"free2", "length":"1"},
    ]);
    let score = decode(&document).unwrap().score;
    let bars = score.index().measures();
    assert_eq!(
        bars.iter().map(|bar| bar.number).collect::<Vec<_>>(),
        [0, 12, 12, 13, 14]
    );
    assert_eq!(bars[0].phase.to_string(), "3");
    assert_eq!(bars[1].phase, Rational::ZERO);
    assert_eq!(bars[1].meter.nominal_length().unwrap().to_string(), "7/2");
    assert_eq!(bars[2].length.to_string(), "5");
    assert_eq!(bars[4].start.to_string(), "21/2");
    assert_eq!(
        score.document().music.measures[1].length.as_deref(),
        Some("7/2")
    );
    document["music"]["measures"][1]["align"] = json!("right");
    invalid(&document, "INVALID_DURATION", "/music/measures/1/align");
}

#[test]
fn nested_tuplets_and_hosted_graces_share_written_cut_positions() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[
            {"tuplet":"3:2","items":[
                {"tuplet":"3:2","items":[
                    {"id":"a","note":"C4","type":"16","tail_graces":[{"id":"tail","note":"F4","type":"16"}]},
                    {"note":"D4","type":"16","graces":[{"id":"before","note":"E4","type":"16"}]},
                    {"note":"E4","type":"16"}
                ]},
                {"space":"1/2"},{"space":"1/2"}
            ]},
            {"type":"4","chord":[{"id":"top","note":"G4"},{"id":"bottom","note":"C4"}]},
            {"space":"1"}
        ]
    });
    let Read { score, notices } = decode(&document).unwrap();
    let index = score.index();
    let bar = &index.measures()[0];
    let voice = bar.voice("voice").unwrap();
    let tuplets = &voice.items[2].tuplets;
    assert_eq!(tuplets, &[0, 1]);
    assert_eq!(voice.items[2].duration.to_string(), "1/9");
    assert_eq!(voice.items[0].duration.to_string(), "1");
    assert_eq!(voice.end.to_string(), "2");
    let end = index.written_end("a").unwrap();
    let tail = index.written_position("tail").unwrap();
    let before = index.written_position("before").unwrap();
    assert_eq!(end.offset, tail.offset);
    assert_eq!(tail.offset, before.offset);
    assert!(end < tail && tail < before);
    assert_eq!(voice.items[3].grace, Some(GraceAttachment::After(2)));
    let chord = voice.items.last().unwrap();
    assert_eq!(chord.representative, Some(1));
    assert!(index.written_position("top") < index.written_position("bottom"));
    assert!(notices
        .iter()
        .any(|notice| notice.kind == "adjacent_spaces" && notice.pointer.ends_with("/items/2")));
    assert!(notices.iter().any(|notice| notice.kind == "trailing_space"));
    let written = write(&score);
    assert_eq!(written, write(&read(&written).unwrap().score));
}

#[test]
fn tremolo_halves_the_containing_items_and_spans_follow_written_order() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"2","chord":[{"id":"first-head","note":"G4"},{"id":"other-first","note":"C4"}]},
        {"id":"second-head","note":"E4","type":"2"},
        {"id":"last-head","note":"G4","type":"2"}
    ]});
    document["music"]["spans"] = json!({
        "tremolo":[{"from":"other-first","to":"second-head","slashes":2}],
        "slur":[
            {"id":"alpha","from":"second-head","to":"last-head"},
            {"id":"zulu","from":"first-head","to":"last-head"}
        ],
        "line":[{"id":"line","from":"first","to":"first@04/1"}],
    });
    let Read { score, notices } = decode(&document).unwrap();
    assert_eq!(
        score
            .index()
            .written_position("second-head")
            .unwrap()
            .offset
            .to_string(),
        "1"
    );
    assert_eq!(
        score
            .index()
            .written_position("last-head")
            .unwrap()
            .offset
            .to_string(),
        "2"
    );
    let spans = score.document().music.spans.as_ref().unwrap();
    assert_eq!(spans.slur.as_ref().unwrap()[0].id.as_deref(), Some("zulu"));
    assert_eq!(spans.line.as_ref().unwrap()[0].to, "first@end");
    let endpoint: Vec<_> = notices
        .iter()
        .filter(|notice| notice.pointer == "/music/spans/line/0/to")
        .collect();
    assert_eq!(endpoint.len(), 1);
    assert_eq!(endpoint[0].kind, "equivalent_spelling");
}

#[test]
fn measure_overflow_and_cut_checks_use_original_item_addresses() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"space":"1/2"},{"space":"1/2"},{"id":"n","note":"C4","type":"1"}
    ]});
    invalid(
        &document,
        "INVALID_EVENT_OFFSET",
        "/music/measures/0/voices/voice/2",
    );
    document["music"]["measures"][0]["voices"]["voice"][2]["type"] = json!("4");
    document["music"]["measures"][0]["barlines"] = json!([{"at":"3/2"}]);
    invalid(
        &document,
        "CROSSED_INTERIOR_BARLINE",
        "/music/measures/0/voices/voice/2",
    );
    document["music"]["measures"][0]["barlines"] = json!([{"at":"4"},{"id":"same"}]);
    invalid(
        &document,
        "DUPLICATE_BARLINE_PLACE",
        "/music/measures/0/barlines/1",
    );
}

#[test]
fn whole_measure_rests_and_empty_tuplets_have_structural_checks() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"rest","note":"rest","type":"measure"}
    ]});
    document["music"]["measures"][0]["length"] = json!("3");
    let score = decode(&document).unwrap().score;
    assert_eq!(
        score
            .index()
            .written_end("rest")
            .unwrap()
            .offset
            .to_string(),
        "3"
    );
    document["music"]["measures"][0]["voices"]["voice"][0]["dots"] = json!(1);
    invalid(
        &document,
        "INVALID_REST_NOTATION",
        "/music/measures/0/voices/voice/0",
    );
    document["music"]["measures"][0]["voices"]["voice"][0] =
        json!({"tuplet":"3:2","items":[{"space":"3/2"}]});
    invalid(
        &document,
        "INVALID_ITEM",
        "/music/measures/0/voices/voice/0",
    );
}

#[test]
fn clefs_after_graces_use_the_heads_effective_staff() {
    let mut document = basic();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"other"}]);
    document["music"]["measures"][0]["context"] = json!({"clef":[
        {"name":"treble","staff":"staff"},
        {"name":"bass","staff":"other"},
        {"name":"alto","at":"0","staff":"other","after_graces":true}
    ]});
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"C4","type":"4","graces":[{"note":"D4","type":"16","staff":"other"}]}
    ]});
    assert!(decode(&document).is_ok());
    document["music"]["measures"][0]["voices"]["voice"][0]["graces"][0]["staff"] = json!("staff");
    invalid(
        &document,
        "INVALID_AFTER_GRACES",
        "/music/measures/0/context/clef/2/after_graces",
    );
}

#[test]
fn written_bar_ends_remain_distinct_from_the_next_measure_start() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first", "time":"3/4", "barlines":[{}, {"at":"0","id":"start"}]},
        {"id":"second","barlines":[{"at":"3","id":"named"}]},
    ]);
    let Read { score, notices } = decode(&document).unwrap();
    let index = score.index();
    assert!(index.cut("first@end") < index.cut("second"));
    assert_eq!(index.measures()[0].length, index.measures()[1].start);
    assert_eq!(index.cut("second@3"), index.written_position("named"));
    assert!(index.cut("second@4").is_none());
    assert!(index
        .local_cut(0, Cut::Offset(Rational::new(-1, 1).unwrap()))
        .is_none());
    assert_eq!(
        score.document().music.measures[1]
            .barlines
            .as_ref()
            .unwrap()[0]
            .at,
        None
    );
    assert!(notices
        .iter()
        .any(|notice| notice.kind == "unreferenced_barline"));
}

#[test]
fn positive_spans_and_interior_changes_use_musical_time_at_barlines() {
    let mut document = basic();
    document["music"]["measures"] = json!([{"id":"first","time":"4/4"}, {"id":"second"}]);
    document["music"]["spans"] = json!({"pedal":[
        {"from":"first@end","to":"second","kind":"damper","part":"part"}
    ]});
    invalid(&document, "INVALID_PEDAL_SPAN", "/music/spans/pedal/0");
    document["music"]["spans"]["pedal"][0] = json!({
        "from":"first","to":"second@end","kind":"damper","part":"part",
        "changes":[{"at":"first@end"},{"at":"second"}]
    });
    document["appearance"] = json!({"global":{"pedal_style":"bracket"}});
    invalid(
        &document,
        "INVALID_SPAN_SEGMENT",
        "/music/spans/pedal/0/changes/1",
    );
    document["music"]["spans"]["pedal"][0]["changes"] =
        json!([{"at":"second@1"},{"at":"first@end"}]);
    let score = decode(&document).unwrap().score;
    let spans = score.document().music.spans.as_ref().unwrap();
    let changes = spans.pedal.as_ref().unwrap()[0].changes.as_ref().unwrap();
    assert_eq!(changes[0].at, "first@end");
    assert_eq!(changes[1].at, "second@1");
}

#[test]
fn route_visits_keep_printed_passes_and_actual_jump_arrivals() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"a","time":"4/4"}, {"id":"b"}, {"id":"c"}, {"id":"d"}
    ]);
    document["music"]["routes"] = json!({
        "repeat":[{"measures":["a","c"],"endings":[{"measures":["b","b"],"times":[1]}, {"measures":["c","c"],"times":[2]}]}],
        "jump":[{"id":"return","to":"start","at":"d@end"}]
    });
    let parsed = decode(&document).unwrap();
    let route = parsed.score.routes();
    let visits: Vec<_> = route
        .printed()
        .visits
        .iter()
        .map(|visit| {
            (
                visit.measure,
                visit
                    .repeats
                    .last()
                    .map(|pass| (pass.printed, pass.counted)),
            )
        })
        .collect();
    assert_eq!(
        visits,
        [
            (0, Some((1, 1))),
            (1, Some((1, 1))),
            (0, Some((2, 2))),
            (2, Some((2, 2))),
            (3, None),
            (0, Some((2, 3))),
            (2, Some((2, 3))),
            (3, None),
        ]
    );
    assert_eq!(
        route.printed().jump_arrivals().next().unwrap().arrivals,
        &[1].into()
    );
    assert_eq!(
        route.printed().cut_arrivals[&route.jumps()[0].from],
        [(1, 1), (2, 2)]
    );
}

#[test]
fn same_cut_jump_uses_first_matching_control_and_keeps_each_arrival_set() {
    let mut document = basic();
    document["music"]["routes"] = json!({"jump":[
        {"id":"first-control","to":"start","at":"first@end"},
        {"id":"second-control","to":"end","at":"first@end","times":[1,2]},
    ]});
    let parsed = decode(&document).unwrap();
    let plan = parsed.score.routes().printed();
    assert_eq!(plan.visits.len(), 2);
    assert_eq!(
        plan.jump_arrivals()
            .map(|jump| jump.arrivals.clone())
            .collect::<Vec<_>>(),
        [[1].into(), [2].into()]
    );
    assert!(parsed
        .notices
        .iter()
        .any(|notice| notice.code == "UNREACHABLE_JUMP_POINT"
            && notice.pointer == "/music/routes/jump/1"));
}

#[test]
fn optional_and_open_repeats_keep_their_default_and_finite_readings() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"body","time":"4/4","directions":{"text":[{"id":"sign","staff":"staff","text":"Repeat"}]}},
        {"id":"again"},{"id":"exit"}
    ]);
    document["music"]["routes"] = json!({"repeat":[
        {"id":"vamp","measures":["body","exit"],"signs":["sign"],"rounds":"open",
            "endings":[{"measures":["again","again"],"text":"Again","when":"again"},
                       {"measures":["exit","exit"],"text":"Exit","when":"exit"}]}
    ]});
    let parsed = decode(&document).unwrap();
    let mut readings = parsed.score.readings();
    let default = readings.next().unwrap();
    assert_eq!(
        default
            .route
            .visits
            .iter()
            .map(|v| v.measure)
            .collect::<Vec<_>>(),
        [0, 1, 0, 2]
    );
    let once = readings.next().unwrap();
    assert_eq!(
        once.switches,
        [crate::RouteSwitch {
            kind: crate::ChoiceKind::OpenRepeat(0),
            rounds: Some(1)
        }]
    );
    assert_eq!(
        once.route
            .visits
            .iter()
            .map(|v| v.measure)
            .collect::<Vec<_>>(),
        [0, 2]
    );
}

#[test]
fn ossia_choices_share_the_printed_route_and_use_the_hosts_context() {
    let mut document = basic();
    document["music"]["parts"][0]["ossia"] = json!([{
        "id":"easy", "kind":"choice","staves":[{"id":"tiny","host":"staff"}]
    }]);
    document["music"]["parts"][0]["voices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"alt","staff":"tiny"}));
    document["music"]["measures"][0]["context"] = json!({
        "clef":[{"staff":"staff","name":"alto"}],"key":[{"key":["F#"]}]
    });
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[{"note":"C4","type":"1"}],
        "alt":[{"note":"rest","type":"2"},{"note":"D4","type":"2"}]
    });
    let parsed = decode(&document).unwrap();
    let views: Vec<_> = parsed.score.readings().collect();
    assert_eq!(views.len(), 2);
    assert!(std::ptr::eq(views[0].route, views[1].route));
    assert!(views[0].selects_head(1, "voice", 0, 0));
    assert!(!views[0].selects_head(1, "alt", 0, 0));
    assert!(!views[1].selects_head(1, "voice", 0, 0));
    assert!(views[1].selects_head(1, "alt", 1, 0));
    let context = parsed
        .score
        .routes()
        .ossias()
        .staff_context(
            "tiny",
            parsed.score.index().cut("first").unwrap(),
            parsed.score.index(),
        )
        .unwrap();
    assert_eq!(context.clef.unwrap().name, crate::schema::ClefKind::Alto);
    assert_eq!(context.key.unwrap(), ["F#"]);
    assert_eq!(context.meter.as_deref(), Some("4/4"));
    assert_eq!(
        parsed.score.routes().ossias().playing_staff("tiny"),
        "staff"
    );

    document["music"]["measures"][0]["voices"]["alt"][1]["times"] = json!([1]);
    invalid(
        &document,
        "OSSIA_TIMES_NOT_ALLOWED",
        "/music/measures/0/voices/alt/1/times",
    );
}

#[test]
fn omission_uses_the_range_start_pass_on_later_measures() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first","time":"4/4","directions":{"text":[{"id":"dim","staff":"staff","text":"Optional"}]},
         "voices":{"voice":[{"note":"C4","type":"1"}]}},
        {"id":"last","voices":{"voice":[{"note":"D4","type":"1"}]}}
    ]);
    document["music"]["omissions"] = json!([{
        "from":"first","to":"last@end","signs":["dim"],"voices":["voice"],"times":[1]
    }]);
    let parsed = decode(&document).unwrap();
    let alternate = parsed.score.readings().nth(1).unwrap();
    assert!(!alternate.selects_head(1, "voice", 0, 0));
    assert!(!alternate.selects_head(2, "voice", 0, 0));
}

#[test]
fn a_jump_refuses_a_cut_inside_a_sounding_item() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[{"note":"C4","type":"1"}]});
    document["music"]["routes"] = json!({"jump":[{"to":"end","at":"first@2"}]});
    invalid(&document, "CROSSED_ROUTE_CUT", "/music/routes/jump/0");
}

#[test]
fn omission_accepts_the_incoming_side_of_a_shared_barline() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first","time":"4/4","directions":{"text":[{"id":"sign","staff":"staff","text":"Optional"}]},
         "voices":{"voice":[{"note":"C4","type":"1"}]}},
        {"id":"second","voices":{"voice":[{"note":"D4","type":"1"}]}}
    ]);
    document["music"]["routes"] = json!({"repeat":[{"measures":["first","first"]}]});
    document["music"]["omissions"] = json!([{
        "from":"first@end","to":"second@end","signs":["sign"],"voices":["voice"],"times":[1]
    }]);
    let parsed = decode(&document).unwrap();
    let alternate = parsed.score.readings().nth(1).unwrap();
    assert!(alternate.selects_head(1, "voice", 0, 0));
    assert!(alternate.selects_head(2, "voice", 0, 0));
    assert!(!alternate.selects_head(3, "voice", 0, 0));
    assert!(!parsed
        .notices
        .iter()
        .any(|notice| notice.kind == "omission_times_exceed_route"));
}

#[test]
fn ties_connect_through_grace_heads_at_the_actual_barline() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first", "time":"4/4", "voices":{"voice":[{"id":"a","note":"C4","type":"1"}]}},
        {"id":"next", "voices":{"voice":[{"id":"b","note":"C4","type":"4","graces":[
            {"id":"g1","note":"C4","type":"16"}, {"id":"g2","note":"C4","type":"16"}
        ]}]}}
    ]);
    document["music"]["spans"] = json!({"tie":[
        {"from":"a","to":"g1"}, {"from":"g1","to":"g2"}, {"from":"g2","to":"b"}
    ]});
    decode(&document).unwrap();
    document["music"]["measures"][1]["voices"]["voice"][0]["graces"][1]["note"] = json!("E4");
    invalid(&document, "INVALID_PRINTED_TIE", "/music/spans/tie/1");
}

#[test]
fn tie_hold_needs_continuous_voice_coverage_and_no_new_attack_on_the_key() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"a","note":"C4","type":"4"}, {"note":"E4","type":"4"}, {"id":"b","note":"C4","type":"4"}
    ]});
    document["music"]["spans"] = json!({"tie":[{"from":"a","to":"b"}]});
    decode(&document).unwrap();
    for note in ["rest", "C4"] {
        document["music"]["measures"][0]["voices"]["voice"][1]["note"] = json!(note);
        invalid(&document, "INVALID_PRINTED_TIE", "/music/spans/tie/0");
    }
}

#[test]
fn a_reverse_slur_needs_a_route_witness_and_a_line_never_runs_back() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first","time":"4/4","voices":{"voice":[{"id":"a","note":"C4","type":"4"}]}},
        {"id":"second","voices":{"voice":[{"id":"b","note":"D4","type":"4"}]}}
    ]);
    document["music"]["spans"] = json!({
        "slur":[{"from":"b","to":"a"}]
    });
    invalid(&document, "INVALID_SLUR", "/music/spans/slur/0");
    document["music"]["routes"] = json!({"repeat":[{"measures":["first","second"]}]});
    decode(&document).unwrap();
    document["music"]["spans"] = json!({"line":[{"from":"second","to":"first"}]});
    invalid(&document, "INVALID_NOTATION_SPAN", "/music/spans/line/0");
}

#[test]
fn lyric_chord_addresses_and_appearance_follow_the_representative() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"4","chord":[{"id":"low","note":"C4"},{"id":"high","note":"E4"}]}
    ]});
    document["lyrics"] = json!({"part":[{"words":[[{"note_id":"high","text":"la"}]]}]});
    document["appearance"] = json!({"lyric":[{"of":"high","line":1,"placement":"above"}]});
    let read = decode(&document).unwrap();
    let canonical: Value = serde_json::from_slice(&write(&read.score)).unwrap();
    assert_eq!(
        canonical["lyrics"]["part"][0]["words"][0][0]["note_id"],
        "low"
    );
    assert_eq!(canonical["appearance"]["lyric"][0]["of"], "low");
    assert!(read.notices.iter().any(
        |n| n.kind == "equivalent_spelling" && n.pointer == "/lyrics/part/0/words/0/0/note_id"
    ));
}

#[test]
fn state_return_requires_prior_reachable_value_in_its_scope() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] = json!({"dynamic":[
        {"id":"opening","scope":"staff","value":"f"},
        {"return_to":"opening","at":"2","scope":"staff","text":"come prima"}
    ]});
    decode(&document).unwrap();
    document["music"]["measures"][0]["directions"]["dynamic"][1]["scope"] = json!("voice");
    invalid(
        &document,
        "INVALID_STATE_RETURN",
        "/music/measures/0/directions/dynamic/1/return_to",
    );
}

#[test]
fn rests_accept_pause_marks_but_reject_fingering_and_let_ring() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"rest","type":"4","marks":["breath_mark","fermata"]}
    ]});
    decode(&document).unwrap();
    let mut bad_mark = document.clone();
    bad_mark["music"]["measures"][0]["voices"]["voice"][0]["marks"] = json!(["let_ring"]);
    invalid(
        &bad_mark,
        "INVALID_LET_RING_TARGET",
        "/music/measures/0/voices/voice/0/marks/0",
    );
    document["music"]["measures"][0]["voices"]["voice"][0]["fingering"] = json!("1");
    invalid(
        &document,
        "INVALID_FINGERING",
        "/music/measures/0/voices/voice/0/fingering",
    );
}

#[test]
fn arpeggio_reversals_normalize_and_overlapping_enclosures_refuse() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"4","chord":[{"id":"low","note":"C4"},{"id":"high","note":"E4"}]}
    ]});
    document["music"]["spans"] = json!({"arpeggio":[{"bottom":"high","top":"low"}]});
    let read = decode(&document).unwrap();
    let spans = read.score.document().music.spans.as_ref().unwrap();
    assert_eq!(spans.arpeggio.as_ref().unwrap()[0].bottom, "low");
    assert!(read
        .notices
        .iter()
        .any(|n| n.pointer == "/music/spans/arpeggio/0"));
    document["music"]["spans"]["non_arpeggiate"] = json!([{"bottom":"high","top":"high"}]);
    invalid(
        &document,
        "INVALID_ARPEGGIO_TARGET",
        "/music/spans/non_arpeggiate/0",
    );
}

#[test]
fn an_unreached_lyric_round_remains_printable() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"a","note":"C4","type":"4"}]});
    document["lyrics"] = json!({"part":[{"times":[4],"words":[[{"note_id":"a","text":"la"}]]}]});
    let read = decode(&document).unwrap();
    assert!(read
        .notices
        .iter()
        .any(|n| n.code == "LYRIC_TIMES_EXCEED_ROUTE" && n.pointer == "/lyrics/part/0/words/0/0"));
}

#[test]
fn registered_rules_emit_canonical_addresses() {
    let score = decode(&basic()).unwrap().score;
    assert_eq!(DerivationRule::ALL.len(), 65);
    assert_eq!(DERIVATION_RULES.len(), DerivationRule::ALL.len());
    let canonical = serde_json::to_value(score.document()).unwrap();
    for &rule in DerivationRule::ALL {
        let name = rule.name();
        assert_eq!(name.parse::<DerivationRule>(), Ok(rule));
        for prediction in score.derive(rule) {
            assert!(
                canonical.pointer(&prediction.address.pointer).is_some(),
                "{name} at {}",
                prediction.address.pointer
            );
        }
    }
    assert!("part_label_in_force".parse::<DerivationRule>().is_err());
    assert!("multi_rest_groups".parse::<DerivationRule>().is_err());
}

fn named_predictions(score: &Score, rule: DerivationRule) -> Value {
    Value::Array(
        score
            .derive(rule)
            .into_iter()
            .map(|row| json!([row.address.name.expect("named test target"), row.value]))
            .collect(),
    )
}

#[test]
fn beam_depth_and_stem_use_the_same_primary_component() {
    let mut document = basic();
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"staff":"staff", "name":"treble"}]});
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"a","note":"G4","type":"8"},
        {"id":"b","note":"E5","type":"8"},
        {"id":"c","note":"A4","type":"4"}
    ]});
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::BeamGrouping),
        json!([["a", 0], ["b", 1]])
    );
    assert_eq!(
        named_predictions(&score, DerivationRule::StemDirection),
        json!([["a", "down"], ["b", "down"], ["c", "up"]])
    );
}

#[test]
fn pitch_uses_the_clef_on_each_side_of_the_grace_list() {
    let mut document = basic();
    document["music"]["measures"][0]["context"] = json!({
        "clef":[{"staff":"staff","name":"treble"},{"at":"0","staff":"staff","name":"bass","after_graces":true}],
        "transpose":[{"part":"part","transpose":"-M2"}]
    });
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"attack","note":"C4","type":"4","graces":[{"id":"grace","note":"Bb3","type":"8"}]}
    ]});
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::WrittenPitch),
        json!([["attack", "D4"], ["grace", "C4"]])
    );
    assert_eq!(
        named_predictions(&score, DerivationRule::StaffHeight),
        json!([["attack", 11], ["grace", -2]])
    );
}

#[test]
fn tied_accidental_leaves_the_new_measure_unaltered() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first","time":"1/4","context":{"clef":[{"staff":"staff","name":"treble"}]},
            "voices":{"voice":[{"id":"a","note":"F#4","type":"4"}]}},
        {"id":"second","voices":{"voice":[{"id":"b","note":"F#4","type":"8"},{"id":"c","note":"F#4","type":"8"}]}}
    ]);
    document["music"]["spans"]["tie"] = json!([{"from":"a","to":"b"}]);
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::AccidentalDisplay),
        json!([
            ["a",{"alter":1}],["b",{"hidden":true}],["c",{"alter":1}]
        ])
    );
}

#[test]
fn written_pitch_and_key_validation_uses_the_effective_transposition() {
    let mut document = basic();
    let measure = &mut document["music"]["measures"][0];
    measure["context"] = json!({
        "clef":[{"staff":"staff","name":"treble"}],
        "transpose":[{"part":"part","transpose":"-M2"}],
        "key":[{"key":["Eb","Bb"]}]
    });
    measure["voices"] = json!({"voice":[{"id":"solo","note":"G9","type":"4"}]});
    invalid(
        &document,
        "UNSUPPORTED_NONTRADITIONAL_KEY_TRANSPOSITION",
        "/music/measures/0/context/key/0",
    );
    document["music"]["measures"][0]["context"]["transpose"][0]["key_signature"] = json!("none");
    invalid(
        &document,
        "INVALID_PITCH_SPELLING",
        "/music/measures/0/voices/voice/0/note",
    );
    document["music"]["measures"][0]["voices"]["voice"][0]["note"] = json!("Bb4");
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::WrittenPitch),
        json!([["solo", "C5"]])
    );
}

#[test]
fn a_written_join_on_the_lower_pair_needs_a_break_after_the_upper_note() {
    let source = include_bytes!(
        "../../../spec/tests/presentation/beam-grouping-written-continuation.mujson"
    );
    let score = crate::read(source).unwrap().score;
    assert_eq!(crate::drop_derived(&score).unwrap().count, 0);

    let mut document: Value = serde_json::from_slice(source).unwrap();
    document["appearance"]["beam"] = json!([{"of":"last","depth":1}]);
    assert_eq!(
        code_of(&document),
        Some("UNSUPPORTED_CROSS_STAFF_BEAM_SCOPE")
    );
}

#[test]
fn written_cross_staff_beam_keeps_its_voice_across_a_barline() {
    let mut document = basic();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    document["music"]["measures"] = json!([
        {"id":"first","time":"1/4","context":{"clef":[
            {"staff":"staff","name":"treble"},{"staff":"lower","name":"bass"}
        ]},"voices":{"voice":[{"space":"1/2"},{"id":"high","note":"E4","type":"8"}]}},
        {"id":"second","voices":{"voice":[{"id":"low","staff":"lower","note":"G3","type":"8"}]}}
    ]);
    document["appearance"]["beam"] = json!([{"of":"low","depth":1}]);
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::StemDirection),
        json!([["high", "down"], ["low", "up"]])
    );
}

#[test]
fn a_primary_beam_can_cover_an_internal_tuplet_space() {
    let mut document = basic();
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"staff":"staff", "name":"treble"}]});
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"tuplet":"3:2","items":[
            {"id":"a","note":"E4","type":"8"},
            {"space":"1/2"},
            {"id":"b","note":"F4","type":"8"}
        ]}
    ]});
    document["appearance"]["beam"] = json!([{"of":"b","depth":1}]);
    let score = decode(&document).unwrap().score;
    let values = score.derive(DerivationRule::TupletBracket);
    let [row] = values.as_slice() else {
        panic!("expected a tuplet prediction")
    };
    assert_eq!(row.address.pointer, "/music/measures/0/voices/voice/0");
    assert_eq!(
        row.address.subpart,
        Some(DerivationSubpart::Tuplet { depth: 1 })
    );
    assert_eq!(row.value, false);
}

#[test]
fn octave_transposition_does_not_create_a_unchanged_written_key_row() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"first","time":"1/4","context":{"clef":[{"staff":"staff","name":"treble"}],"key":[{"key":["F#"]}]}},
        {"id":"second","context":{"transpose":[{"part":"part","transpose":"+P8"}]}}
    ]);
    let score = decode(&document).unwrap().score;
    assert!(score.derive(DerivationRule::WrittenKeyInForce).is_empty());
}

#[test]
fn both_shared_stem_members_use_the_combined_heights() {
    let mut document = basic();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"other","staff":"staff"}]);
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"staff":"staff", "name":"treble"}]});
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[{"id":"up","note":"G4","type":"4"}],
        "other":[{"id":"down","note":"C4","type":"4"}]
    });
    document["appearance"]["shared_stem"] = json!([{"items":["up","down"]}]);
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::StemDirection),
        json!([["up", "up"], ["down", "up"]])
    );
}

#[test]
fn a_slur_ending_on_a_tail_grace_ranks_voices_on_the_left() {
    let mut document = basic();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"other","staff":"staff"}]);
    document["music"]["measures"] = json!([
        {"id":"first","time":"1/4","context":{"clef":[{"staff":"staff","name":"treble"}]},
          "voices":{
            "voice":[{"id":"main","note":"D4","type":"4",
                "tail_graces":[{"id":"tail","note":"G3","type":"8"}]}],
            "other":[{"note":"C3","type":"4"}]
          }},
        {"id":"second","voices":{"other":[{"note":"G4","type":"4"}]}}
    ]);
    document["music"]["spans"]["slur"] = json!([{"id":"curve","from":"main","to":"tail"}]);
    let score = decode(&document).unwrap().score;
    assert_eq!(
        named_predictions(&score, DerivationRule::OverlapVoiceRank),
        json!([["curve", [1, 2]]])
    );
    assert_eq!(
        named_predictions(&score, DerivationRule::SlurPlacement),
        json!([["curve", "above"]])
    );
}

#[test]
fn appearance_stacking_pins_use_the_effective_staff_side_and_mark_group() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[{"id":"note","note":"G4","type":"4","marks":["staccato","accent"]}]
    });
    document["music"]["measures"][0]["directions"] = json!({
        "dynamic":[{"id":"dynamic","value":"p"}],
        "text":[{"id":"word","staff":"staff","text":"dolce"}]
    });
    document["appearance"] = json!({
        "direction":[{"of":"dynamic","placement":"above","order":2}],
        "mark":[{"of":"note","mark":"accent","order":1}],
        "stem":[{"of":"note","direction":"up"}]
    });
    let score = decode(&document).unwrap().score;
    let values = score.derive(DerivationRule::StackingOrder);
    let note = json!({"pointer":"/music/measures/0/voices/voice/0", "name":"note"});
    assert_eq!(
        values
            .iter()
            .map(|row| row.value.clone())
            .collect::<Vec<_>>(),
        [
            json!([note, "Below", 2]),
            json!([note, "Below", 1]),
            json!([0, 1]),
            json!([0, 0]),
        ]
    );
    for (row, mark) in values.iter().zip([
        crate::schema::MarkKind::Staccato,
        crate::schema::MarkKind::Accent,
    ]) {
        assert_eq!(row.address.name.as_deref(), Some("note"));
        assert!(
            matches!(&row.address.subpart, Some(DerivationSubpart::Mark { mark: kind, .. }) if *kind == mark)
        );
    }
    assert_eq!(values[2].address.name.as_deref(), Some("dynamic"));
    assert_eq!(values[3].address.name.as_deref(), Some("word"));
    document["appearance"]["direction"][0]["placement"] = json!("below");
    invalid(
        &document,
        "INVALID_DIRECTION_ORDER",
        "/appearance/direction/0/order",
    );
    document["appearance"]["direction"][0]["placement"] = json!("above");
    document["appearance"]["mark"][0]["order"] = json!(3);
    invalid(&document, "INVALID_MARK_ORDER", "/appearance/mark/0/order");
}

#[test]
fn appearance_keeps_unprinted_styles_and_omits_first_grace_beam_default() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"whole","note":"C4","type":"1","graces":[{"id":"grace","note":"B3","type":"16"}]}
    ]});
    document["appearance"] = json!({
        "beam":[{"of":"grace","depth":0}],
        "stem":[{"of":"whole","color":"#0000FF"}]
    });
    let decoded = decode(&document).unwrap();
    let appearance = decoded.score.document().appearance.as_ref().unwrap();
    assert!(appearance.beam.is_none());
    assert_eq!(
        appearance.stem.as_ref().unwrap()[0].color.as_deref(),
        Some("#0000FF")
    );
    assert!(decoded
        .notices
        .iter()
        .any(|n| n.kind == "fixed_default" && n.pointer == "/appearance/beam/0/depth"));
    assert!(decoded
        .notices
        .iter()
        .any(|n| n.kind == "unprinted_component" && n.pointer == "/appearance/stem/0"));
    document["appearance"]["beam"][0]["depth"] = json!(1);
    invalid(
        &document,
        "INVALID_NOTATION_BEAM",
        "/appearance/beam/0/depth",
    );
}

#[test]
fn appearance_admits_only_applicable_fields_and_the_same_symbol_glyph() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"a","note":"F##4","type":"4"}]});
    document["music"]["measures"][0]["directions"] = json!({
        "harmony":[{"id":"chord","staff":"staff","value":"Caug"}]
    });
    document["appearance"] = json!({
        "accidental":[{"of":"a","smufl":"accidentalSharpSharp"}],
        "harmony_style":[{"of":"chord","augmented":"plus"}]
    });
    assert!(decode(&document).is_ok());
    document["appearance"]["accidental"][0]["smufl"] = json!("accidentalSharp");
    invalid(
        &document,
        "INVALID_ACCIDENTAL_SMUFL",
        "/appearance/accidental/0/smufl",
    );
    document["appearance"]["accidental"][0]["smufl"] = json!("accidentalDoubleSharp");
    document["appearance"]["harmony_style"][0]["minor"] = json!("minus");
    invalid(
        &document,
        "INAPPLICABLE_HARMONY_STYLE",
        "/appearance/harmony_style/0/minor",
    );
}

#[test]
fn printed_brackets_and_spread_have_one_canonical_spelling() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] = json!({
        "text":[{"id":"play","staff":"staff","text":"(*dolce*)"}]
    });
    document["music"]["spans"] = json!({"line":[
        {"id":"extension","from":"first","to":"first@end","text":"cres cendo"}
    ]});
    document["appearance"] = json!({"span":[{"of":"extension","spread":["cres"," cendo"]}]});
    let decoded = decode(&document).unwrap();
    let written = write(&decoded.score);
    let canonical: Value = serde_json::from_slice(&written).unwrap();
    assert_eq!(
        canonical["music"]["measures"][0]["directions"]["text"][0]["text"],
        "*dolce*"
    );
    assert_eq!(
        canonical["appearance"]["direction"],
        json!([{"of":"play","bracketed":"round"}])
    );
    assert_eq!(
        canonical["appearance"]["span"][0]["spread"],
        json!(["cres ", "cendo"])
    );
    assert_eq!(write(&read(&written).unwrap().score), written);
    document["music"]["spans"]["line"][0]["text"] = json!("x$$y");
    document["appearance"]["span"][0]["spread"] = json!(["x$", "$y"]);
    invalid(
        &document,
        "INVALID_LINE_SPREAD",
        "/appearance/span/0/spread",
    );
}

#[test]
fn lyric_elision_keeps_emphasis_on_each_side_of_the_glyph() {
    let source = r#"{
        "format_version":0,"derivation_rules":"standard/1",
        "music":{"parts":[{"id":"P","staves":[{"id":"s"}],"voices":[{"id":"v","staff":"s"}]}],
        "measures":[{"time":"4/4","voices":{"v":[{"id":"n","note":"C4","type":"1"}]}}]},
        "lyrics":{"P":[{"words":[[{"note_id":"n","text":"*y‿a*"}]]}]}
    }"#;
    let read = crate::read(source.as_bytes()).unwrap();
    let canonical = crate::write(&read.score);
    assert!(std::str::from_utf8(&canonical)
        .unwrap()
        .contains("*y*${lyricsElision}*a*"));
    assert_eq!(
        crate::write(&crate::read(&canonical).unwrap().score),
        canonical
    );
}

#[test]
fn parenthesized_metronome_default_is_canonical_on_first_write() {
    let source = r#"{
        "format_version":0,"derivation_rules":"standard/1",
        "music":{"parts":[{"staves":[{}],"voices":[]}],
        "measures":[{"time":"4/4","directions":{"tempo":[
            {"id":"tempo","text":"(${auto})","bpm":69}
        ]}}]}
    }"#;
    let canonical = crate::write(&crate::read(source.as_bytes()).unwrap().score);
    let text = std::str::from_utf8(&canonical).unwrap();
    assert!(!text.contains("${auto}"));
    assert!(text.contains(r#""bracketed": "round""#));
    assert_eq!(
        crate::write(&crate::read(&canonical).unwrap().score),
        canonical
    );
}

#[test]
fn tie_keeps_the_same_concert_key_through_a_transposition_change() {
    let mut doc = basic();
    doc["music"]["measures"] = json!([
        {"id":"first", "time":"1/4", "voices":{"voice":[{"id":"a","note":"C4","type":"4"}]}},
        {"id":"second","context":{"transpose":[{"part":"part","transpose":"+M2"}]},
         "voices":{"voice":[{"id":"b","note":"C4","type":"4"}]}}
    ]);
    doc["music"]["spans"]["tie"] = json!([{"from":"a","to":"b"}]);
    assert!(decode(&doc).is_ok());
    doc["music"]["measures"][1]["voices"]["voice"][0]["note"] = json!("Bb3");
    assert!(decode(&doc).is_err());
}

#[test]
fn grace_sounding_role_comes_from_all_host_heads() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"cue","note":"E4","type":"4","cue":true,
         "graces":[{"id":"cueGrace","note":"F#4","type":"8"}]},
        {"type":"4","chord":[{"note":"C4","cue":true},{"id":"main","note":"F#4"}],
         "graces":[{"id":"playedGrace","note":"F#4","type":"8"}]}
    ]});
    let read = decode(&doc).unwrap();
    let input = crate::derivations::Inputs::new(&read.score);
    let accidentals = crate::derivations::pitch::accidental_requirements(&input);
    let shows = |id| {
        let pointer = read.score.index().name(id).unwrap().pointer();
        accidentals
            .iter()
            .any(|(path, _, shows)| *path == pointer && *shows)
    };
    assert!(shows("cueGrace"));
    assert!(shows("playedGrace"));
    assert!(!shows("main"));
    doc["music"]["spans"]["tie"] = json!([{"from":"cueGrace","to":"playedGrace"}]);
    assert!(decode(&doc).is_err());
}

#[test]
fn author_name_equal_to_a_pointer_does_not_style_anonymous_head() {
    let mut doc = basic();
    doc["music"]["measures"][0]["context"]["clef"] = json!([{"staff":"staff","name":"treble"}]);
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"C4","type":"4","marks":["staccato"]},
        {"id":"/music/measures/0/voices/voice/0","note":"C4","type":"4","marks":["staccato"]}
    ]});
    doc["appearance"]["stem"] =
        json!([{"of":"/music/measures/0/voices/voice/0","direction":"down"}]);
    let score = decode(&doc).unwrap().score;
    let values = score.derive(DerivationRule::MarkPlacement);
    assert_eq!(values.len(), 2);
    assert_eq!(
        values[0].address.pointer,
        "/music/measures/0/voices/voice/0"
    );
    assert_eq!(values[0].address.name, None);
    assert_eq!(values[0].value, "below");
    assert_eq!(
        values[1].address.pointer,
        "/music/measures/0/voices/voice/1"
    );
    assert_eq!(
        values[1].address.name.as_deref(),
        Some("/music/measures/0/voices/voice/0")
    );
    assert_eq!(values[1].value, "above");
    assert!(matches!(
        values[1].address.subpart,
        Some(DerivationSubpart::Mark { .. })
    ));
}

#[test]
fn wavy_line_uses_the_paired_trill_side() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"note","note":"C4","type":"4","marks":["trill"]}]});
    doc["music"]["spans"]["line"] =
        json!([{"id":"line","from":"first","to":"first@1","scope":"staff"}]);
    doc["appearance"]["span"] = json!([{"of":"line","line_type":"wavy"}]);
    let side = |doc: &Value| {
        decode(doc)
            .unwrap()
            .score
            .derive(DerivationRule::DirectionPlacement)[0]
            .value
            .clone()
    };
    assert_eq!(side(&doc), "above");
    doc["appearance"]["mark"] = json!([{"of":"note","mark":"trill","placement":"below"}]);
    assert_eq!(side(&doc), "below");
    doc["appearance"]["mark"][0]["placement"] = json!("above");
    doc["appearance"]["span_end"] = json!([{"of":"line","end":"end","line_end":"down"}]);
    assert_eq!(side(&doc), "below");
}

#[test]
fn a_written_cross_staff_grace_join_creates_a_beam() {
    let mut doc = basic();
    doc["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"other"}]);
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"C4","type":"4","graces":[
            {"id":"a","note":"D4","type":"8"},
            {"id":"b","staff":"other","note":"E4","type":"8"}
        ]}
    ]});
    let printed = |doc: &Value| {
        let score = decode(doc).unwrap().score;
        let input = crate::derivations::Inputs::new(&score);
        let position = score.index().written_position("b").unwrap();
        let item = &score.index().measures()[0].voices[0].items[position.item.unwrap()];
        input.notation().beam_prints(&item.heads[0])
    };
    assert!(!printed(&doc));
    doc["appearance"]["beam"] = json!([{"of":"b","depth":1}]);
    assert!(printed(&doc));
}

#[test]
fn appearance_uses_staff_and_chord_list_order() {
    let mut doc = basic();
    doc["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"other"}]);
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"4","chord":[
            {"id":"a","staff":"other","note":"F4"},
            {"id":"b","note":"E4"},
            {"id":"c","note":"B3"}
        ]}
    ]});
    doc["appearance"]["notehead"] = json!([
        {"of":"c","color":"#110000"},{"of":"a","color":"#110000"},{"of":"b","color":"#110000"}
    ]);
    let output = decode(&doc).unwrap();
    let appearance = output.score.document().appearance.as_ref().unwrap();
    let names: Vec<_> = appearance
        .notehead
        .as_ref()
        .unwrap()
        .iter()
        .map(|style| style.of.as_str())
        .collect();
    assert_eq!(names, ["b", "c", "a"]);
    assert!(output
        .notices
        .iter()
        .any(|notice| notice.kind == "record_order" && notice.pointer == "/appearance/notehead"));
}

#[test]
fn bpm_range_applies_after_exact_decimal_reduction() {
    let mut doc = basic();
    doc["music"]["measures"][0]["directions"]["tempo"] =
        json!([{"bpm":100.0009765625, "beat":"4"}]);
    let score = decode(&doc).unwrap().score;
    let bytes = write(&score);
    assert!(String::from_utf8_lossy(&bytes).contains("100.0009765625"));
    assert_eq!(write(&read(&bytes).unwrap().score), bytes);
}

#[test]
fn refuses_duplicate_pitch_heads_on_one_chord_staff() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"4","chord":[{"note":"C4"},{"note":"C4"}]}
    ]});
    invalid(
        &doc,
        "INVALID_CHORD",
        "/music/measures/0/voices/voice/0/chord/1",
    );
}

#[test]
fn forward_line_needs_both_cuts_on_an_actual_reading() {
    let mut doc = basic();
    doc["music"]["measures"] = json!([{"id":"first","time":"4/4"},{"id":"skipped"},{"id":"last"}]);
    doc["music"]["routes"]["target"] = json!([{"id":"target","at":"last"}]);
    doc["music"]["routes"]["jump"] =
        json!([{"at":"first@end","to":{"target":"target"},"text":"Skip"}]);
    doc["music"]["spans"]["line"] = json!([{"from":"skipped","to":"last@end"}]);
    invalid(&doc, "INVALID_NOTATION_SPAN", "/music/spans/line/0");
    doc["music"]["spans"]["line"][0]["from"] = json!("last@1");
    decode(&doc).unwrap();
}

#[test]
fn written_pitch_error_resolves_to_input_after_spaces_merge() {
    let mut doc = basic();
    doc["music"]["measures"][0]["context"]["transpose"] =
        json!([{"part":"part","transpose":"-P8"}]);
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"space":"1"},{"space":"1"},{"note":"C9","type":"4"}
    ]});
    invalid(
        &doc,
        "INVALID_PITCH_SPELLING",
        "/music/measures/0/voices/voice/2/note",
    );
}

#[test]
fn program_built_document_has_no_input_spelling_notices() {
    let mut doc = basic();
    doc["derivation_rules"] = json!("com.example.publisher/1");
    doc["music"]["measures"][0]["length"] = json!("4/1");
    let from_bytes = decode(&doc).unwrap();
    assert!(from_bytes
        .notices
        .iter()
        .any(|row| row.code == "NONCANONICAL_INPUT"));
    let checked = check_with_notices(serde_json::from_value(doc).unwrap()).unwrap();
    assert_eq!(checked.notices.len(), 1);
    assert_eq!(checked.notices[0].code, "UNKNOWN_DERIVATION_RULES");
}

#[test]
fn notice_collection_refuses_excess_findings_with_a_resource_category() {
    let mut doc = basic();
    doc["music"]["measures"][0]["directions"]["tempo"] = json!((0..17_000)
        .map(|_| json!({"beat":"4", "bpm":100}))
        .collect::<Vec<_>>());
    let error = decode(&doc).unwrap_err();
    assert_eq!(
        error.diagnostics[0].category(),
        Some(DiagnosticCategory::ResourceLimit)
    );
    assert_eq!(error.diagnostics[0].code, "RESOURCE_LIMIT");
}

#[test]
fn owned_reading_exposes_consistent_visits_and_handles_absent_bar_queries() {
    let score = decode(&basic()).unwrap().score;
    let route = crate::interop::authored_reading(
        &score.document().music.measures,
        &schema::Routes::default(),
    )
    .unwrap();
    assert_eq!(route.visits_to(0).count(), 1);
    assert!(route.visits_to(usize::MAX).next().is_none());
    assert_eq!(route.into_visits().len(), 1);
}

#[test]
fn nested_repeat_membership_is_charged_before_route_expansion() {
    let count = 3_000;
    let measures: Vec<schema::Measure> = (0..count)
        .map(|i| schema::Measure {
            id: Some(format!("m{i}")),
            time: (i == 0).then(|| "1/4".into()),
            ..Default::default()
        })
        .collect();
    let routes = schema::Routes {
        repeat: Some(
            (0..count)
                .map(|last| schema::Repeat {
                    id: None,
                    measures: ["m0".into(), format!("m{last}")],
                    rounds: None,
                    endings: None,
                    signs: None,
                })
                .collect(),
        ),
        ..Default::default()
    };
    let refused = crate::interop::authored_reading(&measures, &routes).unwrap_err();
    assert_eq!(refused.category(), Some(DiagnosticCategory::ResourceLimit));
    assert_eq!(refused.code, "RESOURCE_LIMIT");
}

#[test]
fn normalized_singleton_chord_reports_the_original_head_field() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"4", "chord":[{"note":"not-a-pitch"}]}
    ]});
    invalid(
        &doc,
        "INVALID_INSTRUMENT",
        "/music/measures/0/voices/voice/0/chord/0/note",
    );
}

#[test]
fn rejects_a_document_whose_canonical_layout_exceeds_the_byte_budget() {
    use crate::decode::Wire;

    let mut source = basic();
    source["metadata"] = json!({"title":"Quote: \"é\"\n楽譜", "remarks":"é♯".repeat(12)});
    let document: Document = serde_json::from_value(source).unwrap();
    let compact = serde_json::to_vec(&document).unwrap();
    let score = read(&compact).unwrap().score;
    let canonical = write(&score);
    assert_eq!(document.compact_len(), compact.len());
    assert!(canonical.len() > compact.len());
    assert_eq!(
        crate::admit(&compact, true, compact.len())
            .unwrap_err()
            .diagnostics[0]
            .code,
        RESOURCE_LIMIT,
    );
    assert_eq!(
        crate::authored::check(document.clone(), compact.len())
            .unwrap_err()
            .diagnostics[0]
            .code,
        RESOURCE_LIMIT,
    );
    let checked = crate::authored::check(document, canonical.len()).unwrap();
    assert_eq!(write(&checked.score), canonical);
    assert!(crate::admit(&canonical, true, canonical.len()).is_ok());
}

#[test]
fn rejects_duplicate_programmatic_voice_keys_with_the_same_location_as_input() {
    let mut source = basic();
    source["music"]["measures"][0]["voices"] = json!({"voice":[{"note":"C4","type":"4"}]});
    let mut document: Document = serde_json::from_value(source).unwrap();
    let rows = &mut document.music.measures[0].voices.as_mut().unwrap().0;
    rows.push(rows[0].clone());
    let bytes = serde_json::to_vec(&document).unwrap();
    assert_eq!(check(document).unwrap_err(), read(&bytes).unwrap_err());
}

#[test]
fn multi_rest_groups_split_at_fermata_and_system_breaks() {
    let mut doc = basic();
    doc["music"]["measures"] = json!([
        {"time":"4/4","voices":{"voice":[{"note":"rest","type":"measure"}]}},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]},"barlines":[{"marks":["fermata"]}]},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]}},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]}},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]}},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]}}
    ]);
    doc["appearance"]["global"]["multi_rest"] = json!("condense");
    let score = decode(&doc).unwrap().score;
    let runs = score.multi_rest_groups(&[0], &std::collections::BTreeSet::from([4]));
    assert_eq!(
        runs,
        std::collections::BTreeMap::from([(0, 2), (2, 2), (4, 2)])
    );
}

#[test]
fn short_grace_beam_addresses_the_representative_head() {
    let mut doc = basic();
    doc["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"other"}]);
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"C4","type":"4","graces":[
            {"type":"16","chord":[{"id":"high","note":"G4"},{"id":"low","note":"C4"}]},
            {"id":"next","staff":"other","note":"G4","type":"8"}
        ]}
    ]});
    doc["appearance"] = json!({
        "beam":[{"of":"next","depth":1}],
        "hook":[{"of":"low","level":2,"side":"right"}],
    });
    let score = decode(&doc).unwrap().score;
    let hooks = score.derive(DerivationRule::BeamHooks);
    let [hook] = hooks.as_slice() else {
        panic!("expected one short-beam hook")
    };
    assert_eq!(
        hook.address.pointer,
        "/music/measures/0/voices/voice/0/graces/0/chord/1"
    );
    assert_eq!(hook.address.name.as_deref(), Some("low"));
    assert_eq!(
        hook.address.subpart,
        Some(DerivationSubpart::BeamHook { level: 2 })
    );
    assert_eq!(hook.value, json!({"level":2,"side":"right"}));
}

#[test]
fn position_line_can_start_at_an_immediately_departed_cut() {
    let mut doc = basic();
    doc["music"]["measures"] = json!([{"id":"first","time":"4/4"},{"id":"middle"},{"id":"last"}]);
    doc["music"]["routes"]["target"] = json!([{"id":"target","at":"last"}]);
    doc["music"]["routes"]["jump"] =
        json!([{"at":"middle","to":{"target":"target"},"text":"Skip"}]);
    doc["music"]["spans"]["line"] = json!([{"from":"middle","to":"last@end"}]);
    let score = decode(&doc).unwrap().score;
    assert_eq!(
        score
            .routes()
            .printed()
            .visits()
            .iter()
            .map(|visit| visit.measure)
            .collect::<Vec<_>>(),
        [0, 2]
    );

    doc["music"]["spans"]["line"] = json!([{"from":"first@end","to":"middle"}]);
    invalid(&doc, "INVALID_NOTATION_SPAN", "/music/spans/line/0");
    doc["music"]["spans"]["line"] = json!([{"from":"middle","to":"first@end"}]);
    invalid(&doc, "INVALID_NOTATION_SPAN", "/music/spans/line/0");
}

#[test]
fn multi_rest_groups_require_a_rest_on_anonymous_declared_staves() {
    let mut doc = basic();
    doc["music"]["measures"] = json!([
        {"time":"4/4","voices":{"voice":[{"note":"rest","type":"measure"}]}},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]}}
    ]);
    let runs = |doc: &Value| {
        decode(doc)
            .unwrap()
            .score
            .multi_rest_groups(&[0], &Default::default())
    };
    assert!(runs(&doc).is_empty());
    doc["appearance"]["global"]["multi_rest"] = json!("condense");
    assert_eq!(runs(&doc).get(&0), Some(&2));
    doc["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{}]);
    assert!(runs(&doc).is_empty());
    doc["music"]["parts"][0]["staves"][1]["id"] = json!("unused");
    assert!(runs(&doc).is_empty());
}

#[test]
fn jump_arrivals_identify_the_canonical_rows_after_reordering() {
    let mut doc = basic();
    doc["music"]["measures"] = json!([
        {"id":"first","time":"4/4"},{"id":"second"}
    ]);
    doc["music"]["routes"]["jump"] = json!([
        {"at":"second@end","to":"end"},
        {"id":"early","at":"first@end","to":"end"}
    ]);
    let score = decode(&doc).unwrap().score;
    let by_pointer = |score: &Score| {
        score
            .routes()
            .printed()
            .jump_arrivals()
            .map(|row| {
                (
                    row.pointer.to_owned(),
                    (row.name.map(str::to_owned), row.arrivals.clone()),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let arrivals = by_pointer(&score);
    assert_eq!(
        arrivals["/music/routes/jump/0"],
        (Some("early".into()), [1].into())
    );
    assert_eq!(arrivals["/music/routes/jump/1"], (None, [].into()));
    assert_eq!(arrivals, by_pointer(&read(&write(&score)).unwrap().score));
}

#[test]
fn reordered_marks_report_the_original_mark_and_item_slot() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"space":"1"},{"space":"1"},
        {"id":"with-marks","note":"C4","type":"4",
         "marks":[{"other_articulation":{"texts":["(x)"]}},"staccato"]}
    ]});
    let read = decode(&doc).unwrap();
    assert!(read
        .notices
        .iter()
        .any(|row| row.kind == "equivalent_spelling"
            && row.pointer
                == "/music/measures/0/voices/voice/2/marks/0/other_articulation/texts/0"));
}

#[test]
fn closed_style_vocabulary_retains_wire_defaults_and_diagnostics() {
    let mut doc = basic();
    doc["appearance"]["global"] = json!({
        "stem_policy":"standard","beam_policy":"standard",
        "tuplet_bracket_shape":"straight","multi_rest":"separate","pedal_style":"sign"
    });
    let read = decode(&doc).unwrap();
    assert_eq!(
        read.notices
            .iter()
            .filter(|row| row.kind == "fixed_default")
            .count(),
        5
    );
    for (rule, value) in [
        (
            DerivationRule::PartNotationPolicy,
            json!({"stem_policy":"standard","beam_policy":"standard"}),
        ),
        (DerivationRule::TupletBracketShape, json!("straight")),
        (DerivationRule::MultiRest, json!("separate")),
        (DerivationRule::PedalStyle, json!("sign")),
    ] {
        assert_eq!(read.score.derive(rule)[0].value, value);
    }
    doc["appearance"]["global"]["stem_policy"] = json!("force-up");
    invalid(
        &doc,
        "INVALID_APPEARANCE_PROPERTIES",
        "/appearance/global/stem_policy",
    );
}

#[test]
fn routes_share_long_jump_names_and_reuse_compact_tie_endpoints() {
    let mut doc = basic();
    let voice = format!("voice{}", "v".repeat(32 * 1024));
    let fine = format!("fine{}", "j".repeat(32 * 1024));
    doc["music"]["parts"][0]["voices"][0]["id"] = json!(voice);
    doc["music"]["measures"] = json!([
        {"id":"body","time":"4/4","voices":{(&voice):[
            {"id":"front","note":"C4","type":"2"},{"id":"back","note":"C4","type":"2"}
        ]}},
        {"id":"before-fine","directions":{"text":[{"id":"sign","staff":"staff","text":"Repeat if desired"}]}},
        {"id":"finish"}
    ]);
    doc["music"]["spans"]["tie"] = json!([{"from":"front","to":"back"}]);
    doc["music"]["routes"] = json!({
        "repeat":[{"measures":["body","body"],"rounds":32},
                  {"measures":["before-fine","before-fine"],"rounds":"optional","signs":["sign"]}],
        "jump":[{"id":fine,"at":"finish@end","to":"end"}]
    });
    let score = decode(&doc).unwrap().score;
    let routes = score.routes();
    let printed = routes.printed().jump_arrivals().next().unwrap();
    let (_, alternative) = routes.alternative_routes().next().unwrap();
    let other_arrival = alternative.jump_arrivals().next().unwrap();
    assert_eq!(printed.name, Some(fine.as_str()));
    assert!(std::ptr::eq(
        printed.name.unwrap(),
        other_arrival.name.unwrap()
    ));
    assert!(std::ptr::eq(printed.pointer, other_arrival.pointer));
    assert_eq!(printed.arrivals, &[1].into());
    assert_eq!(other_arrival.arrivals, &[1].into());

    assert_eq!(routes.tie_edges.len(), 2);
    let mut written_endpoints = std::collections::BTreeSet::new();
    for reading in &routes.tie_edges {
        assert_eq!(reading.len(), 32);
        for (&(visit, back), predecessors) in reading {
            let &[(previous, front)] = predecessors.as_slice() else {
                panic!("each connection must have one predecessor");
            };
            assert_eq!(previous, visit);
            written_endpoints.insert(front);
            written_endpoints.insert(back);
        }
    }
    assert_eq!(written_endpoints.len(), 2);
    for id in written_endpoints {
        let head = crate::semantic::Head::indexed(score.index(), id);
        assert!(head.head.pointer.contains(&voice));
    }
    assert_eq!(std::mem::size_of::<crate::index::HeadId>(), 4);
    assert!(std::mem::size_of::<crate::routes::HeadVisit>() <= 2 * std::mem::size_of::<usize>());
}

#[test]
fn multi_rest_groups_cover_independent_ossia_staves_only_while_printed() {
    let mut doc = basic();
    doc["music"]["parts"][0]["ossia"] = json!([{
        "id":"ossia","kind":"decoration","staves":[{"id":"tiny","host":"staff"}]
    }]);
    doc["music"]["parts"][0]["voices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"alt","staff":"tiny"}));
    doc["music"]["measures"] = json!([
        {"time":"4/4","voices":{
            "voice":[{"note":"rest","type":"measure"}],
            "alt":[{"note":"rest","type":"1"}]
        }},
        {"voices":{"voice":[{"note":"rest","type":"measure"}]}}
    ]);
    doc["appearance"]["global"]["multi_rest"] = json!("condense");
    let runs = |doc: &Value| {
        decode(doc)
            .unwrap()
            .score
            .multi_rest_groups(&[0], &Default::default())
    };
    assert_eq!(runs(&doc).get(&0), Some(&2));

    doc["music"]["measures"][0]["voices"]["alt"][0]["note"] = json!("C4");
    assert!(runs(&doc).is_empty());
    doc["music"]["parts"][0]["ossia"][0]["kind"] = json!("choice");
    assert!(runs(&doc).is_empty());
    doc["appearance"]["ossia"] = json!([{"of":"ossia","side":"same_staff"}]);
    assert!(runs(&doc).is_empty());

    doc["music"]["parts"][0]["ossia"][0]["kind"] = json!("decoration");
    doc["appearance"].as_object_mut().unwrap().remove("ossia");
    doc["music"]["measures"][0]["voices"]["alt"][0]["note"] = json!("rest");
    doc["music"]["measures"].as_array_mut().unwrap().extend([
        json!({"voices":{"voice":[{"note":"rest","type":"measure"}],"alt":[{"note":"rest","type":"1"}]}}),
        json!({"voices":{"voice":[{"note":"rest","type":"measure"}]}}),
    ]);
    // The blank second bar still prints the ossia staff. The fourth bar does not.
    assert_eq!(runs(&doc), [(2, 2)].into());
}

#[test]
fn detailed_marks_have_their_kind_spelling() {
    for mark in [
        json!({"fermata":{}}),
        json!({"other_articulation":{"texts":["x"]}}),
        json!({"other_ornament":{"text":"x"}}),
        json!({"trill":{}}),
        json!({"mordent":{}}),
        json!({"inverted_mordent":{}}),
        json!({"turn":{}}),
        json!({"inverted_turn":{}}),
        json!({"delayed_turn":{}}),
        json!({"delayed_inverted_turn":{}}),
        json!({"accidental_mark":{"accidental":"sharp"}}),
    ] {
        let parsed: schema::Mark = serde_json::from_value(mark).unwrap();
        let detailed = serde_json::to_value(&parsed).unwrap();
        let tag = detailed.as_object().unwrap().keys().next().unwrap();
        assert_eq!(tag, parsed.kind().as_str());
    }
}

#[test]
fn placement_rejections_match_the_record_using_the_vocabulary() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"note","note":"C4","type":"1","marks":[{"mordent":{"approach":"left"}}]}
    ]});
    invalid(
        &doc,
        "INVALID_MARK",
        "/music/measures/0/voices/voice/0/marks/0/mordent/approach",
    );
    doc["music"]["measures"][0]["voices"]["voice"][0]["marks"][0]["mordent"]["approach"] =
        json!("above");
    doc["appearance"]["mark"] = json!([{"of":"note","mark":"mordent","placement":"left"}]);
    invalid(
        &doc,
        "INVALID_APPEARANCE_PROPERTIES",
        "/appearance/mark/0/placement",
    );
}

#[test]
fn surviving_appearance_row_maps_to_its_slot_before_default_removal() {
    let mut doc = basic();
    doc["music"]["measures"][0]["voices"] = json!({"voice":[
        {"note":"C4","type":"4","graces":[
            {"id":"g1","note":"G4","type":"8"},{"id":"g2","note":"A4","type":"8"}
        ]}
    ]});
    doc["appearance"]["beam"] = json!([{"of":"g1","depth":0},{"of":"g2","depth":1}]);
    let (read, paths) =
        crate::interop::check_with_source_paths(serde_json::from_value(doc).unwrap()).unwrap();
    let rows = read
        .score
        .document()
        .appearance
        .as_ref()
        .unwrap()
        .beam
        .as_ref()
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].of, "g2");
    assert_eq!(paths.original("/appearance/beam/0"), "/appearance/beam/1");
    assert_eq!(
        paths.original("/appearance/beam/0/depth"),
        "/appearance/beam/1/depth"
    );
}

#[test]
fn head_ids_follow_measure_and_canonical_voice_declaration_order() {
    let mut doc = basic();
    doc["music"]["parts"][0]["ossia"] = json!([{
        "id":"ossia","kind":"decoration","staves":[{"id":"tiny","host":"staff"}]
    }]);
    doc["music"]["parts"][0]["voices"] = json!([
        {"id":"z","staff":"staff"},{"id":"a","staff":"tiny"},{"id":"b","staff":"staff"}
    ]);
    let voice_rows = json!({
        "a":[{"note":"E4","type":"1"}],
        "b":[{"note":"D4","type":"1"}],
        "z":[{"note":"C4","type":"1"}]
    });
    let mut bars = vec![json!({"voices":voice_rows}); 11];
    bars[0]["time"] = json!("4/4");
    doc["music"]["measures"] = json!(bars);
    let score = decode(&doc).unwrap().score;
    for (m, bar) in score.index().measures().iter().enumerate() {
        for (v, name) in ["z", "b", "a"].into_iter().enumerate() {
            let id = crate::index::HeadId(u32::try_from(m * 3 + v).unwrap());
            let head = crate::semantic::Head::indexed(score.index(), id);
            assert_eq!(head.head.position.measure, m);
            assert_eq!(head.voice.name, name);
            assert_eq!(bar.voices[v].items[0].heads[0].id, id);
        }
    }
}

#[test]
fn accidental_state_uses_any_matching_predecessor_on_the_receiving_staff() {
    let mut doc = basic();
    doc["music"]["parts"][0]["staves"] = json!([{"id":"upper"},{"id":"lower"}]);
    doc["music"]["measures"][0]["context"]["clef"] =
        json!([{"staff":"upper","name":"treble"},{"staff":"lower","name":"treble"}]);
    doc["music"]["measures"][0]["voices"] = json!({
        "z":[{"id":"across","note":"F#4","type":"4"}],
        "a":[{"id":"local","note":"F#4","type":"4"},{"id":"held","note":"F#4","type":"4"},
            {"id":"observe","note":"F4","type":"4"},{"note":"C4","type":"4"}],
        "n":[{"space":"1/2"},{"note":"F4","type":"8"}],
    });
    let assert_signs = |doc: &Value| {
        let read = decode(doc).unwrap();
        let signs: std::collections::BTreeMap<_, _> = read
            .score
            .derive(DerivationRule::AccidentalDisplay)
            .into_iter()
            .filter_map(|row| Some((row.address.name?, row.value)))
            .collect();
        assert_eq!(signs["held"], json!({"hidden":true}));
        assert_eq!(signs["observe"], json!({"alter":0}));
    };
    for voices in [
        [("z", "lower"), ("a", "upper"), ("n", "upper")],
        [("a", "upper"), ("z", "lower"), ("n", "upper")],
    ] {
        doc["music"]["parts"][0]["voices"] =
            json!(voices.map(|(id, staff)| json!({"id":id,"staff":staff})));
        for fronts in [["local", "across"], ["across", "local"]] {
            doc["music"]["spans"]["tie"] =
                json!(fronts.map(|from| json!({"from":from,"to":"held"})));
            assert_signs(&doc);
            // An unrelated conditional head makes the same ties run on the route.
            doc["music"]["measures"][0]["voices"]["a"][3]["times"] = json!([1]);
            assert_signs(&doc);
            doc["music"]["measures"][0]["voices"]["a"][3]
                .as_object_mut()
                .unwrap()
                .remove("times");
        }
    }
}

#[test]
fn an_ossia_choice_refusal_preserves_the_input_declaration_slot() {
    let mut doc = basic();
    doc["music"]["parts"][0]["ossia"] = json!([
        {"id":"late","kind":"choice","staves":[{"id":"late-staff","host":"staff"}]},
        {"id":"early","kind":"choice","staves":[{"id":"early-staff","host":"staff"}]},
    ]);
    doc["music"]["parts"][0]["voices"] = json!([
        {"id":"late-voice","staff":"late-staff"},
        {"id":"early-voice","staff":"early-staff"},
        {"id":"voice","staff":"staff"},
    ]);
    doc["music"]["measures"][0]["voices"] = json!({
        "late-voice":[{"space":"2"},{"note":"G4","type":"2"}],
        "early-voice":[{"note":"D4","type":"1"}],
        "voice":[{"note":"C4","type":"2"},{"note":"C4","type":"2"}],
    });
    invalid(&doc, "OVERLAPPING_OSSIA_CHOICES", "/music/parts/0/ossia/0");

    doc["music"]["measures"][0]["voices"]["early-voice"][0]["type"] = json!("2");
    let score = decode(&doc).unwrap().score;
    assert_eq!(
        score.index().measures()[0]
            .voices
            .iter()
            .map(|voice| voice.name.as_str())
            .collect::<Vec<_>>(),
        ["voice", "early-voice", "late-voice"]
    );
    let late = score
        .routes()
        .choice_points()
        .iter()
        .find(|row| row.id.as_deref() == Some("late"))
        .unwrap();
    assert_eq!(late.pointer, "/music/parts/0/ossia/1");
}

#[test]
fn a_routed_refusal_keeps_its_slot_when_spans_are_sorted_after_checking() {
    let mut doc = basic();
    doc["music"]["spans"]["line"] = json!([
        {"from":"first@3","to":"first@2"},
        {"from":"first@1","to":"first@2"},
    ]);
    invalid(&doc, "INVALID_NOTATION_SPAN", "/music/spans/line/0");
}

#[test]
fn appearance_fixed_defaults_cover_courtesy_and_ossia_size() {
    let mut document = basic();
    document["music"]["parts"][0]["ossia"] = json!([{
        "id":"easy", "kind":"decoration","staves":[{"id":"tiny","host":"staff"}]
    }]);
    document["music"]["parts"][0]["voices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"alt","staff":"tiny"}));
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"staff":"staff","name":"treble"}]});
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[{"id":"n1","note":"C#4","type":"1"}],
        "alt":[{"note":"D4","type":"1"}]
    });
    document["appearance"] = json!({
        "accidental":[{"of":"n1","courtesy":false}],
        "ossia":[{"of":"easy","size":"cue"}]
    });
    let parsed = decode(&document).unwrap();
    let defaults: Vec<_> = parsed
        .notices
        .iter()
        .filter(|row| row.kind == "fixed_default")
        .map(|row| row.pointer.as_str())
        .collect();
    assert_eq!(
        defaults,
        [
            "/appearance/accidental/0/courtesy",
            "/appearance/ossia/0/size"
        ]
    );
    assert!(parsed.score.document().appearance.is_none());

    document["appearance"] = json!({"ossia":[{"of":"easy","size":"grace_cue"}]});
    invalid(
        &document,
        "INVALID_APPEARANCE_PROPERTIES",
        "/appearance/ossia/0/size",
    );
}

#[test]
fn format_limits_and_missing_values_use_the_codes_of_their_records() {
    let mut document = basic();
    let mut tuplet = json!({"note":"C4", "type":"16"});
    for _ in 0..5 {
        tuplet = json!({"tuplet":"1:1", "items":[tuplet]});
    }
    document["music"]["measures"][0]["voices"] = json!({"voice":[tuplet]});
    let refusal = decode(&document).unwrap_err();
    assert_eq!(refusal.diagnostics[0].code, "INVALID_TUPLET");
    assert_eq!(refusal.diagnostics[0].category(), None);

    let mut document = basic();
    document["metadata"] = json!({"title": "x".repeat(4 * 1024 * 1024 + 1)});
    invalid(&document, "INVALID_SCORE_METADATA", "/metadata/title");

    let mut document = basic();
    document["music"]["spans"] = json!({"pedal":[{"from":"first","to":"first@end","part":"part"}]});
    invalid(&document, "INVALID_PEDAL_SPAN", "/music/spans/pedal/0/kind");

    let mut document = basic();
    document["score"] = json!({});
    document["performance"] = json!({});
    invalid(&document, "INVALID_JSON", "/score");
}

#[test]
fn measure_rules_use_the_codes_of_their_fields() {
    let mut untimed = basic();
    untimed["music"]["measures"][0]
        .as_object_mut()
        .unwrap()
        .remove("time");
    invalid(&untimed, "INVALID_TIME_SIGNATURE", "/music/measures/0");
    let mut free = basic();
    free["music"]["measures"][0]["time"] = json!("senza_misura");
    invalid(&free, "INVALID_DURATION", "/music/measures/0");
    free["music"]["measures"][0]["length"] = json!("4");
    free["appearance"] = json!({"time_form":[{"of":"first","grouping":"2+2/4"}]});
    let grouping = "/appearance/time_form/0/grouping";
    invalid(&free, "INVALID_METER_GROUPING", grouping);
    free["music"]["measures"][0]["time"] = json!("4/4");
    assert!(decode(&free).is_ok());
    for wrong in ["2+3/4", "2+2", "2+0+2/4", "senza_misura", ""] {
        free["appearance"]["time_form"][0]["grouping"] = json!(wrong);
        invalid(&free, "INVALID_METER_GROUPING", grouping);
    }
}

/// The numbers of the notes of a voice at which a beam begins.
fn beam_starts(document: &Value, voice: &str) -> Vec<usize> {
    let score = decode(document).unwrap().score;
    let depths = score.derive(DerivationRule::BeamGrouping).into_iter();
    let depths = depths.filter(|row| row.address.pointer.contains(&format!("/{voice}/")));
    let starts = depths.enumerate().filter(|(_, row)| row.value == json!(0));
    starts.map(|(i, _)| i).collect()
}

#[test]
fn beat_groups_belong_to_a_written_time_signature() {
    let eighths = json!(vec![json!({"note":"C5","type":"8"}); 8]);
    let bar = json!({"voices":{"v":eighths,"r":eighths,"l":eighths}});
    let mut bars = vec![bar; 4];
    bars[0]["time"] = json!("4/4");
    bars[2]["time"] = json!("4/4");
    bars[3]["context"] = json!({"time":[{"scope":"lh","time":"4/4"}]});
    let mut document = singer_and_piano(json!(bars));
    let starts = |document: &Value, voice| {
        let starts = beam_starts(document, voice);
        let bar = |m: usize| {
            let starts = starts.iter().filter(|&&i| i / 8 == m);
            starts.map(|&i| i % 8).collect::<Vec<_>>()
        };
        [0, 1, 2, 3].map(bar)
    };
    let (plain, groups) = (vec![0, 4], vec![0, 3, 6]);
    // They hold up to the next written time signature, also when it is the same.
    document["appearance"] = json!({"time_form":[{"of":"m0","grouping":"3+3+2/8"}]});
    let held = [&groups, &groups, &plain, &plain].map(Clone::clone);
    assert_eq!(starts(&document, "v"), held);
    assert_eq!(starts(&document, "r"), held);
    // The narrowest row counts, and a new time signature of one staff is a new start for it.
    document["appearance"] = json!({"time_form":[{"of":"m2","form":"none","grouping":"3+3+2/8"},
        {"of":"m2","scope":"q","form":"common"},{"of":"m2","scope":"rh","grouping":"2+2/4"}]});
    let two = vec![0, 4];
    let held = |a: &Vec<usize>, b: &Vec<usize>| [&plain, &plain, a, b].map(Clone::clone);
    assert_eq!(starts(&document, "v"), held(&groups, &groups));
    assert_eq!(starts(&document, "r"), held(&two, &two));
    assert_eq!(starts(&document, "l"), held(&groups, &plain));
    // A row about the signature of the measure says nothing about that of a staff.
    document["music"]["measures"][2]["context"] =
        json!({"time":[{"scope":"rh","time":"4/4"},{"scope":"lh","time":"4/4"}]});
    document["appearance"] = json!({"time_form":[{"of":"m2","grouping":"3+3+2/8"},
        {"of":"m2","scope":"q","grouping":"1+7/8"},{"of":"m2","scope":"lh","grouping":"2+2/4"}]});
    assert_eq!(starts(&document, "v"), held(&groups, &groups));
    assert_eq!(starts(&document, "r"), held(&plain, &plain));
    assert_eq!(starts(&document, "l"), held(&two, &plain));
    document["appearance"] = json!({"time_form":[{"of":"m1","grouping":"3+3+2/8"}]});
    invalid(&document, "INVALID_TIME_FORM", "/appearance/time_form/0/of");
    document["appearance"] = json!({"time_form":[{"of":"m3","scope":"rh","grouping":"3+3+2/8"}]});
    invalid(&document, "INVALID_TIME_FORM", "/appearance/time_form/0/of");
}

#[test]
fn a_measure_that_is_not_counted_prints_no_number() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"a","time":"4/4","length":"1","align":"right"}, {"id":"b"},
        {"id":"c","numbered":false}, {"id":"d","length":"1","align":"right","numbered":true}
    ]);
    let score = decode(&document).unwrap().score;
    let labels = score.derive(DerivationRule::MeasureLabel).into_iter();
    assert_eq!(
        labels.map(|row| row.value).collect::<Vec<_>>(),
        ["", "1", "", "2"]
    );
    // `${auto}` is the number also where none is printed without it.
    let rows = |texts: [&str; 4]| {
        let rows = ["a", "b", "c", "d"].iter().zip(texts);
        let rows: Vec<_> = rows
            .map(|(of, text)| json!({"of":of,"text":text}))
            .collect();
        json!({ "measure": rows })
    };
    document["appearance"] = rows(["${auto}", "${auto}", "${auto}a", "2"]);
    let kept = decode(&document).unwrap().score;
    assert_eq!(json!(kept.document().appearance), document["appearance"]);
    let (result, count) = dropped(&document);
    assert_eq!(count, 2);
    assert_eq!(
        result["appearance"],
        json!({"measure":[{"of":"a","text":"${auto}"},{"of":"c","text":"${auto}a"}]})
    );
    document["appearance"] = rows(["", "", "", "02"]);
    let (result, count) = dropped(&document);
    assert_eq!(count, 2);
    assert_eq!(
        result["appearance"],
        json!({"measure":[{"of":"b","text":""},{"of":"d","text":"02"}]})
    );
}

#[test]
fn labels_that_follow_from_a_sign_are_in_the_row_of_the_span() {
    let mut document = with_notes(json!([{"id":"a","note":"C5","type":"4"},
        {"id":"b","note":"D5","type":"4"},{"id":"c","note":"C5","type":"4"}]));
    document["music"]["spans"] = json!({
        "hammer_on":[{"id":"h","from":"a","to":"b"}], "pull_off":[{"id":"p","from":"b","to":"c"}],
        "octave_line":[{"id":"o","from":"first","to":"first@2","sign":"8va","staff":"staff"}],
        "slide":[{"id":"s","from":"a","to":"c"}]
    });
    document["appearance"] =
        json!({"span":[{"of":"o","text":""},{"of":"h","text":"H"},{"of":"p","text":"H"}]});
    let read = decode(&document).unwrap();
    assert_eq!(
        json!(read.score.document().appearance),
        json!({"span":[{"of":"o","text":""},{"of":"p","text":"H"}]})
    );
    document["appearance"] = json!({"span":[{"of":"s","text":"gliss."}]});
    invalid(
        &document,
        "INVALID_APPEARANCE_PROPERTIES",
        "/appearance/span/0/text",
    );
}

#[test]
fn codes_ending_in_resource_limit_are_capacity_findings() {
    let diagnostic = |code| Diagnostic::new(code, Severity::Error, "", "");
    for code in ["RESOURCE_LIMIT", "XML_RESOURCE_LIMIT"] {
        assert_eq!(
            diagnostic(code).category(),
            Some(DiagnosticCategory::ResourceLimit)
        );
    }
    assert_eq!(diagnostic("INVALID_TUPLET").category(), None);
}

#[test]
fn printed_text_limit_applies_to_the_canonical_spelling() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"a","note":"C4","type":"1"}]});
    // 4,092 letters, a three-byte elision and one letter: 4,096 bytes as
    // written, longer once the elision is written as `${lyricsElision}`.
    let syllable = format!("{}\u{203f}b", "a".repeat(4092));
    assert_eq!(syllable.len(), 4096);
    document["lyrics"] = json!({"part":[{"words":[[{"note_id":"a","text":syllable}]]}]});
    invalid(
        &document,
        "INVALID_PRINTED_TEXT",
        "/lyrics/part/0/words/0/0/text",
    );
    // White space at the ends is not part of the canonical text.
    let padded = format!("   {}   ", "a".repeat(4096));
    document["lyrics"] = json!({"part":[{"words":[[{"note_id":"a","text":padded}]]}]});
    let read = decode(&document).unwrap();
    let bytes = write(&read.score);
    let again = crate::read(&bytes).unwrap();
    assert_eq!(write(&again.score), bytes);
}

#[test]
fn arpeggio_ends_do_not_depend_on_names() {
    let order = |low: &str, high: &str| {
        let mut document = basic();
        document["music"]["parts"][0]["voices"] =
            json!([{"id":"v1","staff":"staff"},{"id":"v2","staff":"staff"}]);
        document["music"]["measures"][0]["voices"] = json!({
            "v1":[{"id":low,"note":"C4","type":"1"}],
            "v2":[{"id":high,"note":"C4","type":"1"}]
        });
        document["music"]["spans"] = json!({"arpeggio":[{"bottom":high,"top":low}]});
        let read = decode(&document).unwrap();
        let row = &read
            .score
            .document()
            .music
            .spans
            .as_ref()
            .unwrap()
            .arpeggio
            .as_ref()
            .unwrap()[0];
        (row.bottom.clone(), row.top.clone())
    };
    // The head in the earlier voice is the bottom, whatever the names.
    assert_eq!(order("a", "b"), ("a".into(), "b".into()));
    assert_eq!(order("b", "a"), ("b".into(), "a".into()));
}

#[test]
fn route_choices_are_checked_in_every_combination() {
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"m1","time":"4/4","voices":{"voice":[{"note":"rest","type":"1"}]}},
        {"id":"m2","voices":{"voice":[
            {"note":"rest","type":"4"},{"note":"rest","type":"4"},
            {"note":"rest","type":"4"},{"note":"rest","type":"4"}]}}
    ]);
    // Taking A leaves the repeat inactive, so the reading reaches m2, where
    // the taken B competes with the plain Fine. Neither switch alone shows it.
    document["music"]["routes"] = json!({
        "repeat":[{"measures":["m1","m1"]}],
        "target":[{"id":"ta","at":"m1@end"},{"id":"tb","at":"m2@1"}],
        "jump":[
            {"id":"a","to":{"target":"ta"},"optional":true,"at":"m1","text":"Vi-"},
            {"to":"end","at":"m1","times":[2]},
            {"id":"b","to":{"target":"tb"},"optional":true,"at":"m2","text":"Vi-"},
            {"to":"end","at":"m2"}
        ]
    });
    invalid(&document, "COMPETING_OPTIONAL_CUT", "/music/routes/jump/2");
    // Two route choices in one measure are checked together, not refused.
    document["music"]["routes"] = json!({
        "target":[{"id":"t1","at":"m2@1"},{"id":"t2","at":"m2@3"}],
        "jump":[
            {"to":{"target":"t1"},"optional":true,"at":"m2","text":"cut"},
            {"to":{"target":"t2"},"optional":true,"at":"m2@2","text":"cut"}
        ]
    });
    let read = decode(&document).unwrap();
    assert_eq!(read.score.routes().alternative_routes().count(), 3);
    assert_eq!(read.score.readings().count(), 4);
    // A jump that leaves inside the skipped stretch is a route control there.
    document["music"]["routes"]["jump"] = json!([
        {"to":{"target":"t2"},"optional":true,"at":"m2","text":"cut"},
        {"to":"end","at":"m2@2","times":[2]}
    ]);
    invalid(&document, "CHOICE_CROSSES_ROUTE", "/music/routes/jump/0");
}

#[test]
fn content_choices_are_checked_in_every_combination() {
    let mut document = basic();
    document["music"]["measures"] = json!([{"id":"first","time":"4/4",
        "voices":{"voice":[
            {"note":"C#4","type":"4"},{"note":"D4","type":"4"},
            {"note":"C4","type":"4"},{"note":"E4","type":"4"}]},
        "directions":{"text":[
            {"id":"s1","staff":"staff","text":"opt"},
            {"id":"s2","at":"2","staff":"staff","text":"opt"}]}}]);
    // Two omissions on one accidental slot: each combination has its own
    // accidental state, so nothing needs to be refused.
    document["music"]["omissions"] = json!([
        {"from":"first","to":"first@1","voices":["voice"],"signs":["s1"]},
        {"from":"first@2","to":"first@3","voices":["voice"],"signs":["s2"]}
    ]);
    let read = decode(&document).unwrap();
    let switched: Vec<_> = read
        .score
        .readings()
        .map(|view| view.content.len())
        .collect();
    assert_eq!(switched, [0, 1, 1, 2]);
    assert_eq!(read.score.routes().alternative_routes().count(), 0);
}

#[test]
fn the_number_of_combinations_is_bounded() {
    let mut document = basic();
    let names: Vec<_> = (0..13).map(|i| format!("m{i}")).collect();
    document["music"]["measures"] = names
        .iter()
        .map(|name| {
            json!({"id":name,"time":"4/4",
            "voices":{"voice":[{"note":"C4","type":"1"}]},
            "directions":{"text":[{"id":format!("s{name}"),"staff":"staff","text":"opt"}]}})
        })
        .collect();
    let omissions = |count: usize| -> Value {
        names[..count]
            .iter()
            .map(|name| {
                json!({"from":name,"to":format!("{name}@end"),
                "voices":["voice"],"signs":[format!("s{name}")]})
            })
            .collect()
    };
    document["music"]["omissions"] = omissions(12);
    assert_eq!(decode(&document).unwrap().score.readings().count(), 4_096);
    document["music"]["omissions"] = omissions(13);
    invalid(&document, "RESOURCE_LIMIT", "/music/omissions/12");
}

#[test]
fn stem_rows_name_the_lowest_head_of_their_staff_portion() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"type":"1","chord":[{"id":"upper","note":"E4"},{"id":"lower","note":"C4"}]}]});
    document["music"]["measures"][0]["time"] = json!("4/4");
    document["appearance"] = json!({"stem":[{"of":"upper","color":"#FF0000"}]});
    invalid(
        &document,
        "INVALID_APPEARANCE_REFERENCE",
        "/appearance/stem/0/of",
    );
    document["appearance"]["stem"][0]["of"] = json!("lower");
    decode(&document).unwrap();
}

#[test]
fn harmony_text_a_style_prints_is_written_as_that_style() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] = json!({"harmony":[
        {"staff":"staff","value":"Cmaj7","text":"Cmaj7"},
        {"id":"named","at":"1","staff":"staff","value":"Cmaj7","text":"C\u{394}7"},
        {"at":"2","staff":"staff","value":"Cmaj7","text":"C\u{394}7"},
        {"at":"3","staff":"staff","value":"Dm7","text":"Re-7"}
    ]});
    let read = decode(&document).unwrap();
    let canonical: Value = serde_json::from_slice(&write(&read.score)).unwrap();
    let rows = &canonical["music"]["measures"][0]["directions"]["harmony"];
    assert!(rows[0].get("text").is_none());
    assert!(rows[1].get("text").is_none());
    assert_eq!(rows[2]["text"], "C\u{394}7");
    assert_eq!(rows[3]["text"], "Re-7");
    assert_eq!(
        canonical["appearance"]["harmony_style"],
        json!([{"of":"named","major_seventh":"triangle"}])
    );
}

#[test]
fn route_text_against_its_destination_gives_a_notice() {
    let mut document = basic();
    document["music"]["routes"] = json!({"jump":[{"to":"end","at":"first@end","text":"D.C."}]});
    let read = decode(&document).unwrap();
    assert!(read.notices.iter().any(
        |n| n.kind == "printed_text_value_mismatch" && n.pointer == "/music/routes/jump/0/text"
    ));
}

#[test]
fn capacity_bounds_are_resource_limits_and_format_bounds_are_not() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"note":"C4","type":"1","times":[5000000000u64]}]});
    let refusal = decode(&document).unwrap_err();
    assert_eq!(refusal.diagnostics[0].code, "RESOURCE_LIMIT");
    assert_eq!(
        refusal.diagnostics[0].category(),
        Some(DiagnosticCategory::ResourceLimit)
    );
    let mut document = basic();
    document["derivation_rules"] = json!("com.example.house/4294967296");
    assert_eq!(
        decode(&document).unwrap().notices[0].kind,
        "unknown_derivation_rules"
    );
    let template = r#"{"format_version":0,"derivation_rules":"standard/1","music":{"parts":[{"staves":[{"id":"s"}],"voices":[]}],"measures":[{"time":"4/4","directions":{"tempo":[{"bpm":BPM}]}}]}}"#;
    let refusal = read(template.replace("BPM", "0.0000000001").as_bytes()).unwrap_err();
    assert_eq!(refusal.diagnostics[0].code, "RESOURCE_LIMIT");
    let small = read(template.replace("BPM", "0.000001").as_bytes()).unwrap();
    assert!(String::from_utf8(write(&small.score))
        .unwrap()
        .contains("\"bpm\": 1e-6"));
}

#[test]
fn unreached_direction_passes_give_a_notice() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] =
        json!({"text":[{"staff":"staff","text":"solo","times":[2]}]});
    let read = decode(&document).unwrap();
    assert!(read
        .notices
        .iter()
        .any(|n| n.code == "DIRECTION_TIMES_EXCEED_ROUTE"
            && n.pointer == "/music/measures/0/directions/text/0"));
}

#[test]
fn bpm_spelling_is_the_shortest_round_trip_decimal() {
    let spell = crate::scalar::decimal_spelling;
    assert_eq!(spell(0.1), "0.1");
    assert_eq!(spell(66.666_666_666_666_67), "66.66666666666667");
    assert_eq!(spell(0.000_015), "0.000015");
    assert_eq!(spell(0.000_001), "1e-6");
    assert_eq!(spell(1.25e-7), "1.25e-7");
    assert_eq!(spell(1_000_000_000_000_000.5), "1000000000000000.5");
    // The nearest 16-digit decimal (...062) does not read back, its neighbour
    // does: the shortest spelling is not always the nearest one.
    assert_eq!(spell(2f64.powi(-24)), "5.960464477539063e-8");
    assert_eq!(spell(9.5), "9.5");
    // Against an independent shortest search (Rust's own formatter).
    for bits in (0..4_000u64).map(|i| 0x3e00_0000_0000_0000 + i * 0x0000_7a31_90d5_31ab) {
        let value = f64::from_bits(bits);
        let count = |text: &str| {
            let digits = text.split('e').next().unwrap().replace('.', "");
            digits.trim_matches('0').len()
        };
        let spelled = spell(value);
        assert_eq!(spelled.parse::<f64>(), Ok(value));
        assert!(
            count(&spelled) <= count(&format!("{value:e}")),
            "{spelled} {value:e}"
        );
    }
    let mut document = basic();
    document["music"]["measures"][0]["directions"] =
        json!({"tempo":[{"beat":"4","bpm":1,"text":"${auto}"}]});
    let bpm = |text: &str| {
        let source = serde_json::to_string(&document).unwrap();
        read(
            source
                .replace("\"bpm\":1", &format!("\"bpm\":{text}"))
                .as_bytes(),
        )
        .map(|_| ())
        .map_err(|refusal| refusal.diagnostics[0].code)
    };
    // The exact value of 2^-24 is not its canonical spelling.
    assert_ne!(bpm("5.9604644775390625e-8"), Err("RESOURCE_LIMIT"));
    assert!(bpm("5.9604644775390625e-8").is_err());
    assert_eq!(bpm("0.1"), Ok(()));
}

#[test]
fn a_json_number_beyond_the_parser_is_a_capacity_refusal() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] =
        json!({"tempo":[{"beat":"4","bpm":1,"text":"${auto}"}]});
    let text = serde_json::to_string(&document)
        .unwrap()
        .replace("\"bpm\":1", "\"bpm\":1e400");
    let refusal = read(text.as_bytes()).unwrap_err();
    assert_eq!(refusal.diagnostics[0].code, "RESOURCE_LIMIT");
}

#[test]
fn an_ending_label_is_compared_as_text() {
    let mut document = basic();
    document["music"]["measures"] = json!([{"id":"m1","time":"4/4"},{"id":"m2"},{"id":"m3"}]);
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m3"],"endings":[
        {"measures":["m2","m2"],"text":"4294967296.","times":[1]},
        {"measures":["m3","m3"],"times":[2]}]}]});
    let read = decode(&document).unwrap();
    assert!(read
        .notices
        .iter()
        .any(|n| n.kind == "printed_text_value_mismatch"));
}

#[test]
fn a_bracketed_auto_chord_text_is_written_once() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] =
        json!({"harmony":[{"id":"h","staff":"staff","value":"C","text":"(${auto})"}]});
    let bytes = write(&decode(&document).unwrap().score);
    let again = crate::read(&bytes).unwrap();
    assert!(again.notices.is_empty(), "{:?}", again.notices);
    assert_eq!(write(&again.score), bytes);
    // A bracketed text is compared with the value without its brackets.
    document["music"]["measures"][0]["directions"]["harmony"][0]
        .as_object_mut()
        .unwrap()
        .remove("id");
    document["music"]["measures"][0]["directions"]["harmony"][0]["text"] = json!("(Dm)");
    assert!(decode(&document)
        .unwrap()
        .notices
        .iter()
        .any(|n| n.kind == "printed_text_value_mismatch"));
}

#[test]
fn span_end_rows_do_not_depend_on_measure_names() {
    let order = |name: &str| {
        let mut document = basic();
        document["music"]["measures"] = json!([{"id":"first","time":"4/4"},{"id":name}]);
        document["music"]["spans"] = json!({"line":[{"id":"w","from":"first@1","to":"first@1"}]});
        document["appearance"] = json!({
            "span":[{"of":"w","line_type":"wavy"}],
            "span_end":[{"of":"w","end":"end","color":"#FF0000"},{"of":"w","end":"start","color":"#00FF00"}]
        });
        let read = decode(&document).unwrap();
        let rows = &read.score.document().appearance.as_ref().unwrap().span_end;
        rows.as_ref()
            .unwrap()
            .iter()
            .map(|row| row.end.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(order("second"), ["start", "end"]);
    assert_eq!(order("end"), ["start", "end"]);
}

#[test]
fn a_fermata_row_in_the_generic_field_order_is_reported() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"n","note":"C4","type":"1","marks":["fermata"]}]});
    document["appearance"] = json!({"mark":[
        {"of":"n","mark":"fermata","bracketed":"round","placement":"below"}]});
    let read = decode(&document).unwrap();
    assert!(read
        .notices
        .iter()
        .any(|n| n.kind == "field_order" && n.pointer.starts_with("/appearance/mark/0")));
}

#[test]
fn chord_modifier_degrees_have_one_spelling() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] =
        json!({"harmony":[{"staff":"staff","value":"C(add02)"}]});
    assert!(decode(&document).is_err());
    document["music"]["measures"][0]["directions"]["harmony"][0]["value"] = json!("C(add2)");
    decode(&document).unwrap();
}

#[test]
fn one_degree_may_carry_different_chord_modifications() {
    let mut document = basic();
    let mut value = |text: &str| {
        document["music"]["measures"][0]["directions"] =
            json!({"harmony":[{"staff":"staff","value":text}]});
        decode(&document).map(|read| {
            let bytes = write(&read.score);
            let again = super::read(&bytes).unwrap();
            assert!(again.notices.is_empty(), "{:?}", again.notices);
            assert_eq!(write(&again.score), bytes);
            let written: Value = serde_json::from_slice(&bytes).unwrap();
            written["music"]["measures"][0]["directions"]["harmony"][0]["value"].clone()
        })
    };
    for (text, canonical) in [
        ("C7(b9,#9)", "C7(b9,#9)"),
        ("C7(#9,b9)", "C7(b9,#9)"),
        ("C7(#5,b5)", "C7(b5,#5)"),
        ("C7(#9,b5,b9,#5)", "C7(b5,#5,b9,#9)"),
        (
            "C(add#9,##9,add9,#9,b9,bb9,addb9)",
            "C(bb9,b9,#9,##9,addb9,add9,add#9)",
        ),
    ] {
        assert_eq!(value(text).unwrap(), canonical);
    }
    for text in [
        "C7(b9,#9,b9)",
        "C(add9,add9)",
        "C(omit5,no5)",
        "C7(b5,#5,omit5)",
        "C(omit9,addb9,add9)",
    ] {
        assert!(value(text).is_err(), "{text}");
    }
}

/// Two measures of quarter notes named `a0`..`a3`, `b0`..`b3`.
fn two_measures_of_quarters() -> Value {
    let mut document = basic();
    let bar = |prefix: &str| -> Vec<Value> {
        (0..4)
            .map(|i| json!({"id":format!("{prefix}{i}"),"note":"C4","type":"4"}))
            .collect()
    };
    document["music"]["measures"] = json!([
        {"id":"m1","time":"4/4","voices":{"voice":bar("a")},
         "directions":{"text":[{"id":"s1","staff":"staff","text":"ad lib."}]}},
        {"id":"m2","voices":{"voice":bar("b")},
         "directions":{"text":[{"id":"s2","staff":"staff","text":"ad lib."}]}}
    ]);
    document
}

#[test]
fn no_jump_touches_an_open_repeat() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"m3","voices":{"voice":[{"note":"rest","type":"1"}]}}));
    document["music"]["routes"] =
        json!({"repeat":[{"measures":["m2","m2"],"rounds":"open","signs":["s2"]}]});
    let targets = json!([{"id":"t1","at":"m1"},{"id":"t2","at":"m2"},{"id":"t3","at":"m3"}]);
    for (at, to) in [
        ("m2", "t2"),
        ("m1@2", "t2"),
        ("m2@2", "t3"),
        ("m2@end", "t3"),
        ("m1@2", "t3"),
        ("m3", "t1"),
        ("m3@end", "t2"),
    ] {
        document["music"]["routes"]["target"] = targets.clone();
        document["music"]["routes"]["jump"] =
            json!([{"to":{"target":to},"at":at,"text":"x","times":[4]}]);
        invalid(
            &document,
            "OPEN_REPEAT_NAVIGATION",
            "/music/routes/repeat/0",
        );
    }
    // A jump after the repeat that stays after it is free.
    document["music"]["routes"]["jump"] = json!([{"to":{"target":"t3"},"at":"m3@end","text":"x"}]);
    decode(&document).unwrap();
    // M is the largest pass named inside the repeat.
    document["music"]["measures"][1]["voices"]["voice"][0]["times"] = json!([5]);
    let read = decode(&document).unwrap();
    let passes = |route: &Reading| route.visits_to(1).count();
    let mut counts: Vec<_> = read
        .score
        .routes()
        .alternative_routes()
        .map(|(_, route)| passes(route))
        .collect();
    counts.push(passes(read.score.routes().printed()));
    counts.sort_unstable();
    assert_eq!(counts, [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(read
        .notices
        .iter()
        .all(|notice| notice.severity != Severity::Warning));
}

#[test]
fn an_optional_cut_is_the_only_match_at_its_arrival_in_either_order() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] = json!({"target":[{"id":"t","at":"m2@2"}]});
    let cut = json!({"to":{"target":"t"},"optional":true,"at":"m2","text":"cut"});
    let fine = json!({"to":"end","at":"m2"});
    document["music"]["routes"]["jump"] = json!([cut, fine]);
    invalid(&document, "COMPETING_OPTIONAL_CUT", "/music/routes/jump/0");
    document["music"]["routes"]["jump"] = json!([fine, cut]);
    invalid(&document, "COMPETING_OPTIONAL_CUT", "/music/routes/jump/1");
    document["music"]["routes"]["jump"][0]["times"] = json!([2]);
    decode(&document).unwrap();
}

#[test]
fn a_jump_to_the_end_goes_to_the_end_of_the_last_measure() {
    let mut document = two_measures_of_quarters();
    // From the end of the last measure it is still not a return.
    let mut fine = json!({"to":"end","at":"m2@end","text":"Fine"});
    document["music"]["routes"]["jump"] = json!([fine]);
    let score = decode(&document).unwrap().score;
    let printed = score.routes().printed();
    assert_eq!(printed.visits().len(), 2);
    assert_eq!(
        printed.jump_arrivals().next().unwrap().arrivals,
        &[1].into()
    );
    fine["replica"] = json!("con");
    document["music"]["routes"]["jump"] = json!([fine]);
    invalid(&document, "INVALID_ROUTE", "/music/routes/jump/0");
    // An optional cut to it does not cross the end of a repeat that ends there,
    // but it needs a passage to skip and crosses a repeat that ends before.
    let cut = |at: &str| json!([{"to":"end","at":at,"optional":true,"text":"cut","times":[2]}]);
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m2"]}],"jump":cut("m2@1")});
    let score = decode(&document).unwrap().score;
    let (_, taken) = score.routes().alternative_routes().next().unwrap();
    assert_eq!(score.routes().printed().visits().len(), 4);
    assert_eq!(taken.visits().last().unwrap().to, Rational::ONE);
    document["music"]["routes"]["jump"] = cut("m2@end");
    invalid(&document, "INVALID_CHOICE", "/music/routes/jump/0");
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m1"]}],"jump":cut("m1@1")});
    invalid(&document, "CHOICE_CROSSES_ROUTE", "/music/routes/jump/0");
}

#[test]
fn a_repeat_left_by_skipping_its_last_ending_starts_again_when_it_is_reached_again() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"m3","voices":{"voice":[{"note":"rest","type":"1"}]}}));
    // The first ending is for pass 2, so the last one is skipped on pass 2.
    document["music"]["routes"] = json!({"repeat":[
        {"measures":["m1","m3"]},
        {"measures":["m1","m2"],"endings":[
            {"measures":["m1","m1"],"times":[2]},{"measures":["m2","m2"],"times":[1]}]}]});
    let score = decode(&document).unwrap().score;
    let visits: Vec<_> = score
        .routes()
        .printed()
        .visits()
        .iter()
        .map(|visit| (visit.measure, visit.repeats.last().unwrap().counted))
        .collect();
    assert_eq!(visits, [(1, 1), (0, 2), (2, 1), (1, 3), (0, 4), (2, 2)]);
}

#[test]
fn a_repeat_inside_another_lies_in_its_body_or_in_one_ending() {
    let mut document = basic();
    document["music"]["measures"] = (0..6)
        .map(|i| json!({"id":format!("m{i}"),"time":"4/4"}))
        .collect();
    let ending = |a: &str, b: &str, n: u32| json!({"measures":[a, b],"times":[n]});
    // A body of two measures and two endings of two measures.
    let outer = json!({"measures":["m0","m5"],"endings":[ending("m2","m3",1),ending("m4","m5",2)]});
    let read = |inner: &[(&str, &str)]| {
        let mut repeats = vec![outer.clone()];
        repeats.extend(inner.iter().map(|(a, b)| json!({"measures":[a, b]})));
        let mut document = document.clone();
        document["music"]["routes"] = json!({ "repeat": repeats });
        decode(&document).map(|read| read.score.routes().printed().visits().len())
    };
    // The body, a whole ending and a part of one, also with a repeat inside.
    assert_eq!(read(&[]).unwrap(), 8);
    assert_eq!(read(&[("m0", "m1")]).unwrap(), 12);
    assert_eq!(read(&[("m2", "m3"), ("m2", "m2")]).unwrap(), 12);
    assert_eq!(read(&[("m4", "m5")]).unwrap(), 10);
    assert_eq!(read(&[("m5", "m5")]).unwrap(), 9);
    for inner in [
        ("m1", "m2"),
        ("m0", "m3"),
        ("m3", "m4"),
        ("m2", "m5"),
        ("m1", "m5"),
    ] {
        let refusal = read(&[inner]).unwrap_err();
        let first = &refusal.diagnostics[0];
        assert_eq!(first.code, "INVALID_REPEAT", "{inner:?}");
        assert_eq!(first.pointer, "/music/routes/repeat/1/measures");
    }
}

#[test]
fn choice_ranges_are_compared_as_moments() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"m3","voices":{"voice":[{"note":"rest","type":"1"}]}}));
    let omission = |from: &str, to: &str, sign: &str| json!([{"from":from,"to":to,"signs":[sign],"voices":["voice"]}]);
    let cut = |at: &str, to: &str| {
        json!({"target":[{"id":"t","at":to}],
               "jump":[{"to":{"target":"t"},"optional":true,"at":at,"text":"cut"}]})
    };
    // "m1@end" and "m2" are one moment: the ranges only touch, in either order.
    let touching = [
        (cut("m1@end", "m3"), omission("m1", "m2", "s1")),
        (cut("m2", "m3"), omission("m1", "m1@end", "s1")),
        (cut("m1", "m2"), omission("m1@end", "m3", "s2")),
        (cut("m1", "m1@end"), omission("m2", "m3", "s2")),
    ];
    for (routes, omissions) in touching {
        document["music"]["routes"] = routes;
        document["music"]["omissions"] = omissions;
        assert_eq!(decode(&document).unwrap().score.readings().count(), 4);
    }
    document["music"]["routes"] = cut("m1@end", "m3");
    document["music"]["omissions"] = omission("m1", "m2@1", "s1");
    invalid(&document, "INVALID_CHOICE", "/music/routes/jump/0");

    // The same with an ossia in the second measure.
    document["music"]["parts"][0]["ossia"] =
        json!([{"kind":"choice","staves":[{"id":"tiny","host":"staff"}]}]);
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"alt","staff":"tiny"}]);
    document["music"]["measures"][1]["voices"]["alt"] = json!([{"note":"E4","type":"1"}]);
    document["music"].as_object_mut().unwrap().remove("routes");
    for (from, to, sign) in [("m1", "m2", "s1"), ("m1", "m1@end", "s1")] {
        document["music"]["omissions"] = omission(from, to, sign);
        assert_eq!(decode(&document).unwrap().score.readings().count(), 4);
    }
    document["music"]["omissions"] = omission("m1", "m2@1", "s1");
    invalid(&document, "INVALID_CHOICE", "/music/parts/0/ossia/0");
    document["music"]
        .as_object_mut()
        .unwrap()
        .remove("omissions");
    for routes in [cut("m1", "m2"), cut("m1", "m1@end"), cut("m2@end", "m3@2")] {
        document["music"]["routes"] = routes;
        document["music"]["measures"][2]["voices"] = json!({});
        assert_eq!(decode(&document).unwrap().score.readings().count(), 4);
    }
}

#[test]
fn an_extender_ends_at_a_route_transition() {
    let mut document = two_measures_of_quarters();
    document["lyrics"]["part"] =
        json!([{"times":[1,2],"words":[[{"note_id":"a2","extender":true,"text":"la"}]]}]);
    // The extender runs into m2; the first pass returns at the end of m1.
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m1"]}]});
    let read = decode(&document).unwrap();
    let ends = read.score.derive(DerivationRule::LyricExtenderEnd);
    assert_eq!(ends.len(), 1);
    // It also ends at a note that is not played on the pass.
    document["music"]["measures"][1]["voices"]["voice"][1]["times"] = json!([2]);
    decode(&document).unwrap();
}

#[test]
fn a_syllable_lasts_until_the_next_one_of_its_singer() {
    let mut document = two_measures_of_quarters();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"low","staff":"staff"}]);
    document["music"]["measures"][0]["voices"]["low"] = json!([
        {"id":"l0","note":"E3","type":"2"},{"id":"l1","note":"F3","type":"2"}]);
    let line =
        |note: &str, times: u32| json!({"times":[times],"words":[[{"note_id":note,"text":"la"}]]});
    let mut held = line("a0", 1);
    held["words"][0][0]["extender"] = json!(true);
    let end = |document: &Value| {
        let read = decode(document).unwrap();
        let ends = read.score.derive(DerivationRule::LyricExtenderEnd);
        serde_json::to_string(&ends[0].value).unwrap()
    };
    document["lyrics"]["part"] = json!([held.clone()]);
    let alone = end(&document);
    // Another line in another voice is another singer: the extender runs on.
    document["lyrics"]["part"] = json!([held.clone(), line("l1", 1)]);
    assert_eq!(end(&document), alone);
    // In its own voice it ends the syllable, but not on another pass.
    document["lyrics"]["part"] = json!([held.clone(), line("a2", 1)]);
    assert!(end(&document).contains("a1"));
    document["lyrics"]["part"] = json!([held.clone(), line("a2", 2)]);
    assert_eq!(end(&document), alone);
    // The line itself is one singer in every voice, also when its next
    // syllable starts within a note of the held voice.
    let mut split = held.clone();
    split["words"][0]
        .as_array_mut()
        .unwrap()
        .push(json!({"note_id":"l1","text":"lo"}));
    document["lyrics"]["part"] = json!([split]);
    assert!(end(&document).contains("a1"));
    let mut offbeat = document.clone();
    offbeat["music"]["measures"][0]["voices"]["low"] = json!([
        {"id":"l0","note":"E3","type":"4","dots":1},{"id":"l1","note":"F3","type":"8"},
        {"note":"F3","type":"2"}]);
    assert!(end(&offbeat).contains("a1"));
    // Two lines may sing different notes at one moment, but not the same note.
    document["lyrics"]["part"] = json!([line("a0", 1), line("l0", 1)]);
    decode(&document).unwrap();
    document["lyrics"]["part"] = json!([line("a0", 1), line("a0", 1)]);
    invalid(&document, "LYRIC_SLOT_CONFLICT", "/lyrics/part/1/words/0/0");
    // One line never sings two syllables at one moment.
    document["lyrics"]["part"] = json!([{"words":[
        [{"note_id":"a0","text":"la"}],[{"note_id":"l0","text":"lo"}]]}]);
    invalid(&document, "LYRIC_SLOT_CONFLICT", "/lyrics/part/0/words/1/0");
}

#[test]
fn a_choice_does_not_split_a_word_but_a_repeat_may() {
    let mut document = two_measures_of_quarters();
    document["lyrics"]["part"] = json!([{"times":[1,2],"words":[
        [{"note_id":"a3","text":"Hal"},{"note_id":"b0","text":"le"}]]}]);
    // The word runs into the repeat: pass 2 sings its second syllable only.
    document["music"]["routes"] = json!({"repeat":[{"measures":["m2","m2"]}]});
    decode(&document).unwrap();
    document["music"]["omissions"] = json!([
        {"from":"m1@3","to":"m1@end","voices":["voice"],"signs":["s1"]}]);
    decode(&document).unwrap();
    document["lyrics"]["part"][0]["times"] = json!([1]);
    invalid(
        &document,
        "INCOMPLETE_CHOICE_WORD",
        "/lyrics/part/0/words/0/0",
    );
}

#[test]
fn the_printed_fragment_of_a_repeat_loses_the_same_replaced_syllable() {
    let mut doc = two_measures_of_quarters();
    let part = &mut doc["music"]["parts"][0];
    part["voices"] = json!([{"id":"voice","staff":"staff"},{"id":"alt","staff":"tiny"}]);
    part["ossia"] = json!([{"id":"other","kind":"choice","staves":[{"id":"tiny","host":"staff"}]}]);
    doc["music"]["measures"][1]["voices"]["alt"] = json!([{"note":"F4","type":"4"}]);
    doc["music"]["routes"] = json!({"repeat":[{"measures":["m2","m2"]}]});
    doc["lyrics"]["part"] = json!([{"times":[1,2],"words":[[
        {"note_id":"a3","text":"a"},{"note_id":"b0","text":"mi"},{"note_id":"b1","text":"go"}]]}]);
    // Pass two sings b0, b1 on the page. With the ossia only b1 remains.
    decode(&doc).unwrap();
}

#[test]
fn the_ossia_replaces_the_middle_but_does_not_excuse_a_missing_end() {
    let mut doc = basic();
    doc["music"]["parts"][0] = json!({"id":"part","staves":[{"id":"staff"}],
        "voices":[{"id":"voice","staff":"staff"},{"id":"alt","staff":"ossia-staff"}],
        "ossia":[{"id":"opt","kind":"choice","staves":[{"id":"ossia-staff","host":"staff"}]}]});
    doc["music"]["measures"][0]["voices"] = json!({
        "voice":[{"id":"a","note":"C4","type":"4"},{"id":"b","note":"D4","type":"4"},{"id":"c","note":"E4","type":"2"}],
        "alt":[{"space":"1"},{"id":"x","note":"F4","type":"4"}]
    });
    doc["lyrics"] = json!({"part":[{"words":[[{"note_id":"a","text":"a"},{"note_id":"b","text":"mi"},{"note_id":"c","text":"go"}]]}]});
    decode(&doc).unwrap();
    doc["music"]["measures"][0]["directions"]["text"] =
        json!([{"id":"t","staff":"staff","text":"optional"}]);
    doc["music"]["omissions"] = json!([{"heads":["c"],"signs":["t"]}]);
    invalid(&doc, "INCOMPLETE_CHOICE_WORD", "/lyrics/part/0/words/0/0");
}

#[test]
fn two_ossia_choices_are_checked_together() {
    let mut document = basic();
    document["music"]["parts"][0] = json!({"id":"part",
        "staves":[{"id":"staff"},{"id":"lower"}],
        "voices":[{"id":"voice","staff":"staff"},{"id":"bass","staff":"lower"},
            {"id":"alt","staff":"tiny"},{"id":"alt-bass","staff":"tiny-bass"}],
        "ossia":[
            {"id":"one","kind":"choice","staves":[{"id":"tiny","host":"staff"}]},
            {"id":"two","kind":"choice","staves":[{"id":"tiny-bass","host":"lower"}]}]});
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[{"note":"C4","type":"1"}],
        "bass":[{"note":"C3","type":"1"}],
        "alt":[{"id":"x","note":"E4","type":"1"}],
        "alt-bass":[{"id":"y","note":"E3","type":"1"}]});
    let read = decode(&document).unwrap();
    assert_eq!(read.score.readings().count(), 4);
    let words = json!([[{"note_id":"x","text":"la"}],[{"note_id":"y","text":"lo"}]]);
    document["lyrics"]["part"] = json!([{"words":[words[0]]}]);
    decode(&document).unwrap();
    // Each choice alone sings one syllable; together they sing two at once.
    document["lyrics"]["part"] = json!([{"words":words}]);
    invalid(&document, "LYRIC_SLOT_CONFLICT", "/lyrics/part/0/words/1/0");
}

#[test]
fn musical_time_beyond_the_capacity_is_no_breach_of_the_format() {
    let mut document = two_measures_of_quarters();
    let mut at = |at: &str| {
        document["music"]["measures"][0]["directions"]["text"][0]["at"] = json!(at);
        decode(&document)
            .map(|read| read.notices.iter().map(|n| n.kind).collect::<Vec<_>>())
            .map_err(|refusal| refusal.diagnostics[0].code)
    };
    assert_eq!(at("1"), Ok(vec!["field_order"]));
    for spelling in [
        "2/2",
        "4294967296/4294967296",
        "18446744073709551616/18446744073709551616",
    ] {
        assert_eq!(
            at(spelling),
            Ok(vec!["rational_spelling", "field_order"]),
            "{spelling}"
        );
    }
    assert_eq!(at(&format!("1/{}", "9".repeat(40))), Err("RESOURCE_LIMIT"));
    assert_eq!(at("1/4294967296"), Err("RESOURCE_LIMIT"));
    assert_eq!(at("9223372036854775808"), Err("RESOURCE_LIMIT"));
    assert_eq!(at("1/0"), Err("INVALID_DIRECTION_POSITION"));
    document = basic();
    document["music"]["measures"] = json!([
        {"time":"senza_misura","length":"9223372036854775807"},{"length":"4"}]);
    assert_eq!(code_of(&document), Some("RESOURCE_LIMIT"));
}

#[test]
fn text_is_compared_with_its_value_in_canonical_form() {
    let mut document = basic();
    let kind = "printed_text_value_mismatch";
    for id in [Some("c"), None] {
        let mut row = json!({"staff":"staff","value":"C","text":"((Dm))"});
        if let Some(id) = id {
            row["id"] = json!(id);
        }
        document["music"]["measures"][0]["directions"] = json!({"harmony":[row]});
        let count = |read: &Read| read.notices.iter().filter(|n| n.kind == kind).count();
        let first = decode(&document).unwrap();
        let second = read(&write(&first.score)).unwrap();
        assert_eq!(count(&first), usize::from(id.is_some()));
        assert_eq!(count(&second), count(&first));
    }
}

#[test]
fn a_spread_keeps_each_blank_with_the_piece_before_it() {
    let mut document = two_measures_of_quarters();
    document["music"]["spans"]["line"] =
        json!([{"id":"l","from":"m1","to":"m2","text":"cresc. poco"}]);
    document["appearance"]["span"] = json!([{"of":"l","spread":["cresc."," poco"]}]);
    let first = decode(&document).unwrap();
    assert!(first
        .notices
        .iter()
        .any(|n| n.kind == "text_blanks" && n.pointer == "/appearance/span/0/spread"));
    let bytes = write(&first.score);
    assert!(String::from_utf8(bytes.clone())
        .unwrap()
        .contains(r#""spread": ["cresc. ", "poco"]"#));
    assert!(read(&bytes).unwrap().notices.is_empty());
}

#[test]
fn the_end_of_a_grace_is_written_after_its_attack() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"][0]["voices"]["voice"][0]["graces"] =
        json!([{"id":"g","note":"D4","type":"8"}]);
    document["music"]["spans"]["glissando"] =
        json!([{"from":"g@end","to":"a1"},{"from":"g","to":"a2"}]);
    let read = decode(&document).unwrap();
    let starts: Vec<_> = read
        .score
        .document()
        .music
        .spans
        .as_ref()
        .unwrap()
        .glissando
        .as_ref()
        .unwrap()
        .iter()
        .map(|row| row.from.as_str())
        .collect();
    assert_eq!(starts, ["g", "g@end"]);
}

#[test]
fn key_rows_follow_the_written_position_of_their_scope() {
    let mut document = basic();
    let part = |name: &str| {
        json!({"id":name,"staves":[{"id":format!("{name}-s")}],
            "voices":[{"id":format!("{name}-v"),"staff":format!("{name}-s")}]})
    };
    document["music"]["parts"] = json!([part("p"), part("q")]);
    document["music"]["measures"][0]["context"] = json!({"key":[
        {"scope":"q","key":["F#"]},{"scope":"p-s","key":["Bb"]},{"key":[]}]});
    let read = decode(&document).unwrap();
    let context = read.score.document().music.measures[0].context.clone();
    let scopes: Vec<_> = context
        .unwrap()
        .key
        .unwrap()
        .into_iter()
        .map(|row| row.scope)
        .collect();
    assert_eq!(scopes, [None, Some("p-s".into()), Some("q".into())]);
}

#[test]
fn barlines_break_multi_measure_rests_only_in_their_scope() {
    let mut document = basic();
    let part = |name: &str| {
        json!({"id":name,"staves":[{"id":format!("{name}-s")}],
            "voices":[{"id":format!("{name}-v"),"staff":format!("{name}-s")}]})
    };
    document["music"]["parts"] = json!([part("p"), part("q")]);
    document["appearance"]["global"]["multi_rest"] = json!("condense");
    document["music"]["measures"] = (0..4)
        .map(|i| {
            let mut bar = json!({"id":format!("m{i}"),"voices":{
                "p-v":[{"note":"rest","type":"measure"}],
                "q-v":[{"note":"rest","type":"2"},{"note":"rest","type":"2"}]}});
            if i == 0 {
                bar["time"] = json!("4/4");
            }
            bar
        })
        .collect();
    let runs = |document: &Value| {
        decode(document)
            .unwrap()
            .score
            .multi_rest_groups(&[0], &Default::default())
    };
    assert_eq!(runs(&document), [(0, 4)].into());
    for (row, expected) in [
        (json!({"scope":"q","at":"2","style":"dashed"}), vec![(0, 4)]),
        (json!({"scope":"q","style":"light_light"}), vec![(0, 4)]),
        (
            json!({"scope":"p","style":"light_light"}),
            vec![(0, 2), (2, 2)],
        ),
        (json!({"id":"b","scope":"p"}), vec![(0, 4)]),
    ] {
        document["music"]["measures"][1]["barlines"] = json!([row]);
        assert_eq!(runs(&document), expected.into_iter().collect(), "{row}");
    }
    // A regular barline inside the measure divides it like any other.
    document["music"]["measures"][1]["voices"]["p-v"] = json!([]);
    document["music"]["measures"][1]
        .as_object_mut()
        .unwrap()
        .remove("voices");
    document["music"]["measures"][1]["barlines"] = json!([{"id":"b","scope":"p","at":"2"}]);
    assert_eq!(runs(&document), [(2, 2)].into());
}

#[test]
fn a_tie_joins_across_a_repeat_return_only_at_the_shared_boundary() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m1"]}]});
    let bar = document["music"]["measures"][0]["voices"]["voice"]
        .as_array_mut()
        .unwrap();
    bar[1]["note"] = json!("D4");
    bar[2]["note"] = json!("D4");
    document["music"]["spans"]["tie"] = json!([{"from":"a3","to":"a0"}]);
    decode(&document).unwrap();
    // With another note between the head and the barline, the key is not held.
    document["music"]["measures"][0]["voices"]["voice"][3]["note"] = json!("D4");
    document["music"]["measures"][0]["voices"]["voice"][2]["note"] = json!("C4");
    document["music"]["spans"]["tie"] = json!([{"from":"a2","to":"a0"}]);
    let refusal = decode(&document).unwrap_err();
    assert_eq!(refusal.diagnostics[0].code, "INVALID_PRINTED_TIE");
}

fn code_of(document: &Value) -> Option<&'static str> {
    decode(document)
        .err()
        .map(|refusal| refusal.diagnostics[0].code)
}

#[test]
fn auto_is_refused_anywhere_in_a_text_without_a_default() {
    const CODE: &str = "PRINTED_TEXT_AUTO_UNAVAILABLE";
    for text in ["${auto}", "${auto} hi", "al ${auto}"] {
        let mut base = two_measures_of_quarters();
        base["music"]["routes"]["target"] = json!([{"id":"t","at":"m2"}]);
        for optional in [false, true] {
            for (to, expected) in [(json!({"target":"t"}), Some(CODE)), (json!("end"), None)] {
                let mut document = base.clone();
                document["music"]["routes"]["jump"] =
                    json!([{"to":to,"optional":optional,"at":"m1@2","text":text}]);
                assert_eq!(code_of(&document), expected, "{text} {optional} {to}");
            }
        }
        // The full name of a label defaults to the name of its part.
        let mut document = base.clone();
        document["music"]["measures"][1]["context"] =
            json!({"label":[{"part":"part","name":text}]});
        invalid(&document, CODE, "/music/measures/1/context/label/0/name");
        document["music"]["parts"][0]["name"] = json!({"value":"Piano"});
        assert_eq!(code_of(&document), None);
        document["music"]["measures"][1]["context"]["label"][0]["abbreviation"] = json!(text);
        assert_eq!(code_of(&document), Some(CODE));
        for (table, row) in [
            ("tempo", json!({"text":text})),
            ("dynamic", json!({"return_to":"d","at":"1","text":text})),
            ("rehearsal", json!({"text":text})),
            ("text", json!({"staff":"staff","text":text})),
        ] {
            let mut document = base.clone();
            document["music"]["measures"][1]["directions"] =
                json!({"dynamic":[{"id":"d","value":"p"}]});
            let rows = &mut document["music"]["measures"][1]["directions"][table];
            match rows.as_array_mut() {
                Some(rows) => rows.push(row),
                None => *rows = json!([row]),
            }
            assert_eq!(code_of(&document), Some(CODE), "{table}");
        }
    }
}

#[test]
fn an_omitted_pass_list_selects_every_round_of_an_open_repeat() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] =
        json!({"repeat":[{"measures":["m1","m1"],"signs":["s1"],"rounds":"open"}]});
    document["lyrics"] = json!({"part":[{"times":[3],"words":[[{"note_id":"a0","text":"la"}]]}]});
    assert_eq!(code_of(&document), None);
    assert!(!lyric_passes_exceed_the_route(&document));
    document["music"]["measures"][0]["voices"]["voice"][0]["times"] = json!([1, 2]);
    assert!(lyric_passes_exceed_the_route(&document));
}

/// Whether an accepted document warns that a written lyric pass is never sung.
fn lyric_passes_exceed_the_route(document: &Value) -> bool {
    decode(document)
        .unwrap()
        .notices
        .iter()
        .any(|notice| notice.code == "LYRIC_TIMES_EXCEED_ROUTE")
}

#[test]
fn note_points_at_one_moment_follow_written_position() {
    for (from, to, valid) in [
        ("before", "tail", true),
        ("host", "tail", true),
        ("host@end", "tail", true),
        ("tail", "second-tail", true),
        ("next-grace", "next", true),
        ("next", "next-grace", false),
        ("tail", "host@end", false),
        ("tail", "next-grace", true),
        ("tail@end", "next", true),
        ("next-grace", "tail", false),
    ] {
        let mut document = basic();
        document["music"]["measures"][0]["voices"] = json!({"voice":[
            {"id":"host","note":"C4","type":"4","graces":[{"id":"before","note":"B3","type":"16"}],
             "tail_graces":[{"id":"tail","note":"D4","type":"16"},{"id":"second-tail","note":"D4","type":"16"}]},
            {"id":"next","note":"E4","type":"4","graces":[{"id":"next-grace","note":"F4","type":"16"}]}
        ]});
        document["music"]["spans"]["slide"] = json!([{"from":from,"to":to}]);
        assert_eq!(decode(&document).is_ok(), valid, "{from} {to}");
    }
}

#[test]
fn a_lyric_line_counts_a_written_repeat_around_all_its_notes() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m1"]}]});
    let line = |notes: &[&str]| {
        let words: Vec<_> = notes
            .iter()
            .map(|note| json!([{"note_id":note,"text":"la"}]))
            .collect();
        json!({"part":[{"times":[1],"of":["m1","m1"],"words":words}]})
    };
    document["lyrics"] = line(&["a0", "a1"]);
    assert_eq!(code_of(&document), None);
    for notes in [["a0", "b0"], ["b0", "b1"]] {
        document["lyrics"] = line(&notes);
        invalid(&document, "INVALID_LYRIC_TIMES", "/lyrics/part/0/of");
    }
}

#[test]
fn any_route_record_prevents_a_strophic_repeat() {
    let mut document = two_measures_of_quarters();
    let line = json!({"words":[[{"note_id":"a0","text":"la"}]]});
    document["lyrics"] = json!({"part":[line, line]});
    let unreached = |document: &Value| {
        decode(document)
            .unwrap()
            .notices
            .iter()
            .any(|notice| notice.code == "LYRIC_TIMES_EXCEED_ROUTE")
    };
    assert!(!unreached(&document));
    for routes in [
        json!({"target":[{"at":"m2"}]}),
        json!({"jump":[{"to":"end","at":"m2@2"}]}),
        json!({"repeat":[{"measures":["m2","m2"]}]}),
    ] {
        document["music"]["routes"] = routes;
        assert!(unreached(&document), "{}", document["music"]["routes"]);
    }
}

#[test]
fn a_return_follows_the_record_it_names_in_some_reading() {
    let source = |times: Value| json!({"id":"d","value":"p","times":times});
    let back = |times: Value| json!({"return_to":"d","text":"come prima","times":times});
    let check = |first: Vec<Value>, second: Vec<Value>| {
        let mut document = two_measures_of_quarters();
        document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m2"]}]});
        document["music"]["measures"][0]["directions"]["dynamic"] = json!(first);
        document["music"]["measures"][1]["directions"]["dynamic"] = json!(second);
        code_of(&document)
    };
    let refused = Some("INVALID_STATE_RETURN");
    let every = || json!([1, 2]);
    assert_eq!(check(vec![source(every())], vec![back(every())]), None);
    // Written order counts, not the order of a reading.
    assert_eq!(check(vec![back(every())], vec![source(every())]), refused);
    assert_eq!(check(vec![source(every()), back(every())], vec![]), None);
    assert_eq!(check(vec![back(every()), source(every())], vec![]), refused);
    assert_eq!(
        check(vec![source(json!([1]))], vec![back(json!([2]))]),
        None
    );
    assert_eq!(
        check(vec![source(json!([2]))], vec![back(json!([1]))]),
        refused
    );
    assert_eq!(
        check(vec![source(json!([3]))], vec![back(every())]),
        refused
    );
    assert_eq!(check(vec![source(every())], vec![back(json!([3]))]), None);
}

#[test]
fn a_tempo_has_a_text_or_a_metronome_mark() {
    for (row, valid) in [
        (json!({}), false),
        (json!({"beat":"4"}), false),
        (json!({"text":"Lento"}), true),
        (json!({"bpm":60}), true),
        (json!({"equals":"4."}), true),
    ] {
        let mut document = basic();
        document["music"]["measures"][0]["directions"] = json!({"tempo":[row]});
        let expected = (!valid).then_some("INVALID_SCORE_TEMPO_POINT");
        assert_eq!(code_of(&document), expected, "{row}");
    }
}

#[test]
fn number_from_has_no_bound_in_the_format() {
    let digits = "9".repeat(400);
    for (number, expected) in [
        ("-2147483648", None),
        ("2147483647", None),
        ("-0", None),
        ("-2147483649", Some("RESOURCE_LIMIT")),
        ("2147483648", Some("RESOURCE_LIMIT")),
        (&*digits, Some("RESOURCE_LIMIT")),
        ("1.5", Some("INVALID_JSON")),
        ("1.0", Some("INVALID_JSON")),
        ("1e2", Some("INVALID_JSON")),
        ("true", Some("INVALID_JSON")),
    ] {
        let mut document = basic();
        document["music"]["measures"][0]["number_from"] = json!("NUMBER");
        let text = document.to_string().replace("\"NUMBER\"", number);
        let code = read(text.as_bytes())
            .err()
            .map(|refusal| refusal.diagnostics[0].code);
        assert_eq!(code, expected, "{number}");
    }
}

#[test]
fn no_context_row_stands_at_the_end_of_its_measure() {
    for (table, mut row) in [
        ("clef", json!({"name":"bass","staff":"staff"})),
        ("key", json!({"key":["F#"]})),
        ("transpose", json!({"part":"part","transpose":"-M2"})),
        ("label", json!({"part":"part","name":"x"})),
    ] {
        for at in ["4", "end"] {
            row["at"] = json!(at);
            let mut document = basic();
            document["music"]["measures"][0]["context"] = json!({table:[row]});
            assert_eq!(code_of(&document), Some("INVALID_CONTEXT"), "{table} {at}");
        }
    }
}

#[test]
fn two_fermata_rows_each_state_their_side() {
    let mut document = basic();
    document["music"]["measures"][0]["voices"] =
        json!({"voice":[{"id":"n","note":"C4","type":"1","marks":["fermata"]}]});
    let mut rows = |rows: Value| {
        document["appearance"]["mark"] = rows;
        decode(&document)
    };
    let both = rows(json!([
        {"of":"n","mark":"fermata","placement":"above"},
        {"of":"n","mark":"fermata","placement":"below"}
    ]))
    .unwrap();
    assert!(both.notices.is_empty());
    let refusal = rows(json!([
        {"of":"n","mark":"fermata","color":"#FF0000"},
        {"of":"n","mark":"fermata","placement":"below"}
    ]))
    .unwrap_err();
    assert_eq!(refusal.diagnostics[0].code, "INVALID_APPEARANCE_PROPERTIES");
    let single = rows(json!([{"of":"n","mark":"fermata","placement":"above","color":"#FF0000"}]));
    assert_eq!(single.unwrap().notices[0].kind, "fixed_default");
}

#[test]
fn only_articulations_take_the_side_of_the_stem() {
    let mut document = basic();
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"name":"treble","staff":"staff"}]});
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"n","note":"C4","type":"4","marks":["staccato","up_bow","trill",
            {"other_ornament":{"text":"x"}},"caesura",{"other_articulation":{"texts":["y"]}},"fermata"]}
    ]});
    document["appearance"]["stem"] = json!([{"of":"n","direction":"up"}]);
    let score = decode(&document).unwrap().score;
    let sides: Vec<_> = score
        .derive(DerivationRule::MarkPlacement)
        .into_iter()
        .map(|row| row.value)
        .collect();
    assert_eq!(
        json!(sides),
        json!(["below", "above", "above", "above", "above", "below", "above"])
    );
}

#[test]
fn breath_marks_and_caesuras_go_above_unless_placed() {
    let mut document = basic();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"upper","staff":"staff"},{"id":"lower","staff":"staff"}]);
    document["music"]["measures"][0]["voices"] = json!({
        "upper":[{"note":"G5","type":"2"},{"note":"G5","type":"2"}],
        "lower":[
            {"id":"n","note":"C4","type":"4","marks":["staccato","breath_mark","fermata"]},
            {"note":"rest","type":"4","marks":["breath_mark","caesura"]},
            {"id":"placed","note":"C4","type":"4","marks":["tenuto","caesura"]},
            {"id":"placedRest","note":"rest","type":"4","marks":["breath_mark"]}
        ]
    });
    document["appearance"]["mark"] = json!([
        {"of":"placed","mark":"caesura","placement":"below"},
        {"of":"placedRest","mark":"breath_mark","placement":"below"}
    ]);
    let read = decode(&document).unwrap();
    let values = |rule| -> Vec<_> {
        read.score
            .derive(rule)
            .into_iter()
            .map(|row| row.value)
            .collect()
    };
    assert_eq!(
        json!(values(DerivationRule::MarkPlacement)),
        json!(["below", "above", "above", "above", "above", "below", "above", "above"])
    );
    let stacks: Vec<_> = values(DerivationRule::StackingOrder)
        .iter()
        .map(|value| (value[1].clone(), value[2].clone()))
        .collect();
    assert_eq!(
        json!(stacks),
        json!([
            ["Above", 1],
            ["Above", 2],
            ["Below", 1],
            ["Above", 1],
            ["Above", 2],
            ["Below", 1],
            ["Below", 2],
            ["Below", 1]
        ])
    );
    let written: Value = serde_json::from_slice(&write(&read.score)).unwrap();
    assert_eq!(written["appearance"], document["appearance"]);
}

#[test]
fn strong_accents_keep_their_side_whatever_the_stem_and_the_voice() {
    let marks = json!(["staccato", "strong_accent", "strong_accent_down"]);
    let mut document = basic();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"upper","staff":"staff"},{"id":"lower","staff":"staff"}]);
    document["music"]["measures"] = json!([
        {"id":"alone","time":"3/4","context":{"clef":[{"staff":"staff","name":"treble"}]},
         "voices":{"upper":[
            {"id":"up","note":"C4","type":"4","marks":marks},
            {"id":"down","note":"G5","type":"4","marks":marks},
            {"id":"placed","note":"G5","type":"4","marks":marks}]}},
        {"id":"together","voices":{
            "upper":[{"id":"high","note":"G5","type":"2","marks":marks},
                {"id":"first","note":"G4","type":"4","marks":marks}],
            "lower":[{"id":"low","note":"C4","type":"2","marks":marks},
                {"id":"second","note":"C4","type":"4"}]}}
    ]);
    document["appearance"] = json!({
        "shared_stem":[{"items":["first","second"]}],
        "mark":[
            {"of":"placed","mark":"strong_accent","placement":"below"},
            {"of":"placed","mark":"strong_accent_down","placement":"above"}
        ]
    });
    let score = decode(&document).unwrap().score;
    let mut sides = std::collections::BTreeMap::<_, Vec<_>>::new();
    for row in score.derive(DerivationRule::MarkPlacement) {
        let name = row.address.name.unwrap();
        sides.entry(name).or_default().push(row.value);
    }
    assert_eq!(
        json!(sides),
        json!({
            "up": ["below", "above", "below"],
            "down": ["above", "above", "below"],
            "placed": ["above", "above", "below"],
            "high": ["above", "above", "below"],
            "low": ["below", "above", "below"],
            "first": ["below", "above", "below"]
        })
    );
    let mut stacks = std::collections::BTreeMap::<_, Vec<_>>::new();
    for row in score.derive(DerivationRule::StackingOrder) {
        let name = row.address.name.unwrap();
        let Some(DerivationSubpart::Mark { mark, .. }) = row.address.subpart else {
            panic!("mark row")
        };
        let place = (mark.as_str(), row.value[1].clone(), row.value[2].clone());
        stacks.entry(name).or_default().push(place);
    }
    assert_eq!(
        json!(stacks["up"]),
        json!([
            ["strong_accent", "Above", 1],
            ["staccato", "Below", 1],
            ["strong_accent_down", "Below", 2]
        ])
    );
    assert_eq!(
        json!(stacks["placed"]),
        json!([
            ["staccato", "Above", 1],
            ["strong_accent_down", "Above", 2],
            ["strong_accent", "Below", 1]
        ])
    );
}

#[test]
fn a_fixed_default_is_accepted_wherever_its_record_stands() {
    // Each case: the record, the field, its default, a value refused there.
    let base = || {
        let mut document = two_measures_of_quarters();
        document["music"]["parts"][0]["ossia"] =
            json!([{"id":"easy","kind":"choice","staves":[{"id":"tiny","host":"staff"}]}]);
        document["music"]["parts"][0]["voices"] =
            json!([{"id":"voice","staff":"staff"},{"id":"alt","staff":"tiny"}]);
        document["music"]["measures"][1]["voices"]["alt"] = json!([{"note":"D4","type":"1"}]);
        document["music"]["measures"][0]["voices"]["voice"][0] = json!({"note":"rest","type":"4"});
        document["music"]["measures"][0]["voices"]["voice"][1]["graces"] =
            json!([{"note":"D4","type":"1"}]);
        document["music"]["measures"][0]["directions"]["tempo"] = json!([{"text":"a tempo"}]);
        document["music"]["measures"][1]["context"] =
            json!({"clef":[{"name":"treble","staff":"staff"}]});
        document["music"]["spans"] =
            json!({"pedal":[{"from":"m1","to":"m2","kind":"soft","part":"part"}]});
        document["music"]["routes"] = json!({"jump":[{"to":"end","at":"m1@end"}]});
        document["appearance"] = json!({"ossia":[{"of":"easy","side":"same_staff"}]});
        document
    };
    let canonical = write(&decode(&base()).unwrap().score);
    for (record, field, default, other) in [
        ("/music/measures/0", "align", json!("left"), json!("right")),
        (
            "/music/measures/0/directions/tempo/0",
            "beat",
            json!("4"),
            json!("8"),
        ),
        (
            "/music/measures/0/voices/voice/1/graces/0",
            "slash",
            json!(false),
            json!(true),
        ),
        (
            "/music/spans/pedal/0",
            "changes",
            json!([]),
            json!([{"at":"m1@1"}]),
        ),
        (
            "/music/routes/jump/0",
            "replica",
            json!("senza"),
            json!("con"),
        ),
        (
            "/appearance/ossia/0",
            "print_clef",
            json!(true),
            json!(false),
        ),
    ] {
        let mut document = base();
        document.pointer_mut(record).unwrap()[field] = default;
        let read = decode(&document).unwrap_or_else(|why| panic!("{field}: {why}"));
        assert_eq!(write(&read.score), canonical, "{field}");
        document.pointer_mut(record).unwrap()[field] = other;
        assert!(code_of(&document).is_some(), "{field}");
    }
    let mut document = basic();
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"name":"percussion","staff":"staff","octave":0}]});
    assert_eq!(code_of(&document), None);
}

#[test]
fn a_span_between_notes_joins_two_different_heads() {
    let mut document = two_measures_of_quarters();
    // The repeat brings each note back, and still joins it to nothing.
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m1"]}]});
    for (kind, code) in [
        ("tie", "INVALID_TIE"),
        ("slur", "INVALID_SLUR"),
        ("voice_leading", "INVALID_NOTATION_SPAN"),
        ("glissando", "INVALID_NOTATION_SPAN"),
    ] {
        document["music"]["spans"] = json!({kind:[{"from":"a0","to":"a0"}]});
        invalid(&document, code, &format!("/music/spans/{kind}/0"));
    }
    document["music"]["spans"] = json!({"slide":[{"from":"a0","to":"a0@end"}]});
    invalid(&document, "INVALID_NOTATION_SPAN", "/music/spans/slide/0");
    document["music"]["spans"] = json!({"slide":[{"from":"a0@end","to":"a1"}]});
    decode(&document).unwrap();
    // An arpeggio covers a range of heads, which may be one.
    document["music"]["spans"] = json!({"arpeggio":[{"bottom":"a0","top":"a0"}]});
    decode(&document).unwrap();
}

#[test]
fn numbers_inside_strings_have_no_sign() {
    let with = |change: &dyn Fn(&mut Value)| {
        let mut document = basic();
        document["music"]["measures"][0]["voices"] = json!({"voice":[
            {"tuplet":"3:2","items":[{"note":"C4","type":"8"},{"note":"C4","type":"8"},
                {"note":"C4","type":"8"}]}]});
        change(&mut document);
        code_of(&document)
    };
    assert_eq!(with(&|_| ()), None);
    for ratio in ["+3:2", "3:+2", "-3:2", "3: 2", ":2"] {
        let set = |document: &mut Value| {
            document["music"]["measures"][0]["voices"]["voice"][0]["tuplet"] = json!(ratio);
        };
        assert_eq!(with(&set), Some("INVALID_TUPLET"), "{ratio}");
    }
    for time in ["+4/4", "4/+4", "3++2/8"] {
        let set = |document: &mut Value| document["music"]["measures"][0]["time"] = json!(time);
        assert_eq!(with(&set), Some("INVALID_TIME_SIGNATURE"), "{time}");
    }
    for (note, code) in [
        ("C04", None),
        ("C-1", None),
        ("C10", Some("INVALID_PITCH_SPELLING")),
        // Without the form of a pitch, it would be an instrument.
        ("C+4", Some("INVALID_INSTRUMENT")),
        ("C--1", Some("INVALID_INSTRUMENT")),
    ] {
        let set = |document: &mut Value| {
            let items = &mut document["music"]["measures"][0]["voices"]["voice"][0]["items"];
            items[0]["note"] = json!(note);
        };
        assert_eq!(with(&set), code, "{note}");
    }
    for (interval, valid) in [("-M2", true), ("-M+2", false), ("M2", false)] {
        let set = |document: &mut Value| {
            document["music"]["measures"][0]["context"] =
                json!({"transpose":[{"part":"part","transpose":interval}]});
        };
        let expected = (!valid).then_some("INVALID_CONTEXT");
        assert_eq!(with(&set), expected, "{interval}");
    }
}

#[test]
fn a_cross_staff_tuplet_holds_notes_rests_and_spaces_at_any_depth() {
    let mut document = basic();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"lower"},{"id":"third"}]);
    document["music"]["measures"][0]["context"] = json!({"clef":[
        {"name":"treble","staff":"staff"},{"name":"bass","staff":"lower"},
        {"name":"bass","staff":"third"}]});
    let items = |item: Value| {
        json!({"voice":[{"tuplet":"6:4","items":[
            {"note":"C4","type":"8"},{"staff":"lower","note":"C3","type":"8"},item,
            {"note":"C4","type":"8"},{"space":"1/2"}]}]})
    };
    let nested = |head: Value| json!({"tuplet":"3:2","items":[head,{"space":"1"},{"space":"0"}]});
    for (item, valid) in [
        (json!({"note":"rest","type":"4"}), true),
        (json!({"staff":"lower","note":"rest","type":"4"}), true),
        (json!({"space":"1"}), true),
        (json!({"staff":"third","note":"C3","type":"4"}), false),
        (
            json!({"type":"4","chord":[{"note":"E4"},{"staff":"lower","note":"E3"}]}),
            false,
        ),
    ] {
        document["music"]["measures"][0]["voices"] = items(item.clone());
        let expected = (!valid).then_some("UNSUPPORTED_TUPLET_SCOPE");
        assert_eq!(code_of(&document), expected, "{item}");
    }
    let mut inner = nested(json!({"staff":"lower","note":"C3","type":"8"}));
    inner["items"][1] = json!({"note":"rest","type":"8"});
    inner["items"][2] = json!({"space":"1/2"});
    document["music"]["measures"][0]["voices"] = items(inner.clone());
    assert_eq!(code_of(&document), None);
    inner["items"][1]["staff"] = json!("third");
    document["music"]["measures"][0]["voices"] = items(inner);
    assert_eq!(code_of(&document), Some("UNSUPPORTED_TUPLET_SCOPE"));
}

/// The value of rule `lyric_round` for each syllable, by the name of its note.
fn default_passes(document: &Value) -> Value {
    let score = decode(document).unwrap().score;
    let canonical = serde_json::to_value(score.document()).unwrap();
    score
        .derive(DerivationRule::LyricRound)
        .into_iter()
        .map(|row| {
            let line = row.address.pointer.split('/').nth(3).unwrap().to_owned();
            let syllable = canonical.pointer(&row.address.pointer).unwrap();
            let name = syllable["note_id"].as_str().unwrap();
            (format!("{line}:{name}"), row.value)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn a_line_alone_in_a_repeat_is_sung_on_every_pass() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] =
        json!({"repeat":[{"measures":["m1","m1"],"rounds":3},{"measures":["m2","m2"]}]});
    let line = |notes: &[&str]| {
        let words: Vec<_> = notes
            .iter()
            .map(|note| json!([{"note_id":note,"text":"la"}]))
            .collect();
        json!({"words":words})
    };
    let mut refrain = line(&["b0"]);
    document["lyrics"] = json!({"part":[line(&["a0","b0"]), line(&["b1"])]});
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1,2,3],"0:b0":[1],"1:b1":[2]})
    );
    // Lines of another language, and of another part, are counted apart.
    document["lyrics"]["part"][1]["language"] = json!("de");
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1,2,3],"0:b0":[1,2],"1:b1":[1,2]})
    );
    // A line that writes its passes is still a second line there.
    refrain["times"] = json!([1, 2]);
    document["lyrics"] = json!({"part":[line(&["a0","b1"]), refrain]});
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1,2,3],"0:b1":[1],"1:b0":[2]})
    );
}

#[test]
fn outside_repeats_a_line_alone_in_a_measure_is_sung_on_every_visit() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] = json!({"jump":[
        {"to":"end","at":"m1@end","times":[2]},{"to":"start","at":"m2@end"}]});
    document["lyrics"] = json!({"part":[
        {"words":[[{"note_id":"a0","text":"la"}],[{"note_id":"b0","text":"la"}]]},
        {"words":[[{"note_id":"b0","text":"lo"}]]}]});
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1,2],"0:b0":[1],"1:b0":[2]})
    );
    // The second verse of m2 is never reached: the page misses a repeat.
    assert!(lyric_passes_exceed_the_route(&document));
}

#[test]
fn verses_keep_their_rounds_in_a_strophic_repeat() {
    let mut document = two_measures_of_quarters();
    document["lyrics"] = json!({"part":[
        {"words":[[{"note_id":"a0","text":"la"}],[{"note_id":"b0","text":"re","extender":true}]]},
        {"words":[[{"note_id":"a0","text":"lo"}]]},
        {"words":[[{"note_id":"a0","text":"lu"}]]}]});
    let score = decode(&document).unwrap().score;
    let strophic = score.derive(DerivationRule::StrophicRepeat);
    assert_eq!(strophic[0].value[1], 3);
    assert_eq!(score.routes().printed().visits().len(), 6);
    // The refrain under line 1 has other lines beside it in the repeat.
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1],"0:b0":[1],"1:a0":[2],"2:a0":[3]})
    );
    // One line proposes nothing.
    document["lyrics"]["part"] = json!([document["lyrics"]["part"][0]]);
    let score = decode(&document).unwrap().score;
    assert!(score.derive(DerivationRule::StrophicRepeat)[0]
        .value
        .is_null());
}

#[test]
fn a_syllable_is_sung_only_where_its_note_sounds() {
    // One line has a syllable on each of two alternatives at one moment.
    let mut document = two_measures_of_quarters();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"low","staff":"staff"}]);
    document["music"]["measures"][0]["voices"]["voice"][0]["times"] = json!([1]);
    document["music"]["measures"][0]["voices"]["low"] =
        json!([{"id":"l0","note":"E4","type":"4","times":[2]}]);
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m1"]}]});
    document["lyrics"] = json!({"part":[{"words":[
        [{"note_id":"a0","text":"la"}],[{"note_id":"l0","text":"lo"}]]}]});
    let read = decode(&document).unwrap();
    assert!(read.notices.iter().all(|n| n.severity == Severity::Info));
    // Written passes that never meet a sounding note are a warning.
    document["lyrics"]["part"][0]["times"] = json!([1, 2]);
    assert!(lyric_passes_exceed_the_route(&document));
    // Words under a silent cue note are printed only.
    let mut document = two_measures_of_quarters();
    document["music"]["measures"][0]["voices"]["voice"][0]["cue"] = json!(true);
    document["lyrics"] = json!({"part":[{"times":[1],"words":[[{"note_id":"a0","text":"la"}]]}]});
    assert!(!lyric_passes_exceed_the_route(&document));
    // A chord sings on its lowest sounding head.
    document["music"]["measures"][0]["voices"]["voice"][0] = json!({"type":"4","chord":[
        {"id":"a0","note":"A3","cue":true},{"id":"c","note":"C5"}]});
    document["lyrics"]["part"] = json!([
        {"times":[1],"words":[[{"note_id":"a0","text":"la"}]]},
        {"times":[1],"words":[[{"note_id":"a0","text":"lo"}]]}]);
    invalid(&document, "LYRIC_SLOT_CONFLICT", "/lyrics/part/1/words/0/0");
}

#[test]
fn an_extender_stops_at_another_line_that_is_alone_in_the_next_measure() {
    let mut document = two_measures_of_quarters();
    document["lyrics"] = json!({"part":[
        {"language":"de","words":[[{"note_id":"a2","text":"la","extender":true}]]},
        {"language":"de","times":[1],"words":[[{"note_id":"b1","text":"lo"}]]}]});
    let end = |document: &Value| {
        let score = decode(document).unwrap().score;
        let value = &score.derive(DerivationRule::LyricExtenderEnd)[0].value;
        value[0]["name"].clone()
    };
    assert_eq!(end(&document), "b0");
    document["lyrics"]["part"][1]["times"] = json!([3]);
    // Line 1 is alone in m1 and sung on every pass there.
    assert_eq!(end(&document), "b0");
    document["lyrics"]["part"][0]["times"] = json!([1]);
    assert_eq!(end(&document), "b3");
}

#[test]
fn minor_and_solfege_spellings_of_chord_symbols() {
    let value = |text: &str| {
        let mut document = basic();
        document["music"]["measures"][0]["directions"] =
            json!({"harmony":[{"staff":"staff","value":text}]});
        let score = decode(&document).ok()?.score;
        let directions = score.document().music.measures[0].directions.clone()?;
        Some(directions.harmony?[0].value.clone())
    };
    for (text, expected) in [
        ("Cmin", "Cm"),
        ("C-", "Cm"),
        ("Cmin7", "Cm7"),
        ("C-7b5", "Cm7b5"),
        ("AminMaj7", "AmMaj7"),
        ("Bbmin13", "Bbm13"),
        ("DoM", "C"),
        ("Re", "D"),
    ] {
        assert_eq!(value(text).as_deref(), Some(expected), "{text}");
    }
    // `Do` could be C or Ddim; `-` stands for the `m` of minor only.
    for text in ["Do", "Do7", "C-aj7", "Cminaj7", "Cmi7"] {
        assert_eq!(value(text), None, "{text}");
    }
}

#[test]
fn a_repeat_of_one_round_returns_nowhere() {
    let mut document = two_measures_of_quarters();
    let mut returns = |repeat: Value| {
        document["music"]["routes"] = json!({ "repeat": [repeat] });
        let score = decode(&document).unwrap().score;
        let rows = score.derive(DerivationRule::RepeatReturns);
        rows[0].value.as_array().unwrap().len()
    };
    assert_eq!(returns(json!({"measures":["m1","m2"],"rounds":1})), 0);
    assert_eq!(returns(json!({"measures":["m1","m2"]})), 1);
    assert_eq!(
        returns(json!({"measures":["m1","m2"],"endings":[{"measures":["m2","m2"],"times":[1]}]})),
        0
    );
}

#[test]
fn a_local_hairpin_with_passes_may_touch_a_choice() {
    let mut document = two_measures_of_quarters();
    document["music"]["parts"][0]["ossia"] =
        json!([{"id":"easy","kind":"choice","staves":[{"id":"tiny","host":"staff"}]}]);
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"alt","staff":"tiny"}]);
    document["music"]["measures"][1]["voices"]["alt"] = json!([{"note":"D4","type":"1"}]);
    let hairpin = |to: &str| json!({"hairpin":[{"from":"m1","to":to,"kind":"crescendo","scope":"voice","times":[1]}]});
    document["music"]["spans"] = hairpin("m1@end");
    decode(&document).unwrap();
    document["music"]["spans"] = hairpin("m2@1");
    invalid(
        &document,
        "OSSIA_TIMES_NOT_ALLOWED",
        "/music/spans/hairpin/0",
    );
}

#[test]
fn an_omission_may_shorten_a_melisma_but_not_break_it() {
    let mut document = two_measures_of_quarters();
    document["lyrics"] =
        json!({"part":[{"words":[[{"note_id":"a0","text":"Ah","extender":true}]]}]});
    let mut omit = |from: &str, to: &str| {
        document["music"]["omissions"] =
            json!([{"from":from,"to":to,"voices":["voice"],"signs":["s1"]}]);
        code_of(&document)
    };
    assert_eq!(omit("m2", "m2@end"), None);
    assert_eq!(omit("m1", "m2@end"), None);
    // Without its syllable, or behind a gap, the rest would be sung wordless.
    for (from, to) in [("m1", "m1@1"), ("m1@1", "m1@2"), ("m1@3", "m1@end")] {
        assert_eq!(omit(from, to), Some("LYRIC_EXTENSION_NOT_PLAYED"), "{from}");
    }
}

#[test]
fn minus_zero_is_a_spelling_of_the_integer_zero() {
    let text = basic()
        .to_string()
        .replace("\"id\":\"first\"", "\"id\":\"first\",\"number_from\":-0");
    let read = read(text.as_bytes()).unwrap();
    assert!(read.notices.iter().any(|notice| {
        notice.kind == "equivalent_spelling" && notice.pointer == "/music/measures/0/number_from"
    }));
    let canonical = String::from_utf8(write(&read.score)).unwrap();
    assert!(canonical.contains("\"number_from\": 0"));
}

#[test]
fn a_text_that_goes_on_in_a_second_line_makes_no_verses() {
    let line = |notes: &[&str]| {
        let words: Vec<_> = notes
            .iter()
            .map(|note| json!([{"note_id":note,"text":"la"}]))
            .collect();
        json!({ "words": words })
    };
    let strophic = |lines: Value| {
        let mut document = two_measures_of_quarters();
        let bar = document["music"]["measures"][1].clone();
        for name in ["c", "d"] {
            let mut next = bar.clone();
            next["id"] = json!(name);
            next.as_object_mut().unwrap().remove("directions");
            next["voices"]["voice"] = json!([{"id":format!("{name}0"),"note":"C4","type":"1"}]);
            document["music"]["measures"]
                .as_array_mut()
                .unwrap()
                .push(next);
        }
        document["lyrics"] = json!({ "part": lines });
        let score = decode(&document).map_err(|refusal| refusal.diagnostics[0].code)?;
        let model = score.score.routes();
        Ok::<_, &str>(model.repeats().first().map(|r| (r.first, r.last, r.rounds)))
    };
    // The second line begins where the first has ended, also under its extender.
    assert_eq!(strophic(json!([line(&["a0"]), line(&["b0"])])), Ok(None));
    let mut held = line(&["a0"]);
    held["words"][0][0]["extender"] = json!(true);
    assert_eq!(strophic(json!([held, line(&["b0"])])), Ok(None));
    // Beside two verses it neither counts nor belongs to the repeat.
    assert_eq!(
        strophic(json!([line(&["a0"]), line(&["a0"]), line(&["b0"])])),
        Ok(Some((0, 0, 2)))
    );
    // A refrain with written passes belongs to it.
    let mut refrain = line(&["c0"]);
    refrain["times"] = json!([1, 2]);
    assert_eq!(
        strophic(json!([line(&["a0"]), line(&["a0"]), refrain])),
        Ok(Some((0, 2, 2)))
    );
    // Two blocks of verses are separate sections.
    assert_eq!(
        strophic(json!([
            line(&["a0"]),
            line(&["a0"]),
            line(&["c0"]),
            line(&["c0"])
        ])),
        Err("INCONSISTENT_STROPHIC_PASSES")
    );
}

#[test]
fn words_under_cue_notes_count_for_nothing() {
    let mut document = two_measures_of_quarters();
    document["music"]["parts"][0]["voices"] =
        json!([{"id":"voice","staff":"staff"},{"id":"low","staff":"staff"}]);
    document["music"]["measures"][0]["voices"]["low"] = json!([{"space":"1"},
        {"id":"cue","note":"E3","type":"4","cue":true}]);
    document["lyrics"] = json!({"part":[
        {"words":[[{"note_id":"a0","text":"la","extender":true}]]},
        {"words":[[{"note_id":"cue","text":"li"}]]},
        {"words":[[{"note_id":"b0","text":"lo"}]]}]});
    // The cued line is no verse: the third line is the second of the group.
    let read = decode(&document).unwrap();
    assert!(read.notices.iter().all(|n| n.severity == Severity::Info));
    assert_eq!(read.score.routes().printed().visits().len(), 2);
    document["music"]["routes"] = json!({"repeat":[{"measures":["m1","m2"]}]});
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1],"1:cue":[],"2:b0":[2]})
    );
    // Nor does a cued syllable of its own line end the extender.
    document["lyrics"]["part"] = json!([{"words":[
        [{"note_id":"a0","text":"la","extender":true}],[{"note_id":"cue","text":"li"}]]}]);
    let score = decode(&document).unwrap().score;
    let end = &score.derive(DerivationRule::LyricExtenderEnd)[0].value;
    assert_eq!(end[0]["name"], "b3");
}

#[test]
fn the_place_of_a_syllable_ignores_the_repeat_its_note_counts() {
    let mut document = two_measures_of_quarters();
    document["music"]["routes"] =
        json!({"repeat":[{"measures":["m1","m2"],"rounds":3},{"measures":["m2","m2"]}]});
    let note = &mut document["music"]["measures"][1]["voices"]["voice"][0];
    note["times"] = json!([1]);
    note["of"] = json!(["m1", "m2"]);
    document["lyrics"] = json!({"part":[
        {"words":[[{"note_id":"a0","text":"la"}],[{"note_id":"b0","text":"la"}]]},
        {"words":[[{"note_id":"a1","text":"lo"}]]}]});
    assert_eq!(
        default_passes(&document),
        json!({"0:a0":[1],"0:b0":[1,2],"1:a1":[2]})
    );
}

/// The canonical bytes, which must be the same with the rows of a list the other way round.
fn written_in_either_order(document: &Value, list: &str) -> Value {
    let mut other = document.clone();
    let rows = other.pointer_mut(list).unwrap().as_array_mut().unwrap();
    assert!(rows.len() > 1);
    rows.reverse();
    let [bytes, reversed] = [document, &other].map(|input| write(&decode(input).unwrap().score));
    assert_eq!(
        String::from_utf8(bytes.clone()).unwrap(),
        String::from_utf8(reversed).unwrap()
    );
    assert_eq!(write(&read(&bytes).unwrap().score), bytes);
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn rows_at_one_place_have_one_order() {
    let mut document = two_measures_of_quarters();
    let part = &mut document["music"]["parts"][0];
    part["name"] = json!({"value":"Piano"});
    part["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    document["music"]["measures"][1]["directions"] = json!({
        "rehearsal":[{"id":"mark","text":"A"}],
        "dynamic":[{"id":"loud","value":"f"}],
        "tempo":[{"id":"slow","text":"Adagio"}]
    });
    document["music"]["spans"] =
        json!({"hairpin":[{"id":"grow","from":"m2","to":"m2@2","kind":"crescendo"}]});
    document["music"]["routes"] = json!({"target":[{"id":"sign","at":"m2","text":"${segno}"}]});
    let rows = ["slow", "loud", "grow", "sign", "mark"].map(|of| json!({"of":of,"staff":"lower"}));
    document["appearance"] = json!({
        "display_staff": rows,
        "part_label": [
            {"of":"part","label":"abbreviation","size":"cue"},
            {"of":"part","label":"name","size":"cue"}
        ]
    });
    let canonical = written_in_either_order(&document, "/appearance/display_staff");
    let order: Vec<_> = canonical["appearance"]["display_staff"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["of"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["mark", "sign", "grow", "loud", "slow"]);
    let canonical = written_in_either_order(&document, "/appearance/part_label");
    assert_eq!(canonical["appearance"]["part_label"][0]["label"], "name");
}

#[test]
fn ossia_rows_follow_the_ossias_of_the_file() {
    let mut document = two_measures_of_quarters();
    let part = &mut document["music"]["parts"][0];
    part["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    part["voices"] = json!([
        {"id":"voice","staff":"staff"},{"id":"early","staff":"below"},{"id":"late","staff":"above"}
    ]);
    // The ossia of the first staff begins later than that of the second. Hosts may come in any order.
    part["ossia"] = json!([
        {"id":"second","kind":"decoration","staves":[{"id":"below","host":"lower"}]},
        {"id":"first","kind":"decoration","staves":[{"id":"above","host":"staff"}]}
    ]);
    for (measure, voice) in [(0, "early"), (1, "late")] {
        document["music"]["measures"][measure]["voices"][voice] = json!([{"note":"E4","type":"1"}]);
    }
    document["appearance"] =
        json!({"ossia":[{"of":"second","side":"below"},{"of":"first","side":"below"}]});
    let canonical = written_in_either_order(&document, "/appearance/ossia");
    for rows in ["/music/parts/0/ossia/0/id", "/appearance/ossia/0/of"] {
        assert_eq!(canonical.pointer(rows).unwrap(), "first");
    }
    assert_eq!(canonical["music"]["parts"][0]["voices"][1]["id"], "late");
    written_in_either_order(&document, "/music/parts/0/ossia");
}

#[test]
fn a_transposition_has_no_leading_zeros() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"][1]["context"] =
        json!({"transpose":[{"part":"part","transpose":"-M02"}]});
    let first = decode(&document).unwrap();
    assert!(first
        .notices
        .iter()
        .any(|n| n.kind == "equivalent_spelling" && n.pointer.ends_with("/transpose/0/transpose")));
    let bytes = write(&first.score);
    assert!(String::from_utf8(bytes.clone())
        .unwrap()
        .contains(r#""transpose": "-M2""#));
    assert!(read(&bytes).unwrap().notices.is_empty());
}

#[test]
fn with_natural_false_is_the_default_of_a_mark() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"][0]["voices"]["voice"][0]["marks"] = json!(["trill"]);
    document["appearance"] = json!({"mark":[{"of":"a0","mark":"trill","with_natural":false}]});
    let score = decode(&document).unwrap().score;
    assert!(score.document().appearance.is_none());
}

/// The pieces are compared with the text as it is read, and cut from its canonical spelling.
#[test]
fn a_spread_is_cut_from_the_canonical_text() {
    let mut document = two_measures_of_quarters();
    for (pieces, text, canonical) in [
        (["*cre * ", "scen"], "*cre*  scen", ["*cre*  ", "scen"]),
        ([" cre", " scen"], "cre scen", ["cre ", "scen"]),
        (["*cre ", "*scen"], "*cre* scen", ["*cre* ", "scen"]),
        (["cre *", " scen*"], "cre  *scen*", ["cre  ", "*scen*"]),
        (["*cre", "scen*"], "*crescen*", ["*cre", "scen*"]),
        // A cut may stand between the signs that close one run and open the next.
        (["*a***", "b**"], "*a***b**", ["*a*", "**b**"]),
        (["*a*", "**b**"], "*a***b**", ["*a*", "**b**"]),
        (["***a***", "*b*"], "***a****b*", ["***a***", "*b*"]),
        (["a\\\\", "$$ b"], "a\\\\$$ b", ["a\\\\", "$$ b"]),
        (
            ["a ${segno}", "${coda}"],
            "a ${segno}${coda}",
            ["a ${segno}", "${coda}"],
        ),
    ] {
        document["music"]["spans"]["line"] =
            json!([{"id":"l","from":"m1","to":"m2","text":pieces.concat()}]);
        document["appearance"]["span"] = json!([{"of":"l","spread":pieces}]);
        let score = decode(&document).unwrap().score;
        let written = serde_json::to_value(score.document()).unwrap();
        assert_eq!(written["music"]["spans"]["line"][0]["text"], text);
        assert_eq!(written["appearance"]["span"][0]["spread"], json!(canonical));
        assert!(read(&write(&score)).unwrap().notices.is_empty());
    }
    // Not inside the closing sign, nor inside the opening one.
    for pieces in [["**a*", "**b*"], ["*a**", "*b**"]] {
        document["music"]["spans"]["line"][0]["text"] = json!(pieces.concat());
        document["appearance"]["span"][0]["spread"] = json!(pieces);
        invalid(
            &document,
            "INVALID_LINE_SPREAD",
            "/appearance/span/0/spread",
        );
    }
    for pieces in [["cre", " "], ["", "cre"], ["cre*", "*scen"]] {
        document["music"]["spans"]["line"][0]["text"] = json!("cre");
        document["appearance"]["span"][0]["spread"] = json!(pieces);
        invalid(
            &document,
            "INVALID_LINE_SPREAD",
            "/appearance/span/0/spread",
        );
    }
}

#[test]
fn a_span_written_twice_is_refused_unless_something_differs() {
    let mut document = two_measures_of_quarters();
    for (table, row, field, other) in [
        ("tie", json!({"from":"a0","to":"a1"}), "to", json!("a2")),
        ("slur", json!({"from":"a0","to":"b1"}), "to", json!("b2")),
        (
            "slide",
            json!({"from":"a0","to":"a1","text":"gliss."}),
            "text",
            json!("slide"),
        ),
        (
            "hairpin",
            json!({"from":"m1","to":"m2","kind":"crescendo"}),
            "scope",
            json!("staff"),
        ),
        (
            "line",
            json!({"from":"m1","to":"m2","scope":"part"}),
            "text",
            json!("rit."),
        ),
    ] {
        document["music"]["spans"] = json!({table: [row, row]});
        let second = format!("/music/spans/{table}/1");
        invalid(&document, "DUPLICATE_SPAN", &second);
        document["music"]["spans"][table][1][field] = other;
        if table != "tie" {
            decode(&document).unwrap();
        }
    }
    // Names and written defaults make no difference; the place is that of the input.
    document["music"]["spans"] = json!({"hairpin":[
        {"id":"first","from":"m1@1","to":"m2","kind":"crescendo"},
        {"from":"m1","to":"m2","kind":"crescendo"},
        {"id":"second","from":"m1@2/2","to":"m2","kind":"crescendo","niente":false}
    ]});
    invalid(&document, "DUPLICATE_SPAN", "/music/spans/hairpin/2");
}

#[test]
fn spans_that_look_different_are_not_doubles() {
    let mut document = two_measures_of_quarters();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    document["music"]["spans"] = json!({"line":[
        {"id":"one","from":"m1","to":"m2"},
        {"id":"two","from":"m1","to":"m2"},
        {"id":"three","from":"m1","to":"m2"}
    ]});
    let styles = |rows: Value| {
        let mut document = document.clone();
        document["appearance"] = rows;
        document
    };
    let kept = styles(json!({
        "span":[{"of":"one","placement":"above"},{"of":"two","placement":"below"}],
        "display_staff":[{"of":"three","staff":"lower"}]
    }));
    decode(&kept).unwrap();
    // The first and the third look the same, in whatever spelling and order.
    let doubled = styles(json!({
        "span":[{"of":"three","enclosure":"none","color":"#ff00aa"},{"of":"one","color":"#FFFF00AA"}],
        "span_end":[
            {"of":"one","end":"start","line_end":"up"},{"of":"one","end":"end","line_end":"down"},
            {"of":"three","end":"end","line_end":"down"},{"of":"three","end":"start","line_end":"up"}
        ]
    }));
    invalid(&doubled, "DUPLICATE_SPAN", "/music/spans/line/2");
}

#[test]
fn a_unison_down_is_a_unison() {
    let with = |interval: &str| {
        let mut document = basic();
        document["music"]["measures"][0]["context"] =
            json!({"transpose":[{"part":"part","transpose":interval}]});
        String::from_utf8(write(&decode(&document).unwrap().score)).unwrap()
    };
    let plain = with("+P1");
    assert!(!plain.contains("transpose"));
    assert_eq!(with("-P1"), plain);
    assert_eq!(with("-P01"), plain);
    let mut document = two_measures_of_quarters();
    document["music"]["measures"][1]["context"] =
        json!({"transpose":[{"part":"part","transpose":"-P1"}]});
    let read = decode(&document).unwrap();
    assert!(read
        .notices
        .iter()
        .any(|n| n.kind == "equivalent_spelling" && n.pointer.ends_with("/transpose/0/transpose")));
    let bytes = String::from_utf8(write(&read.score)).unwrap();
    assert!(bytes.contains(r#""transpose": "+P1""#));
}

#[test]
fn rows_of_member_staves_follow_the_canonical_order_of_the_staves() {
    let mut document = two_measures_of_quarters();
    let part = &mut document["music"]["parts"][0];
    part["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    part["voices"] = json!([
        {"id":"voice","staff":"staff"},{"id":"low","staff":"below"},{"id":"high","staff":"above"}
    ]);
    // The writer sorts the member staves by their hosts, and their clefs with them.
    part["ossia"] = json!([{"kind":"decoration","staves":[
        {"id":"below","host":"lower"},{"id":"above","host":"staff"}
    ]}]);
    let bar = &mut document["music"]["measures"][1];
    for voice in ["low", "high"] {
        bar["voices"][voice] = json!([{"note":"E4","type":"1"}]);
    }
    bar["context"] = json!({"clef":[
        {"name":"bass","staff":"below"},{"name":"treble","staff":"above"},{"name":"alto","staff":"lower"}
    ]});
    let canonical = written_in_either_order(&document, "/music/measures/1/context/clef");
    let clefs = canonical["music"]["measures"][1]["context"]["clef"]
        .as_array()
        .unwrap();
    let staves: Vec<_> = clefs.iter().map(|row| row["staff"].as_str()).collect();
    assert_eq!(staves, [Some("lower"), Some("above"), Some("below")]);
}

#[test]
fn an_arpeggio_on_member_staves_goes_up_by_their_hosts() {
    let mut document = two_measures_of_quarters();
    let part = &mut document["music"]["parts"][0];
    part["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    part["voices"] = json!([
        {"id":"voice","staff":"staff"},{"id":"low","staff":"below"},{"id":"high","staff":"above"}
    ]);
    part["ossia"] = json!([{"kind":"merge","staves":[
        {"id":"below","host":"lower"},{"id":"above","host":"staff"}
    ]}]);
    let voices = &mut document["music"]["measures"][1]["voices"];
    voices["low"] = json!([{"id":"deep","note":"C3","type":"1"}]);
    voices["high"] = json!([{"id":"tall","note":"C5","type":"1"}]);
    document["music"]["spans"] = json!({"arpeggio":[{"bottom":"deep","top":"tall"}]});
    let first = decode(&document).unwrap();
    let ends = &first.score.document().music.spans.as_ref().unwrap();
    assert_eq!(ends.arpeggio.as_ref().unwrap()[0].bottom, "deep");
    let bytes = write(&first.score);
    assert_eq!(write(&read(&bytes).unwrap().score), bytes);
}

#[test]
fn the_signs_of_a_repeat_are_distinct_also_without_a_choice() {
    let mut document = basic();
    document["music"]["measures"][0]["directions"] = json!({
        "text": [{"id":"one", "staff":"staff", "text":"bis"}, {"id":"two", "staff":"staff", "text":"ter"}]
    });
    document["music"]["routes"] =
        json!({"repeat": [{"measures":["first", "first"], "signs":["one", "two"]}]});
    decode(&document).unwrap();
    let signs = &mut document["music"]["routes"]["repeat"][0]["signs"];
    *signs = json!(["one", "two", "one"]);
    invalid(
        &document,
        "INVALID_CHOICE",
        "/music/routes/repeat/0/signs/2",
    );
}

/// The score written after leaving out derived values, and how many went.
fn dropped(document: &Value) -> (Value, usize) {
    let score = decode(document).unwrap().score;
    let result = drop_derived(&score).unwrap();
    for &rule in DerivationRule::ALL {
        let values = |score: &Score| -> Vec<Value> {
            score
                .derive(rule)
                .into_iter()
                .map(|row| row.value)
                .collect()
        };
        assert_eq!(values(&score), values(&result.score), "{}", rule.name());
    }
    let bytes = write(&result.score);
    let again = drop_derived(&result.score).unwrap();
    assert_eq!(again.count, 0);
    assert_eq!(write(&again.score), bytes);
    assert_eq!(write(&read(&bytes).unwrap().score), bytes);
    (serde_json::from_slice(&bytes).unwrap(), result.count)
}

fn with_notes(notes: Value) -> Value {
    let mut document = basic();
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"name":"treble","staff":"staff"}]});
    document["music"]["measures"][0]["voices"] = json!({ "voice": notes });
    document
}

#[test]
fn dropping_derived_values_keeps_the_values_that_differ() {
    let mut document = with_notes(json!([
        {"id":"low","note":"E4","type":"2"},{"id":"high","note":"E5","type":"2"}
    ]));
    document["appearance"] = json!({"stem":[
        {"of":"low","direction":"up"},{"of":"high","direction":"up"}
    ]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert_eq!(
        result["appearance"],
        json!({"stem":[{"of":"high","direction":"up"}]})
    );
    // Names stay, also when nothing refers to them any more.
    assert_eq!(
        result["music"]["measures"][0]["voices"]["voice"][0]["id"],
        "low"
    );
}

#[test]
fn rows_tables_and_appearance_go_when_only_addresses_are_left() {
    let mut document = with_notes(json!([
        {"id":"a","note":"E4","type":"2","marks":["staccato"]},
        {"id":"b","note":"E5","type":"2"}
    ]));
    document["appearance"] = json!({
        "stem":[{"of":"a","direction":"up"},{"of":"b","direction":"down"}],
        "mark":[{"of":"a","mark":"staccato","placement":"below"}]
    });
    let (result, count) = dropped(&document);
    assert_eq!(count, 3);
    assert!(result.get("appearance").is_none());

    // The row stays for its other field.
    document["appearance"] = json!({"stem":[{"of":"a","direction":"up","color":"#FF0000"}]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert_eq!(
        result["appearance"]["stem"],
        json!([{"of":"a","color":"#FF0000"}])
    );
}

#[test]
fn the_direction_of_a_shared_stem_goes_and_the_shared_stem_stays() {
    let mut document = with_notes(json!([{"id":"high","note":"G4","type":"1"}]));
    let part = &mut document["music"]["parts"][0];
    part["voices"] = json!([{"id":"voice","staff":"staff"},{"id":"low","staff":"staff"}]);
    document["music"]["measures"][0]["voices"] = json!({
        "voice":[{"id":"high","note":"G4","type":"2"},{"note":"rest","type":"2"}],
        "low":[{"id":"deep","note":"E4","type":"2"}]
    });
    let rows = json!([{"items":["high","deep"]}]);
    document["appearance"] = json!({ "shared_stem": rows });
    let value = decode(&document)
        .unwrap()
        .score
        .derive(DerivationRule::SharedStemDirection)
        .remove(0)
        .value;
    document["appearance"]["shared_stem"][0]["direction"] = value.clone();
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert_eq!(result["appearance"]["shared_stem"], rows);

    let other = if value == "up" { "down" } else { "up" };
    document["appearance"]["shared_stem"][0]["direction"] = json!(other);
    assert_eq!(dropped(&document).1, 0);
}

#[test]
fn a_row_for_two_endings_goes_only_where_it_equals_the_default_of_both() {
    let bar = |name: &str| json!({"id":name,"voices":{"voice":[{"note":"C4","type":"1"}]}});
    let mut document = basic();
    let mut bars = ["a", "b", "c", "d"].map(bar);
    bars[0]["time"] = json!("4/4");
    document["music"]["measures"] = json!(bars);
    let ending =
        |first: &str, last: &str, pass: u32| json!({"measures":[first,last],"times":[pass]});
    let outer = json!({"measures":["a","d"],"endings":[ending("b","b",1),ending("c","d",2)]});
    document["music"]["routes"] = json!({"repeat":[
        outer,
        {"measures":["c","d"],"endings":[ending("c","c",1),ending("d","d",2)]}
    ]});
    // The bracket of the outer repeat ends without a hook at `d`, that of the inner one with one.
    for value in ["none", "down"] {
        document["appearance"] = json!({"ending":[{"of":"c","line_end":value}]});
        let (result, count) = dropped(&document);
        assert_eq!(count, 0);
        assert_eq!(result["appearance"], document["appearance"]);
    }
    // Here both end with a hook.
    document["music"]["routes"]["repeat"][0] =
        json!({"measures":["a","d"],"endings":[ending("a","b",2),ending("c","d",1)]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert!(result.get("appearance").is_none());
}

#[test]
fn default_joins_across_two_staves_are_omitted() {
    let mut document = basic();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    document["music"]["measures"][0]["context"] = json!({"clef":[
        {"name":"treble","staff":"staff"},{"name":"bass","staff":"lower"}
    ]});
    document["music"]["measures"][0]["voices"] = json!({"voice":[
        {"id":"n1","note":"A3","type":"8","staff":"lower"},{"id":"n2","note":"E4","type":"8"},
        {"id":"n3","note":"A3","type":"8","staff":"lower"},{"id":"n4","note":"E4","type":"8"},
        {"id":"n5","note":"E4","type":"2"}
    ]});
    document["appearance"] = json!({
        "beam":[{"of":"n1","depth":0},{"of":"n2","depth":1},{"of":"n3","depth":1},{"of":"n4","depth":1}],
        "stem":[{"of":"n5","direction":"up"}]
    });
    let (result, count) = dropped(&document);
    assert_eq!(count, 5);
    assert!(result.get("appearance").is_none());
}

#[test]
fn content_fields_and_texts_with_a_derived_value_go() {
    let mut document = basic();
    document["music"]["parts"][0]["name"] = json!({"value":"Flute","text":"Flute"});
    let bar = json!([{"note":"C4","type":"1"}]);
    document["music"]["measures"] = json!([
        {"id":"a","time":"4/4","length":"4","numbered":true,
         "voices":{"voice":[{"note":"C4","type":"1","staff":"staff"}]}},
        {"id":"b","voices":{"voice": bar}},
        {"id":"c","voices":{"voice": bar}}
    ]);
    document["music"]["routes"] = json!({"repeat":[{"measures":["a","c"],"endings":[
        {"measures":["b","b"],"times":[1],"text":"1."},
        {"measures":["c","c"],"times":[2],"text":"Last"}
    ]}]});
    document["appearance"] = json!({"measure":[{"of":"a","text":"1"},{"of":"b","text":"*2*"}]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 6);
    let music = &result["music"];
    assert_eq!(music["parts"][0]["name"], json!({"value":"Flute"}));
    assert_eq!(
        music["measures"][0],
        json!({"id":"a","time":"4/4","voices":{"voice": bar}})
    );
    assert_eq!(
        result["appearance"],
        json!({"measure":[{"of":"b","text":"*2*"}]})
    );
    let endings = &music["routes"]["repeat"][0]["endings"];
    assert!(endings[0].get("text").is_none());
    assert_eq!(endings[1]["text"], "Last");
}

/// Whether each item of the voice is selected, for the visits of all readings.
fn selected(document: &Value) -> Vec<Vec<bool>> {
    let score = decode(document).unwrap().score;
    let mut selected = Vec::new();
    for view in score.readings() {
        for visit in 1..=view.route.visits().len() {
            let heads = (0..3).map(|item| view.selects_head(visit, "voice", item, 0));
            selected.push(heads.collect());
        }
    }
    selected
}

#[test]
fn passes_go_only_where_they_leave_nothing_out() {
    let whole = json!([{"note":"C4","type":"1"}]);
    let mut document = basic();
    document["music"]["measures"] = json!([
        {"id":"a","time":"4/4","voices":{"voice":[{"note":"C4","type":"1","times":[1,2],"of":["a","b"]}]}},
        {"id":"b","voices":{"voice": whole}}
    ]);
    document["music"]["routes"] = json!({"repeat":[{"measures":["a","b"]}]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 2);
    let note = &result["music"]["measures"][0]["voices"]["voice"][0];
    assert_eq!(*note, json!({"note":"C4","type":"1"}));
    // A repeat without a printed count may be played more often.
    document["music"]["measures"][0]["directions"] =
        json!({"text":[{"id":"sign","staff":"staff","text":"open"}]});
    document["music"]["routes"]["repeat"][0]["rounds"] = json!("open");
    document["music"]["routes"]["repeat"][0]["signs"] = json!(["sign"]);
    assert_eq!(dropped(&document).1, 1);
    document["music"]["routes"]["repeat"][0] = json!({"measures":["a","b"],"rounds":3});
    let (result, count) = dropped(&document);
    let note = &result["music"]["measures"][0]["voices"]["voice"][0];
    assert_eq!(
        (count, note),
        (1, &json!({"note":"C4","type":"1","times":[1,2]}))
    );

    // The omission begins where the voice passes once. Its `times` is the derived list, but
    // without it the omission is active again after the return to `b`.
    let mut omission = basic();
    omission["music"]["measures"] = json!([
        {"id":"a","time":"4/4","voices":{"voice":[{"id":"n1","note":"C4","type":"1"}]}},
        {"id":"b","voices":{"voice":[{"id":"n2","note":"C4","type":"1"}]}}
    ]);
    omission["appearance"] =
        json!({"notehead":[{"of":"n1","bracketed":"round"},{"of":"n2","bracketed":"round"}]});
    omission["music"]["routes"] = json!({"repeat":[{"measures":["b","b"]}]});
    omission["music"]["omissions"] =
        json!([{"from":"a","to":"b@end","voices":["voice"],"times":[1]}]);
    let (result, count) = dropped(&omission);
    assert_eq!(
        (count, &result["music"]["omissions"]),
        (0, &omission["music"]["omissions"])
    );
    assert_eq!(selected(&result), selected(&omission));
    omission["music"]["omissions"][0]
        .as_object_mut()
        .unwrap()
        .remove("times");
    assert_ne!(selected(&result), selected(&omission));

    // The jump leaves inside the rest and comes to its later half: the tail grace is reached
    // on the second visit only, which the derived list of the rest does not hold.
    let mut grace = with_notes(json!([
        {"note":"rest","type":"1","times":[1],"tail_graces":[{"note":"C4","type":"8"}]}
    ]));
    grace["music"]["routes"] = json!({
        "target":[{"id":"sign","at":"first@2","text":"${segno}"}],
        "jump":[{"at":"first@1","to":{"target":"sign"},"text":"D.S."}]
    });
    let (result, count) = dropped(&grace);
    assert_eq!(count, 0);
    assert_eq!(selected(&result), selected(&grace));
    grace["music"]["measures"][0]["voices"]["voice"][0]
        .as_object_mut()
        .unwrap()
        .remove("times");
    assert_ne!(selected(&result), selected(&grace));
}

#[test]
fn defaults_stated_without_a_rule_go() {
    let triplet = |a, b, c| {
        json!({"tuplet":"3:2","items":[
        {"id":a,"note":"C5","type":"8"},{"id":b,"note":"C5","type":"8"},{"id":c,"note":"C5","type":"8"}]})
    };
    let mut document = with_notes(json!([
        triplet("a", "b", "c"), triplet("d", "e", "f"), triplet("g", "h", "i"),
        {"id":"n","note":"C5","type":"4","marks":["trill"]}
    ]));
    document["music"]["spans"] = json!({
        "octave_line":[{"id":"eight","from":"first","to":"first@2","sign":"8va","staff":"staff"}],
        "line":[{"id":"wavy","from":"first","to":"first@2"},{"id":"plain","from":"first@2","to":"first@3"}]
    });
    document["appearance"] = json!({
        "tuplet":[{"of":"a","depth":1,"text":"3"},{"of":"d","depth":1,"number":"ratio","text":"3:2"},
            {"of":"g","depth":1,"number":"ratio","text":"3"}],
        "span":[{"of":"eight","text":"${ottavaAlta}"},{"of":"wavy","line_type":"wavy"},
            {"of":"plain","line_type":"solid"}]
    });
    let (result, count) = dropped(&document);
    assert_eq!(count, 4);
    assert_eq!(
        result["appearance"],
        json!({
            "tuplet":[{"of":"d","depth":1,"number":"ratio"},
                {"of":"g","depth":1,"number":"ratio","text":"3"}],
            "span":[{"of":"wavy","line_type":"wavy"}]
        })
    );
}

#[test]
fn a_value_taken_from_another_row_is_compared_with_that_row() {
    let mut document = with_notes(json!([{"id":"n","note":"C5","type":"1"}]));
    document["music"]["measures"][0]["directions"] = json!({"figured_bass":[
        {"id":"below","staff":"staff","figures":[{"number":"6"},{"number":"4"}]},
        {"id":"above","at":"2","staff":"staff","figures":[{"number":"6"},{"number":"4"}]}
    ]});
    document["appearance"] = json!({
        "time_form":[{"of":"first","form":"common"},{"of":"first","scope":"part","form":"fraction"}],
        "direction":[{"of":"below","placement":"below"},{"of":"above","placement":"above"}],
        "bass_figure":[
            {"of":"below","figure":1,"placement":"below"},{"of":"below","figure":2,"placement":"above"},
            {"of":"above","figure":1,"placement":"below"},{"of":"above","figure":2,"placement":"above"}
        ]
    });
    let (result, count) = dropped(&document);
    assert_eq!(count, 3);
    assert_eq!(
        result["appearance"],
        json!({
            "direction":[{"of":"above","placement":"above"}],
            "time_form":[{"of":"first","form":"common"},{"of":"first","scope":"part","form":"fraction"}],
            "bass_figure":[
                {"of":"below","figure":2,"placement":"above"},
                {"of":"above","figure":1,"placement":"below"}
            ]
        })
    );
}

#[test]
fn a_look_that_a_wider_level_or_the_text_gives_goes() {
    let mut document = with_notes(json!([
        {"id":"a","note":"C5","type":"2","graces":[{"id":"g","note":"B4","type":"8"}]},
        {"id":"b","note":"C5","type":"2"}
    ]));
    document["music"]["measures"][0]["directions"] =
        json!({"text":[{"id":"words","staff":"staff","text":"dolce"}]});
    document["appearance"] = json!({
        "event":[{"of":"a","color":"#FF0000","size":"cue"},{"of":"g","size":"cue"}],
        "stem":[{"of":"a","color":"#FF0000"},{"of":"b","color":"#FF0000","size":"full"}],
        "notehead":[{"of":"a","size":"cue"},{"of":"b","size":"cue","smufl":"noteheadHalf"}],
        "direction":[{"of":"words","alignment":"left","font":{"style":"normal","size":"small"}}]
    });
    let (result, count) = dropped(&document);
    assert_eq!(count, 7);
    // What the drawing program chooses, such as a colour without one around it, is not compared.
    assert_eq!(
        result["appearance"],
        json!({
            "stem":[{"of":"b","color":"#FF0000"}],
            "event":[{"of":"a","color":"#FF0000","size":"cue"}],
            "notehead":[{"of":"b","size":"cue"}],
            "direction":[{"of":"words","font":{"size":"small"}}]
        })
    );
}

#[test]
fn a_signature_or_barline_goes_that_repeats_the_one_of_a_wider_scope() {
    let mut document = two_measures_of_quarters();
    document["music"]["measures"][0]["context"] = json!({"key":[
        {"key":["F#"]},{"scope":"part","key":["F#"]},{"scope":"staff","key":[]}
    ]});
    document["music"]["measures"][0]["barlines"] = json!([
        {"style":"dashed"},{"scope":"part","style":"dashed"},{"scope":"staff","id":"named","style":"dashed"}
    ]);
    // The same signature in a later measure is printed again.
    document["music"]["measures"][1]["context"] = json!({"key":[{"key":["F#"]}]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 2);
    let measures = &result["music"]["measures"];
    assert_eq!(
        measures[0]["context"]["key"],
        json!([{"key":["F#"]},{"scope":"staff","key":[]}])
    );
    assert_eq!(
        measures[0]["barlines"],
        json!([{"style":"dashed"},{"id":"named","scope":"staff","style":"dashed"}])
    );
    assert_eq!(measures[1]["context"], json!({"key":[{"key":["F#"]}]}));

    // A row of appearance needs the row that it addresses.
    document["appearance"] = json!({"key":[{"of":"m1","scope":"part","color":"#FF0000"}]});
    assert_eq!(dropped(&document).1, 1);
}

#[test]
fn a_signature_after_the_end_of_its_measure_is_refused() {
    let mut document = two_measures_of_quarters();
    for (table, row) in [
        ("key", json!({"at":"9","key":["F#"]})),
        ("clef", json!({"at":"9","name":"bass","staff":"staff"})),
        (
            "transpose",
            json!({"at":"9","part":"part","transpose":"+M2"}),
        ),
        ("label", json!({"at":"9","part":"part","name":"x"})),
    ] {
        document["music"]["measures"][1]["context"] = json!({ table: [row] });
        let pointer = format!("/music/measures/1/context/{table}/0/at");
        invalid(&document, "INVALID_CONTEXT", &pointer);
    }
}

#[test]
fn an_optional_object_that_becomes_empty_goes() {
    let mut document = basic();
    document["appearance"] = json!({"part":[{"of":"part","beam_policy":"none",
        "harmony_style":{"major_seventh":"maj7"}}]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert_eq!(
        result["appearance"]["part"],
        json!([{"of":"part","beam_policy":"none"}])
    );
}

#[test]
fn a_file_with_other_rules_keeps_its_derived_values() {
    let mut document = with_notes(json!([{"id":"low","note":"E4","type":"2"}]));
    document["appearance"] = json!({"stem":[{"of":"low","direction":"up"}]});
    for rules in ["unspecified", "com.example.house/3", "standard/2"] {
        document["derivation_rules"] = json!(rules);
        let score = decode(&document).unwrap().score;
        let reason = drop_derived(&score).unwrap_err();
        assert_eq!(reason.declared, rules);
        assert!(reason.to_string().contains(rules));
    }
}

#[test]
fn dropping_derived_values_does_not_depend_on_the_order_of_rows() {
    let mut document = with_notes(json!([
        {"id":"a","note":"E4","type":"4"},{"id":"b","note":"B4","type":"4"},
        {"id":"c","note":"C6","type":"4"},{"id":"d","note":"D4","type":"4"}
    ]));
    let rows = json!([{"of":"a","direction":"up"},{"of":"b","direction":"up"},
        {"of":"c","direction":"down"},{"of":"d","direction":"down"}]);
    document["appearance"] = json!({ "stem": rows });
    let forward = dropped(&document);
    let mut rows = rows.as_array().unwrap().clone();
    rows.reverse();
    document["appearance"] = json!({ "stem": rows });
    assert_eq!(dropped(&document), forward);
}

#[test]
fn the_context_of_an_ossia_staff_belongs_to_its_name_in_any_order_of_staves() {
    let mut document = basic();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    document["music"]["parts"][0]["ossia"] = json!([{"kind":"decoration","staves":[
        {"id":"low","host":"lower"},{"id":"high","host":"staff"}
    ]}]);
    document["music"]["parts"][0]["voices"] = json!([
        {"id":"high-voice","staff":"high"},{"id":"low-voice","staff":"low"}
    ]);
    document["music"]["measures"][0]["context"] = json!({"clef":[
        {"name":"treble","staff":"staff"},{"name":"bass","staff":"lower"}
    ]});
    document["music"]["measures"][0]["voices"] = json!({
        "high-voice":[{"note":"C5","type":"1"}],"low-voice":[{"note":"C3","type":"1"}]
    });
    let score = decode(&document).unwrap().score;
    let contexts = named_predictions(&score, DerivationRule::OssiaStaffContext);
    for row in contexts.as_array().unwrap() {
        let clef = if row[0] == "high" { "Treble" } else { "Bass" };
        assert_eq!(row[1][1]["kind"], clef, "{row}");
    }
    assert_eq!(contexts.as_array().unwrap().len(), 4);
}

#[test]
fn a_side_does_not_tell_two_slurs_apart_that_both_have_anyway() {
    let mut document = with_notes(json!([
        {"id":"a","note":"E4","type":"2"},{"id":"b","note":"E4","type":"2"}
    ]));
    document["music"]["spans"] = json!({"slur":[
        {"id":"one","from":"a","to":"b"},{"id":"other","from":"a","to":"b"}
    ]});
    // Without a side a slur over these notes is below.
    document["appearance"] = json!({"span":[{"of":"one","placement":"below"}]});
    invalid(&document, "DUPLICATE_SPAN", "/music/spans/slur/1");
    document["appearance"] = json!({"span":[
        {"of":"one","placement":"below"},{"of":"other","placement":"above"}
    ]});
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert_eq!(
        result["appearance"]["span"],
        json!([{"of":"other","placement":"above"}])
    );
    // Nothing is known of the sides that other rules give.
    document["derivation_rules"] = json!("unspecified");
    document["appearance"] = json!({"span":[{"of":"one","placement":"below"}]});
    decode(&document).unwrap();
}

/// The value of a rule at a named record.
fn value_at(score: &Score, rule: DerivationRule, name: &str) -> Value {
    let rows = score.derive(rule).into_iter();
    let mut rows = rows.filter(|row| row.address.name.as_deref() == Some(name));
    rows.next().expect("a value").value
}

/// One bar for a drum set, with its instruments and the items of its voice.
fn drums(instruments: Value, items: Value) -> Value {
    let mut document = basic();
    document["music"]["parts"][0]["instruments"] = instruments;
    document["music"]["measures"][0]["context"] =
        json!({"clef":[{"name":"percussion","staff":"staff"}]});
    document["music"]["measures"][0]["voices"] = json!({"voice": items});
    document
}

fn drum_set() -> Value {
    json!([
        {"id":"kick","position":1},
        {"id":"snare","position":5},
        {"id":"hihat","name":"Closed Hi-Hat","position":9,"notehead":"x"}
    ])
}

#[test]
fn an_unpitched_note_names_an_instrument_of_its_part() {
    let one = |note: &str| drums(drum_set(), json!([{"note":note,"type":"1"}]));
    assert_eq!(code_of(&one("snare")), None);
    let at = "/music/measures/0/voices/voice/0/note";
    invalid(&one("snare_drum"), "INVALID_INSTRUMENT", at);
    invalid(&one("voice"), "INVALID_INSTRUMENT", at);
    let mut other = one("snare");
    other["music"]["parts"].as_array_mut().unwrap().push(json!({
        "id":"second","instruments":[{"id":"gong","position":0}],"staves":[{"id":"low"}],"voices":[]
    }));
    assert_eq!(code_of(&other), None);
    other["music"]["measures"][0]["voices"]["voice"][0]["note"] = json!("gong");
    invalid(&other, "INVALID_INSTRUMENT", at);
}

#[test]
fn the_name_of_an_instrument_does_not_read_as_another_note() {
    let named = |name: &str| drums(json!([{"id":name,"position":0}]), json!([]));
    for name in ["rest", "C4", "Bb-1", "F##04", "A99"] {
        invalid(
            &named(name),
            "INVALID_ID",
            "/music/parts/0/instruments/0/id",
        );
    }
    for name in ["c4", "H4", "C", "Cb", "C4a", "-1", "B-flat", "大鼓"] {
        assert_eq!(code_of(&named(name)), None, "{name}");
    }
    invalid(
        &drums(json!([{"id":"staff","position":0}]), json!([])),
        "DUPLICATE_ID",
        "/music/parts/0/staves/0/id",
    );
}

#[test]
fn positions_are_steps_from_the_lowest_line() {
    let at = |position: i32| drums(json!([{"id":"d","position":position}]), json!([]));
    assert_eq!(code_of(&at(-32)), None);
    assert_eq!(code_of(&at(32)), None);
    invalid(
        &at(33),
        "INVALID_INSTRUMENT",
        "/music/parts/0/instruments/0/position",
    );
    let mut document = drums(
        drum_set(),
        json!([{"id":"a","note":"snare","type":"2"},{"id":"r","note":"rest","type":"2"}]),
    );
    document["appearance"] = json!({"position":[{"of":"a","position":-3},{"of":"r","position":8}]});
    let score = decode(&document).unwrap().score;
    assert_eq!(
        value_at(&score, DerivationRule::UnpitchedStaffPosition, "a"),
        json!(5)
    );
    assert_eq!(
        value_at(&score, DerivationRule::StaffHeight, "a"),
        json!(-3)
    );
    let mut document = two_measures_of_quarters();
    document["appearance"] = json!({"position":[{"of":"a0","position":4}]});
    invalid(
        &document,
        "INVALID_APPEARANCE_REFERENCE",
        "/appearance/position/0/of",
    );
}

#[test]
fn the_middle_of_a_staff_follows_its_lines() {
    let stems = |lines: u32| {
        let instruments = json!([
            {"id":"low","position":-1},{"id":"line","position":0},{"id":"high","position":3}
        ]);
        let items = json!([
            {"id":"a","note":"low","type":"4"},{"id":"b","note":"line","type":"4"},
            {"id":"c","note":"high","type":"2"}
        ]);
        let mut document = drums(instruments, items);
        document["music"]["parts"][0]["staves"][0]["lines"] = json!(lines);
        let score = decode(&document).unwrap().score;
        ["a", "b", "c"].map(|name| value_at(&score, DerivationRule::StemDirection, name))
    };
    assert_eq!(stems(5), ["up", "up", "up"]);
    assert_eq!(stems(3), ["up", "up", "down"]);
    assert_eq!(stems(1), ["up", "down", "down"]);
}

#[test]
fn a_clef_for_pitches_needs_five_lines() {
    let mut document = basic();
    document["music"]["measures"][0]["context"] = json!({"clef":[{"name":"bass","staff":"staff"}]});
    document["music"]["parts"][0]["staves"][0]["lines"] = json!(5);
    assert_eq!(code_of(&document), None);
    document["music"]["parts"][0]["staves"][0]["lines"] = json!(1);
    invalid(
        &document,
        "INVALID_CONTEXT",
        "/music/measures/0/context/clef/0",
    );
    document["music"]["parts"][0]["staves"][0]["lines"] = json!(0);
    invalid(&document, "INVALID_SCORE", "/music/parts/0/staves/0/lines");
}

#[test]
fn unpitched_heads_stand_in_chords_graces_ties_and_tremolos() {
    let mut document = drums(
        drum_set(),
        json!([
            {"type":"4","graces":[{"id":"g","note":"snare","type":"16"}],"chord":[
                {"id":"h","note":"hihat"},{"id":"k","note":"kick","marks":["let_ring"]}]},
            {"id":"s","note":"snare","type":"4","fingering":"1"},
            {"id":"t","note":"snare","type":"4"},
            {"id":"u","note":"kick","type":"4"}
        ]),
    );
    document["music"]["spans"] = json!({
        "tie":[{"from":"s","to":"t"}],
        "slur":[{"from":"g","to":"k"}],
        "tremolo":[{"from":"t","to":"u","slashes":1}]
    });
    // The two notes of the tremolo share one quarter.
    document["music"]["measures"][0]["time"] = json!("3/4");
    document["appearance"] = json!({"stem":[{"of":"k","direction":"down"}]});
    let score = decode(&document).unwrap().score;
    let shapes = ["h", "k", "g"].map(|name| value_at(&score, DerivationRule::NoteheadShape, name));
    assert_eq!(shapes, ["x", "normal", "normal"]);
    document["music"]["spans"]["tie"][0]["to"] = json!("u");
    invalid(&document, "INVALID_PRINTED_TIE", "/music/spans/tie/0");
    // The lowest instrument stands for the chord, and one instrument is one head.
    document["music"]["spans"] = json!({});
    document["music"]["measures"][0]["time"] = json!("4/4");
    document["appearance"]["stem"][0]["of"] = json!("h");
    invalid(
        &document,
        "INVALID_APPEARANCE_REFERENCE",
        "/appearance/stem/0/of",
    );
    document["appearance"] = json!({});
    document["music"]["measures"][0]["voices"]["voice"][0]["chord"][1]["note"] = json!("hihat");
    invalid(
        &document,
        "INVALID_CHORD",
        "/music/measures/0/voices/voice/0/chord/1",
    );
}

#[test]
fn unpitched_heads_of_two_voices_share_a_head_at_one_position() {
    let mut document = drums(drum_set(), json!([{"id":"a","note":"snare","type":"4"}]));
    document["music"]["parts"][0]["voices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"feet","staff":"staff"}));
    document["music"]["measures"][0]["voices"]["feet"] =
        json!([{"id":"b","note":"kick","type":"4"}]);
    let shared = |document: &Value| {
        let score = decode(document).unwrap().score;
        value_at(&score, DerivationRule::SharedNotehead, "a")
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(shared(&document), 0);
    document["appearance"] = json!({"position":[{"of":"b","position":5}]});
    assert_eq!(shared(&document), 2);
}

/// A voice part `p` and a piano `q` with the staves `rh` and `lh`; the measures are `m0`, `m1` ...
fn singer_and_piano(measures: Value) -> Value {
    let mut document = basic();
    document["music"]["parts"] = json!([
        {"id":"p","staves":[{"id":"s"}],"voices":[{"id":"v","staff":"s"}]},
        {"id":"q","staves":[{"id":"rh"},{"id":"lh"}],
            "voices":[{"id":"r","staff":"rh"},{"id":"l","staff":"lh"}]}]);
    document["music"]["measures"] = measures;
    for (i, bar) in document["music"]["measures"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        bar["id"] = json!(format!("m{i}"));
    }
    document
}

#[test]
fn a_time_signature_that_holds_already_is_dropped_only_in_the_same_measure() {
    let document = singer_and_piano(json!([
        {"time":"4/4","context":{"time":[{"scope":"p","time":"4/4"},{"scope":"q","time":"12/8"},
            {"scope":"rh","time":"12/8"},{"scope":"lh","time":"4/4"}]}},
        {"context":{"time":[{"scope":"q","time":"12/8"}]}},
        {"context":{"time":[{"scope":"q","time":"4/4"},{"scope":"lh","time":"4/4"}]}},
        {"time":"4/4"}]));
    let (result, count) = dropped(&document);
    assert_eq!(count, 3);
    let rows = |i: usize| result["music"]["measures"][i]["context"]["time"].clone();
    // `lh` differs from its part here; a repeated or a returning signature is printed.
    assert_eq!(
        rows(0),
        json!([{"scope":"q","time":"12/8"},{"scope":"lh","time":"4/4"}])
    );
    assert_eq!(rows(1), json!([{"scope":"q","time":"12/8"}]));
    assert_eq!(rows(2), json!([{"scope":"q","time":"4/4"}]));
    assert_eq!(result["music"]["measures"][3]["time"], "4/4");
}

#[test]
fn a_row_of_time_form_is_about_the_time_signature_of_its_scope() {
    let document = |time: &str, own: &str| {
        json!({"format_version":FORMAT_VERSION,"derivation_rules":"standard/1","music":{
            "parts":[{"id":"p","staves":[{}],"voices":[]}],
            "measures":[{"id":"m","time":time,"context":{"time":[{"scope":"p","time":own}]}}]},
            "appearance":{"time_form":[{"of":"m","form":"common"}]}})
    };
    decode(&document("4/4", "3/4+1/8")).unwrap();
    invalid(
        &document("3/4+1/8", "4/4"),
        "INVALID_TIME_FORM",
        "/appearance/time_form/0/form",
    );
}

fn eight_sixteenths_in_written_half_measure_groups() -> Value {
    let mut notes: Vec<_> = (0..8)
        .map(|i| json!({"id":format!("n{i}"),"note":"C5","type":"16"}))
        .collect();
    notes.push(json!({"note":"rest","type":"2"}));
    let mut document = with_notes(json!(notes));
    document["appearance"] = json!({"time_form":[{"of":"first","grouping":"4+4/8"}]});
    document
}

#[test]
fn groups_of_equal_length_keep_their_beam_grid_after_dropping_depth() {
    let mut document = eight_sixteenths_in_written_half_measure_groups();
    document["appearance"]["beam"] = json!([{"of":"n4","depth":2}]);
    let (result, count) = dropped(&document);
    assert_eq!(count, 1);
    assert_eq!(
        result["appearance"]["time_form"],
        document["appearance"]["time_form"]
    );
    assert!(result["appearance"].get("beam").is_none());
    let score = decode(&result).unwrap().score;
    assert_eq!(value_at(&score, DerivationRule::BeamGrouping, "n4"), 2);
}

#[test]
fn the_grouping_keeps_the_target_of_a_cross_staff_beam() {
    let mut document = eight_sixteenths_in_written_half_measure_groups();
    document["music"]["parts"][0]["staves"] = json!([{"id":"staff"},{"id":"lower"}]);
    let bar = &mut document["music"]["measures"][0];
    bar["context"]["clef"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"bass","staff":"lower"}));
    bar["voices"]["voice"][4]["staff"] = json!("lower");
    document["appearance"]["cross_staff_beam"] = json!([{"of":"n0","placement":"below"}]);
    let (result, _) = dropped(&document);
    assert_eq!(
        result["appearance"]["time_form"],
        document["appearance"]["time_form"]
    );
    assert_eq!(
        result["appearance"]["cross_staff_beam"],
        document["appearance"]["cross_staff_beam"]
    );
}

#[test]
fn grouping_comparison_uses_the_wider_scope_and_the_beam_table_row() {
    for (grouping, kept) in [("2+2/4", 2), ("8+8/16", 1)] {
        let mut document = eight_sixteenths_in_written_half_measure_groups();
        document["appearance"]["time_form"][0]["scope"] = json!("part");
        document["appearance"]["time_form"]
            .as_array_mut()
            .unwrap()
            .push(json!({"of":"first","scope":"staff","grouping":grouping}));
        let (after, _) = dropped(&document);
        assert_eq!(
            after["appearance"]["time_form"].as_array().unwrap().len(),
            kept
        );
        assert_eq!(dropped(&after).1, 0);
    }
}

#[test]
fn a_time_signature_with_a_look_of_its_own_stays_beside_that_of_the_score() {
    let mut document = singer_and_piano(json!([{"time":"4/4",
        "context":{"time":[{"scope":"q","time":"4/4"}]}}]));
    // Without its row, the piano would have the look of the score.
    for (rows, left) in [
        (json!([{"of":"m0","form":"common"}]), 0),
        (json!([{"of":"m0","form":"fraction"}]), 2),
        (json!([{"of":"m0","grouping":"3+3+2/8"}]), 0),
        (
            json!([{"of":"m0","grouping":"2+2/4"},{"of":"m0","scope":"q","grouping":"3+3+2/8"}]),
            2,
        ),
        (json!([{"of":"m0","scope":"q","form":"common"}]), 1),
    ] {
        document["appearance"] = json!({ "time_form": rows });
        let (result, count) = dropped(&document);
        assert_eq!(count, left, "{rows}");
        assert_eq!(dropped(&result).1, 0);
    }
}

#[test]
fn a_key_or_barline_stays_where_that_of_its_part_would_hold_without_it() {
    let bars = json!([
        {"time":"4/4","context":{"key":[{"key":["F#"]},{"scope":"q","key":["Bb"]},
            {"scope":"rh","key":["F#"]},{"scope":"lh","key":["Bb"]}]},
         "barlines":[{"style":"light_light"},{"scope":"q","style":"dashed"},
            {"scope":"rh","style":"light_light"},{"scope":"lh","style":"dashed"}]},
        {}]);
    let (result, count) = dropped(&singer_and_piano(bars));
    assert_eq!(count, 2);
    let bar = &result["music"]["measures"][0];
    let scopes = |rows: &Value| {
        let rows = rows.as_array().unwrap().iter();
        rows.map(|row| row["scope"].as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let kept = [None, Some("q".into()), Some("rh".into())];
    assert_eq!(scopes(&bar["context"]["key"]), kept);
    assert_eq!(scopes(&bar["barlines"]), kept);
}

#[test]
fn an_ossia_has_the_time_signature_of_its_host() {
    let mut document = singer_and_piano(json!([{"time":"4/4",
        "context":{"time":[{"scope":"rh","time":"12/8"}]},
        "voices":{"r":[{"note":"C5","type":"1","dots":1}],
            "x":[{"note":"D5","type":"2","dots":1},{"id":"b","note":"E5","type":"2","dots":1}]}}]));
    let piano = &mut document["music"]["parts"][1];
    piano["voices"] =
        json!([{"id":"r","staff":"rh"},{"id":"l","staff":"lh"},{"id":"x","staff":"o"}]);
    piano["ossia"] = json!([{"id":"os","kind":"decoration","staves":[{"id":"o","host":"rh"}]}]);
    let score = decode(&document).unwrap().score;
    let onsets = score.derive(DerivationRule::Position);
    let second = onsets
        .iter()
        .find(|row| row.address.name.as_deref() == Some("b"));
    assert_eq!(second.unwrap().value, json!("2/1"));
    // The meter of the hand is not printed on a staff of the ossia by a row of its own.
    document["music"]["measures"][0]["context"]["time"][0]["scope"] = json!("o");
    assert!(decode(&document).is_err());
}

#[test]
fn a_time_signature_breaks_the_multi_measure_rest_of_its_own_part() {
    let rest = json!([{"note":"rest","type":"measure"}]);
    let mut bars = vec![json!({"voices":{"v":rest,"r":rest,"l":rest}}); 4];
    bars[0]["time"] = json!("4/4");
    bars[2]["context"] = json!({"time":[{"scope":"q","time":"12/8"}]});
    let mut document = singer_and_piano(json!(bars));
    document["appearance"] = json!({"global":{"multi_rest":"condense"}});
    let score = decode(&document).unwrap().score;
    let runs = |part: usize| score.multi_rest_groups(&[part], &Default::default());
    assert_eq!(runs(0), [(0, 4)].into());
    assert_eq!(runs(1), [(0, 2), (2, 2)].into());
}

/// One 4/4 bar for a guitar: the staff `gtr` with its tablature `tab`, or the tablature `tab` alone.
fn guitar(tablature: Value, staves: &[&str], items: Value) -> Value {
    let mut document = basic();
    let rows = staves.iter().map(|&name| match name {
        "tab" => json!({"id":"tab","tablature":tablature}),
        name => json!({"id":name}),
    });
    document["music"]["parts"][0]["staves"] = rows.collect();
    document["music"]["parts"][0]["voices"] = json!([{"id":"voice","staff":staves[0]}]);
    document["music"]["measures"][0]["voices"] = json!({"voice": items});
    document
}

const GUITAR: [&str; 6] = ["E4", "B3", "G3", "D3", "A2", "E2"];

#[test]
fn a_tablature_gives_frets_and_heights_from_pitch_and_string() {
    let items = json!([
        {"chord":[{"id":"a","note":"E2","string":6},{"id":"b","note":"C#5","string":1}],"type":"8"},
        {"id":"c","note":"A2","string":6,"type":"8"},
        {"id":"r","note":"rest","type":"4"},
        {"id":"d","note":"F3","string":4,"type":"2"}
    ]);
    let mut document = guitar(json!({ "strings": GUITAR }), &["tab"], items);
    document["music"]["measures"][0]["context"] =
        json!({"key":[{"key":["F#"]}],"transpose":[{"part":"part","transpose":"-P8"}]});
    let score = decode(&document).unwrap().score;
    let all = |rule| ["a", "b", "c", "d"].map(|name| value_at(&score, rule, name));
    assert_eq!(all(DerivationRule::Fret), [0, 9, 5, 3]);
    assert_eq!(all(DerivationRule::StaffHeight), [0, 10, 0, 4]);
    let stem = |name| value_at(&score, DerivationRule::StemDirection, name);
    assert_eq!(["a", "c", "d"].map(stem), ["up"; 3]);
    // Ten steps from string 6 to string 1 do not divide the beam.
    assert_eq!(value_at(&score, DerivationRule::BeamGrouping, "c"), 1);
    for rule in [
        DerivationRule::WrittenPitch,
        DerivationRule::DisplayPitch,
        DerivationRule::StringPrint,
    ] {
        assert!(score.derive(rule).is_empty(), "{rule:?}");
    }
    let accidentals = score.derive(DerivationRule::AccidentalDisplay);
    assert!(
        accidentals.iter().all(|row| row.value.is_null()),
        "{accidentals:?}"
    );

    document["music"]["parts"][0]["staves"][0]["tablature"]["capo"] = json!(2);
    invalid(
        &document,
        "INVALID_STRING_NUMBER",
        "/music/measures/0/voices/voice/0/chord/0/string",
    );
    document["music"]["measures"][0]["voices"]["voice"] =
        json!([{"id":"d","note":"F3","string":4,"type":"1"}]);
    let score = decode(&document).unwrap().score;
    assert_eq!(value_at(&score, DerivationRule::Fret, "d"), 1);
}

#[test]
fn a_tablature_that_shows_a_staff_has_its_frets_and_hides_its_string_numbers() {
    let items = json!([{"chord":[
        {"id":"a","note":"G3","string":4,"fingering":"3"},
        {"id":"b","note":"G3","string":3,"marks":["harmonic"]}],"type":"1"}]);
    let shows = json!({"strings":GUITAR,"shows":"gtr"});
    let mut document = guitar(shows, &["gtr", "tab"], items);
    document["music"]["measures"][0]["context"] = json!({"clef":[{"name":"treble","staff":"gtr"}]});
    let stack = |document: &Value| {
        let score = decode(document).unwrap().score;
        let stack = score.derive(DerivationRule::StackingOrder);
        stack
            .iter()
            .map(|row| {
                let kind = serde_json::to_value(row.address.subpart.as_ref().unwrap()).unwrap();
                (
                    row.address.name.clone().unwrap(),
                    kind["kind"].as_str().unwrap().to_owned(),
                )
            })
            .collect::<Vec<_>>()
    };
    let score = decode(&document).unwrap().score;
    assert_eq!(value_at(&score, DerivationRule::Fret, "a"), 5);
    assert_eq!(value_at(&score, DerivationRule::Fret, "b"), 0);
    assert_eq!(value_at(&score, DerivationRule::StaffHeight, "a"), -5);
    assert_eq!(value_at(&score, DerivationRule::StringPrint, "a"), false);
    // No time signature is printed on the tablature, so no beat groups belong to it.
    assert_eq!(score.derive(DerivationRule::BeatGrouping).len(), 1);
    let names = |rows: &[(&str, &str)]| {
        let rows = rows
            .iter()
            .map(|(name, kind)| ((*name).to_owned(), (*kind).to_owned()));
        rows.collect::<Vec<_>>()
    };
    assert_eq!(
        stack(&document),
        names(&[("a", "fingering"), ("b", "mark")])
    );
    document["appearance"] = json!({"string":[{"of":"a","print":true}]});
    let printed = [("a", "fingering"), ("b", "mark"), ("a", "string")];
    assert_eq!(stack(&document), names(&printed));

    // Without the tablature the numbers are printed, and a written default is dropped.
    document["music"]["parts"][0]["staves"]
        .as_array_mut()
        .unwrap()
        .pop();
    let printed = [
        ("a", "fingering"),
        ("b", "mark"),
        ("a", "string"),
        ("b", "string"),
    ];
    assert_eq!(stack(&document), names(&printed));
    let (result, count) = dropped(&document);
    assert_eq!((count, &result["appearance"]), (1, &Value::Null));
}

#[test]
fn two_heads_of_a_chord_have_one_pitch_only_on_two_strings() {
    let chord = |a: Value, b: Value| {
        let mut heads = [json!({"note":"E4"}), json!({"note":"E4"})];
        for (head, string) in heads.iter_mut().zip([a, b]) {
            if !string.is_null() {
                head["string"] = string;
            }
        }
        guitar(json!({}), &["s"], json!([{"chord":heads,"type":"1"}]))
    };
    let at = "/music/measures/0/voices/voice/0/chord/1";
    assert_eq!(code_of(&chord(json!(1), json!(2))), None);
    invalid(&chord(json!(1), Value::Null), "INVALID_CHORD", at);
    invalid(&chord(Value::Null, Value::Null), "INVALID_CHORD", at);
    invalid(&chord(json!(2), json!(2)), "INVALID_STRING_NUMBER", at);
    let mut other = chord(json!(2), json!(2));
    other["music"]["measures"][0]["voices"]["voice"][0]["chord"][0]["note"] = json!("C4");
    invalid(&other, "INVALID_STRING_NUMBER", at);
}

#[test]
fn a_tablature_refuses_what_cannot_stand_on_it() {
    let note = json!([{"id":"n","note":"E4","string":1,"type":"1"}]);
    let alone = || guitar(json!({ "strings": GUITAR }), &["tab"], note.clone());
    let both = || {
        let shows = json!({"strings":GUITAR,"shows":"gtr"});
        guitar(shows, &["gtr", "tab"], note.clone())
    };
    let bar = "/music/measures/0";
    let head = format!("{bar}/voices/voice/0");
    let set = |document: Value, pointer: &str, value: Value| {
        let mut document = document;
        match document.pointer_mut(pointer) {
            Some(place) => *place = value,
            None => {
                let (parent, field) = pointer.rsplit_once('/').unwrap();
                document.pointer_mut(parent).unwrap()[field] = value;
            }
        }
        document
    };
    assert_eq!(code_of(&alone()), None);
    assert_eq!(code_of(&both()), None);
    let staff = "/music/parts/0/staves/0";
    let tablature = "INVALID_TABLATURE";
    let context = |kind: &str, row: Value| {
        let mut document = alone();
        document["music"]["measures"][0]["context"] = json!({ kind: [row] });
        document
    };
    for (document, code, at) in [
        (
            set(alone(), &format!("{staff}/lines"), json!(4)),
            tablature,
            format!("{staff}/lines"),
        ),
        (
            set(alone(), &format!("{staff}/tablature/strings"), json!([])),
            tablature,
            format!("{staff}/tablature/strings"),
        ),
        (
            set(
                alone(),
                &format!("{staff}/tablature/strings"),
                json!(["E4", "x"]),
            ),
            "INVALID_PITCH_SPELLING",
            format!("{staff}/tablature/strings/1"),
        ),
        (
            set(alone(), &format!("{staff}/tablature/capo"), json!(25)),
            tablature,
            format!("{staff}/tablature/capo"),
        ),
        (
            set(alone(), &format!("{head}/string"), json!(7)),
            "INVALID_STRING_NUMBER",
            format!("{head}/string"),
        ),
        (
            set(alone(), &format!("{head}/note"), json!("D#4")),
            "INVALID_STRING_NUMBER",
            format!("{head}/string"),
        ),
        (
            set(alone(), &format!("{head}/note"), json!("rest")),
            "INVALID_STRING_NUMBER",
            format!("{head}/string"),
        ),
        (
            set(alone(), &head, json!({"note":"E4","type":"1"})),
            "INVALID_STRING_NUMBER",
            head.clone(),
        ),
        (
            set(both(), &head, json!({"note":"E4","type":"1"})),
            "INVALID_STRING_NUMBER",
            head.clone(),
        ),
        (
            set(both(), &format!("{head}/staff"), json!("tab")),
            tablature,
            format!("{head}/staff"),
        ),
        (
            set(both(), "/music/parts/0/voices/0/staff", json!("tab")),
            tablature,
            "/music/parts/0/voices/0/staff".into(),
        ),
        (
            set(
                both(),
                &format!("{staff}/tablature"),
                json!({"strings":["E4"]}),
            ),
            tablature,
            "/music/parts/0/staves/1/tablature/shows".into(),
        ),
        (
            context("clef", json!({"name":"treble","staff":"tab"})),
            tablature,
            format!("{bar}/context/clef/0/staff"),
        ),
        (
            context("key", json!({"key":[],"scope":"tab"})),
            tablature,
            format!("{bar}/context/key/0/scope"),
        ),
        (
            set(
                both(),
                &format!("{bar}/context"),
                json!({"time":[{"scope":"tab","time":"4/4"}]}),
            ),
            tablature,
            format!("{bar}/context/time/0/scope"),
        ),
        (
            set(
                set(both(), &format!("{bar}/id"), json!("m")),
                "/appearance",
                json!({"time_form":[{"of":"m","scope":"tab","form":"none"}]}),
            ),
            tablature,
            "/appearance/time_form/0/scope".into(),
        ),
    ] {
        invalid(&document, code, &at);
    }
    assert_eq!(code_of(&context("key", json!({"key":["F#"]}))), None);
    assert_eq!(
        code_of(&context("time", json!({"scope":"tab","time":"4/4"}))),
        None
    );

    for (rows, at) in [
        (
            json!({"accidental":[{"of":"n","courtesy":true}]}),
            "accidental/0/of",
        ),
        (json!({"string":[{"of":"n","print":true}]}), "string/0/of"),
        (
            json!({"notehead":[{"of":"n","filled":true}]}),
            "notehead/0/filled",
        ),
        (
            json!({"notehead":[{"of":"n","shape":"diamond"}]}),
            "notehead/0/shape",
        ),
    ] {
        let code = if at.ends_with("of") {
            "INVALID_APPEARANCE_REFERENCE"
        } else {
            "INVALID_APPEARANCE_PROPERTIES"
        };
        let document = set(alone(), "/appearance", rows);
        invalid(&document, code, &format!("/appearance/{at}"));
    }
    let cross = json!({"notehead":[{"of":"n","shape":"x","bracketed":"round","color":"#FF0000"}]});
    assert_eq!(code_of(&set(alone(), "/appearance", cross)), None);
}

#[test]
fn equal_frets_of_two_voices_are_one_figure() {
    let mut document = guitar(
        json!({ "strings": GUITAR }),
        &["tab"],
        json!([{"id":"a","note":"E4","string":2,"type":"1"}]),
    );
    let voices = document["music"]["parts"][0]["voices"]
        .as_array_mut()
        .unwrap();
    voices.push(json!({"id":"low","staff":"tab"}));
    let mut shared = |note: &str, string: u32| {
        document["music"]["measures"][0]["voices"]["low"] =
            json!([{"id":"b","note":note,"string":string,"type":"4"}]);
        let score = decode(&document).unwrap().score;
        let shared = value_at(&score, DerivationRule::SharedNotehead, "a");
        shared.as_array().unwrap().len()
    };
    assert_eq!(shared("E4", 2), 2);
    assert_eq!(shared("Fb4", 2), 2);
    assert_eq!(shared("D4", 2), 0);
    assert_eq!(shared("E4", 3), 0);
}
