"""HNS-154 (partial): Harness code starts no processes except through the broker, and never shells out with shell=True."""
from pathlib import Path

ALLOWED = {"broker.py"}


def test_only_broker_spawns_processes():
    for p in Path("kira/harness").rglob("*.py"):
        t = p.read_text(encoding="utf-8")
        if p.name in ALLOWED:
            continue
        assert "subprocess" not in t and "os.system" not in t, p
        assert "shell=True" not in t, p
