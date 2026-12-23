//! `mujson-import`: convert a MusicXML or MXL file into a canonical MuJSON score.
//!
//! A thin command over the `mujson-import` library; run `mujson-import --help`
//! for usage, options and exit statuses.
#![warn(missing_docs)]
use mujson_core::{Diagnostic, Severity};
use mujson_import::{
    import_musicxml_bytes_with_options, AnalysisLabels, ImportOptions, PageTextsFromMetadata,
    SourceWithoutBeams, VoiceHomeStaff, MAX_XML_BYTES,
};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: mujson-import FILE [-o OUT]
  --voice-home-staff first|majority
  --analysis-labels drop|text
  --source-without-beams literal|derive
  --page-texts-from-metadata yes|no";

const HELP: &str = "\
mujson-import: convert MusicXML (.musicxml, .xml) or compressed MusicXML (.mxl)
into a canonical MuJSON score (format version 0).

usage: mujson-import FILE [-o OUT] [OPTION VALUE]...

FILE comes first. The score is written to stdout, or to OUT with -o OUT (OUT
must not exist). Findings go to stderr, one line each:
  SEVERITY CODE LOCATION MESSAGE   (source findings and refusals; LOCATION is
                                   LINE:COLUMN in the source, or a JSON pointer)
  SEVERITY CODE POINTER KIND       (notices of the MuJSON checker)
SEVERITY is error, warning or info.

options (each at most once):
  --voice-home-staff first|majority      staff of a voice whose notes are on
                                         several staves (default majority)
  --analysis-labels drop|text            harmonic analysis labels such as Roman
                                         numerals (default drop)
  --source-without-beams literal|derive  a source that writes no beams at all
                                         (default literal)
  --page-texts-from-metadata yes|no      page texts from metadata when the source
                                         has no credits (default yes)

exit status:
  0   imported
  2   refused: invalid or ambiguous source
  3   refused: the source uses an unsupported feature (code UNSUPPORTED_...)
  4   input or output error (for example OUT already exists)
  64  usage error";

struct Command {
    input: PathBuf,
    output: Option<PathBuf>,
    options: ImportOptions,
}

fn parse(args: &[OsString]) -> Result<Command, String> {
    let Some((path, flags)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let mut command = Command {
        input: path.into(),
        output: None,
        options: ImportOptions::default(),
    };
    let mut seen = BTreeSet::new();
    let mut pairs = flags.chunks_exact(2);
    for pair in &mut pairs {
        let [flag, argument] = pair else {
            unreachable!("flag and argument");
        };
        let flag = flag
            .to_str()
            .ok_or_else(|| format!("Invalid option {flag:?}"))?;
        if !seen.insert(flag) {
            return Err(format!("Duplicate option {flag}"));
        }
        let value = argument.to_str();
        match (flag, value) {
            ("-o", _) => command.output = Some(argument.into()),
            ("--voice-home-staff", Some("first")) => {
                command.options.voice_home_staff = VoiceHomeStaff::First
            }
            ("--voice-home-staff", Some("majority")) => {
                command.options.voice_home_staff = VoiceHomeStaff::Majority
            }
            ("--analysis-labels", Some("drop")) => {
                command.options.analysis_labels = AnalysisLabels::Drop
            }
            ("--analysis-labels", Some("text")) => {
                command.options.analysis_labels = AnalysisLabels::KeepAsText
            }
            ("--source-without-beams", Some("literal")) => {
                command.options.source_without_beams = SourceWithoutBeams::Literal
            }
            ("--source-without-beams", Some("derive")) => {
                command.options.source_without_beams = SourceWithoutBeams::Derive
            }
            ("--page-texts-from-metadata", Some("yes")) => {
                command.options.page_texts_from_metadata = PageTextsFromMetadata::Yes
            }
            ("--page-texts-from-metadata", Some("no")) => {
                command.options.page_texts_from_metadata = PageTextsFromMetadata::No
            }
            _ => {
                return Err(format!(
                    "Invalid option or value {flag} {argument:?}\n{USAGE}"
                ))
            }
        }
    }
    if let Some(flag) = pairs.remainder().first() {
        return Err(format!("Option {flag:?} requires an argument\n{USAGE}"));
    }
    Ok(command)
}

fn severity(value: Severity) -> &'static str {
    match value {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    }
}

fn diagnostic(row: &Diagnostic) {
    let mut location = row.pointer.clone();
    if let Some((line, column)) = row.location {
        location = format!("{line}:{column}");
    }
    eprintln!(
        "{} {} {} {}",
        severity(row.severity),
        row.code,
        location,
        row.message
    );
}

fn run(command: Command) -> io::Result<u8> {
    let mut bytes = Vec::new();
    File::open(command.input)?
        .take(MAX_XML_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let result = match import_musicxml_bytes_with_options(&bytes, command.options) {
        Ok(result) => result,
        Err(error) => {
            for row in &error.diagnostics {
                diagnostic(row);
            }
            return Ok(if error.code().starts_with("UNSUPPORTED_") {
                3
            } else {
                2
            });
        }
    };
    for notice in &result.source_notices {
        diagnostic(notice);
    }
    for notice in &result.core_notices {
        eprintln!(
            "{} {} {} {}",
            severity(notice.severity),
            notice.code,
            notice.pointer,
            notice.kind
        );
    }
    let bytes = mujson_core::write(&result.score);
    if let Some(path) = command.output {
        let mut file = File::options().write(true).create_new(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    } else {
        io::stdout().lock().write_all(&bytes)?;
    }
    Ok(0)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [option] if option == "-h" || option == "--help") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let command = match parse(&args) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(64);
        }
    };
    match run(command) {
        Ok(code) => code.into(),
        Err(error) => {
            eprintln!("error IMPORT_IO {error}");
            ExitCode::from(4)
        }
    }
}
