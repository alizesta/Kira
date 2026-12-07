from kira.harness.access_tiers import FREE, tier_of
from kira.mcp.hub import McpHub
from kira.tools.registry import READ, SENSITIVE, ToolRegistry


def _hub():
    return McpHub(ToolRegistry(), "/tmp", lambda: {})


def _cfg(**kw):
    base = {"allow": [], "deny": [], "keywords": [], "max_tools": 10, "levels": {}, "default_level": SENSITIVE}
    base.update(kw)
    return base


def test_installed_mcp_tools_default_to_sensitive_and_are_not_free_tier():
    hub = _hub()
    hub._register("srv", _cfg(), [{"name": "delete_all", "description": "d", "inputSchema": {}}])
    tool = next(t for t in hub.registry._tools.values() if getattr(t, "mcp_server", "") == "srv")
    assert tool.level == SENSITIVE and tier_of(tool) != FREE


def test_deny_list_and_removal_leave_nothing_registered():
    hub = _hub()
    hub._register("srv", _cfg(deny=["bad"]), [{"name": "bad", "inputSchema": {}}, {"name": "ok", "inputSchema": {}}])
    names = [t.name for t in hub.registry._tools.values() if getattr(t, "mcp_server", "")]
    assert len(names) == 1 and "bad" not in names[0]
    hub._drop("srv")
    assert not [t for t in hub.registry._tools.values() if getattr(t, "mcp_server", "")]
