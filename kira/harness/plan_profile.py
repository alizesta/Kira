"""A planned turn as a Harness run, first slice (HNS-090/091): the canonical plan stays TaskPlan,
each turn gets a durable Run bound to it. Planning and step execution still live in ToolAgent."""
from __future__ import annotations

import time
from contextvars import ContextVar

from ..request_trace import trace
from ..tools.tasks import P_DONE, harness_run_scope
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


def run_planned_turn(
    agent,
    turn,
    store=None,
    character_id: str | None = None,
    *,
    resume_plan: bool = False,
) -> dict:
    """Run a planned turn with its TaskPlan durably bound to the exact Harness Run."""
    if store is None:
        return turn()
    run_id, sequence, owner = RunId.new().value, 0, str(agent._turn_session_id or "")
    # ToolAgent's session scope is the owning character for TaskPlan and policy. Do not
    # silently attribute Ren/Mika plan Runs to Kira when the caller omits an override.
    run_character_id = str(character_id or owner or "kira")
    store.create(run_id, run_character_id, int(time.time()))
    started = time.time()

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

    def persist_plan_binding(plan):
        previous_run_id = plan.run_id
        plan.run_id = run_id
        try:
            if not agent.tasks.save():
                raise RuntimeError("Could not persist planned TaskPlan binding")
        except BaseException:
            plan.run_id = previous_run_id
            raise

    token = None
    try:
        # Admission is part of the safety boundary: do not start a plan when its
        # durable Run cannot be advanced into the active state.
        to(S.ADMITTED, S.CONTEXT_READY)

        # Only an explicit resume belongs to the existing TaskPlan. A fresh request may
        # coexist with an older paused plan, but must never steal that plan's Run binding.
        if resume_plan:
            active_plan = agent.tasks.active(owner)
            if active_plan is not None:
                persist_plan_binding(active_plan)

        to(S.MODEL_TURN)
        policy = getattr(agent, "policy", None)
        token = _dispatcher.set(verified_executor(agent.registry, policy))
        # TaskStore.new reads this context-local (Run, character) pair. This avoids
        # mutating shared TaskStore methods and keeps concurrent character turns isolated.
        with harness_run_scope(run_id, owner):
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
        plan_id = getattr(agent, "_turn_plan_ids", {}).get(owner)
        plan = agent.tasks.get(plan_id, session_id=owner) if plan_id else None
        if plan is None or plan.updated < started:
            # The mapping is absent in some production paths. The TaskStore remains
            # authoritative, but only this Run's explicit binding is eligible; timestamps
            # can move backwards or forwards and must never identify an unrelated old plan.
            latest = agent.tasks.latest(owner)
            plan = latest if latest is not None and latest.run_id == run_id else None
        if plan is not None:
            # Always save here, even if TaskStore.new already set run_id: an earlier
            # in-turn save may have failed or been interrupted.
            persist_plan_binding(plan)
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
