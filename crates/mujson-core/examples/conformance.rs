//! This crate as a program for the runner of the conformance suite, `spec/tests/run.py`.
//!
//! ```text
//! cargo build --release -p mujson-core --example conformance
//! P=target/release/examples/conformance
//! python3 spec/tests/run.py --read "$P read" --derive "$P derive" --write "$P write" --check "$P check"
//! ```
//!
//! It reads paths from standard input and answers each with one line of JSON, which the README
//! of the suite describes. The reasons of a refusal also have the `code` of the crate.
#[path = "../tests/answers/mod.rs"]
mod answers;

use mujson_core::DerivationRule;
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Write};

fn answer(command: &str, bytes: &[u8]) -> Result<Value, String> {
    if command == "read" {
        return answers::content::observe(bytes);
    }
    let read = match mujson_core::read(bytes) {
        Ok(read) => read,
        Err(refusal) => return Ok(answers::content::refused(&refusal)),
    };
    let canonical =
        String::from_utf8(mujson_core::write(&read.score)).map_err(|error| error.to_string())?;
    match command {
        "write" => Ok(json!({"verdict": "accept", "canonical": canonical})),
        "check" => {
            let findings = read.notices.iter().filter_map(|notice| {
                Some(json!({"at": notice.pointer, "kind": answers::finding(notice.code)?}))
            });
            let findings: Vec<_> = findings.collect();
            let canonical = canonical.as_bytes() == bytes;
            Ok(json!({"verdict": "accept", "canonical": canonical, "findings": findings}))
        }
        "derive" => {
            let rules = DerivationRule::ALL.iter().map(|&rule| {
                let rows = answers::derived(&read.score, rule);
                (rule.name().to_owned(), Value::Array(rows))
            });
            let rules: Map<_, _> = rules.collect();
            Ok(json!({"verdict": "accept", "rules": rules}))
        }
        _ => Err(format!("unknown command {command}")),
    }
}

fn main() {
    let command = std::env::args().nth(1);
    let command = command.expect("a command: read, derive, write or check");
    let mut output = io::BufWriter::new(io::stdout().lock());
    for path in io::stdin().lock().lines() {
        let bytes = std::fs::read(path.unwrap()).map_err(|error| error.to_string());
        let row = bytes
            .and_then(|bytes| answer(&command, &bytes))
            .unwrap_or_else(|error| json!({"verdict": "error", "message": error}));
        serde_json::to_writer(&mut output, &row).unwrap();
        output.write_all(b"\n").unwrap();
    }
}
