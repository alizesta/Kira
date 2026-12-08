"""The single Harness loop (HNS-027/028): one Run per turn, built by harness/adapters_chat.py for chat and background turns. Limits come from the Rust core; durable state is the RunStore."""
from __future__ import annotations

import hashlib
import json
import secrets
import threading
import time
from collections import deque
from copy import deepcopy
from dataclasses import dataclass, field

from ..request_trace import current_request_id, reset_request_id, set_request_id, trace
from ..tools import protocol
from .tool_calls import decode_calls
from ..tools.registry import NEEDS_CONFIRM, OK, ERROR, redact_secrets
from .contracts.identity import CharacterId, ConversationId, ProfileId, RunId, SessionId
from .compaction import compact
from .dispatcher import Dispatcher
from .ledger import RunMetrics
from .contracts.result import Outcome, describe, outcome_of
from .contracts.risk import APPROVAL_TTL, POLICY_VERSION
from .contracts.run import Run, RunInput, RunStatus as S
from .lifecycle.state_machine import TERMINAL, transition

CHECKPOINT_VERSION = 1
CHECKPOINT_LIMIT = 256_000            # a larger checkpoint is not stored: that run then cannot be restored (fails closed)


@dataclass
class RunState:
    run: Run
    messages: list = field(default_factory=list)
    cancel: threading.Event = field(default_factory=threading.Event)
    dispatcher: object = None
    pending: dict | None = None          # {"tool", "args", "summary"} while paused
    output: str = ""
    error: str = ""
    budget: object = None                # kira_harness_core.Budget
    lock: threading.Lock = field(default_factory=threading.Lock)
    timed_out: bool = False                # the active-time deadline fired (HNS-032/058)
    timer: object = None
    active_used: float = 0.0
    active_start: float = 0.0
    escalate: bool = False                 # triage turn asked for the PC: caller re-runs with the full catalog
    last_result: object = None
    restored: bool = False                 # rebuilt from the durable checkpoint after a restart (HNS-036)
    events: deque = field(default_factory=lambda: deque(maxlen=256))   # ordered (sequence, status), bounded


def _capability(registry, tool: str) -> str:
    """Digest of the tool's declared contract (description, level, params); a changed tool never inherits an old approval."""
    try:
        t = registry.get(tool)
        return hashlib.sha256(json.dumps([t.description, t.level, list(t.params)], default=str).encode("utf-8")).hexdigest()[:16]
    except Exception:                                      # noqa: BLE001 - unknown or test registries bind to nothing
        return ""


def _ticket(run_id: str, tool: str, args, expires=0, nonce="", capability="") -> str:
    """Digest binding one approval to one run, one exact invocation, the capability, the policy version and an expiry (HNS-084)."""
    text = json.dumps([run_id, tool, args, POLICY_VERSION, expires, nonce, capability], sort_keys=True, ensure_ascii=False, default=str)
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


class HarnessRuntime:
    """model(messages) -> reply text; actions go through Dispatcher into the existing ToolRegistry (sole policy gate)."""

    def __init__(self, model, registry, max_turns: int = 6, verifiers=None, max_active_seconds: int = 600, store=None,
                 triage: bool = False, escalate_on=(), allowed=None):
        self.allowed = None if allowed is None else frozenset(allowed)     # run scope: only these capabilities (HNS-073)
        self.triage, self.escalate_on = triage, frozenset(escalate_on)
        self.metrics = RunMetrics()
        self.deadline = float(max_active_seconds)             # active-time limit; tests shorten it below the Rust budget's whole seconds
        self._subscribers: list = []
        self.verifiers, self.max_active_seconds, self.store = verifiers, max_active_seconds, store   # store: kira_harness_core.RunStore
        if max_turns < 1 or max_active_seconds < 1:
            raise ValueError("run budgets must be positive")
        self.model, self.registry, self.max_turns = model, registry, max_turns

    def submit(self, run_input: RunInput, cancel: threading.Event | None = None) -> RunState:
        if not str(run_input.text or "").strip():            # admission (HNS-029)
            raise ValueError("run input is empty")
        if run_input.policy_version not in ("", POLICY_VERSION):          # admission (HNS-029)
            raise ValueError("run was built for another policy version")
        from .native import core as _native_core
        kira_harness_core = _native_core()
        state = RunState(Run(RunId.new(), run_input), [{"role": "user", "content": run_input.text}],
                         cancel if cancel is not None else threading.Event())
        if self.store is not None:
            self.store.create(state.run.run_id.value, str(run_input.character_id.value), int(time.time()))
        state.dispatcher = Dispatcher(self.registry, self.verifiers, allowed=self.allowed)
        state.budget = kira_harness_core.Budget(self.max_turns, self.max_active_seconds)
        with state.lock:
            self._to(state, S.ADMITTED)
            self._to(state, S.CONTEXT_READY)
            self._guard(state, self._loop)
        return state

    def restore(self, run_id: str) -> RunState | None:
        """Rebuild a Run that was paused for approval before a restart (HNS-036).

        Nothing is executed here; resume() still decides. Returns None (fail closed) when there is no intact checkpoint,
        the run is not paused, or the approval ticket no longer matches this policy version.
        Budgets carry over: turns and active time already spent are not given back.
        """
        if self.store is None:
            return None
        from .native import core as _native_core
        kira_harness_core = _native_core()
        try:
            payload = next((text for rid, text in self.store.pending_all() if rid == run_id), None)
            if payload is None:
                return None
            record = json.loads(payload)
            cp = record["checkpoint"]
            status, sequence = self.store.get(run_id)
            if status != S.PAUSED.value or cp["v"] != CHECKPOINT_VERSION:
                return None
            tool, args, expires, nonce = record["tool"], record["args"], record.get("expires", 0), record.get("nonce", "")
            if record["ticket"] != _ticket(run_id, tool, args, expires, nonce, _capability(self.registry, tool)):
                return None
            run_input = RunInput(CharacterId(cp["character"]), SessionId(cp["session"]), ConversationId(cp["conversation"]),
                                 ProfileId(cp["profile"]), str(cp["text"]))
            messages = [{"role": m["role"], "content": m["content"]} for m in cp["messages"]
                        if isinstance(m, dict) and m.get("role") in ("user", "assistant") and isinstance(m.get("content"), str)]
            if not messages:
                return None
            used = max(0.0, float(cp["active_used"]))
            pending = {"tool": tool, "args": args, "summary": record.get("summary", ""), "expires": expires,
                       "nonce": nonce, "ticket": record["ticket"]}
            sequence = int(sequence)
        except (ValueError, KeyError, TypeError, AttributeError, StopIteration):
            return None
        turns_used = sum(1 for m in messages if m["role"] == "assistant")
        state = RunState(Run(RunId(run_id), run_input, S.PAUSED, sequence), messages, threading.Event())
        state.dispatcher = Dispatcher(self.registry, self.verifiers, allowed=self.allowed)
        state.budget = kira_harness_core.Budget(max(0, self.max_turns - turns_used), max(0, int(self.max_active_seconds - used)))
        state.budget.pause()                                  # waiting for the owner costs no active time
        state.pending, state.active_used, state.restored = pending, used, True
        trace("run_restored", run_id=run_id, sequence=sequence)
        return state

    def handoff(self, state: RunState, new_profile_id: str, new_budget=None) -> RunState:
        """Switch to a new profile within the same Run (HNS-030).
        
        Preserves run_id, sequence, budget (unless new_budget provided), approvals, and cancellation.
        Only allowed from non-terminal states.
        """
        from .contracts.identity import ProfileId
        
        with state.lock:
            if state.run.status in TERMINAL:
                raise ValueError(f"cannot handoff from terminal state: {state.run.status}")
            if state.run.status == S.PAUSED:
                raise ValueError("cannot handoff while paused for approval")
            
            new_profile = ProfileId(new_profile_id)
            state.run = state.run.with_profile(new_profile)
            
            # Update budget if provided
            if new_budget is not None:
                from .native import core as _native_core
                kira_harness_core = _native_core()
                state.budget = kira_harness_core.Budget(new_budget[0], new_budget[1])
            
            # Clear pending since profile change invalidates the pending approval
            state.pending = None
            
            trace("run_handoff", run_id=state.run.run_id.value, new_profile=new_profile_id)
            return state

    def resume(self, state: RunState, approved: bool, finish: bool = False) -> RunState:
        """Answer the approval. `finish` ends the Run after this one action instead of asking the model again:
        used for a restored Run, which has no model route after a restart (HNS-036)."""
        with state.lock:
            if state.run.status != S.PAUSED or state.pending is None:
                raise ValueError("run is not waiting for approval")
            call, state.pending = state.pending, None      # an approval is consumed exactly once
            if self.store is not None:
                taken = self.store.take_pending(state.run.run_id.value)
                if state.restored and taken is None:         # another copy of this restored run already answered it
                    raise ValueError("approval was already consumed")
            state.budget.resume()
            expires = call.get("expires", 0)
            intact = call.get("ticket") == _ticket(state.run.run_id.value, call["tool"], call["args"], expires, call.get("nonce", ""), _capability(self.registry, call["tool"]))
            stale = bool(expires) and time.time() > expires

            def step(st):
                refusal = ""
                if approved and stale:
                    refusal = "مهلت این تأیید تمام شده؛ اجرا نشد. در صورت نیاز دوباره درخواست کن."
                elif approved and not intact:                # what was shown is not what would run
                    refusal = "مشخصات عملیات بعد از درخواست تأیید تغییر کرده؛ اجرا نشد."
                elif not approved:
                    refusal = "کاربر این عملیات را رد کرد؛ اجرا نشد."
                if refusal:
                    self._to(st, S.ACTION_RESULT)
                    self._feed(st, call["tool"], "denied", refusal)
                else:
                    self._to(st, S.POLICY_CHECK)
                    self.registry.access.grant(call["tool"], call["args"])
                    self._execute(st, call, confirmed=True)
                if st.run.status == S.ACTION_RESULT:
                    if finish:
                        self._finish(st, refusal)
                    else:
                        self._loop(st)

            self._guard(state, step)
        return state

    def subscribe(self, callback) -> None:
        """callback(run_id, sequence, status) for every transition, in order; a failing subscriber never affects the run (HNS-033)."""
        self._subscribers.append(callback)

    def cancel(self, state: RunState):
        state.cancel.set()
        if state.lock.acquire(blocking=False):             # otherwise the running loop observes the event
            try:
                self._stop_if_cancelled(state)
            finally:
                state.lock.release()

    # ------------------------------------------------------------ internals
    def _to(self, state, target):
        before = state.run.sequence
        state.run = transition(state.run, target, before)
        if self.store is not None:                          # the durable copy is validated again by the same Rust core
            self.store.apply(state.run.run_id.value, target.value, before, int(time.time()))
        state.events.append((state.run.sequence, target.value))
        if target in TERMINAL:
            self.metrics.record(target.name)
        for callback in tuple(self._subscribers):
            try:
                callback(state.run.run_id.value, state.run.sequence, target.value)
            except Exception:                                   # noqa: BLE001
                pass
        trace("run_state", run_id=state.run.run_id.value, status=target.value, sequence=state.run.sequence)

    def _guard(self, state, step):
        # model, policy and tool traces of one run share an id (HNS-173)
        token = None if current_request_id() else set_request_id(state.run.run_id.value)
        self._arm(state)
        try:
            if not self._stop_if_cancelled(state):
                step(state)
                if state.run.status == S.PAUSED:            # a stop that arrived mid-action must not leave an approval waiting
                    self._stop_if_cancelled(state)
        except Exception as exc:                            # noqa: BLE001 - a run always ends in a known state
            if state.cancel.is_set() and state.run.status == S.MODEL_TURN:   # aborting the provider is a stop, not a failure (HNS-058)
                try:
                    self._stop_if_cancelled(state)
                    return
                except Exception as persist:                # noqa: BLE001
                    exc = persist
            state.error = f"{type(exc).__name__}: {exc}"
            if state.run.status not in TERMINAL:
                try:
                    self._to(state, S.FAILED)
                except Exception as persist:                # noqa: BLE001 - keep the original failure visible
                    state.error += f"; store: {persist}"
        finally:
            self._disarm(state)
            if token is not None:
                reset_request_id(token)

    def _arm(self, state):
        """Active time only: the clock runs while the Run works and stops while it waits for an approval (HNS-032)."""
        state.active_start = time.monotonic()
        remaining = self.deadline - state.active_used
        if remaining <= 0:
            state.timed_out = True
            return
        timer = threading.Timer(remaining, lambda: setattr(state, "timed_out", True))
        timer.daemon = True
        state.timer = timer
        timer.start()

    @staticmethod
    def _disarm(state):
        if state.timer is not None:
            state.timer.cancel()
            state.timer = None
        state.active_used += time.monotonic() - state.active_start

    def _stop_if_cancelled(self, state) -> bool:
        if state.cancel.is_set() and state.run.status not in TERMINAL:
            state.pending = None
            self._to(state, S.CANCELLED)
        elif state.timed_out and state.run.status not in TERMINAL and state.run.status != S.PAUSED:
            state.pending, state.error = None, "time budget exhausted"
            self._to(state, S.SAFE_STOP)                      # a deadline is a safe stop, never a failure
        return state.cancel.is_set() or (state.timed_out and state.run.status in TERMINAL)

    def _loop(self, state):
        while not self._stop_if_cancelled(state):
            exhausted = state.budget.take_turn()
            if exhausted:
                state.error = exhausted
                self._to(state, S.SAFE_STOP)
                return
            self._to(state, S.MODEL_TURN)
            first = not any(m["role"] == "assistant" for m in state.messages)
            reply, native = self._ask(state)
            if self._stop_if_cancelled(state):
                return
            found, errors = decode_calls(reply, native)
            calls = [{"tool": i.tool, "args": i.args} for i in found]
            wanted = bool(calls or errors)
            if wanted and (self.triage or any(c["tool"] in self.escalate_on for c in calls)):
                state.escalate, state.output = True, ""        # nothing was shown or executed yet
                self._to(state, S.FINALIZING)
                self._to(state, S.COMPLETED)
                return
            shown = reply if not native else "\n".join(filter(None, [reply, *(protocol.canonical_call(c) for c in calls)]))
            state.messages.append({"role": "assistant", "content": shown or "(درخواست ابزار)"})
            if not wanted:
                state.output = protocol.strip_calls(reply)
                self._to(state, S.FINALIZING)
                self._to(state, S.COMPLETED)
                return
            self._to(state, S.ACTION_PENDING)
            self._to(state, S.POLICY_CHECK)
            if not calls:
                self._to(state, S.ACTION_RESULT)
                self._feed(state, "?", "bad_args", "; ".join(errors))
                continue
            if state.budget.expired():                      # a slow model turn must not start an action past the deadline
                state.error = "time budget exhausted"
                self._to(state, S.SAFE_STOP)
                return
            self._execute(state, calls[0])                  # one action at a time
            if state.run.status != S.ACTION_RESULT:
                return
            if first and len(calls) == 1 and self._self_explanatory(state):
                self._to(state, S.FINALIZING)
                self._to(state, S.COMPLETED)
                return

    def _ask(self, state):
        """One model turn: native function calling when the route offers it, otherwise the text protocol."""
        native_turn = None if self.triage else getattr(self.model, "native_turn", None)
        if callable(native_turn):
            res = native_turn(compact(state.messages))
            if res is not None:
                text, calls = str(res.get("text") or ""), (res.get("tool_calls") or [])[:protocol.MAX_CALLS_PER_ROUND]
                if not text.strip() and not calls:
                    raise RuntimeError("مدل در پاسخ Native Function Calling نه متن برگرداند و نه فراخوانی ابزار.")
                return text, calls
        return str(self.model(compact(state.messages)) or ""), None

    @staticmethod
    def _self_explanatory(state) -> bool:
        """One successful call of a self-explanatory tool shows its own output instead of paying a second model call."""
        from ..tools import fast_commands
        res = state.last_result
        if res is None or outcome_of(res) != Outcome.SUCCESS or not fast_commands.is_direct_result_tool(res.tool):
            return False
        state.output = describe(res)
        return True

    def _finish(self, state, refusal=""):
        """A restored Run has no model route: show the one action's real result and end the Run (HNS-036)."""
        res = state.last_result
        if refusal:
            state.output = refusal
        elif res is not None:
            state.output = describe(res)                      # one bounded wording for every outcome (HNS-072)
        self._to(state, S.FINALIZING)
        self._to(state, S.COMPLETED)

    def _execute(self, state, call, confirmed=False):
        name, args = call["tool"], call.get("args") or {}
        step = self._begin_step(state, name, args, confirmed)
        if step is False:
            state.error = f"{name} already ran for this approval; it is not run again"
            self._to(state, S.RECOVERY_REQUIRED)
            return
        try:
            result = state.dispatcher.execute(name, args, confirmed=confirmed)
        except Exception as exc:                            # noqa: BLE001 - the effect may or may not have happened (HNS-034)
            state.error = f"outcome of {name} is unknown: {type(exc).__name__}: {exc}"
            self._to(state, S.RECOVERY_REQUIRED)            # never retried automatically
            return
        state.last_result = result
        self._end_step(state, step, result)
        if result.status == NEEDS_CONFIRM:
            frozen = deepcopy(dict(result.args))
            expires = int(time.time()) + APPROVAL_TTL
            nonce = secrets.token_hex(8)
            state.pending = {"tool": result.tool, "args": frozen, "summary": result.summary, "expires": expires, "nonce": nonce,
                             "ticket": _ticket(state.run.run_id.value, result.tool, frozen, expires, nonce, _capability(self.registry, result.tool))}
            self._to(state, S.APPROVAL_REQUIRED)
            self._to(state, S.PAUSED)
            state.budget.pause()
            self._save_pending(state)
            return
        if result.status in (OK, ERROR):
            self._to(state, S.ACTION_RUNNING)
        self._to(state, S.ACTION_RESULT)
        self._feed(state, result.tool, result.status, result.text)

    def _begin_step(self, state, name, args, confirmed):
        """Record the step in the RunStore; an approved effect is claimed once so a restart never repeats it (HNS-092)."""
        if self.store is None or not hasattr(self.store, "claim_idempotent"):
            return None
        run_id = state.run.run_id.value
        state.step_no = getattr(state, "step_no", 0) + 1
        step_id = f"{state.step_no:04d}"
        key = None
        if confirmed:
            key = hashlib.sha256(json.dumps([run_id, name, args], sort_keys=True, default=str).encode()).hexdigest()
            if not self.store.claim_idempotent(key, run_id):
                return False
        self.store.set_step(run_id, step_id, "running", int(time.time()))
        return (step_id, key)

    def _end_step(self, state, step, result):
        if not step:
            return
        step_id, key = step
        run_id = state.run.run_id.value
        self.store.set_step(run_id, step_id, str(result.status), int(time.time()))
        if key:
            self.store.record_idempotent(key, str(result.status))

    def _checkpoint(self, state) -> dict:
        """What restore() needs to continue this exact Run after a restart (HNS-036)."""
        inp = state.run.input
        return {"v": CHECKPOINT_VERSION, "character": inp.character_id.value, "session": inp.session_id.value,
                "conversation": inp.conversation_id.value, "profile": inp.profile_id.value, "text": inp.text,
                "messages": state.messages, "active_used": state.active_used + (time.monotonic() - state.active_start)}

    def _save_pending(self, state):
        if self.store is None or state.pending is None:
            return
        text = json.dumps({**state.pending, "checkpoint": self._checkpoint(state)}, ensure_ascii=False, default=str)
        if redact_secrets(text) != text or len(text) > CHECKPOINT_LIMIT:   # a checkpoint with secrets is never written
            text = json.dumps(state.pending, ensure_ascii=False, default=str)   # the ticket alone: not restorable, fails closed
        if redact_secrets(text) == text:                    # secrets are never written to disk
            self.store.save_pending(state.run.run_id.value, text)

    @staticmethod
    def _feed(state, tool, status, text):
        state.messages.append({"role": "user", "content": protocol.result_block(tool, status, text) + "\n\n" + protocol.FOLLOW_UP})
