"""Static Python types for the KSE v1 wire contracts.

JSON Schema files remain the canonical runtime/wire contract. These TypedDicts
provide editor and type-checker support; they deliberately perform no runtime
authorization or validation.
"""
from __future__ import annotations

from typing import Any, Literal, NotRequired, TypedDict

SchemaVersion = Literal["1.0"]
Identifier = str
Sha256 = str
Timestamp = str

Capability = Literal[
    "repository.read", "repository.stage_write", "process.execute_bounded",
    "tests.invoke", "package.metadata.read", "update.download_approved",
    "deployment.activate", "recovery.execute", "network.egress", "secret.lease",
]
PolicyOutcome = Literal["DENY", "ALLOW", "REQUIRE_APPROVAL"]
LifecycleState = Literal[
    "OBSERVED", "DIAGNOSED", "PLANNED", "STAGED", "AWAITING_APPROVAL",
    "VALIDATING", "READY", "ACTIVATING", "HEALTHY", "ROLLED_BACK",
    "FAILED", "CANCELLED",
]
WorkflowLifecycleState = Literal[
    "CREATED", "RUNNING", "PAUSED", "CANCEL_REQUESTED",
    "CANCELLED", "COMPLETED", "FAILED",
]
ToolErrorCode = Literal[
    "INVALID_SCHEMA", "UNKNOWN_TOOL", "POLICY_DENIED", "APPROVAL_REQUIRED",
    "APPROVAL_STALE", "GRANT_EXPIRED", "RESOURCE_OUT_OF_SCOPE",
    "DEADLINE_EXCEEDED", "CANCELLED", "REVISION_CONFLICT",
    "AUDIT_UNAVAILABLE", "UNKNOWN_OUTCOME", "SANDBOX_UNAVAILABLE",
    "SECRET_LEASE_INVALID", "INTERNAL_FAILURE",
]


class EvidenceRef(TypedDict):
    ref_id: Identifier
    kind: Literal["log", "file", "commit", "tool_result", "validation", "event", "metric"]
    revision: NotRequired[str]
    sha256: NotRequired[Sha256]
    uri: NotRequired[str]


class ResourceScope(TypedDict):
    resource_type: Literal[
        "repository", "path", "process", "network_destination", "package",
        "deployment", "secret_reference", "character", "GENERATED_CACHE",
        "DERIVED_INDEX", "NONSECRET_CACHE_METADATA", "STATELESS_WORKER",
        "NONSECRET_APPLICATION_CONFIGURATION",
    ]
    resource_id: Identifier
    revision: NotRequired[str]
    path_prefixes: NotRequired[list[str]]
    destinations: NotRequired[list[str]]


class ResourceLimits(TypedDict, total=False):
    max_duration_ms: int
    max_output_bytes: int
    max_memory_bytes: int
    max_cpu_percent: int
    max_processes: int
    max_network_bytes: int
    max_file_changes: int


ReleaseChannel = Literal["stable", "preview", "recovery"]


class TrustedReleaseKey(TypedDict):
    key_id: Identifier
    public_key_hex: str
    channels: list[ReleaseChannel]


class RecoveryChannelFloor(TypedDict):
    channel: ReleaseChannel
    minimum_sequence: int
    minimum_release_version: str


class RecoveryTrustPolicy(TypedDict):
    schema_version: SchemaVersion
    policy_id: Identifier
    minimum_supervisor_version: str
    channel_floors: list[RecoveryChannelFloor]
    keys: list[TrustedReleaseKey]
    revoked_key_ids: list[Identifier]


class SignedRecoveryManifest(TypedDict):
    schema_version: SchemaVersion
    key_id: Identifier
    channel: ReleaseChannel
    release_version: str
    sequence: int
    bundle_id: Identifier
    source_commit: str
    manifest_sha256: Sha256
    trust_policy_sha256: Sha256
    platform: str
    architecture: str
    minimum_supervisor_version: str
    maximum_supervisor_version: str | None
    issued_at_unix: int
    expires_at_unix: int
    signature_hex: str


class ReleaseProvenance(TypedDict):
    channel: ReleaseChannel
    release_version: str
    sequence: int
    key_id: Identifier
    bundle_id: Identifier
    source_commit: str
    manifest_sha256: Sha256
    signature_sha256: Sha256
    trust_policy_sha256: Sha256
    issued_at_unix: int
    expires_at_unix: int


class HealthComponent(TypedDict):
    component_id: Identifier
    status: Literal["HEALTHY", "DEGRADED", "UNHEALTHY", "UNKNOWN"]
    reason_code: NotRequired[str]
    evidence_refs: NotRequired[list[EvidenceRef]]


class HealthSnapshot(TypedDict):
    schema_version: SchemaVersion
    snapshot_id: Identifier
    captured_at: Timestamp
    overall: Literal["HEALTHY", "DEGRADED", "UNHEALTHY", "UNKNOWN"]
    components: list[HealthComponent]
    correlation_id: Identifier
    source_revision: NotRequired[str]


class DiagnosticFinding(TypedDict):
    schema_version: SchemaVersion
    finding_id: Identifier
    severity: Literal["CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"]
    confidence: float
    status: Literal["CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"]
    summary: str
    source_revision: str
    evidence_refs: list[EvidenceRef]
    created_at: Timestamp
    correlation_id: Identifier
    failure_scenario: NotRequired[str]
    affected_components: NotRequired[list[Identifier]]
    affected_paths: NotRequired[list[str]]
    affected_symbols: NotRequired[list[str]]


class SelfReviewReport(TypedDict):
    schema_version: SchemaVersion
    review_id: Identifier
    source_revision: str
    index_snapshot_id: Sha256
    trigger: Literal["ON_REQUEST", "PROACTIVE_IDLE"]
    status: Literal["COMPLETE", "PARTIAL", "BLOCKED"]
    reviewed_paths: list[str]
    findings: list[DiagnosticFinding]
    coverage_complete: bool
    read_only: Literal[True]
    started_at: Timestamp
    completed_at: Timestamp
    correlation_id: Identifier


class FindingAssessment(TypedDict):
    fingerprint: Sha256
    finding_ids: list[Identifier]
    status: Literal["CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"]
    severity: Literal["CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"]
    confidence: float
    priority_score: float
    priority: Literal["P0", "P1", "P2", "P3"]
    evidence_refs: list[EvidenceRef]
    evidence_types: list[Literal["SOURCE", "INDEX_CONTEXT", "TEST_SOURCE", "TEST_RESULT", "CALL_SITE", "CONTRACT", "FAULT"]]
    affected_paths: list[str]
    affected_symbols: list[str]
    conflicting_evidence: bool
    rationale: list[str]


class ReviewValidationReport(TypedDict):
    schema_version: SchemaVersion
    report_id: Identifier
    source_revision: str
    source_review_id: Identifier
    status: Literal["COMPLETE", "PARTIAL"]
    assessments: list[FindingAssessment]
    input_finding_count: int
    deduplicated_finding_count: int
    ignored_evidence_count: int
    correlation_id: Identifier
    created_at: Timestamp


class CapabilitySpec(TypedDict):
    request_id: Identifier
    user_outcome: str
    trigger: str
    required_operations: list[str]
    inputs: list[str]
    outputs: list[str]
    permission_requirements: list[str]
    data_scope: list[str]
    external_services: list[str]
    dependencies: list[str]
    threat_considerations: list[str]
    acceptance_criteria: list[str]


class CapabilityMatch(TypedDict):
    tool_name: Identifier
    score: float
    matched_operations: list[str]
    unmatched_operations: list[str]
    matched_inputs: list[str]
    matched_outputs: list[str]
    tool_categories: list[str]
    parameter_names: list[str]
    access_level: int
    permission: int
    backend: str


class CapabilityGapReport(TypedDict):
    schema_version: SchemaVersion
    report_id: Identifier
    request_id: Identifier
    decision: Literal["REUSE_CANDIDATE", "PARTIAL_REUSE", "POTENTIAL_GAP", "NEEDS_CLARIFICATION"]
    availability_status: Literal["NOT_IMPLEMENTED"]
    inventory_scope: str
    inventory_count: int
    inventory_complete: bool
    matches: list[CapabilityMatch]
    unmatched_operations: list[str]
    approval_required: bool
    approval_items: list[str]
    reasons: list[str]
    created_at: Timestamp


class ChangeStep(TypedDict):
    step_id: Identifier
    description: str
    risk: Literal["LOW", "MEDIUM", "HIGH", "CRITICAL"]
    required_capabilities: list[str]


class ChangePlan(TypedDict):
    schema_version: SchemaVersion
    plan_id: Identifier
    base_revision: str
    goal: str
    steps: list[ChangeStep]
    affected_paths: list[str]
    required_approvals: list[str]
    plan_sha256: Sha256
    created_at: Timestamp
    correlation_id: Identifier
    index_snapshot_id: NotRequired[Sha256]
    expected_behavior: NotRequired[str]
    non_goals: NotRequired[list[str]]
    compatibility_risks: NotRequired[list[str]]
    acceptance_checks: NotRequired[list[str]]
    rollback_impact: NotRequired[str]
    dependencies: NotRequired[list[str]]
    path_operations: NotRequired[list[dict[str, str]]]
    evidence_refs: NotRequired[list[dict[str, str | int]]]


class PatchFile(TypedDict):
    path: str
    operation: Literal["ADD", "MODIFY", "DELETE", "RENAME"]
    base_blob_sha: NotRequired[str]
    new_blob_sha: NotRequired[str]
    diff_sha256: NotRequired[Sha256]


class PatchManifest(TypedDict):
    schema_version: SchemaVersion
    patch_id: Identifier
    base_revision: str
    head_revision: str
    files: list[PatchFile]
    patch_sha256: Sha256
    protected_paths_touched: list[str]
    created_at: Timestamp
    correlation_id: Identifier


class ValidationCheck(TypedDict):
    check_id: Identifier
    status: Literal["PASS", "FAIL", "BLOCKED", "NOT_RUN", "INCONCLUSIVE", "WAIVED"]
    detail: NotRequired[str]
    evidence_refs: NotRequired[list[EvidenceRef]]
    tier: NotRequired[Literal["STATIC", "IMPORT_SYNTAX", "FOCUSED_TESTS", "REGRESSION_TESTS", "PACKAGE_BUILD", "OWNER_HARDWARE"]]
    mandatory: NotRequired[bool]
    owner_only: NotRequired[bool]
    command: NotRequired[str]
    exit_code: NotRequired[int]
    duration_ms: NotRequired[int]
    started_at: NotRequired[Timestamp]
    completed_at: NotRequired[Timestamp]
    waiver_reason: NotRequired[str]


class ValidationReport(TypedDict):
    schema_version: SchemaVersion
    report_id: Identifier
    patch_sha256: Sha256
    mode: Literal["STATIC", "ISOLATED", "OWNER_LOCAL", "SHADOW_REPLAY"]
    status: Literal["PASS", "FAIL", "BLOCKED", "NOT_RUN", "INCONCLUSIVE"]
    checks: list[ValidationCheck]
    started_at: Timestamp
    completed_at: Timestamp
    correlation_id: Identifier
    source_revision: NotRequired[str]


class DeploymentRecord(TypedDict):
    schema_version: SchemaVersion
    deployment_id: Identifier
    candidate_revision: str
    manifest_sha256: Sha256
    phase: Literal[
        "PREPARED", "VERIFIED", "SNAPSHOTTED", "ACTIVATION_PENDING",
        "ACTIVE_CANDIDATE", "HEALTHY", "ROLLBACK_PENDING",
        "KNOWN_GOOD_ACTIVE", "REPORTED",
    ]
    started_at: Timestamp
    updated_at: Timestamp
    correlation_id: Identifier
    previous_revision: NotRequired[str]
    activation_ref: NotRequired[str]
    health_report_id: NotRequired[Identifier]


class RollbackRecord(TypedDict):
    schema_version: SchemaVersion
    rollback_id: Identifier
    deployment_id: Identifier
    reason_code: str
    recovery_status: Literal["RESTORED", "PARTIAL", "BLOCKED", "FAILED"]
    user_data_modified: bool
    started_at: Timestamp
    completed_at: Timestamp
    evidence_refs: list[EvidenceRef]
    correlation_id: Identifier
    failed_revision: NotRequired[str]
    restored_revision: NotRequired[str]


class CapabilityGrant(TypedDict):
    schema_version: SchemaVersion
    grant_id: Identifier
    subject: Identifier
    capability: Capability
    action: str
    resource_scope: ResourceScope
    limits: ResourceLimits
    purpose: str
    issued_at: Timestamp
    expires_at: Timestamp
    policy_version: str
    correlation_id: Identifier
    issuer: Identifier
    signature_ref: Identifier
    approval_id: NotRequired[Identifier]
    plan_sha256: NotRequired[Sha256]


class PolicyDecision(TypedDict):
    schema_version: SchemaVersion
    decision_id: Identifier
    outcome: PolicyOutcome
    subject: Identifier
    action: str
    resource_scope: ResourceScope
    matched_rule_ids: list[Identifier]
    policy_version: str
    reason_code: str
    correlation_id: Identifier
    evaluated_at: Timestamp
    limits: NotRequired[ResourceLimits]
    expires_at: NotRequired[Timestamp]
    approval_id: NotRequired[Identifier]
    plan_sha256: NotRequired[Sha256]


class ApprovalRecord(TypedDict):
    schema_version: SchemaVersion
    approval_id: Identifier
    actor_id: Identifier
    decision_id: Identifier
    plan_sha256: Sha256
    scope: ResourceScope
    approved_actions: list[str]
    approved_at: Timestamp
    expires_at: Timestamp
    reason: NotRequired[str]
    consumed_at: NotRequired[Timestamp]


class ToolRequest(TypedDict):
    schema_version: SchemaVersion
    request_id: Identifier
    tool_id: Identifier
    tool_version: str
    actor_id: Identifier
    arguments: dict[str, Any]
    resource_scope: ResourceScope
    policy_decision_id: Identifier
    deadline: Timestamp
    correlation_id: Identifier
    capability_grant_id: NotRequired[Identifier]
    idempotency_key: NotRequired[Identifier]
    causation_id: NotRequired[Identifier]


class ToolResult(TypedDict):
    schema_version: SchemaVersion
    request_id: Identifier
    status: Literal[
        "SUCCEEDED", "PARTIAL", "DENIED", "INVALID_REQUEST", "TIMED_OUT",
        "CANCELLED", "CONFLICT", "UNAVAILABLE", "FAILED", "UNKNOWN_OUTCOME",
    ]
    safe_message: str
    started_at: Timestamp
    completed_at: Timestamp
    correlation_id: Identifier
    error_code: NotRequired[ToolErrorCode]
    output_ref: NotRequired[EvidenceRef]
    evidence_refs: NotRequired[list[EvidenceRef]]


class SecretLease(TypedDict):
    schema_version: SchemaVersion
    lease_id: Identifier
    secret_ref: Identifier
    subject: Identifier
    audience: str
    resource_scope: ResourceScope
    permitted_operation: str
    issued_at: Timestamp
    expires_at: Timestamp
    correlation_id: Identifier
    approval_id: NotRequired[Identifier]
    revocation_id: NotRequired[Identifier]


class SandboxExecution(TypedDict):
    schema_version: SchemaVersion
    job_id: Identifier
    profile: Literal["READ_ONLY", "RESTRICTED_WORKER", "APPCONTAINER", "DISPOSABLE_VM"]
    executable: str
    arguments: list[str]
    working_root: str
    allowed_paths: list[str]
    environment_allowlist: list[str]
    limits: ResourceLimits
    network_policy: Literal["DENY_ALL", "ALLOWLIST_ONLY"]
    deadline: Timestamp
    grant_id: Identifier
    correlation_id: Identifier


class ToolCallAudit(TypedDict):
    tool_id: Identifier
    status: str
    arguments_sha256: Sha256
    result_sha256: NotRequired[Sha256]
    started_at: NotRequired[Timestamp]
    completed_at: NotRequired[Timestamp]


class WorkflowAuditEvent(TypedDict):
    schema_version: SchemaVersion
    event_id: Identifier
    workflow_id: Identifier
    sequence: int
    event_type: str
    occurred_at: Timestamp
    correlation_id: Identifier
    source_revision: str
    provider: str | None
    model: str | None
    prompt_version: str | None
    template_version: str | None
    tool_calls: list[ToolCallAudit]
    patch_sha256s: list[Sha256]
    details: dict[str, Any]
    previous_hash: Sha256
    event_hash: Sha256


class EventEnvelope(TypedDict):
    schema_version: SchemaVersion
    event_id: Identifier
    aggregate_type: str
    aggregate_id: Identifier
    sequence: int
    event_type: str
    event_schema_version: str
    producer: str
    occurred_at: Timestamp
    correlation_id: Identifier
    sensitivity: Literal["PUBLIC", "INTERNAL", "PRIVATE", "SECRET_REFERENCE"]
    causation_id: NotRequired[Identifier]
    payload_ref: NotRequired[EvidenceRef]
    idempotency_key: NotRequired[Identifier]


class RepairPlanFault(TypedDict):
    fault_id: Identifier
    component_id: Identifier
    reason_code: Identifier
    confidence: float
    occurrence_count: int
    active: bool


class RepairPlanEvidence(TypedDict):
    fault_id: Identifier
    evidence_type: Identifier
    sha256: Sha256
    reproducible: bool


class RepairPlanTargetScope(TypedDict):
    resource_type: Literal[
        "GENERATED_CACHE", "DERIVED_INDEX", "NONSECRET_CACHE_METADATA",
        "STATELESS_WORKER", "NONSECRET_APPLICATION_CONFIGURATION",
    ]
    resource_id: Identifier


class RepairPlanBackupEvidence(TypedDict):
    backup_id: Identifier
    resource_type: Literal[
        "GENERATED_CACHE", "DERIVED_INDEX", "NONSECRET_CACHE_METADATA",
        "STATELESS_WORKER", "NONSECRET_APPLICATION_CONFIGURATION",
    ]
    resource_id: Identifier
    sha256: Sha256
    byte_count: int
    file_count: int
    integrity_verified: bool
    restore_tested: bool
    evidence_ref: str
    created_at: Timestamp


class RepairPlan(TypedDict):
    schema_version: SchemaVersion
    plan_id: Identifier
    handler_id: Identifier
    fault: RepairPlanFault
    fault_class: Literal[
        "GENERATED_CACHE_CORRUPT", "DERIVED_INDEX_STALE",
        "CACHE_METADATA_INVALID", "WORKER_CRASH_RECOVERABLE", "CONFIG_SCHEMA_MISMATCH",
    ]
    action: Literal[
        "REBUILD_GENERATED_CACHE", "REBUILD_DERIVED_INDEX",
        "RECREATE_CACHE_METADATA", "RESTART_STATELESS_WORKER",
        "MIGRATE_APPLICATION_CONFIG_SCHEMA",
    ]
    target_scope: RepairPlanTargetScope
    source_revision: str
    evidence: list[RepairPlanEvidence]
    required_preconditions: list[Identifier]
    satisfied_preconditions: list[Identifier]
    backup_policy: Literal[
        "NOT_REQUIRED_REGENERABLE", "NOT_APPLICABLE_STATELESS", "VERIFIED_BACKUP_REQUIRED",
    ]
    backup_evidence: RepairPlanBackupEvidence | None
    validation_checks: list[Identifier]
    rollback_strategy: Literal[
        "DISCARD_PARTIAL_OUTPUT", "RESTORE_PREVIOUS_GENERATION",
        "STOP_RESTARTED_WORKER", "RESTORE_VERIFIED_BACKUP",
    ]
    transaction_mode: Literal[
        "IDEMPOTENT", "ATOMIC_GENERATION_SWAP", "BOUNDED_RESTART", "TRANSACTIONAL",
    ]
    owner_approval_required: bool
    state: Literal["PLANNED", "AWAITING_OWNER_APPROVAL"]
    created_at: Timestamp
    expires_at: Timestamp
    correlation_id: Identifier
    plan_sha256: Sha256


class RepairActionResultRecord(TypedDict):
    status: Literal["APPLIED", "NO_CHANGE", "FAILED", "UNKNOWN_OUTCOME"]
    evidence_sha256: NotRequired[Sha256]
    before_evidence_sha256: NotRequired[Sha256]
    after_evidence_sha256: NotRequired[Sha256]
    failure_code: NotRequired[str]


class RepairRollbackResultRecord(TypedDict):
    status: Literal["RESTORED", "PARTIAL", "FAILED"]
    evidence_sha256: Sha256
    restored_state_sha256: NotRequired[Sha256]
    failure_code: NotRequired[str]


class RepairExecutionReport(TypedDict):
    schema_version: SchemaVersion
    plan_sha256: Sha256
    status: Literal[
        "SUCCEEDED", "ALREADY_HEALTHY", "DENIED", "BLOCKED", "COOLDOWN",
        "BUDGET_EXHAUSTED", "CIRCUIT_OPEN", "DUPLICATE_PLAN", "FAILED",
        "ROLLED_BACK", "ROLLBACK_FAILED", "UNKNOWN_OUTCOME", "AUDIT_UNAVAILABLE",
    ]
    reason_code: str
    attempt_id: NotRequired[Identifier]
    attempts_in_window: int
    pre_probe_status: NotRequired[Literal["HEALTHY", "DEGRADED", "UNHEALTHY", "UNKNOWN"]]
    pre_probe_reason: NotRequired[str]
    post_probe_status: NotRequired[Literal["HEALTHY", "DEGRADED", "UNHEALTHY", "UNKNOWN"]]
    post_probe_reason: NotRequired[str]
    action_evidence_sha256: NotRequired[Sha256]
    before_state_sha256: NotRequired[Sha256]
    after_state_sha256: NotRequired[Sha256]
    rollback_evidence_sha256: NotRequired[Sha256]
    operator_action_required: bool


class RepairRecord(TypedDict):
    schema_version: SchemaVersion
    record_id: Identifier
    fault_signature: str
    component: str
    source_revision: str
    platform: str
    evidence_refs: list[EvidenceRef]
    confidence: float
    preconditions: list[str]
    provenance: str
    approval_state: Literal[
        "CANDIDATE", "EVIDENCE_BACKED", "OWNER_APPROVED", "ALLOWLISTED",
        "DEPRECATED", "REVOKED",
    ]
    created_at: Timestamp
    correlation_id: Identifier
    environment_scope: NotRequired[dict[str, Any]]
    reproduction: NotRequired[str]
    permitted_action: NotRequired[str]
    patch_sha256: NotRequired[Sha256]
    validation_refs: NotRequired[list[EvidenceRef]]
    regression_refs: NotRequired[list[EvidenceRef]]
    rollback_result: NotRequired[Literal["NOT_ATTEMPTED", "RESTORED", "PARTIAL", "FAILED"]]
    expires_at: NotRequired[Timestamp]


class EvaluationResult(TypedDict):
    schema_version: SchemaVersion
    evaluation_id: Identifier
    corpus_id: Identifier
    scenario_id: Identifier
    source_revision: str
    expected_outcome: str
    observed_outcome: str
    result: Literal["PASS", "FAIL", "INCONCLUSIVE", "NOT_RUN"]
    metrics: dict[str, float]
    evidence_refs: list[EvidenceRef]
    autonomy_gate: Literal["NO_CHANGE", "ELIGIBLE_FOR_REVIEW", "REJECTED"]
    evaluated_at: Timestamp
    correlation_id: Identifier
    corpus_version: NotRequired[str]
    environment: NotRequired[str]


class DataMigrationPlan(TypedDict):
    migration_id: Identifier
    store_id: Identifier
    source_schema_version: str
    target_schema_version: str
    source_revision: str
    data_scope: list[str]
    risk: Literal["REVERSIBLE", "DESTRUCTIVE", "IRREVERSIBLE"]
    transaction_mode: Literal["TRANSACTIONAL", "IDEMPOTENT"]
    rollback_strategy: Literal["VERIFIED_BACKUP", "COMPENSATING_MIGRATION"]
    character_id: NotRequired[Literal["kira", "ren", "mika"]]
    owner_approval_required: bool


class MigrationBackupEvidence(TypedDict):
    backup_id: Identifier
    migration_id: Identifier
    store_id: Identifier
    source_schema_version: str
    data_scope: list[str]
    sha256: Sha256
    byte_count: int
    file_count: int
    integrity_verified: bool
    restore_tested: bool
    evidence_ref: str
    created_at: Timestamp


class MigrationApprovalRecord(TypedDict):
    approval_id: Identifier
    plan_sha256: Sha256
    approver_id: Identifier
    approved: bool
    issued_at: Timestamp
    expires_at: Timestamp


class MigrationRollbackEvidence(TypedDict):
    rollback_id: Identifier
    migration_id: Identifier
    plan_sha256: Sha256
    backup_id: Identifier
    result: Literal["RESTORED", "PARTIAL", "FAILED"]
    restored_sha256: NotRequired[Sha256]
    evidence_ref: str
    out_of_scope_unchanged: bool
    created_at: Timestamp


class DataMigrationRecord(TypedDict):
    schema_version: SchemaVersion
    plan: DataMigrationPlan
    plan_sha256: Sha256
    state: Literal[
        "BACKUP_REQUIRED", "AWAITING_APPROVAL", "READY", "APPLYING",
        "APPLIED", "VERIFIED", "ROLLBACK_PENDING", "ROLLED_BACK",
        "FAILED", "BLOCKED",
    ]
    correlation_id: Identifier
    created_at: Timestamp
    updated_at: Timestamp
    backup: MigrationBackupEvidence | None
    approval: MigrationApprovalRecord | None
    before_sha256: Sha256 | None
    after_sha256: Sha256 | None
    verification_ref: str | None
    rollback: MigrationRollbackEvidence | None
    failure_code: str | None


__all__ = [
    "ApprovalRecord", "Capability", "CapabilityGrant", "ChangePlan",
    "DeploymentRecord", "DiagnosticFinding", "EventEnvelope", "EvaluationResult",
    "EvidenceRef", "HealthSnapshot", "LifecycleState", "ReleaseChannel",
    "RecoveryChannelFloor", "RecoveryTrustPolicy", "ReleaseProvenance",
    "SignedRecoveryManifest", "TrustedReleaseKey", "WorkflowLifecycleState",
    "WorkflowAuditEvent", "ToolCallAudit", "PatchManifest",
    "PolicyDecision", "PolicyOutcome", "RepairActionResultRecord",
    "RepairExecutionReport", "RepairPlan", "RepairPlanBackupEvidence",
    "RepairPlanEvidence", "RepairPlanFault", "RepairPlanTargetScope",
    "RepairRecord", "RepairRollbackResultRecord", "ResourceLimits",
    "ResourceScope", "RollbackRecord", "SandboxExecution", "SecretLease",
    "ToolErrorCode", "ToolRequest", "ToolResult", "ValidationReport",
    "DataMigrationPlan", "MigrationBackupEvidence", "MigrationApprovalRecord",
    "MigrationRollbackEvidence", "DataMigrationRecord",
]
