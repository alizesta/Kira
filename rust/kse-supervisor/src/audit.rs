//! Append-only, bounded supervisor decision journal.
//!
//! The caller must open the file through a supervisor-owned, OS-protected
//! directory/handle policy. This module validates the file contents and
//! durability; it does not create Windows ACLs or establish the trust boundary.

use crate::path_policy::valid_sha256;
use crate::{supervisor::AuditEvent, Result, SupervisorError};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

pub const MAX_AUDIT_RECORD_BYTES: usize = 16_384;
pub const MAX_AUDIT_JOURNAL_BYTES: u64 = 67_108_864;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditRecord {
    schema_version: String,
    sequence: u64,
    previous_sha256: String,
    event: AuditEvent,
    record_sha256: String,
}

#[derive(Serialize)]
struct AuditRecordDigest<'a> {
    schema_version: &'a str,
    sequence: u64,
    previous_sha256: &'a str,
    event: &'a AuditEvent,
}

fn calculate_record_sha256(record: &AuditRecord) -> Result<String> {
    let digest_payload = AuditRecordDigest {
        schema_version: &record.schema_version,
        sequence: record.sequence,
        previous_sha256: &record.previous_sha256,
        event: &record.event,
    };
    Ok(crate::path_policy::sha256_bytes(&serde_json::to_vec(&digest_payload)?))
}

/// Owns the only writable handle to an audit journal.
///
/// Open the file with read + append permissions and restrictive OS ACLs before
/// passing it here. A malformed or truncated tail blocks reopening; records
/// are never silently skipped or rewritten.
pub struct AuditJournal {
    file: File,
    next_sequence: u64,
    tail_sha256: String,
    poisoned: bool,
}

impl AuditJournal {
    pub fn from_file(mut file: File) -> Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_AUDIT_JOURNAL_BYTES {
            return Err(SupervisorError::IntegrityFailure("audit journal file type or size is invalid"));
        }

        file.seek(SeekFrom::Start(0))?;
        let mut consumed = 0_u64;
        let mut expected_sequence = 1_u64;
        let mut previous_sha256 = "0".repeat(64);
        while consumed < metadata.len() {
            let remaining = metadata.len().saturating_sub(consumed);
            if remaining < 4 {
                return Err(SupervisorError::IntegrityFailure("audit journal has a truncated frame header"));
            }
            let mut prefix = [0_u8; 4];
            file.read_exact(&mut prefix)?;
            let length = u32::from_be_bytes(prefix) as usize;
            if length == 0 || length > MAX_AUDIT_RECORD_BYTES {
                return Err(SupervisorError::IntegrityFailure("audit journal record length is invalid"));
            }
            consumed = consumed
                .checked_add(4)
                .and_then(|value| value.checked_add(length as u64))
                .ok_or(SupervisorError::IntegrityFailure("audit journal size overflow"))?;
            if consumed > metadata.len() {
                return Err(SupervisorError::IntegrityFailure("audit journal has a truncated record"));
            }

            let mut bytes = vec![0_u8; length];
            file.read_exact(&mut bytes)?;
            let record: AuditRecord = serde_json::from_slice(&bytes)?;
            if record.schema_version != "1.1"
                || record.sequence != expected_sequence
                || record.previous_sha256 != previous_sha256
                || !valid_sha256(&record.record_sha256)
                || calculate_record_sha256(&record)? != record.record_sha256
                || !valid_event(&record.event)
            {
                return Err(SupervisorError::IntegrityFailure("audit journal sequence, chain or schema is invalid"));
            }
            previous_sha256.clone_from(&record.record_sha256);
            expected_sequence = expected_sequence
                .checked_add(1)
                .ok_or(SupervisorError::IntegrityFailure("audit journal sequence exhausted"))?;
        }

        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file,
            next_sequence: expected_sequence,
            tail_sha256: previous_sha256,
            poisoned: false,
        })
    }

    /// Persists one redacted decision record before the caller acknowledges it.
    /// Any write/flush failure poisons this instance; callers must stop protected
    /// actions and require supervisor reconciliation.
    pub fn append(&mut self, event: &AuditEvent) -> Result<u64> {
        if self.poisoned {
            return Err(SupervisorError::IntegrityFailure("audit journal is unavailable after a write failure"));
        }
        self.append_inner(event)
    }

    fn append_inner(&mut self, event: &AuditEvent) -> Result<u64> {
        if !valid_event(event) {
            return Err(SupervisorError::InvalidInput("audit event fields are invalid"));
        }
        let following_sequence = self.next_sequence
            .checked_add(1)
            .ok_or(SupervisorError::IntegrityFailure("audit journal sequence exhausted"))?;
        let mut record = AuditRecord {
            schema_version: "1.1".to_owned(),
            sequence: self.next_sequence,
            previous_sha256: self.tail_sha256.clone(),
            event: event.clone(),
            record_sha256: String::new(),
        };
        record.record_sha256 = calculate_record_sha256(&record)?;
        let bytes = serde_json::to_vec(&record)?;
        if bytes.is_empty() || bytes.len() > MAX_AUDIT_RECORD_BYTES {
            return Err(SupervisorError::FrameTooLarge);
        }

        let end = self.file.seek(SeekFrom::End(0))?;
        let added = 4_u64
            .checked_add(bytes.len() as u64)
            .ok_or(SupervisorError::IntegrityFailure("audit journal size overflow"))?;
        if end.checked_add(added).is_none_or(|size| size > MAX_AUDIT_JOURNAL_BYTES) {
            return Err(SupervisorError::IntegrityFailure("audit journal capacity reached"));
        }

        let write_result = (|| -> Result<()> {
            self.file.write_all(&(bytes.len() as u32).to_be_bytes())?;
            self.file.write_all(&bytes)?;
            self.file.sync_data()?;
            Ok(())
        })();
        if write_result.is_err() {
            self.poisoned = true;
        }
        write_result?;

        let sequence = self.next_sequence;
        self.next_sequence = following_sequence;
        self.tail_sha256.clone_from(&record.record_sha256);
        Ok(sequence)
    }
}

fn valid_event(event: &AuditEvent) -> bool {
    event.schema_version == "1.0"
        && event.event_type == "SUPERVISOR_DECISION"
        && event.occurred_at_unix_ms > 0
        && valid_identifier(&event.request_id)
        && valid_identifier(&event.correlation_id)
        && valid_identifier(&event.operation)
        && matches!(event.outcome.as_str(), "ALLOWED" | "DENIED")
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
        && value.as_bytes()[0].is_ascii_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::{self, OpenOptions}, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

    fn journal_file() -> (PathBuf, File) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kse-audit-{unique}.log"));
        let file = OpenOptions::new().create(true).read(true).append(true).open(&path);
        (path, file.unwrap())
    }

    fn event() -> AuditEvent {
        AuditEvent {
            schema_version: "1.0".to_owned(),
            event_type: "SUPERVISOR_DECISION".to_owned(),
            request_id: "req-1".to_owned(),
            correlation_id: "req-1".to_owned(),
            operation: "health".to_owned(),
            outcome: "ALLOWED".to_owned(),
            occurred_at_unix_ms: 1_798_000_000_000,
        }
    }

    #[test]
    fn journal_appends_and_recovers_monotonic_sequence() {
        let (path, file) = journal_file();
        let mut journal = AuditJournal::from_file(file).unwrap();
        assert_eq!(journal.append(&event()).unwrap(), 1);
        assert_eq!(journal.append(&event()).unwrap(), 2);
        drop(journal);
        let file = OpenOptions::new().read(true).append(true).open(&path).unwrap();
        let mut recovered = AuditJournal::from_file(file).unwrap();
        assert_eq!(recovered.append(&event()).unwrap(), 3);
        drop(recovered);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn journal_rejects_truncated_tail() {
        let (path, file) = journal_file();
        drop(file);
        fs::write(&path, [0, 0, 0, 12, b'{']).unwrap();
        let file = OpenOptions::new().read(true).append(true).open(&path).unwrap();
        assert!(AuditJournal::from_file(file).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn journal_rejects_corrupted_sequence() {
        let (path, file) = journal_file();
        let mut journal = AuditJournal::from_file(file).unwrap();
        journal.append(&event()).unwrap();
        drop(journal);
        let mut bytes = fs::read(&path).unwrap();
        let marker = b"\"sequence\":1";
        let offset = bytes.windows(marker.len()).position(|window| window == marker).unwrap();
        bytes[offset + marker.len() - 1] = b'9';
        fs::write(&path, bytes).unwrap();
        let file = OpenOptions::new().read(true).append(true).open(&path).unwrap();
        assert!(AuditJournal::from_file(file).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn journal_rejects_valid_json_payload_tampering() {
        let (path, file) = journal_file();
        let mut journal = AuditJournal::from_file(file).unwrap();
        journal.append(&event()).unwrap();
        drop(journal);
        // Records are binary-framed; tamper with a same-length payload value.
        let mut raw = fs::read(&path).unwrap();
        let at = raw.windows(8).position(|window| window == b"\"health\"").unwrap();
        raw[at + 1..at + 7].copy_from_slice(b"hearth");
        fs::write(&path, raw).unwrap();
        let file = OpenOptions::new().read(true).append(true).open(&path).unwrap();
        assert!(AuditJournal::from_file(file).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn journal_rejects_non_decision_or_unbounded_event_fields() {
        let (path, file) = journal_file();
        let mut journal = AuditJournal::from_file(file).unwrap();
        let mut invalid = event();
        invalid.outcome = "ALLOWED_WITH_SECRET".to_owned();
        assert!(journal.append(&invalid).is_err());
        assert_eq!(journal.append(&event()).unwrap(), 1);
        drop(journal);
        fs::remove_file(path).unwrap();
    }
}
