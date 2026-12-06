"""Kode as a Harness run (HNS-114): the mission is a durable Run and every model turn, action and approval moves it.
Run states follow what the engine really does. The plan loop, model calls and gates still live in the Kode engine."""
from __future__ import annotations

import time

from ..request_trace import trace
from .contracts.identity import RunId
from .contracts.run import RunStatus as S

TOOLS = ("plan", "list", "map", "read", "search", "write", "replace", "delete", "run", "shell", "diff", "git", "lint",
         "review", "memory")


class _Mission:
    """Sequence and status of one Run. A failed write is raised, never swallowed (no silent fallback)."""

    def __init__(self, store, run_id: str):
        self.store, self.run_id, self.sequence, self.status = store, run_id, 0, S.CREATED
        self.depth = self.actions = self.approvals = 0

    def to(self, *targets):
        for target in targets:
            self.store.apply(self.run_id, target.value, self.sequence, int(time.time()))
            self.sequence += 1
            self.status = target

    # ---- engine hooks (installed on the instance; the engine file is untouched)
    def model(self, ask):
        def turn(*args, **kwargs):
            if self.status != S.MODEL_TURN:                    # a malformed reply or a gate block asks again in the same turn
                self.to(S.MODEL_TURN)
            return ask(*args, **kwargs)
        return turn

    def action(self, tool):
        def act(args):
            if self.depth or self.status != S.MODEL_TURN:      # nested call (git -> diff) or the pre-loop AST map
                return tool(args)
            self.depth += 1
            try:
                self.to(S.ACTION_PENDING, S.POLICY_CHECK)
                self.actions += 1
                try:
                    return tool(args)
                finally:
                    if self.status == S.POLICY_CHECK:
                        self.to(S.ACTION_RUNNING)
                    if self.status == S.ACTION_RUNNING:
                        self.to(S.ACTION_RESULT)
            finally:
                self.depth -= 1
        return act

    def process(self, run):
        def start(*args, **kwargs):
            if self.status == S.POLICY_CHECK:                  # a command is really starting now
                self.to(S.ACTION_RUNNING)
            return run(*args, **kwargs)
        return start

    def approval(self, ask):
        def pause(command):
            if self.status != S.POLICY_CHECK:
                return ask(command)
            self.to(S.APPROVAL_REQUIRED, S.PAUSED)
            self.approvals += 1
            approved = bool(ask(command))                      # blocks until the owner answers; Stop counts as no
            self.to(S.POLICY_CHECK if approved else S.ACTION_RESULT)
            return approved
        return pause


def _instrument(agent, mission: _Mission) -> bool:
    if not hasattr(agent, "_ask_model"):
        return False
    agent._ask_model = mission.model(agent._ask_model)
    for name in TOOLS:
        if hasattr(agent, f"tool_{name}"):
            setattr(agent, f"tool_{name}", mission.action(getattr(agent, f"tool_{name}")))
    if hasattr(agent, "_exec"):
        agent._exec = mission.process(agent._exec)
    if hasattr(agent, "approve"):
        agent.approve = mission.approval(agent.approve)
    return True


def run_mission(agent, store=None, character_id: str = "kira") -> dict:
    """agent.run() unchanged; with a RunStore its start, turns, actions, approvals and outcome are recorded."""
    if store is None:
        return agent.run()
    run_id = RunId.new().value
    store.create(run_id, character_id, int(time.time()))
    mission = _Mission(store, run_id)
    mission.to(S.ADMITTED, S.CONTEXT_READY)
    if not _instrument(agent, mission):
        mission.to(S.MODEL_TURN)                               # an agent without hooks: one coarse turn
    try:
        result = agent.run()
    except BaseException:
        mission.to(S.FAILED)
        raise
    if result.get("stopped"):
        mission.to(S.CANCELLED)
    elif result.get("resume_available"):                       # ended without a verified delivery
        mission.to(S.FAILED)
    else:
        if mission.status == S.CONTEXT_READY:
            mission.to(S.MODEL_TURN)
        mission.to(S.FINALIZING, S.COMPLETED)
    trace("kode_run_end", run_id=run_id, actions=mission.actions, approvals=mission.approvals)
    return result
