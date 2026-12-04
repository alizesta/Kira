//! Immutable, supervisor-owned Windows version materialization.
//!
//! Candidate files are copied from a protected-verification proof, hashed from
//! the same source handles used for copying, then receive a protected read-only
//! DACL for both the service and interactive Kira account. The service can
//! remove a version only through the Versions parent; it cannot edit its files.

use crate::{
    deployment::{read_active_pointer, DeploymentJournal, DeploymentRecovery},
    path_policy::{
        canonical_directory, canonical_file_under, open_existing_file_read_safe, sha256_bytes,
        valid_sha256, validate_relative_path,
    },
    recovery::{
        verify_recovery_bundle_with_protected_anchor, verify_signed_recovery_bundle,
        DeploymentPhase, ProtectedVerifiedRecoveryBundle, verify_recovery_bundle,
        RecoveryManifest, SignedRecoveryManifest, MAX_MANIFEST_BYTES, MAX_RECOVERY_BYTES,
    },
    Result, SupervisorError,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE},
    Security::{
        GetSecurityDescriptorDacl, ACL, PSECURITY_DESCRIPTOR, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION,
    },
    Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SetSecurityInfo,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    },
    Storage::FileSystem::{
        READ_CONTROL, WRITE_DAC,
        CreateDirectoryW, CreateFileW, GetDiskFreeSpaceExW, GetFileInformationByHandle,
        BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    },
};

const ALL_APPLICATION_PACKAGES_SID: &str = "S-1-15-2-1";
const PARENT_SERVICE_ACCESS: u32 = 0x0012_00A0;
const PARENT_TRAVERSE_ACCESS: u32 = 0x0010_0020;
const VERSIONS_ROOT_SERVICE_ACCESS: u32 = 0x0012_00E4;
const VERSIONS_ROOT_CLIENT_ACCESS: u32 = 0x0012_00A9;
const STAGING_ROOT_SERVICE_ACCESS: u32 = 0x0012_00A9;
const STAGING_ROOT_CLIENT_ACCESS: u32 = 0x0013_01FF;
const VERSION_READ_EXECUTE_ACCESS: u32 = 0x0012_00A9;
const MAX_VERSION_FILES: usize = 10_000;
const IMMUTABLE_MANIFEST_DIGEST_FILENAME: &str = "manifest.sha256";
const IMMUTABLE_SIGNATURE_FILENAME: &str = "manifest.signature.json";
const IMMUTABLE_TRUST_POLICY_FILENAME: &str = "recovery-trust-policy.json";
const MAX_VALIDATION_REPORT_BYTES: u64 = 1_048_576;
const REQUIRED_VALIDATION_CHECKS: [&str; 7] = [
    "static.diff_check",
    "python.compileall",
    "kse.focused_tests",
    "python.full_tests",
    "python.dependency_consistency",
    "rust.workspace_check",
    "windows.owner_smoke",
];
const DEPLOYMENT_MIN_FREE_SPACE_BYTES: u64 = 64 * 1024 * 1024;
const DEPLOYMENT_PER_FILE_OVERHEAD_BYTES: u64 = 4 * 1024;

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct LocalAllocation(PSECURITY_DESCRIPTOR);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

/// Public, authenticated active-version metadata for the Kira launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveVersion {
    pub bundle_id: String,
    pub source_commit: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackReadiness {
    KnownGoodVerified {
        bundle_id: String,
        source_commit: String,
    },
    FirstInstallCompatibilityFallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentPreflight {
    pub candidate_path: PathBuf,
    pub payload_bytes: u64,
    pub required_free_bytes: u64,
    pub available_free_bytes: u64,
    pub rollback: RollbackReadiness,
}

fn json_required_string<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<&'a str> {
    object.get(key).and_then(serde_json::Value::as_str).ok_or(
        SupervisorError::IntegrityFailure("validation report contains a missing or invalid string field"),
    )
}

fn json_allowed_keys(
    object: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> Result<()> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(SupervisorError::IntegrityFailure(
            "validation report contains an unsupported field",
        ));
    }
    Ok(())
}

fn valid_report_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

fn validate_report_evidence_refs(value: &serde_json::Value) -> Result<()> {
    let refs = value.as_array().ok_or(
        SupervisorError::IntegrityFailure("validation evidence references must be an array"),
    )?;
    if refs.is_empty() || refs.len() > 32 {
        return Err(SupervisorError::IntegrityFailure(
            "passing validation checks require 1..32 evidence references",
        ));
    }
    for reference in refs {
        let object = reference.as_object().ok_or(
            SupervisorError::IntegrityFailure("validation evidence reference must be an object"),
        )?;
        json_allowed_keys(object, &["ref_id", "kind", "revision", "sha256", "uri"])?;
        let ref_id = json_required_string(object, "ref_id")?;
        let kind = json_required_string(object, "kind")?;
        if !valid_report_identifier(ref_id)
            || !matches!(
                kind,
                "log" | "file" | "commit" | "tool_result" | "validation" | "event" | "metric"
            )
        {
            return Err(SupervisorError::IntegrityFailure(
                "validation evidence reference identity or kind is invalid",
            ));
        }
        if let Some(revision) = object.get("revision") {
            if !revision.as_str().is_some_and(|value| !value.is_empty() && value.len() <= 128) {
                return Err(SupervisorError::IntegrityFailure(
                    "validation evidence revision is invalid",
                ));
            }
        }
        if let Some(digest) = object.get("sha256") {
            if !digest.as_str().is_some_and(valid_sha256) {
                return Err(SupervisorError::IntegrityFailure(
                    "validation evidence digest is invalid",
                ));
            }
        }
        if let Some(uri) = object.get("uri") {
            if !uri.as_str().is_some_and(|value| value.len() <= 2048) {
                return Err(SupervisorError::IntegrityFailure(
                    "validation evidence URI is invalid",
                ));
            }
        }
    }
    Ok(())
}

/// Require a complete owner-local KSE-06.1 report bound to the exact candidate
/// source revision. Missing mandatory results, failures, and non-owner reports
/// block activation before any immutable version directory is created.
fn validate_deployment_validation_report(bytes: &[u8], source_commit: &str) -> Result<()> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_VALIDATION_REPORT_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "deployment validation report size is invalid",
        ));
    }
    let report: serde_json::Value = serde_json::from_slice(bytes)?;
    let object = report.as_object().ok_or(
        SupervisorError::IntegrityFailure("deployment validation report must be an object"),
    )?;
    json_allowed_keys(
        object,
        &[
            "schema_version",
            "report_id",
            "patch_sha256",
            "source_revision",
            "mode",
            "status",
            "checks",
            "started_at",
            "completed_at",
            "correlation_id",
        ],
    )?;
    if json_required_string(object, "schema_version")? != "1.0"
        || json_required_string(object, "mode")? != "OWNER_LOCAL"
        || json_required_string(object, "status")? != "PASS"
        || !valid_report_identifier(json_required_string(object, "report_id")?)
        || !valid_report_identifier(json_required_string(object, "correlation_id")?)
        || !valid_sha256(json_required_string(object, "patch_sha256")?)
    {
        return Err(SupervisorError::IntegrityFailure(
            "deployment validation report schema, mode, identity or aggregate status is invalid",
        ));
    }
    let report_revision = json_required_string(object, "source_revision")?;
    if !crate::deployment::valid_commit_id(report_revision)
        || !report_revision.eq_ignore_ascii_case(source_commit)
    {
        return Err(SupervisorError::IntegrityFailure(
            "deployment validation report does not match the candidate source revision",
        ));
    }
    for field in ["started_at", "completed_at"] {
        let value = json_required_string(object, field)?;
        if value.is_empty() || value.len() > 64 {
            return Err(SupervisorError::IntegrityFailure(
                "deployment validation report timestamp is invalid",
            ));
        }
    }

    let checks = object.get("checks").and_then(serde_json::Value::as_array).ok_or(
        SupervisorError::IntegrityFailure("deployment validation checks must be an array"),
    )?;
    if checks.is_empty() || checks.len() > 512 {
        return Err(SupervisorError::IntegrityFailure(
            "deployment validation check count is outside its limit",
        ));
    }

    let mut seen = BTreeSet::new();
    let mut required_passes = BTreeSet::new();
    for check in checks {
        let entry = check.as_object().ok_or(
            SupervisorError::IntegrityFailure("deployment validation check must be an object"),
        )?;
        json_allowed_keys(
            entry,
            &[
                "check_id",
                "status",
                "tier",
                "mandatory",
                "owner_only",
                "detail",
                "evidence_refs",
                "command",
                "exit_code",
                "duration_ms",
                "started_at",
                "completed_at",
                "waiver_reason",
            ],
        )?;
        let check_id = json_required_string(entry, "check_id")?;
        let status = json_required_string(entry, "status")?;
        let tier = json_required_string(entry, "tier")?;
        let mandatory = entry.get("mandatory").and_then(serde_json::Value::as_bool).ok_or(
            SupervisorError::IntegrityFailure("validation check mandatory flag is missing"),
        )?;
        let owner_only = entry.get("owner_only").and_then(serde_json::Value::as_bool).ok_or(
            SupervisorError::IntegrityFailure("validation check owner-only flag is missing"),
        )?;
        if !valid_report_identifier(check_id)
            || !seen.insert(check_id.to_owned())
            || !matches!(
                tier,
                "STATIC" | "IMPORT_SYNTAX" | "FOCUSED_TESTS" | "REGRESSION_TESTS"
                    | "PACKAGE_BUILD" | "OWNER_HARDWARE"
            )
            || !matches!(
                status,
                "PASS" | "FAIL" | "BLOCKED" | "NOT_RUN" | "INCONCLUSIVE" | "WAIVED"
            )
        {
            return Err(SupervisorError::IntegrityFailure(
                "deployment validation check identity, tier, status or uniqueness is invalid",
            ));
        }
        if status == "FAIL" || (mandatory && status != "PASS") {
            return Err(SupervisorError::IntegrityFailure(
                "deployment validation contains a failed or incomplete mandatory check",
            ));
        }
        if status == "PASS" {
            let evidence = entry.get("evidence_refs").ok_or(
                SupervisorError::IntegrityFailure("passing validation check lacks evidence"),
            )?;
            validate_report_evidence_refs(evidence)?;
        } else if status == "WAIVED" {
            let reason = json_required_string(entry, "waiver_reason")?;
            if mandatory || reason.trim().is_empty() || reason.len() > 2048 {
                return Err(SupervisorError::IntegrityFailure(
                    "mandatory or unjustified validation waiver is not allowed",
                ));
            }
        }
        if check_id == "windows.owner_smoke"
            && (!owner_only || tier != "OWNER_HARDWARE" || status != "PASS")
        {
            return Err(SupervisorError::IntegrityFailure(
                "Windows owner acceptance evidence is missing or incorrectly classified",
            ));
        }
        if REQUIRED_VALIDATION_CHECKS.contains(&check_id) {
            if !mandatory || status != "PASS" {
                return Err(SupervisorError::IntegrityFailure(
                    "a required KSE baseline validation check is not passed and mandatory",
                ));
            }
            required_passes.insert(check_id.to_owned());
        }
    }
    if REQUIRED_VALIDATION_CHECKS
        .iter()
        .any(|required| !required_passes.contains(*required))
    {
        return Err(SupervisorError::IntegrityFailure(
            "deployment validation report omits a required KSE baseline check",
        ));
    }
    Ok(())
}

fn verify_deployment_validation_report(
    source_root: &Path,
    verified: &ProtectedVerifiedRecoveryBundle,
) -> Result<()> {
    let entry = verified.files().iter().find(|file| {
        file.path.eq_ignore_ascii_case("validation-report.json")
    }).ok_or(SupervisorError::IntegrityFailure(
        "candidate manifest does not contain validation-report.json",
    ))?;
    if entry.length == 0 || entry.length > MAX_VALIDATION_REPORT_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "candidate validation report entry size is invalid",
        ));
    }
    let report_path = canonical_file_under(source_root, &entry.path)?;
    let mut report_file = open_existing_file_read_safe(&report_path)?;
    let metadata = report_file.metadata()?;
    if !metadata.is_file() || metadata.len() != entry.length {
        return Err(SupervisorError::IntegrityFailure(
            "candidate validation report changed after manifest verification",
        ));
    }
    let mut bytes = Vec::with_capacity(entry.length as usize);
    report_file
        .take(MAX_VALIDATION_REPORT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != entry.length
        || !constant_time_eq(&sha256_bytes(&bytes), &entry.sha256)
    {
        return Err(SupervisorError::IntegrityFailure(
            "candidate validation report bytes do not match the verified manifest",
        ));
    }
    validate_deployment_validation_report(&bytes, verified.source_commit())
}

/// Validated handle-backed view of the installer-provisioned Versions root.
pub struct WindowsDeploymentStore {
    versions_root: PathBuf,
    protected_audit_root: PathBuf,
    staging_root: PathBuf,
    service_sid: String,
    client_sid: String,
    _audit_root_handle: Option<crate::windows_audit::OwnedFileHandle>,
    _state_root_handle: OwnedHandle,
    _recovery_root_handle: OwnedHandle,
    _versions_root_handle: OwnedHandle,
    _staging_root_handle: OwnedHandle,
}

impl WindowsDeploymentStore {
    pub fn open(
        versions_root: &Path,
        protected_audit_root: &Path,
        service_sid: &str,
        client_sid: &str,
    ) -> Result<Self> {
        crate::windows_audit::validate_service_sid(service_sid)?;
        crate::windows_audit::ensure_service_sid_is_enabled(service_sid)?;
        validate_interactive_sid(client_sid)?;
        let (audit_root, audit_root_handle) =
            crate::windows_audit::validate_protected_audit_directory(
                protected_audit_root,
                service_sid,
            )?;

        let root = canonical_directory(versions_root)?;
        if root.file_name().is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Versions")) {
            return Err(SupervisorError::UnsafePath);
        }
        let state_root = root.parent().ok_or(SupervisorError::UnsafePath)?;
        if state_root.file_name().is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("KiraKSE")) {
            return Err(SupervisorError::UnsafePath);
        }
        let state_root = canonical_directory(state_root)?;
        let program_data = std::env::var_os("ProgramData").ok_or(
            SupervisorError::ProfileUnavailable("ProgramData environment path is unavailable"),
        )?;
        let expected_state_root =
            canonical_directory(&PathBuf::from(program_data).join("KiraKSE"))?;
        if state_root != expected_state_root {
            return Err(SupervisorError::UnsafePath);
        }
        let state_handle = open_directory_handle(
            &state_root,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        if read_handle_dacl_sddl(state_handle.0)? != state_root_sddl(service_sid, client_sid) {
            return Err(SupervisorError::IntegrityFailure(
                "KSE state-root DACL does not match the installer-provisioned traverse-only policy",
            ));
        }
        let recovery_root = audit_root.parent().ok_or(SupervisorError::UnsafePath)?;
        let recovery_root = canonical_directory(recovery_root)?;
        if recovery_root.file_name().is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Recovery"))
            || recovery_root.parent() != Some(state_root.as_path())
        {
            return Err(SupervisorError::UnsafePath);
        }
        if audit_root.file_name().is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Audit")) {
            return Err(SupervisorError::UnsafePath);
        }
        let recovery_handle = open_directory_handle(
            &recovery_root,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        if read_handle_dacl_sddl(recovery_handle.0)? != state_root_sddl(service_sid, client_sid) {
            return Err(SupervisorError::IntegrityFailure(
                "Recovery root DACL does not match the installer-provisioned traverse-only policy",
            ));
        }

        let versions_handle = open_directory_handle(
            &root,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        if read_handle_dacl_sddl(versions_handle.0)? != versions_root_sddl(service_sid, client_sid) {
            return Err(SupervisorError::IntegrityFailure(
                "Versions root DACL does not match the installer-provisioned policy",
            ));
        }

        let staging_root = recovery_root.join("Staging");
        let staging_root = canonical_directory(&staging_root)?;
        let staging_handle = open_directory_handle(
            &staging_root,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        if read_handle_dacl_sddl(staging_handle.0)? != staging_root_sddl(service_sid, client_sid) {
            return Err(SupervisorError::IntegrityFailure(
                "Staging root DACL does not match the installer-provisioned untrusted-input policy",
            ));
        }

        Ok(Self {
            versions_root: root,
            protected_audit_root: audit_root,
            staging_root,
            service_sid: service_sid.to_owned(),
            client_sid: client_sid.to_owned(),
            _audit_root_handle: Some(audit_root_handle),
            _state_root_handle: state_handle,
            _recovery_root_handle: recovery_handle,
            _versions_root_handle: versions_handle,
            _staging_root_handle: staging_handle,
        })
    }

    /// The directory name is a SHA-256 label, never the untrusted bundle ID.
    pub fn version_path(&self, bundle_id: &str) -> Result<PathBuf> {
        validate_bundle_id(bundle_id)?;
        Ok(self.versions_root.join(format!(
            "bundle-{}",
            sha256_bytes(bundle_id.as_bytes())
        )))
    }

    pub fn staging_bundle_path(&self, bundle_id: &str) -> Result<PathBuf> {
        validate_bundle_id(bundle_id)?;
        Ok(self.staging_root.join(format!(
            "bundle-{}",
            sha256_bytes(bundle_id.as_bytes())
        )))
    }

    /// Verify compatibility, storage capacity and the known-good rollback target
    /// before any candidate files are copied or an activation journal is started.
    pub fn preflight_candidate(
        &self,
        journal: &DeploymentJournal,
        source_root: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<DeploymentPreflight> {
        let source_root = canonical_directory(source_root)?;
        if !source_root.starts_with(&self.staging_root) {
            return Err(SupervisorError::UnsafePath);
        }
        verify_deployment_validation_report(&source_root, verified)?;
        if verified.files().is_empty()
            || verified.files().len() > MAX_VERSION_FILES
            || verified.manifest_bytes().is_empty()
            || verified.manifest_bytes().len() > MAX_MANIFEST_BYTES
            || verified.signature_bytes().is_empty()
            || verified.signature_bytes().len() > crate::recovery::MAX_SIGNED_ENVELOPE_BYTES
            || verified.trust_policy_bytes().is_empty()
            || verified.trust_policy_bytes().len() > crate::recovery::MAX_TRUST_POLICY_BYTES
            || verified.provenance().is_none()
            || sha256_bytes(verified.manifest_bytes()) != verified.manifest_sha256()
        {
            return Err(SupervisorError::IntegrityFailure(
                "verified candidate manifest proof is incomplete or inconsistent",
            ));
        }

        let manifest: RecoveryManifest = serde_json::from_slice(verified.manifest_bytes())?;
        if manifest.schema_version != "1.0"
            || manifest.bundle_id != verified.bundle_id()
            || manifest.source_commit != verified.source_commit()
            || manifest.files.len() != verified.files().len()
        {
            return Err(SupervisorError::IntegrityFailure(
                "candidate manifest is incompatible with the installed supervisor contract",
            ));
        }

        let mut has_supported_entrypoint = false;
        for entry in verified.files() {
            let relative = validate_relative_path(&entry.path)?;
            if is_reserved_deployment_metadata(&relative) {
                return Err(SupervisorError::InvalidInput(
                    "candidate cannot replace supervisor-owned deployment metadata",
                ));
            }
            if relative.eq_ignore_ascii_case("kira/main.py") {
                has_supported_entrypoint = true;
            }
        }
        if !has_supported_entrypoint {
            return Err(SupervisorError::IntegrityFailure(
                "candidate does not contain the supported Kira launch entrypoint",
            ));
        }

        if let Some(latest) = journal.latest() {
            if !matches!(
                latest.phase,
                DeploymentPhase::Healthy
                    | DeploymentPhase::KnownGoodActive
                    | DeploymentPhase::Reported
            ) {
                return Err(SupervisorError::ProfileUnavailable(
                    "a previous deployment requires reconciliation before another candidate can be prepared",
                ));
            }
        }

        let rollback = if let Some(known_good) = journal.last_known_good() {
            if known_good.bundle_id == verified.bundle_id() {
                return Err(SupervisorError::IntegrityFailure(
                    "candidate reuses the active known-good bundle identity",
                ));
            }
            self.verify_immutable_version(
                &known_good.bundle_id,
                &known_good.source_commit,
            )?;
            RollbackReadiness::KnownGoodVerified {
                bundle_id: known_good.bundle_id.clone(),
                source_commit: known_good.source_commit.clone(),
            }
        } else {
            RollbackReadiness::FirstInstallCompatibilityFallback
        };

        let candidate_path = self.version_path(verified.bundle_id())?;
        match fs::symlink_metadata(&candidate_path) {
            Ok(_) => {
                return Err(SupervisorError::IntegrityFailure(
                    "immutable candidate directory already exists; version directories are never overwritten",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }

        let payload_bytes = verified.files().iter().try_fold(0_u64, |total, entry| {
            total.checked_add(entry.length).ok_or(
                SupervisorError::IntegrityFailure("candidate payload size overflow"),
            )
        })?;
        if payload_bytes == 0 || payload_bytes > MAX_RECOVERY_BYTES {
            return Err(SupervisorError::IntegrityFailure(
                "candidate payload size is outside the deployment ceiling",
            ));
        }

        let signed_metadata_bytes = verified.signature_bytes().len()
            .checked_add(verified.trust_policy_bytes().len())
            .ok_or(SupervisorError::IntegrityFailure("signed metadata size overflow"))?;
        let required_free_bytes = required_deployment_free_space(
            payload_bytes,
            verified.manifest_bytes().len(),
            signed_metadata_bytes,
            verified.files().len(),
        )?;
        let available_free_bytes = available_disk_bytes(&self.versions_root)?;
        if available_free_bytes < required_free_bytes {
            return Err(SupervisorError::ProfileUnavailable(
                "insufficient free disk space for immutable candidate materialization and safety reserve",
            ));
        }

        Ok(DeploymentPreflight {
            candidate_path,
            payload_bytes,
            required_free_bytes,
            available_free_bytes,
            rollback,
        })
    }

    /// Verify a fixed staging directory against the protected owner trust anchor,
    /// materialize it immutably, journal the candidate and switch the active pointer.
    /// The caller must be an elevated owner process; the IPC layer enforces this.
    pub fn activate_staged_candidate(
        &self,
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
        bundle_id: &str,
    ) -> Result<ActiveVersion> {
        let staging_path = self.staging_bundle_path(bundle_id)?;
        let staging_path = canonical_directory(&staging_path)?;
        if !staging_path.starts_with(&self.staging_root) {
            return Err(SupervisorError::UnsafePath);
        }
        let manifest_path = canonical_file_under(&staging_path, "manifest.json")?;
        let manifest_bytes = read_bounded_manifest(&manifest_path)?;
        let signature_path = canonical_file_under(&staging_path, IMMUTABLE_SIGNATURE_FILENAME)?;
        let signature_bytes = read_bounded_sidecar(
            &signature_path,
            crate::recovery::MAX_SIGNED_ENVELOPE_BYTES,
        )?;
        let verified = verify_recovery_bundle_with_protected_anchor(
            &staging_path,
            &manifest_bytes,
            &signature_bytes,
            &self.protected_audit_root,
            &self.service_sid,
        )?;
        if verified.bundle_id() != bundle_id {
            return Err(SupervisorError::IntegrityFailure(
                "staged bundle ID does not match the owner activation request",
            ));
        }
        self.prepare_candidate(journal, &staging_path, &verified)?;
        self.activate_candidate(journal, pointer_path, &verified)?;
        self.active_version(pointer_path)?.ok_or(
            SupervisorError::IntegrityFailure(
                "candidate activation completed without an active version pointer",
            ),
        )
    }

    /// Materialize a protected candidate into a new immutable version directory.
    /// Existing version paths are never overwritten or repaired in place.
    fn materialize_verified_bundle(
        &self,
        source_root: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<PathBuf> {
        if verified.files().is_empty()
            || verified.files().len() > MAX_VERSION_FILES
            || verified.manifest_bytes().is_empty()
            || verified.manifest_bytes().len() > MAX_MANIFEST_BYTES
            || sha256_bytes(verified.manifest_bytes()) != verified.manifest_sha256()
        {
            return Err(SupervisorError::IntegrityFailure(
                "verified manifest proof is incomplete or inconsistent",
            ));
        }
        let source_root = canonical_directory(source_root)?;
        let destination_root = self.version_path(verified.bundle_id())?;
        let wide_path: Vec<u16> = destination_root.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let created = unsafe { CreateDirectoryW(wide_path.as_ptr(), null()) };
        if created == 0 {
            return Err(SupervisorError::IntegrityFailure(
                "version directory already exists or could not be created",
            ));
        }

        let root_handle = match open_directory_handle(
            &destination_root,
            READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES,
        ) {
            Ok(handle) => handle,
            Err(error) => {
                let _ = fs::remove_dir(&destination_root);
                return Err(error);
            }
        };
        if let Err(error) = apply_directory_dacl(
            root_handle.0,
            &temporary_version_directory_sddl(&self.service_sid, &self.client_sid),
        ) {
            drop(root_handle);
            let _ = fs::remove_dir(&destination_root);
            return Err(error);
        }
        drop(root_handle);

        let copy_result = self.copy_verified_files(
            &source_root,
            &destination_root,
            verified,
        );
        if let Err(error) = copy_result {
            let _ = fs::remove_dir_all(&destination_root);
            return Err(error);
        }

        let finalize_result = self.finalize_immutable_dacls(&destination_root);
        if let Err(error) = finalize_result {
            // A partially hardened orphan is intentionally retained. The
            // service will never activate it; owner cleanup is required.
            return Err(error);
        }
        self.verify_version_directory(verified.bundle_id())?;
        Ok(destination_root)
    }

    /// Re-open the immutable version and re-verify its manifest against the
    /// currently installed owner trust anchor before activation or health commit.
    pub fn verify_candidate(
        &self,
        bundle_id: &str,
        source_commit: &str,
    ) -> Result<ProtectedVerifiedRecoveryBundle> {
        let version_root = self.version_path(bundle_id)?;
        self.verify_version_directory(bundle_id)?;
        let manifest_path = canonical_file_under(&version_root, "manifest.json")?;
        let metadata = fs::metadata(&manifest_path)?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_MANIFEST_BYTES as u64 {
            return Err(SupervisorError::IntegrityFailure(
                "immutable version manifest type or size is invalid",
            ));
        }
        let manifest_bytes = read_bounded_manifest(&manifest_path)?;
        let stored_digest_path = canonical_file_under(
            &version_root,
            IMMUTABLE_MANIFEST_DIGEST_FILENAME,
        )?;
        let stored_digest = read_bounded_digest(&stored_digest_path)?;
        if stored_digest != sha256_bytes(&manifest_bytes) {
            return Err(SupervisorError::IntegrityFailure(
                "immutable manifest does not match its supervisor-owned digest record",
            ));
        }
        let signature_path = canonical_file_under(&version_root, IMMUTABLE_SIGNATURE_FILENAME)?;
        let signature_bytes = read_bounded_sidecar(
            &signature_path,
            crate::recovery::MAX_SIGNED_ENVELOPE_BYTES,
        )?;
        let manifest: RecoveryManifest = serde_json::from_slice(&manifest_bytes)?;
        self.verify_version_tree_dacls(&version_root, &manifest)?;
        let verified = verify_recovery_bundle_with_protected_anchor(
            &version_root,
            &manifest_bytes,
            &signature_bytes,
            &self.protected_audit_root,
            &self.service_sid,
        )?;
        if verified.bundle_id() != bundle_id || verified.source_commit() != source_commit {
            return Err(SupervisorError::IntegrityFailure(
                "immutable version identity does not match the deployment journal",
            ));
        }
        Ok(verified)
    }

    /// Re-hash an immutable version against its supervisor-owned per-version
    /// digest and verify the exact DACL tree. This remains valid after the
    /// current owner trust anchor rotates to a newer release.
    pub fn verify_immutable_version(&self, bundle_id: &str, source_commit: &str) -> Result<PathBuf> {
        let path = self.version_path(bundle_id)?;
        self.verify_version_directory(bundle_id)?;
        let manifest_path = canonical_file_under(&path, "manifest.json")?;
        let metadata = fs::metadata(&manifest_path)?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_MANIFEST_BYTES as u64 {
            return Err(SupervisorError::IntegrityFailure(
                "known-good immutable version manifest is missing or invalid",
            ));
        }
        let manifest_bytes = read_bounded_manifest(&manifest_path)?;
        let digest_path = canonical_file_under(
            &path,
            IMMUTABLE_MANIFEST_DIGEST_FILENAME,
        )?;
        let stored_digest = read_bounded_digest(&digest_path)?;
        if stored_digest != sha256_bytes(&manifest_bytes) {
            return Err(SupervisorError::IntegrityFailure(
                "known-good manifest does not match its supervisor-owned digest record",
            ));
        }
        let manifest: RecoveryManifest = serde_json::from_slice(&manifest_bytes)?;
        self.verify_version_tree_dacls(&path, &manifest)?;

        let signature_path = path.join(IMMUTABLE_SIGNATURE_FILENAME);
        let policy_path = path.join(IMMUTABLE_TRUST_POLICY_FILENAME);
        let signature_exists = match fs::symlink_metadata(&signature_path) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        let policy_exists = match fs::symlink_metadata(&policy_path) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if signature_exists != policy_exists {
            return Err(SupervisorError::IntegrityFailure(
                "known-good signed provenance sidecars are incomplete",
            ));
        }

        let verified = if signature_exists {
            // Revalidate using the immutable trust-policy snapshot that was
            // checked against the installer trust anchor when this version
            // was activated. Use its issue time so later expiry/revocation
            // does not make a legitimate rollback impossible.
            let signature_bytes = read_bounded_sidecar(
                &canonical_file_under(&path, IMMUTABLE_SIGNATURE_FILENAME)?,
                crate::recovery::MAX_SIGNED_ENVELOPE_BYTES,
            )?;
            let policy_bytes = read_bounded_sidecar(
                &canonical_file_under(&path, IMMUTABLE_TRUST_POLICY_FILENAME)?,
                crate::recovery::MAX_TRUST_POLICY_BYTES,
            )?;
            let envelope: SignedRecoveryManifest =
                serde_json::from_slice(&signature_bytes)?;
            let policy_digest = sha256_bytes(&policy_bytes);
            verify_signed_recovery_bundle(
                &path,
                &manifest_bytes,
                &signature_bytes,
                &policy_bytes,
                &policy_digest,
                envelope.issued_at_unix,
            )?
        } else {
            // Compatibility for releases installed before detached signatures:
            // retain their per-version supervisor-owned manifest digest.
            verify_recovery_bundle(&path, &manifest_bytes, &stored_digest)?
        };
        if verified.bundle_id != bundle_id || verified.source_commit != source_commit {
            return Err(SupervisorError::IntegrityFailure(
                "known-good immutable release identity does not match the deployment journal",
            ));
        }
        Ok(path)
    }

    pub fn prepare_candidate(
        &self,
        journal: &mut DeploymentJournal,
        source_root: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<PathBuf> {
        let _preflight = self.preflight_candidate(journal, source_root, verified)?;
        journal.begin_verified_candidate(verified)?;
        let path = match self.materialize_verified_bundle(source_root, verified) {
            Ok(path) => path,
            Err(error) => {
                // A failed copy/finalization never becomes launchable. Record
                // the abandonment; any ACL-hardened orphan remains owner-cleaned.
                journal.abandon_prepared_candidate(verified)?;
                return Err(error);
            }
        };
        journal.mark_candidate_snapshotted(verified)?;
        Ok(path)
    }

    pub fn activate_candidate(
        &self,
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        // Re-check the rollback target at the final activation boundary, not
        // only during preflight, so an unavailable/corrupted baseline blocks
        // candidate activation.
        if let Some(known_good) = journal.last_known_good() {
            self.verify_immutable_version(
                &known_good.bundle_id,
                &known_good.source_commit,
            )?;
        }
        let _verified_again = self.verify_candidate(
            verified.bundle_id(),
            verified.source_commit(),
        )?;
        journal.activate_verified_candidate(pointer_path, verified)
    }

    pub fn mark_candidate_healthy(
        &self,
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        self.report_candidate_healthy(
            journal,
            pointer_path,
            verified.bundle_id(),
            verified.source_commit(),
        )
    }

    pub fn report_candidate_healthy(
        &self,
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
        bundle_id: &str,
        source_commit: &str,
    ) -> Result<()> {
        if read_active_pointer(pointer_path)?
            != Some((bundle_id.to_owned(), source_commit.to_owned()))
        {
            return Err(SupervisorError::IntegrityFailure(
                "health report does not match the currently active candidate",
            ));
        }
        let verified = self.verify_candidate(bundle_id, source_commit)?;
        journal.mark_candidate_healthy(&verified)
    }

    pub fn rollback_to_last_known_good(
        &self,
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
    ) -> Result<String> {
        if let Some(rollback_target) = journal.rollback_target().cloned() {
            self.verify_immutable_version(
                &rollback_target.bundle_id,
                &rollback_target.source_commit,
            )?;
        }
        journal.rollback_to_last_known_good(pointer_path)
    }

    pub fn reconcile(
        &self,
        journal: &mut DeploymentJournal,
        pointer_path: &Path,
    ) -> Result<DeploymentRecovery> {
        let recovery = journal.reconcile_active_pointer(pointer_path)?;
        if let Some((bundle_id, source_commit)) = read_active_pointer(pointer_path)? {
            let known_good = journal.last_known_good().ok_or(
                SupervisorError::IntegrityFailure(
                    "active pointer exists without a durable known-good journal entry",
                ),
            )?;
            if known_good.bundle_id != bundle_id || known_good.source_commit != source_commit {
                return Err(SupervisorError::IntegrityFailure(
                    "active pointer does not match the durable known-good deployment",
                ));
            }
            self.verify_immutable_version(&bundle_id, &source_commit)?;
        }
        Ok(recovery)
    }

    pub fn active_version(&self, pointer_path: &Path) -> Result<Option<ActiveVersion>> {
        let Some((bundle_id, source_commit)) = read_active_pointer(pointer_path)? else {
            return Ok(None);
        };
        let path = self.verify_immutable_version(&bundle_id, &source_commit)?;
        Ok(Some(ActiveVersion {
            bundle_id,
            source_commit,
            path,
        }))
    }

    fn verify_version_tree_dacls(
        &self,
        version_root: &Path,
        manifest: &RecoveryManifest,
    ) -> Result<()> {
        for metadata_name in ["manifest.json", IMMUTABLE_MANIFEST_DIGEST_FILENAME] {
            let metadata_path = canonical_file_under(version_root, metadata_name)?;
            if read_path_dacl_sddl(&metadata_path, false)?
                != immutable_version_file_sddl(&self.service_sid, &self.client_sid)
            {
                return Err(SupervisorError::IntegrityFailure(
                    "immutable supervisor metadata file DACL is not exact",
                ));
            }
        }
        let signature_path = version_root.join(IMMUTABLE_SIGNATURE_FILENAME);
        let policy_path = version_root.join(IMMUTABLE_TRUST_POLICY_FILENAME);
        let signature_exists = match fs::symlink_metadata(&signature_path) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        let policy_exists = match fs::symlink_metadata(&policy_path) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if signature_exists != policy_exists {
            return Err(SupervisorError::IntegrityFailure(
                "immutable signed provenance sidecars are incomplete",
            ));
        }
        if signature_exists {
            for metadata_name in [IMMUTABLE_SIGNATURE_FILENAME, IMMUTABLE_TRUST_POLICY_FILENAME] {
                let metadata_path = canonical_file_under(version_root, metadata_name)?;
                if read_path_dacl_sddl(&metadata_path, false)?
                    != immutable_version_file_sddl(&self.service_sid, &self.client_sid)
                {
                    return Err(SupervisorError::IntegrityFailure(
                        "immutable signed provenance DACL is not exact",
                    ));
                }
            }
        }
        if manifest.files.is_empty() || manifest.files.len() > MAX_VERSION_FILES {
            return Err(SupervisorError::IntegrityFailure(
                "immutable manifest file count is outside the deployment ceiling",
            ));
        }
        let mut total_bytes = 0_u64;
        let mut directories = BTreeSet::new();
        for entry in &manifest.files {
            total_bytes = total_bytes
                .checked_add(entry.length)
                .ok_or(SupervisorError::IntegrityFailure("immutable version size overflow"))?;
            if total_bytes > MAX_RECOVERY_BYTES {
                return Err(SupervisorError::IntegrityFailure(
                    "immutable version exceeds the recovery byte ceiling",
                ));
            }
            let relative = validate_relative_path(&entry.path)?;
            if is_reserved_deployment_metadata(&relative) {
                return Err(SupervisorError::IntegrityFailure(
                    "manifest contains a reserved supervisor metadata path",
                ));
            }
            let file_path = canonical_file_under(version_root, &relative)?;
            if read_path_dacl_sddl(&file_path, false)?
                != immutable_version_file_sddl(&self.service_sid, &self.client_sid)
            {
                return Err(SupervisorError::IntegrityFailure(
                    "immutable version file DACL is not exact",
                ));
            }
            if let Some(parent) = file_path.parent() {
                let mut current = parent.to_path_buf();
                while current.as_path() != version_root {
                    directories.insert(current.clone());
                    current = current.parent().ok_or(SupervisorError::UnsafePath)?.to_path_buf();
                }
            }
        }
        for directory in directories {
            if read_path_dacl_sddl(&directory, true)?
                != immutable_version_directory_sddl(&self.service_sid, &self.client_sid)
            {
                return Err(SupervisorError::IntegrityFailure(
                    "immutable version subdirectory DACL is not exact",
                ));
            }
        }
        Ok(())
    }

    fn verify_version_directory(&self, bundle_id: &str) -> Result<()> {
        let path = self.version_path(bundle_id)?;
        let handle = open_directory_handle(
            &path,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        if read_handle_dacl_sddl(handle.0)? != immutable_version_directory_sddl(
            &self.service_sid,
            &self.client_sid,
        ) {
            return Err(SupervisorError::IntegrityFailure(
                "immutable version directory DACL is not exact",
            ));
        }
        Ok(())
    }

    fn copy_verified_files(
        &self,
        source_root: &Path,
        destination_root: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        let mut total_bytes = 0_u64;
        let mut directories = BTreeSet::new();
        let mut files = Vec::with_capacity(verified.files().len() + 1);
        for entry in verified.files() {
            let relative = validate_relative_path(&entry.path)?;
            if is_reserved_deployment_metadata(&relative) {
                return Err(SupervisorError::InvalidInput(
                    "recovery bundle cannot replace supervisor-owned metadata files",
                ));
            }
            total_bytes = total_bytes
                .checked_add(entry.length)
                .ok_or(SupervisorError::IntegrityFailure("version size overflow"))?;
            if total_bytes > MAX_RECOVERY_BYTES {
                return Err(SupervisorError::IntegrityFailure(
                    "version materialization exceeds the recovery byte ceiling",
                ));
            }
            let source_path = canonical_file_under(source_root, &relative)?;
            let mut source = open_existing_file_read_safe(&source_path)?;
            let metadata = source.metadata()?;
            if !metadata.is_file() || metadata.len() != entry.length {
                return Err(SupervisorError::IntegrityFailure(
                    "recovery source file type or length changed during materialization",
                ));
            }
            let destination = destination_root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
                let mut current = parent.to_path_buf();
                while current.as_path() != destination_root {
                    directories.insert(current.clone());
                    current = current.parent().ok_or(SupervisorError::UnsafePath)?.to_path_buf();
                }
            }
            let mut output = OpenOptions::new().write(true).create_new(true).open(&destination)?;
            copy_and_verify(&mut source, &mut output, entry.length, &entry.sha256)?;
            output.flush()?;
            output.sync_all()?;
            files.push(destination);
        }

        let signature_path = destination_root.join(IMMUTABLE_SIGNATURE_FILENAME);
        let mut signature_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&signature_path)?;
        signature_file.write_all(verified.signature_bytes())?;
        signature_file.flush()?;
        signature_file.sync_all()?;
        files.push(signature_path);

        let trust_policy_path = destination_root.join(IMMUTABLE_TRUST_POLICY_FILENAME);
        let mut trust_policy_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&trust_policy_path)?;
        trust_policy_file.write_all(verified.trust_policy_bytes())?;
        trust_policy_file.flush()?;
        trust_policy_file.sync_all()?;
        files.push(trust_policy_path);

        let manifest_path = destination_root.join("manifest.json");
        let mut manifest_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&manifest_path)?;
        manifest_file.write_all(verified.manifest_bytes())?;
        manifest_file.flush()?;
        manifest_file.sync_all()?;
        files.push(manifest_path);

        let digest_path = destination_root.join(IMMUTABLE_MANIFEST_DIGEST_FILENAME);
        let mut digest_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&digest_path)?;
        digest_file.write_all(verified.manifest_sha256().as_bytes())?;
        digest_file.flush()?;
        digest_file.sync_all()?;
        files.push(digest_path);

        // Files are hardened first; directories are then hardened bottom-up.
        for file in &files {
            apply_path_dacl(
                file,
                false,
                &immutable_version_file_sddl(&self.service_sid, &self.client_sid),
            )?;
        }
        let mut directories: Vec<PathBuf> = directories.into_iter().collect();
        directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        for directory in &directories {
            apply_path_dacl(
                directory,
                true,
                &immutable_version_directory_sddl(&self.service_sid, &self.client_sid),
            )?;
        }
        Ok(())
    }

    fn finalize_immutable_dacls(&self, destination_root: &Path) -> Result<()> {
        apply_path_dacl(
            destination_root,
            true,
            &immutable_version_directory_sddl(&self.service_sid, &self.client_sid),
        )
    }
}

fn required_deployment_free_space(
    payload_bytes: u64,
    manifest_bytes: usize,
    signed_metadata_bytes: usize,
    file_count: usize,
) -> Result<u64> {
    if payload_bytes == 0 || payload_bytes > MAX_RECOVERY_BYTES || file_count == 0
        || signed_metadata_bytes == 0
        || signed_metadata_bytes > crate::recovery::MAX_SIGNED_ENVELOPE_BYTES
            + crate::recovery::MAX_TRUST_POLICY_BYTES
    {
        return Err(SupervisorError::IntegrityFailure(
            "candidate size or file count is outside the deployment ceiling",
        ));
    }
    let file_count = u64::try_from(file_count)
        .map_err(|_| SupervisorError::IntegrityFailure("candidate file count conversion failed"))?;
    // Four additional immutable files are written: manifest, digest,
    // detached signature envelope and trust-policy snapshot.
    let allocation_count = file_count.checked_add(4).ok_or(
        SupervisorError::IntegrityFailure("candidate allocation count overflow"),
    )?;
    let allocation_overhead = allocation_count
        .checked_mul(DEPLOYMENT_PER_FILE_OVERHEAD_BYTES)
        .ok_or(SupervisorError::IntegrityFailure(
            "candidate allocation overhead overflow",
        ))?;
    let metadata_bytes = u64::try_from(manifest_bytes)
        .map_err(|_| SupervisorError::IntegrityFailure("candidate metadata size overflow"))?
        .checked_add(u64::try_from(signed_metadata_bytes).map_err(|_| {
            SupervisorError::IntegrityFailure("signed metadata size conversion failed")
        })?)
        .and_then(|value| value.checked_add(64))
        .ok_or(SupervisorError::IntegrityFailure(
            "candidate metadata size overflow",
        ))?;
    payload_bytes
        .checked_add(metadata_bytes)
        .and_then(|value| value.checked_add(allocation_overhead))
        .and_then(|value| value.checked_add(DEPLOYMENT_MIN_FREE_SPACE_BYTES))
        .ok_or(SupervisorError::IntegrityFailure(
            "candidate free-space requirement overflow",
        ))
}

fn available_disk_bytes(path: &Path) -> Result<u64> {
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut available_to_caller = 0_u64;
    let mut total_bytes = 0_u64;
    let mut total_free_bytes = 0_u64;
    let queried = unsafe {
        GetDiskFreeSpaceExW(
            wide_path.as_ptr(),
            &mut available_to_caller,
            &mut total_bytes,
            &mut total_free_bytes,
        )
    };
    if queried == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(available_to_caller)
}

fn read_bounded_digest(path: &Path) -> Result<String> {
    let mut file = open_existing_file_read_safe(path)?;
    let mut bytes = Vec::with_capacity(65);
    file.take(65).read_to_end(&mut bytes)?;
    if bytes.len() != 64 || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return Err(SupervisorError::IntegrityFailure(
            "immutable manifest digest record must contain exactly 64 ASCII hex characters",
        ));
    }
    let digest = String::from_utf8(bytes)
        .map_err(|_| SupervisorError::IntegrityFailure("immutable manifest digest is not ASCII"))?;
    if !valid_sha256(&digest) {
        return Err(SupervisorError::IntegrityFailure(
            "immutable manifest digest record is malformed",
        ));
    }
    Ok(digest)
}

fn is_reserved_deployment_metadata(path: &str) -> bool {
    path.eq_ignore_ascii_case("manifest.json")
        || path.eq_ignore_ascii_case(IMMUTABLE_MANIFEST_DIGEST_FILENAME)
        || path.eq_ignore_ascii_case(IMMUTABLE_SIGNATURE_FILENAME)
        || path.eq_ignore_ascii_case(IMMUTABLE_TRUST_POLICY_FILENAME)
}

fn read_bounded_sidecar(path: &Path, maximum: usize) -> Result<Vec<u8>> {
    let mut file = open_existing_file_read_safe(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > maximum as u64 {
        return Err(SupervisorError::IntegrityFailure(
            "recovery signature metadata type or size is invalid",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(maximum as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > maximum {
        return Err(SupervisorError::IntegrityFailure(
            "recovery signature metadata exceeds its configured size ceiling",
        ));
    }
    Ok(bytes)
}

fn read_bounded_manifest(path: &Path) -> Result<Vec<u8>> {
    let mut file = open_existing_file_read_safe(path)?;
    let mut bytes = Vec::with_capacity(MAX_MANIFEST_BYTES.min(64 * 1024));
    file.take(MAX_MANIFEST_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "version manifest exceeds the configured byte ceiling",
        ));
    }
    Ok(bytes)
}

fn copy_and_verify(
    source: &mut File,
    destination: &mut File,
    expected_length: u64,
    expected_sha256: &str,
) -> Result<()> {
    let mut digest = Sha256::new();
    let mut copied = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        copied = copied
            .checked_add(read as u64)
            .ok_or(SupervisorError::IntegrityFailure("version file length overflow"))?;
        if copied > expected_length || copied > MAX_RECOVERY_BYTES {
            return Err(SupervisorError::IntegrityFailure(
                "recovery source file grew beyond its manifest length",
            ));
        }
        digest.update(&buffer[..read]);
        destination.write_all(&buffer[..read])?;
    }
    let actual = hex_digest(&digest.finalize());
    if copied != expected_length || !constant_time_eq(&actual, expected_sha256) {
        return Err(SupervisorError::IntegrityFailure(
            "version file bytes do not match the protected manifest digest",
        ));
    }
    Ok(())
}

fn read_path_dacl_sddl(path: &Path, directory: bool) -> Result<String> {
    if directory {
        let handle = open_directory_handle(path, READ_CONTROL | FILE_READ_ATTRIBUTES)?;
        return read_handle_dacl_sddl(handle.0);
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            READ_CONTROL | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let guard = OwnedHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(guard.0, &mut information) };
    if read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || information.nNumberOfLinks != 1
    {
        return Err(SupervisorError::UnsafePath);
    }
    read_handle_dacl_sddl(guard.0)
}

fn apply_path_dacl(path: &Path, directory: bool, sddl: &str) -> Result<()> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let flags = FILE_FLAG_OPEN_REPARSE_POINT
        | if directory { FILE_FLAG_BACKUP_SEMANTICS } else { 0 };
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_EXISTING,
            flags,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let guard = OwnedHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(guard.0, &mut information) };
    if read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (information.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && information.nNumberOfLinks != 1)
    {
        return Err(SupervisorError::UnsafePath);
    }
    set_handle_dacl(guard.0, sddl)
}

fn apply_directory_dacl(handle: HANDLE, sddl: &str) -> Result<()> {
    set_handle_dacl(handle, sddl)
}

fn set_handle_dacl(handle: HANDLE, sddl: &str) -> Result<()> {
    let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    };
    if converted == 0 || descriptor.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let descriptor_guard = LocalAllocation(descriptor);
    let mut present = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut defaulted = 0;
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(descriptor_guard.0, &mut present, &mut dacl, &mut defaulted)
    };
    if got_dacl == 0 || present == 0 || dacl.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "version DACL could not be constructed",
        ));
    }
    let result = unsafe {
        SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null_mut(),
        )
    };
    if result != 0 {
        return Err(std::io::Error::from_raw_os_error(result as i32).into());
    }
    if read_handle_dacl_sddl(handle)? != sddl {
        return Err(SupervisorError::IntegrityFailure(
            "version DACL did not persist exactly as requested",
        ));
    }
    Ok(())
}

fn open_directory_handle(path: &Path, access: u32) -> Result<OwnedHandle> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let guard = OwnedHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(guard.0, &mut information) };
    if read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        || information.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(guard)
}

fn read_handle_dacl_sddl(handle: HANDLE) -> Result<String> {
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    let result = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 {
        return Err(std::io::Error::from_raw_os_error(result as i32).into());
    }
    if descriptor.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null version security descriptor",
        ));
    }
    let descriptor_guard = LocalAllocation(descriptor);
    let mut present = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut defaulted = 0;
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(descriptor_guard.0, &mut present, &mut dacl, &mut defaulted)
    };
    if got_dacl == 0 || present == 0 || dacl.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "version storage has no explicit DACL",
        ));
    }
    let mut pointer: *mut u16 = null_mut();
    let mut length = 0_u32;
    let converted = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor_guard.0,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut pointer,
            &mut length,
        )
    };
    if converted == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if pointer.is_null() || length == 0 || length > 4_096 {
        if !pointer.is_null() {
            unsafe { LocalFree(pointer as _) };
        }
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned an invalid version DACL representation",
        ));
    }
    let pointer_guard = LocalAllocation(pointer as PSECURITY_DESCRIPTOR);
    let units = unsafe { std::slice::from_raw_parts(pointer, length as usize) };
    let actual_length = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
    let result = String::from_utf16(&units[..actual_length])
        .map_err(|_| SupervisorError::IntegrityFailure("version DACL is not valid UTF-16"))?;
    drop(pointer_guard);
    Ok(result)
}

fn state_root_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x{PARENT_SERVICE_ACCESS:08X};;;{service_sid})(A;;0x{PARENT_TRAVERSE_ACCESS:08X};;;{ALL_APPLICATION_PACKAGES_SID})(A;;0x{PARENT_TRAVERSE_ACCESS:08X};;;{client_sid})"
    )
}

fn versions_root_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x{VERSIONS_ROOT_SERVICE_ACCESS:08X};;;{service_sid})(A;;0x{VERSIONS_ROOT_CLIENT_ACCESS:08X};;;{client_sid})(A;;0x{PARENT_TRAVERSE_ACCESS:08X};;;{ALL_APPLICATION_PACKAGES_SID})"
    )
}

fn temporary_version_directory_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{service_sid})(A;OICI;0x{VERSION_READ_EXECUTE_ACCESS:08X};;;{client_sid})(A;;RC;;;OW)"
    )
}

fn immutable_version_directory_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x{VERSION_READ_EXECUTE_ACCESS:08X};;;{service_sid})(A;OICI;0x{VERSION_READ_EXECUTE_ACCESS:08X};;;{client_sid})(A;;RC;;;OW)"
    )
}

fn staging_root_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x{STAGING_ROOT_SERVICE_ACCESS:08X};;;{service_sid})(A;OICI;0x{STAGING_ROOT_CLIENT_ACCESS:08X};;;{client_sid})(A;;0x{PARENT_TRAVERSE_ACCESS:08X};;;{ALL_APPLICATION_PACKAGES_SID})"
    )
}

fn immutable_version_file_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x{VERSION_READ_EXECUTE_ACCESS:08X};;;{service_sid})(A;;0x{VERSION_READ_EXECUTE_ACCESS:08X};;;{client_sid})(A;;RC;;;OW)"
    )
}

fn validate_bundle_id(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 128
        || !value.as_bytes()[0].is_ascii_alphanumeric()
        || !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err(SupervisorError::InvalidInput("recovery bundle ID is invalid"));
    }
    Ok(())
}

pub(crate) fn validate_interactive_sid(value: &str) -> Result<()> {
    let parts: Vec<&str> = value.split('-').collect();
    if !(parts.len() == 7 || parts.len() == 8)
        || parts[0] != "S"
        || parts[1] != "1"
        || parts[2] != "5"
        || parts[3] != "21"
        || parts[4..].iter().any(|part| {
            part.is_empty() || part.len() > 10 || part.parse::<u32>().is_err()
        })
    {
        return Err(SupervisorError::InvalidInput("interactive user SID is invalid"));
    }
    Ok(())
}

fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (a, b) in left.bytes().zip(right.bytes()) {
        difference |= a.to_ascii_lowercase() ^ b.to_ascii_lowercase();
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_validation_report(commit: &str) -> serde_json::Value {
        let checks = REQUIRED_VALIDATION_CHECKS
            .iter()
            .map(|check_id| {
                serde_json::json!({
                    "check_id": check_id,
                    "status": "PASS",
                    "tier": if *check_id == "windows.owner_smoke" {
                        "OWNER_HARDWARE"
                    } else if *check_id == "static.diff_check" {
                        "STATIC"
                    } else if *check_id == "python.compileall" {
                        "IMPORT_SYNTAX"
                    } else if *check_id == "kse.focused_tests" {
                        "FOCUSED_TESTS"
                    } else if *check_id == "python.full_tests" {
                        "REGRESSION_TESTS"
                    } else {
                        "PACKAGE_BUILD"
                    },
                    "mandatory": true,
                    "owner_only": *check_id == "windows.owner_smoke",
                    "evidence_refs": [{
                        "ref_id": format!("evidence.{}", check_id),
                        "kind": "validation",
                        "revision": commit,
                        "sha256": "a".repeat(64)
                    }]
                })
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "schema_version": "1.0",
            "report_id": "validation:release-1",
            "patch_sha256": "b".repeat(64),
            "source_revision": commit,
            "mode": "OWNER_LOCAL",
            "status": "PASS",
            "checks": checks,
            "started_at": "2026-12-04T00:00:00Z",
            "completed_at": "2026-12-04T00:01:00Z",
            "correlation_id": "validation:release-1"
        })
    }

    #[test]
    fn deployment_validation_requires_all_owner_local_baseline_checks() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let report = sample_validation_report(commit);
        let encoded = serde_json::to_vec(&report).unwrap();
        assert!(validate_deployment_validation_report(&encoded, commit).is_ok());
    }

    #[test]
    fn deployment_validation_rejects_non_pass_and_not_run_mandatory_checks() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let mut report = sample_validation_report(commit);
        report["checks"][2]["status"] = serde_json::json!("NOT_RUN");
        report["status"] = serde_json::json!("NOT_RUN");
        let encoded = serde_json::to_vec(&report).unwrap();
        assert!(validate_deployment_validation_report(&encoded, commit).is_err());
    }

    #[test]
    fn deployment_validation_rejects_wrong_revision_and_missing_baseline_check() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let mut wrong_revision = sample_validation_report(commit);
        wrong_revision["source_revision"] =
            serde_json::json!("1123456789abcdef0123456789abcdef01234567");
        let encoded = serde_json::to_vec(&wrong_revision).unwrap();
        assert!(validate_deployment_validation_report(&encoded, commit).is_err());

        let mut missing_check = sample_validation_report(commit);
        missing_check["checks"].as_array_mut().unwrap().pop();
        let encoded = serde_json::to_vec(&missing_check).unwrap();
        assert!(validate_deployment_validation_report(&encoded, commit).is_err());
    }

    #[test]
    fn deployment_validation_requires_owner_local_mode_and_evidence() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let mut wrong_mode = sample_validation_report(commit);
        wrong_mode["mode"] = serde_json::json!("ISOLATED");
        let encoded = serde_json::to_vec(&wrong_mode).unwrap();
        assert!(validate_deployment_validation_report(&encoded, commit).is_err());

        let mut missing_evidence = sample_validation_report(commit);
        missing_evidence["checks"][0]["evidence_refs"] = serde_json::json!([]);
        let encoded = serde_json::to_vec(&missing_evidence).unwrap();
        assert!(validate_deployment_validation_report(&encoded, commit).is_err());
    }

    #[test]
    fn deployment_free_space_budget_includes_metadata_and_reserve() {
        let expected = 100
            + 50
            + 100
            + 64
            + (6 * DEPLOYMENT_PER_FILE_OVERHEAD_BYTES)
            + DEPLOYMENT_MIN_FREE_SPACE_BYTES;
        assert_eq!(required_deployment_free_space(100, 50, 100, 2).ok(), Some(expected));
    }

    #[test]
    fn deployment_free_space_budget_rejects_overflow_and_empty_payloads() {
        assert!(required_deployment_free_space(u64::MAX, 64, 64, 1).is_err());
        assert!(required_deployment_free_space(0, 64, 64, 1).is_err());
        assert!(required_deployment_free_space(64, 64, 0, 1).is_err());
        assert!(required_deployment_free_space(64, 64, 1, 0).is_err());
    }

    #[test]
    fn version_directory_names_are_non_path_bundle_labels() {
        let root = PathBuf::from(r"C:\ProgramData\KiraKSE\Versions");
        let store = WindowsDeploymentStore {
            versions_root: root.clone(),
            protected_audit_root: root.clone(),
            staging_root: root.clone(),
            service_sid: "S-1-5-80-123456789-123456789-123456789-123456789-123456789".to_owned(),
            client_sid: "S-1-5-21-111-222-333".to_owned(),
            _audit_root_handle: None,
            _state_root_handle: OwnedHandle(null_mut()),
            _recovery_root_handle: OwnedHandle(null_mut()),
            _versions_root_handle: OwnedHandle(null_mut()),
            _staging_root_handle: OwnedHandle(null_mut()),
        };
        let path = store.version_path("candidate:2026/12") ;
        assert!(path.is_err());
        let safe = store.version_path("candidate-2026.12");
        assert!(safe.is_ok());
        assert!(safe.is_ok_and(|value| value.file_name().is_some_and(|name| {
            name.to_string_lossy().starts_with("bundle-")
        })));
    }

    #[test]
    fn per_version_manifest_digest_is_fixed_and_read_only() {
        assert_eq!(IMMUTABLE_MANIFEST_DIGEST_FILENAME, "manifest.sha256");
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0000_0002, 0); // no FILE_WRITE_DATA
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0000_0004, 0); // no FILE_APPEND_DATA
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0000_0010, 0); // no FILE_WRITE_EA
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0000_0040, 0); // no FILE_DELETE_CHILD
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0000_0100, 0); // no FILE_WRITE_ATTRIBUTES
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0004_0000, 0); // no WRITE_DAC
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0008_0000, 0); // no WRITE_OWNER
    }

    #[test]
    fn immutable_acl_never_grants_write_dac_or_write_owner() {
        let service = "S-1-5-80-123456789-123456789-123456789-123456789-123456789";
        let client = "S-1-5-21-111-222-333";
        let sddl = immutable_version_directory_sddl(service, client);
        assert!(sddl.starts_with("D:P"));
        assert!(!sddl.contains("0x00040000"));
        assert!(!sddl.contains("0x00080000"));
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0004_0000, 0);
        assert_eq!(VERSION_READ_EXECUTE_ACCESS & 0x0008_0000, 0);
    }
}
