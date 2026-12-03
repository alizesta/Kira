import unittest

from kira.app.voice_application import VoiceApplicationService


class PartialTranscriptTests(unittest.TestCase):
    def test_listener_partial_is_forwarded_as_text(self):
        service = object.__new__(VoiceApplicationService)
        seen = []
        service.listener = service.stopping_listener = None
        service.on_partial = seen.append
        service._on_listener_partial("سلا")
        service._on_listener_partial(None)
        self.assertEqual(seen, ["سلا", ""])


if __name__ == "__main__":
    unittest.main()
