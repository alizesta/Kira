"""ModelGateway (HNS-052/174): every Harness inference goes through the existing HybridRouter. No second router."""
from __future__ import annotations

import time

from ..request_trace import trace
from ..tools import protocol

MAX_REPLY_CHARS = 200_000                 # a runaway stream ends the run instead of filling memory (HNS-054)


class ModelGateway:
    def __init__(self, router, system_prompt: str, temperature, history=(), on_event=None, on_chunk=None):
        self.on_chunk, self.streamed = on_chunk, ""
        self.router, self.system_prompt, self.temperature = router, system_prompt, temperature
        self.history, self.on_event, self.response = list(history), on_event, {}
        self._closed = False

    def _emit(self, piece):
        if self._closed:                                       # a provider callback after the end is dropped
            return
        self.streamed += piece
        if self.on_chunk:
            self.on_chunk(piece)

    def __call__(self, run_messages) -> str:
        started = time.monotonic()
        gate = protocol.ToolGate(self._emit)                    # tool blocks are swallowed, text streams
        self.streamed, self._closed, received = "", False, 0

        def feed(piece):
            nonlocal received
            if self._closed:
                return
            received += len(piece)
            if received > MAX_REPLY_CHARS:
                raise RuntimeError("پاسخ مدل از سقف مجاز بزرگ‌تر شد")
            gate.feed(piece)

        self.response = self.router.chat_stream(self.history + list(run_messages[1:]), self.system_prompt,
                                                self.temperature, on_chunk=feed, on_event=self.on_event)
        gate.finish()
        self._closed = True
        if received > MAX_REPLY_CHARS:                          # the router may have swallowed the error
            raise RuntimeError("پاسخ مدل از سقف مجاز بزرگ‌تر شد")
        trace("model_turn", ms=int((time.monotonic() - started) * 1000))
        if self.response.get("interrupted"):
            raise RuntimeError("ارتباط با مدل قطع شد")
        return gate.raw if gate.is_call else gate.visible

    def chat_with_tools(self, run_messages, tools) -> dict:
        """Native function calling path (HNS-065). Delegates to router's chat_with_tools."""
        started = time.monotonic()
        self._closed = False
        self.streamed = ""
        try:
            result = self.router.chat_with_tools(
                messages=list(run_messages[1:]),
                system_prompt=self.system_prompt,
                temperature=self.temperature,
                tools=tools,
                on_event=self.on_event,
            )
        except Exception as exc:
            if "interrupted" in str(exc):
                raise RuntimeError("ارتباط با مدل قطع شد")
            raise
        finally:
            self._closed = True
            trace("model_turn", ms=int((time.monotonic() - started) * 1000), tool_calling=True)
        if isinstance(result, dict) and result.get("interrupted"):
            raise RuntimeError("ارتباط با مدل قطع شد")
        return result
