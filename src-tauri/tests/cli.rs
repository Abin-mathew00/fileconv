//! End-to-end tests that run the real program.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use image::{GenericImageView, ImageFormat};
use tempfile::TempDir;

fn fileconv(args: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fileconv"))
        .args(args)
        .output()
        .unwrap()
}

fn to_jpg(file: &Path) -> Output {
    fileconv(&[file, Path::new("--to"), Path::new("jpg")])
}

/// Copy a sample into a fresh folder under the given name.
fn sample(name: &str, as_name: &str) -> (TempDir, PathBuf) {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/samples");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(as_name);
    fs::copy(samples.join(name), &file).unwrap();
    (dir, file)
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn converts_png_to_jpg_on_white_and_keeps_the_original() {
    let (dir, file) = sample("sample.png", "photo.png");
    let before = fs::read(&file).unwrap();

    let output = to_jpg(&file);

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(names(dir.path()), ["photo.jpg", "photo.png"]);

    let data = fs::read(dir.path().join("photo.jpg")).unwrap();
    assert_eq!(image::guess_format(&data).unwrap(), ImageFormat::Jpeg);
    let picture = image::load_from_memory(&data).unwrap();
    assert_eq!(picture.dimensions(), (32, 16));
    // Left half is solid red, right half is fully transparent black.
    let [r, g, b, _] = picture.get_pixel(4, 8).0;
    assert!(r > 240 && g < 15 && b < 15, "red was {r},{g},{b}");
    let [r, g, b, _] = picture.get_pixel(28, 8).0;
    assert!(r > 240 && g > 240 && b > 240, "white was {r},{g},{b}");
}

#[test]
fn never_overwrites() {
    let (dir, file) = sample("sample.png", "photo.png");
    fs::write(dir.path().join("photo.jpg"), "mine").unwrap();

    assert!(to_jpg(&file).status.success());
    assert!(to_jpg(&file).status.success());

    assert_eq!(fs::read(dir.path().join("photo.jpg")).unwrap(), b"mine");
    assert_eq!(
        names(dir.path()),
        ["photo (1).jpg", "photo (2).jpg", "photo.jpg", "photo.png"]
    );
}

#[test]
fn handles_non_english_names() {
    let (dir, file) = sample("sample.png", "写真 фото é.png");
    assert!(to_jpg(&file).status.success());
    assert!(dir.path().join("写真 фото é.jpg").exists());
}

#[test]
fn trusts_content_over_extension() {
    let (dir, file) = sample("sample.png", "actually-a-png.txt");
    let output = to_jpg(&file);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(dir.path().join("actually-a-png.jpg").exists());
}

#[test]
fn reports_a_damaged_file_and_carries_on() {
    let (dir, good) = sample("sample.png", "good.png");
    let bad = dir.path().join("bad.png");
    let data = fs::read(&good).unwrap();
    fs::write(&bad, &data[..data.len() / 2]).unwrap();

    let output = fileconv(&[&bad, &good, Path::new("--to"), Path::new("jpg")]);

    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(
        message.contains("bad.png: the file is damaged"),
        "{message}"
    );
    // The good file still converted, and no temporary file was left behind.
    assert_eq!(names(dir.path()), ["bad.png", "good.jpg", "good.png"]);
}

#[test]
fn reports_unsupported_and_missing_files() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.txt");
    fs::write(&text, "hello").unwrap();
    assert!(stderr(&to_jpg(&text)).contains("can't convert TXT to JPG"));

    let missing = to_jpg(&dir.path().join("missing.png"));
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("not found"));
}

#[cfg(windows)]
#[test]
fn reports_a_file_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, file) = sample("sample.png", "photo.png");
    let _lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    assert!(stderr(&to_jpg(&file)).contains("open in another program"));
}

#[test]
fn saves_to_the_chosen_folder() {
    let (dir, file) = sample("sample.png", "photo.png");
    let out = tempfile::tempdir().unwrap();
    let output = fileconv(&[
        &file,
        Path::new("--to"),
        Path::new("JPEG"),
        Path::new("--out"),
        out.path(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(names(out.path()), ["photo.jpg"]);
    assert_eq!(names(dir.path()), ["photo.png"]);
}

#[test]
fn rejects_bad_arguments() {
    let output = fileconv(&[Path::new("photo.png")]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--to"));
}

#[test]
fn same_names_from_different_folders_both_survive() {
    let (a, first) = sample("sample.png", "photo.png");
    let (b, second) = sample("sample.png", "photo.png");
    let out = tempfile::tempdir().unwrap();
    let output = fileconv(&[
        &first,
        &second,
        Path::new("--to"),
        Path::new("webp"),
        Path::new("--out"),
        out.path(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(names(out.path()), ["photo (1).webp", "photo.webp"]);
    drop((a, b));
}

#[cfg(windows)]
#[test]
fn converts_markdown_to_pdf_and_html() {
    let (dir, file) = sample("sample.md", "notes.md");
    for format in ["pdf", "html"] {
        let output = fileconv(&[&file, Path::new("--to"), Path::new(format)]);
        assert!(output.status.success(), "{}", stderr(&output));
    }
    let pdf = fs::read(dir.path().join("notes.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(names(dir.path()), ["notes.html", "notes.md", "notes.pdf"]);
}

/// Needs the audio/video pack: set FILECONV_FFMPEG to its ffmpeg.exe.
#[test]
fn converts_audio_when_the_pack_is_there() {
    if std::env::var_os("FILECONV_FFMPEG").is_none() {
        assert!(std::env::var_os("FILECONV_REQUIRE_FFMPEG").is_none());
        eprintln!("skipped: FILECONV_FFMPEG isn't set");
        return;
    }
    let (dir, input) = sample("sample.mp3", "песня.mp3");
    let output = fileconv(&[&input, Path::new("--to"), Path::new("wav")]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let wav = fs::read(dir.path().join("песня.wav")).unwrap();
    assert_eq!(&wav[8..12], b"WAVE");
}

#[test]
fn says_how_to_get_the_pack() {
    let (dir, input) = sample("sample.mp3", "song.mp3");
    let output = Command::new(env!("CARGO_BIN_EXE_fileconv"))
        .arg(&input)
        .args(["--to", "wav"])
        .env("FILECONV_FFMPEG", dir.path().join("missing.exe"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("isn't installed yet"), "{stderr}");
    assert!(stderr.contains("fileconv --get-media-pack"), "{stderr}");
}
