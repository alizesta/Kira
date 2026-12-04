//! Append-only, bounded supervisor decision journal.
//!
//! The caller must open the file through a supervisor-owned, OS-protected
//! directory/handle policy. This module validates the file contents and
//! durability; it does not create Windows ACLs or establish the trust boundary.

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
    event: AuditEvent,
}

/// Owns the only writable handle to an audit journal.
///
/// Open the file with read + append permissions and restrictive OS ACLs before
/// passing it here. A malformed or truncated tail blocks reopening; records
/// are never silently skipped or rewritten.
pub struct AuditJournal {
    file: File,
    next_sequence: u64,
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
            if record.schema_version != "1.0"
                || record.sequence != expected_sequence
                || !valid_event(&record.event)
            {
                return Err(SupervisorError::IntegrityFailure("audit journal sequence or schema is invalid"));
            }
            expected_sequence = expected_sequence
                .checked_add(1)
                .ok_or(SupervisorError::IntegrityFailure("audit journal sequence exhausted"))?;
        }

        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file,
            next_sequence: expected_sequence,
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
        let record = AuditRecord {
            schema_version: "1.0".to_owned(),
            sequence: self.next_sequence,
            event: event.clone(),
        };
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
