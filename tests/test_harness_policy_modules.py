import unittest
from types import SimpleNamespace

from kira.harness import access_tiers, self_tuning, vision_policy, worker_budget as wb
from kira.tools import registry as r


class PolicyModules(unittest.TestCase):
    def test_tiers(self):
        read = SimpleNamespace(name="read_file", level=r.READ, categories=(), external=False)
        self.assertEqual(access_tiers.tier_of(read), access_tiers.FREE)
        self.assertEqual(access_tiers.tier_of(SimpleNamespace(name="send_email", level=r.ACTION, categories=(), external=True)), access_tiers.APPROVAL)
        self.assertEqual(access_tiers.tier_of(SimpleNamespace(name="read_password", level=r.READ, categories=(), external=False)), access_tiers.EXCLUDED)

    def test_budget(self):
        b = wb.WorkerBudget(cpu_seconds=1, ram_mb=1, disk_mb=1, output_bytes=1)
        wb.check(b, cpu_seconds=1)
        with self.assertRaises(wb.BudgetExhausted) as cm:
            wb.check(b, output_bytes=2)
        self.assertEqual(cm.exception.resource, "output_bytes")
        with self.assertRaises(wb.BudgetExhausted):
            wb.check(None)
        with self.assertRaises(ValueError):
            wb.WorkerBudget(ram_mb=0)

    def test_vision(self):
        L = vision_policy.label
        self.assertEqual(L(opted_in=True, age_seconds=1, foreground_ok=True), "fresh")
        self.assertEqual(L(opted_in=True, age_seconds=99, foreground_ok=True), "stale")
        self.assertEqual(L(opted_in=True, age_seconds=None, foreground_ok=True), "unknown")
        self.assertEqual(L(opted_in=False, age_seconds=1, foreground_ok=True), "blocked")
        self.assertEqual(L(opted_in=True, age_seconds=1, foreground_ok=False), "blocked")
        self.assertFalse(vision_policy.may_persist_raw_frame())

    def test_tuning(self):
        p = self_tuning.Proposal("prompt", "chat", "x")
        self.assertTrue(self_tuning.accept(p, 0.5, 0.6, True))
        self.assertFalse(self_tuning.accept(p, 0.5, 0.6, False))
        self.assertFalse(self_tuning.accept(p, 0.5, 0.5, True))
        with self.assertRaises(ValueError):
            self_tuning.Proposal("other", "t", "c")


if __name__ == "__main__":
    unittest.main()


def test_vision_consume_result_drops_stale_frame():
    from kira.app.vision_application import VisionApplicationService
    svc = VisionApplicationService()
    ok = lambda age: svc.consume_result(enabled=True, profile=None, ok=True, result=f"note{age}", source="desktop",
                                        age_seconds=age, foreground_ok=True)
    assert ok(60.0) is None


def test_utility_prompts_use_the_one_context_composer():
    from kira.chat.context_builder import ContextBuilder
    out = ContextBuilder.compose_system("base", ("ui_design", "design"), ("ui_design", "design"), ("x", ""))
    assert out == "base\n\ndesign"


def test_memory_mood_and_observation_blocks_reach_the_turn_prompt():
    from kira.chat.context_builder import ContextBuilder
    from kira.domain.chat import ContextRequest
    seen = {}

    def builder(settings, **kw):
        seen.update(kw)
        return "base"
    req = ContextRequest(messages=({"role": "user", "content": "hi"},), settings={}, memory="MEM", mood="MOOD",
                         character_id="kira", tool_context="OBSERVATION")
    out = ContextBuilder(builder).build(req)
    assert seen["memory_block"] == "MEM" and seen["mood_block"] == "MOOD" and "OBSERVATION" in out.system_prompt


def test_self_tuning_reads_eval_results_and_never_edits_files(tmp_path):
    import json
    from kira.harness.self_tuning import Proposal, decide
    ids = [row["id"] for row in json.load(open("tests/harness_eval/scenarios.json", encoding="utf-8"))]
    write = lambda name, n: (tmp_path / name).write_text(json.dumps([{"id": i, "ok": k < n} for k, i in enumerate(ids)]))
    write("base.json", 5), write("better.json", 9), write("same.json", 5)
    p = Proposal("prompt", "system", "be shorter")
    assert decide(p, tmp_path / "base.json", tmp_path / "better.json", True)["accepted"]
    assert not decide(p, tmp_path / "base.json", tmp_path / "better.json", False)["accepted"]
    assert not decide(p, tmp_path / "base.json", tmp_path / "same.json", True)["accepted"]
