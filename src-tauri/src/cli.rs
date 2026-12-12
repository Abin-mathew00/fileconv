//! Command line: `fileconv photo.png --to jpg`

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::core::{convert_batch, needs_pack, pack, targets_for, Options, Update};

const USAGE: &str = "\
Usage: fileconv <files>... --to <format> [--out <folder>]
       fileconv --get-media-pack

  --to <format>      Format to convert to, such as jpg
  --out <folder>     Where to save (default: next to each original)
  --get-media-pack   Download the free audio/video pack (needed once)
  --help             Show this help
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
    GetPack,
    Help,
    Version,
}

/// Exit codes: 0 all converted, 1 at least one file failed, 2 bad arguments.
pub fn run(args: Vec<OsString>) -> ExitCode {
    let (out, err) = (std::io::stdout(), std::io::stderr());
    let job = match parse(args) {
        Ok(Command::Convert(job)) => job,
        Ok(Command::GetPack) => return get_pack(),
        Ok(Command::Help) => {
            say!(out.lock(), "{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Command::Version) => {
            say!(out.lock(), "fileconv {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            say!(err.lock(), "{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let failed = AtomicBool::new(false);
    let never = AtomicBool::new(false);
    let files = &job.files;
    convert_batch(
        files,
        &job.to,
        job.out_dir.as_deref(),
        &Options::default(),
        &never,
        |update| match update {
            Update::Done { index, saved } => {
                say!(
                    out.lock(),
                    "{} -> {}",
                    files[index].display(),
                    saved.display()
                );
            }
            Update::Failed { index, error } => {
                failed.store(true, Ordering::Relaxed);
                say!(err.lock(), "{}: {error}", files[index].display());
            }
            Update::Started { .. } | Update::Progress { .. } | Update::Cancelled { .. } => {}
        },
    );
    let wanted_pack = files
        .iter()
        .any(|f| targets_for(f).is_ok_and(|(from, _)| needs_pack(&from)));
    if wanted_pack && pack::ffmpeg().is_none() {
        say!(
            err.lock(),
            "\nTo install the audio/video pack, run: fileconv --get-media-pack"
        );
    }
    ExitCode::from(u8::from(failed.into_inner()))
}

fn get_pack() -> ExitCode {
    let err = std::io::stderr();
    if let Some(path) = pack::ffmpeg() {
        say!(
            err.lock(),
            "The audio/video pack is already installed: {}",
            path.display()
        );
        return ExitCode::SUCCESS;
    }
    say!(
        err.lock(),
        "Downloading the audio/video pack ({:.0} MB)...",
        pack::DOWNLOAD_SIZE as f64 / 1e6
    );
    let last = std::sync::atomic::AtomicU64::new(0);
    let progress = |done: u64, total: u64| {
        let percent = done * 100 / total.max(1);
        if percent / 10 > last.swap(percent / 10, Ordering::Relaxed) {
            say!(err.lock(), "{percent}%");
        }
    };
    match pack::install(&progress, &AtomicBool::new(false)) {
        Ok(path) => {
            say!(err.lock(), "Installed: {}", path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            say!(err.lock(), "{}", crate::sentence(&error.to_string()));
            ExitCode::from(1)
        }
    }
}

fn parse(args: Vec<OsString>) -> Result<Command, String> {
    let (mut files, mut to, mut out_dir) = (Vec::new(), None, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(Command::Help),
            Some("--version") => return Ok(Command::Version),
            Some("--get-media-pack") => return Ok(Command::GetPack),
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
