"""Non-visual composition of background work and proactive suggestions (HNS-182/183).

The existing initiative timer calls ``pulse()``; the UI paints what it returns and routes the owner's choices to
``accept`` / ``dismiss``. Everything is opt-in and fails closed: background work needs a literal JSON
``background_tasks: true`` and a suggestion kind needs to be listed in ``proactive_consent``.
"""
from __future__ import annotations

import logging
import time
import uuid

from ..harness.background import BackgroundQueue, Job
from ..harness.proactive import KINDS, ProactiveAdvisor

_log = logging.getLogger(__name__)
ENABLED_KEY = "background_tasks"
CONSENT_KEY = "proactive_consent"


class _LazyRuntime:
    """The HarnessRuntime (and with it the model route) is only built when the first job really starts."""

    def __init__(self, factory):
        self._factory, self._runtime = factory, None

    def _get(self):
        if self._runtime is None:
            self._runtime = self._factory()
        return self._runtime

    def submit(self, *a, **k):
        return self._get().submit(*a, **k)

    def resume(self, *a, **k):
        return self._get().resume(*a, **k)

    def cancel(self, *a, **k):
        return self._get().cancel(*a, **k)


class BackgroundApplicationService:
    def __init__(self, settings, runtime_factory, notify, *, signal_sources=(), character_id: str = "kira",
                 clock=time.time, is_quiet=None):
        self._settings, self._sources, self.character_id = settings, tuple(signal_sources), character_id
        self.queue = BackgroundQueue(_LazyRuntime(runtime_factory), notify, is_quiet=is_quiet, clock=clock)
        self.advisor = ProactiveAdvisor(self._consent, character_id=character_id, is_quiet=is_quiet, clock=clock)
        self._clock = clock

    # ---- opt-in ---------------------------------------------------------
    def _values(self) -> dict:
        data = self._settings() if callable(self._settings) else self._settings
        return data if isinstance(data, dict) else {}

    def enabled(self) -> bool:
        return self._values().get(ENABLED_KEY) is True          # corrupt or missing values fail closed

    def _consent(self) -> list[str]:
        if not self.enabled():
            return []
        raw = self._values().get(CONSENT_KEY)
        return [k for k in raw if k in KINDS] if isinstance(raw, list) else []

    # ---- called by the owner / the timer -------------------------------------
    def pulse(self, now: float | None = None) -> list:
        """One timer beat: advance background work, then return new suggestions for the UI to show."""
        if not self.enabled():
            return []
        now = self._clock() if now is None else now
        try:
            self.queue.tick(now)
        except Exception:                                        # noqa: BLE001 - optional feature never interrupts chat
            _log.exception("Background tick failed")
        signals = []
        for source in self._sources:
            try:
                signals.extend(source(now) or ())
            except Exception:                                    # noqa: BLE001
                _log.exception("Proactive signal source failed")
        try:
            return self.advisor.propose(signals, now)
        except Exception:                                        # noqa: BLE001
            _log.exception("Proactive advisor failed")
            return []

    def schedule(self, text: str, not_before: float = 0.0, job_id: str = "") -> bool:
        if not self.enabled():
            return False
        return self.queue.add(Job(job_id or uuid.uuid4().hex[:12], self.character_id, text, not_before))

    def accept(self, sid: str) -> bool:
        """Owner said yes to a suggestion; with an action it becomes a background Job."""
        if not self.enabled():
            return False
        return self.advisor.accept(sid, self.queue) is not None

    def dismiss(self, sid: str) -> None:
        self.advisor.dismiss(sid, self._clock())

    def pending_approval(self):
        """The paused background RunState waiting for the owner, if any (resume through the normal approval path)."""
        state = self.queue.active_state
        return state if state is not None and state.run.status.value == "paused" else None

    def stop_all(self) -> None:
        """Global stop (Ctrl+Shift+X): drop queued jobs and cancel the active background Run."""
        self.queue.cancel_all()
