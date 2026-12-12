# fileconv

A small, offline file converter for Windows. Early development: only PNG to JPG
works so far. Drop files on the window (or use Add files…), pick a format and
click Convert.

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

## Licence

MIT
