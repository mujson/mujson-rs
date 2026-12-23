use mujson_core::{read, Severity};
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
    let expected = read(SOURCE).unwrap();
    let output = input.call("check", &["--json"]);
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        serde_json::json!({"notices": expected.notices, "diagnostics": [], "canonical": false})
    );
    let output = input.call("check", &[]);
    let human = String::from_utf8(output.stdout).unwrap();
    for row in expected.notices {
        assert!(human.contains(&format!("{} {} {}", row.code, row.kind, row.pointer)));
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
