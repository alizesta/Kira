"""HNS-062/063: every tool has a stable capability ID and derived ACI metadata."""
from kira.tools.registry import ACTION, READ, Tool, ToolRegistry


def test_ids_are_stable_and_resolve_to_one_tool():
    registry = ToolRegistry()
    look = registry.register(Tool("look", "a", lambda a: "", level=READ))
    do = registry.register(Tool("do", "b", lambda a: "", level=ACTION))
    assert look.capability_id == "kira.look" and registry.by_capability_id("kira.do") is do
    assert registry.by_capability_id("do") is None and registry.by_capability_id("kira.") is None
    assert (look.side_effect, look.idempotent, do.side_effect, do.idempotent) == ("read", True, "action", False)
