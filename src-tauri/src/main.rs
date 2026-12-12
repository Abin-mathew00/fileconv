// Don't open a console window next to the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod core;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.is_empty() {
        attach_console();
        return cli::run(args);
    }

    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("failed to start fileconv");
    ExitCode::SUCCESS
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
