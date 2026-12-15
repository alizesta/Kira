//! Host-owned durable JSONL file sink for application crash-evidence records.
use kira_app::crash_evidence::{sanitize_crash_evidence, CrashEvidence, CrashEvidenceSink};
use kira_core::boundary::IntoEnvelope;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Mutex;

/// Hard ceiling for the append-only JSONL crash evidence file.
pub const MAX_CRASH_EVIDENCE_FILE_BYTES: u64 = 16 * 1024 * 1024;

struct CrashEvidenceFileState {
    file: File,
    bytes_written: u64,
    failed: bool,
}

/// Durable, bounded JSONL persistence for metadata-only crash evidence.
///
/// The caller must open the file for read/append inside the application's ACL-restricted
/// data directory and transfer exclusive ownership of the handle to this sink. Existing
/// non-empty JSONL files must end at a complete newline boundary.
pub struct JsonlCrashEvidenceFileSink {
    state: Mutex<CrashEvidenceFileState>,
    max_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrashEvidenceFileSinkError {
    InvalidLimit,
    FileUnavailable,
    ExistingFileTooLarge,
    IncompleteLastRecord,
    MalformedRecord,
}

impl std::fmt::Display for CrashEvidenceFileSinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidLimit => "crash evidence file size limit is invalid",
            Self::FileUnavailable => "crash evidence file is unavailable",
            Self::ExistingFileTooLarge => "existing crash evidence file exceeds its size limit",
            Self::IncompleteLastRecord => "existing crash evidence file ends with an incomplete JSONL record",
            Self::MalformedRecord => "existing crash evidence file contains a malformed JSONL record",
        })
    }
}

impl std::error::Error for CrashEvidenceFileSinkError {}

impl IntoEnvelope for CrashEvidenceFileSinkError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "diagnostics.crash_evidence.invalid_limit",
            Self::FileUnavailable => "diagnostics.crash_evidence.file_unavailable",
            Self::ExistingFileTooLarge => "diagnostics.crash_evidence.file_too_large",
            Self::IncompleteLastRecord => "diagnostics.crash_evidence.incomplete_last_record",
            Self::MalformedRecord => "diagnostics.crash_evidence.malformed_record",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "The crash evidence file limit is invalid.",
            Self::FileUnavailable => "The crash evidence file is unavailable.",
            Self::ExistingFileTooLarge => "The existing crash evidence file exceeds its allowed size.",
            Self::IncompleteLastRecord => "The crash evidence file ends with an incomplete record.",
            Self::MalformedRecord => "The crash evidence file contains a malformed record.",
        }
    }
}

impl JsonlCrashEvidenceFileSink {
    pub fn new(file: File, max_bytes: u64) -> Result<Self, CrashEvidenceFileSinkError> {
        if max_bytes == 0 || max_bytes > MAX_CRASH_EVIDENCE_FILE_BYTES {
            return Err(CrashEvidenceFileSinkError::InvalidLimit);
        }
        let bytes_written = file.metadata()
            .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?
            .len();
        if bytes_written > max_bytes {
            return Err(CrashEvidenceFileSinkError::ExistingFileTooLarge);
        }
        let mut file = file;
        if bytes_written > 0 {
            file.seek(SeekFrom::Start(0))
                .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?;
            let mut contents = Vec::new();
            (&mut file)
                .take(max_bytes.saturating_add(1))
                .read_to_end(&mut contents)
                .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?;
            if contents.len() as u64 > max_bytes {
                return Err(CrashEvidenceFileSinkError::ExistingFileTooLarge);
            }
            if contents.len() as u64 != bytes_written {
                return Err(CrashEvidenceFileSinkError::FileUnavailable);
            }
            if contents.last() != Some(&b'\n') {
                return Err(CrashEvidenceFileSinkError::IncompleteLastRecord);
            }
            for line in contents[..contents.len() - 1].split(|byte| *byte == b'\n') {
                if line.is_empty() || serde_json::from_slice::<CrashEvidence>(line).is_err() {
                    return Err(CrashEvidenceFileSinkError::MalformedRecord);
                }
            }
        }
        file.seek(SeekFrom::End(0))
            .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?;
        Ok(Self {
            state: Mutex::new(CrashEvidenceFileState {
                file,
                bytes_written,
                failed: false,
            }),
            max_bytes,
        })
    }

    /// Read a bounded, chronological tail of metadata-only crash evidence.
    /// The sink lock serializes this read with persistence and protects the shared file cursor.
    pub fn recent(&self, limit: usize) -> Result<Vec<CrashEvidence>, String> {
        let limit = limit.clamp(1, 50);
        let mut state = self.state.lock().map_err(|_| "crash evidence log is busy".to_owned())?;
        let end = state.file.seek(SeekFrom::End(0))
            .map_err(|_| "crash evidence log is unavailable".to_owned())?;
        let bytes_to_read = end.min(128 * 1024);
        let start = end.saturating_sub(bytes_to_read);
        state.file.seek(SeekFrom::Start(start))
            .map_err(|_| "crash evidence log is unavailable".to_owned())?;
        let mut bytes = Vec::with_capacity(bytes_to_read as usize);
        (&mut state.file).take(bytes_to_read).read_to_end(&mut bytes)
            .map_err(|_| "crash evidence log is unavailable".to_owned())?;
        state.file.seek(SeekFrom::End(0))
            .map_err(|_| "crash evidence log is unavailable".to_owned())?;

        if start > 0 {
            let Some(first_record) = bytes.iter().position(|byte| *byte == b'\\n') else {
                return Ok(Vec::new());
            };
            bytes.drain(..=first_record);
        }

        let mut records = Vec::new();
        for line in bytes.split(|byte| *byte == b'\\n').filter(|line| !line.is_empty()) {
            let Ok(record) = serde_json::from_slice::<CrashEvidence>(line) else {
                continue;
            };
            records.push(sanitize_crash_evidence(record));
        }
        let skip = records.len().saturating_sub(limit);
        Ok(records.into_iter().skip(skip).collect())
    }
}

impl CrashEvidenceSink for JsonlCrashEvidenceFileSink {
    fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
        let evidence = sanitize_crash_evidence(evidence.clone());
        let mut line = serde_json::to_vec(&evidence).map_err(|_| ())?;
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



#[cfg(test)]
mod tests {
    use super::*;
    use kira_app::crash_evidence::{CrashEvidenceKind, PanicPayloadKind};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

    fn evidence(sequence: u64) -> CrashEvidence {
        CrashEvidence {
            kind: CrashEvidenceKind::Panic,
            sequence,
            captured_at_unix_ms: 1,
            thread_name: "test_worker".into(),
            process_name: None,
            worker_name: None,
            payload_kind: PanicPayloadKind::String,
            source_location_present: true,
            exit_code: None,
        }
    }

#[test]
    fn crash_evidence_file_sink_errors_have_typed_safe_envelopes() {
        let cases = [
            (
                CrashEvidenceFileSinkError::InvalidLimit,
                "diagnostics.crash_evidence.invalid_limit",
            ),
            (
                CrashEvidenceFileSinkError::FileUnavailable,
                "diagnostics.crash_evidence.file_unavailable",
            ),
            (
                CrashEvidenceFileSinkError::ExistingFileTooLarge,
                "diagnostics.crash_evidence.file_too_large",
            ),
            (
                CrashEvidenceFileSinkError::IncompleteLastRecord,
                "diagnostics.crash_evidence.incomplete_last_record",
            ),
            (
                CrashEvidenceFileSinkError::MalformedRecord,
                "diagnostics.crash_evidence.malformed_record",
            ),
        ];

        for (error, expected_code) in cases {
            assert_eq!(error.code(), expected_code);
            assert!(!error.safe_message().contains("A:"));
            assert!(!error.safe_message().contains("/"));
        }
    }

    #[test]
    fn jsonl_crash_evidence_sink_rejects_invalid_limits_and_oversized_files() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-limit-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"existing-data").expect("write oversized fixture");
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .expect("open oversized fixture");

        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 0),
            Err(CrashEvidenceFileSinkError::InvalidLimit)
        ));

        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .expect("reopen oversized fixture for maximum limit");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, MAX_CRASH_EVIDENCE_FILE_BYTES + 1),
            Err(CrashEvidenceFileSinkError::InvalidLimit)
        ));

        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .expect("reopen oversized fixture");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 4),
            Err(CrashEvidenceFileSinkError::ExistingFileTooLarge)
        ));

        fs::remove_file(path).expect("remove oversized fixture");
    }

    #[test]
    fn jsonl_crash_evidence_sink_rejects_malformed_existing_records() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-malformed-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{not-json}\n").expect("write malformed JSONL");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open malformed JSONL");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 1024),
            Err(CrashEvidenceFileSinkError::MalformedRecord)
        ));
        fs::remove_file(path).expect("remove malformed JSONL");
    }

    #[test]
    fn jsonl_crash_evidence_sink_rejects_incomplete_trailing_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-incomplete-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{\"sequence\":42").expect("write incomplete JSONL tail");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open incomplete JSONL file");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 1024),
            Err(CrashEvidenceFileSinkError::IncompleteLastRecord)
        ));
        fs::remove_file(path).expect("remove incomplete JSONL file");
    }

    #[test]
    fn jsonl_crash_evidence_file_sink_persists_with_a_hard_size_limit() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create crash evidence file");
        let mut record = evidence(42);
        record.kind = CrashEvidenceKind::ChildProcessExit;
        record.thread_name = r#"C:\Users\Alize\private"#.to_owned();
        record.process_name = Some("KiraUpdater".to_owned());
        record.exit_code = Some(17);
        let safe_record = sanitize_crash_evidence(record.clone());

        let mut worker_record = evidence(43);
        worker_record.kind = CrashEvidenceKind::NativeWorkerExit;
        worker_record.thread_name = "KiraMemory".to_owned();
        worker_record.worker_name = Some("vector-indexer".to_owned());
        worker_record.payload_kind = PanicPayloadKind::None;
        worker_record.source_location_present = false;
        worker_record.exit_code = Some(0);
        let safe_worker_record = sanitize_crash_evidence(worker_record.clone());

        let child_bytes = serde_json::to_vec(&safe_record).expect("serialize process record").len() as u64;
        let worker_bytes = serde_json::to_vec(&safe_worker_record).expect("serialize worker record").len() as u64;
        let max_bytes = child_bytes + worker_bytes + 2;
        let sink = JsonlCrashEvidenceFileSink::new(file, max_bytes).expect("bounded file sink");

        assert!(sink.record(&record).is_ok());
        assert!(sink.record(&worker_record).is_ok());
        assert!(sink.record(&record).is_err()); // capacity exhaustion closes the sink
        assert!(sink.record(&record).is_err()); // a closed sink rejects all later records
        drop(sink);

        let contents = fs::read_to_string(&path).expect("read persisted evidence");
        let mut lines = contents.lines();
        assert_eq!(lines.clone().count(), 2);
        let restored: CrashEvidence = serde_json::from_str(lines.next().expect("process record"))
            .expect("JSONL process record");
        let restored_worker: CrashEvidence = serde_json::from_str(lines.next().expect("worker record"))
            .expect("JSONL worker record");
        assert!(lines.next().is_none());
        assert_eq!(restored, safe_record);
        assert_eq!(restored.thread_name, "worker");
        assert_eq!(restored.kind, CrashEvidenceKind::ChildProcessExit);
        assert_eq!(restored.process_name.as_deref(), Some("KiraUpdater"));
        assert_eq!(restored.worker_name, None);
        assert_eq!(restored.exit_code, Some(17));
        assert_eq!(restored_worker, safe_worker_record);
        assert_eq!(restored_worker.thread_name, "KiraMemory");
        assert_eq!(restored_worker.worker_name.as_deref(), Some("vector-indexer"));
        assert_eq!(restored_worker.process_name, None);
        assert_eq!(restored_worker.kind, CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(restored_worker.payload_kind, PanicPayloadKind::None);
        assert_eq!(restored_worker.exit_code, Some(0));
        fs::remove_file(path).expect("remove test evidence file");
    }

    #[test]
    fn crash_evidence_jsonl_sink_reopens_valid_file_and_appends_next_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-reopen-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create crash evidence file");
        let sink = JsonlCrashEvidenceFileSink::new(file, 4096).expect("initial sink");
        assert!(sink.record(&evidence(41)).is_ok());
        drop(sink);

        let mut file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("reopen crash evidence file");
        file.seek(SeekFrom::End(0)).expect("position crash evidence handle at EOF");
        let reopened = JsonlCrashEvidenceFileSink::new(file, 4096).expect("reopened sink");
        assert!(reopened.record(&evidence(42)).is_ok());
        drop(reopened);

        let contents = fs::read_to_string(&path).expect("read JSONL");
        let records = contents.lines()
            .map(|line| serde_json::from_str::<CrashEvidence>(line).expect("valid JSONL record"))
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].sequence, 41);
        assert_eq!(records[1].sequence, 42);
        fs::remove_file(path).expect("remove JSONL");
    }

    #[test]
    fn crash_evidence_jsonl_sink_fails_closed_when_file_changes_externally() {
        use std::fs::{self, OpenOptions};
        use std::io::Write;

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-external-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create crash evidence file");
        let sink = JsonlCrashEvidenceFileSink::new(file, 1024).expect("file sink");

        let mut external = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open external writer");
        external.write_all(b"external append\\n").expect("append externally");
        drop(external);
        let external_size = fs::metadata(&path).expect("metadata").len();

        assert!(sink.record(&evidence(1)).is_err());
        assert!(sink.record(&evidence(2)).is_err()); // the first mismatch latches the sink closed
        drop(sink);
        assert_eq!(fs::metadata(&path).expect("metadata").len(), external_size);
        fs::remove_file(path).expect("remove test evidence file");
    }

    
}


#[cfg(test)]
mod recent_crash_reader_tests {
    use super::*;
    use kira_app::crash_evidence::{CrashEvidenceKind, PanicPayloadKind};
    use std::fs::OpenOptions;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn crash_reader_returns_only_sanitized_metadata_from_the_tail() {
        let path = std::env::temp_dir().join(format!(
            "kira-crash-reader-{}-{}.jsonl",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed),
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(&path)
            .expect("create crash evidence reader fixture");
        let sink = JsonlCrashEvidenceFileSink::new(file, 4096)
            .expect("create crash evidence file sink");
        let mut record = CrashEvidence {
            kind: CrashEvidenceKind::Panic,
            sequence: 42,
            captured_at_unix_ms: 100,
            thread_name: r#"C:\Users\Private\profile"#.to_owned(),
            process_name: None,
            worker_name: None,
            payload_kind: PanicPayloadKind::String,
            source_location_present: true,
            exit_code: None,
        };
        assert!(sink.record(&record).is_ok());
        record.sequence = 43;
        record.thread_name = "KiraChatWorker".to_owned();
        assert!(sink.record(&record).is_ok());

        let tail = sink.recent(1).expect("read crash evidence tail");
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].sequence, 43);
        assert_eq!(tail[0].thread_name, "KiraChatWorker");
        assert_eq!(tail[0].payload_kind, PanicPayloadKind::String);

        let all = sink.recent(10).expect("read all crash evidence");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].thread_name, "worker");

        drop(sink);
        std::fs::remove_file(path).expect("remove crash reader fixture");
    }
}
