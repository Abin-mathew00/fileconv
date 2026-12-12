# Project: Lightweight Windows File Converter

## What this is
An open-source Windows desktop app that converts files from one format to another.
It lives in a public GitHub repository and anyone can download, use and contribute to it.

**Guiding principle: functionality over everything else.** Small, fast, reliable, fully offline.
Polish and visual flair are not a priority for v1.

## Prior art (read before designing)
- The closest existing project is **Tichau/FileConverter** (C#/.NET, GPL-3.0, ~5k stars). It adds
  conversion presets to the Explorer right-click menu and wraps FFmpeg, ImageMagick and Ghostscript.
  Its download is ~58 MB.
- **Do not copy code from it** — it is GPL-3.0 and this project is MIT. Studying its feature set and
  UX is fine.
- Our angle: a much smaller download, a fast drag-and-drop window, sensible defaults with zero
  setup, and heavy codecs (video) as an optional add-on rather than a required payload.

## Goals
- Convert common file types quickly, fully offline
- Base download under ~15 MB (excluding the optional audio/video pack)
- Starts in well under a second, low idle memory
- Simple enough that a non-technical user needs no instructions
- Easy for contributors to add a new format

## Non-goals (v1)
- No accounts, cloud uploads, ads or telemetry
- No theming, animations or onboarding screens
- No editing (crop, trim, etc.) — conversion only
- No macOS/Linux builds yet (but don't do anything that blocks them later)

## Tech stack (decided — based on research)
| Layer | Choice | Why |
|---|---|---|
| App shell | **Tauri 2** (Rust backend) | Tiny installer because it uses the WebView2 that ships with Windows 11; keeps a future macOS/Linux port open |
| UI | **Plain HTML + TypeScript + Vite, no framework** | The UI is one screen; a framework like React only adds weight |
| Images | Rust **`image`** crate (MIT/Apache) | Pure Rust, no native DLLs, covers PNG/JPG/GIF/BMP/TIFF/ICO/WebP. Verify lossy WebP encoding support early; if missing, add `libwebp` bindings |
| Audio/video | **FFmpeg, LGPL build**, run as a separate process (Tauri "sidecar") | Industry standard. Must be an LGPL build (no `--enable-gpl`, no `--enable-nonfree`) so the app can stay MIT. Shipped as an optional download, not in the base installer |
| Markdown → HTML | **`pulldown-cmark`** crate (MIT) | Small and fast |
| HTML/MD/TXT → PDF | **WebView2 print-to-PDF** | Already on the machine, so no extra dependency |
| Not using | Pandoc (GPL, large), LibreOffice, Electron, ImageMagick | Too heavy or licence-incompatible with MIT for v1 |

If any choice above turns out not to work, **stop and explain the problem and the alternative before switching.**
Fallback stack if Tauri/Rust proves too painful: C# .NET 10 + WinUI 3 (Native AOT) with NetVips for images.

## Core features (v1)
1. **Add files** — drag and drop onto the window, or a file picker
2. **Pick an output format** — only show formats valid for the input
3. **Batch conversion** — many files at once, per-file progress, cancel button
4. **Output location** — default to the source folder; never overwrite (add ` (1)`, ` (2)` suffixes)
5. **Clear errors** — say which file failed and why, and carry on with the rest
6. **CLI mode** from day one: `fileconv input.png --to webp` (same core, no window) — makes testing and Explorer integration easy

### Supported conversions
| Category | Formats | Ships in |
|---|---|---|
| Images | PNG, JPG, WEBP, BMP, GIF, TIFF, ICO | Base app |
| Documents | TXT, MD, HTML → PDF; MD → HTML | Base app |
| Audio | MP3, WAV, FLAC, OGG, M4A | Optional FFmpeg pack |
| Video | MP4, MKV, WEBM, AVI, → GIF | Optional FFmpeg pack |

The app should detect whether the FFmpeg pack is installed and offer to download it (from our own GitHub Release, with a checksum check) only when the user picks an audio/video file.

## Architecture
```
/src-tauri
  /src
    main.rs            – Tauri setup, commands exposed to the UI
    cli.rs             – command-line entry point
    /core
      mod.rs           – Converter trait, registry, job queue
      image.rs         – image converter
      document.rs      – md/html/txt converter
      media.rs         – FFmpeg sidecar wrapper (audio + video)
/src                   – UI (index.html, main.ts, style.css)
/tests/samples         – tiny sample files for every format
```
- A `Converter` trait: `can_convert(input_ext) -> Vec<output_ext>` and `convert(input, output, options)`.
  Adding a format = adding one module and registering it.
- Conversions run on a background worker pool (cap at CPU cores − 1); the UI never blocks.
- Write to a temp file first, then rename on success, so a failed job never leaves a half-written file.
- Detect file type by content (magic bytes), not just extension.

## Phase 2 (after v1 ships)
- **Explorer right-click "Convert to…"**
  - Easy version first: a classic registry verb that calls the CLI. On Windows 11 it appears under "Show more options".
  - Proper Windows 11 top-level menu needs an `IExplorerCommand` DLL plus a **signed sparse package** — needs a code-signing certificate, so do this only after signing is sorted.
- Quality settings (JPG quality, audio bitrate, video resolution) with good defaults hidden behind an "Advanced" toggle
- Remember last format/output folder
- More formats: HEIC/AVIF input, DOCX → PDF (investigate options)

## Repository & release
- `README.md` (what it does, screenshot, install, build from source, formats), `LICENSE` (MIT),
  `CONTRIBUTING.md` (how to add a converter), `THIRD_PARTY_NOTICES.md` (FFmpeg LGPL notice + link to the exact source used)
- **GitHub Actions**:
  - On every push/PR: `cargo fmt --check`, `cargo clippy`, unit tests, build on `windows-latest`
  - On a version tag: build release, attach portable `.exe` + installer to a GitHub Release
- **Distribution**: GitHub Releases first, then **winget** (submit with `wingetcreate`, automate updates in the release workflow)
- **Code signing**: unsigned apps trigger SmartScreen warnings. Look into free signing for open-source projects before the first public release.

## Quality bar
- Unit test per converter using files in `tests/samples`; an end-to-end test through the CLI
- Graceful handling of: corrupt files, wrong extensions, unsupported formats, locked files, no write permission, long paths, non-English file names, very large files
- The original file is never modified or deleted
- Check binary size and startup time in CI and fail if they regress badly

## How to work on this project
- Small steps; get each working before moving on. Order:
  1. Tauri skeleton + CI building on Windows
  2. Core `Converter` trait + PNG → JPG end-to-end via the CLI
  3. UI: drag-drop, format picker, convert button
  4. All image formats + batch + progress + error list
  5. Document conversions
  6. FFmpeg sidecar + optional download
  7. Tests, README, first tagged release
  8. winget submission
- After each step, summarise what was done and what's next
- Ask me before adding any dependency larger than ~1 MB or with a non-permissive licence
- Clear commit messages; one logical change per commit
