//! The conformance suite of the format. Its README, `spec/tests/README.md`, describes the
//! files, and `tools/conformance` writes them. The worked examples of the specification are
//! part of it.
mod answers;

use mujson_core::{read, write, DerivationRule};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The directory of the suite.
const TESTS: &str = "../../spec/tests";

/// The files of one directory of the suite.
struct Suite {
    directory: PathBuf,
    tests: Vec<Value>,
}

impl Suite {
    fn open(name: &str) -> Self {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join(TESTS).join(name);
        let index = std::fs::read(directory.join("index.json")).unwrap_or_else(|error| {
            let directory = directory.display();
            panic!("{directory}: {error}; `git submodule update --init` fetches the specification")
        });
        let index: Value = serde_json::from_slice(&index).unwrap();
        let tests = index["tests"].as_array().unwrap().clone();
        assert!(!tests.is_empty());
        Self { directory, tests }
    }

    fn bytes(&self, test: &Value, field: &str) -> Vec<u8> {
        std::fs::read(self.directory.join(test[field].as_str().unwrap())).unwrap()
    }

    fn json(&self, test: &Value, field: &str) -> Value {
        serde_json::from_slice(&self.bytes(test, field)).unwrap()
    }

    /// Runs a check on every test and reports all that fail.
    fn run(&self, check: impl Fn(&Value) -> Result<(), String>) {
        let failures: Vec<_> = self
            .tests
            .iter()
            .filter_map(|test| Some(format!("{}: {}", test["file"], check(test).err()?)))
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

fn equal<T: PartialEq + std::fmt::Debug>(found: T, expected: T) -> Result<(), String> {
    if found == expected {
        return Ok(());
    }
    Err(format!("found {found:?}\n  expected {expected:?}"))
}

fn canonical(bytes: &[u8]) -> Result<String, String> {
    let read = read(bytes).map_err(|refusal| refusal.to_string())?;
    Ok(String::from_utf8(write(&read.score)).unwrap())
}

fn accepted_as_written(bytes: &[u8]) -> Result<(), String> {
    equal(
        canonical(bytes)?.as_str(),
        std::str::from_utf8(bytes).unwrap(),
    )
}

/// The sections of the specification that `CODES.md` gives for each error, such as `core 3.6`.
fn sections() -> BTreeMap<&'static str, Vec<String>> {
    let table = include_str!("../CODES.md").lines();
    let rows = table.filter_map(|line| line.strip_prefix("| `")?.split_once("` | error"));
    let sections = |row: &str| {
        let mut document = "";
        let mut found = Vec::new();
        let list = row.trim_end_matches(" |").rsplit(" | ").next().unwrap();
        for word in list.split([' ', ',']).filter(|word| !word.is_empty()) {
            if word.starts_with(|c: char| c.is_ascii_digit()) {
                found.push(format!("{document} {word}"));
            } else {
                document = list[list.find(word).unwrap()..].split(' ').next().unwrap();
            }
        }
        found
    };
    rows.map(|(code, row)| (code, sections(row))).collect()
}

/// `add`, `remove` and `replace` of JSON Patch (RFC 6902).
fn patch(document: &mut Value, operations: &[Value]) {
    for operation in operations {
        let path = operation["path"].as_str().unwrap();
        let value = operation.get("value").cloned();
        let kind = operation["op"].as_str().unwrap();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let key = key.replace("~1", "/").replace("~0", "~");
        match document.pointer_mut(parent).unwrap() {
            Value::Object(fields) => match value {
                Some(value) => drop(fields.insert(key, value)),
                None => drop(fields.shift_remove(&key).unwrap()),
            },
            Value::Array(rows) => {
                let i = key.parse().unwrap_or(rows.len());
                match kind {
                    "add" => rows.insert(i, value.unwrap()),
                    "remove" => drop(rows.remove(i)),
                    _ => rows[i] = value.unwrap(),
                }
            }
            scalar => panic!("{path} in {scalar}"),
        }
    }
}

/// Whether one of two pointers lies in the other or in the same row of a list.
fn near(a: &str, b: &str) -> bool {
    let row = |path: &str| {
        let keys: Vec<_> = path.split('/').collect();
        let number = |key: &&str| !key.is_empty() && key.bytes().all(|c| c.is_ascii_digit());
        let last = keys.iter().rposition(number)?;
        Some(keys[..=last].join("/"))
    };
    let within = |a: &str, b: &str| format!("{a}/").starts_with(&format!("{b}/"));
    if a.is_empty() || b.is_empty() {
        return a == b;
    }
    row(a).is_some() && row(a) == row(b) || within(a, b) || within(b, a)
}

#[test]
fn refused_files_break_their_rule_and_their_corrections_are_accepted() {
    let suite = Suite::open("refuse");
    let sections = sections();
    suite.run(|test| {
        let bytes = suite.bytes(test, "file");
        let Err(refusal) = read(&bytes) else {
            return Err("accepted".into());
        };
        let document = test["document"].as_str().unwrap().trim_end_matches(".md");
        let section = format!("{document} {}", test["section"].as_str().unwrap());
        for error in &refusal.diagnostics {
            if !sections[error.code].contains(&section) {
                return Err(format!("not a rule of {section}: {refusal}"));
            }
        }
        let at = test["at"].as_str().unwrap();
        if !refusal.diagnostics.iter().any(|e| near(&e.pointer, at)) {
            return Err(format!("not at {at}: {refusal}"));
        }
        let corrected = if test.get("corrected").is_some() {
            suite.bytes(test, "corrected")
        } else {
            let mut document = serde_json::from_slice(&bytes).unwrap();
            patch(&mut document, test["correction"].as_array().unwrap());
            serde_json::to_vec(&document).unwrap()
        };
        canonical(&corrected).map(drop)
    });
}

#[test]
fn accepted_files_are_written_in_their_canonical_form() {
    let suite = Suite::open("canonical");
    suite.run(|test| {
        let expected = suite.bytes(test, "canonical");
        accepted_as_written(&expected)?;
        let expected = String::from_utf8(expected).unwrap();
        equal(canonical(&suite.bytes(test, "file"))?, expected)
    });
}

#[test]
fn the_content_of_accepted_files_is_read() {
    let suite = Suite::open("content");
    let examples = suite.tests.iter().filter(|test| {
        let file = test["file"].as_str().unwrap();
        file.starts_with("../../spec/examples/")
    });
    assert_eq!(examples.count(), 7);
    suite.run(|test| {
        let bytes = suite.bytes(test, "file");
        if test["file"] != "one-head-chord.mujson" {
            accepted_as_written(&bytes)?;
        }
        equal(
            answers::content::observe(&bytes)?,
            suite.json(test, "expected"),
        )
    });
}

#[test]
fn the_findings_about_accepted_files_are_reported() {
    let suite = Suite::open("findings");
    suite.run(|test| {
        let bytes = suite.bytes(test, "file");
        accepted_as_written(&bytes)?;
        let notices = read(&bytes).unwrap().notices;
        let found = notices
            .iter()
            .filter_map(|notice| Some((notice.pointer.as_str(), answers::finding(notice.code)?)));
        // A notice may point into the record.
        let mut expected: Vec<_> = test["findings"].as_array().unwrap().iter().collect();
        for (at, kind) in found {
            let place = expected.iter().position(|row| {
                let record = row["at"].as_str().unwrap();
                row["kind"] == kind && format!("{at}/").starts_with(&format!("{record}/"))
            });
            expected.remove(place.ok_or(format!("also {kind} at {at}"))?);
        }
        equal(expected, vec![])
    });
}

#[test]
fn the_values_of_the_presentation_rules_are_derived() {
    let suite = Suite::open("presentation");
    let key = |row: &Value| (row["at"].to_string(), row.get("part").map(Value::to_string));
    suite.run(|test| {
        let bytes = suite.bytes(test, "file");
        accepted_as_written(&bytes)?;
        let rule: DerivationRule = test["rule"].as_str().unwrap().parse().unwrap();
        let score = read(&bytes).unwrap().score;
        let mut found = answers::derived(&score, rule);
        let expected = suite.json(test, "expected");
        let mut expected = expected["values"].as_array().unwrap().clone();
        found.sort_by_key(key);
        expected.sort_by_key(key);
        equal(found, expected)
    });
}

/// The message without what stands in quotation marks.
fn own_words(message: &str) -> String {
    let mut words = String::new();
    let (mut quoted, mut escaped) = (false, false);
    for c in message.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if !quoted => words.push(c),
            _ => {}
        }
    }
    assert!(!quoted, "{message}");
    words
}

/// A message is about the file, in sentences: no words of the program or of its JSON library, and
/// none that say only that something is wrong.
#[test]
fn messages_are_plain_sentences() {
    const FORBIDDEN: [&str; 14] = [
        "must identify",
        "permitted",
        "admissible",
        "Invalid",
        "invalid",
        "Malformed",
        "expected",
        "Expected",
        "EOF",
        "variant",
        "struct",
        "enum",
        "::",
        "None",
    ];
    for name in ["refuse", "content", "findings", "canonical", "presentation"] {
        let suite = Suite::open(name);
        suite.run(|test| {
            let bytes = suite.bytes(test, "file");
            let messages: Vec<String> = match read(&bytes) {
                Ok(read) => read.notices.into_iter().map(|row| row.message).collect(),
                Err(refusal) => refusal
                    .diagnostics
                    .into_iter()
                    .map(|row| row.message)
                    .collect(),
            };
            for message in messages {
                let words = own_words(&message);
                let names = words.split(|c: char| !c.is_alphanumeric() && c != '_');
                let mut names = names.filter(|word| !["SMuFL", "MuJSON"].contains(word));
                let identifier = names.any(|word| {
                    let inner =
                        !word.starts_with("0x") && word.chars().skip(1).any(char::is_uppercase);
                    word.contains('_') || inner && word.chars().any(char::is_lowercase)
                });
                let sentences = message.ends_with(['.', '?', '}'])
                    && message.starts_with(|c: char| c.is_uppercase() || c == '"');
                let generic = FORBIDDEN.iter().any(|word| words.contains(word));
                if identifier || !sentences || generic || message.contains('\n') {
                    return Err(message);
                }
            }
            Ok(())
        });
    }
}
