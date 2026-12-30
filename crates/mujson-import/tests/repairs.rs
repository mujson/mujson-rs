//! Sources that are not quite MusicXML, or that leave something to the reader: what the importer
//! makes of them, what it says about it, and what it refuses.
use mujson_import::import_musicxml_bytes;

/// The score as canonical text, and every notice as `CODE: message`.
struct Outcome {
    score: String,
    notices: Vec<String>,
}

impl Outcome {
    fn has(&self, part: &str) {
        assert!(self.score.contains(part), "{part}\nnot in\n{}", self.score);
    }

    fn lacks(&self, part: &str) {
        assert!(!self.score.contains(part), "{part}\nin\n{}", self.score);
    }

    fn says(&self, code: &str, part: &str) {
        let found = |row: &String| row.starts_with(&format!("{code}: ")) && row.contains(part);
        assert!(
            self.notices.iter().any(found),
            "{code}: {part}\nnot in\n{:#?}",
            self.notices
        );
    }

    /// The words of the first lyric line, their syllables joined by hyphens.
    fn words(&self) -> Vec<String> {
        let score = mujson_core::read(self.score.as_bytes()).unwrap().score;
        let lyrics = score.document().lyrics.as_ref().unwrap();
        lyrics.0[0].1[0]
            .words
            .iter()
            .map(|word| {
                let texts = word.0.iter().map(|syllable| syllable.text.as_str());
                texts.collect::<Vec<_>>().join("-")
            })
            .collect()
    }

    fn is_silent_about(&self, code: &str) {
        let found = |row: &String| row.starts_with(&format!("{code}: "));
        assert!(!self.notices.iter().any(found), "{:#?}", self.notices);
    }
}

fn import(source: &str) -> Outcome {
    let imported =
        import_musicxml_bytes(source.as_bytes()).unwrap_or_else(|error| panic!("{error:?}"));
    Outcome {
        score: String::from_utf8(mujson_core::write(&imported.score)).unwrap(),
        notices: imported
            .source_notices
            .iter()
            .map(|row| format!("{}: {}", row.code, row.message))
            .collect(),
    }
}

fn refuses(source: &str, code: &str, part: &str) {
    let error = import_musicxml_bytes(source.as_bytes()).expect_err("a refusal");
    let row = &error.diagnostics[0];
    assert_eq!(row.code, code, "{}", row.message);
    assert!(row.message.contains(part), "{}", row.message);
    assert!(row.location.is_some());
}

const ATTRIBUTES: &str = "<attributes><divisions>12</divisions>
    <time><beats>4</beats><beat-type>4</beat-type></time>
    <clef><sign>G</sign><line>2</line></clef></attributes>";

/// A score of one part; the first measure starts with the usual attributes.
fn score(measures: &[&str]) -> String {
    let mut measures: Vec<_> = measures.iter().map(|&row| row.to_owned()).collect();
    measures[0].insert_str(0, ATTRIBUTES);
    bare_score("", &measures)
}

fn bare_score(instruments: &str, measures: &[String]) -> String {
    let rows: String = measures
        .iter()
        .enumerate()
        .map(|(index, row)| format!("<measure number=\"{}\">{row}</measure>\n", index + 1))
        .collect();
    format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\">
        <part-name>Part</part-name>{instruments}</score-part></part-list>
        <part id=\"P1\">\n{rows}</part></score-partwise>"
    )
}

/// A note of voice 1 with its pitch as step and octave, duration, type and what follows them.
fn note(pitch: &str, duration: u32, kind: &str, more: &str) -> String {
    let (step, octave) = pitch.split_at(1);
    format!(
        "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch>
        <duration>{duration}</duration><voice>1</voice><type>{kind}</type>{more}</note>\n"
    )
}

fn whole(pitch: &str) -> String {
    note(pitch, 48, "whole", "")
}

fn quarters(more: [&str; 4]) -> String {
    more.map(|more| note("C5", 12, "quarter", more)).concat()
}

fn direction(content: &str) -> String {
    format!("<direction><direction-type>{content}</direction-type></direction>\n")
}

fn lyric(syllabic: &str, text: &str) -> String {
    format!("<lyric number=\"1\"><syllabic>{syllabic}</syllabic><text>{text}</text></lyric>")
}

// ---- words of songs ----

#[test]
fn the_mark_of_a_syllable_says_whether_the_next_one_belongs_to_its_word() {
    let row = |marks: [(&str, &str); 4]| {
        let words = marks.map(|(syllabic, text)| lyric(syllabic, text));
        import(&score(&[&quarters([
            &words[0], &words[1], &words[2], &words[3],
        ])]))
    };
    let out = row([
        ("begin", "Hal"),
        ("middle", "le"),
        ("single", "lu"),
        ("end", "ja"),
    ]);
    assert_eq!(out.words(), ["Hal-le-lu", "ja"]);
    out.says(
        "SOURCE_REPAIRED",
        r#""le" is marked "middle", with a hyphen after it, but "lu" is marked "single""#,
    );
    out.says(
        "SOURCE_REPAIRED",
        r#""ja" is marked "end", but "lu" before it is marked "single""#,
    );
    let out = row([
        ("single", "O"),
        ("single", "come"),
        ("single", "to"),
        ("begin", "me"),
    ]);
    assert_eq!(out.words(), ["O", "come", "to", "me"]);
    out.says(
        "SOURCE_REPAIRED",
        r#""me" is marked "begin", but no syllable follows"#,
    );
}

#[test]
fn a_word_goes_on_over_an_ending_that_its_pass_leaves_out() {
    let ending = |number: u8, note: &str| {
        let stop = format!("<ending number=\"{number}\" type=\"stop\"/>");
        let back = if number == 1 {
            "<repeat direction=\"backward\"/>"
        } else {
            ""
        };
        let start = format!("<ending number=\"{number}\" type=\"start\"/>");
        barline("left", &start) + note + &barline("right", &(stop + back))
    };
    let with_words = |syllabic, text| note("C5", 48, "whole", &lyric(syllabic, text));
    let out = import(&score(&[
        &with_words("begin", "Hal"),
        &ending(1, &whole("C5")),
        &ending(2, &with_words("single", "lo")),
    ]));
    assert_eq!(out.words(), ["Hal-lo"]);
    // From one ending to the other the music goes back.
    let out = import(&score(&[
        &whole("C5"),
        &ending(1, &with_words("begin", "Hal")),
        &ending(2, &with_words("single", "lo")),
    ]));
    assert_eq!(out.words(), ["Hal", "lo"]);
    out.says(
        "SOURCE_REPAIRED",
        r#""Hal" is marked "begin", but "lo" after it is marked "single", and the music does not go on"#,
    );
}

#[test]
fn a_syllable_written_twice_under_a_note_is_kept_once_with_its_hyphen() {
    let twice = lyric("single", "A") + &lyric("begin", "A");
    let out = import(&score(&[&quarters([&twice, &lyric("end", "men"), "", ""])]));
    assert_eq!(out.words(), ["A-men"]);
    out.says(
        "DUPLICATE_MUSICXML_LYRIC",
        "twice with different word breaks",
    );
}

// ---- time ----

#[test]
fn a_hidden_rest_that_nothing_follows_is_cut_at_the_barline() {
    let hidden = |more: &str| {
        score(&[
            &(whole("C5")
                + "<backup><duration>48</duration></backup>
                <note print-object=\"no\"><rest/><duration>12000</duration><voice>2</voice>"
                + more
                + "</note>"),
            &whole("D5"),
        ])
    };
    let out = import(&hidden(""));
    out.has(r#"{"note": "D5", "type": "1"}"#);
    out.lacks("length");
    out.says("SOURCE_REPAIRED", "Shortened it to end at the barline");
    refuses(
        &hidden("<notations><fermata/></notations>"),
        "HIDDEN_MEASURE_OVERFLOW",
        "marked hidden rest",
    );
}

#[test]
fn rounded_durations_of_a_whole_tuplet_are_read_as_its_exact_fractions() {
    let member = |pitch: &str, duration: u32, mark: &str| {
        note(
            pitch,
            duration,
            "16th",
            &format!(
                "<time-modification><actual-notes>7</actual-notes><normal-notes>4</normal-notes>
                </time-modification><notations>{mark}</notations>"
            ),
        )
    };
    // 12 / 7 is no whole number of divisions.
    let start = r#"<tuplet type="start"/>"#;
    let stop = r#"<tuplet type="stop"/>"#;
    let group: String = [
        (2, start),
        (2, ""),
        (1, ""),
        (2, ""),
        (2, ""),
        (1, ""),
        (2, stop),
    ]
    .map(|(duration, mark)| member("C5", duration, mark))
    .concat();
    let out = import(&score(&[&(group + &note("D5", 36, "half", "<dot/>"))]));
    out.has(r#"{"tuplet": "7:4", "items": ["#);
    out.says("SOURCE_REPAIRED", "give the exact times");
}

#[test]
fn a_movement_by_zero_is_left_out() {
    let source = score(&[&(whole("C5")
        + "<backup><duration>0</duration></backup><forward><duration>0</duration></forward>")]);
    let out = import(&source);
    out.says("SOURCE_REPAIRED", "by zero changes nothing");
    refuses(
        &source.replace("<backup><duration>0<", "<backup><duration>-1<"),
        "INVALID_MUSICXML_NUMBER",
        "",
    );
}

#[test]
fn a_tuplet_mark_over_ordinary_durations_is_left_out() {
    let out = import(&score(&[&quarters([
        r#"<notations><tuplet type="start"/></notations>"#,
        "",
        r#"<notations><tuplet type="stop"/></notations>"#,
        "",
    ])]));
    out.lacks("tuplet");
    out.says("SOURCE_REPAIRED", "These notes take their usual time");
}

#[test]
fn graces_at_the_end_of_a_measure_follow_its_last_note() {
    let grace = |more: &str| {
        format!(
            "<note><grace/><pitch><step>D</step><octave>5</octave></pitch><voice>1</voice>
            <type>16th</type>{more}</note>"
        )
    };
    let out = import(&score(&[&(whole("C5") + &grace("")), &whole("E5")]));
    out.has(r#"{"note": "C5", "type": "1", "tail_graces": ["#);
    out.says("SOURCE_REPAIRED", "Read them as graces after that note");
    // A slur to the next measure says that they belong there.
    let slur = |kind| format!("<notations><slur type=\"{kind}\" number=\"1\"/></notations>");
    let out = import(&score(&[
        &(whole("C5") + &grace(&slur("start"))),
        &note("E5", 48, "whole", &slur("stop")),
    ]));
    out.lacks("tail_graces");
    out.has(r#""graces": ["#);
}

#[test]
fn of_two_transpositions_at_one_place_the_later_one_holds() {
    let transpose = |diatonic: i8, chromatic: i8| {
        format!(
            "<attributes><transpose><diatonic>{diatonic}</diatonic>
            <chromatic>{chromatic}</chromatic></transpose></attributes>"
        )
    };
    let out = import(&score(&[&(transpose(-1, -2)
        + &transpose(-5, -9)
        + &whole("C5"))]));
    out.has(r#"{"note": "Eb4", "type": "1"}"#);
    out.says("SOURCE_REPAIRED", "replaces this one");
    let out = import(&score(&[&(transpose(-1, -2)
        + &transpose(-1, -2)
        + &whole("C5"))]));
    out.has(r#"{"note": "Bb4", "type": "1"}"#);
    out.says("SOURCE_REPAIRED", "it was kept once");
}

// ---- notes ----

/// A part for percussion with these instruments, whose first measure starts with a clef.
fn drums(instruments: &[&str], lines: &str, measures: &[&str]) -> String {
    let declared = instruments.iter().enumerate().map(|(index, name)| {
        format!("<score-instrument id=\"P1-I{index}\"><instrument-name>{name}</instrument-name></score-instrument>")
    });
    let mut measures: Vec<_> = measures.iter().map(|&row| row.to_owned()).collect();
    // The line that some writers give the clef means nothing.
    let clef = ATTRIBUTES.replace("<sign>G<", "<sign>percussion<");
    measures[0].insert_str(0, &clef.replace("</clef>", &format!("</clef>{lines}")));
    bare_score(&declared.collect::<String>(), &measures)
}

/// A quarter of an instrument; `more` stands behind the type.
fn stroke(instrument: Option<usize>, place: &str, more: &str) -> String {
    let (step, octave) = place.split_at(1);
    let instrument = instrument.map_or_else(String::new, |index| {
        format!("<instrument id=\"P1-I{index}\"/>")
    });
    format!(
        "<note><unpitched><display-step>{step}</display-step><display-octave>{octave}</display-octave>
        </unpitched><duration>12</duration>{instrument}<voice>1</voice><type>quarter</type>{more}</note>\n"
    )
}

#[test]
fn unpitched_notes_take_the_usual_place_of_their_instrument() {
    let cross = "<notehead>x</notehead>";
    let bar = [
        stroke(Some(2), "G5", cross),
        stroke(Some(1), "C5", ""),
        stroke(Some(2), "G5", cross),
        stroke(Some(2), "A5", ""),
    ];
    let out = import(&drums(
        &["Bass Drum", "Snare  (Rim)", "Closed Hi-Hat"],
        "",
        &[&bar.concat()],
    ));
    // In the order of the part list, without the one that has no note.
    out.has(r#"{"id": "snare_rim", "name": "Snare (Rim)", "position": 5}"#);
    out.has(r#"{"id": "closed_hi_hat", "name": "Closed Hi-Hat", "position": 9, "notehead": "x"}"#);
    out.lacks("bass");
    out.has(r#""note": "closed_hi_hat", "type": "4"}"#);
    out.has(r#"{"of": "P1-n4", "position": 10}"#);
    out.has(r#"{"of": "P1-n4", "shape": "normal"}"#);
}

#[test]
fn instruments_have_names_of_their_own() {
    let bar = [
        stroke(Some(0), "C5", ""),
        stroke(Some(1), "E5", ""),
        stroke(Some(2), "F4", ""),
        stroke(Some(3), "A4", ""),
    ];
    let out = import(&drums(
        &["Tom", "tom", "Rest", "大鼓"],
        "",
        &[&bar.concat()],
    ));
    for id in ["tom", "tom-2", "rest-2", "大鼓"] {
        out.has(&format!(r#"{{"id": "{id}", "#));
    }
}

#[test]
fn unpitched_notes_without_an_instrument_are_told_apart_by_their_look() {
    let bar = [
        stroke(None, "C5", ""),
        stroke(None, "C5", "<notehead>x</notehead>"),
        stroke(None, "C5", ""),
        stroke(None, "E5", ""),
    ];
    let out = import(&drums(&["Drumset"], "", &[&bar.concat()]));
    out.has(r#"{"id": "drumset", "name": "Drumset", "position": 5}"#);
    out.has(r#"{"id": "drumset-2", "name": "Drumset", "position": 5, "notehead": "x"}"#);
    out.has(r#"{"id": "drumset-3", "name": "Drumset", "position": 7}"#);
    out.lacks("\"of\": \"P1-n");
    out.says("SOURCE_REPAIRED", "name no instrument");
}

#[test]
fn a_place_far_from_the_staff_is_that_of_the_instrument() {
    let bar = |place| [stroke(Some(0), "C5", ""), stroke(Some(0), place, "")].concat();
    let out = import(&drums(&["Snare"], "", &[&(bar("E1434") + &bar("C5"))]));
    out.has(r#"{"id": "snare", "name": "Snare", "position": 5}"#);
    out.lacks("\"of\": \"P1-n");
    out.says("SOURCE_REPAIRED", "stands at E1434");
    refuses(
        &drums(&["Snare"], "", &[&stroke(Some(0), "E1434", "").repeat(4)]),
        "INVALID_MUSICXML_NOTE",
        "stands at E1434",
    );
}

#[test]
fn a_note_without_a_place_is_that_of_its_instrument_or_on_the_middle_line() {
    let open = |note: String| {
        note.replace(
            "<display-step>C</display-step><display-octave>5</display-octave>",
            "",
        )
    };
    let snare = open(stroke(Some(0), "C5", ""));
    let bar = [
        snare.clone(),
        snare.clone(),
        snare,
        stroke(Some(0), "E4", ""),
        open(stroke(Some(1), "C5", "")),
    ];
    let lines = "<staff-details><staff-lines>3</staff-lines></staff-details>";
    let out = import(&drums(
        &["Snare", "Clap"],
        lines,
        &[&bar[..4].concat(), &bar[4].repeat(4)],
    ));
    out.has(r#"{"id": "snare", "name": "Snare", "position": 0}"#);
    out.has(r#"{"id": "clap", "name": "Clap", "position": 2}"#);
    out.lacks("\"of\": \"P1-n");
    out.says("SOURCE_REPAIRED", "has no place on the staff");
}

#[test]
fn an_unpitched_note_of_several_instruments_is_refused() {
    let several = "<instrument id=\"P1-I0\"/><instrument id=\"P1-I1\"/>";
    let bar = stroke(Some(0), "C5", "").replace("<instrument id=\"P1-I0\"/>", several);
    refuses(
        &drums(&["Snare", "Clap"], "", &[&bar.repeat(4)]),
        "UNSUPPORTED_UNPITCHED_INSTRUMENTS",
        "names several instruments",
    );
}

#[test]
fn a_percussion_staff_keeps_its_lines() {
    let lines =
        |count: &str| format!("<staff-details><staff-lines>{count}</staff-lines></staff-details>");
    let bar = stroke(Some(0), "E4", "").repeat(4);
    let out = import(&drums(&["Clap"], &lines("1"), &[&bar]));
    out.has(r#"{"id": "P1-s1", "lines": 1}"#);
    out.has(r#"{"id": "clap", "name": "Clap", "position": 0}"#);
    out.is_silent_about("MUSICXML_STAFF_LINES_LOSS");
    import(&drums(&["Clap"], &lines("5"), &[&bar])).lacks("lines");
    let change = format!("<attributes>{}</attributes>{bar}", lines("2"));
    for source in [
        drums(&["Clap"], &lines("1"), &[&bar, &change]),
        drums(&["Clap"], &lines("0"), &[&bar]),
        score(&[&whole("C5")]).replace("</clef>", &format!("</clef>{}", lines("4"))),
    ] {
        refuses(&source, "UNSUPPORTED_MUSICXML_STAFF_LINES", "lines");
    }
}

/// The clef and the details of a tablature; the tuning goes from the lowest line up.
fn tablature(number: u8, tuning: &str, more: &str) -> String {
    let lines = tuning.split(' ').enumerate().map(|(index, pitch)| {
        let (step, octave) = pitch.split_at(1);
        format!(
            "<staff-tuning line=\"{}\"><tuning-step>{step}</tuning-step><tuning-octave>{octave}</tuning-octave></staff-tuning>",
            index + 1
        )
    });
    let lines = lines.collect::<String>();
    format!(
        "<clef number=\"{number}\"><sign>TAB</sign><line>5</line></clef>
        <staff-details number=\"{number}\"><staff-lines>6</staff-lines>{lines}{more}</staff-details>"
    )
}

const GUITAR: &str = "E2 A2 D3 G3 B3 E4";

/// A half note on a string; `more` stands beside the string and the fret.
fn fret(pitch: &str, string: u8, fret: &str, more: &str) -> String {
    let (step, octave) = pitch.split_at(1);
    format!(
        "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>24</duration>
        <voice>1</voice><type>half</type><staff>1</staff><notations>{more}<technical>
        <string>{string}</string><fret>{fret}</fret></technical></notations></note>\n"
    )
}

/// A part whose only staff is a tablature.
fn tab_score(details: &str, bar: &str) -> String {
    let clef = "<clef><sign>G</sign><line>2</line></clef>";
    score(&[bar]).replace(clef, details)
}

/// A staff with a tablature below it, which has these notes.
fn staff_and_tab(staff: &str, tab: &str) -> String {
    let below = tab
        .replace("<staff>1<", "<staff>2<")
        .replace("<voice>1<", "<voice>5<");
    let bar = format!("{staff}<backup><duration>48</duration></backup>{below}");
    let clef = "</clef></attributes>";
    score(&[&bar]).replace(
        clef,
        &format!("</clef>{}</attributes>", tablature(2, GUITAR, "")),
    )
}

const OCTAVE_LOWER: &str =
    "<transpose><chromatic>0</chromatic><octave-change>-1</octave-change></transpose>";

#[test]
fn a_tablature_has_strings_and_no_frets() {
    let bar = fret("F4", 1, "0", "") + &fret("C4", 2, "0", "");
    let out = import(&tab_score(&tablature(1, GUITAR, "<capo>1</capo>"), &bar));
    out.has(r#""tablature": {"strings": ["E4", "B3", "G3", "D3", "A2", "E2"], "capo": 1}"#);
    out.has(r#"{"note": "F4", "type": "2", "string": 1}"#);
    out.has(r#"{"note": "C4", "type": "2", "string": 2}"#);
    out.lacks("clef");
    let cross = "</staff><notehead>x</notehead>";
    let diamond = "</staff><notehead filled=\"no\">diamond</notehead>";
    let out = import(&tab_score(
        &tablature(1, GUITAR, "<capo>1</capo>"),
        &(fret("F4", 1, "0", "").replace("</staff>", cross)
            + &fret("C4", 2, "0", "").replace("</staff>", diamond)),
    ));
    out.has(r#"{"of": "P1-n1", "shape": "x"}"#);
    out.says("MUSICXML_TABLATURE_LOSS", "no other notehead");
    // The place of the rest and the signs of its own that a tablature does not have.
    let signs = "<key number=\"1\"><fifths>1</fifths></key><time>";
    let shift = direction("<octave-shift type=\"down\" size=\"8\"/>");
    let rest = "<note><rest><display-step>B</display-step><display-octave>4</display-octave></rest>
        <duration>24</duration><voice>1</voice><type>half</type></note>";
    let bar = shift + &fret("F4", 1, "1", "") + rest;
    let source = tab_score(&tablature(1, GUITAR, ""), &bar).replacen("<time>", signs, 1);
    let out = import(&source);
    for part in ["no key signature", "no octave lines", "place of this rest"] {
        out.says("MUSICXML_TABLATURE_LOSS", part);
    }
    out.lacks("octave_line");
}

#[test]
fn the_lines_of_a_tablature_are_its_tuned_strings() {
    let bar = fret("G2", 1, "0", "").repeat(2);
    let out = import(&tab_score(&tablature(1, "E1 A1 D2 G2", ""), &bar));
    out.has(r#""tablature": {"strings": ["G2", "D2", "A1", "E1"]}"#);
    out.says("MUSICXML_STAFF_LINES_LOSS", "one line for each string");
}

#[test]
fn a_tablature_prints_the_notes_of_the_staff_beside_it() {
    let slide = |kind: &str| format!("<slide type=\"{kind}\" number=\"1\"/>");
    let staff = fret("G4", 1, "3", "").replace("<fret>3</fret>", "") + &fret("A3", 3, "2", "");
    let staff = staff.replace("<string>3</string><fret>2</fret>", "");
    let tab = fret("G4", 1, "3", &slide("start")) + &fret("A3", 3, "2", &slide("stop"));
    let out = import(&staff_and_tab(&staff, &tab));
    out.has(r#""tablature": {"strings": ["E4", "B3", "G3", "D3", "A2", "E2"], "shows": "P1-s1"}"#);
    out.has(r#"{"note": "A3", "type": "2", "string": 3}"#);
    out.has(r#"{"of": "P1-n1", "print": true}"#);
    assert_eq!(out.score.matches("\"note\"").count(), 2);
    out.says(
        "MUSICXML_TABLATURE_LOSS",
        "Only the tablature has this slide",
    );
    let other = staff.replace("<string>1<", "<string>2<");
    refuses(
        &staff_and_tab(&other, &tab),
        "INVALID_STRING_NUMBER",
        "string 1 in the tablature",
    );
    let cue = tab.replacen("<note>", "<note><cue/>", 1);
    let pitch = fret("G4", 1, "3", "") + &fret("B3", 2, "0", "");
    for tab in [cue, pitch] {
        refuses(
            &staff_and_tab(&staff, &tab),
            "UNSUPPORTED_MUSICXML_TAB",
            "different notes",
        );
    }
}

#[test]
fn signs_of_the_tablature_alone_are_named() {
    let finger = |number: &str| {
        format!("<technical><fingering placement=\"above\">{number}</fingering></technical>")
    };
    let bar = |finger: &str, slur: u8, syllable: &str, rest: &str| {
        let slur = format!("<slur type=\"start\" number=\"{slur}\"/>");
        let lyric = format!("</notations><lyric><text>{syllable}</text></lyric>");
        fret("G4", 1, "3", &(finger.to_owned() + &slur)).replace("</notations>", &lyric)
            + &fret("A3", 3, "2", &slur.replace("start", "stop"))
            + "<backup><duration>48</duration></backup><note><rest/><duration>48</duration>
            <voice>2</voice><type>whole</type><staff>1</staff>"
            + rest
            + "</note>"
    };
    let fermata = "<notations><fermata/></notations>";
    let without_frets = |bar: String| {
        let bar = bar.replace("<fret>3</fret>", "");
        bar.replace("<fret>2</fret>", "")
    };
    let staff = without_frets(bar(&finger("2"), 1, "la", fermata));
    let same = bar(&finger("2").replace("above", "below"), 2, "la", fermata);
    import(&staff_and_tab(&staff, &same)).is_silent_about("MUSICXML_TABLATURE_LOSS");
    let other = import(&staff_and_tab(&staff, &bar(&finger("3"), 1, "lo", fermata)));
    other.says("MUSICXML_TABLATURE_LOSS", "this fingering");
    other.says("MUSICXML_TABLATURE_LOSS", "this lyric");
    let bare = without_frets(bar(&finger("2"), 1, "la", ""));
    let rests = import(&staff_and_tab(&bare, &same));
    rests.says("MUSICXML_TABLATURE_LOSS", "this fermata");
}

#[test]
fn one_pitch_on_two_strings_is_two_heads() {
    let chord = fret("E4", 2, "5", "").replace("<note>", "<note><chord/>");
    let bar = fret("E4", 1, "0", "") + &chord + &fret("E4", 1, "0", "");
    let tab = import(&tab_score(&tablature(1, GUITAR, ""), &bar));
    tab.has(r#"{"note": "E4", "string": 1}"#);
    tab.has(r#"{"note": "E4", "string": 2}"#);
    let technical = |bar: &str| {
        let bar = bar.replace("<string>1</string><fret>0</fret>", "");
        bar.replace("<string>2</string><fret>5</fret>", "")
    };
    let both = import(&staff_and_tab(&technical(&bar), &bar));
    both.has(r#"{"note": "E4", "string": 1}"#);
    both.has(r#"{"note": "E4", "string": 2}"#);
}

#[test]
fn the_frets_tell_how_a_transposing_tablature_is_written() {
    let bass = |tuning: &str, pitch: &str| {
        let details = tablature(1, tuning, "")
            .replace("<staff-details", &format!("{OCTAVE_LOWER}<staff-details"));
        let details = details.replace("<staff-lines>6</staff-lines>", "");
        let bar = fret(pitch, 4, "1", "").repeat(2);
        import(&tab_score(&details, &bar))
    };
    let strings = r#""strings": ["G2", "D2", "A1", "E1"]"#;
    for (tuning, pitch, repaired) in [
        ("E2 A2 D3 G3", "F2", false),
        ("E1 A1 D2 G2", "F2", false),
        ("E2 A2 D3 G3", "F1", true),
    ] {
        let out = bass(tuning, pitch);
        out.has(strings);
        out.has(r#""note": "F1""#);
        if repaired {
            out.says("SOURCE_REPAIRED", "at concert pitch");
        } else {
            out.is_silent_about("SOURCE_REPAIRED");
        }
    }
}

#[test]
fn a_tablature_that_does_not_fit_is_refused() {
    let note = fret("F4", 1, "1", "");
    let bar = note.repeat(2);
    let tab = tablature(1, GUITAR, "");
    let clef = "<attributes><clef><sign>F</sign><line>4</line></clef></attributes>";
    let without = |text: &str| bar.replace(text, "");
    let retuned = format!(
        "<attributes>{}</attributes>",
        tablature(1, "D2 A2 D3 G3 B3 E4", "")
    );
    for (details, bar, part) in [
        (&tab, &fret("F4", 1, "2", "").repeat(2), "1 semitone higher"),
        (
            &tab,
            &(note.clone() + &fret("F4", 2, "5", "")),
            "1 semitone lower",
        ),
        (&tab, &without("<string>1</string>"), "a string number"),
        (
            &tab,
            &bar.replace("</fret>", "</fret><fret>3</fret>"),
            "one fret number",
        ),
        (
            &tab.replace("<staff-details", &format!("{OCTAVE_LOWER}<staff-details")),
            &without("<fret>1</fret>"),
            "written or sounding",
        ),
        (
            &tab.replace("line=\"2\"", "line=\"3\""),
            &bar,
            "starting at 1",
        ),
        (&tab.replace("line=", "row="), &bar, "starting at 1"),
        (
            &"<clef><sign>TAB</sign></clef>".to_owned(),
            &bar,
            "how its strings are tuned",
        ),
        (&tab, &(note.clone() + &retuned + &note), "one tuning"),
        (&tab, &(note.clone() + clef + &note), "another clef"),
    ] {
        refuses(&tab_score(details, bar), "UNSUPPORTED_MUSICXML_TAB", part);
    }
    refuses(
        &tab_score(&tab, &fret("F4", 7, "1", "")),
        "INVALID_STRING_NUMBER",
        "has 6 strings",
    );
}

#[test]
fn a_string_number_needs_no_tablature() {
    let side = "<string placement=\"below\">";
    let bar = fret("F4", 1, "1", "") + &fret("F4", 2, "6", "").replace("<string>", side);
    let out = import(&score(&[&bar]));
    out.has(r#"{"note": "F4", "type": "2", "string": 1}"#);
    out.has(r#"{"of": "P1-n2", "placement": "below"}"#);
    out.says("MUSICXML_TABLATURE_LOSS", "The fret of this note");
    let twice = bar.replace("<string>1</string>", "<string>1</string><string>2</string>");
    refuses(
        &score(&[&twice]),
        "INVALID_STRING_NUMBER",
        "one string number",
    );
    let tuned = tablature(1, GUITAR, "")
        .split_once("</clef>")
        .unwrap()
        .1
        .to_owned();
    let tuned = tuned.replace("<staff-lines>6</staff-lines>", "");
    let source = score(&[&whole("C5")]).replace("</clef>", &format!("</clef>{tuned}"));
    import(&source).says("MUSICXML_TABLATURE_LOSS", "tuning or capo");
}

#[test]
fn unpitched_notes_have_chords_graces_and_ties() {
    let in_chord = |note: String| note.replace("<note>", "<note><chord/>");
    let tie = |kind| format!("<notations><tied type=\"{kind}\"/></notations>");
    let grace = stroke(Some(0), "C5", "")
        .replace("<note>", "<note><grace/>")
        .replace("<duration>12</duration>", "")
        .replace("quarter", "eighth");
    let bar = [
        grace,
        stroke(Some(0), "C5", ""),
        in_chord(stroke(Some(1), "C5", "<notehead>x</notehead>")),
        stroke(Some(0), "C5", &tie("start")),
        in_chord(stroke(Some(1), "C5", "<notehead>x</notehead>")),
        stroke(Some(0), "C5", &tie("stop")),
        stroke(Some(1), "C5", "<notehead>x</notehead>"),
    ];
    let out = import(&drums(&["Snare", "Side Stick"], "", &[&bar.concat()]));
    out.has(r#"{"note": "snare", "type": "8"}"#);
    out.has(r#"{"note": "side_stick"}"#);
    out.has(r#""tie": [{"from": "P1-n3", "to": "P1-n5"}]"#);
    let twice = [
        stroke(Some(0), "C5", ""),
        in_chord(stroke(Some(0), "E5", "")),
    ]
    .concat();
    refuses(
        &drums(&["Snare"], "", &[&twice]),
        "INVALID_MUSICXML_CHORD",
        "instrument twice",
    );
}

#[test]
fn an_accidental_at_an_unpitched_note_is_left_out() {
    let bar = stroke(Some(0), "C5", "<accidental>sharp</accidental>").repeat(4);
    let out = import(&drums(&["Snare"], "", &[&bar]));
    out.lacks("accidental");
    out.says(
        "MUSICXML_ACCIDENTAL_LOSS",
        "Left out the accidental on this unpitched note",
    );
}

#[test]
fn unpitched_notes_need_a_percussion_clef() {
    let source = drums(&["Snare"], "", &[&stroke(Some(0), "C5", "").repeat(4)]);
    refuses(
        &source.replace(
            "<sign>percussion</sign><line>2</line>",
            "<sign>F</sign><line>4</line>",
        ),
        "INVALID_UNPITCHED_STAFF",
        "It needs the clef \"percussion\"",
    );
}

#[test]
fn the_place_of_a_rest_is_counted_from_the_lowest_line() {
    let rest = |place: &str| {
        let (step, octave) = place.split_at(1);
        format!(
            "<note><rest><display-step>{step}</display-step><display-octave>{octave}</display-octave></rest>
            <duration>24</duration><voice>1</voice><type>half</type></note>"
        )
    };
    let clef = "<attributes><clef><sign>F</sign><line>4</line>
        <clef-octave-change>-1</clef-octave-change></clef></attributes>";
    let bar = format!("{}{clef}{}", rest("B4"), rest("D2"));
    let out = import(&score(&[&bar]));
    out.has(r#"{"of": "P1-n1", "position": 4}"#);
    out.has(r#"{"of": "P1-n2", "position": 4}"#);
    let out = import(&score(&[&(rest("B4") + &rest("B9"))]));
    out.lacks("P1-n2");
    out.says("SOURCE_REPAIRED", "far from the staff");
}

#[test]
fn an_octave_below_zero_goes_on_below_it() {
    let out = import(&score(&[&whole("A-1")]));
    out.has(r#"{"note": "A-1", "type": "1"}"#);
    out.says("SOURCE_REPAIRED", "octave -1");
    refuses(&score(&[&whole("A40")]), "INVALID_MUSICXML_PITCH", "octave");
}

#[test]
fn a_rest_at_a_place_that_is_no_pitch_takes_its_default_place() {
    let out = import(&score(&["<note><rest><display-step>B</display-step>
        <display-octave>-3</display-octave></rest><duration>48</duration><voice>1</voice>
        <type>whole</type></note>"]));
    out.lacks("position");
    out.says("SOURCE_REPAIRED", "B-3 given for this rest is not a pitch");
}

#[test]
fn a_figure_that_is_no_finger_is_left_out_with_a_notice() {
    let finger = |text: &str| {
        format!("<notations><technical><fingering>{text}</fingering></technical></notations>")
    };
    let out = import(&score(&[&quarters([
        &finger("(1)"),
        &finger("3\u{ed20}1"),
        &finger("IV"),
        "",
    ])]));
    out.has(r#""fingering": "1""#);
    out.has(r#"{"of": "P1-n1", "entry": 1, "bracketed": "round"}"#);
    out.has(r#""fingering": "3-1""#);
    out.says("MUSICXML_FINGERING_DROPPED", r#""IV""#);
}

#[test]
fn an_accidental_that_mujson_does_not_have_is_named() {
    let out = import(&score(&[&quarters([
        "<accidental>slash-flat</accidental>",
        "<accidental>natural</accidental>",
        "",
        "",
    ])]));
    out.says("MUSICXML_ACCIDENTAL_LOSS", r#""slash-flat""#);
    assert_eq!(
        out.notices
            .iter()
            .filter(|row| row.contains("ACCIDENTAL_LOSS"))
            .count(),
        1
    );
}

#[test]
fn a_slur_ends_the_last_one_of_its_number() {
    let slur = |rows: &[(&str, u8)]| {
        let marks: String = rows
            .iter()
            .map(|(kind, number)| format!("<slur type=\"{kind}\" number=\"{number}\"/>"))
            .collect();
        format!("<notations>{marks}</notations>")
    };
    let voice = |more: [&str; 4], voice: &str| {
        quarters(more).replace("<voice>1<", &format!("<voice>{voice}<"))
    };
    // Voice 5 starts a slur that voice 1 has ended before, in the order of the document.
    let out = import(&score(&[
        &(voice(["", "", "", ""], "1")
            + "<backup><duration>48</duration></backup>"
            + &voice(["", "", "", &slur(&[("start", 1)])], "5")),
        &(voice(["", "", &slur(&[("stop", 1)]), ""], "1")
            + "<backup><duration>48</duration></backup>"
            + &voice([&slur(&[("start", 1)]), &slur(&[("stop", 1)]), "", ""], "5")),
    ]));
    assert_eq!(out.score.matches(r#""from": "#).count(), 2, "{}", out.score);
}

// ---- directions ----

#[test]
fn directions_that_print_nothing_are_left_out() {
    let empty = "<direction><direction-type/><direction-type><words>dolce</words></direction-type></direction>";
    let out = import(&score(&[&(empty.to_owned()
        + &direction("<dynamics/>")
        + &whole("C5"))]));
    out.has(r#""text": "dolce""#);
    out.lacks("dynamic");
    out.says("MUSICXML_PRINTED_BLANK_RUN", "empty direction");
    out.says("MUSICXML_HIDDEN_DYNAMIC_TEXT_OMITTED", "");
}

#[test]
fn an_empty_beat_unit_is_read_from_the_tempo_of_the_sound_element() {
    let mark = |tempo: &str| {
        score(&[&(format!(
            "<direction><direction-type><metronome><beat-unit/><per-minute>60</per-minute>
            </metronome></direction-type><sound tempo=\"{tempo}\"/></direction>"
        ) + &whole("C5"))])
    };
    let out = import(&mark("90"));
    out.has(r#""4.""#);
    out.says("SOURCE_REPAIRED", "Used a dotted quarter note");
    refuses(
        &mark("71"),
        "INVALID_MUSICXML_DIRECTION",
        "recognized note value for the beat",
    );
}

#[test]
fn a_line_without_extent_is_left_out_and_the_others_keep_their_ends() {
    let wedge = |kind: &str| direction(&format!("<wedge type=\"{kind}\"/>"));
    let out = import(&score(&[
        &(whole("C5") + &wedge("stop")),
        &(wedge("crescendo")
            + &note("C5", 24, "half", "")
            + &wedge("diminuendo")
            + &note("D5", 24, "half", "")
            + &wedge("stop")),
    ]));
    assert_eq!(out.score.matches(r#""kind": "#).count(), 1, "{}", out.score);
    out.has("diminuendo");
    out.says("SOURCE_REPAIRED", "starts and ends at the same time");
}

#[test]
fn a_pedal_written_twice_at_one_place_is_one_pedal() {
    let pedal = |kind: &str| direction(&format!("<pedal type=\"{kind}\" line=\"yes\"/>"));
    let out = import(&score(&[&(pedal("start")
        + &pedal("start")
        + &whole("C5")
        + &pedal("stop")
        + &pedal("stop"))]));
    assert_eq!(out.score.matches(r#""from": "#).count(), 1, "{}", out.score);
    out.says("SOURCE_REPAIRED", "one copy of the line beginning");
    refuses(
        &score(&[&(pedal("start")
            + &note("C5", 24, "half", "")
            + &pedal("start")
            + &note("C5", 24, "half", "")
            + &pedal("stop"))]),
        "INVALID_MUSICXML_PEDAL",
        "has not ended",
    );
}

#[test]
fn a_rehearsal_mark_stands_in_a_square_unless_it_says_otherwise() {
    let out = import(&score(&[
        &(direction("<rehearsal>A</rehearsal>") + &whole("C5")),
        &(direction("<rehearsal enclosure=\"none\">B</rehearsal>") + &whole("C5")),
    ]));
    assert_eq!(
        out.score.matches("\"enclosure\"").count(),
        1,
        "{}",
        out.score
    );
    out.has(r#""enclosure": "square""#);
}

#[test]
fn a_run_of_words_keeps_the_formatting_of_the_run_before() {
    let out = import(&score(&[&(direction(
        "<words font-style=\"italic\" enclosure=\"oval\">poco </words><words font-weight=\"bold\">rit.</words>",
    ) + &whole("C5"))]));
    out.has(r#""enclosure": "oval""#);
    out.has(r#""text": "poco **rit.**""#);
    out.has(r#""font": {"style": "italic"}"#);
    out.is_silent_about("MUSICXML_PRINTED_RUN_STYLE_LOSS");
    let out = import(&score(&[&(direction(
        "<words enclosure=\"oval\">poco </words><words enclosure=\"square\">rit.</words>",
    ) + &whole("C5"))]));
    out.says("MUSICXML_PRINTED_RUN_STYLE_LOSS", "");
}

#[test]
fn a_run_of_a_credit_keeps_the_formatting_of_the_run_before() {
    let credit = "<credit page=\"1\"><credit-type>title</credit-type>
        <credit-words default-x=\"600\" default-y=\"1500\" justify=\"center\" valign=\"top\"
         font-size=\"20\">A </credit-words><credit-words font-weight=\"bold\">Song</credit-words></credit>";
    let source = score(&[&whole("C5")]).replace("<part-list>", &format!("{credit}<part-list>"));
    let out = import(&source);
    for id in 1..=2 {
        out.has(&format!(
            r#"{{"of": "page-text-{id}", "valign": "top", "alignment": "center", "font": {{"#
        ));
    }
    assert_eq!(out.score.matches(r#""size": "x_large""#).count(), 2);
    out.is_silent_about("MUSICXML_PRINTED_RUN_STYLE_LOSS");
    out.is_silent_about("PAGE_TEXT_FROM_METADATA");
}

#[test]
fn page_texts_made_from_the_metadata_are_announced() {
    let source = score(&[&whole("C5")]).replace(
        "<part-list>",
        "<work><work-title>A Song</work-title></work><part-list>",
    );
    let out = import(&source);
    out.has(r#"{"role": "title", "text": "A Song"}"#);
    out.says("PAGE_TEXT_FROM_METADATA", "taken from its metadata");
}

#[test]
fn the_words_of_a_music_font_are_read_as_its_glyphs() {
    let words = |font: &str| {
        score(&[
            &(direction(&format!("<words font-family=\"{font}\">\u{e260}</words>")) + &whole("C5")),
        ])
    };
    import(&words("Gootville Text")).has("accidentalFlat");
    refuses(
        &words("Opus Std"),
        "UNKNOWN_MUSICXML_PRIVATE_USE_FONT",
        "characters of a music font",
    );
}

// ---- chords and figures ----

#[test]
fn a_minor_chord_in_symbols_has_the_minus_sign() {
    let harmony = |kind: &str| {
        format!(
            "<harmony><root><root-step>C</root-step></root>
            <kind use-symbols=\"yes\">{kind}</kind></harmony>"
        )
    };
    let out = import(&score(&[
        &(harmony("minor") + &whole("C5")),
        &(harmony("major-minor") + &whole("C5")),
    ]));
    out.has(r#""minor": "minus""#);
    out.has(r#""major_seventh": "triangle", "minor": "minus""#);
}

#[test]
fn a_fret_diagram_is_left_out_and_its_chord_kept() {
    let out = import(&score(&[
        &("<harmony><root><root-step>C</root-step></root><kind>major</kind>
        <frame><frame-strings>6</frame-strings><frame-frets>4</frame-frets>
        <frame-note><string>1</string><fret>0</fret></frame-note></frame></harmony>"
            .to_owned()
            + &whole("C5")),
    ]));
    out.has(r#""value": "C""#);
    out.says("MUSICXML_FRET_DIAGRAM_LOSS", "");
}

#[test]
fn figures_under_one_note_follow_each_other_and_have_signs() {
    let bass = |figure: &str| {
        format!("<figured-bass><figure>{figure}</figure><duration>24</duration></figured-bass>")
    };
    let out = import(&score(&[&(bass(
        "<prefix>sharp</prefix><figure-number>6</figure-number>",
    ) + &bass(
        "<figure-number>5</figure-number><suffix>natural</suffix>",
    ) + &whole("C3"))]));
    out.has(r#""prefix": "♯""#);
    out.has(r#""suffix": "♮""#);
    out.has(r#""at": "2""#);
}

// ---- routes ----

fn barline(location: &str, content: &str) -> String {
    format!("<barline location=\"{location}\">{content}</barline>\n")
}

fn repeat(kind: &str) -> String {
    let location = if kind == "forward" { "left" } else { "right" };
    barline(location, &format!("<repeat direction=\"{kind}\"/>"))
}

fn jump(words: &str, rule: &str) -> String {
    format!(
        "<direction><direction-type><words>{words}</words></direction-type><sound {rule}/></direction>\n"
    )
}

/// The printed numbers of the measures in the order in which they are played.
fn played(source: &str) -> Vec<usize> {
    let imported = import_musicxml_bytes(source.as_bytes()).unwrap();
    let document = imported.score.document();
    let reading = mujson_core::interop::authored_reading(
        &document.music.measures,
        document.music.routes.as_ref().unwrap(),
    )
    .unwrap();
    reading
        .visits()
        .iter()
        .map(|visit| visit.measure + 1)
        .collect()
}

#[test]
fn a_jump_where_a_repeat_goes_back_is_taken_after_the_last_pass() {
    let source = score(&[
        &whole("C5"),
        &(repeat("forward") + &whole("D5")),
        &(whole("E5") + &jump("D.C. al Fine", "dacapo=\"yes\"") + &repeat("backward")),
    ]);
    let source = source.replace(
        "</note>\n</measure>\n<measure number=\"2\">",
        &format!(
            "</note>\n{}</measure>\n<measure number=\"2\">",
            jump("Fine", "fine=\"yes\"")
        ),
    );
    let out = import(&source);
    out.says("JUMP_AFTER_LAST_PASS", "has no time-only");
    assert_eq!(played(&source), [1, 2, 3, 2, 3, 1]);
}

#[test]
fn an_exit_belongs_to_the_return_that_names_it() {
    let source = score(&[
        &(repeat("forward") + &whole("C5") + &jump("To Coda", "tocoda=\"c\"")),
        &(whole("D5") + &repeat("backward")),
        &(whole("E5") + &jump("D.C. al Coda", "dacapo=\"yes\"")),
        &(jump("Coda", "coda=\"c\"") + &whole("F5")),
    ]);
    assert_eq!(played(&source), [1, 2, 1, 2, 3, 1, 4]);
}

#[test]
fn an_exit_without_a_return_is_refused() {
    refuses(
        &score(&[&(whole("C5") + &jump("Fine", "fine=\"yes\"")), &whole("D5")]),
        "UNVERIFIED_MUSICXML_ROUTE_EXIT",
        "no D.C. or D.S. with playback instructions leads back to it",
    );
}

#[test]
fn a_repeat_inside_a_repeat_is_announced() {
    let source = score(&[
        &(repeat("forward") + &whole("C5")),
        &(repeat("forward") + &whole("D5") + &repeat("backward")),
        &(whole("E5") + &repeat("backward")),
    ]);
    import(&source).says("NESTED_REPEATS", "inside another one");
    assert_eq!(played(&source), [1, 2, 2, 3, 1, 2, 2, 3]);
}

#[test]
fn brackets_of_one_ending_side_by_side_are_joined() {
    let ending = |number: &str, kind: &str| {
        barline(
            if kind == "start" { "left" } else { "right" },
            &format!("<ending number=\"{number}\" type=\"{kind}\"/>"),
        )
    };
    let last = |number: &str| {
        barline(
            "right",
            &format!("<ending number=\"{number}\" type=\"stop\"/><repeat direction=\"backward\"/>"),
        )
    };
    let source = score(&[
        &whole("C5"),
        &(ending("1", "start") + &whole("D5") + &ending("1", "stop")),
        &(ending("1", "start") + &whole("E5") + &last("1")),
        &(ending("2", "start") + &whole("F5") + &ending("2", "stop")),
    ]);
    import(&source).says("SOURCE_REPAIRED", "they were joined");
    assert_eq!(played(&source), [1, 2, 3, 1, 4]);
    // A bracket that stops before the repeat sign leaves open what the measures between them are.
    refuses(
        &score(&[
            &whole("C5"),
            &(ending("1", "start") + &whole("D5") + &ending("1", "stop")),
            &(whole("E5") + &repeat("backward")),
            &(ending("2", "start") + &whole("F5") + &ending("2", "stop")),
        ]),
        "UNSUPPORTED_ENDING_WITHOUT_REPEAT",
        "stops with measure 2, but the repeat goes back only after measure 3 (line ",
    );
    refuses(
        &score(&[
            &whole("C5"),
            &(ending("1", "start") + &whole("D5") + &last("1")),
            &whole("E5"),
        ]),
        "INVALID_ROUTE_ENDING",
        "MuJSON needs an ending for every pass",
    );
}

#[test]
fn a_repeat_start_without_an_end_is_refused_at_its_sign() {
    refuses(
        &score(&[&whole("C5"), &(repeat("forward") + &whole("D5"))]),
        "INVALID_MUSICXML_REPEAT",
        "No repeat sign ends the repeat that starts here",
    );
}

#[test]
fn a_repeat_made_by_the_verses_alone_is_announced() {
    let verses = (1..=2)
        .map(|line| lyric("single", "la").replace("number=\"1\"", &format!("number=\"{line}\"")))
        .collect::<String>();
    let out = import(&score(&[&quarters([&verses, &verses, &verses, &verses])]));
    out.says(
        "STROPHIC_REPEAT_DERIVED",
        "its verses make measures 1 to 1 play 2 times",
    );
    let once = lyric("single", "la");
    import(&score(&[&quarters([&once, &once, &once, &once])]))
        .is_silent_about("STROPHIC_REPEAT_DERIVED");
}

// ---- measures and staves ----

#[test]
fn an_implicit_measure_is_not_counted_and_has_no_label() {
    let source = score(&[&whole("C5"), &whole("D5")]).replace(
        "<measure number=\"2\">",
        "<measure number=\"X1\" implicit=\"yes\">",
    );
    let out = import(&source);
    out.has(r#""numbered": false"#);
    out.lacks(r#""measure": ["#);
}

#[test]
fn details_of_print_without_a_field_are_named() {
    let source = score(&[&whole("C5")])
        .replace("<time>", "<time color=\"#FF0000\">")
        .replace(
            "</clef>",
            "</clef><staff-details><staff-lines>1</staff-lines></staff-details>",
        );
    let out = import(&source);
    out.says("MUSICXML_COLOR_LOSS", "time");
    out.says("MUSICXML_STAFF_LINES_LOSS", "one line");
}

// ---- what a refusal says ----

#[test]
fn a_slur_at_a_rest_keeps_the_rest_or_takes_the_note_printed_there() {
    let slur = |kind| format!("<notations><slur type=\"{kind}\"/></notations>");
    let start = note("C5", 24, "half", &slur("start"));
    let rest = format!(
        "<note><rest/><duration>24</duration><voice>1</voice><type>half</type>{}</note>",
        slur("stop")
    );
    let printed = import(&score(&[&format!("{start}{rest}")]));
    printed.has(r#""slur": [{"from": "P1-n1", "to": "P1-n2"}]"#);
    printed.has(r#"{"id": "P1-n2", "note": "rest", "type": "2"}"#);
    let hidden = rest.replace("<note>", "<note print-object=\"no\">");
    let other = "<backup><duration>24</duration></backup><note><pitch><step>E</step>\
        <octave>4</octave></pitch><duration>24</duration><voice>2</voice><type>half</type></note>";
    let moved = import(&score(&[&format!("{start}{hidden}{other}")]));
    moved.has(r#""slur": [{"from": "P1-n1", "to": "P1-n3"}]"#);
    moved.has(r#"{"id": "P1-n3", "note": "E4", "type": "2"}"#);
}

#[test]
fn a_refusal_says_what_is_the_matter() {
    refuses(
        &score(&[&whole("C5")])
            .replace("<time><beats>4</beats><beat-type>4</beat-type></time>", ""),
        "INVALID_MUSICXML_METER",
        "MusicXML allows that, but MuJSON needs one there",
    );
    let hidden = whole("C5").replace("<note>", "<note print-object=\"no\">");
    refuses(
        &score(&[&hidden]),
        "HIDDEN_NON_CUE_NOTE",
        "This hidden note can sound",
    );
    let tied = r#"<tie type="start"/><notations><tied type="start"/></notations>"#;
    refuses(
        &score(&[&note("C5", 48, "whole", tied), &whole("C4")]),
        "INVALID_MUSICXML_TIE",
        "The tie from C5 does not reach another C5: its voice continues with the same letter in another octave",
    );
    let slur = |kind| format!("<notations><slur type=\"{kind}\"/></notations>");
    let rest = |kind| {
        let rest = "<rest/><duration>24</duration><voice>1</voice><type>half</type>";
        format!("<note>{rest}{}</note>", slur(kind))
    };
    refuses(
        &score(&[&(rest("start") + &rest("stop"))]),
        "INVALID_MUSICXML_SLUR",
        "This slur joins two rests",
    );
    let hidden = rest("stop").replace("<note>", "<note print-object=\"no\">");
    refuses(
        &score(&[&(note("C5", 24, "half", &slur("start")) + &hidden)]),
        "INVALID_MUSICXML_SLUR",
        "ends or begins at a rest that is not printed",
    );
    let louder = |sign: &str| direction(&format!("<dynamics><{sign}/></dynamics>"));
    refuses(
        &score(&[&(louder("p") + &louder("f") + &whole("C5"))]),
        "CONFLICTING_MUSICXML_DYNAMIC_STATES",
        "p here and f on line",
    );
}

// ---- parts with different time signatures ----

/// Two parts with 12 divisions to the quarter, each measure with the time signature it writes.
fn two_parts(parts: [&[(&str, String)]; 2]) -> String {
    let parts = parts.map(|measures| {
        let rows = measures.iter().enumerate().map(|(i, (time, content))| {
            let divisions = if i == 0 { "<divisions>12</divisions>" } else { "" };
            let time = time.split_once('/').map_or_else(String::new, |(beats, unit)| {
                format!("<time><beats>{beats}</beats><beat-type>{unit}</beat-type></time>")
            });
            let number = i + 1;
            format!("<measure number=\"{number}\"><attributes>{divisions}{time}</attributes>{content}</measure>")
        });
        rows.collect::<String>()
    });
    format!(
        "<score-partwise version=\"4.0\"><part-list>
        <score-part id=\"P1\"><part-name>Voice</part-name></score-part>
        <score-part id=\"P2\"><part-name>Piano</part-name></score-part></part-list>
        <part id=\"P1\">{}</part><part id=\"P2\">{}</part></score-partwise>",
        parts[0], parts[1]
    )
}

fn rest(duration: u32, kind: &str) -> String {
    format!(
        "<note><rest/><duration>{duration}</duration><voice>1</voice><type>{kind}</type></note>"
    )
}

fn times(pitch: &str, count: usize, duration: u32, kind: &str) -> String {
    note(pitch, duration, kind, "").repeat(count)
}

/// Where every named or unnamed item begins, by its pointer.
fn onset(outcome: &Outcome, pointer: &str) -> String {
    let score = mujson_core::read(outcome.score.as_bytes()).unwrap().score;
    let rows = score.derive(mujson_core::DerivationRule::Position);
    let row = rows.iter().find(|row| row.address.pointer == pointer);
    row.expect(pointer).value.as_str().unwrap().to_owned()
}

#[test]
fn a_part_with_its_own_time_signature_fills_the_common_measures() {
    // The notes of the piano have the durations of 12/8, its rest the time it takes in 4/4.
    let piano = times("C4", 3, 6, "eighth") + &rest(4, "eighth") + &times("D4", 8, 6, "eighth");
    let outcome = import(&two_parts([
        &[("4/4", quarters([""; 4])), ("", whole("C5"))],
        &[("12/8", piano), ("4/4", whole("C4"))],
    ]));
    outcome.has("\"time\": \"4/4\"");
    outcome.has("\"time\": [{\"scope\": \"P2\", \"time\": \"12/8\"}]");
    outcome.has("\"time\": [{\"scope\": \"P2\", \"time\": \"4/4\"}]");
    outcome.lacks("time_form");
    outcome.says("COMMON_TIME_SIGNATURE_CHOSEN", "4/4 is taken");
    assert_eq!(onset(&outcome, "/music/measures/0/voices/P2-v1/3"), "1/1");
    assert_eq!(onset(&outcome, "/music/measures/0/voices/P2-v1/4"), "4/3");
}

#[test]
fn a_duration_that_contradicts_its_written_value_is_refused_under_two_time_signatures() {
    let refused = |piano: String| {
        let source = two_parts([&[("4/4", whole("C5"))], &[("12/8", piano)]]);
        refuses(&source, "INVALID_MUSICXML_DURATION", "written value");
    };
    // Two durations that add up to the right sum.
    let pair = note("C4", 1, "eighth", "") + &note("C4", 11, "eighth", "");
    refused(pair + &times("C4", 10, 6, "eighth"));
    // One of the notes of a chord.
    let chord = note("E4", 4, "eighth", "").replace("<note>", "<note><chord/>");
    let other = note("E4", 12, "quarter", "").replace("<note>", "<note><chord/>");
    let piano = |member: &str| times("C4", 12, 6, "eighth") + member;
    import(&two_parts([
        &[("4/4", whole("C5"))],
        &[("12/8", piano(&chord))],
    ]));
    refused(piano(&chord.replace("<duration>4", "<duration>2")));
    refused(piano(&other));
}

#[test]
fn a_part_whose_time_signature_stays_is_not_given_a_new_sign() {
    // The voice writes 2/4 again: that ends the 6/8 of the piano, which prints nothing.
    let half = |pitch| times(pitch, 2, 12, "quarter");
    let piano = || times("C4", 6, 6, "eighth");
    let outcome = import(&two_parts([
        &[("2/4", half("C5")), ("2/4", half("D5"))],
        &[("6/8", piano()), ("", piano())],
    ]));
    assert_eq!(outcome.score.matches("\"time\": \"6/8\"").count(), 2);
    outcome.has("{\"of\": \"xml-m2\", \"scope\": \"P2\", \"form\": \"none\"}");
}

#[test]
fn rests_can_count_on_in_the_time_signature_before() {
    // Both parts change to 2/4 one after the other, but the source counts in 3/4 for a measure:
    // its rest, and the offset of the dynamic, which stands at the rest.
    let direction = "<direction><direction-type><dynamics><p/></dynamics></direction-type>
        <offset>-18</offset></direction>";
    let quarters = |pitch, count| times(pitch, count, 12, "quarter");
    let outcome = import(&two_parts([
        &[
            ("3/4", quarters("C5", 3)),
            ("2/4", quarters("C5", 2)),
            (
                "",
                quarters("C5", 1) + &rest(18, "quarter") + &direction.replace("p/>", "f/>"),
            ),
        ],
        &[
            ("3/4", quarters("C4", 3)),
            ("", quarters("C4", 2) + &rest(12, "quarter")),
            ("2/4", quarters("C4", 2)),
        ],
    ]));
    assert_eq!(outcome.score.matches("\"time\": \"2/4\"").count(), 2);
    assert_eq!(onset(&outcome, "/music/measures/2/voices/P1-v1/1"), "1/1");
    outcome.has("\"dynamic\": [{\"at\": \"1\", \"scope\": \"P1\", \"value\": \"f\"}]");
    outcome.says("COMMON_TIME_SIGNATURE_CHOSEN", "counts this measure in 3/4");
    outcome.lacks("\"length\"");
}

#[test]
fn parts_that_do_not_end_together_are_refused() {
    let source = two_parts([
        &[("4/4", quarters([""; 4]))],
        &[("3/4", rest(12, "quarter") + &times("C4", 3, 12, "quarter"))],
    ]);
    refuses(
        &source,
        "UNSUPPORTED_MUSICXML_NON_ALIGNED_METER",
        "under neither",
    );
}

fn invisible(xml: &str) -> String {
    xml.replace("<note>", "<note print-object=\"no\">")
}

fn with_hidden(source: &str, hidden_notes: mujson_import::HiddenNotes) -> Outcome {
    let mut options = mujson_import::ImportOptions::default();
    options.hidden_notes = hidden_notes;
    let imported = mujson_import::import_musicxml_bytes_with_options(source.as_bytes(), options)
        .unwrap_or_else(|e| panic!("{e:?}"));
    Outcome {
        score: String::from_utf8(mujson_core::write(&imported.score)).unwrap(),
        notices: imported
            .source_notices
            .iter()
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect(),
    }
}

#[test]
fn hidden_copies_follow_the_print_across_voices_and_staves() {
    use mujson_import::HiddenNotes::*;
    let second = invisible(&whole("C4")).replace("<voice>1", "<voice>2");
    let bar = format!(
        "{second}<backup><duration>48</duration></backup>{}",
        whole("C4")
    );
    for mode in [Refuse, Drop, Show] {
        let out = with_hidden(&score(&[&bar]), mode);
        out.says(
            "HIDDEN_NOTE_REMOVED",
            "printed music already accounts for its sound",
        );
        assert_eq!(out.score.matches("\"C4\"").count(), 1);
    }
    let short = note("C4", 24, "half", "");
    let bar = format!(
        "{second}<backup><duration>48</duration></backup>{short}{}",
        note("D4", 24, "half", "")
    );
    let source = score(&[&bar]);
    refuses(&source, "HIDDEN_NON_CUE_NOTE", "measure 1, part Part, C4");
    with_hidden(&source, Show).says("HIDDEN_NOTE_SHOWN", "C4");
    with_hidden(&source, Drop).says("HIDDEN_NOTE_REMOVED", "you chose to leave out hidden notes");
}

#[test]
fn hidden_realizations_fit_the_ornament_or_the_tied_pitch() {
    let trill = note(
        "C4",
        48,
        "whole",
        "<notations><ornaments><trill-mark/></ornaments></notations>",
    );
    let under = |printed: &str, pitch: &str| {
        let notes =
            invisible(&note(pitch, 12, "quarter", "").repeat(4)).replace("<voice>1", "<voice>2");
        score(&[&format!(
            "{printed}<backup><duration>48</duration></backup>{notes}"
        )])
    };
    import(&under(&trill, "E4")).says(
        "HIDDEN_NOTE_REMOVED",
        "printed music already accounts for its sound",
    );
    refuses(&under(&trill, "F4"), "HIDDEN_NON_CUE_NOTE", "F4");
    let tied = note(
        "C4",
        24,
        "half",
        "<tie type='start'/><notations><tied type='start'/></notations>",
    ) + &note(
        "C4",
        24,
        "half",
        "<tie type='stop'/><notations><tied type='stop'/></notations>",
    );
    let copy = invisible(&whole("C4")).replace("<voice>1", "<voice>2");
    import(&score(&[&format!(
        "{tied}<backup><duration>48</duration></backup>{copy}"
    )]))
    .says("HIDDEN_NOTE_REMOVED", "C4");
}

#[test]
fn hidden_chord_head_drops_its_lyric_without_changing_the_other_heads() {
    let extra = invisible(&note("E4", 48, "whole", "<lyric><text>word</text></lyric>"))
        .replace("<pitch>", "<chord/><pitch>");
    let bar = whole("C4") + &extra + &whole("G4").replace("<pitch>", "<chord/><pitch>");
    let out = with_hidden(&score(&[&bar]), mujson_import::HiddenNotes::Drop);
    out.has("\"C4\"");
    out.has("\"G4\"");
    out.lacks("\"E4\"");
    out.says("HIDDEN_NOTE_MARK_DROPPED", "word");
}

#[test]
fn hidden_half_of_a_tie_removes_the_other_endpoint() {
    let first = note(
        "C4",
        24,
        "half",
        "<tie type='start'/><notations><tied type='start'/></notations>",
    );
    let last = note(
        "C4",
        24,
        "half",
        "<tie type='stop'/><notations><tied type='stop'/></notations>",
    );
    for bar in [first.clone() + &invisible(&last), invisible(&first) + &last] {
        let out = with_hidden(&score(&[&bar]), mujson_import::HiddenNotes::Drop);
        out.lacks("\"tie\"");
        out.says("HIDDEN_NOTE_MARK_DROPPED", "tie");
    }
}

#[test]
fn hidden_graces_need_printed_graces_and_drums_need_the_same_instrument() {
    let grace = note("D4", 12, "quarter", "").replace("<duration>12</duration>", "<grace/>");
    let copy = invisible(&grace);
    import(&score(&[&format!("{grace}{copy}{}", whole("C4"))])).says("HIDDEN_NOTE_REMOVED", "D4");
    refuses(
        &score(&[&format!("{copy}{}", whole("D4"))]),
        "HIDDEN_NON_CUE_NOTE",
        "D4",
    );
    let bar = stroke(Some(0), "C4", "").repeat(4);
    let source = |id| {
        drums(
            &["Snare", "Claves"],
            "",
            &[&format!(
                "{bar}<backup><duration>48</duration></backup>{}",
                invisible(&stroke(Some(id), "C4", "")).replace("<voice>1", "<voice>2")
            )],
        )
    };
    import(&source(0)).says("HIDDEN_NOTE_REMOVED", "unpitched");
    refuses(&source(1), "HIDDEN_NON_CUE_NOTE", "unpitched");
}

#[test]
fn hidden_notes_report_every_unresolved_pitch_with_a_bounded_list() {
    let bar = invisible(&whole("C4"));
    let source = score(&[bar.as_str(); 35]);
    let e = import_musicxml_bytes(source.as_bytes()).unwrap_err();
    assert_eq!(e.diagnostics.len(), 32);
    assert_eq!(e.omitted, 3);
    assert!(e.diagnostics[31].message.contains("hidden_notes"));
}

#[test]
fn hidden_signs_use_a_unique_host_or_describe_the_loss() {
    let extra = invisible(&note(
        "C4",
        48,
        "whole",
        "<notations><fermata/><technical><fingering>2</fingering></technical></notations>",
    ))
    .replace("<voice>1", "<voice>2");
    let out = import(&score(&[&format!(
        "{}<backup><duration>48</duration></backup>{extra}",
        whole("C4")
    )]));
    out.has("fermata");
    out.has("fingering");
    out.says("HIDDEN_NOTE_MARK_MOVED", "technical");
    let out = with_hidden(
        &score(&[&format!(
            "{}{}",
            invisible(&note("D4", 24, "half", "<notations><fermata/></notations>")),
            note("C4", 24, "half", "")
        )]),
        mujson_import::HiddenNotes::Drop,
    );
    out.says("HIDDEN_NOTE_MARK_DROPPED", "fermata");
}

#[test]
fn hidden_beamed_tuplet_leaves_its_quarter_of_space() {
    let mut bar = String::new();
    for (beam, sign) in [
        ("begin", "<tuplet type='start'/>"),
        ("continue", ""),
        ("end", "<tuplet type='stop'/>"),
    ] {
        bar.push_str(&invisible(&note("C4",4,"eighth",&format!("<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><beam number='1'>{beam}</beam><notations>{sign}</notations>"))));
    }
    bar.push_str(&note("G4", 36, "half", "<dot/>"));
    let out = with_hidden(&score(&[&bar]), mujson_import::HiddenNotes::Drop);
    out.has(r#""space": "1""#);
    out.lacks(r#""tuplet":"#);
}

#[test]
fn hidden_rolled_chord_tones_must_be_printed_members() {
    let signs = "<notations><arpeggiate/></notations>";
    let chord = note("C4", 48, "whole", signs)
        + &note("G4", 48, "whole", signs).replace("<pitch>", "<chord/><pitch>");
    let under = |pitch| {
        score(&[&format!(
            "{chord}<backup><duration>48</duration></backup>{}",
            invisible(&note(pitch, 12, "quarter", "")).replace("<voice>1", "<voice>2")
        )])
    };
    import(&under("G4")).says("HIDDEN_NOTE_REMOVED", "G4");
    refuses(&under("E4"), "HIDDEN_NON_CUE_NOTE", "E4");
}

#[test]
fn a_tremolo_supplies_only_its_written_pitches() {
    let sign = |kind| {
        format!("<notations><ornaments><tremolo type='{kind}'>3</tremolo></ornaments></notations>")
    };
    let under = |print: &str, pitch: &str| {
        let copy = invisible(&whole(pitch)).replace("<voice>1", "<voice>2");
        score(&[&format!(
            "{print}<backup><duration>48</duration></backup>{copy}"
        )])
    };
    let single = note("C4", 48, "whole", &sign("single"));
    import(&under(&single, "C4")).says("HIDDEN_NOTE_REMOVED", "C4");
    refuses(&under(&single, "E4"), "HIDDEN_NON_CUE_NOTE", "E4");
    let end = |pitch, kind| {
        note(pitch,24,"whole",&format!("<time-modification><actual-notes>2</actual-notes><normal-notes>1</normal-notes></time-modification>{}",sign(kind)))
    };
    let pair = end("C4", "start") + &end("G4", "stop");
    for pitch in ["C4", "G4"] {
        import(&under(&pair, pitch)).says("HIDDEN_NOTE_REMOVED", pitch);
    }
    refuses(&under(&pair, "E4"), "HIDDEN_NON_CUE_NOTE", "E4");
}

#[test]
fn moving_a_multiline_sign_preserves_later_source_lines() {
    let extra = invisible(&note(
        "C4",
        48,
        "whole",
        "<notations><fermata
            type='upright'
            /></notations>",
    ))
    .replace("<voice>1", "<voice>2");
    let source = score(&[
        &format!(
            "{}<backup><duration>48</duration></backup>{extra}",
            whole("C4")
        ),
        "<note print-object='no'><rest/><duration>48</duration><type>whole</type></note>",
    ]);
    let line = source.lines().position(|l| l.contains("<rest/>")).unwrap() + 1;
    let out = import_musicxml_bytes(source.as_bytes()).unwrap();
    assert!(out
        .source_notices
        .iter()
        .any(|d| d.code == "HIDDEN_NOTE_MARK_MOVED"));
    let rest = out
        .source_notices
        .iter()
        .find(|d| d.code == "HIDDEN_RESTS_REMOVED")
        .unwrap();
    assert_eq!(rest.location.unwrap().0, line);
}

#[test]
fn only_trailing_dropped_notes_can_be_cut_at_the_barline() {
    let extra = invisible(&note(
        "E4",
        96,
        "breve",
        "<notations><fermata/></notations>",
    ))
    .replace("<voice>1", "<voice>2");
    let out = with_hidden(
        &score(&[
            &format!(
                "{}<backup><duration>48</duration></backup>{extra}",
                whole("C4")
            ),
            &whole("D4"),
        ]),
        mujson_import::HiddenNotes::Drop,
    );
    out.says("SOURCE_REPAIRED", "Shortened it to end at the barline");
    out.says("HIDDEN_NOTE_MARK_MOVED", "fermata");
    out.lacks("length");
    let source = score(&[&(extra + &whole("D4"))]);
    let mut options = mujson_import::ImportOptions::default();
    options.hidden_notes = mujson_import::HiddenNotes::Drop;
    let error =
        mujson_import::import_musicxml_bytes_with_options(source.as_bytes(), options).unwrap_err();
    assert_eq!(error.code(), "HIDDEN_MEASURE_OVERFLOW");
}

#[test]
fn written_strings_match_unisons_before_source_order() {
    let unison = |a: &str, b: &str| format!("{a}{}", b.replace("<note>", "<note><chord/>"));
    let first = fret("G4", 1, "3", "");
    let second = fret("G4", 2, "8", "");
    let rest="<note><rest/><duration>24</duration><voice>1</voice><type>half</type><staff>1</staff></note>";
    let xml = staff_and_tab(
        &(unison(&first, &second) + rest),
        &(unison(&second, &first) + rest),
    );
    let out = import(&xml);
    out.has(r#""string": 1"#);
    out.has(r#""string": 2"#);
    assert_eq!(out.score.matches("\"note\": \"G4\"").count(), 2);
}

#[test]
fn staves_with_no_common_music_keep_independent_voices() {
    let upper = fret("F4", 1, "1", "").repeat(2);
    let lower = fret("A3", 3, "2", "").repeat(2);
    let data = import(&staff_and_tab(&upper, &lower));
    data.lacks("\"shows\":");
    assert_eq!(data.score.matches("\"note\":").count(), 4);
    let both = staff_and_tab(&upper, &upper);
    let two_tabs = both.replace(
        "<clef><sign>G</sign><line>2</line></clef>",
        &tablature(1, GUITAR, ""),
    );
    refuses(&two_tabs, "UNSUPPORTED_MUSICXML_TAB", "different notes");
}

#[test]
fn the_side_and_value_of_a_grace_must_agree_in_both_rows() {
    let lead = |slash: &str, typ: &str| {
        fret("G4", 1, "3", "")
            .replace("<pitch>", &format!("<grace {slash}/><pitch>"))
            .replace("<duration>24</duration>", "")
            .replace("<type>half</type>", &format!("<type>{typ}</type>"))
    };
    let host = fret("A3", 3, "2", "").repeat(2);
    let above = lead("slash=\"yes\"", "eighth") + &host;
    for below in [
        lead("", "eighth"),
        lead("slash=\"yes\"", "16th"),
        lead("steal-time-previous=\"25\"", "eighth"),
    ] {
        refuses(
            &staff_and_tab(&above, &(below + &host)),
            "UNSUPPORTED_MUSICXML_TAB",
            "different notes",
        );
    }
}
