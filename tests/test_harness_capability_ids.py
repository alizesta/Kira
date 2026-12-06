"""HNS-062/063: every tool has a stable capability ID and derived ACI metadata."""
from kira.tools.registry import ACTION, READ, Tool, ToolRegistry


def test_ids_are_stable_and_resolve_to_one_tool():
    registry = ToolRegistry()
    look = registry.register(Tool("look", "a", lambda a: "", level=READ))
    do = registry.register(Tool("do", "b", lambda a: "", level=ACTION))
    assert look.capability_id == "kira.look" and registry.by_capability_id("kira.do") is do
    assert registry.by_capability_id("do") is None and registry.by_capability_id("kira.") is None
    assert (look.side_effect, look.idempotent, do.side_effect, do.idempotent) == ("read", True, "action", False)


def test_descriptor_carries_schema_version_limits_and_scope():
    t = Tool("look", "a", lambda a: "", level=READ)
    assert t.schema_version == 1 and t.scope == "local_read"
    assert t.limits["max_output"] == t.max_chars and t.limits["timeout_seconds"] > 0
    assert Tool("do", "b", lambda a: "", level=ACTION).scope == "local_write"
    assert Tool("web", "c", lambda a: "", external=True).scope == "external"
