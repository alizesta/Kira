"""Opt-in bridge from the existing ToolAgent turn into HarnessRuntime (KIRA_HARNESS=1). Temporary until cutover."""
from __future__ import annotations

import os

from ..tools import protocol
from .contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from .contracts.run import RunInput, RunStatus as S
from .runtime import HarnessRuntime


def enabled() -> bool:
    return os.environ.get("KIRA_HARNESS", "").strip() == "1"


class _Capabilities:
    """ToolRegistry view that keeps ToolAgent's web lock, cancellation scope and result log."""

    def __init__(self, agent):
        self.agent, self.access, self.results = agent, agent.registry.access, []

    def execute(self, name, args, confirmed=False):
        result = (self.agent.registry.execute(name, args, confirmed=True) if confirmed
                  else self.agent._execute_guarded(name, args))
        self.results.append(result)
        return result


class ChatHarnessTurn:
    def __init__(self, agent, router, messages, system_prompt, temperature, plan, on_event):
        self.history = list(messages)
        prompt = system_prompt + "\n\n" + agent.tools_block(plan, last_round=False)
        self.response = {}
        self.capabilities = _Capabilities(agent)

        def model(run_messages):
            gate = protocol.ToolGate(lambda _piece: None)      # no incremental streaming yet
            self.response = router.chat_stream(self.history + run_messages[1:], prompt, temperature,
                                               on_chunk=gate.feed, on_event=on_event)
            gate.finish()
            if self.response.get("interrupted"):
                raise RuntimeError("ارتباط با مدل قطع شد")
            return gate.raw if gate.is_call else gate.visible

        self.runtime = HarnessRuntime(model, self.capabilities, max_turns=agent.max_rounds() + 1)
        session = SessionId(str(agent._turn_session_id or "default"))
        text = str(self.history[-1].get("content") or "") if self.history else ""
        self.run_input = RunInput(CharacterId("active"), session, ConversationId(session.value), ProfileId("chat"), text)

    def start(self, cancel_event):
        return self.runtime.submit(self.run_input, cancel=cancel_event)

    def text(self, state) -> str:
        if state.run.status == S.COMPLETED:
            return state.output
        if state.run.status == S.PAUSED:
            return f"⏸ {state.pending['summary']}\n\n(برای انجام همین کار «تأیید» بنویس؛ برای انصراف «لغو».)"
        if state.run.status == S.CANCELLED:
            return "باشه، لغو شد."
        done = "\n".join(f"[{r.tool}: {r.status}] {r.text[:300]}" for r in self.capabilities.results)
        return f"⚠️ کار کامل نشد ({state.error}).\n{done}".strip()
