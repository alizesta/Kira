"""`/schedule <minutes> <task>`: the owner creates a background job from chat (HNS-122). It only queues text for the
existing background service; nothing runs here and no second scheduler exists."""
from __future__ import annotations

import re

_RX = re.compile(r"^\s*/(?:schedule|زمان‌بندی|زمانبندی)\s+(\d{1,5})\s+(.{1,500})$", re.S)
MAX_MINUTES = 7 * 24 * 60


def parse_schedule(text: str):
    """Returns (minutes, task) or None."""
    m = _RX.match(str(text or ""))
    if not m:
        return None
    minutes = int(m.group(1))
    task = " ".join(m.group(2).split())
    return (minutes, task) if 0 <= minutes <= MAX_MINUTES and task else None
