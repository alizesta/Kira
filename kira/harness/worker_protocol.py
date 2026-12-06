"""Bounded, versioned, authenticated worker IPC frames (HNS-112)."""
from __future__ import annotations

import hashlib
import hmac
import json
import time

VERSION = 1
MAX_FRAME = 1_000_000


class ProtocolError(ValueError):
    pass


def _mac(key: bytes, body: bytes) -> str:
    return hmac.new(key, body, hashlib.sha256).hexdigest()


def encode(key: bytes, run_id: str, seq: int, kind: str, payload: dict, deadline: float) -> bytes:
    body = json.dumps({"v": VERSION, "run": run_id, "seq": seq, "kind": kind, "deadline": deadline, "payload": payload},
                      sort_keys=True, separators=(",", ":")).encode()
    frame = json.dumps({"body": body.decode(), "mac": _mac(key, body)}).encode()
    if len(frame) > MAX_FRAME:
        raise ProtocolError("قاب بیش از حد بزرگ است.")
    return frame


class Receiver:
    """Rejects bad MAC, wrong run/version, replayed or skipped sequence and expired deadlines."""

    def __init__(self, key: bytes, run_id: str, clock=time.time):
        self.key, self.run_id, self._clock, self._next = key, run_id, clock, 0

    def decode(self, frame: bytes) -> dict:
        if len(frame) > MAX_FRAME:
            raise ProtocolError("قاب بیش از حد بزرگ است.")
        try:
            outer = json.loads(frame)
            body = outer["body"].encode()
            mac = outer["mac"]
            msg = json.loads(body)
        except (ValueError, KeyError, TypeError, AttributeError):
            raise ProtocolError("قاب نامعتبر است.") from None
        if not hmac.compare_digest(_mac(self.key, body), str(mac)):
            raise ProtocolError("احراز هویت قاب ناموفق بود.")
        if msg.get("v") != VERSION:
            raise ProtocolError("نسخه پروتکل ناسازگار است.")
        if msg.get("run") != self.run_id:
            raise ProtocolError("Run نامطابق است.")
        if msg.get("seq") != self._next:
            raise ProtocolError("ترتیب پیام نامعتبر است.")
        if float(msg.get("deadline", 0)) < self._clock():
            raise ProtocolError("مهلت پیام گذشته است.")
        self._next += 1
        return msg
