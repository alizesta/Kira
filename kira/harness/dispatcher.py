"""Single Harness action dispatch (HNS-070/077/175). Permission decisions stay in ToolRegistry/AccessManager."""
from __future__ import annotations

import json

from ..request_trace import trace
from ..tools.registry import OK, NEEDS_CONFIRM, DENIED, SENSITIVE, ToolResult
from . import access_tiers
from .contracts.result import Outcome, outcome_of


class Dispatcher:
    """One instance per run. Refuses blind repeats and never reports an unverified action as done."""

    def __init__(self, registry, verifiers=None, allowed=None):
        self.allowed = None if allowed is None else frozenset(allowed)      # run scope (HNS-073); None = unscoped
        self.registry, self.access = registry, registry.access
        self.verifiers = dict(verifiers or {})                 # tool name -> check(args, result) -> bool
        import kira_harness_core                               # imported here: only Harness turns need the native core
        self._guard = kira_harness_core.RepeatGuard()
        self._done = set()                                     # sensitive actions that already succeeded in this run (HNS-059)

    def execute(self, name, args, confirmed=False):
        if self.allowed is not None and name not in self.allowed:
            trace("policy_decision", tool=name, decision="deny_scope")
            return ToolResult(name, DENIED, "این ابزار در محدوده‌ی همین اجرا نیست و اجرا نشد.", args)
        tool = getattr(self.registry, "get", lambda _n: None)(name)
        if tool is not None and access_tiers.tier_of(tool) == access_tiers.EXCLUDED:
            trace("policy_decision", tool=name, decision="deny_excluded")
            return ToolResult(name, DENIED, "این کار (رمز عبور/بانکی) هرگز خودکار انجام نمی‌شود.", args)
        key = json.dumps([name, args], sort_keys=True, ensure_ascii=False, default=str)
        if key in self._done:
            trace("policy_decision", tool=name, decision="deny_replay")
            return ToolResult(name, DENIED, "این عملیات حساس همین حالا در همین اجرا انجام شده؛ دوباره اجرا نشد.", args)
        if not self._guard.allows(key):
            trace("policy_decision", tool=name, decision="deny_repeat")
            return ToolResult(name, DENIED, "همین عملیات قبلاً ناموفق بوده؛ دوباره اجرا نشد. روش دیگری امتحان کن یا صادقانه بگو نشد.", args)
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
            self._guard.record_failure(key, outcome_of(result) == Outcome.UNCERTAIN)
        if result.status == OK and result.level >= SENSITIVE:
            self._done.add(key)
        trace("capability_outcome", tool=result.tool, outcome=outcome_of(result).value)
        return result
