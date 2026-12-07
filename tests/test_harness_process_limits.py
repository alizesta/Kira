import subprocess, sys, threading, os, signal
from kira.harness.process_limits import communicate_capped


def _spawn(code):
    return subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)


def _kill(p):
    os.killpg(p.pid, signal.SIGKILL)


def test_ok_timeout_cancel_overflow():
    out, _, st = communicate_capped(_spawn("print('hi')"), timeout=5, kill=_kill)
    assert (out, st) == (b"hi\n", "ok")
    assert communicate_capped(_spawn("import time;time.sleep(30)"), timeout=0.3, kill=_kill)[2] == "timeout"
    ev = threading.Event(); ev.set()
    assert communicate_capped(_spawn("import time;time.sleep(30)"), timeout=5, cancel_event=ev, kill=_kill)[2] == "cancelled"
    out, _, st = communicate_capped(_spawn("import sys\nwhile True: sys.stdout.write('x'*70000);sys.stdout.flush()"), timeout=5, cap=100000, kill=_kill)
    assert st == "overflow" and len(out) <= 100000
