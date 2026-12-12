# Contributing to fileconv

Thanks for helping! fileconv aims to stay small, fast and fully offline, so the
bar for new dependencies is high and the bar for new formats is low.

## Getting set up

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the
Visual Studio Build Tools with the "Desktop development with C++" workload.

    npm install
    npm run tauri dev           # run the app with live reload
    cd src-tauri && cargo test  # run the tests (run `npm run build` once first)

Audio/video tests are skipped unless `FILECONV_FFMPEG` points at the pack's
`ffmpeg.exe` (download `ffmpeg.exe.gz` from the
[ffmpeg-pack-1 release](https://github.com/Abin-mathew00/fileconv/releases/tag/ffmpeg-pack-1)
and decompress it, or run `fileconv --get-media-pack` and use
`%LOCALAPPDATA%\fileconv\ffmpeg-pack-1\ffmpeg.exe`).

## How the code is laid out

| Path | What it does |
|---|---|
| `src/` | The window: one HTML page and a little TypeScript, no framework |
| `src-tauri/src/main.rs` | Starts the window, or the command line if given arguments |
| `src-tauri/src/cli.rs` | The command line |
| `src-tauri/src/core/mod.rs` | The `Converter` trait, the list of converters, batches |
| `src-tauri/src/core/image.rs` | Images |
| `src-tauri/src/core/document.rs`, `pdf.rs` | Text, Markdown and HTML, and printing to PDF |
| `src-tauri/src/core/media.rs`, `pack.rs` | Audio and video through the optional FFmpeg pack |
| `tests/samples/` | Tiny sample files used by the tests |
| `ffmpeg-pack/` | How the audio/video pack is built |

Nothing in `core` knows about the window or the command line, so both get every
format for free.

## Adding a format

1. If an existing converter handles similar files, add the format to it.
   Otherwise create `src-tauri/src/core/yourformat.rs` with a type that
   implements `Converter`:

   ```rust
   pub struct YourConverter;

   impl Converter for YourConverter {
       /// Recognise the file from its first 64 bytes; None to fall back to the extension.
       fn detect(&self, header: &[u8]) -> Option<&'static str> { ... }
       /// What this format can become. Formats are lower-case extensions.
       fn can_convert(&self, input: &str) -> Vec<&'static str> { ... }
       /// Write the result to `output`, a temporary file that is only kept on success.
       fn convert(&self, input: &Path, output: &Path, job: &Job) -> Result<(), Error> { ... }
   }
   ```

2. Register it in `CONVERTERS` in `core/mod.rs`.
3. Add a tiny sample to `tests/samples/` (a few KB at most) and a unit test that
   converts it and checks the result, not just that a file appeared.
4. Add the format to the README.

Things the core already does for you, so converters don't have to: picking the
output name, never overwriting (` (1)`, ` (2)`...), writing to a temporary file
and renaming it on success, running files in parallel, and turning a panic into
"the file is damaged". Long conversions should call `job.progress(fraction)` and
return `Error::Cancelled` when `job.cancelled()` turns true.

Error messages are shown to people as they are: say what went wrong in plain
words, starting lower-case (the window capitalises them), for example "this file
has no sound".

## Dependencies and licences

fileconv is MIT-licensed. Dependencies must be permissive (MIT, Apache-2.0, BSD,
ISC, Zlib and similar). `python scripts/licenses.py --check` runs in CI and
fails on anything else. If you add or update a dependency, run
`python scripts/licenses.py` and commit the updated `THIRD_PARTY_LICENSES.md`.

Please open an issue before adding a dependency over about 1 MB: the whole app
is meant to stay under 15 MB, and CI fails if it grows past that.

Don't copy code from other converters unless their licence allows it in an MIT
project. In particular, [FileConverter](https://github.com/Tichau/FileConverter)
is GPL-3.0, so its code can't be used here (its ideas are fine).

## Before you open a pull request

CI runs these on Windows; please run them first:

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    python scripts/licenses.py --check

Keep each commit to one logical change with a clear message.
