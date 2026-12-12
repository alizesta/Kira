//! One bounded process runner: scrubbed environment, no stdin, merged output kept as a bounded
//! tail, deadline + cancel polling, whole process-tree termination.
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        report_exit(
            &self.observer,
            ProcessExitKind::NativeWorker,
            self.worker_name,
            None,
        );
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
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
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

fn kill_tree(child: &mut Child) -> Option<i32> {
    #[cfg(unix)]
    {
        // SAFETY: killpg on the child's own group; the child was spawned as a group leader.
        unsafe {
            libc::killpg(child.id() as i32, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .output();
    }
    let _ = child.kill();
    child.wait().ok().and_then(|status| status.code())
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
    for key in ENV_ALLOW {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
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
    let ring = Arc::new(Mutex::new(Ring::default()));
    let mut readers = Vec::new();
    if let Some(o) = child.stdout.take() {
        readers.push(drain(o, ring.clone(), max_capture, Arc::clone(&observer), "kode_stdout_reader"));
    }
    if let Some(e) = child.stderr.take() {
        readers.push(drain(e, ring.clone(), max_capture, Arc::clone(&observer), "kode_stderr_reader"));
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
                let code = kill_tree(&mut child);
                report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
                break Exit::Code(-1);
            }
        }
        if cancel.load(Ordering::SeqCst) {
            let code = kill_tree(&mut child);
            report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
            break Exit::Cancelled;
        }
        if start.elapsed() >= timeout {
            let code = kill_tree(&mut child);
            report_exit(&observer, ProcessExitKind::ChildProcess, "kode_command", code);
            break Exit::Timeout;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    for r in readers {
        let _ = r.join();
    }
    let g = ring.lock().unwrap_or_else(|e| e.into_inner());
    let bytes: Vec<u8> = g.buf.iter().copied().collect();
    Output {
        exit,
        tail: String::from_utf8_lossy(&bytes).into_owned(),
        truncated: g.truncated,
    }
}
