"""KSE as Harness capabilities in one Run (HNS-118..123). Services stay in kira/kse; this only declares phases and gates."""
from __future__ import annotations

PHASES = ("inspect", "diagnose", "plan", "review", "approval", "stage", "validate", "deliver", "verify", "report")

CAPABILITIES = {                     # phase -> KSE module that owns the work
    "inspect": "kira.kse.introspection", "diagnose": "kira.kse.health", "plan": "kira.kse.change_planner",
    "review": "kira.kse.review_validation", "stage": "kira.kse.staged_patch", "validate": "kira.kse.validation",
    "deliver": "kira.kse.update_delivery", "verify": "kira.kse.regression_gate", "report": "kira.kse.maintenance_report",
}
NEEDS_APPROVAL = frozenset({"stage", "deliver"})        # no patch is written and nothing is delivered without the owner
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
