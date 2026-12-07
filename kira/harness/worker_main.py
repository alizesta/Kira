"""Reference protocol worker (HNS-112). The broker starts it; it speaks only worker_protocol frames and spawns nothing."""
from __future__ import annotations

import os
import sys
import time

from .worker_protocol import ProtocolError, Receiver, encode

HANDLERS = {"ping": lambda payload: {"pong": True}, "echo": lambda payload: {"echo": payload}}


def main(environ=os.environ, out=sys.stdout) -> int:
    key = bytes.fromhex(environ.get("KIRA_WORKER_SECRET", ""))
    run_id = environ.get("KIRA_WORKER_RUN", "")
    try:
        msg = Receiver(key, run_id).decode(environ.get("KIRA_WORKER_FRAME", "").encode())
    except (ProtocolError, ValueError) as exc:
        out.write(f"refused: {exc}\n")
        return 2
    handler = HANDLERS.get(msg["kind"])
    if handler is None:
        out.write("refused: unknown kind\n")
        return 3
    out.write(encode(key, run_id, 1, "result", handler(msg["payload"]), time.time() + 30).decode() + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
