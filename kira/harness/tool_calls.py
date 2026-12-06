"""One decoder for native provider tool calls and legacy <kira_tool> blocks (HNS-055, 065)."""
from __future__ import annotations

import json

from ..tools.protocol import parse_calls
from .contracts.invocation import Invocation

MAX_CALLS = 3
MAX_ARG_CHARS = 100_000


def _native(item) -> Invocation | tuple:
    if not isinstance(item, dict):
        return ("ورودی فراخوانی نامعتبر است.",)
    fn = item.get("function") if isinstance(item.get("function"), dict) else item
    name = fn.get("name") or fn.get("tool")
    args = fn.get("arguments", fn.get("args", {}))
    if not isinstance(name, str) or not name.strip():
        return ("نام ابزار وجود ندارد.",)
    if isinstance(args, str):
        if len(args) > MAX_ARG_CHARS:
            return ("آرگومان بیش از حد بزرگ است.",)
        try:
            args = json.loads(args) if args.strip() else {}
        except ValueError:
            return (f"آرگومان‌های «{name}» JSON معتبر نیست.",)
    if not isinstance(args, dict):
        return (f"آرگومان‌های «{name}» باید شیء باشد.",)
    return Invocation(name.strip(), args)


def decode_calls(text: str | None = None, native=None):
    """-> (invocations, errors). Native calls win; text blocks are used only when there are none."""
    found, errors = [], []
    if native:
        for item in list(native)[:MAX_CALLS]:
            r = _native(item)
            (errors if isinstance(r, tuple) else found).append(r[0] if isinstance(r, tuple) else r)
    elif text:
        calls, errs = parse_calls(text)
        found = [Invocation(c["tool"], c["args"]) for c in calls[:MAX_CALLS]]
        errors = list(errs)
    return found, errors
