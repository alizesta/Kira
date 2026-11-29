import unittest
from kira.emotion.rust_rollout import RustRollout

class RustRolloutTests(unittest.TestCase):
    def test_disabled_routes_python(self):
        self.assertEqual(RustRollout().dispatch("kira", lambda: "py", lambda: "rs"), ("py", "python"))

    def test_enabled_routes_rust(self):
        self.assertEqual(RustRollout({"kira": True}).dispatch("kira", lambda: "py", lambda: "rs"), ("rs", "rust"))

    def test_rust_failure_fallback_and_character_disable(self):
        logs = []
        rollout = RustRollout({"kira": True, "ren": True}, lambda cid, err: logs.append(cid))
        def fail():
            raise RuntimeError("native error")
        self.assertEqual(rollout.dispatch("kira", lambda: "py", fail), ("py", "python_fallback"))
        self.assertFalse(rollout.is_enabled("kira"))
        self.assertTrue(rollout.is_enabled("ren"))
        self.assertEqual(logs, ["kira"])

    def test_python_exception_propagates(self):
        rollout = RustRollout({"kira": True})
        def fail():
            raise ValueError("python error")
        with self.assertRaisesRegex(ValueError, "python error"):
            rollout.dispatch("kira", fail, lambda: "rs")
        self.assertTrue(rollout.is_enabled("kira"))

    def test_id_and_flag_validation(self):
        rollout = RustRollout()
        with self.assertRaises(ValueError): rollout.set_enabled("../kira", True)
        with self.assertRaises(TypeError): rollout.set_enabled("kira", 1)

    def test_manual_disable_isolated(self):
        rollout = RustRollout({"kira": True, "ren": True})
        rollout.disable("kira")
        self.assertFalse(rollout.is_enabled("kira"))
        self.assertTrue(rollout.is_enabled("ren"))

if __name__ == "__main__":
    unittest.main()
