//! One bounded process runner: scrubbed environment, no stdin, merged output kept as a bounded
//! tail, deadline + cancel polling, whole process-tree termination.
use std::collections::VecDeque;
use std::io::{self, Read};
use std::ffi::OsString;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long readers may take to reach EOF after the root process exits before descendants are
/// considered to be holding inherited pipe handles.
const READER_JOIN_GRACE: Duration = Duration::from_millis(250);
/// Additional wait after terminating the process tree.
const READER_AFTER_KILL_GRACE: Duration = Duration::from_millis(750);

const ENV_ALLOW: [&str; 8] = [
    "PATH",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "HOME",
    "USERPROFILE",
    "LANG",
    "PYTHONIOENCODING",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessExitKind {
    NativeWorker,
    ChildProcess,
}

pub type ProcessExitObserver =
    Arc<dyn Fn(ProcessExitKind, &str, Option<i32>) + Send + Sync + 'static>;

fn report_exit(
    observer: &ProcessExitObserver,
    kind: ProcessExitKind,
    name: &'static str,
    code: Option<i32>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        observer(kind, name, code);
    }));
}

struct ProcessWorkerExitGuard {
    observer: ProcessExitObserver,
    worker_name: &'static str,
}

impl Drop for ProcessWorkerExitGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            report_exit(
                &self.observer,
                ProcessExitKind::NativeWorker,
                self.worker_name,
                Some(1),
            );
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Exit {
    Code(i32),
    Timeout,
    Cancelled,
    SpawnFailed(String),
}

#[derive(Debug)]
pub struct Output {
    pub exit: Exit,
    pub tail: String,
    pub truncated: bool,
}

#[derive(Default)]
struct Ring {
    buf: VecDeque<u8>,
    truncated: bool,
}

fn drain(
    mut r: impl Read + Send + 'static,
    ring: Arc<Mutex<Ring>>,
    cap: usize,
    observer: ProcessExitObserver,
    worker_name: &'static str,
) -> io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name(worker_name.to_owned()).spawn(move || {
        let _exit_guard = ProcessWorkerExitGuard { observer, worker_name };
        let mut block = [0u8; 8192];
        while let Ok(n) = r.read(&mut block) {
            if n == 0 {
                break;
            }
            let mut g = ring.lock().unwrap_or_else(|e| e.into_inner());
            g.buf.extend(&block[..n]);
            while g.buf.len() > cap {
                g.buf.pop_front();
                g.truncated = true;
            }
        }
    })
}

#[cfg(windows)]
struct ProcessJob(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl ProcessJob {
    fn create() -> Option<Self> {
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        // SAFETY: null security attributes and name request an unnamed Job object; the
        // returned HANDLE is checked for null and then owned by `ProcessJob`.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let job = Self(handle);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `job.0` is a live Job HANDLE; `limits` is an initialized bounds-checked
        // structure and its exact byte size is passed for `JobObjectExtendedLimitInformation`.
        let configured = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *mut _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if configured == 0 {
            // SAFETY: configuration failed, we still exclusively own `handle` and must release it.
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(job)
    }

    fn assign(&self, child: &Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        // SAFETY: `self.0` is the owned live Job HANDLE and `child` keeps its process handle
        // open for the duration of the call; a null/failed assignment returns 0/false.
        unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as _) != 0 }
    }

    fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        // SAFETY: `self.0` is a live Job HANDLE owned by this value; terminating all
        // processes in the job is the intended cleanup action.
        unsafe {
            TerminateJobObject(self.0, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for ProcessJob {
    fn drop(&mut self) {
        // KILL_ON_JOB_CLOSE also cleans up any descendant that survived the root process.
        // SAFETY: `self.0` is the owned HANDLE created in `ProcessJob::create`; Drop runs
        // exactly once and no other owner closes this handle.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

struct ProcessTree {
    #[cfg(windows)]
    job: Option<ProcessJob>,
    #[cfg(unix)]
    root_pid: u32,
}

impl ProcessTree {
    #[cfg(windows)]
    fn attach(child: &Child) -> Self {
        // `filter` drops the ProcessJob when assignment fails, and ProcessJob::drop closes the
        // only owned HANDLE; configuration failure already closes it inside `create`.
        let job = ProcessJob::create().filter(|job| job.assign(child));
        Self { job }
    }

    #[cfg(unix)]
    fn attach(child: &Child) -> Self {
        Self { root_pid: child.id() }
    }

    /// Terminates the root process and every descendant, returning the root exit code if known.
    fn terminate(&self, child: &mut Child) -> Option<i32> {
        #[cfg(unix)]
        {
            // SAFETY: killpg on the child's own group; the child was spawned as a group leader.
            unsafe {
                libc::killpg(self.root_pid as i32, libc::SIGKILL);
            }
        }
        #[cfg(windows)]
        {
            match &self.job {
                Some(job) => job.terminate(),
                None => {
                    let _ = Command::new("taskkill")
                        .args(["/T", "/F", "/PID", &child.id().to_string()])
                        .output();
                }
            }
        }
        let _ = child.kill();
        child.wait().ok().and_then(|status| status.code())
    }

    /// Terminates descendants that kept inherited pipes open after the root process already exited.
    fn terminate_descendants(&self, child_id: u32) {
        #[cfg(unix)]
        {
            let _ = child_id;
            // SAFETY: the root was spawned as a process-group leader; its group id is its pid.
            unsafe {
                libc::killpg(self.root_pid as i32, libc::SIGKILL);
            }
        }
        #[cfg(windows)]
        {
            match &self.job {
                Some(job) => job.terminate(),
                None => {
                    let _ = Command::new("taskkill")
                        .args(["/T", "/F", "/PID", &child_id.to_string()])
                        .output();
                }
            }
        }
    }
}

fn join_readers_with_deadline(readers: &[JoinHandle<()>], deadline: Instant) -> bool {
    while Instant::now() < deadline {
        if readers.iter().all(JoinHandle::is_finished) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    readers.iter().all(JoinHandle::is_finished)
}

pub fn run(
    program: &str,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
    max_capture: usize,
    cancel: &AtomicBool,
) -> Output {
    run_with_exit_observer(
        program,
        args,
        cwd,
        timeout,
        max_capture,
        cancel,
        Arc::new(|_, _, _| {}),
    )
}

/// Build the child environment from an explicit allow-list. The lookup is injectable so
/// tests can prove that ambient credentials are never inherited without mutating process env.
fn allowed_environment(
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Vec<(OsString, OsString)> {
    ENV_ALLOW
        .iter()
        .filter_map(|key| lookup(key).map(|value| (OsString::from(key), value)))
        .collect()
}

pub fn run_with_exit_observer(
    program: &str,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
    max_capture: usize,
    cancel: &AtomicBool,
    observer: ProcessExitObserver,
) -> Output {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.envs(allowed_environment(|key| std::env::var_os(key)));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Output {
                exit: Exit::SpawnFailed(e.kind().to_string()),
                tail: String::new(),
                truncated: false,
            }
        }
    };
    let root_pid = child.id();
    let tree = ProcessTree::attach(&child);
    let ring = Arc::new(Mutex::new(Ring::default()));
    let mut readers = Vec::new();
    if let Some(o) = child.stdout.take() {
        match drain(o, ring.clone(), max_capture, Arc::clone(&observer), "kode_stdout_reader") {
            Ok(reader) => readers.push(reader),
            Err(error) => {
                let code = tree.terminate(&mut child);
                report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
                join_readers_with_deadline(&readers, Instant::now() + READER_JOIN_GRACE);
                for reader in readers.drain(..) { if reader.is_finished() { let _ = reader.join(); } }
                return Output { exit: Exit::SpawnFailed(error.kind().to_string()), tail: String::new(), truncated: false };
            }
        }
    }
    if let Some(e) = child.stderr.take() {
        match drain(e, ring.clone(), max_capture, Arc::clone(&observer), "kode_stderr_reader") {
            Ok(reader) => readers.push(reader),
            Err(error) => {
                let code = tree.terminate(&mut child);
                report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
                join_readers_with_deadline(&readers, Instant::now() + READER_JOIN_GRACE);
                for reader in readers.drain(..) { if reader.is_finished() { let _ = reader.join(); } }
                return Output { exit: Exit::SpawnFailed(error.kind().to_string()), tail: String::new(), truncated: false };
            }
        }
    }
    let start = Instant::now();
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", status.code());
                break Exit::Code(status.code().unwrap_or(-1));
            }
            Ok(None) => {}
            Err(_) => {
                let code = tree.terminate(&mut child);
                report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
                break Exit::Code(-1);
            }
        }
        if cancel.load(Ordering::SeqCst) {
            let code = tree.terminate(&mut child);
            report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
            break Exit::Cancelled;
        }
        if start.elapsed() >= timeout {
            let code = tree.terminate(&mut child);
            report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
            break Exit::Timeout;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // Root exit does not imply pipe EOF: a background descendant may hold inherited stdout/stderr.
    // Wait a bounded grace, then terminate the whole job/process group and drain the readers.
    if !join_readers_with_deadline(&readers, Instant::now() + READER_JOIN_GRACE) {
        tree.terminate_descendants(root_pid);
        let _ = join_readers_with_deadline(&readers, Instant::now() + READER_AFTER_KILL_GRACE);
    }
    for r in readers {
        if r.is_finished() {
            let _ = r.join();
        }
    }
    drop(tree);
    let g = ring.lock().unwrap_or_else(|e| e.into_inner());
    let bytes: Vec<u8> = g.buf.iter().copied().collect();
    Output {
        exit,
        tail: String::from_utf8_lossy(&bytes).into_owned(),
        truncated: g.truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn child_environment_inherits_only_the_explicit_allowlist() {
        let parent = [
            ("PATH", OsString::from("/safe/bin")),
            ("SYSTEMROOT", OsString::from("C:\\Windows")),
            ("OPENAI_API_KEY", OsString::from("canary-openai-secret")),
            ("AWS_SECRET_ACCESS_KEY", OsString::from("canary-aws-secret")),
            ("GEMINI_API_KEY", OsString::from("canary-gemini-secret")),
            ("CUSTOM_TOKEN", OsString::from("canary-custom-secret")),
        ];
        let child = allowed_environment(|key| {
            parent.iter().find(|(name, _)| *name == key).map(|(_, value)| value.clone())
        });
        let names: Vec<String> = child.iter().map(|(key, _)| key.to_string_lossy().into_owned()).collect();
        assert!(names.iter().any(|name| name == "PATH"));
        assert!(names.iter().any(|name| name == "SYSTEMROOT"));
        for forbidden in ["OPENAI_API_KEY", "AWS_SECRET_ACCESS_KEY", "GEMINI_API_KEY", "CUSTOM_TOKEN"] {
            assert!(!names.iter().any(|name| name == forbidden), "inherited {forbidden}");
        }
        let values = child.iter().map(|(_, value)| value.to_string_lossy().into_owned()).collect::<Vec<_>>().join("|");
        for canary in ["canary-openai-secret", "canary-aws-secret", "canary-gemini-secret", "canary-custom-secret"] {
            assert!(!values.contains(canary), "leaked {canary}");
        }
    }

    #[test]
    fn process_runner_reports_child_and_pipe_worker_exits() {
        let directory = tempfile::tempdir().unwrap();
        let (program, args) = if cfg!(windows) {
            (
                "cmd",
                vec![
                    "/C".to_owned(),
                    "echo out & echo err 1>&2 & exit /b 23".to_owned(),
                ],
            )
        } else {
            (
                "sh",
                vec![
                    "-c".to_owned(),
                    "printf out; printf err >&2; exit 23".to_owned(),
                ],
            )
        };
        let records = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&records);
        let observer: ProcessExitObserver = Arc::new(move |kind, name, code| {
            observed.lock().unwrap().push((kind, name.to_owned(), code));
        });
        let cancel = AtomicBool::new(false);

        let output = run_with_exit_observer(
            program,
            &args,
            directory.path(),
            Duration::from_secs(5),
            1024,
            &cancel,
            observer,
        );

        assert_eq!(output.exit, Exit::Code(23), "{}", output.tail);
        let records = records.lock().unwrap();
        assert!(records.iter().any(|record| {
            record.0 == ProcessExitKind::ChildProcess
                && record.1 == "kode_command"
                && record.2 == Some(23)
        }));
        // Reader threads exiting on normal EOF are lifecycle, not crash evidence.
        assert!(!records.iter().any(|record| record.0 == ProcessExitKind::NativeWorker));
    }

    #[test]
    fn background_descendant_holding_inherited_pipes_does_not_block_runner() {
        let directory = tempfile::tempdir().unwrap();
        let (program, args) = if cfg!(windows) {
            (
                "cmd",
                vec![
                    "/C".to_owned(),
                    "echo started & start /B ping -n 30 127.0.0.1".to_owned(),
                ],
            )
        } else {
            (
                "sh",
                vec!["-c".to_owned(), "echo started; (sleep 30) & exit 0".to_owned()],
            )
        };
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let output = run(
            program,
            &args,
            directory.path(),
            Duration::from_secs(10),
            4096,
            &cancel,
        );
        let elapsed = started.elapsed();
        assert!(matches!(output.exit, Exit::Code(0)), "unexpected exit: {:?}, tail={}", output.exit, output.tail);
        assert!(
            elapsed < Duration::from_secs(5),
            "runner waited for the background descendant: {elapsed:?}"
        );
        assert!(output.tail.contains("started"), "tail={}", output.tail);
    }

    #[test]
    fn panicking_pipe_reader_is_reported_with_abnormal_exit_code() {
        struct PanickingReader;
        impl Read for PanickingReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                panic!("simulated reader panic");
            }
        }
        let records = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&records);
        let observer: ProcessExitObserver = Arc::new(move |kind, name, code| {
            observed.lock().unwrap().push((kind, name.to_owned(), code));
        });
        let handle = drain(
            PanickingReader,
            Arc::new(Mutex::new(Ring::default())),
            64,
            observer,
            "kode_stdout_reader",
        )
        .expect("spawn reader");
        assert!(handle.join().is_err());
        let records = records.lock().unwrap();
        assert!(records.iter().any(|record| {
            record.0 == ProcessExitKind::NativeWorker
                && record.1 == "kode_stdout_reader"
                && record.2 == Some(1)
        }));
    }
}
