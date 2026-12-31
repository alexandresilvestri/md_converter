//! Document → Markdown converter behind a JSON contract: one request
//! `{"input": "...", "output": "..."}` in, one response out —
//! `{"ok": true, "output": "...", "bytes": N}` or
//! `{"ok": false, "error": "...", "code": "..."}` with code `INVALID_REQUEST`,
//! `INPUT_NOT_FOUND`, `UNSUPPORTED_FORMAT`, `CONVERSION_FAILED`, `WRITE_FAILED`
//! or `BRIDGE_CRASH`.
//!
//! [`worker_main`] speaks that contract over stdin/stdout. It is the whole
//! `markitdown-bridge` binary, and the native app runs it in a child process
//! so a conversion can be killed (cancel, timeout) and cannot crash the UI.

mod csv_delimiter;
mod docx_lists;
mod feed;
mod tables;

use std::any::Any;
use std::error::Error;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::process::ExitCode;

use anytomd::{ConversionOptions, ConvertError};
use pdf_oxide::PdfDocument;
use serde_json::{Value, json};

const MAX_ERROR_LEN: usize = 500;

enum Failure {
    Unsupported,
    Failed(String),
}

fn truncate(message: &str) -> String {
    let collapsed = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > MAX_ERROR_LEN {
        let cut: String = collapsed.chars().take(MAX_ERROR_LEN).collect();
        format!("{cut}…")
    } else {
        collapsed
    }
}

fn failure(code: &str, error: impl AsRef<str>) -> Value {
    json!({ "ok": false, "error": truncate(error.as_ref()), "code": code })
}

fn error_chain(error: &dyn Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| text.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string())
}

fn extension_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn convert_pdf(data: Vec<u8>) -> Result<String, Failure> {
    let failed = |error: pdf_oxide::error::Error| Failure::Failed(error_chain(&error));
    let document = PdfDocument::from_bytes(data).map_err(failed)?;
    let count = document.page_count().map_err(failed)?;
    let mut pages = Vec::with_capacity(count);
    for index in 0..count {
        pages.push(document.extract_text(index).map_err(failed)?);
    }
    Ok(pages.join("\n\n").trim().to_string())
}

fn convert_zip(label: &str, data: Vec<u8>) -> Result<String, Failure> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data))
        .map_err(|error| Failure::Failed(error_chain(&error)))?;
    let mut markdown = format!("Content from the zip file `{label}`:\n\n");
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(|name| name.into_owned()) else {
            continue;
        };
        let mut bytes = Vec::new();
        if entry.read_to_end(&mut bytes).is_err() {
            continue;
        }
        if let Ok(content) = convert(&name, &extension_of(&name), bytes) {
            markdown.push_str(&format!("## File: {name}\n\n{}\n\n", content.trim_end()));
        }
    }
    Ok(markdown.trim().to_string())
}

fn convert(label: &str, extension: &str, data: Vec<u8>) -> Result<String, Failure> {
    match extension {
        "pdf" => return convert_pdf(data),
        "zip" => return convert_zip(label, data),
        "xml" | "rss" | "atom" => {
            if let Some(markdown) = feed::convert(&data) {
                return Ok(markdown);
            }
        }
        _ => {}
    }
    let data = match extension {
        "csv" => csv_delimiter::semicolon_to_comma(&data).unwrap_or(data),
        "docx" => docx_lists::apply_style_numbering(&data).unwrap_or(data),
        _ => data,
    };
    anytomd::convert_bytes(&data, extension, &ConversionOptions::default())
            .map(|result| match extension {
                "docx" => tables::separate_from_text(&result.markdown),
                _ => result.markdown,
            })
            .map_err(|error| match error {
                ConvertError::UnsupportedFormat { .. } | ConvertError::FormatNotSupported { .. } => {
                    Failure::Unsupported
                }
                other => Failure::Failed(error_chain(&other)),
            })
}

/// Handles one raw JSON request: converts `input` and writes the Markdown to
/// `output` (creating its folder). Never panics; every failure is a response.
pub fn run(raw: &[u8]) -> Value {
    let request: Value = match serde_json::from_slice(raw) {
        Ok(value) => value,
        Err(error) => return failure("INVALID_REQUEST", format!("Request is not valid JSON: {error}")),
    };
    let (Some(input), Some(output)) = (
        request.get("input").and_then(Value::as_str),
        request.get("output").and_then(Value::as_str),
    ) else {
        return failure("INVALID_REQUEST", r#"Request must contain string fields "input" and "output""#);
    };

    if !Path::new(input).is_file() {
        return failure("INPUT_NOT_FOUND", format!("Input file not found: {input}"));
    }

    let data = match fs::read(input) {
        Ok(data) => data,
        Err(error) => return failure("CONVERSION_FAILED", format!("Could not read input file: {error}")),
    };

    let extension = extension_of(input);
    let converted = panic::catch_unwind(AssertUnwindSafe(|| convert(input, &extension, data)))
        .unwrap_or_else(|payload| Err(Failure::Failed(format!("panic: {}", panic_message(payload)))));
    let markdown = match converted {
        Ok(markdown) => markdown,
        Err(Failure::Unsupported) => {
            let shown = if extension.is_empty() { "(none)".to_string() } else { format!(".{extension}") };
            return failure("UNSUPPORTED_FORMAT", format!("No converter accepted this file (extension {shown})"));
        }
        Err(Failure::Failed(message)) => {
            eprintln!("{message}");
            return failure("CONVERSION_FAILED", message);
        }
    };

    let written = Path::new(output)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| fs::write(output, markdown.as_bytes()));
    if let Err(error) = written {
        return failure("WRITE_FAILED", format!("Could not write output file: {error}"));
    }

    json!({ "ok": true, "output": output, "bytes": markdown.len() })
}

/// Reads one request from stdin until EOF and writes the response to stdout.
/// Exit code 0 whenever a response was written, failures included.
pub fn worker_main() -> ExitCode {
    let mut raw = Vec::new();
    let response = match std::io::stdin().read_to_end(&mut raw) {
        Ok(_) => panic::catch_unwind(|| run(&raw))
            .unwrap_or_else(|payload| failure("BRIDGE_CRASH", panic_message(payload))),
        Err(error) => failure("BRIDGE_CRASH", format!("Could not read request: {error}")),
    };
    let mut stdout = std::io::stdout().lock();
    match stdout.write_all(response.to_string().as_bytes()).and_then(|_| stdout.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A fresh folder per test, so tests can run in parallel.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("markitdown-bridge-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn request(input: &Path, output: &Path) -> Vec<u8> {
        json!({ "input": input, "output": output }).to_string().into_bytes()
    }

    fn code(response: &Value) -> &str {
        response["code"].as_str().unwrap_or("")
    }

    #[test]
    fn malformed_json_is_invalid_request() {
        let response = run(b"{not json");
        assert_eq!(response["ok"], false);
        assert_eq!(code(&response), "INVALID_REQUEST");
    }

    #[test]
    fn missing_fields_are_invalid_request() {
        for raw in [&br#"{"input":"a.csv"}"#[..], br#"{"output":"a.md"}"#, br#"{"input":1,"output":"a.md"}"#] {
            assert_eq!(code(&run(raw)), "INVALID_REQUEST", "{}", String::from_utf8_lossy(raw));
        }
    }

    #[test]
    fn missing_input_is_input_not_found() {
        let dir = scratch("missing");
        let response = run(&request(&dir.join("nope.csv"), &dir.join("nope.md")));
        assert_eq!(code(&response), "INPUT_NOT_FOUND");
    }

    #[test]
    fn unknown_extension_is_unsupported_format() {
        let dir = scratch("unsupported");
        let input = dir.join("data.qqq");
        fs::write(&input, b"whatever").unwrap();
        let response = run(&request(&input, &dir.join("data.md")));
        assert_eq!(code(&response), "UNSUPPORTED_FORMAT");
        assert!(!dir.join("data.md").exists());
    }

    #[test]
    fn corrupted_pdf_is_conversion_failed() {
        let dir = scratch("corrupted");
        let input = dir.join("broken.pdf");
        fs::write(&input, b"%PDF-1.7\nthis is not a pdf").unwrap();
        let response = run(&request(&input, &dir.join("broken.md")));
        assert_eq!(code(&response), "CONVERSION_FAILED");
        assert!(response["error"].as_str().unwrap().chars().count() <= MAX_ERROR_LEN + 1);
    }

    #[test]
    fn success_writes_utf8_and_creates_the_output_folder() {
        let dir = scratch("success");
        let input = dir.join("dados ação.csv");
        fs::write(&input, "nome,cidade\nJoão,São Paulo\n").unwrap();
        let output = dir.join("saída").join("dados ação.md");
        let response = run(&request(&input, &output));
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["output"], output.to_str().unwrap());
        let markdown = fs::read_to_string(&output).unwrap();
        assert!(markdown.contains("São Paulo"), "{markdown}");
        assert_eq!(response["bytes"], markdown.len());
    }

    #[test]
    fn truncate_collapses_whitespace_and_caps_length() {
        assert_eq!(truncate("a \n\t b"), "a b");
        let long = "é".repeat(MAX_ERROR_LEN + 20);
        let cut = truncate(&long);
        assert_eq!(cut.chars().count(), MAX_ERROR_LEN + 1);
        assert!(cut.ends_with('…'));
    }
}
