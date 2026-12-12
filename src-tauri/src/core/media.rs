//! Audio and video, through the optional FFmpeg pack (see `pack.rs`).
//!
//! FFmpeg runs as a separate process, never linked in, so fileconv stays MIT
//! while the pack is LGPL.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::Duration;

use super::{pack, Converter, Error, Job};

pub struct MediaConverter;

const AUDIO_OUT: &[&str] = &["mp3", "wav", "flac", "ogg", "m4a"];
const VIDEO_OUT: &[&str] = &["mp4", "mkv", "webm", "avi", "gif"];
/// Read as well as the formats above.
const AUDIO_IN: &[&str] = &["aac", "opus", "wma", "aiff"];
const VIDEO_IN: &[&str] = &["mov", "wmv"];

impl Converter for MediaConverter {
    fn detect(&self, header: &[u8]) -> Option<&'static str> {
        let at =
            |offset: usize, bytes: &[u8]| header.get(offset..offset + bytes.len()) == Some(bytes);
        if at(0, b"RIFF") && at(8, b"WAVE") {
            Some("wav")
        } else if at(0, b"RIFF") && at(8, b"AVI ") {
            Some("avi")
        } else if at(0, b"fLaC") {
            Some("flac")
        } else if at(0, b"OggS") {
            Some("ogg")
        } else if at(0, b"ID3") {
            Some("mp3")
        } else if at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) {
            Some("aiff")
        } else if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
            // Matroska; WebM is the same container with a different DocType.
            if header.windows(4).any(|w| w == b"webm") {
                Some("webm")
            } else {
                Some("mkv")
            }
        } else if at(4, b"ftyp") {
            match header.get(8..12) {
                Some(b"M4A ") | Some(b"M4B ") => Some("m4a"),
                Some(b"qt  ") => Some("mov"),
                _ => Some("mp4"),
            }
        } else {
            // MP3 without tags and ASF (WMA/WMV) need the extension to tell
            // them apart from look-alikes, so fall back to it.
            None
        }
    }

    fn can_convert(&self, input: &str) -> Vec<&'static str> {
        let others = |list: &[&'static str]| list.iter().copied().filter(|&f| f != input).collect();
        if AUDIO_OUT.contains(&input) || AUDIO_IN.contains(&input) {
            others(AUDIO_OUT)
        } else if VIDEO_OUT[..4].contains(&input) || VIDEO_IN.contains(&input) {
            // Video can also become audio only.
            let mut targets: Vec<_> = others(VIDEO_OUT);
            targets.extend_from_slice(AUDIO_OUT);
            targets
        } else {
            Vec::new()
        }
    }

    fn convert(&self, input: &Path, output: &Path, job: &Job) -> Result<(), Error> {
        let ffmpeg = pack::ffmpeg().ok_or_else(|| {
            Error::Other(
                "audio and video need the free audio/video pack, which isn't installed yet"
                    .to_string(),
            )
        })?;
        let to = output
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let _slot = Slot::take(job)?;
        let info = probe(&ffmpeg, input)?;
        if VIDEO_OUT.contains(&to.as_str()) && !info.video {
            return Err(Error::Other("this file has no video".to_string()));
        }
        if AUDIO_OUT.contains(&to.as_str()) && !info.audio {
            return Err(Error::Other("this file has no sound".to_string()));
        }
        let mut args = vec!["-hide_banner", "-nostdin", "-nostats", "-y"];
        args.extend(["-progress", "pipe:1", "-loglevel", "error"]);
        let input_arg = file_arg(input);
        args.extend(["-i", &input_arg]);
        let bitrate = info.video_bitrate().to_string();
        args.extend(encoder_args(&to, &bitrate));
        let output_arg = file_arg(output);
        args.push(&output_arg);
        run(&ffmpeg, &args, info.seconds, job).map_err(|e| explain(e, &to))
    }
}

/// What `ffmpeg -i` says about a file.
struct Info {
    seconds: Option<f64>,
    audio: bool,
    video: bool,
    width: u32,
    height: u32,
    fps: f64,
}

impl Info {
    /// A bit rate for H.264 that looks good without being wasteful: about
    /// 0.1 bit per pixel per frame, so 1080p at 30 fps gets about 6 Mbit/s.
    fn video_bitrate(&self) -> u32 {
        let pixels = f64::from(self.width.max(16)) * f64::from(self.height.max(16));
        let fps = if self.fps > 0.0 {
            self.fps.min(120.0)
        } else {
            30.0
        };
        ((pixels * fps * 0.1) as u32).clamp(300_000, 40_000_000)
    }
}

/// Settings for each output format. FFmpeg is told the container with `-f`
/// because the temporary output file's name doesn't say.
fn encoder_args<'a>(to: &str, video_bitrate: &'a str) -> Vec<&'a str> {
    // Drop subtitles and data streams: most targets can't hold them.
    let mut args = vec!["-sn", "-dn"];
    let even = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
    args.extend(match to {
        "mp3" => vec!["-vn", "-c:a", "libmp3lame", "-q:a", "2", "-f", "mp3"],
        "wav" => vec!["-vn", "-c:a", "pcm_s16le", "-f", "wav"],
        "flac" => vec!["-vn", "-c:a", "flac", "-f", "flac"],
        "ogg" => vec!["-vn", "-c:a", "libvorbis", "-q:a", "5", "-f", "ogg"],
        // Windows' own AAC encoder takes 44.1 or 48 kHz stereo.
        "m4a" => vec!["-vn", "-c:a", "aac_mf", "-b:a", "192k", "-ar", "48000", "-ac", "2", "-f", "ipod"],
        "mp4" | "mkv" => {
            let mut v = vec!["-vf", even, "-c:v", "h264_mf", "-profile:v", "100", "-pix_fmt", "nv12", "-b:v", video_bitrate];
            v.extend(["-c:a", "aac_mf", "-b:a", "192k", "-ar", "48000", "-ac", "2"]);
            v.extend(if to == "mp4" { ["-movflags", "+faststart", "-f", "mp4"].as_slice() } else { ["-f", "matroska"].as_slice() });
            v
        }
        "webm" => vec![
            "-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-deadline", "good", "-cpu-used", "4",
            "-row-mt", "1", "-c:a", "libopus", "-b:a", "128k", "-f", "webm",
        ],
        "avi" => vec![
            "-c:v", "mpeg4", "-q:v", "3", "-vtag", "XVID", "-c:a", "libmp3lame", "-q:a", "4",
            "-f", "avi",
        ],
        // At most 480 px wide and 12 frames a second, with a palette made for
        // this clip: GIFs get big quickly.
        "gif" => vec![
            "-an", "-vf",
            "fps=12,scale='min(480,iw)':-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse",
            "-f", "gif",
        ],
        _ => unreachable!("can_convert offers no other formats"),
    });
    args
}

/// `file:` stops FFmpeg reading a name like `-x.mp3` as an option, or
/// `pipe:1` as anything but a file.
fn file_arg(path: &Path) -> String {
    format!("file:{}", path.display())
}

fn command(ffmpeg: &Path) -> Command {
    let mut command = Command::new(ffmpeg);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn probe(ffmpeg: &Path, input: &Path) -> Result<Info, Error> {
    let output = command(ffmpeg)
        .args(["-hide_banner", "-i", &file_arg(input)])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| Error::Other(format!("can't start the audio/video pack: {e}")))?;
    let text = String::from_utf8_lossy(&output.stderr);
    if text.contains("Invalid data found") || !text.contains("Stream #") {
        return Err(Error::Damaged);
    }
    let mut info = Info {
        seconds: None,
        audio: false,
        video: false,
        width: 0,
        height: 0,
        fps: 0.0,
    };
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            info.seconds = parse_time(rest.split(',').next().unwrap_or(""));
        } else if line.starts_with("Stream #") && line.contains(": Audio: ") {
            info.audio = true;
        } else if line.starts_with("Stream #") && line.contains(": Video: ") {
            // Cover art in music files shows up as a still "video" stream.
            if line.contains("(attached pic)") || info.video {
                continue;
            }
            info.video = true;
            for part in line.split([',', ' ']) {
                if let Some((w, h)) = part.split_once('x') {
                    if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) {
                        (info.width, info.height) = (w, h);
                    }
                }
            }
            if let Some(fps) = line.split(", ").find_map(|p| p.strip_suffix(" fps")) {
                info.fps = fps.parse().unwrap_or(0.0);
            }
        }
    }
    Ok(info)
}

/// "01:02:03.45" as seconds.
fn parse_time(text: &str) -> Option<f64> {
    let mut seconds = 0.0;
    for part in text.trim().split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(seconds).filter(|&s| s > 0.0)
}

/// Run FFmpeg, turning its `-progress` output into progress reports and
/// stopping it if the user cancels. Returns FFmpeg's error text on failure.
fn run(ffmpeg: &Path, args: &[&str], seconds: Option<f64>, job: &Job) -> Result<(), RunError> {
    let mut child = command(ffmpeg)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RunError::Failed(format!("can't start the audio/video pack: {e}")))?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let progress = thread::scope(|scope| {
        scope.spawn(|| {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let micros = line
                    .strip_prefix("out_time_us=")
                    .and_then(|v| v.parse::<f64>().ok());
                if let (Some(micros), Some(total)) = (micros, seconds) {
                    job.progress((micros / 1e6 / total) as f32);
                }
            }
        });
        wait(&mut child, job)
    });
    let errors = errors.join().unwrap_or_default();
    match progress {
        Ok(true) => Ok(()),
        Ok(false) => Err(RunError::Failed(errors)),
        Err(e) => Err(e),
    }
}

/// Wait for FFmpeg to finish, killing it if the user cancels.
fn wait(child: &mut Child, job: &Job) -> Result<bool, RunError> {
    loop {
        if job.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(RunError::Failed(e.to_string())),
        }
    }
}

enum RunError {
    Cancelled,
    Failed(String),
}

/// Turn FFmpeg's error text into something a person can act on.
fn explain(error: RunError, to: &str) -> Error {
    let text = match error {
        RunError::Cancelled => return Error::Cancelled,
        RunError::Failed(text) => text,
    };
    let lower = text.to_lowercase();
    if lower.contains("_mf") || lower.contains("mft") || lower.contains("media foundation") {
        return Error::Other(format!(
            "{} needs Windows' Media Foundation, which this PC is missing; on Windows \"N\" editions, install the free Media Feature Pack",
            to.to_uppercase()
        ));
    }
    if lower.contains("invalid data found") || lower.contains("error while decoding") {
        return Error::Damaged;
    }
    if lower.contains("no space left") {
        return Error::Other("can't save the result: the disk is full".to_string());
    }
    let last = text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("unknown error");
    Error::Other(format!("the audio/video pack failed: {last}"))
}

/// FFmpeg already uses every core for one file, so running one per core
/// would only fight over memory. Allow two at a time.
struct Slot;

static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();
const MAX_RUNNING: usize = 2;

impl Slot {
    fn take(job: &Job) -> Result<Slot, Error> {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        while *running >= MAX_RUNNING {
            if job.cancelled() {
                return Err(Error::Cancelled);
            }
            running = FREED
                .wait_timeout(running, Duration::from_millis(100))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        *running += 1;
        Ok(Slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        FREED.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_containers_from_content() {
        let c = MediaConverter;
        assert_eq!(c.detect(b"RIFF\0\0\0\0WAVEfmt "), Some("wav"));
        assert_eq!(c.detect(b"RIFF\0\0\0\0AVI LIST"), Some("avi"));
        assert_eq!(c.detect(b"RIFF\0\0\0\0WEBPVP8 "), None, "WebP is an image");
        assert_eq!(c.detect(b"\0\0\0\x20ftypM4A \0\0\0\0"), Some("m4a"));
        assert_eq!(c.detect(b"\0\0\0\x20ftypisom\0\0\0\0"), Some("mp4"));
        assert_eq!(
            c.detect(b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\x82\x84webm"),
            Some("webm")
        );
        assert_eq!(
            c.detect(b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\x82\x88matroska"),
            Some("mkv")
        );
        assert_eq!(c.detect(b"ID3\x04\0"), Some("mp3"));
    }

    #[test]
    fn video_can_become_audio_but_not_the_reverse() {
        let c = MediaConverter;
        assert_eq!(c.can_convert("mp3"), ["wav", "flac", "ogg", "m4a"]);
        assert_eq!(
            c.can_convert("mov"),
            ["mp4", "mkv", "webm", "avi", "gif", "mp3", "wav", "flac", "ogg", "m4a"]
        );
        assert_eq!(c.can_convert("mkv")[..4], ["mp4", "webm", "avi", "gif"]);
        assert!(c.can_convert("png").is_empty());
    }

    /// The pack's FFmpeg, or None to skip. CI sets FILECONV_REQUIRE_FFMPEG so
    /// these tests can't be skipped there by accident.
    fn ffmpeg_or_skip() -> Option<std::path::PathBuf> {
        let found = pack::ffmpeg();
        if found.is_none() {
            assert!(
                std::env::var_os("FILECONV_REQUIRE_FFMPEG").is_none(),
                "FFmpeg is required but FILECONV_FFMPEG doesn't point at it"
            );
            eprintln!("skipped: set FILECONV_FFMPEG to the pack's ffmpeg.exe to run this");
        }
        found
    }

    fn samples() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/samples")
    }

    #[test]
    fn converts_to_every_format() {
        let Some(ffmpeg) = ffmpeg_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        for (sample, video) in [("sample.mp4", true), ("sample.mp3", false)] {
            let input = samples().join(sample);
            let from = sample.rsplit('.').next().unwrap();
            for to in MediaConverter.can_convert(from) {
                let output = dir.path().join(format!("{from}-to.{to}"));
                MediaConverter
                    .convert(&input, &output, &Job::none())
                    .unwrap_or_else(|e| panic!("{sample} to {to}: {e}"));
                let info = probe(&ffmpeg, &output).unwrap();
                let wants_video = VIDEO_OUT.contains(&to);
                assert_eq!(info.video, wants_video && video, "{sample} to {to}: video");
                assert_eq!(
                    info.audio,
                    !wants_video || to != "gif",
                    "{sample} to {to}: audio"
                );
                let seconds = info.seconds.unwrap_or(0.0);
                assert!(
                    (0.8..1.5).contains(&seconds),
                    "{sample} to {to}: {seconds} s"
                );
            }
        }
    }

    #[test]
    fn reports_progress_and_stops_when_cancelled() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Mutex;
        if ffmpeg_or_skip().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let input = samples().join("sample.mp4");
        let seen = Mutex::new(Vec::new());
        let record = |f: f32| seen.lock().unwrap().push(f);
        let never = AtomicBool::new(false);
        let job = Job {
            options: &super::super::Options::DEFAULT,
            cancel: &never,
            progress: &record,
        };
        MediaConverter
            .convert(&input, &dir.path().join("a.webm"), &job)
            .unwrap();
        let seen = seen.into_inner().unwrap();
        assert!(!seen.is_empty(), "progress was reported");
        assert!(seen.iter().all(|f| (0.0..=1.0).contains(f)));

        let cancel = AtomicBool::new(true);
        let job = Job {
            cancel: &cancel,
            ..Job::none()
        };
        let result = MediaConverter.convert(&input, &dir.path().join("b.webm"), &job);
        assert!(matches!(result, Err(Error::Cancelled)), "cancelled");
        assert!(cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn explains_damaged_and_soundless_files() {
        if ffmpeg_or_skip().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let damaged = dir.path().join("damaged.mp4");
        let mut bytes = std::fs::read(samples().join("sample.mp4")).unwrap();
        bytes.truncate(40);
        std::fs::write(&damaged, bytes).unwrap();
        let result = MediaConverter.convert(&damaged, &dir.path().join("o.mp3"), &Job::none());
        assert!(matches!(result, Err(Error::Damaged)), "{:?}", result.err());

        let silent = samples().join("silent.mp4");
        let result = MediaConverter.convert(&silent, &dir.path().join("o.mp3"), &Job::none());
        assert_eq!(result.unwrap_err().to_string(), "this file has no sound");
    }

    #[test]
    fn reads_ffmpeg_times() {
        assert_eq!(parse_time("00:01:02.50"), Some(62.5));
        assert_eq!(parse_time("N/A"), None);
    }
}
