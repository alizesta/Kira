"""Regression contracts for task-based fast/heavy model routing."""
from contextlib import contextmanager
import tempfile
import unittest

from kira import route_policy, routes
from kira.vision_provider import VisionProviderExecutor
from kira.vision_pipeline import needs_heavy_vision
from kira.tools.agent import ToolAgent, ToolPlan


class TaskBasedRouteTierTests(unittest.TestCase):
    def setUp(self):
        self.providers = {
            "ollama": {"enabled": True, "local": True},
            "google": {
                "enabled": True,
                "api_key": "test-key",
                "base_url": "https://generativelanguage.googleapis.com/v1beta/openai",
            },
        }
        self.settings = {
            "network_policy": "cloud_permitted",
            "role_provider_allowlist": {
                "surface": ["ollama", "google"],
                "deep": ["google"],
            },
            "role_route_models": {"surface": []},
            "failover_enabled": True,
        }
        self.engine = route_policy.RoutePolicyEngine()

    def _select(self, items, role, *, settings=None, preferred="", vision_only=False):
        ordered, decisions = self.engine.select(
            items,
            settings or self.settings,
            role=role,
            preferred_route_id=preferred,
            vision_only=vision_only,
            provider_cfg=lambda route: self.providers.get(route.get("provider"), {}),
            provider_kind=routes.provider_kind,
            is_google=routes.is_google,
            supports_vision=lambda route, cfg: bool(cfg.get("vision_enabled") or route.get("vision_capable", True)),
        )
        return [item["id"] for item in ordered], decisions

    def _routes(self):
        return [
            {"id": "local-large", "provider": "ollama", "model": "qwen3.5:4b", "enabled": True},
            {"id": "gemini-heavy", "provider": "google", "model": "gemini-4-hydrogen", "enabled": True},
            {"id": "gemini-lite", "provider": "google", "model": "gemini-flash-lite-latest", "enabled": True},
            {"id": "local-fast", "provider": "ollama", "model": "qwen2.5:3b", "enabled": True},
            {"id": "gemini-38", "provider": "google", "model": "gemini-3.8-flash", "enabled": True},
        ]

    def test_casual_surface_prefers_qwen_fast_then_gemini_flash_lite(self):
        ordered, _ = self._select(self._routes(), "surface")
        self.assertEqual(ordered[:3], ["local-fast", "gemini-lite", "local-large"])

    def test_gemini_flash_lite_is_fast_fallback_when_qwen_is_not_configured(self):
        items = [item for item in self._routes() if item["id"] != "local-fast"]
        ordered, _ = self._select(items, "surface")
        self.assertEqual(ordered[0], "gemini-lite")

    def test_deep_role_prioritizes_heavy_gemini_models(self):
        ordered, _ = self._select(self._routes(), "deep")
        self.assertEqual(ordered, ["gemini-heavy", "gemini-38", "gemini-lite"])

    def test_vision_failover_excludes_google_routes_without_vision_support(self):
        items = self._routes()
        items.append({
            "id": "google-text-only", "provider": "google",
            "model": "text-only-model", "enabled": True,
            "vision_capable": False,
        })
        ordered, decisions = self._select(items, "surface", vision_only=True)
        self.assertNotIn("google-text-only", ordered)
        blocked = {item.route_id: item.reason for item in decisions if not item.allowed}
        self.assertEqual(blocked["google-text-only"], "route_does_not_support_vision")

    def test_surface_vision_allows_explicit_custom_vision_provider(self):
        providers = dict(self.providers)
        providers["openrouter"] = {"enabled": True, "vision_enabled": True}
        items = [{
            "id": "custom-vision", "provider": "openrouter",
            "model": "custom-vl", "enabled": True,
        }]
        ordered, _ = self.engine.select(
            items,
            self.settings,
            role="surface",
            vision_only=True,
            provider_cfg=lambda route: providers.get(route.get("provider"), {}),
            provider_kind=routes.provider_kind,
            is_google=routes.is_google,
            supports_vision=lambda route, cfg: bool(cfg.get("vision_enabled")),
        )
        self.assertEqual([item["id"] for item in ordered], ["custom-vision"])

    def test_surface_vision_rejects_non_google_without_explicit_vision_opt_in(self):
        providers = dict(self.providers)
        providers["openrouter"] = {"enabled": True}
        items = [{
            "id": "custom-text", "provider": "openrouter",
            "model": "text-only", "enabled": True,
        }]
        ordered, decisions = self.engine.select(
            items,
            self.settings,
            role="surface",
            vision_only=True,
            provider_cfg=lambda route: providers.get(route.get("provider"), {}),
            provider_kind=routes.provider_kind,
            is_google=routes.is_google,
            supports_vision=lambda route, cfg: False,
        )
        self.assertEqual(ordered, [])
        blocked = {item.route_id: item.reason for item in decisions if not item.allowed}
        self.assertEqual(blocked["custom-text"], "route_does_not_support_vision")

    def test_local_only_never_routes_surface_turns_to_cloud(self):
        settings = dict(self.settings, network_policy="local_only")
        ordered, decisions = self._select(self._routes(), "surface", settings=settings)
        self.assertTrue(ordered)
        self.assertTrue(all(item.startswith("local-") for item in ordered))
        blocked = {item.route_id: item.reason for item in decisions if not item.allowed}
        self.assertEqual(blocked["gemini-lite"], "blocked_by_local_only")

    def test_explicit_manual_route_still_overrides_automatic_tier(self):
        settings = dict(self.settings, manual_route_id="local-large")
        ordered, _ = self._select(self._routes(), "surface", settings=settings)
        self.assertEqual(ordered[0], "local-large")

    def test_heavy_vision_order_prefers_hydrogen_then_38_then_other_gemini(self):
        items = self._routes()
        ordered = route_policy.prioritize_heavy_vision(
            items,
            lambda route: self.providers.get(route.get("provider"), {}),
            routes.is_google,
        )
        self.assertEqual(
            [item["id"] for item in ordered[:3]],
            ["gemini-heavy", "gemini-38", "gemini-lite"],
        )
        manual_first = route_policy.prioritize_heavy_vision(
            items,
            lambda route: self.providers.get(route.get("provider"), {}),
            routes.is_google,
            preferred_route_id="gemini-lite",
        )
        self.assertEqual(manual_first[0]["id"], "gemini-lite")


class _ToolRouter:
    def __init__(self):
        self.role = ""
        self.entered_roles = []

    @contextmanager
    def role_scope(self, role="", route_id=""):
        previous = self.role
        self.role = role
        self.entered_roles.append(role)
        try:
            yield self
        finally:
            self.role = previous


class ToolTaskTierTests(unittest.TestCase):
    def test_multi_step_tool_planning_runs_under_deep_role(self):
        with tempfile.TemporaryDirectory() as root:
            agent = ToolAgent({}, data_dir=root, program_root=root)
            router = _ToolRouter()
            agent.planning_enabled = lambda: True
            agent._schema_categories = lambda plan: set()
            agent.run_planned = lambda *args, **kwargs: {"text": router.role, "stopped": False}
            plan = ToolPlan(categories=set(), complex=True, session_id="kira")
            result = agent._run_once(router, [], "system", 0.4, plan)
            self.assertEqual(result["text"], "deep")
            self.assertEqual(router.entered_roles, ["deep"])

    def test_deterministic_fast_command_does_not_enter_model_tier(self):
        with tempfile.TemporaryDirectory() as root:
            agent = ToolAgent({}, data_dir=root, program_root=root)
            router = _ToolRouter()
            agent._schema_categories = lambda plan: set()
            agent._run_fast = lambda *args, **kwargs: "local-fast"
            plan = ToolPlan(
                categories=set(),
                session_id="kira",
                fast_call={"tool": "get_datetime", "args": {}},
            )
            result = agent._run_once(router, [], "system", 0.4, plan)
            self.assertEqual(result, "local-fast")
            self.assertEqual(router.entered_roles, [])


class _VisionRouter:
    def __init__(self):
        self.heavy = None

    def vision_route_id(self, *, heavy=False):
        self.heavy = heavy
        return "vision-route"

    @contextmanager
    def vision_scope(self, route_id="", *, heavy=False):
        self.heavy_scope = bool(heavy)
        yield self

    def chat_stream(self, *args, **kwargs):
        return {"text": "تحلیل انجام شد"}


class VisionTaskTierTests(unittest.TestCase):
    def test_shared_heavy_vision_classifier_covers_detail_and_ocr(self):
        self.assertTrue(needs_heavy_vision("لطفاً عددهای کوچک را بخوان"))
        self.assertTrue(needs_heavy_vision("خلاصه کن", "x" * 120))
        self.assertFalse(needs_heavy_vision("وضعیت کلی بازی را بگو", "x" * 119))
        self.assertTrue(needs_heavy_vision("چی نوشته؟"))
        self.assertTrue(needs_heavy_vision("What does it say?"))

    def test_detail_question_requests_heavy_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", context="لطفاً متن ریز منو را بخوان")
        self.assertTrue(router.heavy)

    def test_large_ocr_payload_requests_heavy_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", ocr_text="x" * 120)
        self.assertTrue(router.heavy)

    def test_short_ocr_payload_keeps_normal_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", ocr_text="x" * 119)
        self.assertFalse(router.heavy)

    def test_ordinary_frame_keeps_normal_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", context="وضعیت کلی بازی را بگو")
        self.assertFalse(router.heavy)


if __name__ == "__main__":
    unittest.main()
