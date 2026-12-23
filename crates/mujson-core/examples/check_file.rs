//! Read and check a MuJSON score and print its diagnostics or notices.
//!
//! ```text
//! cargo run -p mujson-core --example check_file -- [FILE]
//! ```
//!
//! Without FILE, the example checks `examples/data/noncanonical.mujson`.
use mujson_core::{read, Severity};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let path = std::env::args_os().nth(1).map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/data/noncanonical.mujson"),
        PathBuf::from,
    );
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    match read(&bytes) {
        Ok(read) => {
            let document = read.score.document();
            println!(
                "accepted: {} part(s), {} measure(s), {} notice(s)",
                document.music.parts.len(),
                document.music.measures.len(),
                read.notices.len()
            );
            for notice in &read.notices {
                println!(
                    "{:?} {} {} at {:?}",
                    notice.severity, notice.code, notice.kind, notice.pointer
                );
            }
            let warned = read
                .notices
                .iter()
                .any(|notice| notice.severity == Severity::Warning);
            if warned {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(refusal) => {
            println!("refused: {} diagnostic(s)", refusal.diagnostics.len());
            for diagnostic in &refusal.diagnostics {
                print!("{} at {:?}", diagnostic.code, diagnostic.pointer);
                if let Some((line, column)) = diagnostic.location {
                    print!(" (line {line}, column {column})");
                }
                println!(": {}", diagnostic.message);
            }
            ExitCode::from(2)
        }
    }
}
