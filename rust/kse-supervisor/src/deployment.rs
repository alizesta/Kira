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
pub const ACTIVE_VERSION_POINTER_SLOT_BYTES: usize = 320;
pub const ACTIVE_VERSION_POINTER_FILE_BYTES: u64 =
    (ACTIVE_VERSION_POINTER_SLOT_BYTES * 2) as u64;
const ACTIVE_VERSION_POINTER_MAGIC: &str = "KSE-ACTIVE/2";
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

    /// Select the version that a rollback must restore.
    ///
    /// For an uncommitted candidate this is the current last-known-good
    /// release. When the latest journal entry is itself the active known-good
    /// release, rollback means the preceding known-good release instead.
    pub fn rollback_target(&self) -> Option<&DeploymentSnapshot> {
        let latest = self.latest.as_ref()?;
        let latest_is_last_known_good = self.last_known_good.as_ref().is_some_and(|known| {
            known.bundle_id == latest.bundle_id && known.source_commit == latest.source_commit
        });
        if latest_is_last_known_good {
            self.previous_known_good.as_ref()
        } else {
            self.last_known_good.as_ref()
        }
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

    /// Persist the candidate intent before creating its immutable version tree.
    /// The proof must originate from the protected-anchor verifier.
    pub fn begin_verified_candidate(
        &mut self,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Prepared,
        )?;
        Ok(())
    }

    /// Mark the immutable copy complete before allowing the activation phase.
    pub fn mark_candidate_snapshotted(
        &mut self,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        let latest = self.latest.as_ref().ok_or(
            SupervisorError::InvalidProtocol("prepared candidate intent is missing"),
        )?;
        if latest.bundle_id != verified.bundle_id()
            || latest.source_commit != verified.source_commit()
            || latest.phase != DeploymentPhase::Prepared
        {
            return Err(SupervisorError::SequenceViolation);
        }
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

    /// Close a candidate whose immutable copy could not be completed. This is
    /// valid only before activation intent; a possible partial version remains
    /// an inactive orphan for explicit owner cleanup.
    pub fn abandon_prepared_candidate(
        &mut self,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        let latest = self.latest.as_ref().ok_or(
            SupervisorError::InvalidProtocol("prepared candidate intent is missing"),
        )?;
        if latest.bundle_id != verified.bundle_id()
            || latest.source_commit != verified.source_commit()
            || !matches!(
                latest.phase,
                DeploymentPhase::Prepared
                    | DeploymentPhase::Verified
                    | DeploymentPhase::Snapshotted
            )
        {
            return Err(SupervisorError::SequenceViolation);
        }
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Abandoned,
        )?;
        self.append_phase(
            verified.bundle_id(),
            verified.source_commit(),
            DeploymentPhase::Reported,
        )?;
        Ok(())
    }

    /// Compatibility helper for callers that already own a complete snapshot.
    pub fn prepare_verified_candidate(
        &mut self,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        self.begin_verified_candidate(verified)?;
        self.mark_candidate_snapshotted(verified)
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
            let current_is_last_known_good = self.last_known_good.as_ref().is_some_and(|known| {
                known.bundle_id == failed.bundle_id && known.source_commit == failed.source_commit
            });
            let Some(target) = self.rollback_target().cloned() else {
                if current_is_last_known_good {
                    return Err(SupervisorError::InvalidProtocol(
                        "no previous known-good deployment is available",
                    ));
                }
                clear_active_pointer(pointer_path)?;
                return Ok("COMPATIBILITY_WORKTREE".to_owned());
            };

            self.append_phase(
                &failed.bundle_id,
                &failed.source_commit,
                DeploymentPhase::RollbackPending,
            )?;
            write_active_pointer(pointer_path, &target)?;
            self.append_phase(
                &target.bundle_id,
                &target.source_commit,
                DeploymentPhase::KnownGoodActive,
            )?;
            self.append_phase(
                &target.bundle_id,
                &target.source_commit,
                DeploymentPhase::Reported,
            )?;
            return Ok(target.bundle_id);
        }

        if failed.phase == DeploymentPhase::RollbackPending {
            if let Some(target) = self.rollback_target().cloned() {
                write_active_pointer(pointer_path, &target)?;
                self.append_phase(
                    &target.bundle_id,
                    &target.source_commit,
                    DeploymentPhase::KnownGoodActive,
                )?;
                self.append_phase(
                    &target.bundle_id,
                    &target.source_commit,
                    DeploymentPhase::Reported,
                )?;
                return Ok(target.bundle_id);
            }
            if self.last_known_good.as_ref().is_some_and(|known| {
                known.bundle_id == failed.bundle_id && known.source_commit == failed.source_commit
            }) {
                return Err(SupervisorError::InvalidProtocol(
                    "no previous known-good deployment is available",
                ));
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
                if let Some(known_good) = self.rollback_target().cloned() {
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActivePointerRecord {
    sequence: u64,
    bundle_id: String,
    source_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ActivePointerState {
    Empty,
    Legacy(ActivePointerRecord),
    Slot { index: usize, record: ActivePointerRecord },
    Corrupt,
}

fn encode_active_pointer_slot(record: &ActivePointerRecord) -> Result<Vec<u8>> {
    if !valid_bundle_id(&record.bundle_id) || !valid_commit_id(&record.source_commit) {
        return Err(SupervisorError::InvalidInput(
            "active version pointer identifiers are invalid",
        ));
    }
    let payload = format!(
        "{ACTIVE_VERSION_POINTER_MAGIC}\n{}\n{}\n{}\n",
        record.sequence, record.bundle_id, record.source_commit
    );
    let checksum = sha256_bytes(payload.as_bytes());
    let encoded = format!("{payload}{checksum}\n");
    if encoded.len() > ACTIVE_VERSION_POINTER_SLOT_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer record exceeds its slot",
        ));
    }
    let mut slot = vec![0_u8; ACTIVE_VERSION_POINTER_SLOT_BYTES];
    slot[..encoded.len()].copy_from_slice(encoded.as_bytes());
    Ok(slot)
}

fn parse_active_pointer_slot(slot: &[u8]) -> Result<Option<ActivePointerRecord>> {
    if slot.len() != ACTIVE_VERSION_POINTER_SLOT_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer slot has an invalid size",
        ));
    }
    if slot.iter().all(|byte| *byte == 0) {
        return Ok(None);
    }
    let end = slot.iter().position(|byte| *byte == 0).unwrap_or(slot.len());
    if slot[end..].iter().any(|byte| *byte != 0) {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer slot contains non-canonical padding",
        ));
    }
    let text = std::str::from_utf8(&slot[..end]).map_err(|_| {
        SupervisorError::IntegrityFailure("active version pointer slot is not UTF-8")
    })?;
    let fields: Vec<&str> = text.lines().collect();
    if fields.len() != 5 || fields[0] != ACTIVE_VERSION_POINTER_MAGIC {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer slot schema is invalid",
        ));
    }
    let sequence = fields[1].parse::<u64>().map_err(|_| {
        SupervisorError::IntegrityFailure("active version pointer sequence is invalid")
    })?;
    let bundle_id = fields[2].to_owned();
    let source_commit = fields[3].to_owned();
    if !valid_bundle_id(&bundle_id) || !valid_commit_id(&source_commit) {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer identity is invalid",
        ));
    }
    let payload = format!(
        "{ACTIVE_VERSION_POINTER_MAGIC}\n{sequence}\n{bundle_id}\n{source_commit}\n"
    );
    if sha256_bytes(payload.as_bytes()) != fields[4] {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer checksum does not match",
        ));
    }
    Ok(Some(ActivePointerRecord {
        sequence,
        bundle_id,
        source_commit,
    }))
}

fn parse_legacy_active_pointer(bytes: &[u8]) -> Option<ActivePointerRecord> {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    if bytes[end..].iter().any(|byte| *byte != 0) {
        return None;
    }
    let text = std::str::from_utf8(&bytes[..end]).ok()?;
    let fields: Vec<&str> = text.lines().collect();
    if fields.len() != 2 || !valid_bundle_id(fields[0]) || !valid_commit_id(fields[1]) {
        return None;
    }
    Some(ActivePointerRecord {
        sequence: 0,
        bundle_id: fields[0].to_owned(),
        source_commit: fields[1].to_owned(),
    })
}

fn read_active_pointer_state(file: &mut File) -> Result<ActivePointerState> {
    let size = file.metadata()?.len();
    if size > ACTIVE_VERSION_POINTER_FILE_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "active version pointer exceeds its size limit",
        ));
    }
    if size == 0 {
        return Ok(ActivePointerState::Empty);
    }

    file.seek(SeekFrom::Start(0))?;
    let mut bytes = vec![0_u8; ACTIVE_VERSION_POINTER_FILE_BYTES as usize];
    file.read_exact(&mut bytes[..size as usize])?;

    let first = if size >= ACTIVE_VERSION_POINTER_SLOT_BYTES as u64 {
        parse_active_pointer_slot(&bytes[..ACTIVE_VERSION_POINTER_SLOT_BYTES])
    } else {
        Ok(None)
    };
    let second = if size > ACTIVE_VERSION_POINTER_SLOT_BYTES as u64 {
        parse_active_pointer_slot(
            &bytes[ACTIVE_VERSION_POINTER_SLOT_BYTES..ACTIVE_VERSION_POINTER_SLOT_BYTES * 2],
        )
    } else {
        Ok(None)
    };

    let selected = match (first, second) {
        (Ok(Some(left)), Ok(Some(right))) => {
            if left.sequence == right.sequence
                && (left.bundle_id != right.bundle_id
                    || left.source_commit != right.source_commit)
            {
                return Err(SupervisorError::IntegrityFailure(
                    "active version pointer slots have conflicting generations",
                ));
            }
            if left.sequence >= right.sequence {
                Some((0, left))
            } else {
                Some((1, right))
            }
        }
        (Ok(Some(record)), _) => Some((0, record)),
        (_, Ok(Some(record))) => Some((1, record)),
        _ => None,
    };
    if let Some((index, record)) = selected {
        return Ok(ActivePointerState::Slot { index, record });
    }

    // A previous KSE release used a two-line pointer. During migration, slot 1
    // is written before slot 0 is replaced so this legacy record remains a
    // recovery source if power is lost part-way through the migration.
    if let Some(record) = parse_legacy_active_pointer(
        &bytes[..ACTIVE_VERSION_POINTER_SLOT_BYTES],
    ) {
        return Ok(ActivePointerState::Legacy(record));
    }
    if bytes[..size as usize].iter().all(|byte| *byte == 0) {
        return Ok(ActivePointerState::Empty);
    }
    Ok(ActivePointerState::Corrupt)
}

fn write_active_pointer_slot(
    file: &mut File,
    index: usize,
    record: &ActivePointerRecord,
) -> Result<()> {
    if index > 1 {
        return Err(SupervisorError::InvalidInput(
            "active version pointer slot index is invalid",
        ));
    }
    let encoded = encode_active_pointer_slot(record)?;
    let offset = (index * ACTIVE_VERSION_POINTER_SLOT_BYTES) as u64;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(&encoded)?;
    file.sync_all()?;
    Ok(())
}

fn write_active_pointer(path: &Path, snapshot: &DeploymentSnapshot) -> Result<()> {
    if !valid_bundle_id(&snapshot.bundle_id) || !valid_commit_id(&snapshot.source_commit) {
        return Err(SupervisorError::InvalidInput(
            "active version pointer identifiers are invalid",
        ));
    }
    let mut file = crate::path_policy::open_existing_file_read_write_safe(path)?;
    let state = read_active_pointer_state(&mut file)?;
    let record = ActivePointerRecord {
        sequence: match &state {
            ActivePointerState::Empty | ActivePointerState::Corrupt => 1,
            ActivePointerState::Legacy(_) => 1,
            ActivePointerState::Slot { record, .. } => record.sequence.checked_add(1).ok_or(
                SupervisorError::IntegrityFailure("active version pointer sequence exhausted"),
            )?,
        },
        bundle_id: snapshot.bundle_id.clone(),
        source_commit: snapshot.source_commit.clone(),
    };

    match state {
        ActivePointerState::Empty | ActivePointerState::Corrupt => {
            // The journal is authoritative during recovery. If both pointer
            // slots are corrupt, replace slot 0 and keep slot 1 untouched until
            // the new complete record has been flushed.
            write_active_pointer_slot(&mut file, 0, &record)?;
            if file.metadata()?.len() < ACTIVE_VERSION_POINTER_FILE_BYTES {
                file.set_len(ACTIVE_VERSION_POINTER_FILE_BYTES)?;
                file.sync_all()?;
            }
        }
        ActivePointerState::Legacy(previous) => {
            // Seed the backup slot first. The legacy bytes in slot 0 remain
            // intact until the backup has reached stable storage.
            write_active_pointer_slot(&mut file, 1, &previous)?;
            write_active_pointer_slot(&mut file, 0, &record)?;
            if file.metadata()?.len() < ACTIVE_VERSION_POINTER_FILE_BYTES {
                file.set_len(ACTIVE_VERSION_POINTER_FILE_BYTES)?;
                file.sync_all()?;
            }
        }
        ActivePointerState::Slot { index, .. } => {
            // Only overwrite the inactive/older slot. The newest valid record
            // remains available if this write is torn or the machine loses power.
            write_active_pointer_slot(&mut file, 1 - index, &record)?;
            if file.metadata()?.len() < ACTIVE_VERSION_POINTER_FILE_BYTES {
                file.set_len(ACTIVE_VERSION_POINTER_FILE_BYTES)?;
                file.sync_all()?;
            }
        }
    }
    Ok(())
}

fn clear_active_pointer(path: &Path) -> Result<()> {
    let file = crate::path_policy::open_existing_file_read_write_safe(path)?;
    file.set_len(0)?;
    file.sync_all()?;
    Ok(())
}

/// Read the newest checksummed pointer slot. A torn inactive slot is ignored
/// while the previous complete generation remains readable. Legacy two-line
/// pointers are accepted for migration and are rewritten as dual-slot records
/// on the next journaled pointer update.
pub fn read_active_pointer(path: &Path) -> Result<Option<(String, String)>> {
    let mut file = crate::path_policy::open_existing_file_read_safe(path)?;
    match read_active_pointer_state(&mut file)? {
        ActivePointerState::Empty => Ok(None),
        ActivePointerState::Legacy(record) | ActivePointerState::Slot { record, .. } => {
            Ok(Some((record.bundle_id, record.source_commit)))
        }
        ActivePointerState::Corrupt => Err(SupervisorError::IntegrityFailure(
            "both active version pointer slots are invalid",
        )),
    }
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
    fn candidate_intent_precedes_materialization_and_can_be_abandoned() {
        let (journal_path, file) = temp_file("candidate-abandon");
        let verified = ProtectedVerifiedRecoveryBundle::test_fixture(BUNDLE_A, COMMIT_A);
        let mut journal = DeploymentJournal::from_file(file).unwrap();

        assert!(journal.begin_verified_candidate(&verified).is_ok());
        assert_eq!(
            journal.latest().map(|snapshot| snapshot.phase),
            Some(DeploymentPhase::Prepared)
        );
        assert!(journal.abandon_prepared_candidate(&verified).is_ok());
        assert_eq!(
            journal.latest().map(|snapshot| snapshot.phase),
            Some(DeploymentPhase::Reported)
        );
        assert!(journal.last_known_good().is_none());

        drop(journal);
        let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
        let recovered = DeploymentJournal::from_file(reopened).unwrap();
        assert_eq!(
            recovered.latest().map(|snapshot| snapshot.phase),
            Some(DeploymentPhase::Reported)
        );
        drop(recovered);
        fs::remove_file(journal_path).unwrap();
    }

    #[test]
    fn active_pointer_keeps_previous_generation_when_new_slot_is_torn() {
        let pointer_path = pointer_file("dual-slot-torn");
        let first = DeploymentSnapshot {
            bundle_id: BUNDLE_A.to_owned(),
            source_commit: COMMIT_A.to_owned(),
            phase: DeploymentPhase::Healthy,
            sequence: 1,
        };
        let second = DeploymentSnapshot {
            bundle_id: BUNDLE_B.to_owned(),
            source_commit: COMMIT_B.to_owned(),
            phase: DeploymentPhase::Healthy,
            sequence: 2,
        };

        assert!(write_active_pointer(&pointer_path, &first).is_ok());
        assert_eq!(
            fs::metadata(&pointer_path).map(|metadata| metadata.len()).ok(),
            Some(ACTIVE_VERSION_POINTER_FILE_BYTES)
        );
        assert!(write_active_pointer(&pointer_path, &second).is_ok());
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_B.to_owned(), COMMIT_B.to_owned()))
        );

        let mut file = OpenOptions::new().read(true).write(true).open(&pointer_path).unwrap();
        assert!(file.seek(SeekFrom::Start(ACTIVE_VERSION_POINTER_SLOT_BYTES as u64)).is_ok());
        assert!(file.write_all(&vec![0xA5; ACTIVE_VERSION_POINTER_SLOT_BYTES]).is_ok());
        assert!(file.sync_all().is_ok());
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn legacy_pointer_is_migrated_with_a_durable_backup_slot() {
        let pointer_path = pointer_file("legacy-migration");
        assert!(fs::write(&pointer_path, format!("{BUNDLE_A}\n{COMMIT_A}\n")).is_ok());
        let candidate = DeploymentSnapshot {
            bundle_id: BUNDLE_B.to_owned(),
            source_commit: COMMIT_B.to_owned(),
            phase: DeploymentPhase::Healthy,
            sequence: 2,
        };
        assert!(write_active_pointer(&pointer_path, &candidate).is_ok());
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_B.to_owned(), COMMIT_B.to_owned()))
        );

        let mut file = OpenOptions::new().read(true).write(true).open(&pointer_path).unwrap();
        assert!(file.seek(SeekFrom::Start(0)).is_ok());
        assert!(file.write_all(&vec![0xA5; ACTIVE_VERSION_POINTER_SLOT_BYTES]).is_ok());
        assert!(file.sync_all().is_ok());
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn active_pointer_fails_closed_when_no_valid_generation_remains() {
        let pointer_path = pointer_file("dual-slot-corrupt");
        let record = DeploymentSnapshot {
            bundle_id: BUNDLE_A.to_owned(),
            source_commit: COMMIT_A.to_owned(),
            phase: DeploymentPhase::Healthy,
            sequence: 1,
        };
        assert!(write_active_pointer(&pointer_path, &record).is_ok());
        let mut file = OpenOptions::new().read(true).write(true).open(&pointer_path).unwrap();
        assert!(file.seek(SeekFrom::Start(0)).is_ok());
        assert!(file.write_all(&vec![0xA5; ACTIVE_VERSION_POINTER_SLOT_BYTES * 2]).is_ok());
        assert!(file.sync_all().is_ok());
        assert!(read_active_pointer(&pointer_path).is_err());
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

    fn append_stable_release(
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
        bundle_id: &str,
        source_commit: &str,
    ) {
        for phase in [
            DeploymentPhase::Prepared,
            DeploymentPhase::Verified,
            DeploymentPhase::Snapshotted,
            DeploymentPhase::ActivationPending,
            DeploymentPhase::ActiveCandidate,
            DeploymentPhase::Healthy,
            DeploymentPhase::Reported,
        ] {
            journal.append_phase(bundle_id, source_commit, phase).unwrap();
        }
        let known_good = journal.last_known_good().unwrap().clone();
        assert!(write_active_pointer(pointer_path, &known_good).is_ok());
    }

    #[test]
    fn explicit_rollback_of_reported_release_uses_previous_known_good() {
        let (journal_path, file) = temp_file("stable-rollback");
        let pointer_path = pointer_file("stable-rollback");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        append_stable_release(&mut journal, &pointer_path, BUNDLE_A, COMMIT_A);
        append_stable_release(&mut journal, &pointer_path, BUNDLE_B, COMMIT_B);

        assert_eq!(
            journal.rollback_target().map(|value| value.bundle_id.as_str()),
            Some(BUNDLE_A)
        );
        assert_eq!(
            journal.rollback_to_last_known_good(&pointer_path).ok().as_deref(),
            Some(BUNDLE_A)
        );
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        assert_eq!(
            journal.latest().map(|value| value.phase),
            Some(DeploymentPhase::Reported)
        );

        drop(journal);
        let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
        let recovered = DeploymentJournal::from_file(reopened).unwrap();
        assert_eq!(
            recovered.last_known_good().map(|value| value.bundle_id.as_str()),
            Some(BUNDLE_A)
        );
        assert!(recovered.previous_known_good().is_none());
        drop(recovered);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn stable_rollback_without_previous_release_fails_without_changing_pointer() {
        let (journal_path, file) = temp_file("stable-rollback-no-previous");
        let pointer_path = pointer_file("stable-rollback-no-previous");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        append_stable_release(&mut journal, &pointer_path, BUNDLE_A, COMMIT_A);

        assert!(journal.rollback_to_last_known_good(&pointer_path).is_err());
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        assert_eq!(
            journal.latest().map(|value| value.phase),
            Some(DeploymentPhase::Reported)
        );

        drop(journal);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn crash_after_stable_rollback_intent_recovers_previous_known_good_idempotently() {
        let (journal_path, file) = temp_file("stable-rollback-crash");
        let pointer_path = pointer_file("stable-rollback-crash");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        append_stable_release(&mut journal, &pointer_path, BUNDLE_A, COMMIT_A);
        append_stable_release(&mut journal, &pointer_path, BUNDLE_B, COMMIT_B);
        journal.append_phase(
            BUNDLE_B,
            COMMIT_B,
            DeploymentPhase::RollbackPending,
        ).unwrap();
        drop(journal);

        let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
        let mut recovered = DeploymentJournal::from_file(reopened).unwrap();
        assert_eq!(
            recovered.reconcile_active_pointer(&pointer_path).ok(),
            Some(DeploymentRecovery::RestoredKnownGood {
                bundle_id: BUNDLE_A.to_owned()
            })
        );
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        drop(recovered);

        let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
        let mut recovered = DeploymentJournal::from_file(reopened).unwrap();
        assert_eq!(
            recovered.reconcile_active_pointer(&pointer_path).ok(),
            Some(DeploymentRecovery::KeptKnownGood {
                bundle_id: BUNDLE_A.to_owned()
            })
        );
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        drop(recovered);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn interrupted_partial_candidate_preserves_previous_known_good() {
        let (journal_path, file) = temp_file("partial-candidate-with-known-good");
        let pointer_path = pointer_file("partial-candidate-with-known-good");
        let mut journal = DeploymentJournal::from_file(file).unwrap();
        append_stable_release(&mut journal, &pointer_path, BUNDLE_A, COMMIT_A);
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::Prepared).unwrap();
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::Verified).unwrap();
        journal.append_phase(BUNDLE_B, COMMIT_B, DeploymentPhase::Snapshotted).unwrap();
        drop(journal);

        let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
        let mut recovered = DeploymentJournal::from_file(reopened).unwrap();
        assert_eq!(
            recovered.reconcile_active_pointer(&pointer_path).ok(),
            Some(DeploymentRecovery::UnactivatedCandidate {
                bundle_id: BUNDLE_B.to_owned()
            })
        );
        assert_eq!(
            read_active_pointer(&pointer_path).ok().flatten(),
            Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
        );
        drop(recovered);
        fs::remove_file(journal_path).unwrap();
        fs::remove_file(pointer_path).unwrap();
    }

    #[test]
    fn crash_after_active_pointer_switch_before_health_commit_restores_known_good() {
        for stop_after_active_candidate in [false, true] {
            let label = if stop_after_active_candidate {
                "crash-after-active-candidate"
            } else {
                "crash-after-pointer-switch"
            };
            let (journal_path, file) = temp_file(label);
            let pointer_path = pointer_file(label);
            let mut journal = DeploymentJournal::from_file(file).unwrap();
            append_stable_release(&mut journal, &pointer_path, BUNDLE_A, COMMIT_A);

            for phase in [
                DeploymentPhase::Prepared,
                DeploymentPhase::Verified,
                DeploymentPhase::Snapshotted,
                DeploymentPhase::ActivationPending,
            ] {
                journal.append_phase(BUNDLE_B, COMMIT_B, phase).unwrap();
            }

            // Simulate power loss after the durable pointer switch but before
            // the ActiveCandidate/Healthy journal records can be committed.
            let switched_pointer = DeploymentSnapshot {
                bundle_id: BUNDLE_B.to_owned(),
                source_commit: COMMIT_B.to_owned(),
                phase: DeploymentPhase::ActiveCandidate,
                sequence: journal.latest().unwrap().sequence + 1,
            };
            assert!(write_active_pointer(&pointer_path, &switched_pointer).is_ok());
            if stop_after_active_candidate {
                journal.append_phase(
                    BUNDLE_B,
                    COMMIT_B,
                    DeploymentPhase::ActiveCandidate,
                ).unwrap();
            }
            drop(journal);

            let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
            let mut recovered = DeploymentJournal::from_file(reopened).unwrap();
            assert_eq!(
                recovered.reconcile_active_pointer(&pointer_path).ok(),
                Some(DeploymentRecovery::RestoredKnownGood {
                    bundle_id: BUNDLE_A.to_owned(),
                })
            );
            assert_eq!(
                read_active_pointer(&pointer_path).ok().flatten(),
                Some((BUNDLE_A.to_owned(), COMMIT_A.to_owned()))
            );
            drop(recovered);

            let reopened = OpenOptions::new().read(true).append(true).open(&journal_path).unwrap();
            let mut recovered_again = DeploymentJournal::from_file(reopened).unwrap();
            assert_eq!(
                recovered_again.reconcile_active_pointer(&pointer_path).ok(),
                Some(DeploymentRecovery::KeptKnownGood {
                    bundle_id: BUNDLE_A.to_owned(),
                })
            );
            drop(recovered_again);
            fs::remove_file(journal_path).unwrap();
            fs::remove_file(pointer_path).unwrap();
        }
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
