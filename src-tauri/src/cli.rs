//! Command line: `fileconv photo.png --to jpg`

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::core::{convert_file, Options};

const USAGE: &str = "\
Usage: fileconv <files>... --to <format> [--out <folder>]

  --to <format>    Format to convert to, such as jpg
  --out <folder>   Where to save (default: next to each original)
  --help           Show this help
  --version        Show the version

Originals are never changed, and existing files are never overwritten.";

// Printing must not crash the app when there's nowhere to print to.
macro_rules! say {
    ($stream:expr, $($arg:tt)*) => {{ let _ = writeln!($stream, $($arg)*); }};
}

struct Job {
    files: Vec<PathBuf>,
    to: String,
    out_dir: Option<PathBuf>,
}

enum Command {
    Convert(Job),
    Help,
    Version,
}

/// Exit codes: 0 all converted, 1 at least one file failed, 2 bad arguments.
pub fn run(args: Vec<OsString>) -> ExitCode {
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    let job = match parse(args) {
        Ok(Command::Convert(job)) => job,
        Ok(Command::Help) => {
            say!(out, "{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Command::Version) => {
            say!(out, "fileconv {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            say!(err, "{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let mut failed = false;
    for file in &job.files {
        match convert_file(file, &job.to, job.out_dir.as_deref(), &Options::default()) {
            Ok(saved) => say!(out, "{} -> {}", file.display(), saved.display()),
            Err(e) => {
                failed = true;
                say!(err, "{}: {e}", file.display());
            }
        }
    }
    ExitCode::from(u8::from(failed))
}

fn parse(args: Vec<OsString>) -> Result<Command, String> {
    let (mut files, mut to, mut out_dir) = (Vec::new(), None, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(Command::Help),
            Some("--version") => return Ok(Command::Version),
            Some("--to") => {
                let value = args.next().ok_or("--to needs a format")?;
                to = Some(value.to_string_lossy().into_owned());
            }
            Some("--out") => {
                let value = args.next().ok_or("--out needs a folder")?;
                out_dir = Some(PathBuf::from(value));
            }
            Some(option) if option.starts_with("--") => {
                return Err(format!("Unknown option: {option}"));
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }
    if files.is_empty() {
        return Err("No files given".to_string());
    }
    let to = to.ok_or("Choose a format with --to")?;
    Ok(Command::Convert(Job { files, to, out_dir }))
}
