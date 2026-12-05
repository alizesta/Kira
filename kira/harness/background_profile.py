"""Tool surface of the ``background`` profile (HNS-182): read-only runs unattended, everything else waits for the owner.

Descriptive wrapper only: AccessManager and the registry remain the authority. A tool that is not READ_ONLY
(``contracts.risk.classify``) is answered with NEEDS_CONFIRM whatever its own level is, so the Run pauses and the
owner approves it through the normal path; once approved it executes exactly as in chat.
"""
from __future__ import annotations

from ..tools.registry import NEEDS_CONFIRM, ToolResult
from .contracts.risk import SideEffect, classify, risk_label


class BackgroundCapabilities:
    def __init__(self, registry):
        self._registry = registry
        self.access = registry.access

    def __getattr__(self, name):                             # get/names/... stay the registry's
        return getattr(self._registry, name)

    def execute(self, name, args, confirmed=False):
        tool = self._registry.get(name)
        if tool is None or confirmed or classify(tool) == SideEffect.READ_ONLY:
            return self._registry.execute(name, args, confirmed=confirmed)
        clean = args if isinstance(args, dict) else {}
        return ToolResult(name, NEEDS_CONFIRM, "این کار پس‌زمینه است و برای اجرا باید صاحب سیستم تأیید کند.", clean,
                          summary=f"{name} ({risk_label(self._registry, name)})")
