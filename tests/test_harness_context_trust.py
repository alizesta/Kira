import unittest

from kira.domain.chat import ContextResult


class TrustTests(unittest.TestCase):
    def test_segments_carry_trust_labels(self):
        r = ContextResult("p", (), "kira", 0, segments=("base", "memory", "history_summary", "unknown"))
        self.assertEqual(r.trust, {"base": "trusted", "memory": "data", "history_summary": "data", "unknown": "data"})


if __name__ == "__main__":
    unittest.main()
