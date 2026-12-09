"""Kira application entry point.

Desktop composition is owned by :mod:`kira.ui.bootstrap`. The desktop
window is assembled from feature-oriented UI mixins in :mod:`kira.ui.main_window`.
"""
from __future__ import annotations


def main() -> None:
    """Start Kira through the application composition root."""
    # Record the entrypoint before importing the Qt composition graph. This is
    # intentionally best-effort so diagnostics can never prevent normal launch.
    try:
        from .startup_health import signal_startup_progress

        signal_startup_progress("entrypoint_importing_bootstrap")
    except Exception:  # noqa: BLE001 - startup diagnostics are never authoritative
        pass

    from .ui.bootstrap import run_application

    run_application()


def __getattr__(name: str):
    """Lazy compatibility export for callers importing MainWindow."""
    if name == "MainWindow":
        from .ui.main_window import MainWindow

        return MainWindow
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


if __name__ == "__main__":
    main()
