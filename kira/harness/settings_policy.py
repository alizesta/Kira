"""Settings/provider/MCP changes: ordinary vs protected (HNS-141, 142). Protected ones go through capability + approval."""
from __future__ import annotations

PROTECTED_KEYS = frozenset({"api_keys", "provider_keys", "access_level", "harness", "allow_shell", "allow_network", "mcp_servers", "update_channel"})


def is_protected_setting(key: str) -> bool:
    k = str(key).lower()
    return k in PROTECTED_KEYS or any(w in k for w in ("key", "token", "secret", "password"))


def mcp_descriptor(name: str, server: str, schema: dict) -> dict:
    """Installed MCP tools become ordinary descriptors: external, never above SENSITIVE-free, never self-approving."""
    return {"name": f"mcp__{server}__{name}", "external": True, "schema": dict(schema or {}), "auto_approve": False}
