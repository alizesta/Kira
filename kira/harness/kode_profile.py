"""Kode as a Harness run, first slice (HNS-114): the mission gets a durable Run lifecycle.
The plan loop, model calls and approvals still live in KodeAutonomousEngine."""
from __future__ import annotations

import time

from .contracts.identity import RunId
from .contracts.run import RunStatus as S


def run_mission(agent, store=None, character_id: str = "kira") -> dict:
    """agent.run() unchanged; with a RunStore its start and outcome are recorded."""
    if store is None:
        return agent.run()
    run_id, sequence = RunId.new().value, 0
    store.create(run_id, character_id, int(time.time()))

    def to(*targets):
        nonlocal sequence
        for target in targets:
            store.apply(run_id, target.value, sequence, int(time.time()))
            sequence += 1

    to(S.ADMITTED, S.CONTEXT_READY, S.MODEL_TURN)
    try:
        result = agent.run()
    except BaseException:
        to(S.FAILED)
        raise
    if result.get("stopped"):
        to(S.CANCELLED)
    elif result.get("resume_available"):                  # ended without a verified delivery
        to(S.FAILED)
    else:
        to(S.FINALIZING, S.COMPLETED)
    return result
