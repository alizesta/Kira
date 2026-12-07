import sys
from kira.harness.worker_host import call_worker


def test_call_returns_result_from_child(tmp_path):
    (tmp_path / "wmod.py").write_text("def add(a, b):\n    return a + b\ndef boom():\n    raise ValueError('x')\ndef slow():\n    import time; time.sleep(30)\n")
    env = {"PATH": "/usr/bin:/bin", "PYTHONPATH": f"{tmp_path}:{__import__('os').getcwd()}"}
    assert call_worker("r1", "wmod:add", {"a": 1, "b": 2}, env=env) == {"ok": True, "result": 3}
    assert call_worker("r1", "wmod:boom", env=env)["error"].startswith("ValueError")
    assert "deadline" in call_worker("r1", "wmod:slow", timeout=1, env=env)["error"]


def test_child_does_not_inherit_parent_secrets(tmp_path, monkeypatch):
    monkeypatch.setenv("MY_API_SECRET", "s3cret")
    (tmp_path / "wenv.py").write_text("import os\ndef get():\n    return os.environ.get('MY_API_SECRET')\n")
    env = None
    import os
    monkeypatch.setenv("PYTHONPATH", f"{tmp_path}:{os.getcwd()}")
    assert call_worker("r2", "wenv:get")["result"] is None
