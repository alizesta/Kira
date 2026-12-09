"""A planned turn as a Harness run, first slice (HNS-090/091): the canonical plan stays TaskPlan,
each turn gets a durable Run bound to it. Planning and step execution still live in ToolAgent."""
from __future__ import annotations

import time
from contextvars import ContextVar

from ..request_trace import trace
from ..tools.tasks import P_DONE
from .contracts.identity import RunId
from .contracts.run import RunStatus as S
from .dispatcher import Dispatcher
from .verifiers import file_verifiers

_dispatcher: ContextVar = ContextVar("kira_plan_dispatcher", default=None)


def step_executor(registry):
    """Where a plan step runs: the run's Dispatcher (verified, no blind repeats) inside a Harness run, else the registry."""
    return _dispatcher.get() or registry


def verified_executor(registry, policy):
    """A fresh Dispatcher for one approved action: its result is checked on disk like any Harness action."""
    return Dispatcher(registry, file_verifiers(policy) if policy is not None else None)


def run_planned_turn(agent, turn, store=None, character_id: str | None = None) -> dict:
    """turn() unchanged. A turn that leaves its plan unfinished ends in safe_stop; resuming starts a new run."""
    if store is None:
        return turn()
    run_id, sequence, owner = RunId.new().value, 0, str(agent._turn_session_id or "")
    # ToolAgent's session scope is the owning character for TaskPlan and policy. Do not
    # silently attribute Ren/Mika plan Runs to Kira when the caller omits an override.
    run_character_id = str(character_id or owner or "kira")
    store.create(run_id, run_character_id, int(time.time()))

    def to(*targets):
        nonlocal sequence
        for target in targets:
            try:
                persisted = store.apply(run_id, target.value, sequence, int(time.time()))
                if persisted is False:
                    raise RuntimeError("RunStore rejected the transition")
            except Exception as exc:  # noqa: BLE001 - a planned run must never execute without durable state
                trace("run_store_error", run_id=run_id, error=type(exc).__name__, target=target.value)
                raise RuntimeError(f"Could not persist planned Run transition: {target.value}") from exc
            sequence += 1

    token = None
    try:
        # Admission is part of the safety boundary: do not start a plan when its
        # durable Run cannot be advanced into the active state.
        to(S.ADMITTED, S.CONTEXT_READY, S.MODEL_TURN)
        started = time.time()
        policy = getattr(agent, "policy", None)
        token = _dispatcher.set(verified_executor(agent.registry, policy))
        result = turn()
        if not isinstance(result, dict):
            raise TypeError("planned turn returned an invalid result")
    except BaseException:
        try:
            to(S.FAILED)
        except Exception as exc:  # noqa: BLE001 - retain the original failure if storage is still unavailable
            trace("run_store_terminal_error", run_id=run_id, error=type(exc).__name__)
        raise
    finally:
        if token is not None:
            _dispatcher.reset(token)
    try:
        plan_id = agent._turn_plan_ids.get(owner)
        plan = agent.tasks.get(plan_id, session_id=owner) if plan_id else None
        if plan is not None and plan.updated < started:     # left over from an earlier turn
            plan = None
        if plan is not None:
            previous_run_id = plan.run_id
            try:
                plan.run_id = run_id
                if not agent.tasks.save():
                    raise RuntimeError("Could not persist planned TaskPlan binding")
            except BaseException:
                plan.run_id = previous_run_id
                raise
    except BaseException:
        try:
            to(S.FAILED)
        except Exception as exc:  # noqa: BLE001 - preserve the plan-store failure if RunStore is also unavailable
            trace("run_store_terminal_error", run_id=run_id, error=type(exc).__name__)
        raise
    try:
        if result.get("stopped"):
            to(S.CANCELLED)
        elif plan is not None and plan.status != P_DONE:
            to(S.SAFE_STOP)
        else:
            to(S.FINALIZING, S.COMPLETED)
    except BaseException:
        try:
            to(S.FAILED)
        except Exception as exc:  # noqa: BLE001 - preserve the original terminal persistence error
            trace("run_store_terminal_error", run_id=run_id, error=type(exc).__name__)
        raise
    return result
