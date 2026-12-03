mod docx_lists;
mod feed;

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
        "docx" => docx_lists::apply_style_numbering(&data).unwrap_or(data),
        _ => data,
    };
    anytomd::convert_bytes(&data, extension, &ConversionOptions::default())
            .map(|result| result.markdown)
            .map_err(|error| match error {
                ConvertError::UnsupportedFormat { .. } | ConvertError::FormatNotSupported { .. } => {
                    Failure::Unsupported
                }
                other => Failure::Failed(error_chain(&other)),
            })
}

fn run(raw: &[u8]) -> Value {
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

fn main() -> ExitCode {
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
