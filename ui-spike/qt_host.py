"""Owner-run PySide6/QtWebEngine host for the UI platform spike."""
from __future__ import annotations

import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT))

from PySide6.QtCore import QUrl
from PySide6.QtWidgets import QApplication, QComboBox, QLabel, QMainWindow, QVBoxLayout, QWidget
from PySide6.QtWebEngineWidgets import QWebEngineView

from kira.winfx import apply_effect, supported


class SpikeWindow(QMainWindow):
    def __init__(self, index: Path) -> None:
        super().__init__()
        self.setWindowTitle("Kira UI - QtWebEngine spike")
        self.resize(1440, 900)

        root = QWidget(self)
        layout = QVBoxLayout(root)
        controls = QWidget(root)
        from PySide6.QtWidgets import QHBoxLayout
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
        self.view.load(QUrl.fromLocalFile(str(index)))
        layout.addWidget(self.view, 1)
        self.setCentralWidget(root)

    def apply_window_effect(self, effect: str) -> None:
        accepted = apply_effect(int(self.winId()), effect)
        self.support_label.setText(
            f"DWM request accepted: {effect}" if accepted
            else f"DWM request not accepted: {effect}"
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
