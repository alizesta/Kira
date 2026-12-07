"""One lifecycle for every worker process (HNS-109): deadline, cancellation, output cap, whole-tree kill."""
from __future__ import annotations

import threading
import time

MAX_OUTPUT = 1_000_000


def communicate_capped(process, *, timeout: float, cancel_event=None, cap: int = MAX_OUTPUT, kill):
    """Read stdout/stderr (each at most `cap` bytes) until exit. Returns (stdout, stderr, status) with status in
    ok | timeout | cancelled | overflow. On any non-ok status `kill(process)` is called and the pipes are drained."""
    bufs = {"out": bytearray(), "err": bytearray()}
    over = threading.Event()

    def pump(stream, name):
        try:
            while True:
                block = stream.read1(65536) if hasattr(stream, "read1") else stream.read(65536)
                if not block:
                    return
                buf = bufs[name]
                if len(buf) + len(block) > cap:
                    buf += block[: max(0, cap - len(buf))]
                    over.set()
                    return
                buf += block
        except (OSError, ValueError):
            return

    threads = [threading.Thread(target=pump, args=(s, n), daemon=True)
               for s, n in ((process.stdout, "out"), (process.stderr, "err")) if s is not None]
    for t in threads:
        t.start()
    deadline = time.monotonic() + max(0.1, float(timeout))
    status = "ok"
    while process.poll() is None:
        if over.is_set():
            status = "overflow"
        elif cancel_event is not None and cancel_event.is_set():
            status = "cancelled"
        elif time.monotonic() >= deadline:
            status = "timeout"
        if status != "ok":
            kill(process)
            break
        time.sleep(0.02)
    process.wait()
    for t in threads:
        t.join(2)
    if status == "ok" and over.is_set():
        status = "overflow"
    return bytes(bufs["out"]), bytes(bufs["err"]), status
