//! Read and check a MuJSON score and print its diagnostics or notices.
//!
//! ```text
//! cargo run -p mujson-core --example check_file -- [FILE]
//! ```
//!
//! Without FILE, the example checks `examples/data/noncanonical.mujson`.
use mujson_core::{locate, read, Severity};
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
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    match read(&bytes) {
        Ok(mut read) => {
            locate(&bytes, &mut read.notices);
            let document = read.score.document();
            println!(
                "accepted: {} part(s), {} measure(s), {} notice(s)",
                document.music.parts.len(),
                document.music.measures.len(),
                read.notices.len()
            );
            for notice in &read.notices {
                println!("{}", notice.display(&file));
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
                println!("{}", diagnostic.display(&file));
            }
            ExitCode::from(2)
        }
    }
}
