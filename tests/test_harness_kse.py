import importlib.util
import unittest
from pathlib import Path

from kira.harness.kse_profile import AUDIT_MODULE, CAPABILITIES, PHASES, KseFlow


class T(unittest.TestCase):
    def test_modules_exist(self):
        for m in [*CAPABILITIES.values(), AUDIT_MODULE]:
            self.assertIsNotNone(importlib.util.find_spec(m), m)

    def test_flow(self):
        f = KseFlow("r")
        for p in PHASES[:4]:
            f.advance(p)
        with self.assertRaises(ValueError):
            f.advance("validate")
        with self.assertRaises(PermissionError):
            f.advance("approval") if False else f.advance("approval") or f.advance("stage")
        f.approve()
        for p in PHASES[5:]:
            f.advance(p)
        self.assertTrue(f.finished)

    def test_no_second_orchestrator(self):
        """KSE modules never drive a model or tool loop themselves (HNS-124)."""
        bad = ("ModelGateway", "ToolAgent", "run_planned_turn", "HarnessRuntime(")
        for path in Path("kira/kse").glob("*.py"):
            text = path.read_text(encoding="utf-8")
            for token in bad:
                self.assertNotIn(token, text, f"{path}: {token}")


if __name__ == "__main__":
    unittest.main()
