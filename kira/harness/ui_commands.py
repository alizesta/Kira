"""Explicit UI/system commands use the same validator and policy gate as model calls (HNS-069, 074)."""
from __future__ import annotations

from .dispatcher import Dispatcher


def run_ui_command(registry, name: str, args: dict | None = None, *, confirmed: bool = False, dispatcher=None):
    """The UI may pass confirmed=True only after showing the owner the approval prompt; policy still decides."""
    d = dispatcher or Dispatcher(registry)
    return d.execute(name, dict(args or {}), confirmed=confirmed)


def legacy_execute(registry, name: str, args: dict | None = None, confirmed: bool = False):
    """Compatibility entry for old callers of Tool/ToolResult: no executor of its own, delegates to the dispatcher."""
    return run_ui_command(registry, name, args, confirmed=confirmed)
