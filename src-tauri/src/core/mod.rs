//! Conversion logic. Nothing in here knows about the window or the command line.

mod error;
mod image;

use std::ffi::OsStr;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

pub use error::Error;

/// Settings a converter may use. Converters ignore the ones that don't apply.
pub struct Options {
    /// 1 (smallest) to 100 (best).
    pub jpg_quality: u8,
    /// 0 (smallest) to 100 (best). Only used for photos; graphics stay lossless.
    pub webp_quality: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            jpg_quality: 90,
            webp_quality: 90.0,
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
    fn convert(&self, input: &Path, output: &Path, options: &Options) -> Result<(), Error>;
}

/// Every available converter. Register new ones here.
static CONVERTERS: &[&dyn Converter] = &[&image::ImageConverter];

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
    options: &Options,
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
    catch_unwind(AssertUnwindSafe(|| {
        converter.convert(input, &temp, options)
    }))
    .unwrap_or(Err(Error::Damaged))?;

    let stem = input.file_stem().unwrap_or(OsStr::new("converted"));
    save_without_overwriting(temp, dir, stem, &to)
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
    fn unknown_files_have_no_targets() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("notes.TXT");
        std::fs::write(&text, "hello").unwrap();
        assert_eq!(targets_for(&text).unwrap(), ("txt".to_string(), vec![]));
        assert!(targets_for(dir.path()).is_err());
    }
}
