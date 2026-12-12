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

    // A windowed app has nowhere to print a crash, so say it in a message box.
    // Only for the main thread: converters run on others, and a damaged file
    // that panics a decoder is caught and reported as one failed file.
    std::panic::set_hook(Box::new(|info| {
        if std::thread::current().name() != Some("main") {
            return;
        }
        let message = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or("unknown error");
        startup_error(message);
    }));

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(CancelFlag::default())
        .invoke_handler(tauri::generate_handler![
            inspect,
            convert,
            cancel,
            pack_status,
            install_pack
        ])
        .run(tauri::generate_context!());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let message = error.to_string();
            // When WebView2 is missing outright, Tauri has already said so.
            if !message.contains("Could not find the webview runtime") {
                startup_error(&message);
            }
            ExitCode::FAILURE
        }
    }
}

/// Tell the user the window couldn't open. The usual cause is a missing or
/// broken WebView2, which the window is drawn with.
fn startup_error(detail: &str) {
    let text = format!(
        "fileconv couldn't open its window.\n\n{detail}\n\n\
         fileconv needs the Microsoft Edge WebView2 Runtime, which comes with \
         Windows 11. If it's missing or damaged, install it from \
         https://go.microsoft.com/fwlink/p/?LinkId=2124703 and try again.\n\n\
         Converting from the command line works without it (except to PDF)."
    );
    #[cfg(windows)]
    // SAFETY: both strings are valid, null-terminated and outlive the call.
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("fileconv"),
            MB_OK | MB_ICONERROR,
        );
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// What the window needs to know about a file that was added.
#[derive(serde::Serialize)]
struct FileInfo {
    path: PathBuf,
    format: String,
    targets: Vec<&'static str>,
    /// True for audio and video, which need the optional pack.
    needs_pack: bool,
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
                    needs_pack: core::needs_pack(&format),
                    format,
                    targets,
                    error: None,
                },
                Err(e) => FileInfo {
                    path,
                    format: String::new(),
                    targets: Vec::new(),
                    needs_pack: false,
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
#[allow(clippy::enum_variant_names)]
enum Progress {
    Started { index: usize },
    Progress { index: usize, fraction: f32 },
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
                    core::Update::Progress { index, fraction } => {
                        Progress::Progress { index, fraction }
                    }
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

/// Whether the audio/video pack is installed, and how big its download is.
#[derive(serde::Serialize)]
struct PackStatus {
    installed: bool,
    download_size: u64,
}

#[tauri::command]
fn pack_status() -> PackStatus {
    PackStatus {
        installed: core::pack::ffmpeg().is_some(),
        download_size: core::pack::DOWNLOAD_SIZE,
    }
}

/// Download progress of the pack: (bytes so far, total bytes).
#[derive(serde::Serialize)]
struct Downloaded {
    done: u64,
    total: u64,
}

/// Download and install the pack. The Cancel button stops it.
#[tauri::command]
async fn install_pack(
    on_progress: Channel<Downloaded>,
    cancel: State<'_, CancelFlag>,
) -> Result<(), String> {
    let cancel = cancel.0.clone();
    cancel.store(false, Ordering::SeqCst);
    spawn_blocking(move || {
        let progress = |done, total| {
            let _ = on_progress.send(Downloaded { done, total });
        };
        core::pack::install(&progress, &cancel)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Capitalise the first letter of a message for display.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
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
