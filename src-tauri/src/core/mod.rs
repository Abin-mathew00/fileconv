//! Conversion logic. Nothing in here knows about the window or the command line.

mod document;
mod error;
mod image;
mod media;
pub mod pack;
mod pdf;

use std::ffi::OsStr;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

pub use error::Error;

/// Settings a converter may use. Converters ignore the ones that don't apply.
pub struct Options {
    /// 1 (smallest) to 100 (best).
    pub jpg_quality: u8,
    /// 0 (smallest) to 100 (best). Only used for photos; graphics stay lossless.
    pub webp_quality: f32,
}

impl Options {
    pub const DEFAULT: Options = Options {
        jpg_quality: 90,
        webp_quality: 90.0,
    };
}

impl Default for Options {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One file's conversion: its settings, plus a way to report progress and to
/// notice the Cancel button. Quick converters can ignore all but `options`.
pub struct Job<'a> {
    pub options: &'a Options,
    cancel: &'a AtomicBool,
    progress: &'a (dyn Fn(f32) + Sync),
}

impl Job<'_> {
    /// True once the user has asked to stop. Long conversions should check
    /// this and return [`Error::Cancelled`].
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Report how far along the file is, from 0.0 to 1.0.
    pub fn progress(&self, fraction: f32) {
        (self.progress)(fraction.clamp(0.0, 1.0));
    }
}

#[cfg(test)]
impl Job<'static> {
    /// Default settings, no progress reports and no way to cancel.
    pub fn none() -> Self {
        static NEVER: AtomicBool = AtomicBool::new(false);
        fn ignore(_: f32) {}
        Job {
            options: &Options::DEFAULT,
            cancel: &NEVER,
            progress: &ignore,
        }
    }
}

/// One category of formats. Formats are lower-case extensions without a dot.
pub trait Converter: Sync {
    /// Recognise a file from its first bytes, whatever its extension says.
    fn detect(&self, header: &[u8]) -> Option<&'static str>;

    /// The formats `input` can be turned into; empty if it isn't supported.
    fn can_convert(&self, input: &str) -> Vec<&'static str>;

    /// Read `input` and write the result to `output`, whose extension is the
    /// target format. `output` is a temporary file, so it's fine to fail midway.
    fn convert(&self, input: &Path, output: &Path, job: &Job) -> Result<(), Error>;
}

/// Every available converter. Register new ones here.
static CONVERTERS: &[&dyn Converter] = &[
    &image::ImageConverter,
    &document::DocumentConverter,
    &media::MediaConverter,
];

/// True for formats that need the optional audio/video pack.
pub fn needs_pack(format: &str) -> bool {
    !media::MediaConverter.can_convert(format).is_empty()
}

/// Work out what `input` is and which formats it can be converted to.
pub fn targets_for(input: &Path) -> Result<(String, Vec<&'static str>), Error> {
    if input.is_dir() {
        return Err(Error::Other("folders can't be converted yet".to_string()));
    }
    let from = detect_format(input)?;
    let targets = CONVERTERS
        .iter()
        .flat_map(|c| c.can_convert(&from))
        .collect();
    Ok((from, targets))
}

/// Convert one file and return the path of the new file.
///
/// The result goes in `out_dir`, or next to the source if that is `None`.
/// Existing files are never overwritten: a ` (1)`, ` (2)`... suffix is added.
pub fn convert_file(
    input: &Path,
    to: &str,
    out_dir: Option<&Path>,
    job: &Job,
) -> Result<PathBuf, Error> {
    let to = normalise(to);
    let from = detect_format(input)?;
    let converter = CONVERTERS
        .iter()
        .find(|c| c.can_convert(&from).contains(&to.as_str()))
        .ok_or_else(|| Error::Unsupported {
            from,
            to: to.clone(),
        })?;

    let dir = match out_dir {
        Some(dir) => dir,
        None => match input.parent() {
            Some(parent) if parent != Path::new("") => parent,
            _ => Path::new("."),
        },
    };
    // Deleted automatically unless it is successfully renamed below.
    let temp = tempfile::Builder::new()
        .prefix(".fileconv-")
        .suffix(&format!(".{to}"))
        .tempfile_in(dir)
        .map_err(Error::Write)?
        .into_temp_path();

    // Decoders handle untrusted files, so treat a panic as one failed file.
    catch_unwind(AssertUnwindSafe(|| converter.convert(input, &temp, job)))
        .unwrap_or(Err(Error::Damaged))?;

    let stem = input.file_stem().unwrap_or(OsStr::new("converted"));
    save_without_overwriting(temp, dir, stem, &to)
}

/// What happened to one file of a batch. `index` is its position in the list.
pub enum Update {
    Started {
        index: usize,
    },
    /// How far along a long conversion is, from 0.0 to 1.0. Quick ones skip it.
    Progress {
        index: usize,
        fraction: f32,
    },
    Done {
        index: usize,
        saved: PathBuf,
    },
    Failed {
        index: usize,
        error: Error,
    },
    Cancelled {
        index: usize,
    },
}

/// Convert many files in parallel, reporting each step through `report`.
///
/// Uses one thread per CPU core but one, so the computer stays responsive.
/// Once `cancel` is set, files not started yet are reported as cancelled.
/// Quick conversions already under way finish; long ones (audio and video)
/// stop. Every file gets exactly one final update.
pub fn convert_batch(
    files: &[PathBuf],
    to: &str,
    out_dir: Option<&Path>,
    options: &Options,
    cancel: &AtomicBool,
    report: impl Fn(Update) + Sync,
) {
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    let workers = (cores - 1).clamp(1, files.len().max(1));
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(file) = files.get(index) else { break };
                if cancel.load(Ordering::Relaxed) {
                    report(Update::Cancelled { index });
                    continue;
                }
                report(Update::Started { index });
                let progress = |fraction| report(Update::Progress { index, fraction });
                let job = Job {
                    options,
                    cancel,
                    progress: &progress,
                };
                report(match convert_file(file, to, out_dir, &job) {
                    Ok(saved) => Update::Done { index, saved },
                    Err(Error::Cancelled) => Update::Cancelled { index },
                    Err(error) => Update::Failed { index, error },
                });
            });
        }
    });
}

fn save_without_overwriting(
    mut temp: tempfile::TempPath,
    dir: &Path,
    stem: &OsStr,
    extension: &str,
) -> Result<PathBuf, Error> {
    let mut attempt = 0;
    loop {
        let mut name = stem.to_os_string();
        if attempt > 0 {
            name.push(format!(" ({attempt})"));
        }
        name.push(format!(".{extension}"));
        let target = dir.join(name);

        // Fails if the target exists, so there's no gap between check and rename.
        match temp.persist_noclobber(&target) {
            Ok(()) => return Ok(target),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {
                temp = e.path;
                attempt += 1;
            }
            Err(e) => return Err(Error::Write(e.error)),
        }
    }
}

/// Work out a file's format from its content, falling back to its extension.
fn detect_format(path: &Path) -> Result<String, Error> {
    let mut header = Vec::new();
    File::open(path)
        .and_then(|file| file.take(64).read_to_end(&mut header))
        .map_err(Error::Read)?;

    if let Some(format) = CONVERTERS.iter().find_map(|c| c.detect(&header)) {
        return Ok(format.to_string());
    }
    let extension = path.extension().unwrap_or_default();
    Ok(normalise(&extension.to_string_lossy()))
}

fn normalise(format: &str) -> String {
    let format = format.trim_start_matches('.').to_lowercase();
    match format.as_str() {
        "jpeg" => "jpg".to_string(),
        "tif" => "tiff".to_string(),
        "htm" => "html".to_string(),
        "markdown" => "md".to_string(),
        _ => format,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/samples")
    }

    #[test]
    fn lists_targets_from_content() {
        let (from, targets) = targets_for(&samples().join("sample.png")).unwrap();
        assert_eq!(from, "png");
        assert_eq!(targets, ["jpg", "webp", "bmp", "gif", "tiff", "ico"]);
    }

    #[test]
    fn batch_reports_every_file_once_and_stops_on_cancel() {
        use std::sync::Mutex;

        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = (0..20)
            .map(|i| {
                let file = dir.path().join(format!("{i}.png"));
                std::fs::copy(samples().join("sample.png"), &file).unwrap();
                file
            })
            .collect();
        let cancel = AtomicBool::new(false);
        let (done, cancelled, started) = (
            Mutex::new(Vec::new()),
            Mutex::new(Vec::new()),
            AtomicUsize::new(0),
        );

        convert_batch(
            &files,
            "jpg",
            None,
            &Options::default(),
            &cancel,
            |update| match update {
                Update::Started { .. } => {
                    // Cancel once a few files are under way.
                    if started.fetch_add(1, Ordering::SeqCst) == 2 {
                        cancel.store(true, Ordering::SeqCst);
                    }
                }
                Update::Progress { .. } => {}
                Update::Done { index, .. } => done.lock().unwrap().push(index),
                Update::Cancelled { index } => cancelled.lock().unwrap().push(index),
                Update::Failed { error, .. } => panic!("{error}"),
            },
        );

        let (done, cancelled) = (done.into_inner().unwrap(), cancelled.into_inner().unwrap());
        let mut all: Vec<_> = done.iter().chain(&cancelled).copied().collect();
        all.sort();
        assert_eq!(all, (0..20).collect::<Vec<_>>(), "each file reported once");
        assert!(!cancelled.is_empty(), "cancel stopped the rest");
        assert_eq!(done.len(), started.into_inner(), "started files finished");
        for index in done {
            assert!(dir.path().join(format!("{index}.jpg")).exists());
        }
    }

    #[test]
    fn unknown_files_have_no_targets() {
        let dir = tempfile::tempdir().unwrap();
        let unknown = dir.path().join("notes.XYZ");
        std::fs::write(&unknown, "hello").unwrap();
        assert_eq!(targets_for(&unknown).unwrap(), ("xyz".to_string(), vec![]));
        assert!(targets_for(dir.path()).is_err());
    }
}
