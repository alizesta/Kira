"""App entry point for a KSE maintenance Run (HNS-123). It builds the real orchestrator/journal, runs the real
inspect/diagnose/plan/review phases and pauses at owner approval. Phases whose services need the supervisor
(stage/validate/deliver/verify/report) are supplied by the caller; without them the Run ends in a known failed
state instead of pretending to deliver."""
from __future__ import annotations

import hashlib
import hmac
import secrets
import uuid
from pathlib import Path

from .kse_profile import KseRun
from .kse_cleanup import cleanup_staged, owner_handoff, sweep_orphans
from .kse_steps import deliver_step, diagnose_step, inspect_step, plan_step, report_step, review_step, stage_step, validate_step, verify_step


class OwnerApproval:
    """Approval verifier: the owner's token is bound to this task/revision/correlation and consumed exactly once."""

    def __init__(self):
        self._nonce, self.used = secrets.token_hex(16), False

    def _digest(self, task_id, source_revision, correlation_id) -> str:
        return hashlib.sha256(f"{self._nonce}|{task_id}|{source_revision}|{correlation_id}".encode()).hexdigest()

    def token(self, task_id, source_revision, correlation_id) -> str:
        return self._digest(task_id, source_revision, correlation_id)

    def verify_and_consume(self, approval, *, task_id, source_revision, correlation_id):
        if self.used or not hasattr(approval, "get"):
            return False
        if not hmac.compare_digest(str(approval.get("approval_id", "")), self._digest(task_id, source_revision, correlation_id)):
            return False
        self.used = True
        return True


def _unavailable(name):
    def run():
        raise RuntimeError(f"{name} service is not connected; nothing was changed")
    return run


class MaintenanceService:
    def __init__(self, store, introspection, health, planner, journal_dir, extra_steps: dict | None = None, character_id="kira",
                 patch_service=None, changes=None, staging_worktree=None, validation_registry=None, owner_results=None,
                 deployment=None, bundle_id=None, health_check=None):
        self.deployment, self.bundle_id, self.health_check = deployment, bundle_id, health_check
        self.patch_service, self.changes, self.staging_worktree = patch_service, changes, staging_worktree
        self.validation_registry, self.owner_results, self.staged = validation_registry, owner_results, {}
        self.store, self.introspection, self.health, self.planner = store, introspection, health, planner
        self.journal_dir, self.extra, self.character_id = Path(journal_dir), dict(extra_steps or {}), character_id
        if staging_worktree:
            sweep_orphans(staging_worktree)                    # a crashed Run leaves no memory of its staged patch
        self.run: KseRun | None = None
        self.verifier: OwnerApproval | None = None

    def start(self, intent, changes=None):
        if changes is not None:
            self.changes = changes                            # the proposed file changes arrive with the owner's request
        from ..kse.maintenance_orchestrator import SelfMaintenanceOrchestrator
        from ..kse.workflow_lifecycle import AuditJournal
        revision = self.introspection.source_revision
        task_id = f"maint-{uuid.uuid4().hex[:12]}"
        corr = f"corr-{uuid.uuid4().hex[:12]}"
        self.journal_dir.mkdir(parents=True, exist_ok=True)
        self.verifier = OwnerApproval()
        orch = SelfMaintenanceOrchestrator(task_id=task_id, journal=AuditJournal(self.journal_dir / f"{task_id}.jsonl", workflow_id=task_id),
                                           source_revision=revision, correlation_id=corr, approval_verifier=self.verifier)
        plan = plan_step(self.planner, self.introspection, intent)
        steps = {"inspect": inspect_step(self.introspection), "diagnose": diagnose_step(self.health, corr),
                 "plan": plan, "review": review_step(self.planner, self.introspection, lambda: plan.plan),
                 "stage": _unavailable("stage"), "validate": _unavailable("validate"), "deliver": _unavailable("deliver"),
                 "verify": _unavailable("verify"), "report": _unavailable("report")}
        if self.patch_service and self.changes and self.staging_worktree:
            steps["stage"] = stage_step(self.patch_service, self.introspection, lambda: plan.plan, self.changes,
                                        self.introspection.root, self.staging_worktree, self.staged)
            steps["cleanup"] = lambda: cleanup_staged(self.patch_service, self.staged, self.staging_worktree)
            if self.validation_registry:
                steps["validate"] = validate_step(self.validation_registry, self.staging_worktree,
                                                  lambda: self.staged["artifact"].patch_sha256, owner_results=self.owner_results,
                                                  source_revision=revision, correlation_id=corr)
        if self.deployment and self.bundle_id and self.health_check:
            steps["deliver"] = deliver_step(self.deployment, self.staged, self.bundle_id)
            steps["verify"] = verify_step(self.deployment, self.staged, self.health_check)
        steps["report"] = report_step(orch, self.journal_dir / "reports")
        steps.update(self.extra)
        self.task = (task_id, revision, corr)
        self.run = KseRun(self.store, orch, steps, self.character_id)
        return self.run.start()

    def approval_token(self) -> str:
        """Shown to the owner together with the plan; only the owner's explicit approval submits it back."""
        return self.verifier.token(*self.task)

    def approve(self, token: str):
        return self.run.approve({"approval_id": token})

    def deny(self):
        return self.run.deny()

    def handoff(self) -> dict:
        """Give the owner the staged diff; it is then kept instead of cleaned."""
        return owner_handoff(self.patch_service, self.staged)


def default_service(program_root, data_dir, store, *, health=None, supervisor_executable=None, bundle_id=None,
                    character_id="kira", staging_worktree=None, changes=None, validation_registry=None) -> MaintenanceService:
    """The default KSE path (HNS-119/120): the existing planner, patch service, health service and Rust supervisor
    adapter, all driven by one Harness Run. The supervisor stays the only activator; without it deliver fails safely."""
    from pathlib import Path
    from ..kse.change_planner import SelfChangePlanner
    from ..kse.introspection import SelfIntrospectionService
    from ..kse.staged_patch import StagedPatchService
    from ..kse.validation import ValidationRegistry
    from .kse_check import _services
    health = health or _services.get("health")
    if health is None:
        raise RuntimeError("health service is not ready")
    introspection = SelfIntrospectionService(program_root, SelfIntrospectionService.read_head(program_root))
    planner = SelfChangePlanner()
    deployment = None
    if supervisor_executable and Path(supervisor_executable).is_file():
        from ..kse.update_delivery import SupervisorProcessDeploymentAdapter
        deployment = SupervisorProcessDeploymentAdapter(Path(supervisor_executable))
    return MaintenanceService(store, introspection, health, planner, Path(data_dir) / "kse_journal",
                              character_id=character_id, patch_service=StagedPatchService(planner),
                              changes=changes, staging_worktree=staging_worktree or Path(data_dir) / "kse_stage",
                              validation_registry=validation_registry or ValidationRegistry(),
                              deployment=deployment, bundle_id=bundle_id,
                              health_check=lambda active: health.check_health().snapshot.get("overall") in ("healthy", "ok"))
