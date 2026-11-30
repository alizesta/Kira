"""Regression contract for restoration of character identity after session callbacks."""
import ast
import unittest
from pathlib import Path


class SessionContextRestoreContract(unittest.TestCase):
    def test_as_restores_settings_from_surviving_session_not_stale_previous_id(self):
        source = Path(__file__).resolve().parents[1] / "kira" / "ui" / "main_window_session.py"
        tree = ast.parse(source.read_text(encoding="utf-8"))
        method = next(
            node for node in ast.walk(tree)
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name == "_as"
        )
        assignments = [
            node for node in ast.walk(method)
            if isinstance(node, ast.Assign)
            and any(isinstance(target, ast.Subscript) for target in node.targets)
        ]
        identity_restore = [
            node for node in assignments
            if isinstance(node.value, ast.Attribute)
            and node.value.attr == "cid"
            and isinstance(node.value.value, ast.Name)
            and node.value.value.id == "restored"
        ]
        self.assertTrue(identity_restore, "settings active_character_id must restore from surviving session.cid")
        self.assertNotIn("prev_cid", ast.unparse(method), "stale previous identity must not be restored")


if __name__ == "__main__":
    unittest.main()
