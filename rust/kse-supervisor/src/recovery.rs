use crate::{
    deployment::valid_commit_id,
    path_policy::{canonical_file_under, canonical_directory, sha256_bytes, valid_sha256},
    Result,
    SupervisorError,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

pub const MAX_MANIFEST_BYTES: usize = 1_048_576;
pub const MAX_MANIFEST_FILES: usize = 10_000;
pub const MAX_RECOVERY_BYTES: u64 = 1_073_741_824;
pub const MAX_STARTUP_FAILURES: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryFile {
    pub path: String,
    pub length: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryManifest {
    pub schema_version: String,
    pub bundle_id: String,
    pub source_commit: String,
    pub created_at: String,
    pub files: Vec<RecoveryFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedRecoveryBundle {
    pub bundle_id: String,
    pub source_commit: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub manifest_sha256: String,
    files: Vec<RecoveryFile>,
}

/// Verifies a manifest against a digest read from supervisor-owned, OS-protected state.
/// The trust anchor MUST NOT be accepted from the Kira IPC client or model output.
pub fn verify_recovery_bundle(
    recovery_root: &Path,
    manifest_bytes: &[u8],
    trusted_manifest_sha256: &str,
) -> Result<VerifiedRecoveryBundle> {
    if manifest_bytes.is_empty() || manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(SupervisorError::IntegrityFailure("recovery manifest size is invalid"));
    }
    if !valid_sha256(trusted_manifest_sha256)
        || !constant_time_hex_eq(&sha256_bytes(manifest_bytes), trusted_manifest_sha256)
    {
        return Err(SupervisorError::IntegrityFailure("recovery manifest trust anchor does not match"));
    }

    let root = canonical_directory(recovery_root)?;
    let manifest: RecoveryManifest = serde_json::from_slice(manifest_bytes)?;
    if manifest.schema_version != "1.0"
        || !valid_identifier(&manifest.bundle_id)
        || !valid_commit_id(&manifest.source_commit)
        || manifest.created_at.is_empty()
        || manifest.created_at.len() > 64
        || manifest.files.is_empty()
        || manifest.files.len() > MAX_MANIFEST_FILES
    {
        return Err(SupervisorError::IntegrityFailure("recovery manifest metadata is invalid"));
    }

    let mut total_bytes = 0_u64;
    let mut seen_paths = BTreeSet::new();
    for entry in &manifest.files {
        let normalized_path = crate::path_policy::validate_relative_path(&entry.path)?;
        if !seen_paths.insert(normalized_path.to_ascii_lowercase()) {
            return Err(SupervisorError::IntegrityFailure("recovery manifest contains a duplicate path"));
        }
        if !valid_sha256(&entry.sha256) || entry.length > MAX_RECOVERY_BYTES {
            return Err(SupervisorError::IntegrityFailure("recovery file metadata is invalid"));
        }
        total_bytes = total_bytes
            .checked_add(entry.length)
            .ok_or(SupervisorError::IntegrityFailure("recovery bundle size overflow"))?;
        if total_bytes > MAX_RECOVERY_BYTES {
            return Err(SupervisorError::IntegrityFailure("recovery bundle exceeds the size ceiling"));
        }
        let file = canonical_file_under(&root, &entry.path)?;
        let (actual_length, actual_digest) =
            crate::path_policy::sha256_file_evidence_bounded(&file, MAX_RECOVERY_BYTES)?;
        if actual_length != entry.length {
            return Err(SupervisorError::IntegrityFailure("recovery file length does not match"));
        }
        if !constant_time_hex_eq(&actual_digest, &entry.sha256) {
            return Err(SupervisorError::IntegrityFailure("recovery file digest does not match"));
        }
    }

    Ok(VerifiedRecoveryBundle {
        bundle_id: manifest.bundle_id,
        source_commit: manifest.source_commit,
        file_count: manifest.files.len(),
        total_bytes,
        manifest_sha256: sha256_bytes(manifest_bytes),
        files: manifest.files,
    })
}

/// Proof that a recovery bundle passed verification against the installer-
/// provisioned Windows trust anchor. Its fields are private so untrusted callers
/// cannot manufacture a deployment authorization by constructing a public struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedVerifiedRecoveryBundle {
    verified: VerifiedRecoveryBundle,
    manifest_bytes: Vec<u8>,
    _private: (),
}

impl ProtectedVerifiedRecoveryBundle {
    pub fn bundle_id(&self) -> &str {
        &self.verified.bundle_id
    }

    pub fn source_commit(&self) -> &str {
        &self.verified.source_commit
    }

    pub fn manifest_sha256(&self) -> &str {
        &self.verified.manifest_sha256
    }

    /// Manifest entries retained only after protected-anchor verification.
    pub fn files(&self) -> &[RecoveryFile] {
        &self.verified.files
    }

    /// Exact manifest bytes covered by the protected trust-anchor digest.
    pub fn manifest_bytes(&self) -> &[u8] {
        &self.manifest_bytes
    }

    #[cfg(test)]
    pub(crate) fn test_fixture(bundle_id: &str, source_commit: &str) -> Self {
        Self {
            verified: VerifiedRecoveryBundle {
                bundle_id: bundle_id.to_owned(),
                source_commit: source_commit.to_owned(),
                file_count: 1,
                total_bytes: 1,
                manifest_sha256: "a".repeat(64),
                files: vec![RecoveryFile {
                    path: "fixture.bin".to_owned(),
                    length: 1,
                    sha256: "a".repeat(64),
                }],
            },
            manifest_bytes: Vec::new(),
            _private: (),
        }
    }
}

/// Verify a recovery bundle using the digest loaded from the protected
/// Windows trust-anchor file. The caller cannot supply or override the digest.
/// This verifies bundle integrity only; it does not activate or restore files.
#[cfg(windows)]
pub fn verify_recovery_bundle_with_protected_anchor(
    recovery_root: &Path,
    manifest_bytes: &[u8],
    protected_directory: &Path,
    service_sid: &str,
) -> Result<ProtectedVerifiedRecoveryBundle> {
    let trusted_manifest_sha256 =
        crate::windows_audit::read_protected_recovery_trust_anchor(
            protected_directory,
            service_sid,
        )?;
    let verified = verify_recovery_bundle(
        recovery_root,
        manifest_bytes,
        &trusted_manifest_sha256,
    )?;
    Ok(ProtectedVerifiedRecoveryBundle {
        verified,
        manifest_bytes: manifest_bytes.to_vec(),
        _private: (),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryMode {
    Normal,
    SafeMode,
    HaltForOwner,
}

pub fn recovery_mode(consecutive_startup_failures: u32) -> RecoveryMode {
    if consecutive_startup_failures == 0 {
        RecoveryMode::Normal
    } else if consecutive_startup_failures < MAX_STARTUP_FAILURES {
        RecoveryMode::SafeMode
    } else {
        RecoveryMode::HaltForOwner
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeploymentPhase {
    Prepared,
    Verified,
    Snapshotted,
    ActivationPending,
    ActiveCandidate,
    Healthy,
    RollbackPending,
    KnownGoodActive,
    Reported,
    Abandoned,
}

impl DeploymentPhase {
    pub fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Prepared, Self::Verified)
                | (Self::Verified, Self::Snapshotted)
                | (Self::Snapshotted, Self::ActivationPending)
                | (Self::ActivationPending, Self::ActiveCandidate)
                | (Self::ActiveCandidate, Self::Healthy)
                | (Self::ActivationPending, Self::RollbackPending)
                | (Self::ActiveCandidate, Self::RollbackPending)
                | (Self::RollbackPending, Self::KnownGoodActive)
                | (Self::RollbackPending, Self::Abandoned)
                | (Self::Healthy, Self::RollbackPending)
                | (Self::KnownGoodActive, Self::RollbackPending)
                | (Self::Reported, Self::RollbackPending)
                | (Self::Healthy, Self::Reported)
                | (Self::KnownGoodActive, Self::Reported)
                | (Self::Prepared, Self::Abandoned)
                | (Self::Verified, Self::Abandoned)
                | (Self::Snapshotted, Self::Abandoned)
                | (Self::Abandoned, Self::Reported)
        )
    }
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
        && value.as_bytes()[0].is_ascii_alphanumeric()
}

fn constant_time_hex_eq(expected: &str, supplied: &str) -> bool {
    if expected.len() != supplied.len() || !valid_sha256(supplied) {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in expected.bytes().zip(supplied.bytes()) {
        difference |= left.to_ascii_lowercase() ^ right.to_ascii_lowercase();
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

    fn temporary_root() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kse-recovery-{unique}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn corrupted_manifest_is_rejected_before_file_access() {
        let root = temporary_root();
        let manifest = br#"{"schema_version":"1.0"}"#;
        let result = verify_recovery_bundle(
            &root,
            manifest,
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        assert!(result.is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failure_count_enters_safe_mode_then_stops() {
        assert_eq!(recovery_mode(0), RecoveryMode::Normal);
        assert_eq!(recovery_mode(1), RecoveryMode::SafeMode);
        assert_eq!(recovery_mode(2), RecoveryMode::HaltForOwner);
    }

    #[test]
    fn deployment_journal_rejects_skipped_phases() {
        assert!(DeploymentPhase::Prepared.can_transition_to(DeploymentPhase::Verified));
        assert!(!DeploymentPhase::Prepared.can_transition_to(DeploymentPhase::Healthy));
        assert!(DeploymentPhase::Healthy.can_transition_to(DeploymentPhase::RollbackPending));
        assert!(!DeploymentPhase::Healthy.can_transition_to(DeploymentPhase::ActiveCandidate));
    }

    #[test]
    fn verified_bundle_checks_manifest_and_file_hashes() {
        let root = temporary_root();
        let contents = b"known-good recovery payload";
        assert!(fs::write(root.join("app.bin"), contents).is_ok());
        let manifest = RecoveryManifest {
            schema_version: "1.0".to_owned(),
            bundle_id: "bundle-1".to_owned(),
            source_commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            created_at: "2026-12-04T00:00:00Z".to_owned(),
            files: vec![RecoveryFile {
                path: "app.bin".to_owned(),
                length: contents.len() as u64,
                sha256: sha256_bytes(contents),
            }],
        };
        let encoded = serde_json::to_vec(&manifest);
        assert!(encoded.is_ok());
        let encoded = encoded.unwrap();
        let trusted_digest = sha256_bytes(&encoded);
        let verified = verify_recovery_bundle(&root, &encoded, &trusted_digest);
        assert!(verified.is_ok());
        let verified = verified.unwrap();
        assert_eq!(verified.file_count, 1);
        assert_eq!(verified.total_bytes, contents.len() as u64);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicate_recovery_paths_are_rejected() {
        let root = temporary_root();
        let contents = b"payload";
        assert!(fs::write(root.join("app.bin"), contents).is_ok());
        let entry = RecoveryFile {
            path: "app.bin".to_owned(),
            length: contents.len() as u64,
            sha256: sha256_bytes(contents),
        };
        let manifest = RecoveryManifest {
            schema_version: "1.0".to_owned(),
            bundle_id: "bundle-duplicate".to_owned(),
            source_commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            created_at: "2026-12-04T00:00:00Z".to_owned(),
            files: vec![entry.clone(), entry],
        };
        let encoded = serde_json::to_vec(&manifest);
        assert!(encoded.is_ok());
        let encoded = encoded.unwrap();
        let trusted_digest = sha256_bytes(&encoded);
        assert!(verify_recovery_bundle(&root, &encoded, &trusted_digest).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manifest_schema_is_strict() {
        let value = json!({
            "schema_version": "1.0",
            "bundle_id": "bundle-1",
            "source_commit": "0123456789abcdef",
            "created_at": "2026-12-04T00:00:00Z",
            "files": [{"path":"a.txt","length":1,"sha256":"0".repeat(64)}],
            "unexpected_permission": true
        });
        assert!(serde_json::from_value::<RecoveryManifest>(value).is_err());
    }
}
