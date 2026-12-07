"""HNS-105/106/110: one broker over the existing bounded runner; unauthorised or unbounded requests never start."""
import sys

from kira.harness.broker import ExecutionBroker, ProcessRequest
from kira.harness.contracts.result import Outcome

PY = sys.executable


def req(code, **kw):
    return ProcessRequest((PY, "-c", code), ".", **kw)


def test_unauthorised_request_never_starts(tmp_path):
    marker = tmp_path / "ran"
    result = ExecutionBroker(lambda r: False).run(req(f"open(r'{marker}','w')"))
    assert result.outcome == Outcome.DENIED and not marker.exists()


def test_success_failure_and_unbounded_limits():
    broker = ExecutionBroker(lambda r: True)
    assert broker.run(req("print('hi')")).outcome == Outcome.SUCCESS
    assert broker.run(req("raise SystemExit(3)")).code == 3
    assert broker.run(req("pass", timeout=0)).outcome == Outcome.DENIED
    assert broker.run(req("pass", max_output=10**9)).outcome == Outcome.DENIED


def test_deadline_stop_and_secrets(monkeypatch):
    monkeypatch.setenv("MY_API_KEY", "sk-secret-value")
    assert ExecutionBroker(lambda r: True).run(req("import time;time.sleep(30)", timeout=1)).outcome == Outcome.TIMEOUT
    assert ExecutionBroker(lambda r: True, should_stop=lambda: True).run(req("import time;time.sleep(30)")).outcome == Outcome.CANCELLED
    out = ExecutionBroker(lambda r: True).run(req("import os;print(os.environ.get('MY_API_KEY'))"))
    assert "sk-secret-value" not in out.text


def test_worker_env_has_no_secret_names(monkeypatch):            # HNS-111
    monkeypatch.setenv("MY_API_KEY", "sekret123")
    r = ExecutionBroker(lambda _r: True).run(req("import os;print(os.environ.get('MY_API_KEY'))"))
    assert "sekret123" not in r.text
