"""Single Harness action dispatch (HNS-070/077/175). Permission decisions stay in ToolRegistry/AccessManager."""
from __future__ import annotations

import json

from ..request_trace import trace
from ..tools.registry import OK, NEEDS_CONFIRM, DENIED, ToolResult

MAX_SAME_FAILURE = 2


class Dispatcher:
    """One instance per run. Refuses blind repeats and never reports an unverified action as done."""

    def __init__(self, registry, verifiers=None):
        self.registry, self.access = registry, registry.access
        self.verifiers = dict(verifiers or {})                 # tool name -> check(args, result) -> bool
        self._failures: dict = {}

    def execute(self, name, args, confirmed=False):
        key = (name, json.dumps(args, sort_keys=True, ensure_ascii=False, default=str))
        if self._failures.get(key, 0) >= MAX_SAME_FAILURE:
            trace("policy_decision", tool=name, decision="deny_repeat")
            return ToolResult(name, DENIED, "همین عملیات دو بار ناموفق بوده؛ دوباره اجرا نشد. روش دیگری امتحان کن یا صادقانه بگو نشد.", args)
        result = self.registry.execute(name, args, confirmed=confirmed)
        check = self.verifiers.get(result.tool)
        if result.status == OK and check is not None:
            try:
                passed = bool(check(result.args, result))
            except Exception:                                  # noqa: BLE001 - an unverifiable result is not a success
                passed = False
            if not passed:
                result.status = "error"
                result.text = "عملیات اجرا شد ولی نتیجه‌اش تأیید نشد.\n" + result.text
            trace("verify", tool=result.tool, passed=passed)
        if result.status not in (OK, NEEDS_CONFIRM):
            self._failures[key] = self._failures.get(key, 0) + 1
        return result
