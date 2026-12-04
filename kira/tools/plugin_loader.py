"""Register the tools in kira/plugins. A broken plugin is skipped, never fatal."""
from __future__ import annotations

import importlib
import logging
import pkgutil
import re

from .registry import READ, Param, Tool

_log = logging.getLogger("kira.plugins")
_NAME_RE = re.compile(r"^plugin_[a-z0-9_]{1,48}$")


def register_plugins(reg, package: str = "kira.plugins") -> list[str]:
    loaded: list[str] = []
    try:
        root = importlib.import_module(package)
        modules = sorted(info.name for info in pkgutil.iter_modules(root.__path__))
    except Exception:  # noqa: BLE001 - plugins must never block startup
        _log.exception("plugin folder unavailable")
        return loaded
    for module_name in modules:
        try:
            spec = importlib.import_module(f"{package}.{module_name}").PLUGIN
            name = spec["name"]
            if not _NAME_RE.fullmatch(name) or not callable(spec["run"]):
                raise ValueError("invalid plugin name or run function")
            reg.register(Tool(
                name, str(spec["description"])[:300], spec["run"],
                tuple(Param(*item) for item in spec.get("params", ())),
                READ, ("selfdiag",), backend="python", max_chars=6000,
                external=True, always_visible=True,
            ))
            loaded.append(name)
        except Exception:  # noqa: BLE001
            _log.exception("plugin %s skipped", module_name)
    return loaded
