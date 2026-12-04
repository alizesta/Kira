from kira.harness.dispatcher import Dispatcher
from kira.tools.registry import OK, ERROR, DENIED, ToolResult


class _Registry:
    access = None

    def __init__(self, status):
        self.status, self.calls = status, 0

    def execute(self, name, args, confirmed=False):
        self.calls += 1
        return ToolResult(name, self.status, "x", args)


def test_repeated_failure_is_blocked():
    reg = _Registry(ERROR)
    d = Dispatcher(reg)
    results = [d.execute("t", {"a": 1}) for _ in range(3)]
    assert reg.calls == 2 and results[-1].status == DENIED


def test_failed_verification_is_not_success():
    d = Dispatcher(_Registry(OK), {"t": lambda args, result: False})
    assert d.execute("t", {}).status == ERROR
