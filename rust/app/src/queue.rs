//! Runs a planned batch with two conversions at a time (port of `runQueue`,
//! `requestCancel` and `resetCancels` in `src/queue.js`).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use crate::jobs::PlannedJob;
use crate::strings;
use crate::worker::{self, Bridge, CancelToken};

pub const CONCURRENCY: usize = 2;

/// One row update, in the same JSON shape Electron sent to the renderer
/// (`conversion-progress`), so self-test logs stay comparable.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Converting { id: u64 },
    Done { id: u64, output: String, output_dir: String, bytes: u64 },
    Error { id: u64, error: String, code: String },
    Canceled { id: u64 },
}

impl Progress {
    pub fn id(&self) -> u64 {
        match self {
            Progress::Converting { id }
            | Progress::Done { id, .. }
            | Progress::Error { id, .. }
            | Progress::Canceled { id } => *id,
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Progress::Converting { id } => json!({ "id": id, "status": "converting" }),
            Progress::Done { id, output, output_dir, bytes } => {
                json!({ "id": id, "status": "done", "output": output, "outputDir": output_dir, "bytes": bytes })
            }
            Progress::Error { id, error, code } => json!({ "id": id, "status": "error", "error": error, "code": code }),
            Progress::Canceled { id } => json!({ "id": id, "status": "canceled" }),
        }
    }
}

/// Final outcome of one job: `{"id": …}` followed by the bridge response
/// fields (`ok`, `output`/`bytes` or `error`/`code`), as in Electron.
pub type JobResult = Value;

fn with_id(id: u64, response: Value) -> JobResult {
    let mut object = Map::new();
    object.insert("id".into(), id.into());
    if let Value::Object(fields) = response {
        object.extend(fields);
    }
    Value::Object(object)
}

/// Cancel requests for the running batch. A job canceled while queued is
/// skipped when a worker reaches it; one already running is killed.
#[derive(Default)]
pub struct Cancels {
    state: Mutex<CancelState>,
}

#[derive(Default)]
struct CancelState {
    requested: HashSet<u64>,
    active: HashMap<u64, CancelToken>,
}

// `request` and `reset` are driven by the window's Cancel buttons (Phase 3).
#[cfg_attr(not(test), allow(dead_code))]
impl Cancels {
    pub fn request(&self, id: u64) {
        let mut state = self.state.lock().unwrap();
        state.requested.insert(id);
        if let Some(token) = state.active.get(&id) {
            token.store(true, Ordering::SeqCst);
        }
    }

    /// Called before and after every batch: a cancel click landing just as
    /// one batch ends must not carry over to the next.
    pub fn reset(&self) {
        let mut state = self.state.lock().unwrap();
        state.requested.clear();
        state.active.clear();
    }

    /// Registers the job as running, unless it was canceled already. Checking
    /// and registering under one lock closes the gap where a cancel could
    /// land between the two.
    fn start(&self, id: u64) -> Option<CancelToken> {
        let mut state = self.state.lock().unwrap();
        if state.requested.contains(&id) {
            return None;
        }
        let token: CancelToken = Arc::new(AtomicBool::new(false));
        state.active.insert(id, token.clone());
        Some(token)
    }

    fn finish(&self, id: u64) {
        self.state.lock().unwrap().active.remove(&id);
    }
}

/// Converts every job, reporting each status change, and returns the results
/// in completion order. `report` is called from the worker threads.
pub fn run_queue(
    planned: &[PlannedJob],
    bridge: &Bridge,
    cancels: &Cancels,
    report: &(dyn Fn(Progress) + Sync),
) -> Vec<JobResult> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(planned.len()));
    let worker = || {
        loop {
            let index = next.fetch_add(1, Ordering::SeqCst);
            let Some(job) = planned.get(index) else { break };
            let result = run_one(job, bridge, cancels, report);
            results.lock().unwrap().push(result);
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..CONCURRENCY.min(planned.len()) {
            scope.spawn(worker);
        }
    });
    results.into_inner().unwrap()
}

fn run_one(job: &PlannedJob, bridge: &Bridge, cancels: &Cancels, report: &(dyn Fn(Progress) + Sync)) -> JobResult {
    let (id, input, output) = match job {
        PlannedJob::Invalid { id, error, .. } => {
            report(Progress::Error { id: *id, error: error.clone(), code: "INVALID_INPUT".into() });
            return with_id(*id, json!({ "ok": false, "error": error, "code": "INVALID_INPUT" }));
        }
        PlannedJob::Ready { id, input, output } => (*id, input, output),
    };
    let Some(token) = cancels.start(id) else {
        report(Progress::Canceled { id });
        return with_id(id, json!({ "ok": false, "error": strings::CANCELED, "code": "CANCELED" }));
    };
    report(Progress::Converting { id });
    let response = worker::convert_file(bridge, input, output, &token);
    cancels.finish(id);

    match response["code"].as_str() {
        Some("CANCELED") => report(Progress::Canceled { id }),
        _ if response["ok"] == true => {
            let written = response["output"].as_str().unwrap_or_default().to_string();
            let output_dir = Path::new(&written).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let bytes = response["bytes"].as_u64().unwrap_or(0);
            report(Progress::Done { id, output: written, output_dir, bytes });
        }
        code => report(Progress::Error {
            id,
            error: response["error"].as_str().unwrap_or_default().to_string(),
            code: code.unwrap_or_default().to_string(),
        }),
    }
    with_id(id, response)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::time::Duration;

    /// A fake converter: `ping` runs ~`seconds` and prints no JSON, which is
    /// enough to exercise scheduling and cancel without the real bridge.
    fn slow_bridge(seconds: u32) -> Bridge {
        Bridge {
            command: "ping".into(),
            args: ["-n", &(seconds + 1).to_string(), "127.0.0.1"].iter().map(OsString::from).collect(),
            kind: "test".into(),
            timeout: Duration::from_secs(30),
        }
    }

    fn ready(id: u64) -> PlannedJob {
        PlannedJob::Ready { id, input: format!("in{id}.pdf"), output: PathBuf::from(format!("out{id}.md")) }
    }

    #[test]
    fn invalid_jobs_report_invalid_input_without_spawning() {
        let planned = [PlannedJob::Invalid { id: 7, input: "x".into(), error: "Arquivo não encontrado".into() }];
        let updates = Mutex::new(Vec::new());
        let results = run_queue(&planned, &slow_bridge(10), &Cancels::default(), &|p| updates.lock().unwrap().push(p));
        assert_eq!(
            results,
            [json!({ "id": 7, "ok": false, "error": "Arquivo não encontrado", "code": "INVALID_INPUT" })]
        );
        assert_eq!(
            updates.into_inner().unwrap(),
            [Progress::Error { id: 7, error: "Arquivo não encontrado".into(), code: "INVALID_INPUT".into() }]
        );
    }

    #[test]
    fn cancel_skips_queued_and_kills_running_jobs() {
        let cancels = Cancels::default();
        let planned = [ready(0), ready(1), ready(2)];
        let updates = Mutex::new(Vec::new());
        // Job 2 is canceled before it starts; jobs 0 and 1 once they run.
        cancels.request(2);
        let results = std::thread::scope(|scope| {
            let runner = scope.spawn(|| {
                run_queue(&planned, &slow_bridge(20), &cancels, &|p| updates.lock().unwrap().push(p))
            });
            std::thread::sleep(Duration::from_millis(400));
            cancels.request(0);
            cancels.request(1);
            runner.join().unwrap()
        });
        assert_eq!(results.len(), 3);
        assert!(results.iter().all(|r| r["code"] == "CANCELED"), "{results:?}");
        let updates = updates.into_inner().unwrap();
        for id in 0..3 {
            assert!(updates.contains(&Progress::Canceled { id }), "{updates:?}");
        }
        assert!(!updates.contains(&Progress::Converting { id: 2 }), "{updates:?}");
    }

    #[test]
    fn runs_two_at_a_time() {
        let planned = [ready(0), ready(1), ready(2), ready(3)];
        let started = std::time::Instant::now();
        let results = run_queue(&planned, &slow_bridge(1), &Cancels::default(), &|_| {});
        // Four ~1 s jobs, two lanes: about 2 s, not 4 s and not 1 s.
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(1800) && elapsed < Duration::from_millis(3500), "{elapsed:?}");
        assert_eq!(results.len(), 4);
    }

    #[test]
    fn reset_forgets_previous_cancels() {
        let cancels = Cancels::default();
        cancels.request(0);
        cancels.reset();
        assert!(cancels.start(0).is_some());
    }
}
