//! Durable bounded JSONL persistence for redacted telemetry events. Moved out of `kira-core`
//! (BUG-029/042): the kernel keeps only the event contract and redaction; the queue lives in kira-app.
use kira_core::boundary::IntoEnvelope;
use kira_core::telemetry::RuntimeEvent;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Maximum size of a persistent structured telemetry JSONL file.
pub const MAX_TELEMETRY_FILE_BYTES: u64 = 16 * 1024 * 1024;

struct TelemetryFileState {
    file: File,
    bytes_written: u64,
    failed: bool,
}

/// Durable bounded JSONL persistence for already-redacted RuntimeEvent records.
///
/// The caller must open the file for read/append in the ACL-restricted application data
/// directory and transfer exclusive ownership of its handle to this sink. Existing non-empty
/// JSONL files must end at a complete newline boundary.
pub struct JsonlTelemetryFileSink {
    state: Mutex<TelemetryFileState>,
    max_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelemetryFileSinkError {
    InvalidLimit,
    FileUnavailable,
    ExistingFileTooLarge,
    IncompleteLastRecord,
    MalformedRecord,
    InstallFailed,
}

impl std::fmt::Display for TelemetryFileSinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidLimit => "telemetry file size limit is invalid",
            Self::FileUnavailable => "telemetry file is unavailable",
            Self::ExistingFileTooLarge => "existing telemetry file exceeds its size limit",
            Self::IncompleteLastRecord => "existing telemetry file ends with an incomplete JSONL record",
            Self::MalformedRecord => "existing telemetry file contains a malformed JSONL record",
            Self::InstallFailed => "telemetry file sink could not be installed",
        })
    }
}

impl std::error::Error for TelemetryFileSinkError {}

impl IntoEnvelope for TelemetryFileSinkError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "diagnostics.telemetry.invalid_limit",
            Self::FileUnavailable => "diagnostics.telemetry.file_unavailable",
            Self::ExistingFileTooLarge => "diagnostics.telemetry.file_too_large",
            Self::IncompleteLastRecord => "diagnostics.telemetry.incomplete_last_record",
            Self::MalformedRecord => "diagnostics.telemetry.malformed_record",
            Self::InstallFailed => "diagnostics.telemetry.install_failed",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "The telemetry file limit is invalid.",
            Self::FileUnavailable => "The telemetry file is unavailable.",
            Self::ExistingFileTooLarge => "The existing telemetry file exceeds its allowed size.",
            Self::IncompleteLastRecord => "The telemetry file ends with an incomplete record.",
            Self::MalformedRecord => "The telemetry file contains a malformed record.",
            Self::InstallFailed => "The telemetry file sink could not be installed.",
        }
    }
}

fn is_runtime_event_record(value: &serde_json::Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let valid_text = |field: &str, max_bytes: usize| {
        object.get(field).and_then(serde_json::Value::as_str)
            .is_some_and(|value| value.len() <= max_bytes)
    };
    let valid_optional_text = |field: &str, max_bytes: usize| {
        object.get(field).is_some_and(|value| {
            value.is_null()
                || value.as_str().is_some_and(|text| text.len() <= max_bytes)
        })
    };
    let valid_duration = object.get("duration_ms")
        .is_some_and(|value| {
            value.is_null()
                || value.as_f64().is_some_and(|duration| duration.is_finite() && duration >= 0.0)
        });
    let valid_details = object.get("details")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|details| {
            details.len() <= 32 && details.iter().all(|entry| {
                entry.as_array().is_some_and(|pair| {
                    pair.len() == 2
                        && pair[0].as_str().is_some_and(|key| key.len() <= 128)
                        && pair[1].as_str().is_some_and(|value| value.len() <= 1024)
                })
            })
        });

    valid_text("component", 128)
        && valid_text("operation", 128)
        && valid_text("status", 32)
        && valid_duration
        && valid_optional_text("trace_id", 256)
        && valid_details
}

impl JsonlTelemetryFileSink {
    pub fn new(file: File, max_bytes: u64) -> Result<Self, TelemetryFileSinkError> {
        if max_bytes == 0 || max_bytes > MAX_TELEMETRY_FILE_BYTES {
            return Err(TelemetryFileSinkError::InvalidLimit);
        }
        let bytes_written = file.metadata()
            .map_err(|_| TelemetryFileSinkError::FileUnavailable)?
            .len();
        if bytes_written > max_bytes {
            return Err(TelemetryFileSinkError::ExistingFileTooLarge);
        }
        let mut file = file;
        if bytes_written > 0 {
            file.seek(SeekFrom::Start(0))
                .map_err(|_| TelemetryFileSinkError::FileUnavailable)?;
            let mut contents = Vec::new();
            (&mut file)
                .take(max_bytes.saturating_add(1))
                .read_to_end(&mut contents)
                .map_err(|_| TelemetryFileSinkError::FileUnavailable)?;
            if contents.len() as u64 > max_bytes {
                return Err(TelemetryFileSinkError::ExistingFileTooLarge);
            }
            if contents.len() as u64 != bytes_written {
                return Err(TelemetryFileSinkError::FileUnavailable);
            }
            if contents.last() != Some(&b'\n') {
                return Err(TelemetryFileSinkError::IncompleteLastRecord);
            }
            for line in contents[..contents.len() - 1].split(|byte| *byte == b'\n') {
                let valid_record = serde_json::from_slice::<serde_json::Value>(line)
                    .ok()
                    .is_some_and(|value| is_runtime_event_record(&value));
                if !valid_record {
                    return Err(TelemetryFileSinkError::MalformedRecord);
                }
            }
        }
        file.seek(SeekFrom::End(0))
            .map_err(|_| TelemetryFileSinkError::FileUnavailable)?;
        Ok(Self {
            state: Mutex::new(TelemetryFileState {
                file,
                bytes_written,
                failed: false,
            }),
            max_bytes,
        })
    }

    /// Read a bounded, chronological tail of the already-redacted telemetry JSONL file.
    /// The same lock serializes this read with appends so the shared file cursor is safe.
    pub fn recent(&self, limit: usize) -> Result<Vec<serde_json::Value>, String> {
        let limit = limit.clamp(1, 100);
        let mut state = self.state.lock().map_err(|_| "telemetry log is busy".to_owned())?;
        let end = state.file.seek(SeekFrom::End(0))
            .map_err(|_| "telemetry log is unavailable".to_owned())?;
        let bytes_to_read = end.min(256 * 1024);
        let start = end.saturating_sub(bytes_to_read);
        state.file.seek(SeekFrom::Start(start))
            .map_err(|_| "telemetry log is unavailable".to_owned())?;
        let mut bytes = Vec::with_capacity(bytes_to_read as usize);
        (&mut state.file).take(bytes_to_read).read_to_end(&mut bytes)
            .map_err(|_| "telemetry log is unavailable".to_owned())?;
        state.file.seek(SeekFrom::End(0))
            .map_err(|_| "telemetry log is unavailable".to_owned())?;

        if start > 0 {
            let Some(first_record) = bytes.iter().position(|byte| *byte == b'\n') else {
                return Ok(Vec::new());
            };
            bytes.drain(..=first_record);
        }

        let mut records = Vec::new();
        for line in bytes.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) else {
                continue;
            };
            if is_runtime_event_record(&value) {
                records.push(value);
            }
        }
        let skip = records.len().saturating_sub(limit);
        Ok(records.into_iter().skip(skip).collect())
    }

    fn record(&self, event: RuntimeEvent) -> Result<(), ()> {
        let event = kira_core::telemetry::sanitize_event(event);
        let mut line = serde_json::to_vec(&event).map_err(|_| ())?;
        line.push(b'\n');
        let record_bytes = u64::try_from(line.len()).map_err(|_| ())?;
        let mut state = self.state.lock().map_err(|_| ())?;
        if state.failed {
            return Err(());
        }
        let current_size = match state.file.seek(SeekFrom::End(0)) {
            Ok(size) => size,
            Err(_) => {
                state.failed = true;
                return Err(());
            }
        };
        if current_size != state.bytes_written {
            state.failed = true;
            return Err(());
        }
        let Some(next_size) = state.bytes_written.checked_add(record_bytes) else {
            state.failed = true;
            return Err(());
        };
        if next_size > self.max_bytes {
            state.failed = true;
            return Err(());
        }
        if state.file.write_all(&line).is_err() {
            state.failed = true;
            return Err(());
        }
        if state.file.sync_data().is_err() {
            state.failed = true;
            return Err(());
        }
        state.bytes_written = next_size;
        Ok(())
    }
}

/// Installs a bounded durable JSONL telemetry sink. The file handle must have
/// been opened securely by the host; producers still only enqueue to memory.
pub fn install_jsonl_file_sink(
    file: File,
    max_bytes: u64,
) -> Result<(), TelemetryFileSinkError> {
    install_jsonl_file_sink_with_reader(file, max_bytes).map(|_| ())
}

/// Install the writer and return a shared, bounded read-only tail interface for
/// the Harness diagnostics capability. The returned handle never exposes the file path.
pub fn install_jsonl_file_sink_with_reader(
    file: File,
    max_bytes: u64,
) -> Result<Arc<JsonlTelemetryFileSink>, TelemetryFileSinkError> {
    let sink = Arc::new(JsonlTelemetryFileSink::new(file, max_bytes)?);
    let writer = Arc::clone(&sink);
    if kira_app::telemetry_runtime::install_sink(move |event| {
        if writer.record(event).is_err() {
            kira_app::telemetry_runtime::record_sink_failure();
        }
    }) {
        Ok(sink)
    } else {
        Err(TelemetryFileSinkError::InstallFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static NEXT_TEST_FILE_ID: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn telemetry_file_sink_errors_translate_to_safe_envelopes() {
        let cases = [
            (
                TelemetryFileSinkError::InvalidLimit,
                "diagnostics.telemetry.invalid_limit",
            ),
            (
                TelemetryFileSinkError::FileUnavailable,
                "diagnostics.telemetry.file_unavailable",
            ),
            (
                TelemetryFileSinkError::ExistingFileTooLarge,
                "diagnostics.telemetry.file_too_large",
            ),
            (
                TelemetryFileSinkError::IncompleteLastRecord,
                "diagnostics.telemetry.incomplete_last_record",
            ),
            (
                TelemetryFileSinkError::MalformedRecord,
                "diagnostics.telemetry.malformed_record",
            ),
            (
                TelemetryFileSinkError::InstallFailed,
                "diagnostics.telemetry.install_failed",
            ),
        ];

        for (error, expected_code) in cases {
            let envelope = error.to_envelope(None);
            assert_eq!(envelope.code, expected_code);
            assert!(!envelope.message.contains("A:"));
            assert!(!envelope.message.contains("/"));
        }
    }

    #[test]
    fn jsonl_telemetry_sink_rejects_malformed_existing_records() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-malformed-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{not-json}\n").expect("write malformed JSONL");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open malformed JSONL");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::MalformedRecord)
        ));
        fs::remove_file(&path).expect("remove malformed JSONL");

        fs::write(
            &path,
            b"{\"component\":[],\"operation\":\"request\",\"status\":\"ok\",\"duration_ms\":null,\"trace_id\":null,\"details\":[]}\n",
        ).expect("write wrong-shaped telemetry event");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open wrong-shaped telemetry event");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::MalformedRecord)
        ));
        fs::remove_file(path).expect("remove wrong-shaped telemetry event");
        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-negative-duration-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(
            &path,
            b"{\"component\":\"provider\",\"operation\":\"request\",\"status\":\"error\",\"duration_ms\":-1,\"trace_id\":null,\"details\":[]}\n",
        ).expect("write negative-duration event");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open negative-duration event");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::MalformedRecord)
        ));
        fs::remove_file(path).expect("remove negative-duration event");
    }

    #[test]
    fn jsonl_telemetry_sink_rejects_incomplete_trailing_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-incomplete-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{\"component\":\"partial").expect("write incomplete JSONL tail");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open incomplete JSONL file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::IncompleteLastRecord)
        ));
        fs::remove_file(path).expect("remove incomplete JSONL file");
    }

    #[test]
    fn jsonl_telemetry_file_sink_persists_redacted_records_with_a_hard_limit() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create telemetry file");
        let event = RuntimeEvent {
            component: "provider".to_owned(),
            operation: "request".to_owned(),
            status: "error".to_owned(),
            duration_ms: Some(12.0),
            trace_id: None,
            details: vec![("api_key".to_owned(), "must-not-persist-this-secret".to_owned())],
        };
        let sanitized = kira_core::telemetry::sanitize_event(event.clone());
        let max_bytes = serde_json::to_vec(&sanitized).expect("serialize sanitized event").len() as u64 + 1;
        let sink = JsonlTelemetryFileSink::new(file, max_bytes).expect("bounded telemetry sink");

        assert!(sink.record(event.clone()).is_ok());
        assert!(sink.record(event).is_err());
        assert!(sink.record(RuntimeEvent {
            component: "later".to_owned(),
            operation: "later".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        }).is_err()); // capacity exhaustion latches the sink closed
        drop(sink);

        let contents = fs::read_to_string(&path).expect("read telemetry file");
        assert_eq!(contents.lines().count(), 1);
        assert!(!contents.contains("must-not-persist-this-secret"));
        assert!(contents.contains("[REDACTED]"));
        fs::remove_file(path).expect("remove telemetry file");
    }

    #[test]
    fn jsonl_telemetry_file_sink_rejects_invalid_limits_and_oversized_files() {
        use std::fs::{self, OpenOptions};

        let root = std::env::temp_dir();
        let id = NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let invalid_path = root.join(format!("kira-telemetry-invalid-{}-{id}.jsonl", std::process::id()));
        let invalid_file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&invalid_path)
            .expect("create invalid-limit file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(invalid_file, 0),
            Err(TelemetryFileSinkError::InvalidLimit)
        ));
        let invalid_file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&invalid_path)
            .expect("reopen invalid-limit file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(invalid_file, MAX_TELEMETRY_FILE_BYTES + 1),
            Err(TelemetryFileSinkError::InvalidLimit)
        ));
        fs::remove_file(&invalid_path).expect("remove invalid-limit file");

        let oversized_path = root.join(format!("kira-telemetry-oversized-{}-{id}.jsonl", std::process::id()));
        fs::write(&oversized_path, b"12345").expect("write oversized file");
        let oversized_file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&oversized_path)
            .expect("open oversized file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(oversized_file, 4),
            Err(TelemetryFileSinkError::ExistingFileTooLarge)
        ));
        fs::remove_file(&oversized_path).expect("remove oversized file");
    }

    #[test]
    fn telemetry_jsonl_sink_reopens_valid_file_and_appends_next_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-reopen-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let event = |operation: &str| RuntimeEvent {
            component: "recovery".to_owned(),
            operation: operation.to_owned(),
            status: "ok".to_owned(),
            duration_ms: Some(1.0),
            trace_id: None,
            details: Vec::new(),
        };

        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create telemetry file");
        let sink = JsonlTelemetryFileSink::new(file, 4096).expect("initial sink");
        assert!(sink.record(event("first")).is_ok());
        drop(sink);

        let mut file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("reopen telemetry file");
        file.seek(SeekFrom::End(0)).expect("position telemetry handle at EOF");
        let reopened = JsonlTelemetryFileSink::new(file, 4096).expect("reopened sink");
        assert!(reopened.record(event("second")).is_ok());
        drop(reopened);

        let contents = fs::read_to_string(&path).expect("read JSONL");
        let records = contents.lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("valid JSONL record"))
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["operation"].as_str(), Some("first"));
        assert_eq!(records[1]["operation"].as_str(), Some("second"));
        fs::remove_file(path).expect("remove JSONL");
    }

    #[test]
    fn jsonl_telemetry_sink_fails_closed_when_file_changes_externally() {
        use std::fs::{self, OpenOptions};
        use std::io::Write;

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-external-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create telemetry file");
        let sink = JsonlTelemetryFileSink::new(file, 1024).expect("file sink");

        let mut external = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open external writer");
        external.write_all(b"external append\\n").expect("append externally");
        drop(external);
        let external_size = fs::metadata(&path).expect("metadata").len();

        let event = RuntimeEvent {
            component: "test".to_owned(),
            operation: "test".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        };
        assert!(sink.record(event.clone()).is_err());
        assert!(sink.record(event).is_err()); // the mismatch latches the sink closed
        drop(sink);
        assert_eq!(fs::metadata(&path).expect("metadata").len(), external_size);
        fs::remove_file(path).expect("remove telemetry file");
    }

}

#[cfg(test)]
mod recent_log_reader_tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(1);

    fn event(operation: &str) -> RuntimeEvent {
        RuntimeEvent {
            component: "chat".to_owned(),
            operation: operation.to_owned(),
            status: "ok".to_owned(),
            duration_ms: Some(3.0),
            trace_id: Some("trace-test".to_owned()),
            details: vec![("result".to_owned(), "bounded".to_owned())],
        }
    }

    #[test]
    fn telemetry_reader_returns_the_requested_chronological_tail() {
        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-reader-{}-{}.jsonl",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed),
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(&path)
            .expect("create telemetry reader fixture");
        let sink = JsonlTelemetryFileSink::new(file, MAX_TELEMETRY_FILE_BYTES)
            .expect("create telemetry file sink");

        sink.record(event("first")).expect("write first event");
        sink.record(event("second")).expect("write second event");
        sink.record(event("third")).expect("write third event");

        let tail = sink.recent(2).expect("read telemetry tail");
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[0]["operation"], "second");
        assert_eq!(tail[1]["operation"], "third");

        drop(sink);
        std::fs::remove_file(path).expect("remove telemetry reader fixture");
    }
}
