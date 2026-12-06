"""HNS-118: real introspection and health services feed a KseRun; incomplete evidence fails the phase."""
import subprocess

import pytest

from kira.harness.kse_steps import diagnose_step, inspect_step, read_only_steps
from kira.kse.health import ProbeResult, SelfHealthService
from kira.kse.introspection import SelfIntrospectionService


def repo(tmp_path):
    def git(*args):
        subprocess.run(["git", *args], cwd=tmp_path, check=True, capture_output=True)
    git("init", "-q")
    git("config", "user.email", "t@t")
    git("config", "user.name", "t")
    (tmp_path / "a.py").write_text("def f():\n    return 1\n", encoding="utf-8")
    git("add", "a.py")
    git("commit", "-q", "-m", "init")
    return SelfIntrospectionService(tmp_path, SelfIntrospectionService.read_head(tmp_path))


def test_inspect_gives_stable_sha256(tmp_path):
    service = repo(tmp_path)
    first = inspect_step(service)()
    assert len(first) == 64 and inspect_step(service)() == first


def test_incomplete_index_fails_the_phase(tmp_path):
    repo(tmp_path)
    (tmp_path / "b.py").write_text("x = 1\n", encoding="utf-8")
    subprocess.run(["git", "add", "b.py"], cwd=tmp_path, check=True)
    subprocess.run(["git", "commit", "-q", "-m", "b"], cwd=tmp_path, check=True)
    service = SelfIntrospectionService(tmp_path, SelfIntrospectionService.read_head(tmp_path), max_files=1)
    with pytest.raises(RuntimeError):
        inspect_step(service)()


def test_diagnose_gives_sha256():
    health = SelfHealthService(source_revision="abcdef1")
    try:
        health.register_probe("core", lambda: ProbeResult("HEALTHY"))
        assert len(diagnose_step(health)()) == 64
    finally:
        health.close()


def test_no_probes_is_not_healthy():
    health = SelfHealthService(source_revision="abcdef1")
    try:
        with pytest.raises(RuntimeError):
            diagnose_step(health)()
    finally:
        health.close()


def test_read_only_steps_names():
    assert set(read_only_steps(object(), object())) == {"inspect", "diagnose"}
