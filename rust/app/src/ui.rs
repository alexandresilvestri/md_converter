//! The window: wires `ui/app.slint` to [`AppState`] (port of the event
//! handlers in `src/renderer.js` and the IPC handlers in `src/main.js`).
//! Every click lands here, changes the state, and [`Controller::render`]
//! copies the result back into the window.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::jobs::plan_jobs;
use crate::platform;
use crate::prefs;
use crate::queue::{Cancels, Progress, run_queue};
use crate::state::{self, AppState, Row, Status};
use crate::strings;
use crate::worker::Bridge;

slint::include_modules!();

pub struct Controller {
    window: slint::Weak<AppWindow>,
    state: RefCell<AppState>,
    rows: Rc<VecModel<RowData>>,
    banner: RefCell<String>,
    /// Where the next file or folder dialog opens (Electron's lastDialogDir).
    dialog_dir: RefCell<PathBuf>,
    prefs_file: Option<PathBuf>,
    bridge: Arc<Bridge>,
    cancels: Arc<Cancels>,
}

thread_local! {
    // The UI thread's controller, for callbacks posted from worker threads.
    static CONTROLLER: RefCell<Option<Rc<Controller>>> = const { RefCell::new(None) };
}

/// Runs `f` on the UI thread with the controller, if the window still exists.
fn post(f: impl FnOnce(&Controller) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(controller) = CONTROLLER.with(|c| c.borrow().clone()) {
            f(&controller);
        }
    });
}

fn status_key(status: Status) -> &'static str {
    match status {
        Status::Pending => "pending",
        Status::Converting => "converting",
        Status::Done => "done",
        Status::Error => "error",
        Status::Canceled => "canceled",
    }
}

fn row_data(state: &AppState, row: &Row) -> RowData {
    let subtitle_tooltip = match (&row.status, &row.output) {
        (Status::Done, Some(output)) => format!("{}{output}", strings::REVEAL_FILE),
        _ => String::new(),
    };
    RowData {
        id: row.id as i32,
        name: state::file_name(&row.input).into(),
        path: row.input.as_str().into(),
        status: status_key(row.status).into(),
        status_label: row.status.label().into(),
        subtitle: state::row_subtitle(row).into(),
        subtitle_tooltip: subtitle_tooltip.into(),
        cancelable: state.row_cancelable(row),
        removable: state.row_removable(),
    }
}

impl Controller {
    fn window(&self) -> AppWindow {
        self.window.upgrade().expect("window alive while its controller runs")
    }

    pub fn render(&self) {
        let state = self.state.borrow();
        let fresh: Vec<RowData> = state.rows.iter().map(|row| row_data(&state, row)).collect();
        // Same rows: update in place, so row widgets (focus, hover, tooltips)
        // survive progress updates. Otherwise rebuild.
        let same_ids = self.rows.row_count() == fresh.len()
            && self.rows.iter().zip(&fresh).all(|(old, new)| old.id == new.id);
        if same_ids {
            for (index, new) in fresh.into_iter().enumerate() {
                if self.rows.row_data(index).as_ref() != Some(&new) {
                    self.rows.set_row_data(index, new);
                }
            }
        } else {
            self.rows.set_vec(fresh);
        }

        let view = state.view();
        let window = self.window();
        window.set_view(ViewData {
            convert_enabled: view.convert_enabled,
            convert_label: view.convert_label.into(),
            clear_enabled: view.clear_enabled,
            pick_enabled: view.pick_enabled,
            choose_outdir_enabled: view.choose_outdir_enabled,
            reset_outdir_visible: view.reset_outdir_visible,
            reset_outdir_enabled: view.reset_outdir_enabled,
            open_outdir_enabled: view.open_outdir_enabled,
            open_outdir_tooltip: view.open_outdir_tooltip.into(),
            outdir_label: view.outdir_label.into(),
            outdir_tooltip: view.outdir_tooltip.into(),
        });
        window.set_banner(self.banner.borrow().as_str().into());
    }

    fn show_banner(&self, message: impl Into<String>) {
        *self.banner.borrow_mut() = message.into();
    }

    pub fn add_files<S: AsRef<str>>(&self, paths: &[S]) {
        if self.state.borrow_mut().add_files(paths) > 0 {
            self.show_banner("");
        }
        self.render();
    }

    pub fn show_demo(&self) {
        {
            let mut state = self.state.borrow_mut();
            state.add_files(&[
                r"C:\Documentos\apresentação.pptx",
                r"C:\Documentos\notas fiscais.zip",
                r"C:\Documentos\contrato assinado.pdf",
                r"C:\Documentos\planilha de custos.xlsx",
                r"C:\Documentos\relatório anual.docx",
            ]);
            state.running = true;
            for update in [
                Progress::Converting { id: 0 },
                Progress::Done {
                    id: 2,
                    output: r"C:\Documentos\contrato assinado.md".into(),
                    output_dir: r"C:\Documentos".into(),
                    bytes: 1,
                },
                Progress::Error { id: 3, error: "Invalid cross-reference table".into(), code: "CONVERSION_FAILED".into() },
                Progress::Canceled { id: 4 },
            ] {
                state.apply(&update);
            }
        }
        self.window().window().set_size(slint::LogicalSize::new(884.0, 740.0));
        self.render();
    }

    pub fn is_running(&self) -> bool {
        self.state.borrow().running
    }

    fn pick_files(&self) {
        if self.is_running() {
            return;
        }
        let window = self.window();
        let start = self.dialog_dir.borrow().clone();
        let files = platform::pick_files(window.window(), &start);
        if let Some(dir) = files.first().and_then(|f| f.parent()) {
            *self.dialog_dir.borrow_mut() = dir.to_path_buf();
        }
        let paths: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
        self.add_files(&paths);
    }

    fn choose_outdir(&self) {
        if self.is_running() {
            return;
        }
        let window = self.window();
        let start = self.dialog_dir.borrow().clone();
        if let Some(dir) = platform::pick_folder(window.window(), &start) {
            *self.dialog_dir.borrow_mut() = dir.clone();
            self.state.borrow_mut().output_dir = Some(dir.to_string_lossy().into_owned());
            self.render();
        }
    }

    fn reset_outdir(&self) {
        if self.is_running() {
            return;
        }
        self.state.borrow_mut().output_dir = None;
        self.render();
    }

    fn open_outdir(&self) {
        let folders = self.state.borrow().output_folders();
        if let [dir] = folders.as_slice() {
            if let Err(error) = platform::open_folder(dir) {
                self.show_banner(error);
                self.render();
            }
        }
    }

    fn reveal_row(&self, id: u64) {
        let output = self.state.borrow().rows.iter().find(|row| row.id == id).and_then(|row| row.output.clone());
        let Some(file) = output else { return };
        let result = if state::revealable(&file) {
            platform::reveal_file(&file)
        } else {
            Err(strings::ERR_NOT_FOUND.to_string())
        };
        if let Err(error) = result {
            self.show_banner(format!("{error}: {file}"));
            self.render();
        }
    }

    fn clear_list(&self) {
        if self.is_running() {
            return;
        }
        self.state.borrow_mut().clear();
        self.show_banner("");
        self.render();
    }

    fn remove_row(&self, id: u64) {
        if !self.state.borrow().row_removable() {
            return;
        }
        self.state.borrow_mut().remove(id);
        self.render();
    }

    pub fn cancel_row(&self, id: u64) {
        self.cancels.request(id);
    }

    /// Ids of the rows that currently offer Cancel, in list order.
    pub fn cancelable_rows(&self) -> Vec<u64> {
        let state = self.state.borrow();
        state.rows.iter().filter(|row| state.row_cancelable(row)).map(|row| row.id).collect()
    }

    pub fn convert_all(&self) {
        let jobs = {
            let mut state = self.state.borrow_mut();
            if state.running {
                return;
            }
            let jobs = state.batch();
            if jobs.is_empty() {
                return;
            }
            state.running = true;
            jobs
        };
        self.show_banner("");
        self.render();

        let bridge = self.bridge.clone();
        let cancels = self.cancels.clone();
        cancels.reset();
        std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let planned = plan_jobs(&jobs);
                run_queue(&planned, &bridge, &cancels, &|update: Progress| {
                    post(move |controller| {
                        controller.state.borrow_mut().apply(&update);
                        controller.render();
                    });
                })
            }));
            cancels.reset();
            let failure = outcome.err().map(|panic| {
                panic
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic".to_string())
            });
            post(move |controller| {
                controller.state.borrow_mut().running = false;
                if let Some(message) = failure {
                    controller.show_banner(format!("{}{message}", strings::UNEXPECTED));
                }
                controller.render();
            });
        });
    }

    fn toggle_theme(&self) {
        let window = self.window();
        let theme = window.global::<Theme>();
        let next = if theme.get_dark() { prefs::Theme::Light } else { prefs::Theme::Dark };
        theme.invoke_set_mode(mode_of(next));
        if let Some(file) = &self.prefs_file {
            if let Err(error) = prefs::write_theme(file, next) {
                eprintln!("theme: could not save preference: {error}");
            }
        }
    }

    /// Text of the window for the dev hooks, a stand-in for Electron's
    /// `document.body.innerText`: the banner, then one line per row.
    pub fn dump(&self) -> serde_json::Value {
        let state = self.state.borrow();
        let view = state.view();
        serde_json::json!({
            "convert": view.convert_label,
            "outdir": view.outdir_label,
            "banner": *self.banner.borrow(),
            "rows": state.rows.iter().map(|row| serde_json::json!({
                "status": row.status.label(),
                "name": state::file_name(&row.input),
                "sub": state::row_subtitle(row),
            })).collect::<Vec<_>>(),
        })
    }

    /// The "Abrir pasta de saída" button, as Electron's uitest reports it.
    pub fn open_outdir_state(&self) -> serde_json::Value {
        let view = self.state.borrow().view();
        serde_json::json!({ "disabled": !view.open_outdir_enabled, "title": view.open_outdir_tooltip })
    }
}

fn mode_of(theme: prefs::Theme) -> ThemeMode {
    match theme {
        prefs::Theme::System => ThemeMode::System,
        prefs::Theme::Light => ThemeMode::Light,
        prefs::Theme::Dark => ThemeMode::Dark,
    }
}

/// Files dragged from Explorer. winit (OLE IDropTarget) reports one
/// HoveredFile per file, then one DroppedFile per file or a single
/// HoveredFileCancelled. There is no cursor position, so the whole window is
/// the drop target and the drop zone only mirrors the hover.
fn handle_drops(app: &AppWindow) {
    let weak = app.as_weak();
    app.window().on_winit_window_event(move |_, event| {
        let Some(app) = weak.upgrade() else { return EventResult::Propagate };
        match event {
            WindowEvent::HoveredFile(_) => app.set_drop_hover(true),
            WindowEvent::HoveredFileCancelled => app.set_drop_hover(false),
            WindowEvent::DroppedFile(path) => {
                app.set_drop_hover(false);
                if let Some(controller) = CONTROLLER.with(|c| c.borrow().clone()) {
                    controller.add_files(&[path.to_string_lossy()]);
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

fn build(bridge: Bridge, prefs_file: Option<PathBuf>) -> Result<(AppWindow, Rc<Controller>), slint::PlatformError> {
    let app = AppWindow::new()?;
    let stored = prefs_file.as_deref().map(prefs::read_theme).unwrap_or_default();
    let globals = app.global::<Theme>();
    globals.invoke_set_mode(mode_of(stored));
    globals.set_reduce_motion(!platform::animations_enabled());

    let rows = Rc::new(VecModel::<RowData>::default());
    app.set_rows(ModelRc::from(rows.clone()));

    let controller = Rc::new(Controller {
        window: app.as_weak(),
        state: RefCell::new(AppState::default()),
        rows,
        banner: RefCell::new(String::new()),
        dialog_dir: RefCell::new(platform::documents_dir().unwrap_or_default()),
        prefs_file,
        bridge: Arc::new(bridge),
        cancels: Arc::new(Cancels::default()),
    });
    CONTROLLER.with(|c| *c.borrow_mut() = Some(controller.clone()));

    macro_rules! on {
        ($setter:ident, |$c:ident $(, $arg:ident)*| $body:expr) => {{
            let weak = Rc::downgrade(&controller);
            app.$setter(move |$($arg),*| {
                if let Some($c) = weak.upgrade() {
                    $body
                }
            });
        }};
    }
    on!(on_pick_files, |c| c.pick_files());
    on!(on_choose_outdir, |c| c.choose_outdir());
    on!(on_reset_outdir, |c| c.reset_outdir());
    on!(on_open_outdir, |c| c.open_outdir());
    on!(on_clear_list, |c| c.clear_list());
    on!(on_convert_all, |c| c.convert_all());
    on!(on_toggle_theme, |c| c.toggle_theme());
    on!(on_cancel_row, |c, id| c.cancel_row(id as u64));
    on!(on_remove_row, |c, id| c.remove_row(id as u64));
    on!(on_reveal_row, |c, id| c.reveal_row(id as u64));

    controller.render();
    Ok((app, controller))
}

pub fn run() -> ExitCode {
    // By default Slint's winit backend picks FemtoVG and falls back to the
    // software renderer by itself (no GPU driver). Dev switch: force one.
    if let Ok(renderer) = std::env::var("MDGUI_RENDERER") {
        let selected = slint::BackendSelector::new().backend_name("winit".into()).renderer_name(renderer).select();
        if let Err(error) = selected {
            eprintln!("md-converter: cannot use renderer from MDGUI_RENDERER: {error}");
            return ExitCode::from(3);
        }
    }

    let bridge = match Bridge::current_exe() {
        Ok(bridge) => bridge,
        Err(error) => {
            eprintln!("md-converter: cannot locate this exe: {error}");
            return ExitCode::from(2);
        }
    };

    let (app, controller) = match build(bridge, prefs::default_file()) {
        Ok(built) => built,
        Err(error) => {
            eprintln!("md-converter: cannot create the window: {error}");
            return ExitCode::from(3);
        }
    };

    // Dev switch for screenshots: MDGUI_THEME=light|dark, never saved.
    if let Some(theme) = std::env::var("MDGUI_THEME").ok().and_then(|v| prefs::Theme::parse(&v)) {
        app.global::<Theme>().invoke_set_mode(mode_of(theme));
    }

    handle_drops(&app);
    crate::devhooks::setup_window_hooks(&app, &controller);

    let result = app.run();
    CONTROLLER.with(|c| c.borrow_mut().take());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("md-converter: {error}");
            ExitCode::from(3)
        }
    }
}

/// Saves the window as a PNG (dev hooks).
pub fn save_png(window: &slint::Window, path: &str) -> Result<(), String> {
    let buffer = window.take_snapshot().map_err(|e| e.to_string())?;
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(buffer.as_bytes()))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
