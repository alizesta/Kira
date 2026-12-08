"""Application boundary for the post-response Reflection lifecycle."""
from __future__ import annotations
from typing import Any
from ..core.interfaces.brain import ReflectionService

class ReflectionApplicationService(ReflectionService):
    """Owns post-response review and optional bounded background reflection."""
    def __init__(self, engine: Any = None) -> None:
        if engine is None:
            from .. import brain as engine
        self._engine = engine
    def after_turn(self, router: Any, settings: Any, decision: Any, user_text: str, reply: str, tools: Any = None, mode_name: str | None = None, tool_expected: bool = False, *, character_id: str | None = None) -> dict:
        info = self._engine.after_turn(router, settings, decision, user_text, reply, tools, mode_name, tool_expected, character_id=character_id)
        self._mirror_to_rust_self_model(reply, tools, mode_name, tool_expected, character_id, info)
        return info
    def _mirror_to_rust_self_model(self, reply: Any, tools: Any, mode_name: str | None, tool_expected: bool, character_id: str | None, info: Any) -> None:
        """Opt-in diagnostic mirror (KR-05/06). Python's result is returned unchanged; any failure is swallowed."""
        try:
            if not character_id:
                return
            signature = info.get("hint") if isinstance(info, dict) else None
            if not tools and not signature:
                return
            hint = None
            if signature:
                for found, text in self._engine.check_reply(reply, tools, mode_name, tool_expected, character_id=character_id):
                    if found == signature:
                        hint = {"signature": found, "text": text}
                        break
            from ..emotion.rust_self_model_observer import observe_finished_turn
            observe_finished_turn(character_id, tools, hint)
        except Exception:  # noqa: BLE001 - shadow only; never affects the reply lifecycle
            import logging
            logging.getLogger(__name__).warning("Rust self-model mirror failed; Python result unchanged", exc_info=True)
