"""HNS-056/080: the gateway adds no routing of its own; AccessManager stays the only policy authority."""
import inspect

from kira.harness import dispatcher, gateway


def test_gateway_only_delegates_to_router():
    src = inspect.getsource(gateway)
    assert src.count("chat_stream(") == 1
    for word in ("providers", "cooldown", "fallback", "quota"):
        assert word not in src.lower()


def test_dispatcher_has_no_authorization_of_its_own():
    src = inspect.getsource(dispatcher)
    assert "confirmation_reason" not in src and "policy_for" not in src
    assert "self.registry.execute" in src
