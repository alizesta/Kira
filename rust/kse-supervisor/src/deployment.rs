//! Durable deployment journal and crash-safe active-version pointer.
//!
//! The journal and pointer files must be pre-provisioned beneath supervisor-owned
//! storage. This module never creates deployment roots or changes their ACLs.

use crate::{
    path_policy::sha256_bytes,
    recovery::{DeploymentPhase, ProtectedVerifiedRecoveryBundle},
    Result, SupervisorError,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_DEPLOYMENT_JOURNAL_BYTES: u64 = 16_777_216;
pub const MAX_DEPLOYMENT_RECORD_BYTES: usize = 8_192;
pub const ACTIVE_VERSION_POINTER_FILENAME: &str = "active-version.txt";
const MAX_KNOWN_GOOD_HISTORY: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeploymentRecord {
    schema_version: String,
    sequence: u64,
    bundle_id: String,
    source_commit: String,
    phase: DeploymentPhase,
    occurred_at_unix_ms: u64,
    previous_sha256: String,
    record_sha256: String,
}

#[derive(Serialize)]
struct DeploymentRecordDigest<'a> {
    schema_version: &'a str,
    sequence: u64,
    bundle_id: &'a str,
    source_commit: &'a str,
    phase: DeploymentPhase,
    occurred_at_unix_ms: u64,
    previous_sha256: &'a str,
}

fn calculate_record_sha256(record: &DeploymentRecord) -> Result<String> {
    let payload = DeploymentRecordDigest {
        schema_version: &record.schema_version,
        sequence: record.sequence,
        bundle_id: &record.bundle_id,
        source_commit: &record.source_commit,
        phase: record.phase,
        occurred_at_unix_ms: record.occurred_at_unix_ms,
        previous_sha256: &record.previous_sha256,
    };
    Ok(sha256_bytes(&serde_json::to_vec(&payload)?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentSnapshot {
    pub bundle_id: String,
    pub source_commit: String,
    pub phase: DeploymentPhase,
    pub sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeploymentRecovery {
    Empty,
    UnactivatedCandidate { bundle_id: String },
    KeptKnownGood { bundle_id: String },
    RestoredKnownGood { bundle_id: String },
}

pub struct DeploymentJournal {
    file: File,
    next_sequence: u64,
    previous_sha256: String,
    latest: Option<DeploymentSnapshot>,
    last_known_good: Option<DeploymentSnapshot>,
    previous_known_good: Option<DeploymentSnapshot>,
    known_good_history: Vec<DeploymentSnapshot>,
    poisoned: bool,
}

impl DeploymentJournal {
    pub fn from_file(mut file: File) -> Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_DEPLOYMENT_JOURNAL_BYTES {
            return Err(SupervisorError::IntegrityFailure(
                "deployment journal file type or size is invalid",
            ));
        }

        file.seek(SeekFrom::Start(0))?;
        let mut consumed = 0_u64;
        let mut expected_sequence = 1_u64;
        let mut previous_sha256 = "0".repeat(64);
        let mut latest: Option<DeploymentSnapshot> = None;
        let mut last_known_good: Option<DeploymentSnapshot> = None;
        let mut previous_known_good: Option<DeploymentSnapshot> = None;
        let mut known_good_history: Vec<DeploymentSnapshot> = Vec::new();

        while consumed < metadata.len() {
            if metadata.len().saturating_sub(consumed) < 4 {
                return Err(SupervisorError::IntegrityFailure(
                    "deployment journal has a truncated frame header",
                ));
            }
            let mut prefix = [0_u8; 4];
            file.read_exact(&mut prefix)?;
            let length = u32::from_be_bytes(prefix) as usize;
            if length == 0 || length > MAX_DEPLOYMENT_RECORD_BYTES {
                return Err(SupervisorError::IntegrityFailure(
                    "deployment journal record length is invalid",
                ));
            }
            consumed = consumed
                .checked_add(4)
                .and_then(|value| value.checked_add(length as u64))
                .ok_or(SupervisorError::IntegrityFailure(
                    "deployment journal size overflow",
                ))?;
            if consumed > metadata.len() {
                return Err(SupervisorError::IntegrityFailure(
                    "deployment journal has a truncated record",
                ));
            }

            let mut bytes = vec![0_u8; length];
            file.read_exact(&mut bytes)?;
            let record: DeploymentRecord = serde_json::from_slice(&bytes)?;
            if record.schema_version != "1.0"
                || record.sequence != expected_sequence
                || record.previous_sha256 != previous_sha256
                || !valid_bundle_id(&record.bundle_id)
                || !valid_commit_id(&record.source_commit)
                || record.occurred_at_unix_ms == 0
                || record.record_sha256.len() != 64
                || !record.record_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
                || calculate_record_sha256(&record)? != record.record_sha256
            {
                return Err(SupervisorError::IntegrityFailure(
                    "deployment journal sequence, chain or schema is invalid",
                ));
            }
            validate_transition(
                latest.as_ref(),
                last_known_good.as_ref(),
                previous_known_good.as_ref(),
                &record,
            )?;
            let snapshot = DeploymentSnapshot {
                bundle_id: record.bundle_id.clone(),
                source_commit: record.source_commit.clone(),
                phase: record.phase,
                sequence: record.sequence,
            };
            match record.phase {
                DeploymentPhase::Healthy => {
                    known_good_history.push(snapshot.clone());
                    if known_good_history.len() > MAX_KNOWN_GOOD_HISTORY {
                        known_good_history.remove(0);
                    }
                    last_known_good = Some(snapshot.clone());
                }
                DeploymentPhase::KnownGoodActive => {
                    if !last_known_good.as_ref().is_some_and(|known| {
                        known.bundle_id == snapshot.bundle_id
                            && known.source_commit == snapshot.source_commit
                    }) {
                        if previous_known_good.as_ref().is_some_and(|known| {
                            known.bundle_id == snapshot.bundle_id
                                && known.source_commit == snapshot.source_commit
                        }) {
                            known_good_history.pop();
                            last_known_good = Some(snapshot.clone());
                        }
                    }
                }
                _ => {}
            }
            previous_known_good = known_good_history
                .len()
                .checked_sub(2)
                .and_then(|index| known_good_history.get(index))
                .cloned();
            latest = Some(snapshot);
            previous_sha256.clone_from(&record.record_sha256);
            expected_sequence = expected_sequence
                .checked_add(1)
                .ok_or(SupervisorError::IntegrityFailure(
                    "deployment journal sequence exhausted",
                ))?;
        }

        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file,
            next_sequence: expected_sequence,
            previous_sha256,
            latest,
            last_known_good,
            previous_known_good,
            known_good_history,
            poisoned: false,
        })
    }

    pub fn latest(&self) -> Option<&DeploymentSnapshot> {
        self.latest.as_ref()
    }

    pub fn last_known_good(&self) -> Option<&DeploymentSnapshot> {
        self.last_known_good.as_ref()
    }

    pub fn previous_known_good(&self) -> Option<&DeploymentSnapshot> {
        self.previous_known_good.as_ref()
    }

    /// Append a monotonic state transition and sync it before returning.
    pub fn append_phase(
        &mut self,
        bundle_id: &str,
        source_commit: &str,
        phase: DeploymentPhase,
    ) -> Result<DeploymentSnapshot> {
        if self.poisoned {
            return Err(SupervisorError::IntegrityFailure(
                "deployment journal is unavailable after a write failure",
            ));
        }
        if !valid_bundle_id(bundle_id) || !valid_commit_id(source_commit) {
            return Err(SupervisorError::InvalidInput(
                "deployment bundle or commit identifier is invalid",
            ));
        }

        let record = DeploymentRecord {
            schema_version: "1.0".to_owned(),
            sequence: self.next_sequence,
            bundle_id: bundle_id.to_owned(),
            source_commit: source_commit.to_owned(),
            phase,
            occurred_at_unix_ms: now_unix_ms()?,
            previous_sha256: self.previous_sha256.clone(),
            record_sha256: String::new(),
        };
        validate_transition(
            self.latest.as_ref(),
            self.last_known_good.as_ref(),
            self.previous_known_good.as_ref(),
            &record,
        )?;
        let mut record = record;
        record.record_sha256 = calculate_record_sha256(&record)?;
        let bytes = serde_json::to_vec(&record)?;
        if bytes.is_empty() || bytes.len() > MAX_DEPLOYMENT_RECORD_BYTES {
            return Err(SupervisorError::FrameTooLarge);
        }

        let end = self.file.seek(SeekFrom::End(0))?;
        let added = 4_u64
            .checked_add(bytes.len() as u64)
            .ok_or(SupervisorError::IntegrityFailure(
                "deployment journal size overflow",
            ))?;
        if end
            .checked_add(added)
            .is_none_or(|size| size > MAX_DEPLOYMENT_JOURNAL_BYTES)
        {
            return Err(SupervisorError::IntegrityFailure(
                "deployment journal capacity reached",
            ));
        }

        let written = (|| -> Result<()> {
            self.file.write_all(&(bytes.len() as u32).to_be_bytes())?;
            self.file.write_all(&bytes)?;
            self.file.sync_all()?;
            Ok(())
        })();
        if written.is_err() {
            self.poisoned = true;
        }
        written?;

        let snapshot = DeploymentSnapshot {
            bundle_id: record.bundle_id,
            source_commit: record.source_commit,
            phase: record.phase,
            sequence: record.sequence,
        };
        match phase {
            DeploymentPhase::Healthy => {
                self.known_good_history.push(snapshot.clone());
                if self.known_good_history.len() > MAX_KNOWN_GOOD_HISTORY {
                    self.known_good_history.remove(0);
                }
                self.last_known_good = Some(snapshot.clone());
            }
            DeploymentPhase::KnownGoodActive => {
                if !self.last_known_good.as_ref().is_some_and(|known| {
                    known.bundle_id == snapshot.bundle_id
                        && known.source_commit == snapshot.source_commit
                }) {
                    if self.previous_known_good.as_ref().is_some_and(|known| {
                        known.bundle_id == snapshot.bundle_id
                            && known.source_commit == snapshot.source_commit
                    }) {
                        self.known_good_history.pop();
                        self.last_known_good = Some(snapshot.clone());
                    }
                }
            }
            _ => {}
        }
        self.previous_known_good = self.known_good_history
            .len()
            .checked_sub(2)
            .and_then(|index| self.known_good_history.get(index))
            .cloned();
        self.latest = Some(snapshot.clone());
        self.previous_sha256 = record.record_sha256;
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(SupervisorError::IntegrityFailure(
                "deployment journal sequence exhausted",
            ))?;
        Ok(snapshot)
    }

    /// Record the verified candidate intent and durable pre-activation gates.
    /// The caller must obtain this value from the protected-anchor verifier.
    pub fn prepare_verified_candidate(
        &mut self,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Prepared,
        )?;
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Verified,
        )?;
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Snapshotted,
        )?;
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::ActivationPending,
        )?;
        Ok(())
    }

    /// Switch the pre-provisioned active pointer only after durable intent has
    /// been recorded. The pointer file is rewritten in place and synced; if a
    /// power loss tears it, startup reconciliation restores the journaled
    /// last-known-good revision before the service reports RUNNING.
    pub fn activate_verified_candidate(
        &mut self,
        pointer_path: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        let latest = self.latest.as_ref().ok_or(
            SupervisorError::InvalidProtocol("deployment intent is missing"),
        )?;
        if latest.bundle_id != verified.bundle_id()
            || latest.source_commit != verified.source_commit()
            || latest.phase != DeploymentPhase::ActivationPending
        {
            return Err(SupervisorError::SequenceViolation);
        }
        let candidate = DeploymentSnapshot {
            bundle_id: verified.bundle_id().to_owned(),
            source_commit: verified.source_commit().to_owned(),
            phase: DeploymentPhase::ActiveCandidate,
            sequence: self.next_sequence,
        };
        write_active_pointer(pointer_path, &candidate)?;
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::ActiveCandidate,
        )?;
        Ok(())
    }

    /// Commit a candidate as known-good only after an external bounded health
    /// check has succeeded. Health execution itself is owned by the caller.
    pub fn mark_candidate_healthy(
        &mut self,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        let latest = self.latest.as_ref().ok_or(
            SupervisorError::InvalidProtocol("active candidate is missing"),
        )?;
        if latest.bundle_id != verified.bundle_id()
            || latest.source_commit != verified.source_commit()
            || latest.phase != DeploymentPhase::ActiveCandidate
        {
            return Err(SupervisorError::SequenceViolation);
        }
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Healthy,
        )?;
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Reported,
        )?;
        Ok(())
    }

    /// Idempotently restore the last durable Healthy bundle. If no baseline
    /// exists, abandon any unbootstrapped candidate and clear the pointer so
    /// the guarded compatibility worktree is the only fallback.
    pub fn rollback_to_last_known_good(&mut self, pointer_path: &Path) -> Result<String> {
        let Some(failed) = self.latest.clone() else {
            clear_active_pointer(pointer_path)?;
            return Ok("COMPATIBILITY_WORKTREE".to_owned());
        };

        if matches!(
            failed.phase,
            DeploymentPhase::Healthy | DeploymentPhase::KnownGoodActive | DeploymentPhase::Reported
        ) {
            if let Some(known_good) = self.last_known_good.clone() {
                write_active_pointer(pointer_path, &known_good)?;
                if failed.phase != DeploymentPhase::Reported {
                    self.append_phase(
                        &known_good.bundle_id,
                        &known_good.source_commit,
                        DeploymentPhase::Reported,
                    )?;
                }
                return Ok(known_good.bundle_id);
            }
            clear_active_pointer(pointer_path)?;
            return Ok("COMPATIBILITY_WORKTREE".to_owned());
        }

        if matches!(
            failed.phase,
            DeploymentPhase::Prepared
                | DeploymentPhase::Verified
                | DeploymentPhase::Snapshotted
                | DeploymentPhase::Abandoned
        ) {
            if failed.phase != DeploymentPhase::Abandoned {
                self.append_phase(
                    &failed.bundle_id,
                    &failed.source_commit,
                    DeploymentPhase::Abandoned,
                )?;
            }
            let restored_bundle = if let Some(known_good) = self.last_known_good.clone() {
                write_active_pointer(pointer_path, &known_good)?;
                known_good.bundle_id
            } else {
                clear_active_pointer(pointer_path)?;
                "COMPATIBILITY_WORKTREE".to_owned()
            };
            self.append_phase(
                &failed.bundle_id,
                &failed.source_commit,
                DeploymentPhase::Reported,
            )?;
            return Ok(restored_bundle);
        }

        let Some(known_good) = self.last_known_good.clone() else {
            if failed.phase != DeploymentPhase::RollbackPending {
                self.append_phase(
                    &failed.bundle_id,
                    &failed.source_commit,
                    DeploymentPhase::RollbackPending,
                )?;
            }
            self.append_phase(
                &failed.bundle_id,
                &failed.source_commit,
                DeploymentPhase::Abandoned,
            )?;
            clear_active_pointer(pointer_path)?;
            self.append_phase(
                &failed.bundle_id,
                &failed.source_commit,
                DeploymentPhase::Reported,
            )?;
            return Ok("COMPATIBILITY_WORKTREE".to_owned());
        };

        if failed.phase != DeploymentPhase::RollbackPending {
            self.append_phase(
                &failed.bundle_id,
                &failed.source_commit,
                DeploymentPhase::RollbackPending,
            )?;
        }
        write_active_pointer(pointer_path, &known_good)?;
        self.append_phase(
            &known_good.bundle_id,
            &known_good.source_commit,
            DeploymentPhase::KnownGoodActive,
        )?;
        self.append_phase(
            &known_good.bundle_id,
            &known_good.source_commit,
            DeploymentPhase::Reported,
        )?;
        Ok(known_good.bundle_id)
    }

    /// Resolve an interrupted activation to the last durable Healthy revision.
    /// The fixed pointer file must already exist in supervisor-owned storage.
    pub fn reconcile_active_pointer(
        &mut self,
        pointer_path: &Path,
    ) -> Result<DeploymentRecovery> {
        let Some(latest) = self.latest.clone() else {
            clear_active_pointer(pointer_path)?;
            return Ok(DeploymentRecovery::Empty);
        };

        match latest.phase {
            DeploymentPhase::Prepared
            | DeploymentPhase::Verified
            | DeploymentPhase::Snapshotted => {
                self.append_phase(
                    &latest.bundle_id,
                    &latest.source_commit,
                    DeploymentPhase::Abandoned,
                )?;
                if let Some(known_good) = self.last_known_good.clone() {
                    write_active_pointer(pointer_path, &known_good)?;
                } else {
                    clear_active_pointer(pointer_path)?;
                }
                self.append_phase(
                    &latest.bundle_id,
                    &latest.source_commit,
                    DeploymentPhase::Reported,
                )?;
                return Ok(DeploymentRecovery::UnactivatedCandidate {
                    bundle_id: latest.bundle_id,
                });
            }
            DeploymentPhase::Abandoned => {
                if let Some(known_good) = self.last_known_good.clone() {
                    write_active_pointer(pointer_path, &known_good)?;
                } else {
                    clear_active_pointer(pointer_path)?;
                }
                self.append_phase(
                    &latest.bundle_id,
                    &latest.source_commit,
                    DeploymentPhase::Reported,
                )?;
                Ok(DeploymentRecovery::UnactivatedCandidate {
                    bundle_id: latest.bundle_id,
                })
            }
            DeploymentPhase::ActivationPending
            | DeploymentPhase::ActiveCandidate
            | DeploymentPhase::RollbackPending => {
                if let Some(known_good) = self.last_known_good.clone() {
                    if latest.phase != DeploymentPhase::RollbackPending {
                        self.append_phase(
                            &latest.bundle_id,
                            &latest.source_commit,
                            DeploymentPhase::RollbackPending,
                        )?;
                    }
                    write_active_pointer(pointer_path, &known_good)?;
                    self.append_phase(
                        &known_good.bundle_id,
                        &known_good.source_commit,
                        DeploymentPhase::KnownGoodActive,
                    )?;
                    self.append_phase(
                        &known_good.bundle_id,
                        &known_good.source_commit,
                        DeploymentPhase::Reported,
                    )?;
                    Ok(DeploymentRecovery::RestoredKnownGood {
                        bundle_id: known_good.bundle_id,
                    })
                } else {
                    if latest.phase != DeploymentPhase::RollbackPending {
                        self.append_phase(
                            &latest.bundle_id,
                            &latest.source_commit,
                            DeploymentPhase::RollbackPending,
                        )?;
                    }
                    self.append_phase(
                        &latest.bundle_id,
                        &latest.source_commit,
                        DeploymentPhase::Abandoned,
                    )?;
                    clear_active_pointer(pointer_path)?;
                    self.append_phase(
                        &latest.bundle_id,
                        &latest.source_commit,
                        DeploymentPhase::Reported,
                    )?;
                    Ok(DeploymentRecovery::UnactivatedCandidate {
                        bundle_id: latest.bundle_id,
                    })
                }
            }
            DeploymentPhase::Healthy | DeploymentPhase::KnownGoodActive => {
                write_active_pointer(pointer_path, &latest)?;
                self.append_phase(
                    &latest.bundle_id,
                    &latest.source_commit,
                    DeploymentPhase::Reported,
                )?;
                Ok(DeploymentRecovery::KeptKnownGood {
                    bundle_id: latest.bundle_id,
                })
            }
            DeploymentPhase::Reported => {
                let Some(known_good) = self.last_known_good.clone() else {
                    clear_active_pointer(pointer_path)?;
                    return Ok(DeploymentRecovery::Empty);
                };
                write_active_pointer(pointer_path, &known_good)?;
                Ok(DeploymentRecovery::KeptKnownGood {
                    bundle_id: known_good.bundle_id,
                })
            }
        }
    }
}

fn validate_transition(
    current: Option<&DeploymentSnapshot>,
    last_known_good: Option<&DeploymentSnapshot>,
    previous_known_good: Option<&DeploymentSnapshot>,
    next: &DeploymentRecord,
) -> Result<()> {
    match current {
        None if next.phase == DeploymentPhase::Prepared => Ok(()),
        None => Err(SupervisorError::InvalidProtocol(
            "deployment journal must begin with PREPARED",
        )),
        Some(previous)
            if previous.bundle_id == next.bundle_id
                && previous.source_commit == next.source_commit
                && previous.phase.can_transition_to(next.phase) =>
        {
            Ok(())
        }
        Some(previous)
            if previous.bundle_id != next.bundle_id
                && matches!(
                    previous.phase,
                    DeploymentPhase::Healthy
                        | DeploymentPhase::KnownGoodActive
                        | DeploymentPhase::Reported
                )
                && next.phase == DeploymentPhase::Prepared =>
        {
            Ok(())
        }
        Some(previous)
            if previous.phase == DeploymentPhase::RollbackPending
                && next.phase == DeploymentPhase::KnownGoodActive
                && (last_known_good.is_some_and(|known_good| {
                    known_good.bundle_id == next.bundle_id
                        && known_good.source_commit == next.source_commit
                }) || previous_known_good.is_some_and(|known_good| {
                    known_good.bundle_id == next.bundle_id
                        && known_good.source_commit == next.source_commit
                })) =>
        {
            Ok(())
        }
        _ => Err(SupervisorError::SequenceViolation),
    }
}

fn write_active_pointer(path: &Path, snapshot: &DeploymentSnapshot) -> Result<()> {
    if !valid_bundle_id(&snapshot.bundle_id) || !valid_commit_id(&snapshot.source_commit) {
        return Err(SupervisorError::InvalidInput(
            "active version pointer identifiers are invalid",
        ));
    }
    let file = crate::path_policy::open_existing_file_read_write_safe(path)?;
    let mut file = file;
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    writeln!(file, "{}", snapshot.bundle_id)?;
    writeln!(file, "{}", snapshot.source_commit)?;
    file.sync_all()?;
    Ok(())
}

fn clear_active_pointer(path: &Path) -> Result<()> {
    let file = crate::path_policy::open_existing_file_read_write_safe(path)?;
    file.set_len(0)?;
    file.sync_all()?;
    Ok(())
}

pub fn read_active_pointer(path: &Path) -> Result<Option<(String, String)>> {
    let mut file = crate::path_policy::open_existing_file_read_safe(path)?;
    let size = file.metadata()?.len();
    if size == 0 {
        return Ok(None);
    }
    if size > 512 {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer exceeds its size limit",
        ));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(513).read_to_end(&mut bytes)?;
    if bytes.len() > 512 {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer exceeds its size limit",
        ));
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    let mut lines = text.lines();
    let Some(bundle_id) = lines.next().map(str::to_owned) else {
        return Ok(None);
    };
    let Some(source_commit) = lines.next().map(str::to_owned) else {
        return Ok(None);
    };
    if lines.next().is_some() || !valid_bundle_id(&bundle_id) || !valid_commit_id(&source_commit) {
        return Ok(None);
    }
    Ok(Some((bundle_id, source_commit)))
}

fn now_unix_ms() -> Result<u64> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| SupervisorError::IntegrityFailure(
            "system clock is earlier than the Unix epoch",
        ))?;
    u64::try_from(duration.as_millis())
        .map_err(|_| SupervisorError::IntegrityFailure("deployment timestamp overflow"))
}

fn valid_bundle_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
        && value.as_bytes()[0].is_ascii_alphanumeric()
}

pub(crate) fn valid_commit_id(value: &str) -> bool {
    (value.len() == 40 || value.len() == 64)
        && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::{self, OpenOptions},
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_file(name: &str) -> (PathBuf, File) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kse-deploy-{name}-{nonce}.ksej"));
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(&path);
        (path, file.unwrap())
    }

    fn pointer_file(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kse-active-{name}-{nonce}.txt"));
        assert!(fs::write(&path, []).is_ok());
        path
    }

    const BUNDLE_A: &str = "bundle-a";
    const BUNDLE_B: &str = "bundle-b";
    const COMMIT_A: &str = "0123456789abcdef0123456789abcdef01234567";
    const COMMIT_B: &str = "1123456789abcdef0123456789abcdef01234567";

    #[test]
    fn journal_persists_transitions_and_reopens_chain() {
        let (path, file) = temp_file("sequence");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Prepared).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Verified).unwrap();
        drop(journal);

        let file = OpenOptions::new().read(true).append(true).open(&path).unwrap();
        let recovered = DeploymentJournal::from_file(file);
        assert!(recovered.is_ok());
        let latest = recovered.unwrap().latest().cloned();
        assert_eq!(latest.map(|entry| entry.phase), Some(DeploymentPhase::Verified));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn interrupted_activation_restores_last_healthy_pointer() {
        let (journal_path, file) = temp_file("rollback");
        let pointer_path = pointer_file("rollback");
        let mut journal = DeploymentJournal::from_file(file).unwrap();

        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Prepared).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Verified).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Snapshotted).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::ActivationPending).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::ActiveCandidate).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Healthy).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Reported).unwrap();

        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::Prepared).unwrap();
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::Verified).unwrap();
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::Snapshotted).unwrap();
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::ActivationPending).unwrap();
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::ActiveCandidate).unwrap();
        fs::write(&pointer_path, b"truncated-pointer").unwrap();
        assert_eq!(read_active_pointer(&pointer_path).ok().flatten(), None);

        let recovery = journal.reconcile_active_pointer(&pointer_path);
        assert_eq!(
            recovery.ok(),
            Some(DeploymentRecovery::RestoredKnownGood {
                bundle_id: BUNDLE_A.to_owned()
            })
        );
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        drop(journal);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn activation_and_health_commit_are_separate_durable_transitions() {
        let (journal_path, file) = temp_file("commit");
        let pointer_path = pointer_file("commit");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        let verified = ProtectedVerifiedRecoveryBundle::test_fixture(BUNDLE_A, COMMIT_A);
        journal.prepare_verified_candidate(&verified).unwrap();
        journal.activate_verified_candidate(&pointer_path, &verified).unwrap();
        assert_eq!(
            journal.latest().map(|value| value.phase),
            Some(DeploymentPhase::ActiveCandidate)
        );
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        journal.mark_candidate_healthy(&verified).unwrap();
        assert_eq!(
            journal.last_known_good().map(|value| value.bundle_id.as_str()),
            Some(BUNDLE_A)
        );
        drop(journal);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn first_install_abandoned_before_activation_clears_untrusted_pointer() {
        let (journal_path, file) = temp_file("first-install");
        let pointer_path = pointer_file("first-install");
        assert!(fs::write(&pointer_path, b"untrusted\ninvalid\n").is_ok());
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Prepared).unwrap();
        let recovery = journal.reconcile_active_pointer(&pointer_path);
        assert!(matches!(recovery, Ok(DeploymentRecovery::UnactivatedCandidate { .. })));
        assert_eq!(fs::metadata(&pointer_path).map(|m| m.len()).ok(), Some(0));
        drop(journal);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn interrupted_first_activation_falls_back_to_compatibility_worktree() {
        let (journal_path, file) = temp_file("first-activation-interrupted");
        let pointer_path = pointer_file("first-activation-interrupted");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        let verified = ProtectedVerifiedRecoveryBundle::test_fixture(BUNDLE_A, COMMIT_A);
        journal.prepare_verified_candidate(&verified).unwrap();
        journal.activate_verified_candidate(&pointer_path, &verified).unwrap();

        let recovery = journal.reconcile_active_pointer(&pointer_path);
        assert_eq!(
            recovery.ok(),
            Some(DeploymentRecovery::UnactivatedCandidate {
                bundle_id: BUNDLE_A.to_owned()
            })
        );
        assert_eq!(read_active_pointer(&pointer_path).ok().flatten(), None);
        assert_eq!(
            journal.latest().map(|value| value.phase),
            Some(DeploymentPhase::Reported)
        );
        assert!(journal.last_known_good().is_none());

        drop(journal);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn explicit_rollback_without_baseline_clears_active_pointer() {
        let (journal_path, file) = temp_file("first-activation-rollback");
        let pointer_path = pointer_file("first-activation-rollback");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        let verified = ProtectedVerifiedRecoveryBundle::test_fixture(BUNDLE_A, COMMIT_A);
        journal.prepare_verified_candidate(&verified).unwrap();
        journal.activate_verified_candidate(&pointer_path, &verified).unwrap();

        let restored = journal.rollback_to_last_known_good(&pointer_path);
        assert_eq!(restored.ok().as_deref(), Some("COMPATIBILITY_WORKTREE"));
        assert_eq!(read_active_pointer(&pointer_path).ok().flatten(), None);
        assert_eq!(
            journal.latest().map(|value| value.phase),
            Some(DeploymentPhase::Reported)
        );
        assert!(journal.last_known_good().is_none());

        drop(journal);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn torn_or_corrupt_deployment_journal_fails_closed() {
        let (path, file) = temp_file("corrupt");
        drop(file);
        assert!(fs::write(&path, [0, 0, 0, 12, b'{']).is_ok());
        let reopened = OpenOptions::new().read(true).append(true).open(&path).unwrap();
        assert!(DeploymentJournal::from_file(reopened).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_transition_and_bundle_identity_are_rejected() {
        let (path, file) = temp_file("transition");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        assert!(journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Healthy).is_err());
        assert!(journal.append_phase("../outside", COMMIT_A, DeploymentPhase::Prepared).is_err());
        assert!(journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Prepared).is_ok());
        assert!(journal.append_phase(BUNDLE_A, COMMIT_A, DeploymentPhase::Healthy).is_err());
        drop(journal);
        fs::remove_file(path).unwrap();
    }
}

