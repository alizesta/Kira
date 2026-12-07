"""Run one request in an isolated worker process over the authenticated worker protocol (HNS-112)."""
from __future__ import annotations

import os
import secrets
import subprocess
import sys
import threading
import time

from .worker_protocol import MAX_FRAME, ProtocolError, Receiver, encode

_CODE = (
    "import sys,json,os\n"
    "from kira.harness.worker_protocol import Receiver,encode\n"
    "key=bytes.fromhex(os.environ['KIRA_WORKER_KEY']);run=os.environ['KIRA_WORKER_RUN']\n"
    "msg=Receiver(key,run).decode(sys.stdin.buffer.readline())\n"
    "import importlib;mod,fn=msg['payload']['target'].rsplit(':',1)\n"
    "try:\n"
    "    out={'ok':True,'result':getattr(importlib.import_module(mod),fn)(**msg['payload'].get('args',{}))}\n"
    "except Exception as e:\n"
    "    out={'ok':False,'error':type(e).__name__+': '+str(e)[:500]}\n"
    "sys.stdout.buffer.write(encode(key,run,0,'result',out,msg['deadline'])+b'\\n');sys.stdout.flush()\n"
)


def call_worker(run_id: str, target: str, args: dict | None = None, *, timeout: float = 30.0, cwd=None, env=None) -> dict:
    """Run `module:function(**args)` in a child process. The child inherits only `env`, never the parent's secrets.
    Returns {'ok': bool, 'result'|'error'}. Kills the whole child on deadline; replies are MAC-checked and size-capped."""
    key = secrets.token_bytes(32)
    child_env = dict(env if env is not None else {k: v for k, v in os.environ.items() if k in ("PATH", "PYTHONPATH", "SYSTEMROOT", "HOME")})
    child_env.update(KIRA_WORKER_KEY=key.hex(), KIRA_WORKER_RUN=run_id)
    deadline = time.time() + timeout
    kw = {"creationflags": getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)} if os.name == "nt" else {"start_new_session": True}
    proc = subprocess.Popen([sys.executable, "-c", _CODE], cwd=str(cwd) if cwd else None, env=child_env,
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, **kw)
    box: dict = {}

    def read():
        box["line"] = proc.stdout.readline(MAX_FRAME + 2)
    t = threading.Thread(target=read, daemon=True)
    try:
        t.start()
        proc.stdin.write(encode(key, run_id, 0, "call", {"target": target, "args": args or {}}, deadline) + b"\n")
        proc.stdin.flush()
        t.join(timeout)
        if t.is_alive():
            return {"ok": False, "error": "worker deadline exceeded"}
        try:
            return Receiver(key, run_id, clock=lambda: 0).decode(box.get("line", b"").strip())["payload"]
        except ProtocolError as exc:
            return {"ok": False, "error": f"protocol: {exc}"}
    finally:
        _kill(proc)


def _kill(proc):
    try:
        if os.name == "nt":
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)], capture_output=True)
        else:
            import signal
            os.killpg(proc.pid, signal.SIGKILL)
    except (OSError, ProcessLookupError):
        pass
    try:
        proc.wait(timeout=5)
    except Exception:  # noqa: BLE001
        pass
