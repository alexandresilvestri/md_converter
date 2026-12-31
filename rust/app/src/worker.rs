//! Runs one conversion in a child process (port of `convertFile` in
//! `src/bridge.js`). The child is this same exe started with
//! `--convert-worker`, speaking the bridge's JSON contract over stdin/stdout.
//! A child process, not a thread, because a conversion must be killable
//! (cancel, 5-minute timeout) and a parser crash must not take the window
//! down. Every child joins a Job Object that kills it when the app exits,
//! even if the app crashes.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::strings;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const STDERR_TAIL_LINES: usize = 10;
const POLL: Duration = Duration::from_millis(20);

/// Argument that turns the app exe into a converter worker.
pub const WORKER_FLAG: &str = "--convert-worker";

/// How to start the converter.
#[derive(Clone, Debug)]
pub struct Bridge {
    pub command: PathBuf,
    pub args: Vec<OsString>,
    /// Shown by the self-test, like `resolveBridge().kind` in Electron.
    pub kind: String,
    pub timeout: Duration,
}

impl Bridge {
    /// This exe in worker mode.
    pub fn current_exe() -> std::io::Result<Bridge> {
        Ok(Bridge {
            command: std::env::current_exe()?,
            args: vec![WORKER_FLAG.into()],
            kind: "same exe, worker mode".to_string(),
            timeout: DEFAULT_TIMEOUT,
        })
    }

    pub fn describe(&self) -> Value {
        json!({
            "command": self.command.to_string_lossy(),
            "args": self.args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "kind": self.kind,
        })
    }

    fn shown(&self) -> String {
        self.command.to_string_lossy().into_owned()
    }
}

/// Set from any thread to kill the conversion it was given to.
pub type CancelToken = Arc<AtomicBool>;

fn failure(error: String, code: &str) -> Value {
    json!({ "ok": false, "error": error, "code": code })
}

fn tail(text: &str, lines: usize) -> String {
    let kept: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    kept[kept.len().saturating_sub(lines)..].join("\n")
}

fn read_all(mut stream: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes);
        bytes
    })
}

/// Converts `input` into `output` and returns the bridge's JSON response, or
/// one built here with code `CANCELED`, `TIMEOUT` or `BRIDGE_CRASH`.
pub fn convert_file(bridge: &Bridge, input: &str, output: &Path, cancel: &CancelToken) -> Value {
    let mut command = Command::new(&bridge.command);
    command.args(&bridge.args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return failure(strings::err_spawn(&bridge.shown(), &error.to_string()), "BRIDGE_CRASH"),
    };
    #[cfg(windows)]
    kill_on_exit::assign(&child);

    let stdout = read_all(child.stdout.take().unwrap());
    let stderr = read_all(child.stderr.take().unwrap());
    let request = json!({ "input": input, "output": output.to_string_lossy() }).to_string();
    if let Some(mut stdin) = child.stdin.take() {
        // A child that dies before reading makes this fail (broken pipe); the
        // exit status below tells what happened.
        let _ = stdin.write_all(request.as_bytes());
    }

    let deadline = Instant::now() + bridge.timeout;
    let (mut canceled, mut timed_out) = (false, false);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if !canceled && !timed_out {
            if cancel.load(Ordering::SeqCst) {
                canceled = true;
                let _ = child.kill();
            } else if Instant::now() >= deadline {
                timed_out = true;
                let _ = child.kill();
            }
        }
        std::thread::sleep(POLL);
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();

    if canceled {
        return failure(strings::CANCELED.to_string(), "CANCELED");
    }
    if timed_out {
        return failure(strings::ERR_TIMEOUT.to_string(), "TIMEOUT");
    }
    // Node reports Windows exit codes unsigned (3221225477, not -1073741819).
    let code = status.and_then(|s| s.code()).map(|c| c as u32);
    if code != Some(0) {
        let shown = code.map_or("?".to_string(), |c| c.to_string());
        return failure(strings::err_crash(shown, &bridge.shown(), &tail(&stderr, STDERR_TAIL_LINES)), "BRIDGE_CRASH");
    }
    match serde_json::from_slice::<Value>(&stdout) {
        Ok(response @ Value::Object(_)) => response,
        _ => failure(strings::err_unreadable(&bridge.shown(), &tail(&stderr, STDERR_TAIL_LINES)), "BRIDGE_CRASH"),
    }
}

#[cfg(windows)]
mod kill_on_exit {
    //! One Job Object for the whole app run. Closing its last handle — which
    //! the OS does when this process ends, cleanly or not — kills every
    //! worker still assigned to it (replaces Electron's `killAll()`).
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    struct Job(HANDLE);
    // The handle is only passed to thread-safe Win32 calls.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    fn job() -> Option<&'static Job> {
        static JOB: OnceLock<Option<Job>> = OnceLock::new();
        JOB.get_or_init(|| unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            (ok != 0).then_some(Job(handle))
        })
        .as_ref()
    }

    /// Best effort: if the job cannot be created or joined, the worker still
    /// runs; it just would not be killed if the app crashed mid-conversion.
    pub fn assign(child: &std::process::Child) {
        if let Some(job) = job() {
            unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token() -> CancelToken {
        Arc::new(AtomicBool::new(false))
    }

    fn bridge(command: &str, args: &[&str], timeout: Duration) -> Bridge {
        Bridge {
            command: command.into(),
            args: args.iter().map(OsString::from).collect(),
            kind: "test".into(),
            timeout,
        }
    }

    fn code(response: &Value) -> &str {
        response["code"].as_str().unwrap_or("")
    }

    #[test]
    fn tail_keeps_last_non_empty_lines() {
        assert_eq!(tail("a\n\nb\r\nc\n", 2), "b\nc");
        assert_eq!(tail("", 10), "");
    }

    #[test]
    fn missing_executable_is_bridge_crash_with_antivirus_hint() {
        let response = convert_file(&bridge(r"C:\nope\missing.exe", &[], DEFAULT_TIMEOUT), "a.pdf", Path::new("a.md"), &token());
        assert_eq!(code(&response), "BRIDGE_CRASH");
        assert!(response["error"].as_str().unwrap().contains("antivírus"), "{response}");
    }

    #[cfg(windows)]
    #[test]
    fn nonzero_exit_is_bridge_crash_with_stderr_tail() {
        let response = convert_file(
            &bridge("cmd", &["/c", "echo boom 1>&2 & exit 3"], DEFAULT_TIMEOUT),
            "a.pdf",
            Path::new("a.md"),
            &token(),
        );
        assert_eq!(code(&response), "BRIDGE_CRASH");
        let error = response["error"].as_str().unwrap();
        assert!(error.contains("código 3") && error.contains("boom"), "{error}");
    }

    #[cfg(windows)]
    #[test]
    fn garbage_stdout_is_bridge_crash() {
        let response =
            convert_file(&bridge("cmd", &["/c", "echo not json"], DEFAULT_TIMEOUT), "a.pdf", Path::new("a.md"), &token());
        assert_eq!(code(&response), "BRIDGE_CRASH");
        assert!(response["error"].as_str().unwrap().contains("ilegível"), "{response}");
    }

    #[cfg(windows)]
    #[test]
    fn response_is_passed_through() {
        // Through a file: Rust escapes quotes in arguments the MSVC way (\"),
        // which cmd's echo would print verbatim.
        let reply = std::env::temp_dir().join(format!("md-converter-reply-{}.json", std::process::id()));
        std::fs::write(&reply, r#"{"ok":true,"output":"x.md","bytes":3}"#).unwrap();
        let response = convert_file(
            &bridge("cmd", &["/c", "type", reply.to_str().unwrap()], DEFAULT_TIMEOUT),
            "a.pdf",
            Path::new("x.md"),
            &token(),
        );
        assert_eq!(response, json!({ "ok": true, "output": "x.md", "bytes": 3 }));
    }

    #[cfg(windows)]
    #[test]
    fn slow_child_times_out() {
        let started = Instant::now();
        let response = convert_file(
            &bridge("ping", &["-n", "30", "127.0.0.1"], Duration::from_millis(300)),
            "a.pdf",
            Path::new("a.md"),
            &token(),
        );
        assert_eq!(code(&response), "TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }

    #[cfg(windows)]
    #[test]
    fn cancel_kills_the_child() {
        let cancel = token();
        let flag = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let response =
            convert_file(&bridge("ping", &["-n", "30", "127.0.0.1"], DEFAULT_TIMEOUT), "a.pdf", Path::new("a.md"), &cancel);
        assert_eq!(code(&response), "CANCELED");
        assert_eq!(response["error"], "Cancelada");
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }
}
