"""The Harness needs its native core (budgets, repeat guard, RunStore). A missing core is one clear error, never a
half-working fallback that fails later inside a turn."""


class HarnessUnavailable(RuntimeError):
    pass


def core():
    try:
        import kira_harness_core
    except ImportError as exc:
        raise HarnessUnavailable("هستهٔ بومی Harness (kira_harness_core) نصب نیست؛ آن را با maturin بساز یا نسخهٔ کامل را نصب کن.") from exc
    return kira_harness_core
