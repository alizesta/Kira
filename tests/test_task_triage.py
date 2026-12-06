"""Cheap model-owned triage: ordinary chat costs one small call, a PC task escalates to the full catalog/planner."""
import threading
import unittest
from types import SimpleNamespace

from kira.tools import protocol
from kira.tools.access import PathPolicy
from kira.tools.agent import ToolAgent
from kira.tools.builtin import build_registry
from kira.tools.tasks import P_RUNNING

USE_TOOLS_REPLY = '<kira_tool>{"tool": "use_tools", "args": {}}</kira_tool>'


class _ScriptedRouter:
    """Returns the scripted replies in order and records every system prompt it was given."""

    def __init__(self, *replies):
        self.replies = list(replies)
        self.prompts = []

    def chat_stream(self, messages, system_prompt, temperature, on_chunk=None, on_event=None, retry_index=0, **_):
        self.prompts.append(system_prompt)
        text = self.replies.pop(0)
        if on_chunk:
            on_chunk(text)
        return {"text": text, "stopped": False, "interrupted": None}


def _agent(**settings):
    agent = ToolAgent.__new__(ToolAgent)
    agent.settings = {"tools_mode": "auto", "agent_planning": "off", **settings}
    agent.policy = PathPolicy({})
    agent.registry = build_registry(agent.policy)
    agent._harness_paused, agent._harness_store = {}, None
    agent._competitive_safe_mode = False
    agent.mcp, agent._mcp_attempted, agent._mcp_lock = None, True, threading.Lock()
    agent.registry.execution_guard = agent._game_mode_execution_guard
    agent._pending_by_session = {}
    agent._pending_new_sessions = set()
    agent._init_session_turn_states()
    return agent


class _NativeSchemaRouter:
    def __init__(self, text="done"):
        self.text = text
        self.schemas = None
        self.prompts = []
        self.native_calls = 0
        self.stream_calls = 0

    def chat_with_tools(self, messages, system_prompt, temperature, schemas, on_event=None):
        self.native_calls += 1
        self.schemas = list(schemas)
        self.prompts.append(system_prompt)
        return {"text": self.text, "tool_calls": [], "stopped": False}

    def chat_stream(self, messages, system_prompt, temperature, on_chunk=None, on_event=None, retry_index=0, **_):
        self.stream_calls += 1
        self.prompts.append(system_prompt)
        if on_chunk:
            on_chunk(self.text)
        return {"text": self.text, "stopped": False, "interrupted": None}


class TriagePlanTests(unittest.TestCase):
    def test_keywords_never_select_tool_schemas(self):
        agent = _agent()
        prompts = (
            "سلام، حالت چطوره؟",
            "سلام چه خبر",
            "یکم درستت کنم، بهت eye vision میدم",
            "فایل‌های دسکتاپ رو لیست کن",
            "قیمت یورو رو پیدا کن",
            "یه والپیپر زنده‌ی پورشه بذار برام",
        )
        for prompt in prompts:
            with self.subTest(prompt=prompt):
                plan = agent.plan(prompt, session_id="kira")
                self.assertIsNotNone(plan)
                self.assertTrue(plan.index_only)
                self.assertEqual(plan.schema_categories, set())
                self.assertIsNone(plan.fast_call)

    def test_auto_mode_keeps_a_compact_local_capability_index(self):
        plan = _agent().plan("هر درخواست طبیعی", session_id="kira")
        self.assertTrue(plan.index_only)
        self.assertTrue({"system", "files", "apps", "desktop", "web"}.issubset(plan.categories))
        self.assertNotIn("mcp", plan.categories)
        self.assertNotIn("agents", plan.categories)
        self.assertEqual(plan.schema_categories, set())

    def test_tools_off_disables_tool_planning(self):
        self.assertIsNone(_agent(tools_mode="off").plan("مشخصات سیستم چیه", session_id="kira"))

    def test_always_mode_is_an_explicit_full_catalog_setting(self):
        plan = _agent(tools_mode="always").plan("سلام", session_id="always-mode")
        self.assertFalse(plan.index_only)
        self.assertEqual(plan.schema_categories, set(protocol.ALL_CATEGORIES))

    def test_competitive_safe_keeps_tools_behind_model_escalation(self):
        agent = _agent()
        agent._competitive_safe_mode = True
        plan = agent.plan("سلام، حالت چطوره؟", session_id="kira")
        self.assertTrue(plan.index_only)
        self.assertEqual(plan.schema_categories, set())

    def test_keyword_categories_do_not_change_the_plan(self):
        agent = _agent()
        messages = ("نرخ دلار چنده؟", "وضعیت اتصال اینترنت رو بررسی کن", "فایل‌های PDF رو فهرست کن")
        plans = [agent.plan(message, session_id=f"neutral-{i}") for i, message in enumerate(messages)]
        self.assertTrue(all(plan.index_only for plan in plans))
        self.assertTrue(all(plan.schema_categories == set() for plan in plans))

    def test_empty_selected_schema_scope_never_means_all_tools(self):
        agent = _agent()
        always = [t.name for t in agent.registry.all() if t.always_visible]      # only the inventory meta tool
        self.assertEqual([s["name"] for s in agent.registry.schemas_for_selected_categories(set())], always)
        self.assertEqual(len(agent.registry.catalog_for_selected_categories(set()).splitlines()), len(always))

    def test_triage_prompt_is_a_small_fraction_of_the_full_catalog(self):
        agent = _agent()
        plan = agent.plan("سلام", session_id="kira")
        small = agent.tools_block(plan)
        full_plan = agent.plan("سلام", session_id="kira-full")
        full_plan.index_only = False
        full_plan.schema_categories = set(full_plan.categories)
        full = agent.tools_block(full_plan)
        self.assertLess(len(small), len(full) / 2)
        self.assertIn("use_tools", small)
        self.assertNotIn("DESKTOP RULES", small)

    def test_resume_preserves_failure_signatures(self):
        agent = _agent()
        agent.tasks = SimpleNamespace(save=lambda: None)
        signatures = {"open_app:{name:missing}": 1}
        plan = SimpleNamespace(
            steps=[], fail_sigs=signatures, status="paused", question="continue", updated=0,
        )
        agent._prepare_resume(plan)
        self.assertIs(plan.fail_sigs, signatures)
        self.assertEqual(plan.status, P_RUNNING)
        self.assertEqual(plan.question, "")


class TriageRunTests(unittest.TestCase):
    def test_chat_turn_is_one_small_model_call(self):
        agent = _agent()
        plan = agent.plan("سلام، حالت چطوره؟", session_id="kira")
        router = _ScriptedRouter("سلام! خوبم، تو چطوری؟")
        out = []
        result = agent.run(router, [{"role": "user", "content": "سلام، حالت چطوره؟"}], "SYS", 0.7, plan, on_chunk=out.append)
        self.assertEqual(len(router.prompts), 1)
        self.assertIn("CAPABILITY INDEX", router.prompts[0])
        self.assertEqual(result["text"], "سلام! خوبم، تو چطوری؟")
        self.assertNotIn("_escalate", result)
        self.assertEqual("".join(out), result["text"])

    def test_chat_turn_does_not_take_the_web_research_lock(self):
        agent = _agent()
        plan = agent.plan("سلام", session_id="kira")
        self.assertTrue(agent._web_research_lock.acquire(blocking=False))     # held by "another character"
        try:
            router = _ScriptedRouter("سلام!")
            done = []
            t = threading.Thread(target=lambda: done.append(
                agent.run(router, [{"role": "user", "content": "سلام"}], "SYS", 0.7, plan, on_chunk=lambda s: None)))
            t.start()
            t.join(timeout=5)
            self.assertFalse(t.is_alive(), "a chat turn must not wait for another character's web research")
        finally:
            agent._web_research_lock.release()

    def test_model_asking_for_the_pc_escalates_without_showing_the_block(self):
        agent = _agent()
        plan = agent.plan("یه والپیپر زنده‌ی پورشه بذار برام", session_id="kira")
        router = _ScriptedRouter(USE_TOOLS_REPLY, "برنامه را بررسی کردم.")
        out = []
        result = agent.run(router, [{"role": "user", "content": "x"}], "SYS", 0.7, plan, on_chunk=out.append)
        self.assertEqual(len(router.prompts), 2)
        self.assertIn("CAPABILITY INDEX", router.prompts[0])
        self.assertNotIn("CAPABILITY INDEX", router.prompts[1])
        self.assertIn("PC TOOLS", router.prompts[1])
        self.assertGreater(len(router.prompts[1]), len(router.prompts[0]) * 2)
        self.assertNotIn("use_tools", "".join(out))                              # the user never sees the internal block
        self.assertEqual(result["text"], "برنامه را بررسی کردم.")
        self.assertNotIn("_escalate", result)
        self.assertFalse(plan.index_only)

    def test_escalation_uses_the_planner_when_planning_is_enabled(self):
        agent = _agent()
        plan = agent.plan("یه والپیپر زنده‌ی پورشه بذار برام", session_id="kira")
        calls = []
        agent.planning_enabled = lambda: True
        agent.run_planned = lambda *a, **k: calls.append(a[4]) or {"text": "planned", "stopped": False}
        router = _ScriptedRouter(USE_TOOLS_REPLY)
        result = agent.run(router, [{"role": "user", "content": "x"}], "SYS", 0.7, plan, on_chunk=lambda s: None)
        self.assertEqual(result["text"], "planned")
        self.assertEqual(len(calls), 1)
        self.assertTrue(calls[0].complex)
        self.assertNotIn("mcp", calls[0].categories)                              # external tools stay opt-in

    def test_a_direct_tool_block_in_the_triage_round_also_escalates(self):
        agent = _agent()
        plan = agent.plan("سلام", session_id="kira")
        router = _ScriptedRouter('<kira_tool>{"tool": "open_app", "args": {"name": "x"}}</kira_tool>', "ok")
        result = agent.run(router, [{"role": "user", "content": "سلام"}], "SYS", 0.7, plan, on_chunk=lambda s: None)
        self.assertEqual(len(router.prompts), 2)                                   # never executed from the triage round
        self.assertEqual(result["tools"], [])

    def test_index_lists_every_local_group_but_not_external_tools(self):
        index = protocol.build_index(_agent().registry.all())
        for group in ("system", "files", "apps", "desktop", "web"):
            self.assertIn(f"- {group} (", index)
        self.assertNotIn("mcp", index)


if __name__ == "__main__":
    unittest.main()
