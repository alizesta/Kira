"""One Run status/event contract for the UI (HNS-126, 140) and a small stream-voice turn identity (HNS-134)."""
from __future__ import annotations

from dataclasses import dataclass

LABELS = {
    "ADMITTED": "در صف", "CONTEXT_READY": "آماده‌سازی", "MODEL_TURN": "در حال فکر کردن", "TOOL_BATCH": "اجرای ابزار",
    "AWAITING_APPROVAL": "منتظر تأیید", "FINALIZING": "نهایی‌سازی", "COMPLETED": "تمام شد", "FAILED": "ناموفق",
    "CANCELLED": "لغو شد", "SAFE_STOP": "توقف امن",
}
TERMINAL = frozenset({"COMPLETED", "FAILED", "CANCELLED", "SAFE_STOP"})


@dataclass(frozen=True)
class UiStatus:
    run_id: str
    label: str
    terminal: bool
    needs_approval: bool


def to_ui(event) -> UiStatus:
    """RunEvent -> display data. The UI only shows this; it never owns or resumes Run state."""
    status = str(getattr(event, "status", "")).upper()
    return UiStatus(event.run_id, LABELS.get(status, status.title()), status in TERMINAL, status == "AWAITING_APPROVAL")


@dataclass(frozen=True)
class VoiceTurn:
    run_id: str
    utterance_id: str

    def matches(self, run_id: str, utterance_id: str) -> bool:
        return (self.run_id, self.utterance_id) == (run_id, utterance_id)
