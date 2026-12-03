from __future__ import annotations

from types import SimpleNamespace

from kira.ui.page_registry import PageRegistry
from kira.ui.web_shell import KiraShellApi


class _Tray:
    def __init__(self, visible=True):
        self.visible = visible
        self.notifications = []

    def isVisible(self):
        return self.visible

    def showMessage(self, title, message):
        self.notifications.append((title, message))


class _Lifecycle:
    def __init__(self, window):
        self.window = window
        self.hidden = False
        self.toggles = 0

    def hide_to_tray(self):
        self.hidden = True
        self.window.visible = False

    def toggle_main_window(self):
        self.toggles += 1
        self.window.visible = not self.window.visible


class _Runtime:
    def __init__(self):
        self.toggles = 0

    def toggle_companion(self):
        self.toggles += 1


class _Controllers:
    def __init__(self, lifecycle, runtime):
        self.items = {"lifecycle": lifecycle, "runtime": runtime}

    def require(self, name):
        return self.items[name]


class _Window:
    def __init__(self):
        self.visible = True
        tray = _Tray()
        self.lifecycle = _Lifecycle(self)
        self.runtime = _Runtime()
        self.presentation_context = SimpleNamespace(
            views=SimpleNamespace(tray=tray),
            controllers=_Controllers(self.lifecycle, self.runtime),
        )

    def isVisible(self):
        return self.visible


def test_native_shell_tray_companion_and_notification_actions():
    window = _Window()
    registry = PageRegistry()
    api = KiraShellApi(registry, window)

    assert api.hasSystemTray() is True
    assert api.hideToTray() is True
    assert window.lifecycle.hidden is True
    assert window.isVisible() is False

    assert api.toggleCompanion() is True
    assert window.runtime.toggles == 1

    assert api.showNotification("Kira", "A response is ready.") is True
    assert window.presentation_context.views.tray.notifications == [
        ("Kira", "A response is ready.")
    ]


def test_native_shell_navigation_and_hidden_tray_fail_closed():
    window = _Window()
    registry = PageRegistry()
    api = KiraShellApi(registry, window)

    assert api.navigate("settings") is True
    assert registry.active_page == "settings"
    assert api.navigate("unknown-page") is False
    assert registry.active_page == "settings"

    window.presentation_context.views.tray.visible = False
    assert api.hasSystemTray() is False
    assert api.hideToTray() is False
    assert api.showNotification("Kira", "Hello") is False


def test_native_shell_notification_bounds_payload():
    window = _Window()
    api = KiraShellApi(PageRegistry(), window)

    long_title = "T" * 100
    long_message = "M" * 700
    assert api.showNotification(long_title, long_message) is True
    title, message = window.presentation_context.views.tray.notifications[-1]
    assert len(title) == 64
    assert len(message) == 512
