import os
import unittest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtWidgets import QApplication, QFrame, QVBoxLayout, QWidget

from kira.ui import card_sheen

_APP = QApplication.instance() or QApplication([])


class CardSheenTests(unittest.TestCase):
    def test_install_adds_one_sheen_per_card_behind_content_and_is_idempotent(self):
        page = QWidget()
        layout = QVBoxLayout(page)
        chat = QFrame(page)
        chat.setObjectName("chatCard")
        side = QWidget(page)
        side.setObjectName("dashLeft")
        layout.addWidget(chat)
        layout.addWidget(side)
        self.assertEqual(card_sheen.install(page), 2)
        self.assertEqual(card_sheen.install(page), 0)
        page.resize(400, 300)
        page.show()
        _APP.processEvents()
        sheens = page.findChildren(card_sheen.CardSheen)
        self.assertEqual(len(sheens), 2)
        self.assertEqual({s.mode for s in sheens}, {"acrylic", "panel"})
        for s in sheens:
            self.assertEqual(s.size(), s.parentWidget().size())
            self.assertTrue(s.testAttribute(__import__("PySide6.QtCore", fromlist=["Qt"]).Qt.WA_TransparentForMouseEvents))
        pix = chat.grab()                                          # painting must not raise
        self.assertFalse(pix.isNull())


if __name__ == "__main__":
    unittest.main()
