"""Single Harness action dispatch (HNS-070/077/175). Permission decisions stay in ToolRegistry/AccessManager."""
from __future__ import annotations

import json

from ..request_trace import trace
from ..tools.registry import OK, NEEDS_CONFIRM, DENIED, SENSITIVE, ToolResult
from . import access_tiers
from .policy_engine import first_denial
from .contracts.result import Outcome, outcome_of, stamp


class Dispatcher:
    """One instance per run. Refuses blind repeats and never reports an unverified action as done."""

    def __init__(self, registry, verifiers=None, allowed=None, scope_check=None):
        self.scope_check = scope_check                         # (name, args) -> reason | None, from harness.scope.evaluate (HNS-079)
        self.allowed = None if allowed is None else frozenset(allowed)      # run scope (HNS-073); None = unscoped
        self.registry, self.access = registry, registry.access
        self.verifiers = dict(verifiers or {})                 # tool name -> check(args, result) -> bool
        from .native import core as _native_core
        kira_harness_core = _native_core()                               # imported here: only Harness turns need the native core
        self._guard = kira_harness_core.RepeatGuard()
        self._done = set()                                     # sensitive actions that already succeeded in this run (HNS-059)

    def execute(self, name, args, confirmed=False):
        key = json.dumps([name, args], sort_keys=True, ensure_ascii=False, default=str)
        tool = getattr(self.registry, "get", lambda _n: None)(name)
        denial = first_denial((
            ("deny_scope", lambda: None if self.allowed is None or name in self.allowed
             else "این ابزار در محدوده‌ی همین اجرا نیست و اجرا نشد."),
            ("deny_out_of_scope", lambda: self.scope_check(name, args) if self.scope_check else None),
            ("deny_excluded", lambda: "این کار (رمز عبور/بانکی) هرگز خودکار انجام نمی‌شود."
             if tool is not None and access_tiers.tier_of(tool) == access_tiers.EXCLUDED else None),
            ("deny_replay", lambda: "این عملیات حساس همین حالا در همین اجرا انجام شده؛ دوباره اجرا نشد." if key in self._done else None),
            ("deny_repeat", lambda: None if self._guard.allows(key)
             else "همین عملیات قبلاً ناموفق بوده؛ دوباره اجرا نشد. روش دیگری امتحان کن یا صادقانه بگو نشد."),
        ))
        if denial is not None:
            trace("policy_decision", tool=name, decision=denial[0])
            denied = ToolResult(name, DENIED, denial[1], args)
            stamp(denied)
            return denied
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
        outcome = stamp(result)                                # every consumer reads this one vocabulary (HNS-072)
        if result.status not in (OK, NEEDS_CONFIRM):
            self._guard.record_failure(key, outcome == Outcome.UNCERTAIN)
        if result.status == OK and result.level >= SENSITIVE:
            self._done.add(key)
        trace("capability_outcome", tool=result.tool, outcome=outcome.value)
        return result
