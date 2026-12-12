# fileconv

A small, offline file converter for Windows. Early development. Drop files on
the window (or use Add files…), pick a format and click Convert.

## Supported formats

Images: PNG, JPG, WEBP, BMP, GIF, TIFF and ICO, each to any of the others.

- WEBP from a photo (JPG) is lossy at quality 90; from other formats it is
  lossless, so graphics and screenshots stay sharp.
- JPG and BMP have no transparency, so transparent areas become white.
- ICO files get several sizes (16 px up to 256 px) to suit the picture.
- Animated GIF and WEBP files are converted using their first frame.

Documents: TXT, MD (Markdown) and HTML to PDF, and MD to HTML.

- PDFs are made with the Microsoft Edge WebView2 runtime that comes with
  Windows, on Letter or A4 paper depending on your Windows region.
- Converting never goes online: scripts in HTML files don't run, and pictures
  or styles from the internet are left out. Local pictures are included.
- Markdown supports tables, task lists, footnotes and strikethrough.

Audio: MP3, WAV, FLAC, OGG and M4A, each to any of the others (also reads AAC,
OPUS, WMA and AIFF). Video: MP4, MKV, WEBM and AVI, each to any of the others or
to GIF, or to any audio format to keep just the sound (also reads MOV and WMV).

- Audio and video need the free audio/video pack, a small build of
  [FFmpeg](https://ffmpeg.org) made for fileconv (a 9 MB download). The app
  offers to download it the first time you add an audio or video file, from
  this project's GitHub releases, and checks its SHA-256 before using it. From
  the command line: `fileconv --get-media-pack`.
- MP4, MKV and M4A use Windows' own H.264 and AAC encoders (Media Foundation).
  Windows "N" editions need the free Media Feature Pack for those three.
- WEBM uses VP9 and Opus, AVI uses MPEG-4 and MP3, OGG uses Vorbis.
- GIFs are at most 480 px wide at 12 frames a second, to keep them small.
- Subtitles aren't carried over.

## Command line

    fileconv photo.png --to jpg
    fileconv a.png b.png --to jpg --out C:\Converted

Originals are never changed and existing files are never overwritten. The exit
code is 0 if everything converted, 1 if any file failed and 2 for bad arguments.

`fileconv.exe` is a windowed app, so PowerShell doesn't wait for it to finish.
In scripts that need the exit code, pipe the output: `fileconv ... | Out-Host`.

## Build from source

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the
Visual Studio Build Tools with the "Desktop development with C++" workload.

    npm install
    npm run tauri dev      # run the app
    npm run tauri build    # build the release .exe and installer

Run the tests with `cargo test` in `src-tauri` (run `npm run build` once first).
Audio/video tests are skipped unless `FILECONV_FFMPEG` points at the pack's
`ffmpeg.exe`. The pack itself is built by `ffmpeg-pack/build.sh` in GitHub
Actions (see `.github/workflows/ffmpeg-pack.yml`).

## Code signing policy

Releases will be signed through the SignPath Foundation's free programme for
open-source projects once it approves fileconv; see the
[code signing policy](CODE_SIGNING_POLICY.md).

## Licence

MIT
