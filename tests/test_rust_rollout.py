import json
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch

from kira.emotion.rust_rollout import RustRollout, RustRolloutSettingsError


class RustRolloutTests(unittest.TestCase):
    def test_disabled_routes_python(self):
        self.assertEqual(
            RustRollout().dispatch("kira", lambda: "py", lambda: "rs"),
            ("py", "python"),
        )

    def test_enabled_routes_rust(self):
        self.assertEqual(
            RustRollout({"kira": True}).dispatch("kira", lambda: "py", lambda: "rs", lambda _value: True),
            ("rs", "rust"),
        )

    def test_rust_failure_fallback_and_character_disable(self):
        logs = []
        rollout = RustRollout(
            {"kira": True, "ren": True},
            lambda cid, err: logs.append(cid),
        )

        def fail():
            raise RuntimeError("native error")

        self.assertEqual(
            rollout.dispatch("kira", lambda: "py", fail, lambda _value: True),
            ("py", "python_fallback"),
        )
        self.assertFalse(rollout.is_enabled("kira"))
        self.assertTrue(rollout.is_enabled("ren"))
        self.assertEqual(logs, ["kira"])

    def test_python_fallback_exception_propagates(self):
        rollout = RustRollout({"kira": True})

        def rust_fail():
            raise RuntimeError("native error")

        def python_fail():
            raise ValueError("python fallback error")

        with self.assertRaisesRegex(ValueError, "python fallback error"):
            rollout.dispatch("kira", python_fail, rust_fail, lambda _value: True)
        self.assertFalse(rollout.is_enabled("kira"))

    def test_id_and_flag_validation(self):
        rollout = RustRollout()
        with self.assertRaises(ValueError):
            rollout.set_enabled("../kira", True)
        with self.assertRaises(TypeError):
            rollout.set_enabled("kira", 1)

    def test_manual_disable_isolated(self):
        rollout = RustRollout({"kira": True, "ren": True})
        rollout.disable("kira")
        self.assertFalse(rollout.is_enabled("kira"))
        self.assertTrue(rollout.is_enabled("ren"))

    def test_diagnostic_failure_does_not_block_python_fallback(self):
        def broken_diagnostic(_character_id, _error):
            raise RuntimeError("diagnostics unavailable")

        rollout = RustRollout({"kira": True}, broken_diagnostic)

        def fail():
            raise RuntimeError("native unavailable")

        self.assertEqual(
            rollout.dispatch("kira", lambda: "py", fail, lambda _value: True),
            ("py", "python_fallback"),
        )
        self.assertFalse(rollout.is_enabled("kira"))

    def test_character_dispatch_locks_do_not_block_other_characters(self):
        rollout = RustRollout({"kira": True, "ren": True})
        rust_entered = threading.Event()
        release_rust = threading.Event()
        result = []

        def slow_rust():
            rust_entered.set()
            if not release_rust.wait(timeout=2):
                raise TimeoutError("test did not release Rust call")
            return "kira-rust"

        worker = threading.Thread(
            target=lambda: result.append(
                rollout.dispatch("kira", lambda: "kira-python", slow_rust, lambda _value: True)
            )
        )
        worker.start()
        try:
            self.assertTrue(rust_entered.wait(timeout=2))
            # A blocked Kira transition must not serialize Ren's independent state.
            self.assertEqual(
                rollout.dispatch("ren", lambda: "ren-python", lambda: "ren-rust", lambda _value: True),
                ("ren-rust", "rust"),
            )
        finally:
            release_rust.set()
            worker.join(timeout=2)
        self.assertFalse(worker.is_alive())
        self.assertEqual(result, [("kira-rust", "rust")])


    def test_invalid_initial_flags_do_not_partially_persist(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            with self.assertRaises(ValueError):
                RustRollout(
                    {"kira": True, "../ren": True},
                    settings_path=settings,
                )
            self.assertFalse(settings.exists())

    def test_persistent_flags_survive_restart_and_remain_character_scoped(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            first = RustRollout(settings_path=settings)
            self.assertFalse(first.is_enabled("kira"))
            first.set_enabled("kira", True)
            first.set_enabled("ren", False)

            restarted = RustRollout(settings_path=settings)
            # Persisted opt-in is intent only; a fresh process must preflight.
            self.assertTrue(restarted.is_configured("kira"))
            self.assertFalse(restarted.is_enabled("kira"))
            self.assertFalse(restarted.is_configured("ren"))
            self.assertFalse(restarted.is_enabled("ren"))
            self.assertFalse(restarted.is_enabled("mika"))
            self.assertTrue(restarted.activate_persisted("kira", lambda: True))
            self.assertTrue(restarted.is_enabled("kira"))

            restarted.disable("kira")
            after_rollback = RustRollout(settings_path=settings)
            self.assertFalse(after_rollback.is_enabled("kira"))
            self.assertFalse(after_rollback.is_enabled("ren"))

    def test_persisted_enabled_flag_requires_successful_startup_preflight(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            first = RustRollout(settings_path=settings)
            first.set_enabled("kira", True)

            restarted = RustRollout(settings_path=settings)
            self.assertTrue(restarted.is_configured("kira"))
            self.assertFalse(restarted.is_enabled("kira"))
            self.assertFalse(restarted.activate_persisted("kira", lambda: False))
            self.assertFalse(restarted.is_enabled("kira"))
            self.assertFalse(restarted.is_configured("kira"))

            # A fresh controller remains disabled after the rejected opt-in.
            after_rejection = RustRollout(settings_path=settings)
            self.assertFalse(after_rejection.is_enabled("kira"))

    def test_failed_durable_startup_rollback_still_cannot_auto_activate_after_restart(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            RustRollout({"kira": True}, settings_path=settings)

            restarted = RustRollout(settings_path=settings)
            with patch.object(
                restarted, "_persist_flag",
                side_effect=RustRolloutSettingsError("disk unavailable"),
            ):
                self.assertFalse(restarted.activate_persisted("kira", lambda: False))
            self.assertFalse(restarted.is_enabled("kira"))

            # The stale on-disk true is intent only; a new process also starts off.
            after_failed_write = RustRollout(settings_path=settings)
            self.assertTrue(after_failed_write.is_configured("kira"))
            self.assertFalse(after_failed_write.is_enabled("kira"))

    def test_startup_preflight_must_return_literal_true(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            RustRollout({"kira": True}, settings_path=settings)
            restarted = RustRollout(settings_path=settings)
            self.assertFalse(restarted.activate_persisted("kira", lambda: 1))
            self.assertFalse(restarted.is_enabled("kira"))

    def test_rust_failure_persists_character_rollback(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            rollout = RustRollout({"kira": True, "ren": True},
                                  settings_path=settings)

            def rust_fail():
                raise RuntimeError("native failure")

            self.assertEqual(
                rollout.dispatch("kira", lambda: "python", rust_fail,
                                 lambda _value: True),
                ("python", "python_fallback"),
            )
            restarted = RustRollout(settings_path=settings)
            self.assertFalse(restarted.is_enabled("kira"))
            self.assertFalse(restarted.is_configured("kira"))
            self.assertTrue(restarted.is_configured("ren"))
            self.assertFalse(restarted.is_enabled("ren"))
            self.assertTrue(restarted.activate_persisted("ren", lambda: True))
            self.assertTrue(restarted.is_enabled("ren"))

    def test_corrupt_persistent_flags_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            settings.write_text("{broken", encoding="utf-8")
            with self.assertRaises(RustRolloutSettingsError):
                RustRollout({"kira": True}, settings_path=settings)

    def test_persistent_flags_reject_unknown_or_invalid_entries(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "rollout.json"
            settings.write_text(json.dumps({
                "schema_version": 1,
                "characters": {"../kira": True},
            }), encoding="utf-8")
            with self.assertRaises(RustRolloutSettingsError):
                RustRollout(settings_path=settings)

    def test_failed_persistence_never_enables_rust(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "flags.json"
            rollout = RustRollout(settings_path=settings)
            rollout.set_enabled("kira", True)
            settings.unlink()
            settings.mkdir()
            with self.assertRaises(RustRolloutSettingsError):
                rollout.set_enabled("kira", True)
            self.assertFalse(rollout.is_enabled("kira"))

    def test_missing_validator_fails_closed_without_calling_rust(self):
        rollout = RustRollout({"kira": True})
        rust_called = []
        self.assertEqual(
            rollout.dispatch("kira", lambda: "python",
                             lambda: rust_called.append(True) or "rust"),
            ("python", "python_fallback"),
        )
        self.assertEqual(rust_called, [])
        self.assertFalse(rollout.is_enabled("kira"))

    def test_validator_rejection_disables_character_and_falls_back(self):
        logs = []
        rollout = RustRollout({"kira": True, "mika": True},
                              lambda cid, error: logs.append((cid, type(error).__name__)))
        self.assertEqual(
            rollout.dispatch("kira", lambda: "python-value", lambda: "bad-rust-value",
                             lambda value: value == "expected"),
            ("python-value", "python_fallback"),
        )
        self.assertFalse(rollout.is_enabled("kira"))
        self.assertTrue(rollout.is_enabled("mika"))
        self.assertEqual(logs, [("kira", "RustRolloutValidationError")])

    def test_validator_exception_is_fail_closed(self):
        rollout = RustRollout({"kira": True})

        def broken_validator(_value):
            raise ValueError("parity comparison failed")

        self.assertEqual(
            rollout.dispatch("kira", lambda: "python", lambda: "rust",
                             broken_validator),
            ("python", "python_fallback"),
        )
        self.assertFalse(rollout.is_enabled("kira"))

    def test_validator_must_return_boolean(self):
        rollout = RustRollout({"kira": True})
        self.assertEqual(
            rollout.dispatch("kira", lambda: "python", lambda: "rust",
                             lambda _value: 1),
            ("python", "python_fallback"),
        )
        self.assertFalse(rollout.is_enabled("kira"))

    def test_validated_result_keeps_rust_enabled(self):
        rollout = RustRollout({"kira": True})
        self.assertEqual(
            rollout.dispatch("kira", lambda: "python", lambda: {"ok": True},
                             lambda value: value.get("ok") is True),
            ({"ok": True}, "rust"),
        )
        self.assertTrue(rollout.is_enabled("kira"))


if __name__ == "__main__":
    unittest.main()
