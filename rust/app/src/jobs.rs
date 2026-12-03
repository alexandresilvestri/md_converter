//! Batch planning: validates every requested file and reserves a unique
//! output path for each one before any conversion starts (port of `planJobs`
//! in `src/queue.js`). Reserving up front matters: with two conversions in
//! flight, an exists-check at write time would race.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::strings;

/// Extensions the app accepts. Keep in sync with the drop-zone caption and
/// the format list in README.md.
pub const SUPPORTED_EXTENSIONS: [&str; 12] =
    ["pdf", "docx", "pptx", "xlsx", "xls", "csv", "json", "xml", "html", "htm", "txt", "zip"];

/// One file the user asked to convert.
#[derive(Clone, Debug)]
pub struct JobRequest {
    pub id: u64,
    pub input: String,
    /// `None` (or empty): write next to the input file.
    pub output_dir: Option<String>,
}

/// A job after validation: either ready with its reserved output path, or
/// rejected with a user-facing reason.
#[derive(Clone, Debug, PartialEq)]
pub enum PlannedJob {
    Ready { id: u64, input: String, output: PathBuf },
    Invalid { id: u64, input: String, error: String },
}

/// Lowercased extension without the dot, "" when there is none.
fn extension_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

pub fn plan_jobs(jobs: &[JobRequest]) -> Vec<PlannedJob> {
    let mut claimed: HashSet<String> = HashSet::new();
    jobs.iter()
        .map(|job| {
            let invalid = |error: String| PlannedJob::Invalid { id: job.id, input: job.input.clone(), error };
            if job.input.is_empty() {
                return invalid(strings::ERR_INVALID_PATH.to_string());
            }
            let input = Path::new(&job.input);
            let Ok(metadata) = std::fs::metadata(input) else {
                return invalid(strings::ERR_NOT_FOUND.to_string());
            };
            if !metadata.is_file() {
                return invalid(strings::ERR_NOT_FILE.to_string());
            }
            let extension = extension_of(input);
            if !SUPPORTED_EXTENSIONS.contains(&extension.as_str()) {
                let shown = if extension.is_empty() { "(?)" } else { extension.as_str() };
                return invalid(strings::err_unsupported(shown));
            }

            let dir = match job.output_dir.as_deref() {
                Some(dir) if !dir.is_empty() => PathBuf::from(dir),
                _ => input.parent().map(Path::to_path_buf).unwrap_or_default(),
            };
            let base = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let mut candidate = dir.join(format!("{base}.md"));
            let mut suffix = 1;
            while claimed.contains(&key(&candidate)) || candidate.exists() {
                candidate = dir.join(format!("{base} ({suffix}).md"));
                suffix += 1;
            }
            claimed.insert(key(&candidate));
            PlannedJob::Ready { id: job.id, input: job.input.clone(), output: candidate }
        })
        .collect()
}

/// Windows paths are case-insensitive: `Report.md` and `report.md` collide.
fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md-converter-jobs-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn request(id: u64, input: &Path, output_dir: Option<&Path>) -> JobRequest {
        JobRequest {
            id,
            input: input.to_string_lossy().into_owned(),
            output_dir: output_dir.map(|d| d.to_string_lossy().into_owned()),
        }
    }

    fn output(job: &PlannedJob) -> PathBuf {
        match job {
            PlannedJob::Ready { output, .. } => output.clone(),
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    fn error(job: &PlannedJob) -> String {
        match job {
            PlannedJob::Invalid { error, .. } => error.clone(),
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn rejects_bad_inputs_with_user_messages() {
        let dir = scratch("invalid");
        fs::write(dir.join("notes.md"), "x").unwrap();
        fs::write(dir.join("LICENSE"), "x").unwrap();
        let planned = plan_jobs(&[
            JobRequest { id: 0, input: String::new(), output_dir: None },
            request(1, &dir.join("missing.pdf"), None),
            request(2, &dir, None),
            request(3, &dir.join("notes.md"), None),
            request(4, &dir.join("LICENSE"), None),
        ]);
        assert_eq!(error(&planned[0]), "Caminho de arquivo inválido");
        assert_eq!(error(&planned[1]), "Arquivo não encontrado");
        assert_eq!(error(&planned[2]), "Não é um arquivo (pastas não são suportadas)");
        assert_eq!(error(&planned[3]), "Tipo de arquivo não suportado: .md");
        assert_eq!(error(&planned[4]), "Tipo de arquivo não suportado: .(?)");
        let ids: Vec<u64> = planned
            .iter()
            .map(|job| match job {
                PlannedJob::Ready { id, .. } | PlannedJob::Invalid { id, .. } => *id,
            })
            .collect();
        assert_eq!(ids, [0, 1, 2, 3, 4]);
    }

    #[test]
    fn extension_check_ignores_case() {
        let dir = scratch("case");
        fs::write(dir.join("Relatório.PDF"), "x").unwrap();
        let planned = plan_jobs(&[request(0, &dir.join("Relatório.PDF"), None)]);
        assert_eq!(output(&planned[0]), dir.join("Relatório.md"));
    }

    #[test]
    fn writes_next_to_input_or_into_chosen_folder() {
        let dir = scratch("dirs");
        let out = dir.join("saída");
        fs::write(dir.join("a.csv"), "x").unwrap();
        let planned = plan_jobs(&[
            request(0, &dir.join("a.csv"), None),
            JobRequest { id: 1, input: dir.join("a.csv").to_string_lossy().into_owned(), output_dir: Some(String::new()) },
        ]);
        assert_eq!(output(&planned[0]), dir.join("a.md"));
        assert_eq!(output(&planned[1]), dir.join("a (1).md"), "same batch reserves a.md already");
        let planned = plan_jobs(&[request(2, &dir.join("a.csv"), Some(&out))]);
        assert_eq!(output(&planned[0]), out.join("a.md"));
    }

    #[test]
    fn never_reuses_existing_or_reserved_names_case_insensitively() {
        let dir = scratch("collisions");
        fs::write(dir.join("report.md"), "already here").unwrap();
        fs::write(dir.join("report.pdf"), "x").unwrap();
        fs::write(dir.join("REPORT.docx"), "x").unwrap();
        fs::write(dir.join("report.tar.zip"), "x").unwrap();
        let planned = plan_jobs(&[
            request(0, &dir.join("report.pdf"), None),
            request(1, &dir.join("REPORT.docx"), None),
            request(2, &dir.join("report.tar.zip"), None),
        ]);
        assert_eq!(output(&planned[0]), dir.join("report (1).md"));
        assert_eq!(output(&planned[1]), dir.join("REPORT (2).md"));
        assert_eq!(output(&planned[2]), dir.join("report.tar.md"));
        assert_eq!(fs::read_to_string(dir.join("report.md")).unwrap(), "already here");
    }
}
