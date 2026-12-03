"""Owner-run PySide6/QtWebEngine host for the UI platform spike."""
from __future__ import annotations

import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT))

from PySide6.QtCore import QObject, QUrl, Slot
from PySide6.QtWidgets import QApplication, QComboBox, QHBoxLayout, QLabel, QMainWindow, QVBoxLayout, QWidget
from PySide6.QtWebChannel import QWebChannel
from PySide6.QtWebEngineWidgets import QWebEngineView

from kira.winfx import apply_effect, supported
from kira.ui_bridge import FakeCore, QWebChannelBridge


class EchoBridge(QObject):
    @Slot(str, result=str)
    def ping(self, payload: str) -> str:
        return payload


class SpikeWindow(QMainWindow):
    def __init__(self, index: Path) -> None:
        super().__init__()
        self.setWindowTitle("Kira UI - QtWebEngine spike")
        self.resize(1440, 900)

        root = QWidget(self)
        layout = QVBoxLayout(root)
        controls = QWidget(root)
        controls_layout = QHBoxLayout(controls)
        controls_layout.setContentsMargins(8, 4, 8, 4)

        self.effect = QComboBox(controls)
        self.effect.addItems(["off", "mica", "acrylic"])
        self.effect.currentTextChanged.connect(self.apply_window_effect)
        self.support_label = QLabel(
            "DWM system backdrop supported" if supported()
            else "DWM system backdrop unavailable (Windows 11 build 22621+ required)",
            controls,
        )
        controls_layout.addWidget(QLabel("DWM effect:", controls))
        controls_layout.addWidget(self.effect)
        controls_layout.addWidget(self.support_label, 1)
        layout.addWidget(controls)

        self.view = QWebEngineView(root)
        self.channel = QWebChannel(self.view.page())
        self.bridge = EchoBridge(self)
        self.fake_core = FakeCore()
        self.kira_bridge = QWebChannelBridge(
            self.fake_core.dispatcher, self.fake_core.events, self
        )
        self.channel.registerObject("bridge", self.bridge)
        self.channel.registerObject("kiraBridge", self.kira_bridge)
        self.view.page().setWebChannel(self.channel)
        self.view.loadFinished.connect(self.install_channel_script)
        self.view.load(QUrl.fromLocalFile(str(index)))
        layout.addWidget(self.view, 1)
        self.setCentralWidget(root)

    def install_channel_script(self, ok: bool) -> None:
        if not ok:
            return
        script = """
        (() => {
          const tag = document.createElement('script');
          tag.src = 'qrc:///qtwebchannel/qwebchannel.js';
          tag.onload = () => {
            new QWebChannel(qt.webChannelTransport, channel => {
              window.kiraQtBridge = channel.objects.bridge;
              window.kiraBridge = channel.objects.kiraBridge;
              window.dispatchEvent(new Event('kira-qt-bridge-ready'));
            });
          };
          document.head.appendChild(tag);
        })();
        """
        self.view.page().runJavaScript(script)

    def closeEvent(self, event) -> None:
        self.kira_bridge.close()
        self.fake_core.close()
        super().closeEvent(event)

    def apply_window_effect(self, effect: str) -> None:
        completed = apply_effect(int(self.winId()), effect)
        self.support_label.setText(
            f"DWM call completed: {effect}" if completed
            else f"DWM call failed: {effect}"
        )


def main() -> int:
    index = Path(__file__).resolve().parent / "dist" / "index.html"
    if not index.is_file():
        raise SystemExit("Build the frontend first: npm install && npm run build")
    app = QApplication(sys.argv)
    window = SpikeWindow(index)
    window.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
