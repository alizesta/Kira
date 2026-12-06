"""Bridge from the ToolAgent turn into HarnessRuntime: the only chat execution path."""
from __future__ import annotations

import re

from ..tools import protocol
from .provenance import SourceLog
from .contracts.risk import risk_label
from .contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from .contracts.run import RunInput, RunStatus as S
from .gateway import ModelGateway
from .runtime import HarnessRuntime
from .verifiers import file_verifiers


_URL = re.compile(r"https?://[^\s<>\"')\]]+")


def _character_of(agent) -> str:
    """Chat sessions are keyed by their owning character; the active tab is only the fallback for ownerless turns."""
    owner = str(agent._turn_session_id or "")
    if owner:
        return owner
    from ..services.character_service import CharacterProfileService
    return str(CharacterProfileService().active_id(agent.settings) or "kira")


class _Capabilities:
    """ToolRegistry view that keeps ToolAgent's web lock, cancellation scope and result log."""

    def __init__(self, agent):
        self.agent, self.access, self.results = agent, agent.registry.access, []
        self.sources = SourceLog("", str(getattr(agent, "_turn_session_id", "") or "kira"))      # research evidence of this turn, per character (HNS-130)
        self.tainted = False                                   # outlives the turn: a resumed Run still carries what it read

    def execute(self, name, args, confirmed=False):
        if self.tainted:
            self.access.mark_tainted()
        result = (self.agent.registry.execute(name, args, confirmed=True) if confirmed
                  else self.agent._execute_guarded(name, args))
        self.tainted = self.tainted or bool(getattr(self.access, "tainted", False))
        self.results.append(result)
        if "web" in (getattr(getattr(self.agent.registry, "get", lambda _n: None)(name), "categories", ()) or ()):
            for url in _URL.findall(str(result.text or ""))[:20]:
                self.sources.add(len(self.results), url.rstrip(".,)"))
        return result


class ChatHarnessTurn:
    def __init__(self, agent, router, messages, system_prompt, temperature, plan, on_event, on_chunk=None):
        self.history = list(messages)
        prompt = system_prompt + "\n\n" + agent.tools_block(plan, last_round=False)
        self.capabilities = _Capabilities(agent)

        self.gateway = model = ModelGateway(router, prompt, temperature, self.history, on_event, on_chunk)
        model.character_id = _character_of(agent)
        triage = bool(getattr(plan, "index_only", False))
        if not triage and callable(getattr(router, "chat_with_tools", None)):
            categories = agent._schema_categories(plan)
            model.schemas = lambda: agent.registry.schemas_for_selected_categories(categories)
            model.native_prompt = system_prompt + "\n\n" + (agent.native_block(plan) if getattr(plan, "direct", False)
                                                              else agent.tools_block(plan, last_round=False))
        full_catalog = set(protocol.ALL_CATEGORIES) - {"mcp", "agents"}
        escalate_on = () if full_catalog.issubset(agent._schema_categories(plan)) else (protocol.USE_TOOLS,)
        self.runtime = HarnessRuntime(model, self.capabilities, max_turns=agent.max_rounds() + 1, verifiers=file_verifiers(agent.policy),
                                      store=getattr(getattr(agent, "_harness_store", None), "runs", None),
                                      triage=triage, escalate_on=escalate_on)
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
