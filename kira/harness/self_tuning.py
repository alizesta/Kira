"""Brain self-tuning proposals (HNS-181): accepted only if the eval score improves and the owner approves."""
from __future__ import annotations

from dataclasses import dataclass

KINDS = ("prompt", "tool_description", "model_route")


@dataclass(frozen=True)
class Proposal:
    kind: str
    target: str
    change: str

    def __post_init__(self):
        if self.kind not in KINDS:
            raise ValueError(f"unknown proposal kind: {self.kind}")


def accept(proposal: Proposal, baseline: float, candidate: float, owner_approved: bool) -> bool:
    return bool(owner_approved) and candidate > baseline


def decide(proposal: Proposal, baseline_results, candidate_results, owner_approved: bool) -> dict:
    """Consume two HNS-172 eval result files. The outcome is a KSE request (data), never a local file edit: an accepted
    proposal still has to travel as a normal owner-approved KSE Run into the GitHub repository."""
    import importlib.util
    from pathlib import Path
    spec = importlib.util.spec_from_file_location("harness_eval_score", Path(__file__).resolve().parents[2] / "tests" / "harness_eval" / "score.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    base, cand = module.score(baseline_results), module.score(candidate_results)
    ok = accept(proposal, base, cand, owner_approved)
    return {"accepted": ok, "baseline": base, "candidate": cand,
            "kse_request": f"{proposal.kind}: {proposal.target}: {proposal.change}"[:500] if ok else ""}
