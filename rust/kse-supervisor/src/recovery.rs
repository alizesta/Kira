use crate::{
    deployment::valid_commit_id,
    path_policy::{canonical_file_under, canonical_directory, sha256_bytes, valid_sha256},
    Result,
    SupervisorError,
};
use ring::signature::{self, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path, time::{SystemTime, UNIX_EPOCH}};

pub const MAX_MANIFEST_BYTES: usize = 1_048_576;
pub const MAX_MANIFEST_FILES: usize = 10_000;
pub const MAX_RECOVERY_BYTES: u64 = 1_073_741_824;
pub const MAX_STARTUP_FAILURES: u32 = 2;

pub const MAX_TRUST_POLICY_BYTES: usize = 65_536;
pub const MAX_SIGNED_ENVELOPE_BYTES: usize = 16_384;
const MAX_SIGNATURE_VALIDITY_SECONDS: u64 = 90 * 24 * 60 * 60;
const RECOVERY_SIGNATURE_DOMAIN: &str = "KIRA-RECOVERY-MANIFEST-ED25519-V1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseChannel {
    Stable,
    Preview,
    Recovery,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedReleaseKey {
    pub key_id: String,
    /// Raw 32-byte Ed25519 public key encoded as 64 lowercase/uppercase hex characters.
    pub public_key_hex: String,
    pub channels: Vec<ReleaseChannel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryChannelFloor {
    pub channel: ReleaseChannel,
    pub minimum_sequence: u64,
    pub minimum_release_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryTrustPolicy {
    pub schema_version: String,
    pub policy_id: String,
    pub minimum_supervisor_version: String,
    pub channel_floors: Vec<RecoveryChannelFloor>,
    pub keys: Vec<TrustedReleaseKey>,
    pub revoked_key_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedRecoveryManifest {
    pub schema_version: String,
    pub key_id: String,
    pub channel: ReleaseChannel,
    pub release_version: String,
    pub sequence: u64,
    pub bundle_id: String,
    pub source_commit: String,
    pub manifest_sha256: String,
    pub trust_policy_sha256: String,
    pub platform: String,
    pub architecture: String,
    pub minimum_supervisor_version: String,
    pub maximum_supervisor_version: Option<String>,
    pub issued_at_unix: u64,
    pub expires_at_unix: u64,
    pub signature_hex: String,
}

#[derive(Serialize)]
struct SignedRecoveryPayload<'a> {
    domain: &'static str,
    schema_version: &'a str,
    policy_id: &'a str,
    key_id: &'a str,
    channel: ReleaseChannel,
    release_version: &'a str,
    sequence: u64,
    bundle_id: &'a str,
    source_commit: &'a str,
    manifest_sha256: &'a str,
    trust_policy_sha256: &'a str,
    platform: &'a str,
    architecture: &'a str,
    minimum_supervisor_version: &'a str,
    maximum_supervisor_version: &'a Option<String>,
    issued_at_unix: u64,
    expires_at_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseProvenance {
    pub channel: ReleaseChannel,
    pub release_version: String,
    pub sequence: u64,
    pub key_id: String,
    pub bundle_id: String,
    pub source_commit: String,
    pub manifest_sha256: String,
    pub signature_sha256: String,
    pub trust_policy_sha256: String,
    pub issued_at_unix: u64,
    pub expires_at_unix: u64,
}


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
    pub provenance: Option<ReleaseProvenance>,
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
        provenance: None,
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
    signature_bytes: Vec<u8>,
    trust_policy_bytes: Vec<u8>,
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

    /// Exact manifest bytes covered by the Ed25519 release signature.
    pub fn manifest_bytes(&self) -> &[u8] {
        &self.manifest_bytes
    }

    /// Detached signed release envelope retained as immutable provenance.
    pub fn signature_bytes(&self) -> &[u8] {
        &self.signature_bytes
    }

    /// Owner-pinned trust-policy snapshot used to verify this candidate.
    pub fn trust_policy_bytes(&self) -> &[u8] {
        &self.trust_policy_bytes
    }

    pub fn provenance(&self) -> Option<&ReleaseProvenance> {
        self.verified.provenance.as_ref()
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
                provenance: None,
                files: vec![RecoveryFile {
                    path: "fixture.bin".to_owned(),
                    length: 1,
                    sha256: "a".repeat(64),
                }],
            },
            manifest_bytes: Vec::new(),
            signature_bytes: Vec::new(),
            trust_policy_bytes: Vec::new(),
            _private: (),
        }
    }
}

/// Verify a staged recovery bundle against the installer-pinned trust policy
/// and an Ed25519 detached signature. The signer cannot choose or override
/// the trust policy; it is loaded from the protected Windows audit directory.
#[cfg(windows)]
pub fn verify_recovery_bundle_with_protected_anchor(
    recovery_root: &Path,
    manifest_bytes: &[u8],
    signature_bytes: &[u8],
    protected_directory: &Path,
    service_sid: &str,
) -> Result<ProtectedVerifiedRecoveryBundle> {
    let trusted_policy_sha256 =
        crate::windows_audit::read_protected_recovery_trust_anchor(
            protected_directory,
            service_sid,
        )?;
    let trust_policy_bytes =
        crate::windows_audit::read_protected_recovery_trust_policy(
            protected_directory,
            service_sid,
        )?;
    let verified = verify_signed_recovery_bundle(
        recovery_root,
        manifest_bytes,
        signature_bytes,
        &trust_policy_bytes,
        &trusted_policy_sha256,
        unix_time_now()?,
    )?;
    Ok(ProtectedVerifiedRecoveryBundle {
        verified,
        manifest_bytes: manifest_bytes.to_vec(),
        signature_bytes: signature_bytes.to_vec(),
        trust_policy_bytes,
        _private: (),
    })
}

pub fn unix_time_now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .map_err(|_| SupervisorError::IntegrityFailure("system clock is before the Unix epoch"))
}

fn parse_semver(value: &str) -> Result<(u64, u64, u64)> {
    let mut parts = value.split('.');
    let mut parsed = [0_u64; 3];
    for slot in &mut parsed {
        let part = parts.next().ok_or(SupervisorError::IntegrityFailure(
            "release version must use numeric MAJOR.MINOR.PATCH",
        ))?;
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(SupervisorError::IntegrityFailure(
                "release version components must be canonical decimal integers",
            ));
        }
        *slot = part.parse::<u64>().map_err(|_| SupervisorError::IntegrityFailure(
            "release version component overflows",
        ))?;
    }
    if parts.next().is_some() {
        return Err(SupervisorError::IntegrityFailure(
            "release version must use numeric MAJOR.MINOR.PATCH",
        ));
    }
    Ok((parsed[0], parsed[1], parsed[2]))
}

fn decode_hex<const N: usize>(value: &str, label: &'static str) -> Result<[u8; N]> {
    if value.len() != N * 2 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SupervisorError::IntegrityFailure(label));
    }
    let mut output = [0_u8; N];
    for (index, byte) in output.iter_mut().enumerate() {
        let offset = index * 2;
        *byte = u8::from_str_radix(&value[offset..offset + 2], 16)
            .map_err(|_| SupervisorError::IntegrityFailure(label))?;
    }
    Ok(output)
}

fn validate_trust_policy(policy: &RecoveryTrustPolicy) -> Result<()> {
    if policy.schema_version != "1.0"
        || !valid_identifier(&policy.policy_id)
        || policy.keys.is_empty()
        || policy.keys.len() > 32
        || policy.channel_floors.len() != 3
        || policy.revoked_key_ids.len() > 32
    {
        return Err(SupervisorError::IntegrityFailure("recovery trust policy metadata is invalid"));
    }
    let installed = parse_semver(env!("CARGO_PKG_VERSION"))?;
    let required = parse_semver(&policy.minimum_supervisor_version)?;
    if installed < required {
        return Err(SupervisorError::IntegrityFailure("installed supervisor is below the trust-policy minimum version"));
    }

    let mut key_ids = BTreeSet::new();
    for key in &policy.keys {
        if !valid_identifier(&key.key_id)
            || !key_ids.insert(key.key_id.to_ascii_lowercase())
            || key.channels.is_empty()
            || key.channels.len() > 3
        {
            return Err(SupervisorError::IntegrityFailure("recovery trust policy contains an invalid or duplicate key"));
        }
        let _ = decode_hex::<32>(
            &key.public_key_hex,
            "recovery trust policy public key must be 32-byte hex",
        )?;
        let channels: BTreeSet<ReleaseChannel> = key.channels.iter().copied().collect();
        if channels.len() != key.channels.len() {
            return Err(SupervisorError::IntegrityFailure("trusted key repeats a release channel"));
        }
    }
    let mut revoked = BTreeSet::new();
    for key_id in &policy.revoked_key_ids {
        if !valid_identifier(key_id) || !revoked.insert(key_id.to_ascii_lowercase()) {
            return Err(SupervisorError::IntegrityFailure("recovery trust policy revocation list is invalid"));
        }
    }
    let mut floors = BTreeSet::new();
    for item in &policy.channel_floors {
        if item.minimum_sequence == 0
            || !floors.insert(item.channel)
            || parse_semver(&item.minimum_release_version)? == (0, 0, 0)
        {
            return Err(SupervisorError::IntegrityFailure("recovery channel floor is invalid or duplicated"));
        }
    }
    if ![
        ReleaseChannel::Stable,
        ReleaseChannel::Preview,
        ReleaseChannel::Recovery,
    ].iter().all(|channel| floors.contains(channel)) {
        return Err(SupervisorError::IntegrityFailure("recovery trust policy must define all channel floors"));
    }
    Ok(())
}

fn signed_payload_bytes(
    policy: &RecoveryTrustPolicy,
    envelope: &SignedRecoveryManifest,
) -> Result<Vec<u8>> {
    let payload = SignedRecoveryPayload {
        domain: RECOVERY_SIGNATURE_DOMAIN,
        schema_version: &envelope.schema_version,
        policy_id: &policy.policy_id,
        key_id: &envelope.key_id,
        channel: envelope.channel,
        release_version: &envelope.release_version,
        sequence: envelope.sequence,
        bundle_id: &envelope.bundle_id,
        source_commit: &envelope.source_commit,
        manifest_sha256: &envelope.manifest_sha256,
        trust_policy_sha256: &envelope.trust_policy_sha256,
        platform: &envelope.platform,
        architecture: &envelope.architecture,
        minimum_supervisor_version: &envelope.minimum_supervisor_version,
        maximum_supervisor_version: &envelope.maximum_supervisor_version,
        issued_at_unix: envelope.issued_at_unix,
        expires_at_unix: envelope.expires_at_unix,
    };
    Ok(serde_json::to_vec(&payload)?)
}

/// Verify a detached Ed25519 release envelope against an owner-pinned trust
/// policy. The signed payload binds the exact manifest digest, bundle identity,
/// source revision, channel, release sequence and supervisor compatibility.
pub fn verify_signed_recovery_bundle(
    recovery_root: &Path,
    manifest_bytes: &[u8],
    signature_bytes: &[u8],
    trust_policy_bytes: &[u8],
    trusted_policy_sha256: &str,
    now_unix: u64,
) -> Result<VerifiedRecoveryBundle> {
    if manifest_bytes.is_empty()
        || manifest_bytes.len() > MAX_MANIFEST_BYTES
        || signature_bytes.is_empty()
        || signature_bytes.len() > MAX_SIGNED_ENVELOPE_BYTES
        || trust_policy_bytes.is_empty()
        || trust_policy_bytes.len() > MAX_TRUST_POLICY_BYTES
    {
        return Err(SupervisorError::IntegrityFailure("signed recovery artifact size is invalid"));
    }
    if !valid_sha256(trusted_policy_sha256)
        || !constant_time_hex_eq(&sha256_bytes(trust_policy_bytes), trusted_policy_sha256)
    {
        return Err(SupervisorError::IntegrityFailure("recovery trust policy does not match the protected trust anchor"));
    }

    let policy: RecoveryTrustPolicy = serde_json::from_slice(trust_policy_bytes)?;
    validate_trust_policy(&policy)?;
    let envelope: SignedRecoveryManifest = serde_json::from_slice(signature_bytes)?;
    if envelope.schema_version != "1.0"
        || !valid_identifier(&envelope.key_id)
        || !valid_identifier(&envelope.bundle_id)
        || !valid_commit_id(&envelope.source_commit)
        || !valid_sha256(&envelope.manifest_sha256)
        || !valid_sha256(&envelope.trust_policy_sha256)
        || !constant_time_hex_eq(&sha256_bytes(manifest_bytes), &envelope.manifest_sha256)
        || !constant_time_hex_eq(trusted_policy_sha256, &envelope.trust_policy_sha256)
        || envelope.sequence == 0
        || envelope.platform != std::env::consts::OS
        || envelope.architecture != std::env::consts::ARCH
        || envelope.expires_at_unix <= envelope.issued_at_unix
        || envelope.issued_at_unix > now_unix
        || envelope.expires_at_unix <= now_unix
        || envelope.expires_at_unix - envelope.issued_at_unix > MAX_SIGNATURE_VALIDITY_SECONDS
    {
        return Err(SupervisorError::IntegrityFailure("signed recovery envelope metadata is invalid or expired"));
    }
    let release_version = parse_semver(&envelope.release_version)?;
    let installed_version = parse_semver(env!("CARGO_PKG_VERSION"))?;
    let minimum_version = parse_semver(&envelope.minimum_supervisor_version)?;
    if installed_version < minimum_version {
        return Err(SupervisorError::IntegrityFailure("candidate requires a newer recovery supervisor"));
    }
    if let Some(maximum) = &envelope.maximum_supervisor_version {
        let maximum_version = parse_semver(maximum)?;
        if maximum_version < minimum_version || installed_version > maximum_version {
            return Err(SupervisorError::IntegrityFailure("candidate is incompatible with this recovery supervisor version"));
        }
    }
    let policy_minimum = parse_semver(&policy.minimum_supervisor_version)?;
    if installed_version < policy_minimum || release_version == (0, 0, 0) {
        return Err(SupervisorError::IntegrityFailure("recovery release or trust-policy compatibility is invalid"));
    }

    let key = policy.keys.iter().find(|item| item.key_id == envelope.key_id)
        .ok_or(SupervisorError::IntegrityFailure("release signing key is not trusted"))?;
    if policy.revoked_key_ids.iter().any(|item| item.eq_ignore_ascii_case(&envelope.key_id)) {
        return Err(SupervisorError::IntegrityFailure("release signing key has been revoked"));
    }
    if !key.channels.contains(&envelope.channel) {
        return Err(SupervisorError::IntegrityFailure("release signing key is not authorized for this channel"));
    }
    let channel_floor = policy.channel_floors.iter()
        .find(|item| item.channel == envelope.channel)
        .ok_or(SupervisorError::IntegrityFailure("release channel has no minimum floor"))?;
    if envelope.sequence < channel_floor.minimum_sequence {
        return Err(SupervisorError::IntegrityFailure("release sequence is below the trusted channel floor"));
    }
    if release_version < parse_semver(&channel_floor.minimum_release_version)? {
        return Err(SupervisorError::IntegrityFailure("release version is below the trusted channel floor"));
    }

    let manifest: RecoveryManifest = serde_json::from_slice(manifest_bytes)?;
    if manifest.bundle_id != envelope.bundle_id || manifest.source_commit != envelope.source_commit {
        return Err(SupervisorError::IntegrityFailure("signed release identity does not match its recovery manifest"));
    }

    let public_key = decode_hex::<32>(
        &key.public_key_hex,
        "trusted Ed25519 public key is malformed",
    )?;
    let signature = decode_hex::<64>(
        &envelope.signature_hex,
        "release Ed25519 signature is malformed",
    )?;
    let payload = signed_payload_bytes(&policy, &envelope)?;
    UnparsedPublicKey::new(&signature::ED25519, &public_key)
        .verify(&payload, &signature)
        .map_err(|_| SupervisorError::IntegrityFailure("recovery release signature verification failed"))?;

    let mut verified = verify_recovery_bundle(
        recovery_root,
        manifest_bytes,
        &sha256_bytes(manifest_bytes),
    )?;
    verified.provenance = Some(ReleaseProvenance {
        channel: envelope.channel,
        release_version: envelope.release_version,
        sequence: envelope.sequence,
        key_id: envelope.key_id,
        bundle_id: envelope.bundle_id,
        source_commit: envelope.source_commit,
        manifest_sha256: envelope.manifest_sha256,
        signature_sha256: sha256_bytes(signature_bytes),
        trust_policy_sha256: envelope.trust_policy_sha256,
        issued_at_unix: envelope.issued_at_unix,
        expires_at_unix: envelope.expires_at_unix,
    });
    Ok(verified)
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
    use ring::signature::{Ed25519KeyPair, KeyPair};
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
    fn malformed_json_with_matching_trust_digest_is_rejected() {
        let root = temporary_root();
        let malformed = br#"{"schema_version":"1.0","files":["#;
        let trusted_digest = sha256_bytes(malformed);
        assert!(verify_recovery_bundle(&root, malformed, &trusted_digest).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicate_json_object_keys_are_rejected_even_with_matching_digest() {
        let root = temporary_root();
        let manifest = br#"{
            "schema_version":"1.0",
            "schema_version":"1.0",
            "bundle_id":"bundle-duplicate-json-key",
            "source_commit":"0123456789abcdef0123456789abcdef01234567",
            "created_at":"2026-12-04T00:00:00Z",
            "files":[{"path":"app.bin","length":1,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"}]
        }"#;
        let trusted_digest = sha256_bytes(manifest);
        assert!(verify_recovery_bundle(&root, manifest, &trusted_digest).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_manifest_rejects_traversal_drive_and_alternate_stream_paths() {
        let root = temporary_root();
        for hostile_path in [
            "../outside.bin",
            "nested/../../outside.bin",
            "C:/Windows/win.ini",
            "/etc/passwd",
            "safe/file.bin:alternate-stream",
        ] {
            let manifest = RecoveryManifest {
                schema_version: "1.0".to_owned(),
                bundle_id: "bundle-hostile-path".to_owned(),
                source_commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
                created_at: "2026-12-04T00:00:00Z".to_owned(),
                files: vec![RecoveryFile {
                    path: hostile_path.to_owned(),
                    length: 1,
                    sha256: "0".repeat(64),
                }],
            };
            let encoded = serde_json::to_vec(&manifest).unwrap();
            let trusted_digest = sha256_bytes(&encoded);
            assert!(
                verify_recovery_bundle(&root, &encoded, &trusted_digest).is_err(),
                "hostile manifest path should be rejected: {hostile_path}",
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn hex_encode(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut result = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            result.push(HEX[(byte >> 4) as usize] as char);
            result.push(HEX[(byte & 0x0f) as usize] as char);
        }
        result
    }

    fn test_signing_key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7_u8; 32]).unwrap()
    }

    fn test_trust_policy(public_key_hex: String) -> RecoveryTrustPolicy {
        RecoveryTrustPolicy {
            schema_version: "1.0".to_owned(),
            policy_id: "owner-release-policy".to_owned(),
            minimum_supervisor_version: "0.1.0".to_owned(),
            channel_floors: vec![
                RecoveryChannelFloor {
                    channel: ReleaseChannel::Stable, minimum_sequence: 4,
                    minimum_release_version: "1.2.3".to_owned(),
                },
                RecoveryChannelFloor {
                    channel: ReleaseChannel::Preview, minimum_sequence: 2,
                    minimum_release_version: "0.9.0".to_owned(),
                },
                RecoveryChannelFloor {
                    channel: ReleaseChannel::Recovery, minimum_sequence: 1,
                    minimum_release_version: "1.0.0".to_owned(),
                },
            ],
            keys: vec![TrustedReleaseKey {
                key_id: "release-ed25519-2026".to_owned(),
                public_key_hex,
                channels: vec![ReleaseChannel::Stable],
            }],
            revoked_key_ids: Vec::new(),
        }
    }

    fn signed_test_bundle(
        root: &Path,
        channel: ReleaseChannel,
        sequence: u64,
        issued_at: u64,
        expires_at: u64,
        policy: &RecoveryTrustPolicy,
        key: &Ed25519KeyPair,
    ) -> (Vec<u8>, Vec<u8>, Vec<u8>, String) {
        let contents = b"signed recovery release payload";
        fs::write(root.join("app.bin"), contents).unwrap();
        let manifest = RecoveryManifest {
            schema_version: "1.0".to_owned(),
            bundle_id: "signed-bundle-2026-12".to_owned(),
            source_commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            created_at: "2026-12-04T00:00:00Z".to_owned(),
            files: vec![RecoveryFile {
                path: "app.bin".to_owned(),
                length: contents.len() as u64,
                sha256: sha256_bytes(contents),
            }],
        };
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let manifest_digest = sha256_bytes(&manifest_bytes);
        let policy_bytes = serde_json::to_vec(policy).unwrap();
        let policy_digest = sha256_bytes(&policy_bytes);
        let mut envelope = SignedRecoveryManifest {
            schema_version: "1.0".to_owned(),
            key_id: "release-ed25519-2026".to_owned(),
            channel,
            release_version: "1.2.3".to_owned(),
            sequence,
            bundle_id: manifest.bundle_id,
            source_commit: manifest.source_commit,
            manifest_sha256: manifest_digest,
            trust_policy_sha256: policy_digest.clone(),
            platform: std::env::consts::OS.to_owned(),
            architecture: std::env::consts::ARCH.to_owned(),
            minimum_supervisor_version: "0.1.0".to_owned(),
            maximum_supervisor_version: Some("9.9.9".to_owned()),
            issued_at_unix: issued_at,
            expires_at_unix: expires_at,
            signature_hex: String::new(),
        };
        let payload = signed_payload_bytes(policy, &envelope).unwrap();
        envelope.signature_hex = hex_encode(key.sign(&payload).as_ref());
        let signature_bytes = serde_json::to_vec(&envelope).unwrap();
        (manifest_bytes, signature_bytes, policy_bytes, policy_digest)
    }

    #[test]
    fn recovery_trust_policy_rejects_duplicate_keys_floors_and_revocations() {
        let key = test_signing_key();
        let valid = test_trust_policy(hex_encode(key.public_key().as_ref()));
        assert!(validate_trust_policy(&valid).is_ok());

        let mut duplicate_key = valid.clone();
        duplicate_key.keys.push(duplicate_key.keys[0].clone());
        assert!(validate_trust_policy(&duplicate_key).is_err());

        let mut duplicate_floor = valid.clone();
        duplicate_floor.channel_floors[2].channel = ReleaseChannel::Stable;
        assert!(validate_trust_policy(&duplicate_floor).is_err());

        let mut zero_floor = valid.clone();
        zero_floor.channel_floors[0].minimum_sequence = 0;
        assert!(validate_trust_policy(&zero_floor).is_err());

        let mut duplicate_revocation = valid;
        duplicate_revocation.revoked_key_ids = vec![
            "release-ed25519-2026".to_owned(),
            "RELEASE-ED25519-2026".to_owned(),
        ];
        assert!(validate_trust_policy(&duplicate_revocation).is_err());
    }

    #[test]
    fn signed_recovery_bundle_accepts_valid_ed25519_provenance() {
        let root = temporary_root();
        let key = test_signing_key();
        let policy = test_trust_policy(hex_encode(key.public_key().as_ref()));
        let now = 1_798_000_000_u64;
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &root, ReleaseChannel::Stable, 4, now - 60, now + 3600, &policy, &key,
        );

        let verified = verify_signed_recovery_bundle(
            &root, &manifest, &signature, &policy_bytes, &policy_digest, now,
        ).unwrap();

        let provenance = verified.provenance.unwrap();
        assert_eq!(provenance.channel, ReleaseChannel::Stable);
        assert_eq!(provenance.release_version, "1.2.3");
        assert_eq!(provenance.sequence, 4);
        assert_eq!(provenance.key_id, "release-ed25519-2026");
        assert_eq!(provenance.bundle_id, "signed-bundle-2026-12");
        assert_eq!(provenance.manifest_sha256, sha256_bytes(&manifest));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn signed_recovery_bundle_rejects_manifest_tampering_and_bad_signature() {
        let root = temporary_root();
        let key = test_signing_key();
        let policy = test_trust_policy(hex_encode(key.public_key().as_ref()));
        let now = 1_798_000_000_u64;
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &root, ReleaseChannel::Stable, 4, now - 60, now + 3600, &policy, &key,
        );

        let mut tampered_manifest = manifest.clone();
        tampered_manifest.push(b' ');
        assert!(verify_signed_recovery_bundle(
            &root, &tampered_manifest, &signature, &policy_bytes, &policy_digest, now,
        ).is_err());

        let mut tampered_signature: SignedRecoveryManifest =
            serde_json::from_slice(&signature).unwrap();
        let replacement = if tampered_signature.signature_hex.starts_with("00") { "01" } else { "00" };
        tampered_signature.signature_hex.replace_range(0..2, replacement);
        let bad_signature = serde_json::to_vec(&tampered_signature).unwrap();
        assert!(verify_signed_recovery_bundle(
            &root, &manifest, &bad_signature, &policy_bytes, &policy_digest, now,
        ).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn signed_recovery_bundle_rejects_revoked_key_wrong_channel_and_old_sequence() {
        let key = test_signing_key();
        let now = 1_798_000_000_u64;

        let revoked_root = temporary_root();
        let mut revoked_policy = test_trust_policy(hex_encode(key.public_key().as_ref()));
        revoked_policy.revoked_key_ids.push("release-ed25519-2026".to_owned());
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &revoked_root, ReleaseChannel::Stable, 4, now - 60, now + 3600, &revoked_policy, &key,
        );
        assert!(verify_signed_recovery_bundle(
            &revoked_root, &manifest, &signature, &policy_bytes, &policy_digest, now,
        ).is_err());
        fs::remove_dir_all(revoked_root).unwrap();

        let channel_root = temporary_root();
        let stable_only = test_trust_policy(hex_encode(key.public_key().as_ref()));
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &channel_root, ReleaseChannel::Preview, 2, now - 60, now + 3600, &stable_only, &key,
        );
        assert!(verify_signed_recovery_bundle(
            &channel_root, &manifest, &signature, &policy_bytes, &policy_digest, now,
        ).is_err());
        fs::remove_dir_all(channel_root).unwrap();

        let floor_root = temporary_root();
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &floor_root, ReleaseChannel::Stable, 3, now - 60, now + 3600, &stable_only, &key,
        );
        assert!(verify_signed_recovery_bundle(
            &floor_root, &manifest, &signature, &policy_bytes, &policy_digest, now,
        ).is_err());
        fs::remove_dir_all(floor_root).unwrap();

        let version_floor_root = temporary_root();
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &version_floor_root, ReleaseChannel::Stable, 4, now - 60, now + 3600,
            &stable_only, &key,
        );
        let mut older: SignedRecoveryManifest = serde_json::from_slice(&signature).unwrap();
        older.release_version = "1.2.2".to_owned();
        let payload = signed_payload_bytes(&stable_only, &older).unwrap();
        older.signature_hex = hex_encode(key.sign(&payload).as_ref());
        let older_version_signature = serde_json::to_vec(&older).unwrap();
        assert!(verify_signed_recovery_bundle(
            &version_floor_root, &manifest, &older_version_signature,
            &policy_bytes, &policy_digest, now,
        ).is_err());
        fs::remove_dir_all(version_floor_root).unwrap();
    }

    #[test]
    fn release_versions_require_canonical_three_component_semver() {
        assert_eq!(parse_semver("1.2.3").ok(), Some((1, 2, 3)));
        assert!(parse_semver("01.2.3").is_err());
        assert!(parse_semver("1.02.3").is_err());
        assert!(parse_semver("1.2.03").is_err());
        assert!(parse_semver("1.2").is_err());
        assert!(parse_semver("1.2.3-preview").is_err());
    }

    #[test]
    fn signed_recovery_bundle_rejects_expired_policy_mismatch_and_bad_supervisor_range() {
        let root = temporary_root();
        let key = test_signing_key();
        let policy = test_trust_policy(hex_encode(key.public_key().as_ref()));
        let now = 1_798_000_000_u64;
        let (manifest, signature, policy_bytes, policy_digest) = signed_test_bundle(
            &root, ReleaseChannel::Stable, 4, now - 7200, now - 60, &policy, &key,
        );
        assert!(verify_signed_recovery_bundle(
            &root, &manifest, &signature, &policy_bytes, &policy_digest, now,
        ).is_err());

        assert!(verify_signed_recovery_bundle(
            &root, &manifest, &signature, &policy_bytes, &"0".repeat(64), now,
        ).is_err());

        let (valid_manifest, valid_signature, valid_policy, valid_digest) = signed_test_bundle(
            &root, ReleaseChannel::Stable, 4, now - 60, now + 3600, &policy, &key,
        );
        let mut envelope: SignedRecoveryManifest =
            serde_json::from_slice(&valid_signature).unwrap();
        envelope.minimum_supervisor_version = "99.0.0".to_owned();
        let payload = signed_payload_bytes(&policy, &envelope).unwrap();
        envelope.signature_hex = hex_encode(key.sign(&payload).as_ref());
        let incompatible_minimum = serde_json::to_vec(&envelope).unwrap();
        assert!(verify_signed_recovery_bundle(
            &root, &valid_manifest, &incompatible_minimum, &valid_policy, &valid_digest, now,
        ).is_err());

        envelope.minimum_supervisor_version = "0.1.0".to_owned();
        envelope.maximum_supervisor_version = Some("0.0.9".to_owned());
        let payload = signed_payload_bytes(&policy, &envelope).unwrap();
        envelope.signature_hex = hex_encode(key.sign(&payload).as_ref());
        let incompatible_maximum = serde_json::to_vec(&envelope).unwrap();
        assert!(verify_signed_recovery_bundle(
            &root, &valid_manifest, &incompatible_maximum, &valid_policy, &valid_digest, now,
        ).is_err());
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
