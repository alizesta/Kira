"""Bridge from the ToolAgent turn into HarnessRuntime: the only chat execution path."""
from __future__ import annotations

import json
import re
from types import SimpleNamespace

from ..tools import protocol
from .contracts.result import outcome_of
from .provenance import SourceLog
from .ui_contract import LABELS, to_ui
from .contracts.risk import risk_label
from .contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from .contracts.run import RunInput, RunStatus as S
from .gateway import ModelGateway
from .native_runtime import RustHarnessRuntime as HarnessRuntime
from .verifiers import file_verifiers


_URL = re.compile(r"https?://[^\s<>\"')\]]+")


def _character_of(agent) -> str:
    """Chat sessions are keyed by their owning character; the active tab is only the fallback for ownerless turns."""
    owner = str(agent._turn_session_id or "")
    if owner:
        return owner
    from ..services.character_service import CharacterProfileService
    return str(CharacterProfileService().active_id(agent.settings) or "kira")



class _RustModelPort:
    """Shape the existing ModelGateway into the PyO3 ModelPort protocol."""

    def __init__(self, gateway, *, triage: bool = False):
        self.gateway, self.triage = gateway, bool(triage)

    def turn(self, messages):
        from .tool_calls import decode_calls

        native = None if self.triage else self.gateway.native_turn(messages)
        if native is not None:
            text = str(native.get("text") or "")
            native_calls = native.get("tool_calls") or []
            if not text.strip() and not native_calls:
                raise RuntimeError("مدل در پاسخ Native Function Calling نه متن برگرداند و نه فراخوانی ابزار.")
            calls, errors = decode_calls(None, native_calls)
            is_native = True
        else:
            text = str(self.gateway(messages) or "")
            calls, errors = decode_calls(text, None)
            is_native = False

        return {
            "text": text,
            "calls": [
                {
                    "tool": call.tool,
                    "args_json": json.dumps(call.args, ensure_ascii=False, separators=(",", ":")),
                }
                for call in calls
            ],
            "errors": list(errors),
            "native": is_native,
        }


class _RustActionPort:
    """Translate the Rust ActionPort wire protocol to the existing guarded ToolRegistry."""

    def __init__(self, capabilities: _Capabilities, verifiers=None):
        self.capabilities = capabilities
        self.verifiers = dict(verifiers or {})
        self._done = set()

    def execute(self, name: str, args_json: str, confirmed: bool = False):
        from .access_tiers import EXCLUDED, tier_of
        from .contracts.result import Outcome, outcome_of
        from ..tools.registry import DENIED, NEEDS_CONFIRM, OK, ToolResult

        args = json.loads(args_json)
        if not isinstance(args, dict):
            raise ValueError("tool arguments must be a JSON object")
        key = json.dumps([name, args], sort_keys=True, ensure_ascii=False, default=str)
        tool = self.capabilities.get(name)
        if tool is not None and tier_of(tool) == EXCLUDED:
            result = ToolResult(name, DENIED, "این کار (رمز عبور/بانکی) هرگز خودکار انجام نمی‌شود.", args)
        elif tool is not None and tool.level >= 3 and key in self._done:
            result = ToolResult(name, DENIED, "این عملیات حساس در همین اجرا قبلاً انجام شده و دوباره اجرا نشد.", args)
        else:
            result = self.capabilities.execute(name, args, confirmed=confirmed)
        outcome = outcome_of(result)
        if outcome == Outcome.UNCERTAIN or result.status in ("unknown_outcome", "uncertain"):
            return {
                "status": "unknown_outcome",
                "text": str(result.text or "نتیجهٔ عملیات نامشخص است."),
                "summary": str(result.summary or ""),
                "ok": False,
            }
        if result.status == NEEDS_CONFIRM:
            return {
                "status": NEEDS_CONFIRM,
                "text": str(result.text or ""),
                "summary": str(result.summary or ""),
                "ok": False,
            }
        if result.status == OK and tool is not None and tool.level >= 3:
            self._done.add(key)
        return {
            "status": str(result.status),
            "text": str(result.text or ""),
            "summary": str(result.summary or ""),
            "ok": bool(result.ok),
        }

    def verify(self, name: str, args_json: str, text: str):
        result = self.capabilities.results[-1] if self.capabilities.results else None
        if result is None or result.tool != name or result.status != "ok":
            return None
        check = self.verifiers.get(name)
        if check is None:
            return None
        try:
            return bool(check(result.args, result))
        except Exception:  # noqa: BLE001 - unverifiable is not a success
            return False

    def capability(self, name: str) -> str:
        # Keep the exact existing contract digest so pre-migration approval tickets remain verifiable.
        from .runtime import _capability
        return _capability(self.capabilities.agent.registry, name)

    @staticmethod
    def redact(text: str) -> str:
        from ..tools.registry import redact_secrets
        return redact_secrets(text)

    def direct_result_output(self, name: str, args_json: str, status: str, text: str):
        from ..tools.fast_commands import is_direct_result_tool
        from .contracts.result import Outcome, describe

        if not is_direct_result_tool(name) or not self.capabilities.results:
            return None
        result = self.capabilities.results[-1]
        if result.tool != name or result.status != status or outcome_of(result) != Outcome.SUCCESS:
            return None
        return describe(result)


class _Capabilities:
    """ToolRegistry view that keeps ToolAgent's web lock, cancellation scope and result log."""

    def __init__(self, agent, on_tool=None):
        self.on_tool = on_tool
        self.agent, self.access, self.results = agent, agent.registry.access, []
        self.sources = SourceLog("", str(getattr(agent, "_turn_session_id", "") or "kira"))      # research evidence of this turn, per character (HNS-130)
        self.tainted = False                                   # outlives the turn: a resumed Run still carries what it read

    def get(self, name):
        return self.agent.registry.get(name)

    def execute(self, name, args, confirmed=False):
        if self.tainted:
            self.access.mark_tainted()
        from ..tools.agent import TOOL_LABELS
        label = TOOL_LABELS.get(name, name)
        if self.on_tool:                                       # the UI shows which tool runs (same events the old loop sent)
            self.on_tool({"phase": "tool_start", "tool": name, "label": label})
        result = (self.agent.registry.execute(name, args, confirmed=True) if confirmed
                  else self.agent._execute_guarded(name, args))
        self.tainted = self.tainted or bool(getattr(self.access, "tainted", False))
        self.results.append(result)
        log = getattr(self.agent, "activity", None)
        if log is not None:                                    # what Kira did, for the activity view (HNS-177)
            log.record("tool", name, outcome_of(result).value)
        if self.on_tool:
            self.on_tool({"phase": "tool_done", "tool": name, "label": label, "status": result.status, "outcome": outcome_of(result).value, "ms": result.ms})
        if "web" in (getattr(getattr(self.agent.registry, "get", lambda _n: None)(name), "categories", ()) or ()):
            for url in _URL.findall(str(result.text or ""))[:20]:
                self.sources.add(len(self.results), url.rstrip(".,)"))
        return result


def _scope_names(agent, plan):
    """The capabilities this turn's profile exposes; the Dispatcher enforces the same list at execution (HNS-073).
    Cached per character/session (HNS-051); failures are never cached and still fail closed."""
    if not plan.categories:
        return None
    cats = tuple(sorted(plan.categories))
    cache = getattr(agent, "_ctx_cache", None)
    if cache is None:
        from .context_cache import ScopedCache
        cache = agent._ctx_cache = ScopedCache(ttl=60.0)
    try:
        char = _character_of(agent)
    except Exception:                                      # noqa: BLE001 - no identity, no cache; compute fresh
        char = ""
    sess = str(getattr(agent, "_turn_session_id", None) or "default")
    hit = cache.get(char, sess, "", "scope:" + ",".join(cats)) if char else None
    if hit is not None:
        return list(hit)
    try:
        names = [t.name for t in agent.registry.for_selected_categories(set(cats))]
    except Exception:                                      # noqa: BLE001 - fail closed: an unknown scope exposes no tool at all
        return []
    if char:
        cache.put(char, sess, "", "scope:" + ",".join(cats), tuple(names))
    return names


def background_runtime(agent, router, system_prompt: str, *, max_turns: int = 4):
    """Runtime for background/scheduled Runs: same Dispatcher and stores as chat, but only tools in the owner's
    free tier are in scope (anything needing approval is simply not reachable from the background)."""
    from .access_tiers import FREE, tier_of
    prompt = system_prompt + "\n\n" + agent.tools_block(None, last_round=False)
    free = [t.name for t in agent.registry.for_selected_categories(set(protocol.ALL_CATEGORIES) - {"mcp", "agents"}) if tier_of(t) == FREE]
    model = ModelGateway(router, prompt, 0.3, [], None, None)
    model.character_id = _character_of(agent)
    return HarnessRuntime(model, _Capabilities(agent, None), max_turns=max_turns, verifiers=file_verifiers(agent.policy),
                          store=getattr(getattr(agent, "_harness_store", None), "runs", None), allowed=free)


class ChatHarnessTurn:
    def __init__(self, agent, router, messages, system_prompt, temperature, plan, on_event, on_chunk=None, on_tool=None):
        self.history = list(messages)
        prompt = system_prompt + "\n\n" + agent.tools_block(plan, last_round=False)
        self.capabilities = _Capabilities(agent, on_tool)

        self.gateway = model = ModelGateway(router, prompt, temperature, self.history, on_event, on_chunk)
        model.character_id = _character_of(agent)
        triage = bool(getattr(plan, "index_only", False))
        if not triage and callable(getattr(router, "chat_with_tools", None)):
            categories = agent._schema_categories(plan)
            model.schemas = lambda: agent.registry.schemas_for_selected_categories(categories)
            model.native_prompt = system_prompt + "\n\n" + (agent.native_block(plan) if getattr(plan, "direct", False)
                                                              else agent.tools_block(plan, last_round=False))
        full_catalog = set(protocol.ALL_CATEGORIES) - {"mcp", "agents"}
        full = full_catalog.issubset(agent._schema_categories(plan))
        escalate_on = () if full else (protocol.USE_TOOLS,)
        scope = None if full or triage else _scope_names(agent, plan)
        self.runtime = HarnessRuntime(model, self.capabilities, max_turns=agent.max_rounds() + 1, verifiers=file_verifiers(agent.policy),
                                      store=getattr(getattr(agent, "_harness_store", None), "runs", None),
                                      triage=triage, escalate_on=escalate_on, allowed=scope)
        if on_tool:                                            # one status contract for the UI (HNS-126/140)
            def announce(run_id, sequence, status):
                if str(status).upper() not in LABELS:
                    return                                     # internal steps are not shown
                ui = to_ui(SimpleNamespace(run_id=run_id, status=status))
                on_tool({"phase": "run_status", "label": ui.label, "terminal": ui.terminal, "needs_approval": ui.needs_approval})
            self.runtime.subscribe(announce)
        session = SessionId(str(agent._turn_session_id or "default"))
        text = str(self.history[-1].get("content") or "") if self.history else ""
        self.run_input = RunInput(CharacterId(_character_of(agent)), session, ConversationId(session.value), ProfileId("chat"), text)

    def start(self, cancel_event):
        return self.runtime.submit(self.run_input, cancel=cancel_event)

    def resume(self, state):
        """Approved continuation. The first turn's UI callbacks are dead by now; the reply is returned instead of streamed."""
        self.gateway.on_chunk = self.gateway.on_event = None
        return self.runtime.resume(state, True)

    def text(self, state) -> str:
        if state.run.status == S.COMPLETED:
            return state.output
        if state.run.status == S.PAUSED:
            risk = risk_label(self.capabilities.agent.registry, state.pending["tool"])
            head = f"⏸ [{risk}] " if risk else "⏸ "
            return f"{head}{state.pending['summary']}\n\n(برای انجام همین کار «تأیید» بنویس؛ برای انصراف «لغو».)"
        if state.run.status == S.CANCELLED:
            return "باشه، لغو شد."
        done = "\n".join(f"[{r.tool}: {r.status}] {r.text[:300]}" for r in self.capabilities.results if r.status != "needs_confirmation")
        return f"⚠️ کار کامل نشد ({state.error}).\n{done}".strip()
