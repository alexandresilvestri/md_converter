use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, init_no_event_loop};
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

use super::{AppWindow, Controller, Theme, build};
use crate::prefs;
use crate::queue::Progress;
use crate::worker::Bridge;

const FILES: [&str; 3] = [r"C:\md-converter-test\a.pdf", r"C:\md-converter-test\b.docx", r"C:\md-converter-test\c.csv"];
const CONVERT: &str = "Converter tudo";
const CLEAR: &str = "Limpar lista";
const PICK: &str = "Adicionar arquivos…";
const CHOOSE: &str = "Escolher pasta…";
const OPEN: &str = "Abrir pasta de saída";
const RESET: &str = "Voltar para a pasta de cada arquivo";
const CANCEL: &str = "Cancelar";
const REMOVE: &str = "Remover da lista";
const DARK: &str = "Mudar para o tema escuro";
const LIGHT: &str = "Mudar para o tema claro";

struct Ui {
    app: AppWindow,
    controller: Rc<Controller>,
    prefs: PathBuf,
}

impl Ui {
    fn open(name: &str) -> Ui {
        Ui::open_with(name, None)
    }

    fn open_with(name: &str, stored: Option<prefs::Theme>) -> Ui {
        init_no_event_loop();
        let dir = std::env::temp_dir().join(format!("md-converter-ui-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let prefs = dir.join("preferences.json");
        if let Some(theme) = stored {
            prefs::write_theme(&prefs, theme).unwrap();
        }
        let bridge = Bridge {
            command: dir.join("no-converter.exe"),
            args: Vec::new(),
            kind: "test".into(),
            timeout: Duration::from_secs(1),
        };
        let (app, controller) = build(bridge, Some(prefs.clone())).unwrap();
        app.show().unwrap();
        Ui { app, controller, prefs }
    }

    fn with_files(name: &str) -> Ui {
        let ui = Ui::open(name);
        ui.controller.add_files(&FILES);
        ui
    }

    fn all(&self, label: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.app, label)
            .filter(|element| element.accessible_role() == Some(AccessibleRole::Button))
            .collect()
    }

    fn count(&self, label: &str) -> usize {
        self.all(label).len()
    }

    fn one(&self, label: &str) -> ElementHandle {
        let mut found = self.all(label);
        assert_eq!(found.len(), 1, "buttons labelled {label:?}");
        found.remove(0)
    }

    fn enabled(&self, label: &str) -> bool {
        self.one(label).accessible_enabled().unwrap()
    }

    fn click(&self, label: &str) {
        self.one(label).invoke_accessible_default_action();
    }

    fn update(&self, updates: &[Progress]) {
        for update in updates {
            self.controller.state.borrow_mut().apply(update);
        }
        self.controller.render();
    }

    fn finish(&self) {
        self.controller.state.borrow_mut().running = false;
        self.controller.render();
    }

    fn choose_outdir(&self, dir: &str) {
        self.controller.state.borrow_mut().output_dir = Some(dir.to_string());
        self.controller.render();
    }

    fn press(&self, key: impl Into<slint::SharedString>) {
        let text = key.into();
        self.app.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.app.window().dispatch_event(WindowEvent::KeyReleased { text });
    }

    fn dark(&self) -> bool {
        self.app.global::<Theme>().get_dark()
    }
}

fn done(id: u64, dir: &str) -> Progress {
    Progress::Done { id, output: format!(r"{dir}\saida-{id}.md"), output_dir: dir.into(), bytes: 1 }
}

fn error(id: u64) -> Progress {
    Progress::Error { id, error: "arquivo ruim".into(), code: "CONVERSION_FAILED".into() }
}

#[test]
fn an_empty_window_only_offers_to_add_files() {
    let ui = Ui::open("empty");
    assert!(ui.enabled(PICK));
    assert!(ui.enabled(CHOOSE));
    for label in [CONVERT, CLEAR, OPEN] {
        assert!(!ui.enabled(label), "{label}");
    }
    for label in [RESET, CANCEL, REMOVE] {
        assert_eq!(ui.count(label), 0, "{label}");
    }
}

#[test]
fn files_can_be_removed_one_by_one_or_cleared() {
    let ui = Ui::with_files("remove");
    assert!(ui.enabled(CONVERT));
    assert_eq!(ui.count(REMOVE), 3);
    ui.all(REMOVE)[1].invoke_accessible_default_action();
    let left: Vec<String> = ui.controller.state.borrow().rows.iter().map(|row| row.input.clone()).collect();
    assert_eq!(left, [FILES[0], FILES[2]]);
    ui.click(CLEAR);
    assert_eq!(ui.count(REMOVE), 0);
    assert!(!ui.enabled(CONVERT));
}

#[test]
fn a_running_batch_locks_the_controls_and_offers_cancel() {
    let ui = Ui::with_files("running");
    ui.click(CONVERT);
    assert!(ui.controller.is_running());
    assert_eq!(ui.count(CONVERT), 0);
    for label in ["Convertendo…", PICK, CHOOSE, CLEAR] {
        assert!(!ui.enabled(label), "{label}");
    }
    assert_eq!(ui.count(REMOVE), 0);
    assert_eq!(ui.count(CANCEL), 3);

    ui.update(&[Progress::Converting { id: 0 }, done(1, r"C:\x"), Progress::Canceled { id: 2 }]);
    assert_eq!(ui.count(CANCEL), 1);
    assert_eq!(ui.controller.cancelable_rows(), [0]);
}

#[test]
fn a_finished_batch_can_retry_failures_and_open_the_folder() {
    let ui = Ui::with_files("finished");
    ui.controller.state.borrow_mut().running = true;
    ui.update(&[done(0, r"C:\x"), error(1), Progress::Canceled { id: 2 }]);
    ui.finish();
    assert_eq!(ui.count(CANCEL), 0);
    assert_eq!(ui.count(REMOVE), 3);
    assert!(ui.enabled(CONVERT));
    assert!(ui.enabled(OPEN));
    assert_eq!(ui.count("→ saida-0.md"), 1);
    assert_eq!(ui.controller.state.borrow().batch().len(), 2);
}

#[test]
fn nothing_to_convert_when_everything_is_done() {
    let ui = Ui::with_files("all-done");
    ui.update(&[done(0, r"C:\x"), done(1, r"C:\y"), done(2, r"C:\x")]);
    assert!(!ui.enabled(CONVERT));
    assert!(!ui.enabled(OPEN));
}

#[test]
fn the_output_folder_can_be_reset() {
    let ui = Ui::with_files("outdir");
    ui.choose_outdir(r"C:\saida");
    assert!(ui.enabled(OPEN));
    assert!(ui.enabled(RESET));
    ui.click(RESET);
    assert_eq!(ui.controller.state.borrow().output_dir, None);
    assert_eq!(ui.count(RESET), 0);
    assert!(!ui.enabled(OPEN));
}

#[test]
fn missing_files_and_folders_show_a_banner_until_the_next_action() {
    let ui = Ui::with_files("banner");
    ui.update(&[done(0, r"C:\md-converter-missing")]);
    ui.click("→ saida-0.md");
    assert!(ui.app.get_banner().starts_with("Arquivo não encontrado"), "{}", ui.app.get_banner());
    ui.click(OPEN);
    assert_eq!(ui.app.get_banner(), "Não é uma pasta");
    ui.controller.add_files(&[r"C:\md-converter-test\novo.txt"]);
    assert_eq!(ui.app.get_banner(), "");
}

#[test]
fn the_theme_toggle_is_saved() {
    let ui = Ui::open_with("theme", Some(prefs::Theme::Light));
    assert!(!ui.dark());
    ui.click(DARK);
    assert!(ui.dark());
    assert_eq!(prefs::read_theme(&ui.prefs), prefs::Theme::Dark);
    ui.click(LIGHT);
    assert!(!ui.dark());
    assert_eq!(prefs::read_theme(&ui.prefs), prefs::Theme::Light);
}

#[test]
fn the_keyboard_reaches_and_presses_buttons() {
    let ui = Ui::open_with("keyboard", Some(prefs::Theme::Light));
    ui.press(Key::Tab);
    ui.press(Key::Return);
    assert!(ui.dark());
    ui.press(" ");
    assert!(!ui.dark());
}

#[test]
fn the_demo_shows_every_status() {
    let ui = Ui::open("demo");
    ui.controller.show_demo();
    let dump = ui.controller.dump().to_string();
    for status in ["pendente", "convertendo", "concluído", "erro", "cancelada"] {
        assert!(dump.contains(status), "{status}: {dump}");
    }
    assert_eq!(ui.count(CANCEL), 2);
}
