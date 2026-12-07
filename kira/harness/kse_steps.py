"""Real, read-only KSE services as KseRun steps (HNS-118). Evidence is a SHA-256 of what the service returned;
an incomplete or stale result fails the phase instead of being passed on."""
from __future__ import annotations

import dataclasses
import hashlib
import json


def digest(value) -> str:
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        value = dataclasses.asdict(value)
    text = json.dumps(value, sort_keys=True, ensure_ascii=False, default=str, separators=(",", ":"))
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def snapshot_evidence(snapshot) -> str:
    """Evidence of a complete repository index; an incomplete one is refused."""
    if not snapshot.complete:
        raise RuntimeError("repository index is incomplete: " + ", ".join(snapshot.diagnostics[:5]))
    return digest({"snapshot": snapshot.snapshot_id, "revision": snapshot.source_revision,
                   "files": len(snapshot.files), "diagnostics": list(snapshot.diagnostics)})


def health_evidence(result) -> str:
    """Evidence of a complete, fresh health run; anything else is refused."""
    if not result.complete or result.stale:
        raise RuntimeError("health result is incomplete or stale")
    return digest(result.snapshot)


def inspect_step(introspection):
    """introspection: kira.kse.introspection.SelfIntrospectionService."""
    return lambda: snapshot_evidence(introspection.build_index())


def diagnose_step(health, correlation_id: str | None = None):
    """health: kira.kse.health.SelfHealthService."""
    return lambda: health_evidence(health.check_health(correlation_id=correlation_id))


def read_only_steps(introspection, health, correlation_id: str | None = None) -> dict:
    return {"inspect": inspect_step(introspection), "diagnose": diagnose_step(health, correlation_id)}


def plan_step(planner, introspection, intent):
    """Real plan phase: SelfChangePlanner builds the plan from fresh evidence; its plan_sha256 is the proposal digest.
    intent: kira.kse.change_planner.ChangeIntent. A stale or unevidenced plan raises and fails the phase."""
    def run():
        snapshot = introspection.build_index()
        revision = snapshot.source_revision
        plan = planner.create_plan(intent, snapshot, current_revision=revision)
        run.plan = plan
        return plan.plan_sha256
    run.plan = None
    return run


def review_step(planner, introspection, plan_getter):
    """Real review phase: the same plan is validated again against a fresh snapshot; any drift is not clean."""
    def run():
        plan = plan_getter()
        if plan is None:
            return False
        snapshot = introspection.build_index()
        try:
            planner.validate_plan(plan, snapshot, current_revision=snapshot.source_revision)
        except Exception:                                    # noqa: BLE001 - a plan that no longer validates is not reviewed clean
            return False
        return True
    return run


def validate_step(registry, workspace, patch_sha256_getter, *, owner_results=None, source_revision=None,
                  correlation_id=None, timeout=300, runner=None):
    """Real validation phase: every executable check of the registry runs in the staged workspace through the one
    ExecutionBroker; owner-only checks pass only with owner-supplied results. Returns (report sha256, promotable)."""
    import shlex
    import time

    from ..kse.validation import CheckStatus, ValidationCheckResult
    from .broker import ExecutionBroker, ProcessRequest
    from .contracts.result import Outcome

    def run():
        broker = runner or ExecutionBroker(lambda _r: True)
        results = dict(owner_results or {})
        for definition in registry.checks:
            if definition.owner_only or definition.check_id in results or not definition.command:
                continue
            started = time.time()
            res = broker.run(ProcessRequest(tuple(shlex.split(definition.command, posix=True)), str(workspace),
                                            timeout=timeout, max_output=200_000))
            passed = res.outcome == Outcome.SUCCESS
            results[definition.check_id] = ValidationCheckResult(
                definition.check_id, CheckStatus.PASS if passed else CheckStatus.FAIL,
                detail=(res.text or "")[-1500:], command=definition.command, exit_code=res.code,
                duration_ms=int((time.time() - started) * 1000),
                evidence_refs=({"ref_id": "log-" + definition.check_id.replace(".", "-"), "kind": "log",
                                "sha256": hashlib.sha256((res.text or "").encode("utf-8")).hexdigest()},))
        report = registry.build_report(patch_sha256=patch_sha256_getter(), results=results,
                                       source_revision=source_revision, correlation_id=correlation_id)
        return digest(report.to_dict()), report.promotable
    return run


def stage_step(patch_service, introspection, plan_getter, changes, repository_root, staging_worktree, holder):
    """Real stage phase: StagedPatchService writes only below the caller-provisioned staging worktree and binds the
    patch hash to the plan; the artifact is kept in `holder` for validation and delivery. Runs only after approval."""
    def run():
        plan = plan_getter()
        if plan is None:
            raise RuntimeError("no plan to stage")
        snapshot = introspection.build_index()
        holder["artifact"] = patch_service.prepare_patch(
            plan, snapshot, changes, repository_root=repository_root, staging_worktree=staging_worktree,
            current_revision=snapshot.source_revision, staging_revision=plan.base_revision)
        from .coding_gates import PatchBinding
        art = holder["artifact"]
        binding = PatchBinding(plan.plan_id, art.patch_sha256, plan.base_revision, tuple(plan.affected_paths), approved=True)
        reason = binding.check(plan.plan_id, art.patch_sha256, art.manifest.base_revision, art.staged_files)
        if reason:
            raise RuntimeError(f"patch binding refused: {reason}")
        holder["binding"] = binding
        return None
    return run


def report_step(orchestrator, report_dir, introspection=None):
    """Build and store the run report from the orchestrator's real state; returns its sha256."""
    def run():
        from pathlib import Path
        from ..kse.maintenance_report import MaintenanceReportBuilder, store_report
        report = MaintenanceReportBuilder().build(orchestrator.snapshot, checks=None, deployment=None, rollback=None)
        store_report(report, Path(report_dir))
        return report.report_sha256
    return run


def deliver_step(deployment, holder, bundle_id_getter):
    """Real deliver phase: only the supervisor adapter activates; the staged patch binding must exist (carried from stage).
    Returns the activation sha256 the orchestrator records."""
    def run():
        if holder.get("binding") is None or holder.get("artifact") is None:
            raise RuntimeError("deliver refused: no approved patch binding from the stage phase")
        active = deployment.activate_staged_candidate(bundle_id_getter())
        holder["active"] = active
        return hashlib.sha256(json.dumps([active.bundle_id, active.source_commit, active.active_path]).encode()).hexdigest()
    return run


def verify_step(deployment, holder, health_check):
    """Real verify phase: the active update must be the delivered one and healthy; an unhealthy update is rolled back
    by the supervisor. Returns (sha256, healthy)."""
    def run():
        active = holder.get("active")
        if active is None:
            raise RuntimeError("verify refused: nothing was delivered")
        healthy = bool(health_check(active))
        if not healthy and hasattr(deployment, "rollback"):
            deployment.rollback()
        sha = hashlib.sha256(json.dumps([active.bundle_id, healthy]).encode()).hexdigest()
        return sha, healthy
    return run
