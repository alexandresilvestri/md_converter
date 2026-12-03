// Phase 0 spike (throwaway). Env switches:
//   SPIKE_RENDERER=femtovg|skia|software   force a renderer (default: Slint's chain)
//   SPIKE_SHOT=<png>                       snapshot the window after 1.5 s and quit
//   SPIKE_DARK=1                           start in dark mode
//   SPIKE_DROP=<path>[;<path>]             synthesize winit DroppedFile events (headless check)
//   SPIKE_JOBTEST=1                        spawn a slow worker, print its PID, then abort()
// Worker mode: `slint-spike.exe --convert-worker` reads JSON from stdin and
// answers on stdout, like markitdown-bridge (fake conversion; "slow" sleeps 60 s).
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

slint::include_modules!();

fn worker() {
    let mut raw = String::new();
    std::io::stdin().read_to_string(&mut raw).ok();
    if raw.contains("slow") {
        std::thread::sleep(Duration::from_secs(60));
    }
    let reply = format!("{{\"ok\":true,\"bytes\":{}}}", raw.len());
    std::io::stdout().write_all(reply.as_bytes()).ok();
}

/// One job per app run: closing its last handle (normal exit, crash, kill)
/// kills every worker assigned to it.
struct Job(HANDLE);

impl Job {
    fn new() -> Job {
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            assert!(!handle.is_null(), "CreateJobObjectW failed");
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            assert!(ok != 0, "SetInformationJobObject failed");
            Job(handle)
        }
    }

    fn assign(&self, child: &std::process::Child) {
        use std::os::windows::io::AsRawHandle;
        let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
        assert!(ok != 0, "AssignProcessToJobObject failed");
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn spawn_worker(job: &Job, request: &str) -> std::process::Child {
    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(exe)
        .arg("--convert-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .expect("spawn worker");
    if std::env::var("SPIKE_JOBTEST").as_deref() != Ok("nojob") {
        job.assign(&child);
    }
    child.stdin.take().unwrap().write_all(request.as_bytes()).unwrap();
    child
}

fn run_workers(job: &Job) -> String {
    let started = Instant::now();
    let children: Vec<_> = (0..4)
        .map(|i| spawn_worker(job, &format!("{{\"input\":\"ação {i}.pdf\",\"output\":\"x.md\"}}")))
        .collect();
    let replies: Vec<String> = children
        .into_iter()
        .map(|child| {
            let out = child.wait_with_output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        })
        .collect();
    format!("4 workers em {:?}: {}", started.elapsed(), replies.join(" "))
}

fn save_png(path: &str, window: &slint::Window) {
    let buffer = window.take_snapshot().expect("take_snapshot");
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(buffer.as_bytes()).unwrap();
    eprintln!("spike: screenshot {}x{} -> {path}", buffer.width(), buffer.height());
}

fn main() {
    if std::env::args().any(|arg| arg == "--convert-worker") {
        worker();
        return;
    }
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };

    let job = Rc::new(Job::new());

    if std::env::var_os("SPIKE_JOBTEST").is_some() {
        let child = spawn_worker(&job, "slow");
        println!("spike: worker pid {}", child.id());
        std::io::stdout().flush().ok();
        std::thread::sleep(Duration::from_millis(500));
        // Simulates a crash: no destructors run, the OS closes the job handle.
        std::process::abort();
    }

    if std::env::var_os("SPIKE_WORKERS").is_some() {
        for _ in 0..3 {
            println!("spike: {}", run_workers(&job));
        }
        return;
    }

    let requested = std::env::var("SPIKE_RENDERER").ok();
    let mut selector = slint::BackendSelector::new().backend_name("winit".into());
    if let Some(name) = &requested {
        selector = selector.renderer_name(name.clone());
    }
    selector.select().expect("select backend");

    let app = Spike::new().unwrap();
    app.global::<Theme>().set_dark(std::env::var_os("SPIKE_DARK").is_some());
    app.global::<Theme>().set_force_pressed(std::env::var_os("SPIKE_PRESSED").is_some());
    let build = if cfg!(feature = "skia") { "skia+femtovg+software" } else { "femtovg+software" };
    app.set_renderer_info(
        format!("built with: {build} · requested: {}", requested.as_deref().unwrap_or("(default chain)")).into(),
    );

    let dropped = Rc::new(VecModel::<SharedString>::default());
    app.set_dropped(ModelRc::from(dropped.clone()));

    {
        let weak = app.as_weak();
        app.on_toggle_theme(move || {
            let app = weak.unwrap();
            let theme = app.global::<Theme>();
            theme.set_dark(!theme.get_dark());
        });
    }
    {
        let weak = app.as_weak();
        let job = job.clone();
        app.on_run_workers(move || {
            let report = run_workers(&job);
            eprintln!("spike: {report}");
            weak.unwrap().set_status(report.into());
        });
    }

    // Files dragged from Explorer: winit (OLE IDropTarget) reports one
    // HoveredFile per file, then one DroppedFile per file or a single
    // HoveredFileCancelled. No cursor position is reported, so the whole
    // window is the drop target and the drop zone only mirrors the hover.
    let pending_drop = Rc::new(RefCell::new(0usize));
    {
        let weak = app.as_weak();
        let dropped = dropped.clone();
        let pending_drop = pending_drop.clone();
        app.window().on_winit_window_event(move |_, event| {
            let app = weak.unwrap();
            match event {
                WindowEvent::HoveredFile(_) => {
                    *pending_drop.borrow_mut() += 1;
                    app.set_drop_hover(true);
                    app.set_status(format!("Solte para adicionar {} arquivo(s)", pending_drop.borrow()).into());
                }
                WindowEvent::HoveredFileCancelled => {
                    *pending_drop.borrow_mut() = 0;
                    app.set_drop_hover(false);
                    app.set_status("Arraste arquivos do Explorer para cá".into());
                }
                WindowEvent::DroppedFile(path) => {
                    *pending_drop.borrow_mut() = 0;
                    app.set_drop_hover(false);
                    eprintln!("spike: dropped {}", path.display());
                    dropped.push(path.display().to_string().into());
                    app.set_status(format!("{} arquivo(s) recebidos", dropped.row_count_hint()).into());
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    if let Some(paths) = std::env::var_os("SPIKE_DROP") {
        let weak = app.as_weak();
        let paths: Vec<std::path::PathBuf> = std::env::split_paths(&paths).collect();
        slint::Timer::single_shot(Duration::from_millis(800), move || {
            let weak = weak.clone();
            let paths = paths.clone();
            // Same path as a real drop: through the event filter, then Slint.
            slint::winit_030::invoke_from_active_event_loop(move |event_loop| {
                let app = weak.unwrap();
                for path in &paths {
                    app.window()
                        .dispatch_winit_window_event(event_loop, &WindowEvent::HoveredFile(path.clone()))
                        .unwrap();
                }
                for path in &paths {
                    app.window()
                        .dispatch_winit_window_event(event_loop, &WindowEvent::DroppedFile(path.clone()))
                        .unwrap();
                }
            })
            .unwrap();
        });
    }

    if let Ok(shot) = std::env::var("SPIKE_SHOT") {
        let weak = app.as_weak();
        slint::Timer::single_shot(Duration::from_millis(1500), move || {
            let app = weak.unwrap();
            save_png(&shot, app.window());
            slint::quit_event_loop().unwrap();
        });
    }

    app.run().unwrap();
}

trait RowCount {
    fn row_count_hint(&self) -> usize;
}

impl RowCount for VecModel<SharedString> {
    fn row_count_hint(&self) -> usize {
        use slint::Model;
        self.row_count()
    }
}
