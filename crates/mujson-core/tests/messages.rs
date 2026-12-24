//! What the messages say, and which errors a refusal reports together.
use mujson_core::{locate, read, Refusal, MAX_ERRORS};
use serde_json::{json, Value};

/// A valid score with every kind of table that a name can stand in.
const SCORE: &str = r##"{
  "format_version": 0,
  "derivation_rules": "standard/1",
  "metadata": {"title": "Song"},
  "music": {
    "parts": [
      {"id": "p", "staves": [{"id": "s"}], "voices": [{"id": "v", "staff": "s"}, {"id": "w", "staff": "s"}]},
      {"id": "drums", "staves": [{"id": "t"}], "voices": [{"id": "u", "staff": "t"}]}
    ],
    "measures": [
      {
        "id": "m1",
        "time": "4/4",
        "context": {"clef": [{"name": "treble", "staff": "s"}, {"name": "percussion", "staff": "t"}], "key": [{"key": ["F#"], "scope": "p"}]},
        "voices": {
          "v": [
            {"id": "a", "note": "C5", "type": "4", "marks": ["staccato"]},
            {"id": "b", "note": "D5", "type": "4", "fingering": "2"},
            {"id": "c", "note": "E5", "type": "2"}
          ],
          "w": [
            {"chord": [{"id": "e", "note": "C4"}, {"note": "E4"}], "type": "2"},
            {"id": "f", "note": "rest", "type": "2"}
          ],
          "u": [{"id": "x", "note": "snare_drum", "type": "1"}]
        },
        "directions": {
          "dynamic": [{"id": "loud", "at": "0", "scope": "p", "value": "f"}],
          "tempo": [{"id": "speed", "at": "0", "bpm": 90, "beat": "4"}]
        }
      },
      {
        "id": "m2",
        "voices": {
          "v": [
            {"id": "g", "note": "E5", "type": "2"},
            {"tuplet": "3:2", "items": [{"note": "C5", "type": "4"}, {"id": "h", "note": "D5", "type": "4"}, {"note": "E5", "type": "4"}]}
          ]
        }
      },
      {"id": "m3", "voices": {"v": [{"id": "i", "note": "C5", "type": "1", "graces": [{"id": "j", "note": "D5", "type": "8"}]}]}},
      {"id": "m4", "voices": {"v": [{"id": "k", "note": "C5", "type": "1"}]}}
    ],
    "spans": {
      "slur": [{"id": "arc", "from": "a", "to": "b"}],
      "tie": [{"from": "c", "to": "g"}],
      "pedal": [{"id": "ped", "from": "m1", "to": "m2", "kind": "damper", "part": "p"}]
    },
    "routes": {"repeat": [{"id": "again", "measures": ["m3", "m4"], "endings": [{"measures": ["m4", "m4"], "times": [1, 2]}]}]}
  },
  "lyrics": {"p": [{"words": [[{"text": "La", "note_id": "a"}], [{"text": "la", "note_id": "b"}]]}]},
  "appearance": {"notehead": [{"of": "a", "color": "#FF0000"}], "span": [{"of": "arc", "placement": "above"}]}
}"##;

fn score() -> Value {
    serde_json::from_str(SCORE).unwrap()
}

fn refusal(document: &Value) -> Refusal {
    read(&serde_json::to_vec(document).unwrap())
        .map(drop)
        .expect_err("an invalid score")
}

/// The score with other values at some places; null takes the field or entry away.
fn changed(changes: Value) -> Value {
    let mut document = score();
    for (pointer, value) in changes.as_object().unwrap() {
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        let place = document.pointer_mut(parent).expect(pointer);
        match (place, value) {
            (Value::Object(fields), Value::Null) => drop(fields.shift_remove(key).expect(pointer)),
            (Value::Object(fields), value) => drop(fields.insert(key.into(), value.clone())),
            (Value::Array(rows), Value::Null) => drop(rows.remove(key.parse().unwrap())),
            (Value::Array(rows), value) => match key.parse::<usize>() {
                Ok(i) => rows[i] = value.clone(),
                Err(_) => rows.push(value.clone()),
            },
            _ => panic!("{pointer}"),
        }
    }
    document
}

/// One change of the score for each kind of message, and what the first error says.
#[test]
fn a_message_says_what_is_written_and_what_is_expected() {
    let cases = [
        (json!({"/music/measures/0/voices/v/0/velocity": 5}), r#"This record has no field "velocity". Its fields are "id", "staff", "note", "type", "dots", "times", "of", "cue", "marks", "fingering", "graces" and "tail_graces"."#),
        (json!({"/music/measures/0/voices/v/0/type": null}), r#""type" is missing. Allowed: "maxima", "long", "breve", "1", "2", "4", "8", "16", "32", "64", "128", "256", "512", "1024" and "measure"."#),
        (json!({"/music/measures/0/voices/v/0/type": 4}), r#""type" is the number 4. It must be a string."#),
        (json!({"/music/measures/0/voices/v/0/type": "5"}), r#""5" is not a value for "type". Allowed: "maxima", "long", "breve", "1", "2", "4", "8", "16", "32", "64", "128", "256", "512", "1024" and "measure"."#),
        (json!({"/music/measures/0/voices/v/0/dots": 9}), r#""dots" is the number 9. It must be a whole number from 0 to 8."#),
        (json!({"/music/measures/0/voices/v/0/dots": "4"}), r#""dots" is the string "4". It must be a whole number from 0 to 8."#),
        (json!({"/music/measures/0/voices/v/0/dots": [1]}), r#""dots" is a list. It must be a whole number from 0 to 8."#),
        (json!({"/music/measures/0/voices/123": 1}), r#""123" is the number 1. It must be a list."#),
        (json!({"/music/measures/0/voices/18446744073709551615": 1}), r#""18446744073709551615" is the number 1. It must be a list."#),
        (json!({"/lyrics/0": 1}), r#""0" is the number 1. It must be a list."#),
        (json!({"/music/measures/0/voices/7": []}), r#"No record has the name "7". The key must name a voice."#),
        (json!({"/music/measures/0/voices/v/0/staff": "staff"}), r#"No record has the name "staff". "staff" must name a staff or an ossia staff."#),
        (json!({"/music/measures/0/voices/v/0/marks": ["strin"]}), r#""strin" is not a value for entry 1 of "marks". Allowed: "staccato", "staccatissimo", "tenuto", "detached_legato", "spiccato", "accent" and 32 others. Did you mean {"string":{"number":1}}?"#),
        (json!({"/music/measures/0/voices/v/0/marks": ["string"]}), r#"The mark "string" needs a number. For example, write {"string":{"number":1}}."#),
        (
            json!({"/music/measures/3/voices/v/0": {"chord": [{"note": "C4", "marks": ["bad"]}], "type": "1", "marks": ["staccato"]}}),
            r#""bad" is not a value for entry 1 of "marks". Allowed: "staccato", "staccatissimo", "tenuto", "detached_legato", "spiccato", "accent" and 32 others."#,
        ),
        (
            json!({"/music/measures/0/voices/v/0/marks": ["stacato"]}),
            r#""stacato" is not a value for entry 1 of "marks". Allowed: "staccato", "staccatissimo", "tenuto", "detached_legato", "spiccato", "accent" and 32 others. Did you mean "staccato"?"#,
        ),
        (json!({"/music/measures/0/voices/w/0/chord": []}), r#""chord" has 0 entries. It must have at least 2."#),
        (
            json!({"/music/measures/0/voices/v/0/marks": ["accent", "accent"]}),
            r#"The mark "accent" is in this list twice."#,
        ),
        (json!({"/music/measures/0/voices/v/0/note": "H4"}), r#""H4" is not a pitch. Write a step, its accidental and its octave, such as "C4" or "F#3"; or "rest" or "snare_drum"."#),
        (json!({"/music/measures/0/voices/v/0/fingering": "9"}), r#""9" is not a fingering. Write fingers from 0 to 5, a hyphen for a change of finger and one space between fingers, such as "1" or "2-3 5"."#),
        (
            json!({"/music/measures/0/voices/v/0/note": "rest", "/music/measures/0/voices/v/0/fingering": "1"}),
            r#"A rest cannot have the mark "staccato". Allowed: "breath_mark", "caesura" and "fermata"."#,
        ),
        (json!({"/music/measures/0/voices/v/0/staff": "t"}), r#""t" is a staff of another part. "staff" must name a staff or an ossia staff of the same part."#),
        (json!({"/music/measures/0/voices/v/0/id": "b"}), r#"The name "b" is already used by a pitched note. Give this pitched note another name, or leave its "id" out."#),
        (json!({"/music/parts/0/voices/1/id": "v"}), r#"The name "v" is already used by a voice. Give this voice another name, or leave its "id" out."#),
        (json!({"/music/measures/0/voices/v/0/id": ""}), "This name is empty. Write at least one character, or leave the field out."),
        (json!({"/music/measures/0/voices/v/0/id": "m 1"}), r#"The name "m 1" contains a blank. Write a name without blanks."#),
        (json!({"/music/measures/0/voices/v/2/type": "1"}), r#"Voice "v" is 6 quarter notes long in measure "m1", which has 4. This item ends beyond the measure."#),
        (json!({"/music/measures/0/time": "4/3"}), r#"The lower number of the time signature "4/3" is not a power of two. It must be 1, 2, 4, 8 and so on, up to 1024."#),
        (json!({"/music/measures/0/time": "four"}), r#""four" is not a time signature. Write beats and beat unit, such as "4/4" or "3+2/8", or "senza_misura"."#),
        (json!({"/music/measures/1/voices/v/1/tuplet": "3/2"}), r#""3/2" is not the ratio of a tuplet. Write two numbers from 1 to 64, such as "3:2" for three in the time of two."#),
        (json!({"/music/measures/1/voices/v/1/items/1": null}), "The items of this 3:2 tuplet are 2 quarter notes long as written. They must make 3 equal note values, such as 3/2 for eighth notes."),
        (
            json!({"/music/measures/0/voices/u/0/note": "rest", "/music/measures/0/voices/u/0/type": "5th"}),
            r#""5th" is not a value for "type". Allowed: "maxima", "long", "breve", "1", "2", "4", "8", "16", "32", "64", "128", "256", "512", "1024" and "measure"."#,
        ),
        (json!({"/music/measures/0/context/clef/1/name": "bass"}), r#"This staff has an unpitched note under a clef for pitches. It needs the clef "percussion" there."#),
        (json!({"/music/spans/slur/0/to": "zz"}), r#"No record has the name "zz". "to" must name a pitched note or a grace note."#),
        (json!({"/music/spans/slur/0/to": "score"}), r#""score" cannot be the name of a record: it means the whole score. Write the name of a record, with an offset after "@" where one is meant."#),
        (json!({"/music/spans/slur/0/to": "spee"}), r#"No record has the name "spee". "to" must name a pitched note or a grace note."#),
        (json!({"/music/spans/slur/0/to": "loud"}), r#""loud" is a dynamic. "to" must name a pitched note or a grace note."#),
        (json!({"/music/spans/slur/0/to": "x"}), r#""x" is an unpitched note. "to" must name a pitched note or a grace note."#),
        (json!({"/music/spans/slur/0/to": "a"}), "This slur begins and ends at one note. It must join two different ones."),
        (
            json!({"/music/spans/slur/0/from": "b", "/music/spans/slur/0/to": "a"}),
            r#"This slur goes from "b" to "a", and its end does not come after its start."#,
        ),
        (json!({"/music/spans/tie/0/to": "h"}), r#""c" and "h" have different pitches, E5 and D5. A tie joins two notes of the same pitch."#),
        (
            json!({"/music/measures/1/voices/v/1/items/2/id": "last", "/music/spans/tie/0/to": "last"}),
            r#""c" does not go on into "last". A tie joins a note to the next one of its pitch."#,
        ),
        (json!({"/music/spans/pedal/0/to": "m2@9/2"}), r#"The offset 9/2 is after the end of measure "m2", which is 4 quarter notes long. Write an offset up to 4, or "end"."#),
        (json!({"/music/spans/pedal/0/to": "m2@x"}), r#""x" is not a time. Write quarter notes as a whole number or a fraction, such as "2" or "3/2"."#),
        (json!({"/music/spans/pedal/0/kind": "una_corda"}), r#""una_corda" is not a value for "kind". Allowed: "damper", "soft" and "sostenuto"."#),
        (
            json!({"/music/spans/pedal/-": {"from": "m2", "to": "m3", "kind": "damper", "part": "p"}, "/music/spans/pedal/0/to": "m3"}),
            "This pedal begins before another one at the same place has ended.",
        ),
        (
            json!({"/music/spans/octave_line": [{"from": "m1", "to": "m2", "staff": "s", "sign": "8ve"}]}),
            r#""8ve" is not a value for "sign". Allowed: "8va", "8vb", "15ma", "15mb", "22ma" and "22mb". Did you mean "8va"?"#,
        ),
        (json!({"/music/routes/repeat/0/endings/0/times": [2]}), "The repeat is played 2 times, and no ending is for pass 1."),
        (json!({"/music/routes/repeat/0/measures": ["m4", "m3"]}), r#"The range runs backwards: measure "m4" comes after measure "m3"."#),
        (
            json!({"/music/routes/repeat/0/endings/0/times": [1, 2, 2]}),
            "Pass 2 is in the list twice.",
        ),
        (
            json!({"/music/measures/0/directions/dynamic/0/value": "loud"}),
            r#""loud" is not a value for "value". Allowed: "p", "pp", "ppp", "pppp", "ppppp", "pppppp" and 25 others."#,
        ),
        (json!({"/music/measures/0/directions/tempo/0/bpm": 0}), "The tempo is 0. It must be greater than 0."),
        (
            json!({"/music/measures/0/directions/dynamic/0/scope": "parts"}),
            r#"No record has the name "parts". "scope" must name a part, a staff, an ossia staff or a voice."#,
        ),
        (json!({"/lyrics/p/0/words/1/0/note_id": "a"}), r#""a" already has a syllable of this line."#),
        (json!({"/lyrics/p/0/words/0/0/note_id": "f"}), r#""f" is a rest. "note_id" must name a pitched note."#),
        (json!({"/appearance/notehead/0/color": "red"}), r##""red" is not a colour that can be seen. Write "#RRGGBB", or "#AARRGGBB" with an opacity AA above 00, such as "#FF0000" for red."##),
        (
            json!({"/appearance/notehead/-": {"of": "a", "color": "#00FF00"}}),
            r#"This is the second row of "notehead" for the same object, "a", a pitched note. Write its fields in one row."#,
        ),
        (json!({"/appearance/notehead/0/colour": "#00FF00"}), r#"This record has no field "colour". Its fields are "of", "smufl", "shape", "filled", "bracketed", "color" and "size"."#),
        (json!({"/appearance/span/0/of": "ark"}), r#"No record has the name "ark". "of" must name a span between notes, a hairpin, a line, an octave line or a pedal. Did you mean "arc"?"#),
        (json!({"/derivation_rules": "standard"}), r#""standard" is not the name of a rule set. Write "standard/1", "unspecified", or a reversed domain name and a version, such as "com.example/1"."#),
        (json!({"/format_version": 7}), "The file has format version 7. This program reads version 0 only."),
        (json!({"/music/measures": []}), "The score has no measure. It needs at least one."),
    ];
    let mut wrong = Vec::new();
    for (changes, expected) in cases {
        let found = match read(&serde_json::to_vec(&changed(changes.clone())).unwrap()) {
            Ok(_) => "accepted".into(),
            Err(refusal) => refusal.diagnostics[0].message.clone(),
        };
        if found != expected {
            wrong.push(format!("{changes}\n  {found}\n  {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The form that a message shows for a mark is accepted.
#[test]
fn the_examples_of_marks_are_valid() {
    let mark = "/music/measures/0/voices/v/0/marks";
    for word in [
        "string",
        "accidental_mark",
        "other_articulation",
        "other_ornament",
    ] {
        let refusal = refusal(&changed(json!({mark: [word]})));
        let message = &refusal.diagnostics[0].message;
        let example = message
            .split_once("write ")
            .unwrap()
            .1
            .trim_end_matches('.');
        let example: Value = serde_json::from_str(example).unwrap();
        let document = changed(json!({mark: [example]}));
        read(&serde_json::to_vec(&document).unwrap()).expect(word);
    }
}

fn found(refusal: &Refusal) -> Vec<(&str, &str)> {
    let rows = refusal.diagnostics.iter();
    rows.map(|row| (row.code, row.pointer.as_str())).collect()
}

#[test]
fn independent_errors_are_reported_together_in_the_order_of_the_file() {
    let broken = changed(json!({
        "/music/spans/slur/0/to": "zz",
        "/music/measures/0/voices/v/0/type": "5",
        "/music/measures/0/voices/w/1/type": "1",
        "/music/measures/1/voices/v/0/velocity": 5,
        "/appearance/notehead/0/color": "red",
        "/lyrics/p/0/words/1/0/note_id": "b2",
    }));
    let expected = [
        ("INVALID_ITEM", "/music/measures/0/voices/v/0/type"),
        ("INVALID_EVENT_OFFSET", "/music/measures/0/voices/w/1"),
        ("INVALID_JSON", "/music/measures/1/voices/v/0/velocity"),
        ("INVALID_ANCHOR_EVENT", "/music/spans/slur/0/to"),
        ("INVALID_LYRIC_TARGET", "/lyrics/p/0/words/1/0/note_id"),
        (
            "INVALID_APPEARANCE_PROPERTIES",
            "/appearance/notehead/0/color",
        ),
    ];
    let refusal = refusal(&broken);
    assert_eq!(found(&refusal), expected);
    assert!(refusal.diagnostics.iter().all(|row| row.location.is_some()));
    assert_eq!(refusal.omitted, 0);

    // The relations, when the records, the names and the times are in order.
    let broken = changed(json!({
        "/music/spans/slur/0/to": "a",
        "/music/spans/tie/0/to": "h",
        "/music/spans/pedal/0/to": "m1",
    }));
    let pointers = [
        "/music/spans/slur/0",
        "/music/spans/tie/0",
        "/music/spans/pedal/0",
    ];
    let refusal = self::refusal(&broken);
    let found: Vec<_> = refusal.diagnostics.iter().map(|row| &row.pointer).collect();
    assert_eq!(found, pointers);
}

/// An error makes a reference doubtful only when the broken value may declare what it names.
#[test]
fn a_reference_is_doubtful_only_by_a_record_that_could_answer_it() {
    let codes = |changes: Value| {
        let refusal = refusal(&changed(changes));
        let rows = refusal.diagnostics.iter().map(|row| row.code);
        rows.collect::<Vec<_>>()
    };
    let (first, second) = (
        "/music/measures/0/voices/v/0",
        "/music/measures/0/voices/v/1",
    );
    let field = |record: &str, field: &str| format!("{record}/{field}");
    let staff = "INVALID_STAFF_REFERENCE";
    // Marks have no names, also when they are written like records.
    for marks in [json!(["bad"]), json!([{"id": "bad"}])] {
        let found = codes(json!({field(first, "staff"): "bad", field(first, "marks"): marks}));
        assert_eq!(found, ["INVALID_MARK", staff]);
    }
    // A note is no staff, whatever its name.
    for id in [json!(""), json!(5), json!("a")] {
        let found = codes(json!({field(first, "staff"): "bad", field(second, "id"): id}));
        assert!(found.contains(&staff), "{id}: {found:?}");
    }
    // A staff of another part cannot be meant; one of this part can.
    let id = "/music/parts/1/staves/0/id";
    let found = codes(
        json!({field(first, "staff"): "bad", id: "", "/music/parts/1/voices/0/staff": "worse"}),
    );
    assert!(found.contains(&"INVALID_ID"));
    assert_eq!(found.iter().filter(|&&code| code == staff).count(), 1);
    // Of two records with one name, the first can be the one that others call "p".
    assert_eq!(codes(json!({"/music/parts/0/id": "m1"})), ["DUPLICATE_ID"]);
    // A slur can mean the note without a name, and a note under a misspelt "id".
    let slur = "/music/spans/slur/0/to";
    assert_eq!(
        codes(json!({slur: "zz", field(second, "id"): ""})),
        ["INVALID_ID"]
    );
    let other = "/music/measures/0/voices/w/1";
    let note = |key: &str| json!({key: "zz", "note": "C4", "type": "2"});
    assert_eq!(
        codes(json!({slur: "zz", other: note("di")})),
        ["INVALID_JSON"]
    );
}

/// The names of a record are read once, however many errors it has.
#[test]
fn a_record_with_many_errors_and_a_long_name_is_checked() {
    let mut slur = json!({"id": "n".repeat(1 << 20), "from": "a", "to": "b"});
    for i in 0..4000 {
        slur[format!("field{i}")] = json!(1);
    }
    let refusal = refusal(&changed(json!({"/music/spans/slur/0": slur})));
    // And the style of the slur that had the place before.
    assert_eq!(refusal.diagnostics.len() + refusal.omitted, 4001);
}

#[test]
fn a_repeated_key_is_reported_once_with_its_number() {
    let text = "{\n\"x\": 0,\n\"y\": {\"a\": 1, \"a\": 2},\n\"x\": 1,\n\"x\": 2}";
    let refusal = read(text.as_bytes()).unwrap_err();
    let rows = refusal.diagnostics.iter();
    let rows: Vec<_> = rows
        .map(|row| (row.message.as_str(), row.pointer.as_str(), row.location))
        .collect();
    let expected = [
        (
            "This object has the field \"a\" twice.",
            "/y/a",
            Some((3, 20)),
        ),
        (
            "This object has the field \"x\" 3 times.",
            "/x",
            Some((4, 6)),
        ),
    ];
    assert_eq!(rows, expected);
    let first = &refusal.diagnostics[1].related[0];
    assert_eq!(
        (first.pointer.as_str(), first.location),
        ("/x", Some((2, 6)))
    );

    let columns = |text: &str| {
        let rows = read(text.as_bytes()).unwrap_err().diagnostics;
        let rows = rows
            .iter()
            .map(|row| (row.code, row.pointer.clone(), row.location.unwrap().1));
        rows.collect::<Vec<_>>()
    };
    let row = |code, pointer: &str, column| (code, pointer.to_owned(), column);
    // The same pointer at two places.
    assert_eq!(
        columns(r#"{"x":{"a":1,"a":2},"x":{"a":1,"a":2}}"#),
        [
            row("INVALID_JSON", "/x/a", 17),
            row("INVALID_JSON", "/x", 24),
            row("INVALID_JSON", "/x/a", 35),
        ]
    );
    // An error of another kind after it, and before it.
    assert_eq!(
        columns(r#"{"x":1,"x":2,"y":1e9999,"z":[1e9999]}"#),
        [
            row("INVALID_JSON", "/x", 12),
            row("RESOURCE_LIMIT", "/y", 18),
            row("RESOURCE_LIMIT", "/z/0", 30),
        ]
    );
}

/// The pointer of every error has the whole key. The errors are all counted, and those that are
/// given stay small beside the file.
#[test]
fn a_long_key_does_not_make_a_long_refusal() {
    let key = "k".repeat(1 << 17);
    let rows = |row: &str| vec![row; 1500].join(",");
    let repeated = format!("{{\"{key}\": [{}]}}", rows(r#"{"x": 0, "x": 1}"#));
    let mut unknown = score();
    let items: Value = serde_json::from_str(&format!("[{}]", rows("5"))).unwrap();
    unknown["music"]["measures"][0]["voices"][&key] = items;
    let unknown = serde_json::to_string(&unknown).unwrap();
    // Heads of chords that become notes, which moves their fields.
    let mut chords = score();
    let chord = r#"{"chord": [{"note": "C4", "marks": ["bad"], "fingering": "1"}], "type": "4"}"#;
    let items: Value = serde_json::from_str(&format!("[{}]", rows(chord))).unwrap();
    chords["music"]["measures"][0]["voices"][&key] = items;
    let chords = serde_json::to_string(&chords).unwrap();
    for text in [repeated, unknown, chords] {
        let refusal = read(text.as_bytes()).unwrap_err();
        let length: usize = refusal
            .diagnostics
            .iter()
            .map(|row| row.pointer.len())
            .sum();
        assert!(!refusal.diagnostics.is_empty() && length <= 2 << 20);
        assert!(refusal.diagnostics.len() + refusal.omitted >= 1500);
        assert!(refusal.diagnostics.iter().all(|row| row.location.is_some()));
    }
}

#[test]
fn the_end_of_an_incomplete_file_is_a_place_from_one() {
    let place = |text: &str| read(text.as_bytes()).unwrap_err().diagnostics[0].location;
    assert_eq!(place(""), Some((1, 1)));
    assert_eq!(place("{\n"), Some((2, 1)));
    assert_eq!(place("{\"a\": 1,"), Some((1, 9)));
    assert_eq!(place("{\"a\": 1,\n}"), Some((2, 1)));
    let text = SCORE.replace("\"id\"", "\"i\nd\"");
    for end in 0..=SCORE.len() {
        for text in [&SCORE[..end], &text[..end]] {
            let place = read(text.as_bytes()).err().and_then(|refusal| {
                let error = refusal.diagnostics.into_iter().next()?;
                error.location
            });
            assert!(
                place.is_none_or(|(line, column)| line > 0 && column > 0),
                "{end}"
            );
        }
    }
}

/// A file cannot write lines of its own among those of the program.
#[test]
fn text_for_a_terminal_has_no_control_characters_of_the_file() {
    let key = "bad\nerror[FORGED]\u{1b}[2J";
    let mut document = score();
    document[key] = json!(1);
    let refusal = refusal(&document);
    let error = &refusal.diagnostics[0];
    assert_eq!(error.pointer, format!("/{key}"));
    let related = error.clone().with_related(format!("/{key}"), "here");
    let shown = related.display("a\nb.mujson").to_string();
    assert_eq!(shown.lines().count(), 4, "{shown}");
    assert!(shown.lines().all(|line| !line.contains(char::is_control)));
    assert!(shown.contains(r" /bad\nerror[FORGED]\u001b[2J"), "{shown}");
    assert!(shown.contains(r"--> a\nb.mujson:1:"), "{shown}");
    assert!(!refusal.to_string().contains('\u{1b}'));
}

#[test]
fn a_text_that_is_not_json_has_one_error() {
    let text = SCORE
        .replace("\"velocity\"", "")
        .replacen("\"id\": \"a\",", "\"id\": \"a\"", 2);
    let refusal = read(text.as_bytes()).unwrap_err();
    assert_eq!(refusal.diagnostics.len(), 1, "{refusal}");
    assert_eq!(refusal.diagnostics[0].code, "INVALID_JSON");
    assert!(refusal.diagnostics[0].location.is_some());
}

#[test]
fn a_refusal_counts_the_errors_beyond_the_limit() {
    let mut document = score();
    let title = json!({"role": "title", "text": "a", "colour": "red"});
    document["page_texts"] = json!(vec![title; MAX_ERRORS + 7]);
    let refusal = refusal(&document);
    assert_eq!(
        (refusal.diagnostics.len(), refusal.omitted),
        (MAX_ERRORS, 7)
    );
    let first = |row: &mujson_core::Diagnostic| row.pointer.contains("/page_texts/0/");
    assert!(refusal.diagnostics.first().is_some_and(first));
    assert!(refusal.to_string().ends_with("\n7 more"));
}

/// The places of a finding, each with its text.
fn places(related: &[mujson_core::Related]) -> Vec<(&str, &str, bool)> {
    let rows = related.iter();
    rows.map(|row| {
        (
            row.pointer.as_str(),
            row.message.as_str(),
            row.location.is_some(),
        )
    })
    .collect()
}

#[test]
fn a_finding_points_at_the_other_record_concerned() {
    let doubled = refusal(&changed(json!({"/music/measures/0/voices/v/0/id": "m1"})));
    assert_eq!(
        places(&doubled.diagnostics[0].related),
        [("/music/measures/0/id", "first used here", true)]
    );
    let kind = refusal(&changed(json!({"/music/spans/slur/0/to": "loud"})));
    assert_eq!(
        places(&kind.diagnostics[0].related),
        [(
            "/music/measures/0/directions/dynamic/0",
            "\"loud\" is this record",
            true
        )]
    );
    let shown = kind.diagnostics[0].display("song.mujson").to_string();
    let lines: Vec<_> = shown.lines().collect();
    assert_eq!(lines.len(), 4, "{shown}");
    assert!(lines[0].starts_with("error[INVALID_ANCHOR_EVENT]: \"loud\" is a dynamic."));
    assert!(lines[1].starts_with("  --> song.mujson:1:"));
    assert_eq!(lines[2], "    \"loud\" is this record");
    assert!(lines[3].starts_with("    --> song.mujson:1:"));
}

#[test]
fn a_notice_says_what_is_written_and_where() {
    let document = changed(json!({
        "/music/measures/3/voices/v/0": {"id": "k", "note": "C05", "type": "1", "times": [3]},
        "/music/measures/2/voices/w": [{"space": "1"}, {"space": "2"}, {"note": "C4", "type": "4"}],
        "/music/spans/pedal/0/to": "m2@0",
    }));
    let bytes = serde_json::to_vec_pretty(&document).unwrap();
    let mut notices = read(&bytes).unwrap().notices;
    assert!(notices.iter().all(|row| row.location.is_none()));
    locate(&bytes, &mut notices);
    let text = std::str::from_utf8(&bytes).unwrap();
    let found: Vec<_> = notices
        .iter()
        .map(|row| {
            let (line, column) = row.location.unwrap();
            let line = text.lines().nth(line - 1).unwrap();
            (row.kind, row.message.as_str(), &line[column - 1..])
        })
        .collect();
    let expected = [
        (
            "equivalent_spelling",
            "This is written \"C05\". The canonical form writes \"C5\".",
            "\"C05\",",
        ),
        (
            "adjacent_spaces",
            "This space follows another one. The canonical form writes one space of 3 quarter notes.",
            "{",
        ),
        (
            "zero_position_offset",
            "This is written \"m2@0\". The canonical form writes \"m2\".",
            "\"m2@0\",",
        ),
        (
            "note_times_exceed_route",
            "This note is played only on pass 3, but the music comes here only on passes 1 and 2.",
            "{",
        ),
    ];
    for row in expected {
        assert!(found.contains(&row), "{row:?} in {found:#?}");
    }
    let space = notices
        .iter()
        .find(|row| row.kind == "adjacent_spaces")
        .unwrap();
    assert_eq!(
        places(&space.related),
        [(
            "/music/measures/2/voices/w/0",
            "the first of these spaces",
            true
        )]
    );
}

/// The pointers of all values.
fn pointers(value: &Value, path: String, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                pointers(value, format!("{path}/{key}"), found);
            }
        }
        Value::Array(rows) => {
            for (i, value) in rows.iter().enumerate() {
                pointers(value, format!("{path}/{i}"), found);
            }
        }
        _ => {}
    }
    found.push(path);
}

/// Breaks every record in many ways. When the record itself has an error, every other error must
/// lie in it or point at it.
#[test]
fn a_broken_record_brings_no_errors_elsewhere() {
    let valid = score();
    let mut all = Vec::new();
    pointers(&valid, String::new(), &mut all);
    let mut broken = 0;
    for path in all.iter().filter(|path| !path.is_empty()) {
        let (parent, key) = path.rsplit_once('/').unwrap();
        // The record is the object that holds the value, also through lists.
        let mut record = parent;
        while !valid.pointer(record).unwrap().is_object() {
            record = record.rsplit_once('/').unwrap().0;
        }
        let mut documents = Vec::new();
        let others = [
            json!(null),
            json!("no such ü"),
            json!(-7),
            json!([]),
            json!({}),
            json!([[3]]),
        ];
        for value in others {
            // Without any field it is a record without a name, and that is no error.
            if value == json!({}) && valid.pointer(path).unwrap().is_object() {
                continue;
            }
            let mut document = valid.clone();
            *document.pointer_mut(path).unwrap() = value;
            documents.push(document);
        }
        // The field taken away, and with another name.
        let mut document = valid.clone();
        if let Value::Object(fields) = document.pointer_mut(parent).unwrap() {
            let value = fields.shift_remove(key).unwrap();
            let mut renamed = fields.clone();
            renamed.insert(format!("{key}_"), value);
            documents.push(document.clone());
            *document.pointer_mut(parent).unwrap() = Value::Object(renamed);
            documents.push(document);
        }
        for document in documents {
            let Err(refusal) = read(&serde_json::to_vec(&document).unwrap()) else {
                continue;
            };
            let within = |pointer: &str, value: &str| {
                format!("{pointer}/").starts_with(&format!("{value}/"))
            };
            // Without an error of its own the record is sound, and others can rightly be wrong.
            let own = |pointer: &str| pointer == record || pointer.starts_with(path.as_str());
            if !refusal.diagnostics.iter().any(|row| own(&row.pointer)) {
                continue;
            }
            broken += 1;
            for row in &refusal.diagnostics {
                let related = row
                    .related
                    .iter()
                    .any(|place| within(&place.pointer, record));
                assert!(
                    within(&row.pointer, record) || related,
                    "{path} is {:?}:\n{refusal}",
                    document.pointer(path)
                );
            }
        }
    }
    assert!(broken > 1000, "{broken}");
}

/// Gives every reference to a note or measure every other name of its kind, beside a pedal that
/// ends before it begins.
#[test]
fn wrong_relations_are_reported_and_do_not_stop_the_program() {
    let valid = score();
    let mut all = Vec::new();
    pointers(&valid, String::new(), &mut all);
    let kinds = [
        &["a", "b", "c", "e", "g", "h", "i", "j", "k"][..],
        &["m1", "m2", "m3", "m4"],
    ];
    let mut refused = 0;
    let varied = |path: &&String| !path.ends_with("/id") && !path.starts_with("/music/spans/pedal");
    for path in all.iter().filter(varied) {
        let Some(old) = valid.pointer(path).unwrap().as_str() else {
            continue;
        };
        for name in kinds
            .iter()
            .filter(|names| names.contains(&old))
            .copied()
            .flatten()
        {
            let mut document = changed(json!({"/music/spans/pedal/0/to": "m1"}));
            *document.pointer_mut(path).unwrap() = json!(name);
            let refusal = refusal(&document);
            refused += usize::from(refusal.diagnostics.len() > 1);
            let places = refusal.diagnostics.iter().map(|row| row.location);
            assert!(places.is_sorted(), "{refusal}");
        }
    }
    assert!(refused > 20, "{refused}");
}
