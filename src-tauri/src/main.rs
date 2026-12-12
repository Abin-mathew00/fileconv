// Don't open a console window next to the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod core;

use std::path::PathBuf;
use std::process::ExitCode;

use tauri::async_runtime::spawn_blocking;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.is_empty() {
        attach_console();
        return cli::run(args);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![inspect, convert])
        .run(tauri::generate_context!())
        .expect("failed to start fileconv");
    ExitCode::SUCCESS
}

/// What the window needs to know about a file that was added.
#[derive(serde::Serialize)]
struct FileInfo {
    path: PathBuf,
    format: String,
    targets: Vec<&'static str>,
    error: Option<String>,
}

// Commands are async and do their work on a blocking thread, so the window
// never waits on a slow disk.

#[tauri::command]
async fn inspect(paths: Vec<PathBuf>) -> Result<Vec<FileInfo>, String> {
    spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| match core::targets_for(&path) {
                Ok((format, targets)) => FileInfo {
                    path,
                    format,
                    targets,
                    error: None,
                },
                Err(e) => FileInfo {
                    path,
                    format: String::new(),
                    targets: Vec::new(),
                    error: Some(e.to_string()),
                },
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Convert one file and return where the result was saved.
#[tauri::command]
async fn convert(path: PathBuf, to: String, out_dir: Option<PathBuf>) -> Result<PathBuf, String> {
    spawn_blocking(move || {
        core::convert_file(&path, &to, out_dir.as_deref(), &core::Options::default())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// A windowed app starts without a console, so borrow the terminal's one.
fn attach_console() {
    #[cfg(windows)]
    // SAFETY: no pointers involved; failure just means there is no terminal.
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
