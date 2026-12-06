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
