"""Deterministic precedence and fail-closed evaluation for pre-execution checks (HNS-076/078).
The decisions themselves stay with ToolRegistry/AccessManager; this only orders and combines them."""
from __future__ import annotations

from .contracts.policy import ALLOW, DENY, REQUIRE_APPROVAL, PolicyDecision

PRECEDENCE = (DENY, REQUIRE_APPROVAL, ALLOW)             # the earliest present decision wins


def combine(*decisions: PolicyDecision) -> PolicyDecision:
    for candidate in PRECEDENCE:
        if candidate in decisions:
            return candidate
    return DENY                                           # nothing decided: protected execution stays closed


def first_denial(checks):
    """checks: iterable of (decision_name, callable -> reason | None). Returns (name, reason) of the first denial.
    A check that raises is a policy fault and denies (fail closed)."""
    for name, check in checks:
        try:
            reason = check()
        except Exception as exc:                          # noqa: BLE001
            return name, f"policy check failed ({type(exc).__name__}); denied"
        if reason:
            return name, reason
    return None
