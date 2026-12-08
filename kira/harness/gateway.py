"""ModelGateway (HNS-052/174): every Harness inference goes through the existing HybridRouter. No second router."""
from __future__ import annotations

import time

from ..request_trace import current_request_id, trace
from .model_request import ModelRequest
from ..tools import protocol

MAX_REPLY_CHARS = 200_000                 # a runaway stream ends the run instead of filling memory (HNS-054)


class ModelGateway:
    def __init__(self, router, system_prompt: str, temperature, history=(), on_event=None, on_chunk=None):
        self.on_chunk, self.streamed = on_chunk, ""
        self.router, self.system_prompt, self.temperature = router, system_prompt, temperature
        self.history, self.on_event, self.response = list(history), on_event, {}
        self._closed = False
        self.outcome = ""                                      # one terminal outcome per model call (HNS-054)
        self.character_id, self.profile = "kira", "chat"
        self.schemas = self.native_prompt = None                # set by the chat bridge when native calling may be used

    def request(self, run_messages, tools=()) -> ModelRequest:
        """The provider-neutral request every model call is validated through (HNS-053)."""
        return ModelRequest(current_request_id() or "run", str(self.character_id or "kira"), self.profile,
                            tuple(self.history) + tuple(run_messages[1:]), tuple(tools))

    def _emit(self, piece):
        if self._closed:                                       # a provider callback after the end is dropped
            return
        self.streamed += piece
        if self.on_chunk:
            self.on_chunk(piece)

    def __call__(self, run_messages) -> str:
        started = time.monotonic()
        gate = protocol.ToolGate(self._emit)                    # tool blocks are swallowed, text streams
        self.streamed, self._closed, received, self.outcome = "", False, 0, ""

        def feed(piece):
            nonlocal received
            if self._closed:
                return
            received += len(piece)
            if received > MAX_REPLY_CHARS:
                raise RuntimeError("پاسخ مدل از سقف مجاز بزرگ‌تر شد")
            gate.feed(piece)

        self.request(run_messages)
        self.response = self._chat(self.history + list(run_messages[1:]), feed)
        gate.finish()
        self._closed = True
        if received > MAX_REPLY_CHARS:                          # the router may have swallowed the error
            self.outcome = "overflow"
            raise RuntimeError("پاسخ مدل از سقف مجاز بزرگ‌تر شد")
        trace("model_turn", ms=int((time.monotonic() - started) * 1000))
        if self.response.get("interrupted"):
            self.outcome = "interrupted"
            raise RuntimeError("ارتباط با مدل قطع شد")
        self.outcome = "completed"
        return gate.raw if gate.is_call else gate.visible

    def _chat(self, messages, on_chunk):
        """The only place a streamed model call leaves the Harness (HNS-056)."""
        return self.router.chat_stream(messages, self.system_prompt, self.temperature, on_chunk=on_chunk, on_event=self.on_event)

    def native_turn(self, run_messages):
        """Native function calling (HNS-065): {"text", "tool_calls"}, or None when no route supports it (text protocol follows)."""
        if self.schemas is None or not callable(getattr(self.router, "chat_with_tools", None)):
            return None
        started = time.monotonic()
        self.request(run_messages)
        try:
            result = self.router.chat_with_tools(self.history + list(run_messages[1:]), self.native_prompt or self.system_prompt,
                                                 self.temperature, self.schemas(), on_event=self.on_event)
        finally:
            trace("model_turn", ms=int((time.monotonic() - started) * 1000), tool_calling=True)
        if result is None:
            return None
        self.response = result
        if result.get("interrupted"):
            raise RuntimeError("ارتباط با مدل قطع شد")
        if not result.get("tool_calls") and str(result.get("text") or "").strip():
            self._closed = False
            self.streamed = ""
            self._emit(str(result["text"]))
        return result


def complete(router, messages, system_prompt, temperature=0.2, scope=None) -> dict:
    """One bounded model call for profiles that parse the reply themselves (Kode, HNS-114): same gateway call site,
    size cap and trace as chat turns; `scope` is the router's role_scope context manager, if any."""
    import contextlib
    started, received = time.monotonic(), 0

    def count(piece):
        nonlocal received
        received += len(piece)
        if received > MAX_REPLY_CHARS:
            raise RuntimeError("پاسخ مدل از سقف مجاز بزرگ‌تر شد")
    with (scope or contextlib.nullcontext()):
        result = ModelGateway(router, system_prompt, temperature)._chat(list(messages), count)
    trace("model_turn", ms=int((time.monotonic() - started) * 1000), profile="coding")
    return result
