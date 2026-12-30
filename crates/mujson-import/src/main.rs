//! `mujson-import`: convert MusicXML or MuseScore 4 files into canonical MuJSON scores.
//!
//! A thin command over the `mujson-import` library; run `mujson-import --help`
//! for usage, options and exit statuses.
#![warn(missing_docs)]
use mujson_import::{
    import_bytes_with_options, AnalysisLabels, HiddenNotes, ImportOptions, PageTextsFromMetadata,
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
  --hidden-notes refuse|drop|show
  --analysis-labels drop|text
  --source-without-beams literal|derive
  --page-texts-from-metadata yes|no
  --drop-derived";

const HELP: &str = "\
mujson-import: convert MusicXML (.musicxml, .xml, .mxl) or MuseScore 4 (.mscx, .mscz)
into a canonical MuJSON score (format version 0).

usage: mujson-import FILE [-o OUT] [OPTION]...

FILE comes first. The score is written to stdout, or to OUT with -o OUT (OUT
must not exist). Findings go to stderr, each as:
  SEVERITY[CODE]: MESSAGE             (a notice of the MuJSON checker:
                                      SEVERITY[CODE KIND]: MESSAGE)
    --> FILE:LINE:COLUMN POINTER
SEVERITY is error, warning or info; POINTER is a JSON pointer into the score
made from FILE. A finding without a place in FILE has only the pointer. Related
places follow in the same form, indented.

options (each at most once; the last two stand alone):
  --voice-home-staff first|majority      staff of a voice whose notes are on
                                         several staves (default majority)
  --hidden-notes refuse|drop|show        hidden sounding notes beyond playback copies
                                         (default refuse, drop keeps time, show prints)
  --analysis-labels drop|text            harmonic analysis labels such as Roman
                                         numerals (default drop)
  --source-without-beams literal|derive  a source that writes no beams at all
                                         (default literal)
  --page-texts-from-metadata yes|no      page texts from metadata when the source
                                         has no credits (default yes)
  --drop-derived                         leave out what the source writes and the
                                         rules of MuJSON give anyway, such as most
                                         stem directions, beams and sides of marks;
                                         their number goes to stderr

  -h, --help                             print this text
  -V, --version                          print the version of the program and of the
                                         format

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
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        let flag = flag
            .to_str()
            .ok_or_else(|| format!("Invalid option {flag:?}"))?;
        if !seen.insert(flag) {
            return Err(format!("Duplicate option {flag}"));
        }
        if flag == "--drop-derived" {
            command.options.drop_derived = true;
            continue;
        }
        let argument = flags
            .next()
            .ok_or_else(|| format!("Option {flag:?} requires an argument\n{USAGE}"))?;
        let value = argument.to_str();
        match (flag, value) {
            ("-o", _) => command.output = Some(argument.into()),
            ("--voice-home-staff", Some("first")) => {
                command.options.voice_home_staff = VoiceHomeStaff::First
            }
            ("--voice-home-staff", Some("majority")) => {
                command.options.voice_home_staff = VoiceHomeStaff::Majority
            }
            ("--hidden-notes", Some("refuse")) => {
                command.options.hidden_notes = HiddenNotes::Refuse
            }
            ("--hidden-notes", Some("drop")) => command.options.hidden_notes = HiddenNotes::Drop,
            ("--hidden-notes", Some("show")) => command.options.hidden_notes = HiddenNotes::Show,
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
    Ok(command)
}

fn print_finding(row: &mujson_core::Diagnostic, file: &str) {
    if let mujson_core::DiagnosticOrigin::MuseScore { member: Some(name) } = &row.origin {
        eprintln!("{}\n", row.display(&format!("{file}!{name}")));
        return;
    }
    eprintln!("{}\n", row.display(file));
}

fn run(command: Command) -> io::Result<u8> {
    let mut bytes = Vec::new();
    File::open(&command.input)?
        .take(MAX_XML_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let file = command.input.display().to_string();
    let result = match import_bytes_with_options(&bytes, command.options) {
        Ok(result) => result,
        Err(error) => {
            for row in &error.diagnostics {
                print_finding(row, &file);
            }
            if error.omitted > 0 {
                eprintln!("{} more errors left out", error.omitted);
            }
            return Ok(if error.code().starts_with("UNSUPPORTED_") {
                3
            } else {
                2
            });
        }
    };
    for notice in &result.source_notices {
        print_finding(notice, &file);
    }
    for notice in &result.core_notices {
        eprintln!("{}\n", notice.display(mujson_core::interop::MADE));
    }
    if command.options.drop_derived {
        eprintln!("{} derived values left out", result.dropped_values);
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
    if matches!(args.as_slice(), [option] if option == "-V" || option == "--version") {
        println!(
            "mujson-import {} (MuJSON format version {})",
            env!("CARGO_PKG_VERSION"),
            mujson_core::FORMAT_VERSION
        );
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
