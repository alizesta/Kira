"""Thin Python ports for the Rust Harness Engine.

The Rust engine owns Run state transitions, budgets, approval tickets and persistence.
Python remains an adapter for the existing ModelGateway and Dispatcher only.
"""
from __future__ import annotations

import json
import threading
from collections import deque

from .contracts.identity import CharacterId, ConversationId, ProfileId, RunId, SessionId
from .contracts.run import Run, RunInput, RunStatus
from .ledger import RunMetrics
from .native import core as _native_core
from .tool_calls import decode_calls


class _ModelPort:
    """Normalizes text-protocol and provider-native calls into the Rust ModelPort contract."""

    def __init__(self, model, engine, cancel_event):
        self.model = model
        self.engine = engine
        self.cancel_event = cancel_event

    def turn(self, messages):
        if self.cancel_event.is_set():
            self.engine.cancel()
            return {"text": "", "calls": [], "errors": [], "native": False}
        model_messages = messages
        # ModelGateway already owns Chat history; background turns have no history and need
        # the initial Run message shifted past its reserved first-message slot.
        if hasattr(self.model, "history") and not self.model.history and messages:
            model_messages = [{"role": "system", "content": ""}, *messages]
        try:
            native_turn = getattr(self.model, "native_turn", None)
            native = native_turn(model_messages) if callable(native_turn) else None
            if native is None:
                text = str(self.model(model_messages) or "")
                calls, errors = decode_calls(text, None)
                native_mode = False
            else:
                text = str(native.get("text") or "")
                calls, errors = decode_calls(None, native.get("tool_calls") or [])
                native_mode = True
        except BaseException:
            if self.cancel_event.is_set():
                self.engine.cancel()
            raise
        if self.cancel_event.is_set():
            self.engine.cancel()
        encoded = [
            {
                "tool": call.name,
                "args_json": json.dumps(
                    call.args, ensure_ascii=False, sort_keys=True,
                    separators=(",", ":"), allow_nan=False,
                ),
            }
            for call in calls
        ]
        return {
            "text": text,
            "calls": encoded,
            "errors": [str(error) for error in errors],
            "native": native_mode,
        }


class _ActionPort:
    """Adapts the existing Dispatcher; it never invokes a tool outside the policy gate."""

    def __init__(self, dispatcher, cancel_event, engine):
        self.dispatcher = dispatcher
        self.cancel_event = cancel_event
        self.engine = engine
        self._last = None

    @property
    def registry(self):
        registry = self.dispatcher.registry
        if hasattr(registry, "get"):
            return registry
        agent = getattr(registry, "agent", None)
        return getattr(agent, "registry", registry)

    def execute(self, name, args_json, confirmed=False):
        if self.cancel_event.is_set():
            # The Rust loop observes this atomic flag before any subsequent model/action turn.
            self.engine.cancel()
            return {"status": "cancelled", "text": "cancelled before dispatch", "summary": "", "ok": False}
        args = json.loads(args_json)
        try:
            result = self.dispatcher.execute(name, args, confirmed=confirmed)
        finally:
            if self.cancel_event.is_set():
                # Even a failing/cancelled capability must notify the Rust loop; an unknown outcome is not retried.
                self.engine.cancel()
        self._last = (name, args_json, result)
        from .contracts.result import Outcome, outcome_of
        outcome = outcome_of(result)
        return {
            # An ambiguous mutating outcome is never fed back as an ordinary retryable tool error.
            "status": "uncertain" if outcome == Outcome.UNCERTAIN else str(result.status),
            "text": str(result.text or ""),
            "summary": str(getattr(result, "summary", "") or ""),
            "ok": bool(result.ok) and outcome == Outcome.SUCCESS,
        }

    def verify(self, name, args_json, text):
        """Re-run only the declared independent postcondition for the exact last invocation."""
        if self._last is None:
            return False
        last_name, last_args, result = self._last
        if last_name != name or last_args != args_json:
            return False
        if str(result.status) != "ok" or str(result.text or "") != text:
            return False
        check = getattr(self.dispatcher, "verifiers", {}).get(name)
        if check is None:
            return None
        try:
            return bool(check(result.args, result))
        except Exception:  # noqa: BLE001 - unverifiable success must fail closed
            return False

    def capability(self, name):
        # Reuse the established ToolRegistry contract digest; a changed capability must invalidate an old approval.
        from .capability_digest import _capability
        return _capability(self.registry, name)

    @staticmethod
    def redact(value):
        from ..tools.registry import redact_secrets
        return redact_secrets(value)

    def direct_result_output(self, name, args_json, status, text):
        try:
            if self._last is None or self._last[0] != name or self._last[1] != args_json:
                return None
            result = self._last[2]
            if str(result.status) != status or str(result.text or "") != text:
                return None
            from ..tools.fast_commands import is_direct_result_tool
            if not is_direct_result_tool(name):
                return None
            from .contracts.result import Outcome, describe, outcome_of
            if outcome_of(result) != Outcome.SUCCESS:
                return None
            return describe(result)
        except Exception:
            return None

    def final_result_output(self, name, args_json, status, text):
        try:
            if self._last is None or self._last[0] != name or self._last[1] != args_json:
                return None
            result = self._last[2]
            if str(result.status) != status or str(result.text or "") != text:
                return None
            from .contracts.result import Outcome, describe, outcome_of
            if outcome_of(result) != Outcome.SUCCESS:
                return None
            return describe(result)
        except Exception:
            return None


class NativeRunState:
    """Compatibility view consumed by the existing Chat/background UI adapters."""

    def __init__(self, engine, run_input: RunInput, payload, cancel_event, dispatcher):
        self.engine = engine
        self.cancel = cancel_event
        self.dispatcher = dispatcher
        self.lock = threading.RLock()
        self.timer = None
        self.timed_out = False
        self.active_used = 0.0
        self.active_start = 0.0
        self.last_result = None
        self._terminal_metrics_recorded = False
        self._run_input = run_input
        self.sync(payload)

    def sync(self, payload):
        self.run = Run(
            RunId(str(payload["run_id"])),
            self._run_input,
            RunStatus(str(payload["status"])),
            int(payload["sequence"]),
        )
        self.messages = list(payload.get("messages") or [])
        self.output = str(payload.get("output") or "")
        self.error = str(payload.get("error") or "")
        self.pending = payload.get("pending")
        if self.pending is not None:
            self.pending = dict(self.pending)
            self.pending["args"] = json.loads(self.pending.pop("args_json"))
        self.escalate = bool(payload.get("escalate", False))
        self.restored = bool(payload.get("restored", False))
        self.events = deque(payload.get("events") or [], maxlen=256)
        self.metrics = RunMetrics()
        raw_metrics = payload.get("metrics") or {}
        self.metrics.counts = {
            str(name).upper(): int(value)
            for name, value in raw_metrics.items()
            if name != "failure_rate"
        }
        self.metrics.failure_rate_value = float(raw_metrics.get("failure_rate", 0.0))
        return self


class RustHarnessRuntime:
    """Compatibility facade over kira_harness_core.HarnessEngine.

    It deliberately delegates every state transition to Rust. The Python Dispatcher remains the
    capability/authorization port until KRP-019 completes its Rust broker migration.
    """

    def __init__(
        self, model, registry, max_turns: int = 6, verifiers=None,
        max_active_seconds: int = 600, store=None, triage: bool = False,
        escalate_on=(), allowed=None,
    ):
        native = _native_core()
        if not hasattr(native, "HarnessEngine"):
            raise RuntimeError("kira_harness_core was built without the Rust HarnessEngine extension")
        self.model = model
        self.registry = registry
        self.max_turns = max_turns
        self.max_active_seconds = max_active_seconds
        self.deadline = float(max_active_seconds)
        self.verifiers = verifiers
        self.triage = bool(triage)
        self.escalate_on = tuple(escalate_on)
        self.allowed = None if allowed is None else tuple(allowed)
        self.store = store if store is not None else native.RunStore(None)
        from .dispatcher import Dispatcher
        self.dispatcher = Dispatcher(registry, verifiers, allowed=self.allowed)
        from .contracts.risk import POLICY_VERSION
        self.engine = native.HarnessEngine(self.store, POLICY_VERSION)
        self._subscribers = []
        self._state = None
        self._cancel_event = threading.Event()
        self.metrics = RunMetrics()

    def subscribe(self, callback) -> None:
        self._subscribers.append(callback)
        self.engine.subscribe(callback)

    def submit(self, run_input: RunInput, cancel: threading.Event | None = None) -> NativeRunState:
        if not str(run_input.text or "").strip():
            raise ValueError("run input is empty")
        from .contracts.risk import POLICY_VERSION
        if run_input.policy_version not in ("", POLICY_VERSION):
            raise ValueError("run was built for another policy version")
        self._cancel_event = cancel if cancel is not None else threading.Event()
        model_port = _ModelPort(self.model, self.engine, self._cancel_event)
        action_port = _ActionPort(self.dispatcher, self._cancel_event, self.engine)
        payload = self.engine.submit(
            model_port, action_port,
            RunId.new().value,
            str(run_input.character_id.value),
            str(run_input.text),
            str(run_input.session_id.value),
            str(run_input.conversation_id.value),
            str(run_input.profile_id.value),
            allowed=None if self.allowed is None else list(self.allowed),
            triage=self.triage,
            escalate_on=list(self.escalate_on),
            max_turns=self.max_turns,
            max_active_seconds=self.max_active_seconds,
        )
        self._state = NativeRunState(self.engine, run_input, payload, self._cancel_event, self.dispatcher)
        self._record_terminal(self._state)
        return self._state

    def restore(self, run_id: str) -> NativeRunState | None:
        payload = self.engine.restore(run_id, self.max_turns, self.max_active_seconds)
        if payload is None:
            return None
        run_input = RunInput(
            CharacterId(str(payload["character"])),
            SessionId(str(payload["session"])),
            ConversationId(str(payload["conversation"])),
            ProfileId(str(payload["profile"])),
            str(payload["text"]),
        )
        self._cancel_event = threading.Event()
        self._state = NativeRunState(self.engine, run_input, payload, self._cancel_event, self.dispatcher)
        return self._state

    def resume(self, state: NativeRunState, approved: bool, finish: bool = False) -> NativeRunState:
        if state is not self._state:
            raise ValueError("Run does not belong to this Rust HarnessRuntime instance")
        model_port = _ModelPort(self.model, self.engine, self._cancel_event)
        action_port = _ActionPort(self.dispatcher, self._cancel_event, self.engine)
        payload = self.engine.resume(model_port, action_port, approved, finish)
        state.sync(payload)
        self._record_terminal(state)
        return state

    def handoff(self, state: NativeRunState, new_profile_id: str, new_budget=None) -> NativeRunState:
        if state is not self._state:
            raise ValueError("Run does not belong to this Rust HarnessRuntime instance")
        if new_budget is None:
            payload = self.engine.handoff(new_profile_id)
        else:
            payload = self.engine.handoff(new_profile_id, int(new_budget[0]), int(new_budget[1]))
        state._run_input = RunInput(
            state._run_input.character_id,
            state._run_input.session_id,
            state._run_input.conversation_id,
            ProfileId(new_profile_id),
            state._run_input.text,
            state._run_input.policy_version,
        )
        state.sync(payload)
        return state

    def cancel(self, state: NativeRunState):
        if state is not self._state:
            raise ValueError("Run does not belong to this Rust HarnessRuntime instance")
        state.cancel.set()
        self.engine.cancel()
        state.sync(self.engine.snapshot_current())
        self._record_terminal(state)

    def _record_terminal(self, state):
        if state.run.status in (
            RunStatus.COMPLETED, RunStatus.FAILED, RunStatus.CANCELLED,
            RunStatus.EXPIRED, RunStatus.SAFE_STOP, RunStatus.RECOVERY_REQUIRED,
        ) and not state._terminal_metrics_recorded:
            self.metrics.record(state.run.status.name)
            state._terminal_metrics_recorded = True
