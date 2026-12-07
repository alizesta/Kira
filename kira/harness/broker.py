"""The one ExecutionBroker (HNS-105/106/110): an already-authorized process request runs through the existing bounded runner.
It decides nothing about permission and adds no second shell runner."""
from __future__ import annotations

import os
import re
import secrets
import sys
import time
from dataclasses import dataclass

from ..auto_agent_process import run_bounded_process
from ..tools.registry import redact_secrets
from .contracts.result import Outcome
from .isolation import Tier, allowed
from .worker_protocol import ProtocolError, Receiver, encode
from .worker_budget import BudgetExhausted, WorkerBudget, check

_SECRET_ENV = re.compile(r"(KEY|TOKEN|SECRET|PASSWORD|PASSWD|CREDENTIAL)", re.I)
MAX_TIMEOUT, MAX_OUTPUT = 600, 1_000_000


@dataclass(frozen=True)
class ProcessRequest:
    argv: tuple
    cwd: str
    timeout: int = 60
    max_output: int = 100_000
    run_id: str = ""
    capability: str = "validate"       # isolation tier is decided by capability (HNS-113)
    env: tuple | None = None            # extra (key, value) pairs, applied after secret scrubbing
    max_observation: int = 0            # 0 = same as max_output


@dataclass(frozen=True)
class BrokerResult:
    outcome: Outcome
    text: str = ""
    code: int | None = None


class ExecutionBroker:
    def __init__(self, authorize, should_stop=lambda: False, budget: WorkerBudget | None = None,
                 available: Tier = Tier.PROCESS):
        self.available = available
        self.budget = budget or WorkerBudget(cpu_seconds=MAX_TIMEOUT, output_bytes=MAX_OUTPUT)
        self.authorize, self.should_stop = authorize, should_stop       # authorize(request) -> bool, from the policy gate

    def run(self, request: ProcessRequest) -> BrokerResult:
        if not request.argv or not request.cwd or not os.path.isdir(request.cwd):
            return BrokerResult(Outcome.FAILED, "درخواست اجرا ناقص یا پوشه‌ی کار نامعتبر است.")
        try:
            if request.timeout < 1 or request.max_output < 1:
                raise BudgetExhausted("limits", "non-positive", "1")
            check(self.budget, cpu_seconds=request.timeout, output_bytes=request.max_output)
        except BudgetExhausted:
            return BrokerResult(Outcome.DENIED, "سقف زمان یا خروجی خارج از محدوده‌ی مجاز است.")   # never silently unbounded
        if not allowed(request.capability, self.available):
            return BrokerResult(Outcome.DENIED, "سطح ایزوله‌سازی لازم برای این کار در دسترس نیست.")
        if not self.authorize(request):
            return BrokerResult(Outcome.DENIED, "این اجرا مجوز سیاست مرکزی ندارد.")
        env = {k: v for k, v in os.environ.items() if not _SECRET_ENV.search(k)}
        env.update(dict(request.env or ()))
        try:
            res = run_bounded_process(list(request.argv), cwd=request.cwd, env=env, should_stop=self.should_stop,
                                      timeout=request.timeout, max_capture_bytes=request.max_output,
                                      max_observation=request.max_observation or request.max_output, redact=redact_secrets)
        except OSError as exc:
            return BrokerResult(Outcome.UNAVAILABLE, f"اجرا ممکن نشد: {type(exc).__name__}")
        return self._map(res)

    @staticmethod
    def _map(res) -> BrokerResult:
        code, text = res
        if "(با Stop متوقف شد)" in text:
            return BrokerResult(Outcome.CANCELLED, text)
        if code == -1 and "ثانیه متوقف شد)" in text:
            return BrokerResult(Outcome.TIMEOUT, text)
        return BrokerResult(Outcome.SUCCESS if code == 0 else Outcome.FAILED, text, code)

    def call_worker(self, run_id: str, cwd: str, kind: str, payload: dict, timeout: int = 30) -> dict | None:
        """Host the protocol worker (HNS-112): send one authenticated frame, accept only an authenticated, ordered reply."""
        key = secrets.token_bytes(32)
        frame = encode(key, run_id, 0, kind, payload, time.time() + timeout)
        req = ProcessRequest((sys.executable, "-m", "kira.harness.worker_main"), cwd, timeout=timeout, run_id=run_id,
                             env=(("KIRA_WORKER_SECRET", key.hex()), ("KIRA_WORKER_RUN", run_id),
                                  ("KIRA_WORKER_FRAME", frame.decode())))
        res = self.run(req)
        if res.outcome != Outcome.SUCCESS:
            return None
        receiver = Receiver(key, run_id)
        receiver._next = 1                                   # the worker's reply is frame 1
        try:
            return receiver.decode(res.text.strip().splitlines()[-1].encode())
        except (ProtocolError, IndexError):
            return None
