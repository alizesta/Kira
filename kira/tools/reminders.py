"""Owner reminders (HNS-122): the `reminders` tool stores owner-set reminders in settings; they surface later as suggestion
cards (harness/signal_sources.settings_schedule). Nothing here runs anything: a reminder with a `task` only queues a normal
background Job after the owner presses accept on its card."""
from __future__ import annotations

import secrets
import time
from datetime import datetime

from ..harness.signal_sources import MAX_ITEMS, SCHEDULE_KEY, STALE_AFTER
from .registry import ToolError

TEXT_LIMIT = 200
TASK_LIMIT = 300
MAX_AHEAD = 366 * 86400.0              # a reminder further than a year away is almost certainly a mistake
BACKGROUND_KEY = "background_tasks"


def _local(ts: float) -> str:
    return datetime.fromtimestamp(ts).strftime("%Y-%m-%d %H:%M")


class ReminderTools:
    def __init__(self, get_settings, save, clock=time.time):
        self._get, self._save, self._clock = get_settings, save, clock

    # ------------------------------------------------------------ storage
    def _items(self) -> list:
        values = self._get()
        raw = values.get(SCHEDULE_KEY) if isinstance(values, dict) else None
        return [dict(i) for i in raw if isinstance(i, dict)] if isinstance(raw, list) else []

    def _store(self, items: list) -> None:
        values = self._get()
        if not isinstance(values, dict):
            raise ToolError("تنظیمات در دسترس نیست؛ یادآوری ذخیره نشد.")
        values[SCHEDULE_KEY] = items
        try:
            self._save(values)
        except Exception as exc:                                  # noqa: BLE001 - say plainly that nothing was saved
            raise ToolError(f"ذخیره‌ی تنظیمات ناموفق بود ({type(exc).__name__}); یادآوری ثبت نشد.") from exc

    # ------------------------------------------------------------ actions
    def run(self, args: dict) -> str:
        action = str(args.get("action") or "list").lower()
        if action == "add":
            return self._add(args)
        if action == "cancel":
            return self._cancel(args)
        if action == "list":
            return self._list()
        raise ToolError("action باید add، list یا cancel باشد.")

    def _due_time(self, args: dict, now: float) -> float:
        minutes, when = args.get("in_minutes"), str(args.get("at") or "").strip()
        if minutes not in (None, ""):
            try:
                minutes = float(minutes)
            except (TypeError, ValueError):
                raise ToolError("in_minutes باید عدد باشد.") from None
            if not 1 <= minutes <= MAX_AHEAD / 60:
                raise ToolError("in_minutes باید بین ۱ دقیقه و یک سال باشد.")
            return now + minutes * 60
        if not when:
            raise ToolError("زمان را با in_minutes یا at (به‌صورت «YYYY-MM-DD HH:MM» به وقت محلی) بده.")
        try:
            due = datetime.strptime(when, "%Y-%m-%d %H:%M").timestamp()
        except ValueError:
            raise ToolError("قالب at باید «YYYY-MM-DD HH:MM» باشد (وقت محلی).") from None
        if due <= now:
            raise ToolError("این زمان گذشته است؛ زمان آینده بده.")
        if due - now > MAX_AHEAD:
            raise ToolError("این زمان بیش از یک سال بعد است؛ مطمئن شو درست نوشته‌ای.")
        return due

    def _add(self, args: dict) -> str:
        text = " ".join(str(args.get("text") or "").split())
        if not text:
            raise ToolError("متن یادآوری را بده (text).")
        if len(text) > TEXT_LIMIT:
            raise ToolError(f"متن یادآوری باید حداکثر {TEXT_LIMIT} نویسه باشد.")
        task = " ".join(str(args.get("task") or "").split())
        if len(task) > TASK_LIMIT:
            raise ToolError(f"متن کار پس‌زمینه باید حداکثر {TASK_LIMIT} نویسه باشد.")
        now = self._clock()
        due = self._due_time(args, now)
        items = [i for i in self._items() if now - self._at(i) <= STALE_AFTER]      # old, already-past entries are dropped
        if len(items) >= MAX_ITEMS:
            raise ToolError(f"حداکثر {MAX_ITEMS} یادآوری فعال ممکن است؛ چندتا را لغو کن.")
        key = "r" + secrets.token_hex(3)
        items.append({"key": key, "text": text, "at": due, "action": task, "created": now})
        self._store(items)
        note = ""
        values = self._get()
        if not (isinstance(values, dict) and values.get(BACKGROUND_KEY) is True):
            note = (f"\nتوجه: «{BACKGROUND_KEY}» الان خاموش است و یادآوری‌ها فقط وقتی نشان داده می‌شوند که "
                    "کارهای پس‌زمینه روشن باشد؛ ثبت شد ولی تا آن موقع نمایش داده نمی‌شود.")
        extra = " (با تأیید تو یک کار پس‌زمینه هم اجرا می‌کنم)" if task else ""
        return f"یادآوری {key} برای {_local(due)} ثبت شد: {text}{extra}{note}"

    @staticmethod
    def _at(item: dict) -> float:
        try:
            return float(item.get("at"))
        except (TypeError, ValueError):
            return 0.0

    def _list(self) -> str:
        now = self._clock()
        items = sorted((i for i in self._items() if now - self._at(i) <= STALE_AFTER), key=self._at)
        if not items:
            return "هیچ یادآوری فعالی نیست."
        return "\n".join(f"{i.get('key')} — {_local(self._at(i))} — {i.get('text')}" for i in items)

    def _cancel(self, args: dict) -> str:
        key = str(args.get("key") or "").strip()
        if not key:
            raise ToolError("کلید یادآوری (key) را بده؛ با action=list می‌بینی.")
        items = self._items()
        kept = [i for i in items if str(i.get("key")) != key]
        if len(kept) == len(items):
            raise ToolError(f"یادآوری با کلید {key} پیدا نشد.")
        self._store(kept)
        return f"یادآوری {key} لغو شد."
