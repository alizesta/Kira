"""Consent-based proactive suggestions (HNS-183). A suggestion is only text until the owner accepts it; accepting
queues a normal background Job (read-only unattended, approvals for the rest). Nothing here acts or notifies by itself.

Signals come from perception, memory and schedule producers; this module only decides whether one may surface:
the kind must be opted in (default: none), not in quiet hours, not repeated inside its cooldown, not past the daily cap.
A signal the owner asked for explicitly (`owner=True`, e.g. a reminder the owner set) needs no kind consent and does not
count toward the daily cap, but still waits out quiet hours and its cooldown.
"""
from __future__ import annotations

import time
from dataclasses import dataclass

from .background import Job

KINDS = ("perception", "memory", "schedule")
COOLDOWN = 3600.0                    # same signal key: at most once an hour
DISMISS_COOLDOWN = 7 * 86400.0       # an answered (accepted or dismissed) key stays quiet for a week
MAX_PER_DAY = 5
TEXT_LIMIT = 200


@dataclass(frozen=True)
class Signal:
    kind: str
    key: str                         # stable id of the situation, used for cooldown
    text: str                        # what Kira would say
    action: str = ""                 # optional background task to run if the owner accepts
    due: float = 0.0                 # schedule signals surface only once due
    owner: bool = False              # the owner asked for exactly this (a reminder they set)


@dataclass(frozen=True)
class Suggestion:
    sid: str
    kind: str
    key: str
    text: str
    action: str = ""


def _default_is_quiet(now: float) -> bool:
    from ..character.initiative import InitiativeEngine
    return InitiativeEngine.is_quiet_hour(now)


class ProactiveAdvisor:
    def __init__(self, consent, *, character_id: str = "kira", is_quiet=None, clock=time.time, max_per_day: int = MAX_PER_DAY):
        self.consent, self.character_id, self.clock, self.max_per_day = consent, character_id, clock, max_per_day
        self._is_quiet = is_quiet or _default_is_quiet
        self._pending: dict[str, Suggestion] = {}
        self._quiet_until: dict[str, float] = {}             # key -> earliest next surfacing
        self._shown: list[float] = []
        self._n = 0

    def propose(self, signals, now: float | None = None) -> list[Suggestion]:
        now = self.clock() if now is None else now
        if self._is_quiet(now):
            return []
        allowed = {str(k) for k in (self.consent() or ()) if k in KINDS}
        self._shown = [t for t in self._shown if now - t < 86400]
        out: list[Suggestion] = []
        for s in signals:
            text = " ".join(str(s.text or "").split())[:TEXT_LIMIT]
            owner = bool(getattr(s, "owner", False))
            if (not owner and s.kind not in allowed) or not text or not str(s.key or "").strip() or s.due > now:
                continue
            if self._quiet_until.get(s.key, 0.0) > now or (not owner and len(self._shown) >= self.max_per_day):
                continue
            self._n += 1
            item = Suggestion(f"s{self._n}", s.kind, s.key, text, " ".join(str(s.action or "").split()))
            self._pending[item.sid] = item
            self._quiet_until[s.key] = now + COOLDOWN
            if not owner:
                self._shown.append(now)
            out.append(item)
        return out

    def accept(self, sid: str, queue=None) -> Job | None:
        """The owner said yes. With an action, the Job is queued (queue.add) and returned; None if unknown or no action.
        An answered suggestion is not offered again for a week, whether or not it had an action."""
        item = self._pending.pop(sid, None)
        if item is None:
            return None
        self._quiet_until[item.key] = self.clock() + DISMISS_COOLDOWN
        if not item.action:
            return None
        job = Job(f"proactive:{item.sid}", self.character_id, item.action)
        if queue is not None and not queue.add(job):
            return None
        return job

    def dismiss(self, sid: str, now: float | None = None) -> None:
        item = self._pending.pop(sid, None)
        if item is not None:
            self._quiet_until[item.key] = (self.clock() if now is None else now) + DISMISS_COOLDOWN
