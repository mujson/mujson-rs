use mujson_core::{read, write, Severity};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Input(PathBuf);

impl Input {
    fn new(name: &str, data: &[u8]) -> Self {
        let directory =
            std::env::temp_dir().join(format!("mujson-check-{}-{name}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let file = directory.join("score.mujson");
        fs::write(&file, data).unwrap();
        Self(file)
    }

    fn call(&self, command: &str, flags: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mujson-check"))
            .arg(command)
            .arg(&self.0)
            .args(flags)
            .output()
            .unwrap()
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}

const SOURCE: &[u8] = br#"{
  "format_version": 0,
  "derivation_rules": "standard/1",
  "music": {
    "parts": [{"staves": [{}], "voices": []}],
    "measures": [{"time": "4/4", "length": "4/1"}]
  }
}"#;

#[test]
fn reports_each_core_notice_in_json_and_human_output() {
    let input = Input::new("notices", SOURCE);
    let mut expected = read(SOURCE).unwrap();
    mujson_core::locate(SOURCE, &mut expected.notices);
    let output = input.call("check", &["--json"]);
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        serde_json::json!({"notices": expected.notices, "diagnostics": [], "canonical": false})
    );
    let output = input.call("check", &[]);
    let human = String::from_utf8(output.stdout).unwrap();
    let file = input.0.display().to_string();
    assert!(!expected.notices.is_empty());
    for row in expected.notices {
        assert!(row.location.is_some());
        assert!(human.contains(&row.display(&file).to_string()));
    }
    assert_eq!(human.lines().last(), Some("not canonical"));
}

/// Also when only white space differs, for which the core gives no notice.
#[test]
fn says_whether_an_accepted_file_is_canonical() {
    let bytes = mujson_core::write(&read(SOURCE).unwrap().score);
    let mut spaced = bytes.clone();
    spaced.push(b'\n');
    for (data, canonical) in [(bytes, true), (spaced, false)] {
        let input = Input::new("canonical", &data);
        let json = input.call("check", &["--json"]).stdout;
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&json).unwrap(),
            serde_json::json!({"notices": [], "diagnostics": [], "canonical": canonical})
        );
        let human = input.call("check", &[]).stdout;
        let expected = if canonical {
            "canonical\n"
        } else {
            "not canonical\n"
        };
        assert_eq!(String::from_utf8(human).unwrap(), expected);
    }
}

#[test]
fn reports_a_core_refusal_without_replacing_the_input() {
    let data = b"{}";
    let input = Input::new("refusal", data);
    let error = read(data).unwrap_err();
    let output = input.call("check", &["--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        serde_json::json!({"notices": [], "diagnostics": error.diagnostics})
    );
    assert_eq!(input.call("format", &["--in-place"]).status.code(), Some(2));
    assert_eq!(fs::read(&input.0).unwrap(), data);
}

#[test]
fn formats_supported_rules_to_the_core_bytes() {
    let input = Input::new("supported", SOURCE);
    let expected = read(SOURCE).unwrap();
    let bytes = mujson_core::write(&expected.score);
    assert_eq!(input.call("format", &[]).stdout, bytes);
    let output_file = input.0.with_file_name("out.mujson");
    assert!(input
        .call("format", &["-o", output_file.to_str().unwrap()])
        .status
        .success());
    assert_eq!(fs::read(output_file).unwrap(), bytes);
    assert!(input.call("format", &["--in-place"]).status.success());
    assert_eq!(fs::read(&input.0).unwrap(), bytes);
    assert!(input.call("format", &["--in-place"]).status.success());
    assert_eq!(fs::read(&input.0).unwrap(), bytes);
}

#[test]
fn reads_unknown_rules_but_refuses_to_format_them() {
    for rule in ["standard/42", "com.example.publisher/1"] {
        let source = String::from_utf8_lossy(SOURCE).replace("standard/1", rule);
        let input = Input::new("unknown_rules", source.as_bytes());
        let expected = read(source.as_bytes()).unwrap();
        assert!(expected
            .notices
            .iter()
            .any(|row| row.severity == Severity::Warning));
        assert_eq!(input.call("check", &[]).status.code(), Some(1));
        let output = input.call("format", &[]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("UNKNOWN_DERIVATION_RULES"));
        assert_eq!(input.call("format", &["--in-place"]).status.code(), Some(2));
        assert_eq!(fs::read(&input.0).unwrap(), source.as_bytes());
    }
}

#[test]
fn refuses_an_unknown_format_version_without_writing() {
    let source =
        String::from_utf8_lossy(SOURCE).replace("\"format_version\": 0", "\"format_version\": 1");
    let input = Input::new("unknown_format", source.as_bytes());
    assert_eq!(input.call("format", &["--in-place"]).status.code(), Some(2));
    assert_eq!(fs::read(&input.0).unwrap(), source.as_bytes());
}

const STEMS: &str = r#"{
  "format_version": 0,
  "derivation_rules": "standard/1",
  "music": {
    "parts": [{"id": "p", "staves": [{"id": "s"}], "voices": [{"id": "v", "staff": "s"}]}],
    "measures": [{
      "time": "4/4", "context": {"clef": [{"name": "treble", "staff": "s"}]},
      "voices": {"v": [{"id": "low", "note": "E4", "type": "2"}, {"id": "high", "note": "E5", "type": "2"}]}
    }]
  },
  "appearance": {"stem": [{"of": "low", "direction": "up"}, {"of": "high", "direction": "up"}]}
}"#;

#[test]
fn formats_without_derived_values_when_asked() {
    let input = Input::new("drop-derived", STEMS.as_bytes());
    let plain = input.call("format", &[]);
    assert!(plain.stderr.is_empty());
    assert_eq!(plain.stdout, write(&read(STEMS.as_bytes()).unwrap().score));

    let output = input.call("format", &["--drop-derived"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "1 derived values left out\n"
    );
    let score = read(&output.stdout).unwrap().score;
    let stems = score.document().appearance.as_ref().unwrap().stem.as_ref();
    let names: Vec<_> = stems.unwrap().iter().map(|row| row.of.as_str()).collect();
    assert_eq!(names, ["high"]);

    let copy = input.0.with_file_name("copy.mujson");
    let file = copy.to_str().unwrap();
    for flags in [
        ["-o", file, "--drop-derived"],
        ["--drop-derived", "-o", file],
    ] {
        assert!(input.call("format", &flags).status.success());
        assert_eq!(fs::read(&copy).unwrap(), output.stdout);
        fs::remove_file(&copy).unwrap();
    }
    let changed = input.call("format", &["--drop-derived", "--in-place"]);
    assert!(changed.status.success());
    assert_eq!(fs::read(&input.0).unwrap(), output.stdout);
    // The argument of `-o` is a file name, whatever it looks like.
    let named = Command::new(env!("CARGO_BIN_EXE_mujson-check"))
        .current_dir(input.0.parent().unwrap())
        .args(["format", "score.mujson", "-o", "--drop-derived"])
        .output()
        .unwrap();
    assert!(named.status.success() && named.stderr.is_empty());
    assert!(input.0.with_file_name("--drop-derived").exists());
    let twice = input.call("format", &["--drop-derived", "--drop-derived"]);
    assert_eq!(twice.status.code(), Some(64));
}

#[test]
fn keeps_derived_values_of_unspecified_rules_and_says_why() {
    let source = STEMS.replace("standard/1", "unspecified");
    let input = Input::new("drop-unspecified", source.as_bytes());
    let output = input.call("format", &["--drop-derived"]);
    assert!(output.status.success());
    assert_eq!(output.stdout, input.call("format", &[]).stdout);
    let reason = String::from_utf8(output.stderr).unwrap();
    assert!(reason.starts_with("no derived values left out: "));
    assert!(reason.contains("\"unspecified\""));
}

#[test]
fn prints_the_version_of_the_program_and_the_format() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_mujson-check"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "mujson-check {} (MuJSON format version {})\n",
                env!("CARGO_PKG_VERSION"),
                mujson_core::FORMAT_VERSION
            )
        );
    }
}

/// The errors with their places, then their number.
#[test]
fn prints_every_error_with_its_line_and_column() {
    let source = String::from_utf8_lossy(SOURCE)
        .replace(
            "\"voices\": []",
            "\"voices\": [{\"id\": \"v\", \"staff\": \"s\"}]",
        )
        .replace("[{}]", "[{\"id\": \"v\"}]");
    let input = Input::new("errors", source.as_bytes());
    let output = input.call("check", &[]);
    assert_eq!(output.status.code(), Some(2));
    let file = input.0.display();
    let expected = format!(
        "\
error[DUPLICATE_ID]: The name \"v\" is already used by a staff. Give this voice another name, or leave its \"id\" out.
  --> {file}:5:59 /music/parts/0/voices/0/id
    first used here
    --> {file}:5:34 /music/parts/0/staves/0/id

1 error
"
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn says_how_many_errors_were_left_out() {
    let measures = vec!["{\"tempo\": 60}"; mujson_core::MAX_ERRORS + 5].join(",");
    let source = String::from_utf8_lossy(SOURCE)
        .replace("\"measures\": [", &format!("\"measures\": [{measures},"));
    let input = Input::new("many_errors", source.as_bytes());
    let output = input.call("check", &[]).stdout;
    let text = String::from_utf8(output).unwrap();
    assert_eq!(
        text.lines().last(),
        Some("100 errors shown, 5 more left out")
    );
    let json = input.call("check", &["--json"]).stdout;
    let json: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(json["omitted"], 5);
}
