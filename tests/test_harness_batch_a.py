import time
import unittest

from kira.harness import compat, git_policy, isolation, worker_protocol as wp
from kira.harness.context_cache import ScopedCache
from kira.harness.model_request import ModelRequest
from kira.harness.tool_calls import decode_calls


class T(unittest.TestCase):
    def test_decode(self):
        n, e = decode_calls(native=[{"function": {"name": "a", "arguments": '{"x":1}'}}, {"name": "b", "arguments": {}}, {"x": 1}])
        self.assertEqual([i.tool for i in n], ["a", "b"]); self.assertEqual(n[0].args, {"x": 1}); self.assertEqual(len(e), 1)
        t, e = decode_calls('<kira_tool>{"tool":"c","args":{"y":2}}</kira_tool>')
        self.assertEqual((t[0].tool, t[0].args), ("c", {"y": 2}))
        self.assertEqual(decode_calls(native=[{"name": "a", "arguments": "{bad"}])[1].__len__(), 1)

    def test_request(self):
        with self.assertRaises(ValueError):
            ModelRequest("", "kira", "chat", ())
        r = ModelRequest("r", "kira", "chat", (), cancelled=lambda: True)
        self.assertTrue(r.is_cancelled())

    def test_cache(self):
        now = [0]
        c = ScopedCache(ttl=10, max_items=2, clock=lambda: now[0])
        c.put("kira", "s", "r1", "ctx", 1)
        self.assertIsNone(c.get("ren", "s", "r1", "ctx"))
        self.assertEqual(c.get("kira", "s", "r1", "ctx"), 1)
        now[0] = 11
        self.assertIsNone(c.get("kira", "s", "r1", "ctx"))
        c.put("kira", "s", "r1", "a", 1); self.assertEqual(c.clear_run("r1"), 1)

    def test_protocol(self):
        k = b"k" * 16
        rx = wp.Receiver(k, "r")
        f = wp.encode(k, "r", 0, "go", {"a": 1}, time.time() + 5)
        self.assertEqual(rx.decode(f)["payload"], {"a": 1})
        with self.assertRaises(wp.ProtocolError):
            rx.decode(f)                                           # replay
        with self.assertRaises(wp.ProtocolError):
            wp.Receiver(b"x" * 16, "r").decode(f)                   # bad key
        with self.assertRaises(wp.ProtocolError):
            wp.Receiver(k, "other").decode(f)
        with self.assertRaises(wp.ProtocolError):
            wp.Receiver(k, "r").decode(wp.encode(k, "r", 0, "g", {}, time.time() - 1))

    def test_isolation(self):
        self.assertTrue(isolation.allowed("read", isolation.Tier.NONE))
        self.assertFalse(isolation.allowed("shell", isolation.Tier.PROCESS))
        self.assertFalse(isolation.allowed("mystery", isolation.Tier.PROCESS))

    def test_git(self):
        c = git_policy.classify_git
        self.assertEqual(c(["git", "status"]), "read")
        self.assertEqual(c(["git", "commit", "-m", "x"]), "write")
        self.assertEqual(c(["git", "push"]), "remote")
        self.assertEqual(c(["git", "push", "--force"]), "destructive")
        self.assertEqual(c(["git", "reset", "--hard"]), "destructive")
        self.assertEqual(c(["git", "branch"]), "read")
        self.assertEqual(c(["git", "branch", "x"]), "write")
        self.assertEqual(c(["git", "weird"]), "unknown")
        self.assertTrue(git_policy.needs_approval(["git", "weird"]))

    def test_compat(self):
        compat.declare("p", streaming=True)
        self.assertTrue(compat.supports("p", "streaming")); self.assertFalse(compat.supports("p", "vision"))
        with self.assertRaises(ValueError):
            compat.declare("q", bogus=True)
        self.assertEqual(compat.compare_decisions({"route": 1, "tools": 2}, {"route": 1, "tools": 3}), ["tools"])


if __name__ == "__main__":
    unittest.main()


class Shutdown(unittest.TestCase):
    def test_module_start_once_and_shutdown(self):
        from kira.harness.harness_runtime_module import HarnessRuntimeModule
        class M:  # minimal model stub
            pass
        m = HarnessRuntimeModule()
        m.start(lambda: M(), None)
        first = m.get()
        m.start(lambda: M(), None)
        self.assertIs(m.get(), first)
        m.shutdown()
        self.assertIsNone(m.get())


class Sources(unittest.TestCase):
    def test_perception(self):
        from datetime import datetime, timedelta, timezone
        from kira.harness.context_sources import perception_context, skills_context
        from kira.perception.events import PerceptionEvent
        now = datetime.now(timezone.utc)
        ev = PerceptionEvent("w", (now - timedelta(seconds=5)).isoformat(), "VS Code", dedupe_key="a")
        old = PerceptionEvent("w", (now - timedelta(seconds=9999)).isoformat(), "old", dedupe_key="b")
        bad = PerceptionEvent("w", "garbage", "odd", dedupe_key="c")
        out = perception_context([ev, old, bad], enabled=True, now=now)
        self.assertIn("[fresh]", out); self.assertIn("[unknown]", out); self.assertNotIn("old", out)
        self.assertEqual(perception_context([ev], enabled=False), "")
        self.assertEqual(perception_context([ev], enabled=True, privacy_ok=False), "")
        self.assertEqual(skills_context(None, {}, "kira"), "")

    def test_parity(self):
        from kira.harness.parity import missing
        self.assertEqual(missing(), [])


class Misc(unittest.TestCase):
    def test_ui_provenance_settings(self):
        from types import SimpleNamespace as N
        from kira.harness.provenance import SourceLog
        from kira.harness.settings_policy import is_protected_setting, mcp_descriptor
        from kira.harness.ui_contract import VoiceTurn, to_ui
        u = to_ui(N(run_id="r", status="AWAITING_APPROVAL"))
        self.assertTrue(u.needs_approval and not u.terminal)
        self.assertTrue(to_ui(N(run_id="r", status="completed")).terminal)
        self.assertTrue(VoiceTurn("r", "u1").matches("r", "u1")); self.assertFalse(VoiceTurn("r", "u1").matches("r", "u2"))
        log = SourceLog("r", "kira")
        self.assertIsNone(log.add(1, "file:///etc/passwd")); log.add(1, "https://a.com"); log.add(2, "https://b.com")
        self.assertEqual(log.visible_to("ren"), []); self.assertEqual(log.drop_cancelled(2), 1)
        self.assertTrue(is_protected_setting("openai_api_key")); self.assertFalse(is_protected_setting("theme"))
        self.assertFalse(mcp_descriptor("t", "s", {})["auto_approve"])


class Coding(unittest.TestCase):
    def test_gates(self):
        from kira.harness.coding_gates import CheckLedger, PatchBinding
        from kira.harness.compaction import compact
        b = PatchBinding("r", "h", "rev", ("kira/",), True)
        self.assertIsNone(b.check("r", "h", "rev", ["kira/a.py"]))
        for args in (("x", "h", "rev", []), ("r", "z", "rev", []), ("r", "h", "old", []), ("r", "h", "rev", ["data/x"])):
            self.assertIsNotNone(b.check(*args))
        self.assertIsNotNone(PatchBinding("r", "h", "rev", ("kira/",)).check("r", "h", "rev", []))
        l = CheckLedger("rev")
        self.assertFalse(l.passed())
        l.record("t", "authored"); self.assertFalse(l.passed())
        with self.assertRaises(ValueError): l.record("t", "executed", revision="old")
        with self.assertRaises(ValueError): l.record("t", "waived")
        l.record("t", "executed", revision="rev"); self.assertTrue(l.passed())
        l.record("u", "blocked"); self.assertFalse(l.passed())
        msgs = [{"role": "system", "content": "S"}] + [{"role": "user", "content": "x" * 3000}] * 8
        out = compact(msgs, keep_last=2)
        self.assertEqual(out[0], msgs[0]); self.assertEqual(len(out), 4)
