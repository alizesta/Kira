"""Opt-in PySide6 WebEngine shell with a safe legacy-UI rollback path."""
from __future__ import annotations

import logging
import os
from pathlib import Path
from typing import Any

from PySide6.QtCore import QObject, QUrl, Qt, Signal, Slot
from PySide6.QtGui import QGuiApplication, QKeySequence, QShortcut
from PySide6.QtWidgets import QVBoxLayout, QWidget

from .page_registry import PageRegistry

try:
    from PySide6.QtWebChannel import QWebChannel
    from PySide6.QtWebEngineCore import QWebEnginePage, QWebEngineSettings
    from PySide6.QtWebEngineWidgets import QWebEngineView
except ImportError:  # The legacy desktop UI must remain usable without QtWebEngine.
    QWebChannel = None
    QWebEnginePage = None
    QWebEngineSettings = None
    QWebEngineView = None


WEB_ENGINE_AVAILABLE = QWebEngineView is not None
from ..config import save_settings

_LOG = logging.getLogger("kira.ui.web_shell")
_REPO_ROOT = Path(__file__).resolve().parents[2]
_DEFAULT_BUNDLE = _REPO_ROOT / "ui-spike" / "dist" / "index.html"


def requested_ui_engine(settings: dict[str, Any] | None = None) -> str:
    """Resolve the opt-in engine setting; unknown values fail closed to legacy."""
    override = str(os.environ.get("KIRA_UI_ENGINE") or "").strip().lower()
    configured = override or str((settings or {}).get("ui_engine", "legacy")).strip().lower()
    return configured if configured in {"legacy", "web"} else "legacy"


class KiraShellApi(QObject):
    """Expose native page navigation and lifecycle state to the bundled frontend."""

    pageChanged = Signal(str)
    pageLifecycleChanged = Signal(str, bool)

    def __init__(self, registry: PageRegistry, window, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._registry = registry
        self._window = window

    def _context(self):
        return getattr(self._window, "presentation_context", None)

    @Slot(result=bool)
    def hasSystemTray(self) -> bool:
        context = self._context()
        tray = getattr(getattr(context, "views", None), "tray", None)
        try:
            return bool(tray is not None and tray.isVisible())
        except RuntimeError:
            return False

    @Slot(result=bool)
    def hideToTray(self) -> bool:
        if not self.hasSystemTray():
            return False
        try:
            self._context().controllers.require("lifecycle").hide_to_tray()
            return not self._window.isVisible()
        except (AttributeError, RuntimeError, KeyError):
            return False

    @Slot(result=bool)
    def toggleMainWindow(self) -> bool:
        try:
            self._context().controllers.require("lifecycle").toggle_main_window()
            return True
        except (AttributeError, RuntimeError, KeyError):
            return False

    @Slot(result=bool)
    def toggleCompanion(self) -> bool:
        try:
            self._context().controllers.require("runtime").toggle_companion()
            return True
        except (AttributeError, RuntimeError, KeyError):
            return False

    @Slot(str, result=bool)
    def copyText(self, value: str) -> bool:
        text = str(value or "")
        if not text or len(text) > 4_000_000:
            return False
        try:
            clipboard = QGuiApplication.clipboard()
            if clipboard is None:
                return False
            clipboard.setText(text)
            return True
        except RuntimeError:
            return False

    @Slot(str, str, result=bool)
    def showNotification(self, title: str, message: str) -> bool:
        context = self._context()
        tray = getattr(getattr(context, "views", None), "tray", None)
        if tray is None:
            return False
        safe_title = str(title or "Kira")[:64]
        safe_message = str(message or "")[:512]
        if not safe_message:
            return False
        try:
            if not tray.isVisible():
                return False
            tray.showMessage(safe_title, safe_message)
            return True
        except RuntimeError:
            return False

    @Slot(str, result=bool)
    def navigate(self, page_id: str) -> bool:
        if not self._registry.activate(page_id):
            return False
        self.pageChanged.emit(page_id)
        return True

    @Slot(str, bool)
    def notifyPageLifecycle(self, page_id: str, active: bool) -> None:
        if active:
            self._registry.activate(page_id)
        else:
            self._registry.deactivate(page_id)
        self.pageLifecycleChanged.emit(page_id, bool(active))


if WEB_ENGINE_AVAILABLE:
    class _LocalBundlePage(QWebEnginePage):
        """Allow only local bundle navigation and Qt's internal WebChannel script."""

        def __init__(self, bundle_root: Path, parent=None) -> None:
            super().__init__(parent)
            self._bundle_root = bundle_root.resolve()

        def acceptNavigationRequest(self, url, navigation_type, is_main_frame):
            if url.scheme() == "qrc" or url.toString() == "about:blank":
                return True
            if not url.isLocalFile():
                return False
            try:
                Path(url.toLocalFile()).resolve().relative_to(self._bundle_root)
                return True
            except (OSError, ValueError):
                return False


    class WebShell(QWidget):
        """Own one local WebEngine view and its native bridge objects."""

        def __init__(
            self,
            window,
            bridge_runtime,
            bundle_index: Path = _DEFAULT_BUNDLE,
        ) -> None:
            super().__init__(window)
            self._closed = False
            self._fallback_callback = None
            self._bundle_index = Path(bundle_index).resolve()
            self.page_registry = PageRegistry()

            root = QVBoxLayout(self)
            root.setContentsMargins(0, 0, 0, 0)
            root.setSpacing(0)

            from .custom_window_frame import create_custom_title_bar

            root.addWidget(create_custom_title_bar(window, self))
            self.view = QWebEngineView(self)
            self.page = _LocalBundlePage(self._bundle_index.parent, self.view)
            self.view.setPage(self.page)

            web_settings = self.view.settings()
            # The bundle is an ES module loaded over file://; without file access
            # Chromium blocks its sibling assets and the page stays blank.
            # Navigation stays confined to the bundle and remote access is off.
            web_settings.setAttribute(
                QWebEngineSettings.WebAttribute.LocalContentCanAccessFileUrls,
                True,
            )
            web_settings.setAttribute(
                QWebEngineSettings.WebAttribute.LocalContentCanAccessRemoteUrls,
                False,
            )

            self.channel = QWebChannel(self.page)
            self.kira_bridge = bridge_runtime.create_qwebchannel_object(self.view)
            self.shell_api = KiraShellApi(self.page_registry, window, self.view)
            self.channel.registerObject("kiraBridge", self.kira_bridge)
            self.channel.registerObject("kiraShell", self.shell_api)
            self.page.setWebChannel(self.channel)

            self.view.loadFinished.connect(self._on_load_finished)
            root.addWidget(self.view, 1)
            self.view.load(QUrl.fromLocalFile(str(self._bundle_index)))

        def set_fallback_callback(self, callback) -> None:
            self._fallback_callback = callback

        def _on_load_finished(self, ok: bool) -> None:
            if self._closed:
                return
            if not ok:
                if callable(self._fallback_callback):
                    self._fallback_callback("The bundled WebShell page failed to load")
                return

            script = """
            (() => {
              const tag = document.createElement('script');
              tag.src = 'qrc:///qtwebchannel/qwebchannel.js';
              tag.onload = () => new QWebChannel(qt.webChannelTransport, channel => {
                window.kiraBridge = channel.objects.kiraBridge;
                const nativeShell = channel.objects.kiraShell;
                const invokeShell = (method, ...args) => new Promise((resolve, reject) => {
                  try {
                    nativeShell[method](...args, result => resolve(result));
                  } catch (error) {
                    reject(error);
                  }
                });
                window.kiraShell = {
                  pageChanged: nativeShell.pageChanged,
                  pageLifecycleChanged: nativeShell.pageLifecycleChanged,
                  navigate: pageId => invokeShell('navigate', pageId),
                  hasSystemTray: () => invokeShell('hasSystemTray'),
                  hideToTray: () => invokeShell('hideToTray'),
                  toggleMainWindow: () => invokeShell('toggleMainWindow'),
                  toggleCompanion: () => invokeShell('toggleCompanion'),
                  copyText: value => invokeShell('copyText', value),
                  showNotification: (title, message) => invokeShell('showNotification', title, message),
                  notifyPageLifecycle: (pageId, active) => nativeShell.notifyPageLifecycle(pageId, active)
                };
                window.kiraShell.pageChanged.connect(pageId => window.dispatchEvent(
                  new CustomEvent('kira-shell-navigate', {detail: {pageId}})
                ));
                window.kiraBridge.eventReceived.connect(raw => {
                  try {
                    window.dispatchEvent(new CustomEvent('kira-bridge-event', {
                      detail: JSON.parse(raw)
                    }));
                  } catch (_) {}
                });
                window.dispatchEvent(new Event('kira-qt-bridge-ready'));
              });
              document.head.appendChild(tag);
            })();
            """
            self.page.runJavaScript(script)

        def shutdown(self) -> None:
            if self._closed:
                return
            self._closed = True
            self.view.stop()
            self.kira_bridge.close()
            self.channel.deregisterObject(self.kira_bridge)
            self.channel.deregisterObject(self.shell_api)
            self.channel.deleteLater()
else:
    class WebShell:
        def __init__(self, *args, **kwargs) -> None:
            raise RuntimeError("PySide6 QtWebEngine is not installed")


def _set_shortcuts_enabled(shortcuts, enabled: bool) -> None:
    for shortcut in shortcuts or ():
        try:
            shortcut.setEnabled(bool(enabled))
        except RuntimeError:
            pass


def rollback_web_shell(window, reason: str = "WebShell rollback requested") -> bool:
    """Restore the exact legacy central widget without rebuilding application services."""
    shell = getattr(window, "_web_shell", None)
    legacy = getattr(window, "_legacy_central_widget", None)
    if shell is None or legacy is None:
        return False

    current = window.takeCentralWidget()
    if current is not None:
        current.setParent(None)
    shell.shutdown()
    shell.deleteLater()

    window.setCentralWidget(legacy)
    window._legacy_central_widget = None
    window._web_shell = None
    window._ui_engine_active = "legacy"
    _set_shortcuts_enabled(getattr(window, "_legacy_ui_shortcuts", ()), True)
    _set_shortcuts_enabled(getattr(window, "_web_ui_shortcuts", ()), False)
    _LOG.warning("WebShell rolled back to legacy UI: %s", reason)
    return True


def install_web_shell(
    window,
    bridge_runtime,
    *,
    settings: dict[str, Any] | None = None,
) -> bool:
    """Replace only the central widget when WebShell is explicitly requested."""
    if requested_ui_engine(settings) != "web":
        window._ui_engine_active = "legacy"
        return False
    if not WEB_ENGINE_AVAILABLE:
        _LOG.warning(
            "ui_engine=web requested but PySide6 QtWebEngine is unavailable; using legacy UI"
        )
        window._ui_engine_active = "legacy"
        return False
    if not _DEFAULT_BUNDLE.is_file():
        _LOG.warning("ui_engine=web requested but %s is missing; using legacy UI", _DEFAULT_BUNDLE)
        window._ui_engine_active = "legacy"
        return False

    legacy = window.takeCentralWidget()
    if legacy is None:
        _LOG.error("Cannot install WebShell: legacy central widget is missing")
        window._ui_engine_active = "legacy"
        return False

    try:
        shell = WebShell(window, bridge_runtime)
    except Exception:
        window.setCentralWidget(legacy)
        _LOG.exception("Could not initialize WebShell; keeping legacy UI")
        window._ui_engine_active = "legacy"
        return False

    window._legacy_central_widget = legacy
    window._web_shell = shell
    window.setCentralWidget(shell)
    window._ui_engine_active = "web"
    _set_shortcuts_enabled(getattr(window, "_legacy_ui_shortcuts", ()), False)

    shortcuts = []
    for index, page_id in enumerate(("chat", "memories", "voice", "settings"), start=1):
        shortcut = QShortcut(QKeySequence(f"Ctrl+{index}"), window)
        shortcut.setContext(Qt.ShortcutContext.WindowShortcut)
        shortcut.activated.connect(lambda target=page_id: shell.shell_api.navigate(target))
        shortcuts.append(shortcut)

    focus = QShortcut(QKeySequence("Ctrl+L"), window)
    focus.setContext(Qt.ShortcutContext.WindowShortcut)
    focus.activated.connect(
        lambda: shell.page.runJavaScript(
            "document.querySelector('input,textarea,[contenteditable=true]')?.focus()"
        )
    )
    shortcuts.append(focus)

    stop = QShortcut(QKeySequence("Esc"), window)
    stop.setContext(Qt.ShortcutContext.WindowShortcut)
    stop.activated.connect(
        lambda: window.presentation_context.views.gen_stop_btn.click()
        if window.presentation_context.views.gen_stop_btn.isVisible()
        and window.presentation_context.views.gen_stop_btn.isEnabled()
        else None
    )
    shortcuts.append(stop)

    window._web_ui_shortcuts = shortcuts
    shell.set_fallback_callback(lambda reason: rollback_web_shell(window, reason))
    return True


def _switch_ui_engine(
    window,
    engine: str,
    bridge_runtime=None,
    settings: dict[str, Any] | None = None,
) -> bool:
    """Switch between WebShell and the retained legacy surface without rebuilding Core."""
    target = str(engine or "").strip().lower()
    if target not in {"legacy", "web"}:
        return False

    active_settings = settings or window.presentation_context.services.settings
    if target == "legacy":
        if getattr(window, "_web_shell", None) is not None:
            rollback_web_shell(window, "ui_engine switched to legacy")
        active_settings["ui_engine"] = "legacy"
        window._ui_engine_active = "legacy"
        return True

    if getattr(window, "_web_shell", None) is not None:
        active_settings["ui_engine"] = "web"
        return True

    runtime = bridge_runtime or getattr(window, "_ui_bridge_runtime", None)
    if runtime is None:
        return False

    active_settings["ui_engine"] = "web"
    if install_web_shell(window, runtime, settings=active_settings):
        return True

    active_settings["ui_engine"] = "legacy"
    window._ui_engine_active = "legacy"
    return False


def switch_ui_engine(
    window,
    engine: str,
    bridge_runtime=None,
    settings: dict[str, Any] | None = None,
) -> bool:
    """Switch surfaces and persist the resulting choice so it survives a restart."""
    if str(engine or "").strip().lower() not in {"legacy", "web"}:
        return False
    active = settings if settings is not None else window.presentation_context.services.settings
    switched = _switch_ui_engine(window, engine, bridge_runtime, active)
    try:
        save_settings(active)
    except Exception:
        _LOG.exception("Could not persist ui_engine selection")
        return False
    return switched
