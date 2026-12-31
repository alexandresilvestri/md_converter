use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("markitdown-bridge-process-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn send(raw: &[u8]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_markitdown-bridge"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(raw).unwrap();
    let done = child.wait_with_output().unwrap();
    assert_eq!(done.status.code(), Some(0));
    serde_json::from_slice(&done.stdout).unwrap()
}

#[test]
fn converts_a_file_with_accents_into_a_new_folder() {
    let dir = scratch("success");
    let input = dir.join("preços ação.csv");
    fs::write(&input, "Produto;Preço\nCadeira;199,90\n").unwrap();
    let output = dir.join("saída").join("preços ação.md");
    let response = send(json!({ "input": input, "output": output }).to_string().as_bytes());
    assert_eq!(response["ok"], true, "{response}");
    let markdown = fs::read_to_string(&output).unwrap();
    assert_eq!(response["bytes"], markdown.len());
    assert!(markdown.contains("| Cadeira | 199,90 |"), "{markdown}");
}

#[test]
fn failures_are_responses_with_exit_code_zero() {
    let dir = scratch("failures");
    let broken = dir.join("broken.pdf");
    fs::write(&broken, b"%PDF-1.7\nnot a pdf").unwrap();
    let blocker = dir.join("blocker");
    fs::write(&blocker, b"").unwrap();
    let text = dir.join("a.txt");
    fs::write(&text, b"a").unwrap();
    let request = |input: &PathBuf, output: PathBuf| json!({ "input": input, "output": output }).to_string();

    let cases = [
        ("{not json".to_string(), "INVALID_REQUEST"),
        (request(&dir.join("missing.txt"), dir.join("x.md")), "INPUT_NOT_FOUND"),
        (request(&broken, dir.join("x.md")), "CONVERSION_FAILED"),
        (request(&text, blocker.join("x.md")), "WRITE_FAILED"),
    ];
    for (raw, code) in cases {
        let response = send(raw.as_bytes());
        assert_eq!(response["ok"], false, "{response}");
        assert_eq!(response["code"], code, "{response}");
    }
    assert!(!dir.join("x.md").exists());
}
