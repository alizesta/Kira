"""Broad PC access tiers (HNS-178), layered on the one AccessManager without changing its rules.

* Excluded: anything that touches password stores or banking is refused outright, before any approval question.
* Send / purchase / payment tools are raised to SENSITIVE, so the existing machinery always asks the owner first.
* Read and ordinary actions keep their current policy.

``install(registry)`` wraps every tool already registered and every tool registered later (MCP refreshes included).
"""
from __future__ import annotations

import re
from typing import Any

from .registry import DENIED, SENSITIVE, ToolError

_PASSWORD_STORE = re.compile(
    r"\.(?:kdbx?|1pux|opvault|agilekeychain|psafe3)\b|keepass|bitwarden|1password|lastpass|dashlane|"
    r"logins\.json|key[34]\.db|login data|credential ?manager|vaultcmd|\bcmdkey\b", re.I)
_BANK_HOST = re.compile(r"https?://[^/\s]*(?:bank|paypal|ibank|ebank)[^/\s]*", re.I)
_IBAN = re.compile(r"\b(?:IR\d{24}|[A-Z]{2}\d{2}[A-Z0-9]{11,30})\b")
_CARD = re.compile(r"(?<!\d)(?:\d[ -]?){13,19}(?!\d)")
_CVV = re.compile(r"\bcvv2?\b", re.I)
_MONEY_TOOL = re.compile(r"(?:^|[_\W])(?:send|buy|purchase|order|pay|payment|checkout|transfer|donate)(?:$|[_\W])", re.I)
_MARK = "_kira_tiers_installed"
_DEPTH, _MAX_STRINGS = 4, 200


# Parameters that carry a document or code body (self-commits, file writes, typed text): their words are not a target,
# so password / bank words inside them are not refused; card numbers and IBANs still are.
BODY_KEYS = frozenset({"content", "old", "new", "text", "message", "body", "files", "diff", "code"})


def _items(value: Any, key: str = "", depth: int = 0):
    """(parameter name, string) pairs; a nested value inherits the name of the parameter that holds it."""
    if isinstance(value, str):
        yield key, value
    elif depth < _DEPTH and isinstance(value, dict):
        for k, v in value.items():
            yield from _items(v, str(k).lower() if depth == 0 else key, depth + 1)
    elif depth < _DEPTH and isinstance(value, (list, tuple)):
        for v in value:
            yield from _items(v, key, depth + 1)


def _luhn(digits: str) -> bool:
    total = 0
    for i, ch in enumerate(reversed(digits)):
        d = int(ch)
        if i % 2:
            d = d * 2 - 9 if d > 4 else d * 2
        total += d
    return total % 10 == 0


def excluded_reason(tool_name: str, args: Any, extra=()) -> str:
    """'' when allowed, else why the call is excluded (password stores, banking, card data)."""
    for n, (key, text) in enumerate(_items(args)):
        if n >= _MAX_STRINGS:
            break
        target = key not in BODY_KEYS
        if target and _PASSWORD_STORE.search(text):
            return "رمزها و گاوصندوق‌های رمز برای کیرا ممنوع است."
        if (target and (_BANK_HOST.search(text) or _CVV.search(text))) or _IBAN.search(text.replace(" ", "")):
            return "کار با بانک و پرداخت برای کیرا ممنوع است."
        for m in _CARD.finditer(text):
            digits = re.sub(r"\D", "", m.group())
            if 13 <= len(digits) <= 19 and _luhn(digits):
                return "شماره‌ی کارت بانکی نباید به ابزارها داده شود."
        for rx in extra:
            if rx.search(text):
                return "این مورد توسط تنظیمات امنیتی شما ممنوع شده است."
    return ""


def tier_up(tool) -> None:
    """Send / purchase style tools always need approval (never lowers an existing level or a declared permission)."""
    if not getattr(tool, "permission", 0) and tool.level < SENSITIVE and _MONEY_TOOL.search(tool.name):
        tool.level = SENSITIVE


def _guard(tool, extra) -> None:
    if getattr(tool, _MARK, False):
        return
    handler, precheck, name = tool.handler, tool.precheck, tool.name

    def refuse(args):
        reason = excluded_reason(name, args, extra)
        if reason:
            raise ToolError(reason, DENIED)

    def guarded(args):
        refuse(args)
        return handler(args)

    tool.handler = guarded
    if precheck is not None:                       # runs before the owner is asked: a banned call is refused first
        def guarded_precheck(args):
            refuse(args)
            return precheck(args)
        tool.precheck = guarded_precheck
    else:
        tool.precheck = lambda args: (refuse(args), args)[1]
    setattr(tool, _MARK, True)
    tier_up(tool)


def install(registry, extra_patterns=()) -> None:
    extra = tuple(re.compile(p, re.I) for p in extra_patterns if str(p).strip())
    for tool in registry.all():
        _guard(tool, extra)
    original = registry.register

    def register(tool):
        _guard(tool, extra)
        return original(tool)

    registry.register = register
