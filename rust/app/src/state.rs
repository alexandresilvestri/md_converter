//! Window state and the rules behind every button (port of the logic in
//! `src/renderer.js`). The Slint UI only draws [`View`]; it never decides.

use std::path::Path;

use crate::jobs::JobRequest;
use crate::queue::Progress;
use crate::strings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Converting,
    Done,
    Error,
    Canceled,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Pending => strings::STATUS_PENDING,
            Status::Converting => strings::STATUS_CONVERTING,
            Status::Done => strings::STATUS_DONE,
            Status::Error => strings::STATUS_ERROR,
            Status::Canceled => strings::STATUS_CANCELED,
        }
    }

    /// Rows "Converter tudo" picks up: never converted, failed or canceled.
    fn convertible(self) -> bool {
        matches!(self, Status::Pending | Status::Error | Status::Canceled)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub input: String,
    pub status: Status,
    /// Error text while `status` is `Error`.
    pub message: String,
    /// Set once `status` is `Done`.
    pub output: Option<String>,
    pub output_dir: Option<String>,
}

/// Everything the window shows that is derived from the state.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub convert_enabled: bool,
    pub convert_label: &'static str,
    pub clear_enabled: bool,
    pub pick_enabled: bool,
    pub choose_outdir_enabled: bool,
    pub reset_outdir_visible: bool,
    pub reset_outdir_enabled: bool,
    pub open_outdir_enabled: bool,
    pub open_outdir_tooltip: String,
    pub outdir_label: String,
    pub outdir_tooltip: String,
}

#[derive(Debug, Default)]
pub struct AppState {
    /// In insertion order, like the renderer's `Map`.
    pub rows: Vec<Row>,
    /// `None`: each file's own folder.
    pub output_dir: Option<String>,
    pub running: bool,
    seq: u64,
}

impl AppState {
    /// Adds files to the list, skipping empty paths and files already waiting
    /// (a converted file can be added again). Returns how many were added.
    pub fn add_files<S: AsRef<str>>(&mut self, paths: &[S]) -> usize {
        let mut queued: Vec<String> =
            self.rows.iter().filter(|row| row.status != Status::Done).map(|row| row.input.clone()).collect();
        let mut added = 0;
        for path in paths {
            let path = path.as_ref();
            if path.is_empty() || queued.iter().any(|q| q == path) {
                continue;
            }
            queued.push(path.to_string());
            self.rows.push(Row {
                id: self.seq,
                input: path.to_string(),
                status: Status::Pending,
                message: String::new(),
                output: None,
                output_dir: None,
            });
            self.seq += 1;
            added += 1;
        }
        added
    }

    pub fn remove(&mut self, id: u64) {
        self.rows.retain(|row| row.id != id);
    }

    pub fn clear(&mut self) {
        self.rows.clear();
    }

    /// The jobs "Converter tudo" sends, in list order.
    pub fn batch(&self) -> Vec<JobRequest> {
        self.rows
            .iter()
            .filter(|row| row.status.convertible())
            .map(|row| JobRequest { id: row.id, input: row.input.clone(), output_dir: self.output_dir.clone() })
            .collect()
    }

    pub fn apply(&mut self, update: &Progress) {
        let Some(row) = self.rows.iter_mut().find(|row| row.id == update.id()) else { return };
        match update {
            Progress::Converting { .. } => row.status = Status::Converting,
            Progress::Canceled { .. } => row.status = Status::Canceled,
            Progress::Done { output, output_dir, .. } => {
                row.status = Status::Done;
                row.output = Some(output.clone());
                row.output_dir = Some(output_dir.clone());
                row.message.clear();
            }
            Progress::Error { error, .. } => {
                row.status = Status::Error;
                row.message = error.clone();
            }
        }
    }

    /// Folders the top "Abrir pasta de saída" button can stand for: the
    /// chosen output folder, or else the distinct folders files went to.
    pub fn output_folders(&self) -> Vec<String> {
        if let Some(dir) = &self.output_dir {
            return vec![dir.clone()];
        }
        let mut dirs: Vec<String> = Vec::new();
        for row in self.rows.iter().filter(|row| row.status == Status::Done) {
            if let Some(dir) = &row.output_dir {
                if !dirs.contains(dir) {
                    dirs.push(dir.clone());
                }
            }
        }
        dirs
    }

    /// While a batch runs, a row offers Cancel if it is still waiting or
    /// converting; outside a batch every row offers Remove.
    pub fn row_cancelable(&self, row: &Row) -> bool {
        self.running && matches!(row.status, Status::Pending | Status::Converting)
    }

    pub fn row_removable(&self) -> bool {
        !self.running
    }

    pub fn view(&self) -> View {
        let folders = self.output_folders();
        View {
            convert_enabled: !self.running && self.rows.iter().any(|row| row.status.convertible()),
            convert_label: if self.running { strings::CONVERTING } else { strings::CONVERT_ALL },
            clear_enabled: !self.running && !self.rows.is_empty(),
            pick_enabled: !self.running,
            choose_outdir_enabled: !self.running,
            reset_outdir_visible: self.output_dir.is_some(),
            reset_outdir_enabled: !self.running,
            open_outdir_enabled: folders.len() == 1,
            open_outdir_tooltip: match folders.len() {
                0 => String::new(),
                1 => folders[0].clone(),
                n => strings::open_outdir_many(n),
            },
            outdir_label: match &self.output_dir {
                Some(dir) => format!("{}{dir}", strings::OUTPUT_PREFIX),
                None => strings::OUTPUT_SAME.to_string(),
            },
            outdir_tooltip: self.output_dir.clone().unwrap_or_default(),
        }
    }
}

/// File name for the row title (the renderer split on `\` and `/` itself).
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Parent folder for the row subtitle, "" for a bare name.
pub fn parent_dir(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or("", |cut| &path[..cut])
}

/// Subtitle of a row: the output name once converted, the error while
/// failed, otherwise the folder the file is in.
pub fn row_subtitle(row: &Row) -> String {
    match row.status {
        Status::Done => format!("→ {}", file_name(row.output.as_deref().unwrap_or_default())),
        Status::Error => row.message.clone(),
        _ => parent_dir(&row.input).to_string(),
    }
}

/// Only the `.md` a conversion produced is ever revealed in Explorer.
pub fn revealable(file: &str) -> bool {
    let path = Path::new(file);
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) && path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(state: &mut AppState, id: u64, dir: &str) {
        let output = format!(r"{dir}\out{id}.md");
        state.apply(&Progress::Done { id, output, output_dir: dir.to_string(), bytes: 1 });
    }

    #[test]
    fn add_files_skips_empty_and_duplicates_of_waiting_rows() {
        let mut state = AppState::default();
        assert_eq!(state.add_files(&[r"C:\a.pdf", "", r"C:\b.pdf", r"C:\a.pdf"]), 2);
        assert_eq!(state.add_files(&[r"C:\a.pdf"]), 0, "a.pdf is still pending");
        done(&mut state, 0, r"C:\");
        assert_eq!(state.add_files(&[r"C:\a.pdf"]), 1, "a converted file can be queued again");
        assert_eq!(state.rows.iter().map(|r| r.id).collect::<Vec<_>>(), [0, 1, 2]);
    }

    #[test]
    fn batch_takes_pending_failed_and_canceled_rows_with_the_output_folder() {
        let mut state = AppState::default();
        state.add_files(&["a.pdf", "b.pdf", "c.pdf", "d.pdf"]);
        done(&mut state, 0, r"C:\x");
        state.apply(&Progress::Error { id: 1, error: "falhou".into(), code: "CONVERSION_FAILED".into() });
        state.apply(&Progress::Canceled { id: 2 });
        state.output_dir = Some(r"D:\saída".into());
        let batch = state.batch();
        assert_eq!(batch.iter().map(|j| j.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(batch.iter().all(|j| j.output_dir.as_deref() == Some(r"D:\saída")));
        assert_eq!(state.rows[1].message, "falhou");
    }

    #[test]
    fn open_outdir_needs_exactly_one_folder() {
        let mut state = AppState::default();
        state.add_files(&["a.pdf", "b.pdf", "c.pdf"]);
        let view = state.view();
        assert!(!view.open_outdir_enabled);
        assert_eq!(view.open_outdir_tooltip, "");

        done(&mut state, 0, r"C:\um");
        done(&mut state, 1, r"C:\um");
        assert!(state.view().open_outdir_enabled);
        assert_eq!(state.view().open_outdir_tooltip, r"C:\um");

        done(&mut state, 2, r"C:\dois");
        let view = state.view();
        assert!(!view.open_outdir_enabled);
        assert!(view.open_outdir_tooltip.starts_with("Os arquivos convertidos estão em 2 pastas"));

        state.output_dir = Some(r"C:\escolhida".into());
        assert_eq!(state.view().open_outdir_tooltip, r"C:\escolhida");
        assert!(state.view().open_outdir_enabled);
    }

    #[test]
    fn running_locks_the_controls() {
        let mut state = AppState::default();
        state.add_files(&["a.pdf"]);
        let idle = state.view();
        assert!(idle.convert_enabled && idle.clear_enabled && idle.pick_enabled);
        assert_eq!(idle.convert_label, "Converter tudo");
        assert_eq!(idle.outdir_label, "Saída: mesma pasta de cada arquivo");
        assert!(!idle.reset_outdir_visible);

        state.running = true;
        state.output_dir = Some(r"C:\out".into());
        let busy = state.view();
        assert!(!busy.convert_enabled && !busy.clear_enabled && !busy.pick_enabled && !busy.choose_outdir_enabled);
        assert_eq!(busy.convert_label, "Convertendo…");
        assert_eq!(busy.outdir_label, r"Saída: C:\out");
        assert!(busy.reset_outdir_visible && !busy.reset_outdir_enabled);
        assert!(state.row_cancelable(&state.rows[0]) && !state.row_removable());
    }

    #[test]
    fn nothing_to_convert_once_everything_is_done() {
        let mut state = AppState::default();
        state.add_files(&["a.pdf"]);
        done(&mut state, 0, r"C:\");
        assert!(!state.view().convert_enabled);
        assert!(state.batch().is_empty());
    }

    #[test]
    fn path_helpers_and_subtitles() {
        assert_eq!(file_name(r"C:\pasta\relatório.docx"), "relatório.docx");
        assert_eq!(file_name("a/b.txt"), "b.txt");
        assert_eq!(parent_dir(r"C:\pasta\relatório.docx"), r"C:\pasta");
        assert_eq!(parent_dir("solto.txt"), "");
        let mut state = AppState::default();
        state.add_files(&[r"C:\pasta\a.pdf"]);
        assert_eq!(row_subtitle(&state.rows[0]), r"C:\pasta");
        done(&mut state, 0, r"C:\pasta");
        assert_eq!(row_subtitle(&state.rows[0]), "→ out0.md");
        assert!(!revealable(r"C:\pasta\nope.md"));
        assert!(!revealable(r"C:\Windows\notepad.exe"));
    }

    #[test]
    fn remove_and_clear() {
        let mut state = AppState::default();
        state.add_files(&["a.pdf", "b.pdf"]);
        state.remove(0);
        assert_eq!(state.rows.len(), 1);
        state.clear();
        assert!(state.rows.is_empty());
        assert_eq!(state.add_files(&["c.pdf"]), 1);
        assert_eq!(state.rows[0].id, 2, "ids are never reused");
    }
}
