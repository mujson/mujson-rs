//! `mujson-check`: check MuJSON score files and write them in canonical form.
//!
//! A thin command over `mujson-core`; run `mujson-check --help` for usage, output
//! formats and exit statuses.
#![warn(missing_docs)]
use mujson_core::{Diagnostic, Notice, Read, Refusal, Severity, MAX_DOCUMENT_BYTES};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read as _, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The code of a diagnostic about a file that could not be read or written.
/// It belongs to this command, not to the format or to `mujson-core`.
const FILE_IO: &str = "FILE_IO";

const USAGE: &str =
    "usage: mujson-check check FILE [--json]\n       mujson-check format FILE [-o OUT | --in-place]";

const HELP: &str = "\
mujson-check: check MuJSON score files and write them in canonical form
(format version 0, derivation rules standard/1).

usage: mujson-check check FILE [--json]
       mujson-check format FILE [-o OUT | --in-place]

commands:
  check FILE        Read and check FILE; print every diagnostic and notice on stdout,
                    and for an accepted file whether it is canonical.
    --json          Print one JSON object {\"diagnostics\": [...], \"notices\": [...]}
                    on one line instead of text lines, with \"canonical\": true or
                    false for an accepted file.
  format FILE       Check FILE and write its canonical form to stdout.
    -o OUT          Write to OUT instead, replacing it atomically.
    --in-place      Replace FILE atomically.
                    A refused file or one declaring unknown derivation rules is
                    not written; its findings go to stderr.

text output, one line per finding:
  SEVERITY CODE POINTER [(LINE:COLUMN)] MESSAGE        (diagnostics)
  SEVERITY CODE KIND POINTER [measure=ID] [event=ID]   (notices)
and for an accepted file the last line `canonical` or `not canonical`.
SEVERITY is error, warning or info; POINTER is a JSON pointer into FILE.

exit status:
  0   accepted with at most info notices (format: written)
  1   check: accepted with warnings
  2   refused, unreadable or unwritable file, or (format) unknown derivation rules
  64  usage error";

enum Command {
    Check { input: PathBuf, json: bool },
    Format { input: PathBuf, output: Output },
}

enum Output {
    Stdout,
    File(PathBuf),
    InPlace,
}

fn parse(args: &[OsString]) -> Result<Command, &'static str> {
    let [command, rest @ ..] = args else {
        return Err(USAGE);
    };
    match (command.to_str(), rest) {
        (Some("check"), [input]) => Ok(Command::Check {
            input: input.into(),
            json: false,
        }),
        (Some("check"), [input, flag]) if flag == "--json" => Ok(Command::Check {
            input: input.into(),
            json: true,
        }),
        (Some("check"), [flag, input]) if flag == "--json" => Ok(Command::Check {
            input: input.into(),
            json: true,
        }),
        (Some("format"), [input]) => Ok(Command::Format {
            input: input.into(),
            output: Output::Stdout,
        }),
        (Some("format"), [input, flag]) if flag == "--in-place" => Ok(Command::Format {
            input: input.into(),
            output: Output::InPlace,
        }),
        (Some("format"), [input, flag, output]) if flag == "-o" => Ok(Command::Format {
            input: input.into(),
            output: Output::File(output.into()),
        }),
        _ => Err(USAGE),
    }
}

fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    }
}

fn severity_exit(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 2,
        Severity::Warning => 1,
        Severity::Info => 0,
    }
}

/// The checked file, and whether its bytes are its canonical bytes.
fn read(path: &Path) -> Result<(Read, bool), Refusal> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take(MAX_DOCUMENT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| {
            Refusal::from(Diagnostic {
                origin: mujson_core::DiagnosticOrigin::File,
                code: FILE_IO,
                severity: Severity::Error,
                pointer: String::new(),
                message: format!("{}: {error}", path.display()),
                location: None,
            })
        })?;
    let read = mujson_core::read(&bytes)?;
    let canonical = mujson_core::write(&read.score) == bytes;
    Ok((read, canonical))
}

fn report(
    mut out: impl Write,
    json: bool,
    diagnostics: &[Diagnostic],
    notices: &[Notice],
    canonical: Option<bool>,
) -> io::Result<u8> {
    if json {
        let mut value = serde_json::json!({"diagnostics": diagnostics, "notices": notices});
        if let Some(canonical) = canonical {
            value["canonical"] = canonical.into();
        }
        serde_json::to_writer(&mut out, &value)?;
        writeln!(out)?;
    } else {
        for diagnostic in diagnostics {
            write!(
                out,
                "{} {} {}",
                severity_name(diagnostic.severity),
                diagnostic.code,
                diagnostic.pointer
            )?;
            if let Some((line, column)) = diagnostic.location {
                write!(out, " ({line}:{column})")?;
            }
            writeln!(out, " {}", diagnostic.message)?;
        }
        for notice in notices {
            write!(
                out,
                "{} {} {} {}",
                severity_name(notice.severity),
                notice.code,
                notice.kind,
                notice.pointer
            )?;
            if let Some(measure) = &notice.measure {
                write!(out, " measure={measure}")?;
            }
            if let Some(event) = &notice.event {
                write!(out, " event={event}")?;
            }
            writeln!(out)?;
        }
        match canonical {
            Some(true) => writeln!(out, "canonical")?,
            Some(false) => writeln!(out, "not canonical")?,
            None => {}
        }
    }
    out.flush()?;
    Ok(diagnostics
        .iter()
        .map(|row| row.severity)
        .chain(notices.iter().map(|row| row.severity))
        .map(severity_exit)
        .max()
        .unwrap_or(0))
}

fn format(command: Output, input: &Path) -> io::Result<u8> {
    let read = match read(input) {
        Ok((read, _)) => read,
        Err(refusal) => return report(io::stderr().lock(), false, &refusal.diagnostics, &[], None),
    };
    if let Some(notice) = read
        .notices
        .iter()
        .find(|notice| notice.code == mujson_core::codes::UNKNOWN_DERIVATION_RULES)
    {
        report(
            io::stderr().lock(),
            false,
            &[],
            std::slice::from_ref(notice),
            None,
        )?;
        return Ok(2);
    }
    let bytes = mujson_core::write(&read.score);
    match command {
        Output::Stdout => io::stdout().lock().write_all(&bytes)?,
        Output::File(path) => replace(&path, &bytes)?,
        Output::InPlace => replace(input, &bytes)?,
    }
    Ok(0)
}

fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let destination = match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_symlink() => path.canonicalize()?,
        _ => path.to_path_buf(),
    };
    let parent = destination.parent().unwrap_or_else(|| Path::new(""));
    let mut index = 0u32;
    let (temporary, mut file) = loop {
        let temporary = parent.join(format!(".mujson-check-{}-{index}", std::process::id()));
        match File::options()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                index = index.checked_add(1).ok_or(error)?;
            }
            Err(error) => return Err(error),
        }
    };
    let result = (|| {
        file.write_all(bytes)?;
        if let Ok(metadata) = std::fs::metadata(&destination) {
            file.set_permissions(metadata.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, &destination)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}

fn run(command: Command) -> io::Result<u8> {
    match command {
        Command::Check { input, json } => match read(&input) {
            Ok((read, canonical)) => {
                let out = io::stdout().lock();
                report(out, json, &[], &read.notices, Some(canonical))
            }
            Err(refusal) => report(io::stdout().lock(), json, &refusal.diagnostics, &[], None),
        },
        Command::Format { input, output } => format(output, &input),
    }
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
            eprintln!("error {FILE_IO} {error}");
            ExitCode::from(2)
        }
    }
}
