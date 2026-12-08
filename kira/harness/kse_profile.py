"""KSE as Harness capabilities in one Run (HNS-118..123). Services stay in kira/kse; this declares phases and gates
and drives one maintenance Run through them (KseRun)."""
from __future__ import annotations

PHASES = ("inspect", "diagnose", "plan", "review", "approval", "stage", "validate", "deliver", "verify", "report")

CAPABILITIES = {                     # phase -> KSE module that owns the work
    "inspect": "kira.kse.introspection", "diagnose": "kira.kse.health", "plan": "kira.kse.change_planner",
    "review": "kira.kse.review_validation", "stage": "kira.kse.staged_patch", "validate": "kira.kse.validation",
    "deliver": "kira.kse.update_delivery", "verify": "kira.kse.regression_gate", "report": "kira.kse.maintenance_report",
}
NEEDS_APPROVAL = frozenset({"stage", "deliver"})        # no patch is written and nothing is delivered without the owner
WRITER_LEASE, LEASE_SECONDS = "kse:writer", 3600
AUDIT_MODULE = "kira.kse.workflow_lifecycle"             # tamper-evident chain stays here (HNS-121)


class KseFlow:
    """Tracks one maintenance Run through the ordered phases; skipping or reordering is refused."""

    def __init__(self, run_id: str):
        self.run_id, self.done, self.approved = run_id, [], False

    def approve(self):
        self.approved = True

    def advance(self, phase: str):
        if phase not in PHASES:
            raise ValueError(f"فاز ناشناخته: {phase}")
        if len(self.done) >= len(PHASES) or PHASES[len(self.done)] != phase:
            raise ValueError(f"ترتیب فاز نامعتبر است: {phase}")
        if phase in NEEDS_APPROVAL and not self.approved:
            raise PermissionError(f"فاز «{phase}» تأیید مالک می‌خواهد.")
        self.done.append(phase)

    @property
    def finished(self) -> bool:
        return len(self.done) == len(PHASES)


class _Ended(Exception):
    """The Run already reached its end state; stop driving phases."""


class KseRun:
    """One maintenance Run through every phase (HNS-118..123).

    KSE services stay in kira/kse and are passed in as `steps`; SelfMaintenanceOrchestrator stays the audit owner and
    is called as a capability of each phase. Each phase is one action of the Run (its "model turn" is the decision to
    enter the phase). The Run pauses at the owner approval and continues only after the orchestrator consumed it.

    steps: inspect()/diagnose()/plan()/stage()/report() -> sha256 hex (stage: None); review() -> bool;
    validate()/verify() -> (sha256 hex, bool); deliver() -> activation sha256 hex."""

    def __init__(self, store, orchestrator, steps: dict, character_id: str = "kira"):
        self.store, self.orch, self.steps, self.character_id = store, orchestrator, steps, character_id
        self.rec = self.flow = None
        self.proposal, self.error = "", ""

    @property
    def run_id(self) -> str:
        return self.rec.run_id if self.rec else ""

    @property
    def status(self):
        return self.rec.status if self.rec else None

    def start(self):
        """Admission: one Run per maintenance task. Returns the Run status (PAUSED at approval, or terminal)."""
        import time
        from .contracts.identity import RunId
        from .contracts.run import RunStatus as S
        from .run_recorder import RunRecorder
        run_id = RunId.new().value
        self.store.create(run_id, self.character_id, int(time.time()))
        self.rec, self.flow = RunRecorder(self.store, run_id), KseFlow(run_id)
        if not self.store.acquire_lease(WRITER_LEASE, run_id, int(time.time()), LEASE_SECONDS):
            self.error = "another maintenance Run holds the KSE writer lease"        # single writer (HNS-099)
            self.rec.to(S.FAILED)
            return self.status
        self.rec.to(S.ADMITTED, S.CONTEXT_READY)
        try:
            self._do("inspect", lambda: self._orch_pair(self.orch.start_inspection, self.steps["inspect"],
                                                        self.orch.finish_inspection))
            self._do("diagnose", lambda: self.orch.finish_diagnosis(self.steps["diagnose"]()))
            self.proposal = self._do("plan", self.steps["plan"])
            self._do("review", self._review)
            self.rec.to(S.MODEL_TURN, S.ACTION_PENDING, S.POLICY_CHECK)
            self._guard("approval", lambda: self.orch.submit_proposal(self.proposal))
            self.rec.to(S.APPROVAL_REQUIRED, S.PAUSED)
        except _Ended:
            pass
        return self.status

    def approve(self, evidence):
        """Owner approval evidence goes to the orchestrator's verifier, which consumes it exactly once."""
        from .contracts.run import RunStatus as S
        if self.status != S.PAUSED:
            raise ValueError("run is not waiting for approval")
        try:
            self.orch.approve(evidence)
        except Exception as exc:                                # noqa: BLE001 - rejected evidence: still waiting, can retry
            self.error = f"approval: {type(exc).__name__}: {exc}"
            return self.status
        self.error = ""
        self.flow.approve()
        try:
            self.rec.to(S.POLICY_CHECK, S.ACTION_RUNNING, S.ACTION_RESULT)
            self.flow.advance("approval")
            self._do("stage", lambda: (self.orch.begin_staging(), self.steps["stage"]()))
            self._do("validate", self._validate)
            self._do("deliver", lambda: self._orch_pair(self.orch.begin_deployment, self.steps["deliver"],
                                                        self.orch.deployment_activated))
            self._do("verify", self._verify)
            self._do("report", lambda: self.orch.complete(self.steps["report"]()))
            self.rec.to(S.FINALIZING, S.COMPLETED)
            self._release()
        except _Ended:
            pass
        return self.status

    def deny(self, reason_code: str = "OWNER_DENIED"):
        from .contracts.run import RunStatus as S
        if self.status != S.PAUSED:
            raise ValueError("run is not waiting for approval")
        self.orch.deny(reason_code)
        self.rec.to(S.CANCELLED)
        self._cleanup()
        self._release()
        return self.status

    # ------------------------------------------------------------ internals
    @staticmethod
    def _orch_pair(begin, work, finish):
        begin()
        return finish(work())

    def _review(self):
        if self.steps["review"]() is not True:
            raise RuntimeError("independent review was not clean")

    def _validate(self):
        self.orch.begin_validation()
        sha, passed = self.steps["validate"]()
        self.orch.record_validation(report_sha256=sha, passed=passed)
        if passed is not True:
            raise RuntimeError("validation failed")

    def _verify(self):
        sha, healthy = self.steps["verify"]()
        self.orch.verification_completed(sha, healthy=healthy)
        if healthy is not True:
            raise RuntimeError("health verification failed")

    def _do(self, phase: str, work):
        from .contracts.run import RunStatus as S
        from ..request_trace import trace
        import time
        self.rec.to(S.MODEL_TURN, S.ACTION_PENDING, S.POLICY_CHECK, S.ACTION_RUNNING)
        if phase in ("stage", "deliver") and not self.store.claim_idempotent(f"kse:{self.run_id}:{phase}", self.run_id):
            self.error = f"{phase}: already attempted for this Run; not repeated"     # effects run at most once (HNS-099)
            self._abort()
            raise _Ended()
        self.store.set_step(self.run_id, phase, "running", int(time.time()))
        out = self._guard(phase, work)
        self.store.set_step(self.run_id, phase, "done", int(time.time()))
        self.rec.to(S.ACTION_RESULT)
        self.flow.advance(phase)
        trace("kse_phase", run_id=self.run_id, step=phase)
        return out

    def _guard(self, phase, work):
        try:
            return work()
        except Exception as exc:                                # noqa: BLE001 - every failure ends the Run in a known state
            self.error = f"{phase}: {type(exc).__name__}: {exc}"
            self._abort()
            raise _Ended() from None

    def _abort(self):
        """Ends the Run. A deployment whose outcome is unknown needs reconciliation, never a retry."""
        from .contracts.run import RunStatus as S
        from ..kse.maintenance_orchestrator import MaintenanceState as M
        state = self.orch.snapshot.state
        uncertain = state in (M.DEPLOYING, M.VERIFYING)
        if not uncertain and state in (M.CREATED, M.INSPECTING, M.DIAGNOSING, M.PROPOSING, M.AWAITING_APPROVAL,
                                       M.STAGING, M.VALIDATING, M.READY, M.REPORTING):
            try:
                self.orch.fail("KSE_RUN_FAILED")
            except Exception as exc:                            # noqa: BLE001 - keep the first failure visible
                self.error += f"; audit: {exc}"
        self.rec.to(S.RECOVERY_REQUIRED if uncertain else S.FAILED)
        if not uncertain:                                       # an uncertain deployment keeps its artifacts for recovery
            self._cleanup()
        self._release()

    def _cleanup(self):
        hook = self.steps.get("cleanup")
        if hook is None:
            return
        try:
            hook()
        except Exception as exc:                                # noqa: BLE001 - cleanup failure is reported, never hides the end state
            self.error += f"; cleanup: {type(exc).__name__}: {exc}"

    def _release(self):
        try:
            self.store.release_lease(WRITER_LEASE, self.run_id)
        except Exception:                                       # noqa: BLE001 - the lease also expires by itself
            pass
