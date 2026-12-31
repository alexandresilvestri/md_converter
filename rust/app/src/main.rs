//! MD Converter, native edition. One exe, three roles:
//! - `md-converter.exe --convert-worker`: one conversion over stdin/stdout
//!   (the `markitdown-bridge` contract), started by the app itself;
//! - `MDGUI_SELFTEST=<dir>`: headless conversion test (see `devhooks`);
//! - otherwise the window (`ui`).
#![windows_subsystem = "windows"]

mod devhooks;
mod jobs;
mod platform;
mod prefs;
mod queue;
mod state;
mod strings;
mod ui;
mod worker;

use std::process::ExitCode;

fn main() -> ExitCode {
    // Checked first and strictly (argv[1] only): this is the hot path, run
    // once per converted file.
    if std::env::args_os().nth(1).is_some_and(|arg| arg == worker::WORKER_FLAG) {
        return markitdown_bridge::worker_main();
    }
    attach_parent_console();

    if let Ok(dirs) = std::env::var("MDGUI_SELFTEST") {
        return devhooks::run_selftest(&dirs);
    }

    ui::run()
}

/// A `windows`-subsystem exe has no console. When started from a terminal,
/// borrow the terminal's so test hooks can print; when started with
/// redirected output, the inherited handles keep working as they are.
fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
