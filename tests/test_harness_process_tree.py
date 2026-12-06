"""HNS-109: the bounded runner ends a whole process tree on Stop or deadline and caps output."""
import sys
import time

import pytest

from kira.auto_agent_process import run_bounded_process


def _run(code, tmp_path, stop=lambda: False, timeout=20):
    return run_bounded_process([sys.executable, "-c", code], cwd=tmp_path, env=None, should_stop=stop, timeout=timeout,
                               max_capture_bytes=4096, max_observation=2000, redact=lambda s: s)


@pytest.mark.parametrize("stop,timeout", [(lambda: True, 20), (lambda: False, 1)])
def test_grandchild_does_not_survive(tmp_path, stop, timeout):
    # Child sleeps 30s to avoid race: kill should happen well before 30s.
    child = "import time,pathlib; time.sleep(30); pathlib.Path('survived').write_text('x')"
    code = f"import subprocess,sys,time; subprocess.Popen([sys.executable,'-c',{child!r}]); time.sleep(30)"
    status, _ = _run(code, tmp_path, stop, timeout)
    time.sleep(1.5)
    assert status == -1 and not (tmp_path / "survived").exists()


def test_output_is_capped(tmp_path):
    status, out = _run("print('line\\n'*100000)", tmp_path)
    assert status == 0 and len(out) <= 2000
