"""Signal producers for proactive suggestions (HNS-183). A source is `source(now) -> iterable[Signal]`; the advisor still decides
whether anything may surface (quiet hours, cooldown, caps), so a source only reports what is true."""
from __future__ import annotations

from .proactive import Signal

SCHEDULE_KEY = "proactive_schedule"
STALE_AFTER = 86400.0                  # a reminder that is more than a day late is no longer a useful suggestion
MAX_ITEMS = 50


def settings_schedule(get_settings):
    """Owner reminders in settings `proactive_schedule`: [{"key", "text", "at" (epoch seconds), "action" (optional task)}].

    Entries are written by the owner's own `reminders` tool call or by hand, so they are owner-requested signals: they need
    no `proactive_consent` kind (background work itself must still be enabled). Malformed entries are skipped, never guessed.
    A reminder surfaces once `at` has passed; accepting runs `action`, if any, as a normal background Job.
    """
    def source(now: float):
        try:
            values = get_settings()
            raw = values.get(SCHEDULE_KEY) if isinstance(values, dict) else None
        except Exception:                                        # noqa: BLE001 - a broken settings read is not a signal
            return []
        if not isinstance(raw, list):
            return []
        out = []
        for item in raw[:MAX_ITEMS]:
            if not isinstance(item, dict):
                continue
            key, text = str(item.get("key") or "").strip(), str(item.get("text") or "").strip()
            try:
                at = float(item.get("at"))
            except (TypeError, ValueError):
                continue
            if not key or not text or now - at > STALE_AFTER:
                continue
            out.append(Signal("schedule", f"schedule:{key}", text, str(item.get("action") or ""), due=at, owner=True))
        return out
    return source
