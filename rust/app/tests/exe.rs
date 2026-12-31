//! End-to-end checks on the built `md-converter` exe: worker mode and the
//! headless self-test, with the real converter.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

const EXE: &str = env!("CARGO_BIN_EXE_md-converter");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("md-converter-exe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn worker_mode_speaks_the_bridge_contract() {
    let dir = scratch("worker");
    let input = dir.join("lista de compras.csv");
    std::fs::write(&input, "item,qtd\nfeijão,2\n").unwrap();
    let output = dir.join("saída").join("lista.md");

    let mut child = Command::new(EXE)
        .arg("--convert-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({ "input": input, "output": output }).to_string();
    child.stdin.take().unwrap().write_all(request.as_bytes()).unwrap();
    let done = child.wait_with_output().unwrap();

    assert!(done.status.success());
    let response: Value = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!(response["ok"], true, "{response}");
    assert!(std::fs::read_to_string(&output).unwrap().contains("feijão"));
}

#[test]
fn selftest_converts_a_folder_and_reports_each_file() {
    let dir = scratch("selftest");
    let inputs = dir.join("entrada");
    let out = dir.join("saída");
    std::fs::create_dir_all(&inputs).unwrap();
    std::fs::write(inputs.join("ação.csv"), "a,b\n1,2\n").unwrap();
    std::fs::write(inputs.join("leia-me.txt"), "olá").unwrap();
    std::fs::write(inputs.join("quebrado.pdf"), "%PDF-1.7 not really").unwrap();
    std::fs::write(inputs.join("notas.md"), "# já é markdown").unwrap();

    let run = Command::new(EXE)
        .env("MDGUI_SELFTEST", &inputs)
        .env("MDGUI_SELFTEST_OUT", &out)
        .output()
        .unwrap();
    let stdout = String::from_utf8(run.stdout).unwrap();

    assert_eq!(run.status.code(), Some(1), "one failure means exit 1\n{stdout}");
    assert!(stdout.starts_with("selftest: bridge = {"), "{stdout}");
    assert!(stdout.contains("selftest: 2/4 succeeded"), "{stdout}");
    assert!(stdout.contains(r#""code":"INVALID_INPUT""#), "{stdout}");
    assert!(stdout.contains(r#""code":"CONVERSION_FAILED""#), "{stdout}");
    let results: Vec<Value> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("result "))
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    assert_eq!(results.len(), 4);
    assert!(results.iter().all(|r| r["input"].as_str().unwrap().starts_with(inputs.to_str().unwrap())));
    assert!(out.join("ação.md").is_file());
    assert!(out.join("leia-me.md").is_file());
}

fn copy_fixtures(inputs: &std::path::Path) {
    for file in std::fs::read_dir("../bridge/tests/fixtures").unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), inputs.join(file.file_name())).unwrap();
    }
}

fn run_window(name: &str, envs: &[(&str, &str)], fill: fn(&std::path::Path)) -> (PathBuf, String) {
    let dir = scratch(name);
    let inputs = dir.join("entrada");
    std::fs::create_dir_all(&inputs).unwrap();
    fill(&inputs);
    let log = dir.join("stdout.txt");
    let errors = dir.join("stderr.txt");
    let mut child = Command::new(EXE)
        .env("APPDATA", &dir)
        .env("MDGUI_RENDERER", "software")
        .env("MDGUI_UITEST", &inputs)
        .env("MDGUI_SHOT", dir.join("window.png"))
        .envs(envs.iter().copied())
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::fs::File::create(&errors).unwrap())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() > deadline {
            child.kill().unwrap();
            panic!("the window did not finish in 90 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let stdout = std::fs::read_to_string(&log).unwrap();
    let stderr = std::fs::read_to_string(&errors).unwrap();
    assert!(status.success(), "{status}\n{stdout}\n{stderr}");
    assert_eq!(stderr, "", "{stdout}");
    (dir, stdout)
}

fn page_text(stdout: &str) -> Value {
    let page = stdout.lines().find_map(|line| line.strip_prefix("uitest: page text = ")).unwrap();
    serde_json::from_str(page).unwrap()
}

fn assert_window_converted_the_fixtures(dir: &std::path::Path, stdout: &str) {
    let page = page_text(stdout);
    let rows = page["rows"].as_array().unwrap();
    let with = |status: &str| rows.iter().filter(|row| row["status"] == status).count();
    assert_eq!((rows.len(), with("concluído"), with("erro")), (12, 11, 1), "{page}");
    let failed = rows.iter().find(|row| row["status"] == "erro").unwrap();
    assert_eq!(failed["name"], "corrompido.pdf");
    assert_eq!(page["convert"], "Converter tudo");
    let markdown = std::fs::read_to_string(dir.join("entrada").join("dados de vendas.md")).unwrap();
    assert!(markdown.contains("| São Paulo | Cadeira | 199.90 |"), "{markdown}");
    assert!(std::fs::read(dir.join("window.png")).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn the_window_converts_a_batch() {
    let (dir, stdout) = run_window("window", &[], copy_fixtures);
    assert_window_converted_the_fixtures(&dir, &stdout);
}

#[test]
fn the_window_accepts_dropped_files() {
    let (dir, stdout) = run_window("drop", &[("MDGUI_UITEST_DROP", "1")], copy_fixtures);
    assert_window_converted_the_fixtures(&dir, &stdout);
}

#[test]
fn the_window_cancels_a_large_file() {
    let (dir, stdout) = run_window("cancel", &[("MDGUI_UITEST_CANCEL", "1")], |inputs| {
        let page = "<p>Um parágrafo com <b>negrito</b> e <a href=\"x\">link</a>.</p>\n".repeat(600_000);
        std::fs::write(inputs.join("grande.html"), page).unwrap();
    });
    let page = page_text(&stdout);
    assert_eq!(page["rows"][0]["status"], "cancelada", "{page}");
    assert_eq!(page["convert"], "Converter tudo");
    assert!(!dir.join("entrada").join("grande.md").exists());
}
