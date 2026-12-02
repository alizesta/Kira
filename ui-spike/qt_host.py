"""Owner-run PySide6/QtWebEngine host. Build ui-spike first."""
from pathlib import Path
import sys
from PySide6.QtCore import QUrl
from PySide6.QtWidgets import QApplication
from PySide6.QtWebEngineWidgets import QWebEngineView

def main() -> int:
    index = Path(__file__).resolve().parent / "dist" / "index.html"
    if not index.is_file():
        raise SystemExit("Build the frontend first: npm install && npm run build")
    app = QApplication(sys.argv)
    view = QWebEngineView()
    view.setWindowTitle("Kira UI - QtWebEngine spike")
    view.resize(1440, 900)
    view.load(QUrl.fromLocalFile(str(index)))
    view.show()
    return app.exec()

if __name__ == "__main__":
    raise SystemExit(main())
