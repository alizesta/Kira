"""Fail-closed staged update delivery through the KSE recovery supervisor.

This module deliberately has no downloader, package manager, installer, or
filesystem activation implementation. The injected Windows supervisor adapter
must route activation to WindowsDeploymentStore.activate_staged_candidate,
which re-verifies the bundle using the protected owner trust anchor and performs
KSE-06 preflight, immutable materialization, journaling, and pointer activation.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from datetime import datetime, timezone
from enum import Enum
from pathlib import Path
from typing import Mapping, Protocol

from .update_planner import UpdateClass, UpdateDisposition, UpdatePlan


_SHA256_RE = re.compile(r"^[a-f0-9]{64}$")
_BUNDLE_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
_COMMIT_RE = re.compile(r"^[a-f0-9]{40,64}$")


class UpdateDeliveryError(RuntimeError):
    """An update delivery request failed a trust, approval, or deployment gate."""


class NetworkState(str, Enum):
    ONLINE = "ONLINE"
    OFFLINE = "OFFLINE"
    UNKNOWN = "UNKNOWN"


class DeliveryStatus(str, Enum):
    BLOCKED = "BLOCKED"
    WAITING_APPROVAL = "WAITING_APPROVAL"
    ACTIVATION_REQUESTED = "ACTIVATION_REQUESTED"
    ACTIVATED_PENDING_HEALTH = "ACTIVATED_PENDING_HEALTH"
    FAILED = "FAILED"


@dataclass(frozen=True)
class VerifiedUpdateBundle:
    bundle_id: str
    source_commit: str
    manifest_sha256: str
    signature_sha256: str
    trust_policy_sha256: str
    channel: str
    release_version: str
    sequence: int

    def __post_init__(self) -> None:
        if not isinstance(self.bundle_id, str) or not _BUNDLE_ID_RE.fullmatch(self.bundle_id):
            raise ValueError("Verified bundle ID is invalid.")
        if not isinstance(self.source_commit, str) or not _COMMIT_RE.fullmatch(self.source_commit):
            raise ValueError("Verified source commit is invalid.")
        for value in (self.manifest_sha256, self.signature_sha256, self.trust_policy_sha256):
            if not isinstance(value, str) or not _SHA256_RE.fullmatch(value):
                raise ValueError("Verified bundle digest is invalid.")
        if self.channel not in {"stable", "preview", "recovery"}:
            raise ValueError("Verified release channel is invalid.")
        if not isinstance(self.release_version, str) or not self.release_version:
            raise ValueError("Verified release version is missing.")
        if isinstance(self.sequence, bool) or not isinstance(self.sequence, int) or self.sequence < 1:
            raise ValueError("Verified release sequence is invalid.")


@dataclass(frozen=True)
class UpdateActivationApproval:
    schema_version: str
    approval_id: str
    purpose: str
    plan_id: str
    plan_sha256: str
    source_revision: str
    target_revision: str
    bundle_id: str
    correlation_id: str
    expires_at: str


@dataclass(frozen=True)
class ActiveUpdate:
    bundle_id: str
    source_commit: str
    active_path: str


@dataclass(frozen=True)
class UpdateDeliveryResult:
    status: DeliveryStatus
    plan_id: str
    correlation_id: str
    network_state: NetworkState
    bundle: VerifiedUpdateBundle | None
    active_update: ActiveUpdate | None
    reason_codes: tuple[str, ...]
    audit_recorded: bool


class UpdateBundleVerifier(Protocol):
    def verify_staged_bundle(self, bundle_path: Path) -> VerifiedUpdateBundle:
        """Verify the exact local bundle against the current protected trust anchor."""


class UpdateActivationApprovalVerifier(Protocol):
    def verify_and_consume(
        self, approval: UpdateActivationApproval, plan: UpdatePlan,
        bundle: VerifiedUpdateBundle,
    ) -> bool:
        """Authenticate the owner and atomically consume this exact approval once."""


class KSE06DeploymentAdapter(Protocol):
    def activate_staged_candidate(self, bundle_id: str) -> ActiveUpdate:
        """Call the elevated supervisor IPC operation; never activate in Python."""


class UpdateAuditJournal(Protocol):
    def append(
        self, *, event_type: str, correlation_id: str, source_revision: str,
        patch_sha256s: tuple[str, ...] = (), details: Mapping[str, object],
    ) -> object:
        """Append and durably sync a KSE-05.3 audit event."""


def _approval_payload(approval: UpdateActivationApproval) -> dict[str, object]:
    return {
        "schema_version": approval.schema_version,
        "approval_id": approval.approval_id,
        "purpose": approval.purpose,
        "plan_id": approval.plan_id,
        "plan_sha256": approval.plan_sha256,
        "source_revision": approval.source_revision,
        "target_revision": approval.target_revision,
        "bundle_id": approval.bundle_id,
        "correlation_id": approval.correlation_id,
        "expires_at": approval.expires_at,
    }


def _valid_timestamp(value: str) -> datetime:
    if not isinstance(value, str) or len(value) > 64:
        raise UpdateDeliveryError("Approval expiry timestamp is invalid.")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise UpdateDeliveryError("Approval expiry timestamp is invalid.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise UpdateDeliveryError("Approval expiry must include a timezone.")
    return parsed.astimezone(timezone.utc)



@dataclass(frozen=True)
class UpdateDownloadPolicy:
    allowed_hosts: tuple[str, ...]
    max_manifest_bytes: int = 1_048_576
    max_signature_bytes: int = 65_536
    max_validation_report_bytes: int = 1_048_576
    max_file_bytes: int = 2 * 1024 * 1024 * 1024
    max_total_bytes: int = 8 * 1024 * 1024 * 1024
    max_files: int = 10_000
    timeout_seconds: float = 20.0
    retries: int = 2
    retry_backoff_seconds: float = 0.5

    def __post_init__(self) -> None:
        if not self.allowed_hosts or any(
            not isinstance(host, str) or not host or host != host.lower()
            or "/" in host or ":" in host or "*" in host
            for host in self.allowed_hosts
        ):
            raise ValueError("An explicit lowercase HTTPS hostname allowlist is required.")
        for name in (
            "max_manifest_bytes", "max_signature_bytes", "max_validation_report_bytes",
            "max_file_bytes", "max_total_bytes", "max_files", "retries",
        ):
            value = getattr(self, name)
            if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                raise ValueError(f"{name} must be a non-negative integer.")
        if min(self.max_manifest_bytes, self.max_signature_bytes, self.max_file_bytes,
               self.max_total_bytes, self.max_files) < 1:
            raise ValueError("Download byte and file ceilings must be positive.")
        if self.retries > 5:
            raise ValueError("Download retry count exceeds the hard ceiling of five.")
        if (
            not isinstance(self.timeout_seconds, (int, float))
            or isinstance(self.timeout_seconds, bool)
            or not 0 < self.timeout_seconds <= 120
            or not isinstance(self.retry_backoff_seconds, (int, float))
            or isinstance(self.retry_backoff_seconds, bool)
            or not 0 <= self.retry_backoff_seconds <= 30
        ):
            raise ValueError("Download timeout/backoff is outside the supported bounds.")


@dataclass(frozen=True)
class UpdateDownloadResult:
    bundle_id: str
    source_commit: str
    staging_path: Path
    file_count: int
    total_bytes: int
    manifest_sha256: str
    network_state: NetworkState


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise UpdateDeliveryError("Update source redirects are not permitted.")


def _reject_duplicate_json_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise UpdateDeliveryError("Downloaded JSON contains duplicate object keys.")
        result[key] = value
    return result


class BoundedHttpsUpdateDownloader:
    """Download untrusted files to KSE staging; never authenticate publisher identity."""

    def __init__(self, staging_root: Path, *, policy: UpdateDownloadPolicy) -> None:
        self.staging_root = Path(staging_root)
        self.policy = policy
        self._opener = urllib.request.build_opener(_NoRedirect())

    def _fetch(self, url: str, limit: int) -> bytes:
        last_error: Exception | None = None
        for attempt in range(self.policy.retries + 1):
            try:
                request = urllib.request.Request(url, headers={"User-Agent": "Kira-KSE-Updater/1"})
                with self._opener.open(request, timeout=self.policy.timeout_seconds) as response:
                    if response.status != 200:
                        raise UpdateDeliveryError(f"Update source returned HTTP {response.status}.")
                    length = response.headers.get("Content-Length")
                    if length is not None:
                        try:
                            if int(length) > limit:
                                raise UpdateDeliveryError("Remote object exceeds its declared size ceiling.")
                        except ValueError as exc:
                            raise UpdateDeliveryError("Remote Content-Length is malformed.") from exc
                    payload = response.read(limit + 1)
                    if len(payload) > limit:
                        raise UpdateDeliveryError("Remote object exceeds its size ceiling.")
                    return payload
            except (TimeoutError, OSError, urllib.error.URLError) as exc:
                last_error = exc
                if attempt < self.policy.retries:
                    time.sleep(self.policy.retry_backoff_seconds * (2 ** attempt))
        raise UpdateDeliveryError(
            f"Update source is OFFLINE or unreachable after bounded retries: {last_error}"
        )

    @staticmethod
    def _safe_path(value: object) -> str:
        if not isinstance(value, str) or not value or "\\" in value or value.startswith("/"):
            raise UpdateDeliveryError("Recovery manifest contains an unsafe relative path.")
        parts = value.split("/")
        if any(part in {"", ".", ".."} for part in parts) or ":" in parts[0]:
            raise UpdateDeliveryError("Recovery manifest contains an unsafe relative path.")
        if value.casefold() in {
            "manifest.json", "manifest.signature.json", "manifest.sha256",
            "recovery-trust-policy.json", "validation-report.json",
        }:
            raise UpdateDeliveryError("Recovery manifest attempts to replace supervisor metadata.")
        return value

    def download(self, *, base_url: str, validation_report: bytes) -> UpdateDownloadResult:
        parsed = urllib.parse.urlsplit(base_url)
        host = (parsed.hostname or "").lower()
        if (
            parsed.scheme != "https" or not host or host not in self.policy.allowed_hosts
            or parsed.username or parsed.password or parsed.port not in (None, 443)
            or parsed.query or parsed.fragment
        ):
            raise UpdateDeliveryError("Update URL must use HTTPS and an explicitly allowlisted host.")
        if not isinstance(validation_report, bytes) or not validation_report:
            raise UpdateDeliveryError("Owner-local KSE-06 validation report is required.")
        if len(validation_report) > self.policy.max_validation_report_bytes:
            raise UpdateDeliveryError("Owner-local KSE-06 validation report exceeds its size ceiling.")

        base = base_url.rstrip("/") + "/"
        manifest_bytes = self._fetch(
            urllib.parse.urljoin(base, "manifest.json"), self.policy.max_manifest_bytes
        )
        try:
            manifest = json.loads(
                manifest_bytes.decode("utf-8", errors="strict"),
                object_pairs_hook=_reject_duplicate_json_keys,
            )
        except (UnicodeError, json.JSONDecodeError) as exc:
            raise UpdateDeliveryError("Recovery manifest is not strict UTF-8 JSON.") from exc
        if not isinstance(manifest, dict) or set(manifest) != {
            "schema_version", "bundle_id", "source_commit", "created_at", "files"
        }:
            raise UpdateDeliveryError("Recovery manifest has missing or unknown fields.")
        bundle_id = manifest.get("bundle_id")
        source_commit = manifest.get("source_commit")
        if (
            manifest.get("schema_version") != "1.0"
            or not isinstance(bundle_id, str) or not _BUNDLE_ID_RE.fullmatch(bundle_id)
            or not isinstance(source_commit, str) or not _COMMIT_RE.fullmatch(source_commit)
            or not isinstance(manifest.get("created_at"), str)
        ):
            raise UpdateDeliveryError("Recovery manifest identity or schema is invalid.")
        entries = manifest.get("files")
        if not isinstance(entries, list) or not entries or len(entries) > self.policy.max_files:
            raise UpdateDeliveryError("Recovery manifest file count is outside policy.")
        signature = self._fetch(
            urllib.parse.urljoin(base, "manifest.signature.json"), self.policy.max_signature_bytes
        )
        if not signature:
            raise UpdateDeliveryError("Detached release signature is missing.")

        validated, seen, total = [], set(), 0
        for entry in entries:
            if not isinstance(entry, dict) or set(entry) != {"path", "length", "sha256"}:
                raise UpdateDeliveryError("Recovery manifest contains an invalid file record.")
            relative = self._safe_path(entry["path"])
            if relative.casefold() in seen:
                raise UpdateDeliveryError("Recovery manifest contains duplicate paths.")
            seen.add(relative.casefold())
            length, digest = entry["length"], entry["sha256"]
            if (
                isinstance(length, bool) or not isinstance(length, int)
                or length < 0 or length > self.policy.max_file_bytes
                or not isinstance(digest, str) or not _SHA256_RE.fullmatch(digest)
            ):
                raise UpdateDeliveryError("Recovery file length or SHA-256 is invalid.")
            total += length
            if total > self.policy.max_total_bytes:
                raise UpdateDeliveryError("Recovery bundle exceeds the total download ceiling.")
            validated.append((relative, length, digest))

        staging_name = "bundle-" + hashlib.sha256(bundle_id.encode("utf-8")).hexdigest()
        target = self.staging_root / staging_name
        if target.exists() or target.is_symlink():
            raise UpdateDeliveryError("A staging directory for this bundle already exists; refusing overwrite.")
        self.staging_root.mkdir(parents=True, exist_ok=True)
        if self.staging_root.is_symlink() or not self.staging_root.is_dir():
            raise UpdateDeliveryError("KSE staging root must be a real directory, not a reparse/symlink path.")
        temporary = Path(tempfile.mkdtemp(prefix=".kse-download-", dir=self.staging_root))
        try:
            for relative, expected_length, expected_digest in validated:
                url = urllib.parse.urljoin(base, urllib.parse.quote(relative, safe="/"))
                payload = self._fetch(url, min(expected_length, self.policy.max_file_bytes))
                if len(payload) != expected_length or hashlib.sha256(payload).hexdigest() != expected_digest:
                    raise UpdateDeliveryError(
                        f"Downloaded recovery file failed length/SHA-256 verification: {relative}"
                    )
                destination = temporary.joinpath(*relative.split("/"))
                destination.parent.mkdir(parents=True, exist_ok=True)
                with destination.open("xb") as stream:
                    stream.write(payload)
                    stream.flush()
                    os.fsync(stream.fileno())
            for name, payload in (
                ("manifest.json", manifest_bytes),
                ("manifest.signature.json", signature),
                ("validation-report.json", validation_report),
            ):
                with (temporary / name).open("xb") as stream:
                    stream.write(payload)
                    stream.flush()
                    os.fsync(stream.fileno())
            os.rename(temporary, target)
        except Exception:
            shutil.rmtree(temporary, ignore_errors=True)
            raise
        return UpdateDownloadResult(
            bundle_id=bundle_id, source_commit=source_commit, staging_path=target,
            file_count=len(validated), total_bytes=total,
            manifest_sha256=hashlib.sha256(manifest_bytes).hexdigest(),
            network_state=NetworkState.ONLINE,
        )


class SupervisorProcessDeploymentAdapter:
    """Invoke KSE-06 through the installed Rust supervisor; no Python activation."""

    def __init__(self, supervisor_executable: Path, *, timeout_seconds: float = 60.0) -> None:
        self.supervisor_executable = Path(supervisor_executable)
        self.timeout_seconds = timeout_seconds

    def activate_staged_candidate(self, bundle_id: str) -> ActiveUpdate:
        if not isinstance(bundle_id, str) or not _BUNDLE_ID_RE.fullmatch(bundle_id):
            raise UpdateDeliveryError("Supervisor activation bundle ID is invalid.")
        result = self._invoke("client-activate", bundle_id)
        active = result.get("active_version")
        if not isinstance(active, dict):
            raise UpdateDeliveryError("Supervisor activation response lacks active-version metadata.")
        try:
            return ActiveUpdate(active["bundle_id"], active["source_commit"], active["path"])
        except (KeyError, TypeError) as exc:
            raise UpdateDeliveryError("Supervisor active-version metadata is malformed.") from exc

    def rollback(self) -> Mapping[str, object]:
        return self._invoke("client-rollback")

    def _invoke(self, *arguments: str) -> dict[str, object]:
        if not self.supervisor_executable.is_file():
            raise UpdateDeliveryError("KSE Supervisor executable is unavailable.")
        try:
            completed = subprocess.run(
                [str(self.supervisor_executable), *arguments], check=False,
                capture_output=True, text=True, timeout=self.timeout_seconds, shell=False,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            raise UpdateDeliveryError("KSE Supervisor IPC request failed safely.") from exc
        if completed.returncode != 0:
            raise UpdateDeliveryError(
                f"KSE Supervisor rejected the deployment request (exit {completed.returncode})."
            )
        try:
            response = json.loads(completed.stdout)
        except json.JSONDecodeError as exc:
            raise UpdateDeliveryError("KSE Supervisor returned malformed JSON.") from exc
        if not isinstance(response, dict) or not isinstance(response.get("result"), dict):
            raise UpdateDeliveryError("KSE Supervisor response lacks a result object.")
        return response["result"]


class StagedUpdateDeliveryService:
    """Approval-gated application delivery through the existing KSE supervisor."""

    def __init__(
        self,
        *,
        bundle_verifier: UpdateBundleVerifier | None = None,
        approval_verifier: UpdateActivationApprovalVerifier | None = None,
        deployment: KSE06DeploymentAdapter | None = None,
        audit_journal: UpdateAuditJournal | None = None,
    ) -> None:
        self.bundle_verifier = bundle_verifier
        self.approval_verifier = approval_verifier
        self.deployment = deployment
        self.audit_journal = audit_journal

    def _audit(
        self, event_type: str, *, plan: UpdatePlan, correlation_id: str,
        details: Mapping[str, object], patch_sha256s: tuple[str, ...] = (),
    ) -> None:
        if self.audit_journal is None:
            raise UpdateDeliveryError("Durable KSE audit journal is unavailable.")
        self.audit_journal.append(
            event_type=event_type,
            correlation_id=correlation_id,
            source_revision=plan.current_revision,
            patch_sha256s=patch_sha256s,
            details=dict(details),
        )

    def deliver(
        self,
        *,
        plan: UpdatePlan,
        bundle_path: Path,
        approval: UpdateActivationApproval,
        network_state: NetworkState,
        current_revision: str,
        correlation_id: str,
    ) -> UpdateDeliveryResult:
        """Verify and activate one local application bundle; never fetch from network."""
        reasons: list[str] = []
        bundle: VerifiedUpdateBundle | None = None
        if not isinstance(plan, UpdatePlan):
            raise UpdateDeliveryError("A typed update plan is required.")
        if not isinstance(network_state, NetworkState):
            raise UpdateDeliveryError("Network state must be explicit.")
        if not isinstance(correlation_id, str) or not re.fullmatch(
            r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", correlation_id
        ):
            raise UpdateDeliveryError("Workflow correlation ID is invalid.")
        if plan.plan_sha256 != plan.digest_payload():
            reasons.append("UPDATE_PLAN_DIGEST_MISMATCH")
        if plan.disposition is UpdateDisposition.BLOCKED:
            return UpdateDeliveryResult(
                DeliveryStatus.BLOCKED, plan.plan_id, correlation_id,
                network_state, None, None, ("UPDATE_PLAN_BLOCKED",), False,
            )
        if plan.disposition is not UpdateDisposition.OWNER_APPROVAL_REQUIRED:
            reasons.append("UPDATE_PLAN_NOT_APPROVAL_GATED")
        if "APPLICATION_RELEASE" not in plan.required_approvals:
            reasons.append("APPLICATION_RELEASE_APPROVAL_NOT_REQUIRED_BY_PLAN")
        if plan.current_revision != current_revision:
            reasons.append("STALE_SOURCE_REVISION")
        if len(plan.artifacts) != 1 or plan.artifacts[0].update_class is not UpdateClass.APPLICATION:
            reasons.append("ONLY_SINGLE_APPLICATION_BUNDLE_SUPPORTED")
        if not plan.target_revision or not _COMMIT_RE.fullmatch(plan.target_revision):
            reasons.append("TARGET_REVISION_INVALID")
        if self.bundle_verifier is None:
            reasons.append("PROTECTED_BUNDLE_VERIFIER_UNAVAILABLE")
        if self.approval_verifier is None:
            reasons.append("TRUSTED_OWNER_APPROVAL_VERIFIER_UNAVAILABLE")
        if self.deployment is None:
            reasons.append("KSE06_SUPERVISOR_ADAPTER_UNAVAILABLE")
        if self.audit_journal is None:
            reasons.append("DURABLE_AUDIT_UNAVAILABLE")
        if reasons:
            return UpdateDeliveryResult(
                DeliveryStatus.BLOCKED, plan.plan_id, correlation_id,
                network_state, None, None, tuple(reasons), False,
            )

        path = Path(bundle_path)
        activation_started = False
        approval_rejected = False
        try:
            if not path.is_dir() or path.is_symlink():
                raise UpdateDeliveryError("Staged update bundle must be an existing non-symlink directory.")
            bundle = self.bundle_verifier.verify_staged_bundle(path)
            if bundle.source_commit != plan.target_revision:
                raise UpdateDeliveryError("Signed bundle source commit does not match the update plan.")
            artifact = plan.artifacts[0]
            if artifact.target_sha256 != bundle.manifest_sha256:
                raise UpdateDeliveryError("Signed bundle manifest digest does not match the planned artifact.")
            if artifact.target_version != bundle.release_version:
                raise UpdateDeliveryError("Verified release version does not match the planned target version.")
            if artifact.allowlisted is not True:
                raise UpdateDeliveryError("Application release is not present in the owner-controlled allowlist.")
            current_version = tuple(int(part) for part in artifact.current_version.split(".")) if re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", artifact.current_version) else None
            target_version = tuple(int(part) for part in bundle.release_version.split(".")) if re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", bundle.release_version) else None
            if current_version is None or target_version is None:
                raise UpdateDeliveryError("Application version comparison requires canonical MAJOR.MINOR.PATCH values.")
            is_downgrade = target_version < current_version
            # Caller-provided provenance flags are not an authority. The injected
            # verifier above must authenticate the KSE-08.1 signature, protected
            # trust anchor, channel authorization, revocation and downgrade floors.
            if not artifact.changelog.strip():
                raise UpdateDeliveryError("Application update changelog is missing.")
            if not isinstance(approval, UpdateActivationApproval):
                raise UpdateDeliveryError("Typed owner activation approval is required.")
            if set(_approval_payload(approval)) != {
                "schema_version", "approval_id", "purpose", "plan_id", "plan_sha256",
                "source_revision", "target_revision", "bundle_id", "correlation_id", "expires_at",
            }:
                raise UpdateDeliveryError("Owner approval does not match the strict v1 contract.")
            if (
                not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", approval.approval_id)
                or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", approval.plan_id)
                or not _SHA256_RE.fullmatch(approval.plan_sha256)
                or approval.schema_version != "1.0"
                or approval.purpose not in {"APPLICATION_UPDATE_ACTIVATION", "RECOVERY_DOWNGRADE"}
                or approval.plan_id != plan.plan_id
                or approval.plan_sha256 != plan.plan_sha256
                or approval.source_revision != plan.current_revision
                or approval.target_revision != plan.target_revision
                or approval.bundle_id != bundle.bundle_id
                or approval.correlation_id != correlation_id
            ):
                raise UpdateDeliveryError("Owner approval is not bound to this exact update plan and bundle.")
            if is_downgrade and (
                bundle.channel != "recovery" or approval.purpose != "RECOVERY_DOWNGRADE"
            ):
                raise UpdateDeliveryError("Recovery-channel owner approval is required for a downgrade.")
            if not is_downgrade and approval.purpose != "APPLICATION_UPDATE_ACTIVATION":
                raise UpdateDeliveryError("Recovery downgrade approval cannot authorize a normal update.")
            if _valid_timestamp(approval.expires_at) <= datetime.now(timezone.utc):
                raise UpdateDeliveryError("Owner activation approval has expired.")
            self._audit(
                "UPDATE_ACTIVATION_APPROVAL_PRESENTED",
                plan=plan,
                correlation_id=correlation_id,
                details={
                    "plan_id": plan.plan_id,
                    "plan_sha256": plan.plan_sha256,
                    "bundle_id": bundle.bundle_id,
                    "manifest_sha256": bundle.manifest_sha256,
                    "network_state": network_state.value,
                },
            )
            if not self.approval_verifier.verify_and_consume(approval, plan, bundle):
                self._audit(
                    "UPDATE_ACTIVATION_APPROVAL_REJECTED",
                    plan=plan,
                    correlation_id=correlation_id,
                    details={"plan_id": plan.plan_id, "bundle_id": bundle.bundle_id},
                )
                approval_rejected = True
                raise UpdateDeliveryError("Trusted owner activation approval was rejected.")
            self._audit(
                "UPDATE_ACTIVATION_INTENT",
                plan=plan,
                correlation_id=correlation_id,
                details={
                    "plan_id": plan.plan_id,
                    "plan_sha256": plan.plan_sha256,
                    "bundle_id": bundle.bundle_id,
                    "source_commit": bundle.source_commit,
                    "manifest_sha256": bundle.manifest_sha256,
                    "signature_sha256": bundle.signature_sha256,
                    "trust_policy_sha256": bundle.trust_policy_sha256,
                    "channel": bundle.channel,
                    "release_version": bundle.release_version,
                    "sequence": bundle.sequence,
                    "network_state": network_state.value,
                },
            )
            activation_started = True
            active = self.deployment.activate_staged_candidate(bundle.bundle_id)
            if active.bundle_id != bundle.bundle_id or active.source_commit != plan.target_revision:
                raise UpdateDeliveryError("Supervisor active-version result does not match the approved candidate.")
            self._audit(
                "UPDATE_ACTIVATION_SUCCEEDED",
                plan=plan,
                correlation_id=correlation_id,
                details={
                    "plan_id": plan.plan_id,
                    "bundle_id": active.bundle_id,
                    "source_commit": active.source_commit,
                    "active_path": active.active_path,
                    "manifest_sha256": bundle.manifest_sha256,
                },
            )
            return UpdateDeliveryResult(
                DeliveryStatus.ACTIVATED_PENDING_HEALTH, plan.plan_id, correlation_id,
                network_state, bundle, active, (), True,
            )
        except Exception as exc:
            if bundle is not None and not approval_rejected:
                try:
                    self._audit(
                        "UPDATE_ACTIVATION_FAILED",
                        plan=plan,
                        correlation_id=correlation_id,
                        details={
                            "plan_id": plan.plan_id,
                            "bundle_id": bundle.bundle_id,
                            "error_type": type(exc).__name__,
                            "network_state": network_state.value,
                            # Only an attempted activation can leave state to recover.
                            "recovery_required": activation_started,
                        },
                    )
                except Exception:
                    pass
            if isinstance(exc, UpdateDeliveryError):
                raise
            raise UpdateDeliveryError(
                "Update activation failed; supervisor reconciliation and owner inspection are required."
            ) from exc
