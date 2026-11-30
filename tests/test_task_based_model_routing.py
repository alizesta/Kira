"""Regression contracts for task-based fast/heavy model routing."""
from contextlib import contextmanager
import unittest

from kira import route_policy, routes
from kira.vision_provider import VisionProviderExecutor
from kira.vision_pipeline import needs_heavy_vision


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

    def _select(self, items, role, *, settings=None, preferred=""):
        ordered, decisions = self.engine.select(
            items,
            settings or self.settings,
            role=role,
            preferred_route_id=preferred,
            provider_cfg=lambda route: self.providers.get(route.get("provider"), {}),
            provider_kind=routes.provider_kind,
            is_google=routes.is_google,
            supports_vision=lambda route, cfg: True,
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


class _VisionRouter:
    def __init__(self):
        self.heavy = None

    def vision_route_id(self, *, heavy=False):
        self.heavy = heavy
        return "vision-route"

    @contextmanager
    def vision_scope(self, route_id=""):
        yield self

    def chat_stream(self, *args, **kwargs):
        return {"text": "تحلیل انجام شد"}


class VisionTaskTierTests(unittest.TestCase):
    def test_shared_heavy_vision_classifier_covers_detail_and_ocr(self):
        self.assertTrue(needs_heavy_vision("لطفاً عددهای کوچک را بخوان"))
        self.assertTrue(needs_heavy_vision("خلاصه کن", "x" * 120))
        self.assertFalse(needs_heavy_vision("وضعیت کلی بازی را بگو", "x" * 119))

    def test_detail_question_requests_heavy_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", context="لطفاً متن ریز منو را بخوان")
        self.assertTrue(router.heavy)

    def test_large_ocr_payload_requests_heavy_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", ocr_text="x" * 120)
        self.assertTrue(router.heavy)

    def test_ordinary_frame_keeps_normal_vision_route(self):
        router = _VisionRouter()
        VisionProviderExecutor(router).execute(b"frame", context="وضعیت کلی بازی را بگو")
        self.assertFalse(router.heavy)


if __name__ == "__main__":
    unittest.main()
