"""Kode as a Harness run (HNS-114): the mission is a durable Run and every model turn, action and approval moves it.
The loop (model turns, actions, finish gates, stop rules) lives in kode_loop.py; the engine only provides capabilities."""
from __future__ import annotations

import time

from ..request_trace import trace
from .contracts.identity import RunId
from .contracts.run import RunStatus as S
from .run_recorder import RunRecorder


class _Mission(RunRecorder):
    """One Kode Run, driven by the Harness loop."""

    def __init__(self, store, run_id: str):
        super().__init__(store, run_id)
        self.actions = self.approvals = 0

    # ---- called by the loop in kode_loop.py
    def turn(self):
        if self.status != S.MODEL_TURN:                        # a malformed reply or a gate block asks again in the same turn
            self.to(S.MODEL_TURN)

    def begin(self):
        self.to(S.ACTION_PENDING, S.POLICY_CHECK)
        self.actions += 1

    def end(self):
        if self.status == S.POLICY_CHECK:
            self.to(S.ACTION_RUNNING)
        if self.status == S.ACTION_RUNNING:
            self.to(S.ACTION_RESULT)

    # ---- hooks installed on the engine for what happens inside one tool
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
    if not hasattr(agent, "mission"):                          # an agent whose loop is not the Harness loop
        return False
    agent.mission = mission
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
    try:
        # Admission and the first model state are part of the same fail-safe boundary as
        # execution: a partially persisted startup must not leave an apparently live Run.
        mission.to(S.ADMITTED, S.CONTEXT_READY)
        if not _instrument(agent, mission):
            mission.to(S.MODEL_TURN)                           # an agent without hooks: one coarse turn
        result = agent.run()
        if not isinstance(result, dict):
            raise TypeError("Kode agent returned an invalid result")
    except BaseException:
        try:
            mission.to(S.FAILED)
        except Exception as exc:  # noqa: BLE001 - preserve the original Kode failure if terminal persistence also fails
            trace("kode_run_terminal_error", run_id=run_id, error=type(exc).__name__)
        raise
    try:
        if result.get("stopped"):
            mission.to(S.CANCELLED)
        elif result.get("resume_available"):                   # ended without a verified delivery
            mission.to(S.FAILED)
        else:
            if mission.status == S.CONTEXT_READY:
                mission.to(S.MODEL_TURN)
            mission.to(S.FINALIZING, S.COMPLETED)
    except BaseException:
        try:
            mission.to(S.FAILED)
        except Exception as exc:  # noqa: BLE001 - preserve the original terminal persistence error
            trace("kode_run_terminal_error", run_id=run_id, error=type(exc).__name__)
        raise
    trace("kode_run_end", run_id=run_id, actions=mission.actions, approvals=mission.approvals)
    return result
