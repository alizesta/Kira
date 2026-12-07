import os

from kira.harness.broker import ExecutionBroker


def test_broker_hosts_the_protocol_worker():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    broker = ExecutionBroker(lambda request: True)
    env_path = os.environ.get("PYTHONPATH", "")
    os.environ["PYTHONPATH"] = root + os.pathsep + env_path
    try:
        reply = broker.call_worker("run-1", root, "echo", {"a": 1})
        assert reply and reply["kind"] == "result" and reply["payload"] == {"echo": {"a": 1}}
        assert broker.call_worker("run-1", root, "nope", {}) is None
        assert ExecutionBroker(lambda request: False).call_worker("run-1", root, "ping", {}) is None
    finally:
        os.environ["PYTHONPATH"] = env_path
