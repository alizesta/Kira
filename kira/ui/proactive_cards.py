"""Qt-free glue between proactive suggestions and the chat view (HNS-183).

The worker thread produces suggestions and applies the owner's answers; the UI thread paints cards and records clicks.
Only plain data crosses between them (the lists and deque here), so no Qt object is ever touched off the UI thread."""
from __future__ import annotations

import html
from collections import deque

LINK_ROOT = "proactive"
ANSWERS = ("accept", "dismiss")
ACCEPT_WITH_ACTION = "باشه، در پس‌زمینه انجامش می‌دم."
ACCEPT_PLAIN = "باشه."


def card_html(item) -> str:
    """One suggestion as a chat paragraph with accept / dismiss links (text is escaped; the id is generated, not user text)."""
    sid = html.escape(str(item.sid), quote=True)
    return (f'<p>💡 {html.escape(str(item.text))}<br>'
            f'<a href="kira-action:/{LINK_ROOT}/accept/{sid}">قبول</a> · '
            f'<a href="kira-action:/{LINK_ROOT}/dismiss/{sid}">فعلاً نه</a></p>')


def parse_link(parts) -> tuple[str, str] | None:
    """('accept'|'dismiss', sid) for a kira-action path like /proactive/accept/s1; None for anything else."""
    if len(parts) >= 3 and parts[0] == LINK_ROOT and parts[1] in ANSWERS and parts[2]:
        return parts[1], str(parts[2])
    return None


class SuggestionBoard:
    """Suggestions waiting to be painted, the ones on screen, and the owner's answers waiting for the worker."""

    def __init__(self):
        self.incoming: list = []                 # produced by the worker, painted by the UI
        self.shown: dict = {}                    # sid -> suggestion currently offered
        self.answers: deque = deque()            # (action, sid) clicked by the owner

    def offer(self, items) -> None:
        self.incoming.extend(items or ())

    def take_new(self) -> list:
        """UI thread: suggestions to paint now; they become answerable."""
        out = []
        while self.incoming:
            item = self.incoming.pop(0)
            self.shown[item.sid] = item
            out.append(item)
        return out

    def answer(self, action: str, sid: str):
        """UI thread: a click. Returns the suggestion, or None if it is unknown or already answered (a stale link does nothing)."""
        item = self.shown.pop(sid, None)
        if item is None or action not in ANSWERS:
            return None
        self.answers.append((action, sid))
        return item

    def apply_answers(self, service) -> None:
        """Worker thread: hand the recorded answers to the BackgroundApplicationService."""
        while self.answers:
            action, sid = self.answers.popleft()
            if action == "accept":
                service.accept(sid)
            else:
                service.dismiss(sid)
