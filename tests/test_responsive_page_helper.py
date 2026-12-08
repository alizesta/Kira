"""Regression tests for settings-page scroll viewport sizing."""
import os
import unittest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtWidgets import QApplication, QLabel, QScrollArea, QSizePolicy, QVBoxLayout, QWidget

from kira.ui.pages._responsive_page_helper import normalize_page_widget

_APP = QApplication.instance() or QApplication([])


def make_scroll_page():
    area = QScrollArea()
    area.setWidgetResizable(True)
    area.setVerticalScrollBarPolicy(__import__("PySide6.QtCore", fromlist=["Qt"]).Qt.ScrollBarAsNeeded)

    content = QWidget()
    layout = QVBoxLayout(content)
    for index in range(18):
        label = QLabel(f"Setting group {index + 1}")
        label.setMinimumHeight(34)
        layout.addWidget(label)
    area.setWidget(content)
    return area, content


class ResponsivePageScrollTests(unittest.TestCase):
    def test_normalizing_a_scroll_page_keeps_the_viewport_expanding(self):
        area, content = make_scroll_page()
        normalize_page_widget(area)

        self.assertEqual(
            area.sizePolicy().verticalPolicy(),
            QSizePolicy.Policy.Expanding,
        )
        self.assertEqual(
            content.sizePolicy().verticalPolicy(),
            QSizePolicy.Policy.Minimum,
        )
        self.assertEqual(
            area.verticalScrollBarPolicy(),
            __import__("PySide6.QtCore", fromlist=["Qt"]).Qt.ScrollBarAsNeeded,
        )

    def test_long_settings_content_remains_reachable_after_normalization(self):
        host = QWidget()
        layout = QVBoxLayout(host)
        area, _content = make_scroll_page()
        normalize_page_widget(area)
        layout.addWidget(area)

        host.resize(420, 230)
        host.show()
        _APP.processEvents()

        scrollbar = area.verticalScrollBar()
        self.assertGreater(
            scrollbar.maximum(),
            0,
            "settings content taller than the viewport must create a vertical scroll range",
        )
        scrollbar.setValue(scrollbar.maximum())
        _APP.processEvents()
        self.assertEqual(scrollbar.value(), scrollbar.maximum())
        host.close()
        area.deleteLater()
        host.deleteLater()
        _APP.processEvents()

    def test_non_scroll_content_still_gets_fluid_sizing(self):
        content = QWidget()
        QVBoxLayout(content).addWidget(QLabel("ordinary page"))
        normalize_page_widget(content)
        self.assertEqual(
            content.sizePolicy().verticalPolicy(),
            QSizePolicy.Policy.Minimum,
        )


if __name__ == "__main__":
    unittest.main()
