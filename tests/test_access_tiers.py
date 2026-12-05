import re
import unittest

from kira.tools import access_tiers as t
from kira.tools import registry as r
from kira.tools.sysaccess import AccessManager, PROTECTED


def make_tool(name, level=r.READ, seen=None, **kw):
    return r.Tool(name, "d", lambda a: (seen.append(a) if seen is not None else None) or "ran", level=level, **kw)


class ExcludedTests(unittest.TestCase):
    def test_password_stores(self):
        for s in ("C:/x/vault.kdbx", "open bitwarden", "AppData/Chrome/Login Data", "logins.json"):
            self.assertTrue(t.excluded_reason("t", {"p": s}), s)

    def test_banking_and_cards(self):
        self.assertTrue(t.excluded_reason("t", {"url": "https://ebanking.example.com/login"}))
        self.assertTrue(t.excluded_reason("t", {"u": "https://www.paypal.com/x"}))
        self.assertTrue(t.excluded_reason("t", {"n": "4111 1111 1111 1111"}))        # Luhn-valid card
        self.assertTrue(t.excluded_reason("t", {"i": "IR062960000000100324200001"}))
        self.assertTrue(t.excluded_reason("t", {"nested": [{"x": "my cvv2 is 123"}]}))

    def test_ordinary_calls_pass(self):
        for a in ({"p": "C:/docs/river bank notes.txt"}, {"n": "1234 5678 9012 3456"}, {"u": "https://example.com/a"}, {}, None, {"k": 5}):
            self.assertEqual(t.excluded_reason("t", a), "", a)

    def test_body_parameters_are_not_scanned_for_words_but_cards_still_are(self):
        code = {"path": "kira/x.py", "content": "r'keepass|bitwarden' ; https://paypal.com ; cvv2"}
        self.assertEqual(t.excluded_reason("kira_github_commit", code), "")
        self.assertEqual(t.excluded_reason("kira_github_batch_commit", {"files": [{"path": "a.py", "content": "bitwarden"}]}), "")
        self.assertTrue(t.excluded_reason("write_file", {"content": "pay with 4111 1111 1111 1111"}))
        self.assertTrue(t.excluded_reason("write_file", {"path": "C:/x/vault.kdbx", "content": "x"}))

    def test_extra_patterns(self):
        self.assertTrue(t.excluded_reason("t", {"p": "secret-project"}, (re.compile("secret-project"),)))


class InstallTests(unittest.TestCase):
    def setUp(self):
        self.reg = r.ToolRegistry()
        self.seen = []
        self.reg.register(make_tool("early", seen=self.seen))
        t.install(self.reg)
        self.reg.register(make_tool("late", seen=self.seen))

    def test_wrapped_tools_refuse_excluded_args_before_running(self):
        for name in ("early", "late"):
            with self.assertRaises(r.ToolError) as cm:
                self.reg.get(name).handler({"p": "vault.kdbx"})
            self.assertEqual(cm.exception.status, r.DENIED)
            with self.assertRaises(r.ToolError):
                self.reg.get(name).precheck({"p": "vault.kdbx"})
        self.assertEqual(self.seen, [])

    def test_ordinary_args_still_run_and_precheck_passes_args_through(self):
        self.assertEqual(self.reg.get("late").handler({"a": 1}), "ran")
        self.assertEqual(self.reg.get("late").precheck({"a": 1}), {"a": 1})

    def test_install_is_idempotent(self):
        before = self.reg.get("early").handler
        t.install(self.reg)
        self.assertIs(self.reg.get("early").handler, before)

    def test_send_and_purchase_tools_need_approval(self):
        for name in ("send_email", "buy_item", "payment_start", "purchase"):
            self.reg.register(make_tool(name, r.ACTION))
            self.assertEqual(AccessManager.policy_for(self.reg.get(name)).permission, PROTECTED, name)
        self.reg.register(make_tool("resend_notes_list", r.ACTION))                 # not a send verb
        self.assertLess(AccessManager.policy_for(self.reg.get("resend_notes_list")).permission, PROTECTED)

    def test_declared_permission_is_never_changed(self):
        self.reg.register(make_tool("send_key", r.ACTION, permission=2))
        self.assertEqual(AccessManager.policy_for(self.reg.get("send_key")).permission, 2)


if __name__ == "__main__":
    unittest.main()
