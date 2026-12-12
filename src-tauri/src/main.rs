// Don't open a console window next to the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod core;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::ipc::Channel;
use tauri::State;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.is_empty() {
        attach_console();
        return cli::run(args);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(CancelFlag::default())
        .invoke_handler(tauri::generate_handler![inspect, convert, cancel])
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

/// Progress of a batch, sent to the window as it happens.
#[derive(serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Progress {
    Started { index: usize },
    Done { index: usize, saved: PathBuf },
    Failed { index: usize, message: String },
    Cancelled { index: usize },
}

/// Set by the Cancel button; cleared when a batch starts.
#[derive(Default)]
struct CancelFlag(Arc<AtomicBool>);

/// Convert the files in parallel, sending progress through `on_progress`.
#[tauri::command]
async fn convert(
    paths: Vec<PathBuf>,
    to: String,
    out_dir: Option<PathBuf>,
    on_progress: Channel<Progress>,
    cancel: State<'_, CancelFlag>,
) -> Result<(), String> {
    let cancel = cancel.0.clone();
    cancel.store(false, Ordering::SeqCst);
    spawn_blocking(move || {
        let options = core::Options::default();
        core::convert_batch(
            &paths,
            &to,
            out_dir.as_deref(),
            &options,
            &cancel,
            |update| {
                let progress = match update {
                    core::Update::Started { index } => Progress::Started { index },
                    core::Update::Done { index, saved } => Progress::Done { index, saved },
                    core::Update::Failed { index, error } => Progress::Failed {
                        index,
                        message: error.to_string(),
                    },
                    core::Update::Cancelled { index } => Progress::Cancelled { index },
                };
                // Only fails if the window has gone, and then nobody is listening.
                let _ = on_progress.send(progress);
            },
        );
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel(flag: State<'_, CancelFlag>) {
    flag.0.store(true, Ordering::SeqCst);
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
