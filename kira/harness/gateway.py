"""ModelGateway (HNS-052/174): every Harness inference goes through the existing HybridRouter. No second router."""
from __future__ import annotations

import time

from ..request_trace import trace
from ..tools import protocol


class ModelGateway:
    def __init__(self, router, system_prompt: str, temperature, history=(), on_event=None, on_chunk=None):
        self.on_chunk, self.streamed = on_chunk, ""
        self.router, self.system_prompt, self.temperature = router, system_prompt, temperature
        self.history, self.on_event, self.response = list(history), on_event, {}

    def _emit(self, piece):
        self.streamed += piece
        if self.on_chunk:
            self.on_chunk(piece)

    def __call__(self, run_messages) -> str:
        started = time.monotonic()
        gate = protocol.ToolGate(self._emit)                    # tool blocks are swallowed, text streams
        self.streamed = ""
        self.response = self.router.chat_stream(self.history + list(run_messages[1:]), self.system_prompt,
                                                self.temperature, on_chunk=gate.feed, on_event=self.on_event)
        gate.finish()
        trace("model_turn", ms=int((time.monotonic() - started) * 1000))
        if self.response.get("interrupted"):
            raise RuntimeError("ارتباط با مدل قطع شد")
        return gate.raw if gate.is_call else gate.visible
