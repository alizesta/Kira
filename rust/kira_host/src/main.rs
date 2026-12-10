//! `kira-hostd`: the Rust host over stdio (one JSON request per line in, one JSON line out;
//! events are interleaved as their own lines). A Tauri shell calls the same `Host`.
use kira_app::diagnostics::HealthStatus;
use kira_host::bootstrap::{iso_now, Host, HostConfig};
use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn write_redacted_panic_notice(output: &mut impl Write) -> std::io::Result<()> {
    writeln!(output, "kira-hostd: panic captured; details redacted")
}

fn write_line(output: &mut impl Write, line: &str) -> std::io::Result<()> {
    writeln!(output, "{line}")?;
    output.flush()
}

fn drain_events_until_stopped(
    host: Arc<Host>,
    output: Arc<Mutex<std::io::Stdout>>,
    stop: Arc<AtomicBool>,
) -> Result<(), ()> {
    while !stop.load(Ordering::Acquire) {
        for line in host.drain_events(&iso_now()) {
            let mut writer = output.lock().map_err(|_| ())?;
            write_line(&mut *writer, &line).map_err(|_| ())?;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn main() -> ExitCode {
    // Install a redacting fallback before Host::start; the Crash Evidence hook
    // is installed only after the Runtime-owned queue is ready.
    std::panic::set_hook(Box::new(|_| {
        let stderr = std::io::stderr();
        let mut output = stderr.lock();
        let _ = write_redacted_panic_notice(&mut output);
    }));

    let dir = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("kira-data"));
    let mut cfg = HostConfig::new(dir);
    if let Ok(p) = std::env::var("KIRA_NETWORK_POLICY") {
        cfg.network_policy = Some(p);
    }
    let (host, mut runtime) = match Host::start(cfg) {
        Ok((h, rt)) => (Arc::new(h), rt),
        Err(e) => {
            eprintln!("kira-hostd: cannot start: {e}");
            return ExitCode::from(2);
        }
    };

    if let Err(error) = host.install_crash_evidence_panic_hook() {
        eprintln!("kira-hostd: cannot install crash evidence hook: {error}");
        host.close();
        runtime.shutdown();
        return ExitCode::from(3);
    }

    let startup_health = host.startup_health_handle();
    let startup_healthy = host
        .diagnostics_handle()
        .check_health(Some("hostd-startup"))
        .is_ok_and(|run| run.snapshot.complete && run.snapshot.overall == HealthStatus::Healthy);
    if !startup_healthy || startup_health.mark_healthy().is_err() {
        eprintln!("kira-hostd: startup health acknowledgement failed");
        host.close();
        runtime.shutdown();
        return ExitCode::from(4);
    }

    let out = Arc::new(Mutex::new(std::io::stdout()));
    let stop = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = sync_channel(1);
    let worker_host = Arc::clone(&host);
    let worker_output = Arc::clone(&out);
    let worker_stop = Arc::clone(&stop);
    let crash_evidence = host.crash_evidence_handle();
    let event_worker = match std::thread::Builder::new()
        .name("kira-host-event-drain".to_owned())
        .spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                drain_events_until_stopped(worker_host, worker_output, worker_stop)
            }));
            let worker_succeeded = matches!(result, Ok(Ok(())));
            let exit_code = Some(if worker_succeeded { 0 } else { 1 });
            let _ = crash_evidence.try_record_worker_exit("host_event_drainer", exit_code);
            let _ = done_tx.send(worker_succeeded);
        }) {
        Ok(worker) => worker,
        Err(error) => {
            eprintln!("kira-hostd: cannot start event worker: {error}");
            host.close();
            runtime.shutdown();
            return ExitCode::from(3);
        }
    };

    let mut io_succeeded = true;
    for input in std::io::stdin().lock().lines() {
        let line = match input {
            Ok(line) => line,
            Err(_) => {
                io_succeeded = false;
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let response = host.handle(&line);
        let output_succeeded = out
            .lock()
            .map(|mut writer| write_line(&mut *writer, &response).is_ok())
            .unwrap_or(false);
        if !output_succeeded {
            io_succeeded = false;
            break;
        }
    }

    stop.store(true, Ordering::Release);
    let event_worker_stopped = match done_rx.recv_timeout(Duration::from_millis(250)) {
        Ok(worker_succeeded) => {
            let joined = event_worker.join().is_ok();
            worker_succeeded && joined
        },
        Err(_) => {
            // A blocked stdout writer must not hold host Runtime shutdown indefinitely.
            drop(event_worker);
            false
        }
    };
    host.close();
    runtime.shutdown();
    if !io_succeeded || !event_worker_stopped || startup_health.mark_clean_shutdown().is_err() {
        eprintln!("kira-hostd: clean-shutdown acknowledgement failed");
        return ExitCode::from(5);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{write_line, write_redacted_panic_notice};
    use std::io::{self, Write};

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }
    }

    #[test]
    fn response_line_writer_propagates_broken_pipe_errors() {
        assert!(write_line(&mut FailingWriter, "response").is_err());
    }

    #[test]
    fn redacted_panic_fallback_emits_only_a_fixed_payload_free_notice() {
        let mut output = Vec::new();
        write_redacted_panic_notice(&mut output).expect("write fixed notice");
        let notice = String::from_utf8(output).expect("UTF-8 notice");
        assert_eq!(notice, "kira-hostd: panic captured; details redacted\n");
        assert!(!notice.contains("secret panic payload"));
    }

    #[test]
    fn redacted_panic_fallback_returns_io_errors_without_panicking() {
        assert!(write_redacted_panic_notice(&mut FailingWriter).is_err());
    }
}
