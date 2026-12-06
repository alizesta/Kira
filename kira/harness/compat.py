"""Provider compatibility matrix (HNS-060) and side-effect-free shadow comparison (HNS-163)."""
from __future__ import annotations

FEATURES = ("streaming", "native_calls", "cancellation", "vision", "retry")
MATRIX: dict[str, dict[str, bool]] = {}


def declare(provider: str, **support: bool) -> None:
    bad = set(support) - set(FEATURES)
    if bad:
        raise ValueError(f"ویژگی ناشناخته: {sorted(bad)}")
    MATRIX[provider] = {f: bool(support.get(f, False)) for f in FEATURES}


def supports(provider: str, feature: str) -> bool:
    return MATRIX.get(provider, {}).get(feature, False)


def compare_decisions(legacy: dict, harness: dict, keys=("route", "tools", "policy", "output")) -> list[str]:
    """Pure comparison of recorded decisions; never executes anything. -> mismatched keys."""
    return [k for k in keys if legacy.get(k) != harness.get(k)]
