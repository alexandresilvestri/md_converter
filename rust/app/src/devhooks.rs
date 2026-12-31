//! Dev-only test hooks, inert unless their environment variables are set:
//!   MDGUI_SELFTEST=<dir>      convert every file in <dir> (several: ";"-separated) headlessly, then exit
//!   MDGUI_SELFTEST_OUT=<dir>  write the Markdown there instead of next to each file
//!   MDGUI_TIMEOUT_MS=<ms>     per-conversion timeout for the run (default 5 minutes)
//!   MDGUI_SHOT=<png>          screenshot the window and quit
//!   MDGUI_UITEST=<dir>        feed every file in <dir> (several: ";"-separated) through the window, then quit
//!   MDGUI_UITEST_CANCEL=1     with MDGUI_UITEST: cancel the last cancelable row 400 ms in
//!   MDGUI_THEME=light|dark    start in that theme without saving it (see `ui::run`)
//!   MDGUI_RENDERER=<name>     force a Slint renderer: femtovg or software (see `ui::run`)

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use slint::platform::Key;
use slint::winit_030::{WinitWindowAccessor, winit::event::WindowEvent};
use slint::{ComponentHandle, Timer, TimerMode};

use serde_json::Value;

use crate::jobs::{JobRequest, plan_jobs};
use crate::queue::{Cancels, run_queue};
use crate::ui::{AppWindow, Controller, save_png};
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

fn screenshot(app: &AppWindow) {
    let Ok(path) = std::env::var("MDGUI_SHOT") else { return };
    match save_png(app.window(), &path) {
        Ok(()) => println!("smoke-test: screenshot written"),
        Err(error) => eprintln!("smoke-test: screenshot failed: {error}"),
    }
}

fn convert_and_report(weak: slint::Weak<AppWindow>, controller: Rc<Controller>) {
    controller.convert_all();
    if std::env::var_os("MDGUI_UITEST_CANCEL").is_some() {
        let controller = controller.clone();
        Timer::single_shot(Duration::from_millis(400), move || {
            if let Some(&id) = controller.cancelable_rows().last() {
                controller.cancel_row(id);
            }
        });
    }
    let deadline = Instant::now() + Duration::from_secs(300);
    let poll = Rc::new(Timer::default());
    let keep = poll.clone();
    poll.start(TimerMode::Repeated, Duration::from_millis(500), move || {
        if controller.is_running() && Instant::now() < deadline {
            return;
        }
        keep.stop();
        println!("uitest: page text = {}", controller.dump());
        println!("uitest: open-outdir = {}", controller.open_outdir_state());
        if let Some(app) = weak.upgrade() {
            screenshot(&app);
        }
        let _ = slint::quit_event_loop();
    });
}

fn drop_files(weak: &slint::Weak<AppWindow>, files: &[String]) {
    let weak = weak.clone();
    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let sent = slint::winit_030::invoke_from_active_event_loop(move |event_loop| {
        let Some(app) = weak.upgrade() else { return };
        let hovered = paths.iter().cloned().map(WindowEvent::HoveredFile);
        let dropped = paths.iter().cloned().map(WindowEvent::DroppedFile);
        for event in hovered.chain(dropped) {
            if let Err(error) = app.window().dispatch_winit_window_event(event_loop, &event) {
                eprintln!("uitest: drop failed: {error}");
            }
        }
    });
    if let Err(error) = sent {
        eprintln!("uitest: drop failed: {error}");
    }
}

/// Arms MDGUI_UITEST or MDGUI_SHOT on a freshly built window. Both drive the
/// same `Controller` methods the buttons call.
pub fn setup_window_hooks(app: &AppWindow, controller: &Rc<Controller>) {
    if std::env::var_os("MDGUI_DEMO").is_some() {
        controller.show_demo();
        let weak = app.as_weak();
        Timer::single_shot(Duration::from_millis(800), move || {
            if let Some(app) = weak.upgrade() {
                app.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: Key::Tab.into() });
            }
        });
    }
    if let Ok(dirs) = std::env::var("MDGUI_UITEST") {
        let weak = app.as_weak();
        let controller = controller.clone();
        Timer::single_shot(Duration::from_millis(1000), move || {
            let files: Vec<String> = match files_in(&dirs) {
                Ok(files) => files.iter().map(|f| f.to_string_lossy().into_owned()).collect(),
                Err(error) => {
                    eprintln!("uitest: cannot list {dirs}: {error}");
                    Vec::new()
                }
            };
            if std::env::var_os("MDGUI_UITEST_DROP").is_some() {
                drop_files(&weak, &files);
                let controller = controller.clone();
                Timer::single_shot(Duration::from_millis(500), move || convert_and_report(weak, controller));
            } else {
                controller.add_files(&files);
                convert_and_report(weak, controller);
            }
        });
        return;
    }

    if std::env::var_os("MDGUI_SHOT").is_some() {
        let weak = app.as_weak();
        let controller = controller.clone();
        Timer::single_shot(Duration::from_millis(1500), move || {
            println!("smoke-test: page text = {}", controller.dump());
            if let Some(app) = weak.upgrade() {
                screenshot(&app);
            }
            let _ = slint::quit_event_loop();
        });
    }
}
