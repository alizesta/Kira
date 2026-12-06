"""Run-bound patch approval (HNS-115) and check ledger (HNS-116). Uses KSE artifacts; adds binding only."""
from __future__ import annotations

from dataclasses import dataclass, field

AUTHORED, EXECUTED, BLOCKED, WAIVED = "authored", "executed", "blocked", "waived"


@dataclass(frozen=True)
class PatchBinding:
    run_id: str
    patch_sha256: str
    base_revision: str
    allowed_paths: tuple[str, ...]
    approved: bool = False

    def check(self, run_id: str, patch_sha256: str, base_revision: str, paths) -> str | None:
        """None when the patch may be applied; otherwise the reason."""
        if not self.approved:
            return "پچ تأیید نشده است."
        if run_id != self.run_id:
            return "پچ متعلق به Run دیگری است."
        if patch_sha256 != self.patch_sha256:
            return "هش پچ با نسخه تأییدشده فرق دارد."
        if base_revision != self.base_revision:
            return "نسخه پایه عوض شده است."
        extra = [p for p in paths if not any(p == a or p.startswith(a.rstrip("/") + "/") for a in self.allowed_paths)]
        return f"مسیر غیرمجاز در پچ: {extra[0]}" if extra else None


@dataclass
class CheckLedger:
    source_revision: str
    checks: dict = field(default_factory=dict)        # name -> (state, reason)

    def record(self, name: str, state: str, reason: str = "", revision: str | None = None):
        if state not in (AUTHORED, EXECUTED, BLOCKED, WAIVED):
            raise ValueError("وضعیت نامعتبر است.")
        if state == WAIVED and not reason:
            raise ValueError("معافیت بدون دلیل پذیرفته نمی‌شود.")
        if state == EXECUTED and revision != self.source_revision:
            raise ValueError("چک روی نسخه‌ی دیگری اجرا شده است.")
        self.checks[name] = (state, reason)

    def passed(self) -> bool:
        """Done only when every check was executed on this revision or explicitly waived; authored/blocked never count."""
        return bool(self.checks) and all(s in (EXECUTED, WAIVED) for s, _ in self.checks.values())

    def summary(self) -> dict:
        out = {AUTHORED: 0, EXECUTED: 0, BLOCKED: 0, WAIVED: 0}
        for s, _ in self.checks.values():
            out[s] += 1
        return out
