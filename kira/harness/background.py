"""Background and scheduled work admitted into the one HarnessRuntime (HNS-182).

This is a queue plus a caller-driven ``tick``; it owns no thread or timer, so
the existing triggers (initiative timer, UI) decide when to call it and there is
no second scheduler. Policy is unchanged: a background Run that needs approval
pauses and waits for the owner, and nothing here grants anything.
"""
from __future__ import annotations

import time
from collections import deque
from dataclasses import dataclass

from .contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from .contracts.run import RunInput, RunStatus as S
from .lifecycle.state_machine import TERMINAL

PROFILE = "background"
NEEDS_APPROVAL = "needs_approval"
REJECTED = "rejected"


@dataclass(frozen=True)
class Job:
    job_id: str
    character_id: str
    text: str
    not_before: float = 0.0


def _default_is_quiet(now: float) -> bool:
    from ..character.initiative import InitiativeEngine      # the one quiet-hours rule (22:00-09:00 local)
    return InitiativeEngine.is_quiet_hour(now)


class BackgroundQueue:
    """FIFO of due jobs; at most one background Run is active, so one writer at a time."""

    def __init__(self, runtime, notify, *, is_quiet=None, max_queued: int = 20, clock=time.time):
        if max_queued < 1:
            raise ValueError("max_queued must be positive")
        self.runtime, self.notify, self.max_queued, self.clock = runtime, notify, max_queued, clock
        self._is_quiet = is_quiet or _default_is_quiet
        self._queue: deque[Job] = deque()
        self._ids: set[str] = set()
        self._active: tuple[Job, object] | None = None
        self._told_paused = False
        self.last_notify_error = ""

    def add(self, job: Job) -> bool:
        """False when the job is empty, a duplicate, or the queue is full."""
        if not str(job.job_id or "").strip() or not str(job.text or "").strip() or not str(job.character_id or "").strip():
            return False
        if job.job_id in self._ids or len(self._queue) >= self.max_queued:
            return False
        self._ids.add(job.job_id)
        self._queue.append(job)
        return True

    @property
    def active_state(self):
        """The running or approval-paused RunState, for the normal approval path to resume."""
        return self._active[1] if self._active else None

    @property
    def queued(self) -> int:
        return len(self._queue)

    def tick(self, now: float | None = None) -> list[str]:
        """Report finished work, then start the next due job. Returns the job ids started."""
        now = self.clock() if now is None else now
        if self._is_quiet(now):                             # quiet hours: no new work and no notifications
            return []
        self._settle()
        started: list[str] = []
        if self._active is None:
            job = next((j for j in self._queue if j.not_before <= now), None)
            if job is not None:
                self._queue.remove(job)
                self._start(job)
                started.append(job.job_id)
        return started

    def cancel_all(self) -> None:
        """Global stop: drop everything queued and cancel the active Run."""
        for job in self._queue:
            self._ids.discard(job.job_id)
        self._queue.clear()
        if self._active is not None:
            job, state = self._active
            self.runtime.cancel(state)
            self._settle()

    # ------------------------------------------------------------ internals
    def _start(self, job: Job) -> None:
        session = SessionId(f"bg:{job.job_id}")
        run_input = RunInput(CharacterId(job.character_id), session, ConversationId(session.value),
                             ProfileId(PROFILE), job.text)
        try:
            state = self.runtime.submit(run_input)
        except Exception as exc:                            # noqa: BLE001 - admission refused; the job is dropped, not retried
            self._ids.discard(job.job_id)
            self._tell(job, None, f"{REJECTED}: {type(exc).__name__}: {exc}")
            return
        self._active, self._told_paused = (job, state), False
        self._settle()

    def _settle(self) -> None:
        if self._active is None:
            return
        job, state = self._active
        status = state.run.status
        if status in TERMINAL:
            self._active = None
            self._ids.discard(job.job_id)
            self._tell(job, state, status.value)
        elif status == S.PAUSED and not self._told_paused:
            self._told_paused = True
            self._tell(job, state, NEEDS_APPROVAL)

    def _tell(self, job, state, event: str) -> None:
        try:
            self.notify(job, state, event)
        except Exception as exc:                            # noqa: BLE001 - a broken notifier must not stall the queue
            self.last_notify_error = f"{type(exc).__name__}: {exc}"
