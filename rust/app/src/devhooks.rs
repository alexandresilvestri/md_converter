//! Dev-only test hooks, inert unless their environment variables are set
//! (port of `src/devhooks.js`). Phase 2 has the headless one:
//!   MDGUI_SELFTEST=<dir>      convert every file in <dir> (several: ";"-separated), then exit
//!   MDGUI_SELFTEST_OUT=<dir>  write the Markdown there instead of next to each file
//!   MDGUI_TIMEOUT_MS=<ms>     per-conversion timeout for the run (default 5 minutes)
//! Output lines match the Electron self-test, so the two can be compared.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;

use crate::jobs::{JobRequest, plan_jobs};
use crate::queue::{Cancels, run_queue};
use crate::worker::Bridge;

/// Every file (not folder) in each `;`-separated directory, in directory order.
fn files_in(dirs: &str) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for dir in std::env::split_paths(dirs).filter(|d| !d.as_os_str().is_empty()) {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_file() {
                files.push(path);
            }
        }
    }
    Ok(files)
}

pub fn run_selftest(dirs: &str) -> ExitCode {
    let mut bridge = match Bridge::current_exe() {
        Ok(bridge) => bridge,
        Err(error) => {
            eprintln!("selftest: cannot locate this exe: {error}");
            return ExitCode::from(2);
        }
    };
    if let Some(ms) = std::env::var("MDGUI_TIMEOUT_MS").ok().and_then(|v| v.parse().ok()) {
        bridge.timeout = Duration::from_millis(ms);
    }
    println!("selftest: bridge = {}", bridge.describe());

    let files = match files_in(dirs) {
        Ok(files) => files,
        Err(error) => {
            eprintln!("selftest: cannot list {dirs}: {error}");
            return ExitCode::from(2);
        }
    };
    let output_dir = std::env::var("MDGUI_SELFTEST_OUT").ok().filter(|d| !d.is_empty());
    let jobs: Vec<JobRequest> = files
        .iter()
        .enumerate()
        .map(|(id, input)| JobRequest {
            id: id as u64,
            input: input.to_string_lossy().into_owned(),
            output_dir: output_dir.clone(),
        })
        .collect();

    let planned = plan_jobs(&jobs);
    let print_lock = Mutex::new(());
    let results = run_queue(&planned, &bridge, &Cancels::default(), &|update| {
        let _guard = print_lock.lock().unwrap();
        println!("progress {}", update.to_json());
    });

    let ok_count = results.iter().filter(|r| r["ok"] == true).count();
    println!("selftest: {ok_count}/{} succeeded", results.len());
    for mut result in results {
        let id = result["id"].as_u64().unwrap_or(0) as usize;
        if let (Value::Object(fields), Some(input)) = (&mut result, files.get(id)) {
            fields.insert("input".into(), input.to_string_lossy().into_owned().into());
        }
        println!("result {result}");
    }
    if ok_count == planned.len() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
