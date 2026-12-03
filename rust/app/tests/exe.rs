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
fn selftest_converts_a_folder_and_reports_like_electron() {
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
