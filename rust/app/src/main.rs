//! MD Converter, native edition. One exe, three roles:
//! - `md-converter.exe --convert-worker`: one conversion over stdin/stdout
//!   (the `markitdown-bridge` contract), started by the app itself;
//! - `MDGUI_SELFTEST=<dir>`: headless conversion test (see `devhooks`);
//! - otherwise the window (Phase 3; not built yet).
#![windows_subsystem = "windows"]

mod devhooks;
mod jobs;
#[allow(dead_code)] // used by the window, Phase 3; covered by unit tests now
mod prefs;
mod queue;
#[allow(dead_code)] // used by the window, Phase 3; covered by unit tests now
mod state;
#[allow(dead_code)] // the window strings arrive with the UI in Phase 3
mod strings;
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

    eprintln!("md-converter: the window is not implemented yet (Phase 3). Set MDGUI_SELFTEST=<dir> to run the self-test.");
    ExitCode::from(2)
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
