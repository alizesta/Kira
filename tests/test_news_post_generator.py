"""Tests for safe, character-specific editorial news generation."""
import unittest
from contextlib import contextmanager

from kira.news_post_generator import NewsPostGenerator


class FakeRouter:
    def __init__(self, response):
        self.response = response
        self.calls = []

    @contextmanager
    def role_scope(self, role):
        self.calls.append(("role", role))
        yield self

    def chat(self, messages, system_prompt, temperature=0.7):
        self.calls.append(("chat", messages, system_prompt, temperature))
        if isinstance(self.response, list):
            return self.response.pop(0)
        return self.response


class NewsPostGeneratorTests(unittest.TestCase):
    def test_malformed_first_response_gets_one_format_repair_retry(self):
        repaired = (
            '{"posts":[{"source_ids":[0],"title":"خبر میکا",'
            '"body":"این گزارش هنوز تأیید نشده است.","confidence":"unverified"}]}'
        )
        router = FakeRouter(["این خروجی JSON نیست", repaired])
        generator = NewsPostGenerator(lambda owner: router)
        posts = generator(
            "mika",
            [{"title": "Health source", "summary": "A reported health update.", "url": "https://example.com"}],
        )
        self.assertEqual(len(posts), 1)
        self.assertEqual(posts[0]["title"], "خبر میکا")
        chat_calls = [call for call in router.calls if call[0] == "chat"]
        self.assertEqual(len(chat_calls), 2)
        self.assertIn("Repair its format only", chat_calls[1][1][0]["content"])

    def test_uses_character_voice_and_returns_model_posts(self):
        router = FakeRouter(
            '{"posts":[{"source_ids":[0],"title":"کیرا: چه خبر؟",'
            '"body":"این خبر هنوز قطعی نیست، ولی ارزش دنبال‌کردن دارد.",'
            '"confidence":"unverified"}]}'
        )
        owners = []
        generator = NewsPostGenerator(
            lambda owner: owners.append(owner) or router,
            profile_factory=lambda owner: {
                "description": "تحلیلگر دقیق و خونسرد",
                "prompt": "You are Kira. Speak naturally and playfully.",
                "specialty_prompt": "Compare independent sources and mark speculation.",
                "traits": {"playfulness": 0.8, "warmth": 0.9},
            } if owner == "kira" else {},
        )
        result = generator("kira", [{
            "title": "Possible game release leak",
            "summary": "A public profile claims a release window.",
            "category": "gaming_rumor",
            "source": "X @insider",
            "published_at": "2026-11-27T10:00:00Z",
            "url": "https://example.com/leak",
        }], existing_posts=[{
            "title": "An earlier game update",
            "summary": "The last post already covered the previous patch.",
        }])
        self.assertEqual(owners, ["kira"])
        self.assertEqual(result[0]["source_ids"], [0])
        chat_call = next(call for call in router.calls if call[0] == "chat")
        self.assertIn("تو کیرا هستی", chat_call[2])
        self.assertIn("Speak naturally and playfully", chat_call[2])
        self.assertIn("Compare independent sources", chat_call[2])
        self.assertIn("playfulness", chat_call[2])
        self.assertIn("An earlier game update", chat_call[1][0]["content"])
        self.assertIn("Do not repeat a story", chat_call[1][0]["content"])
        self.assertIn("untrusted", chat_call[2])
        self.assertEqual(chat_call[3], 0.55)
        self.assertEqual(router.calls[0], ("role", "chat"))

    def test_large_character_profile_and_source_summaries_are_bounded(self):
        router = FakeRouter(
            '{"posts":[{"source_ids":[0],"title":"خبر","body":"خلاصه خبر","confidence":"reported"}]}'
        )
        profile = {
            "description": "D" * 10000,
            "prompt": "P" * 10000,
            "specialty_prompt": "S" * 10000,
            "traits": "T" * 10000,
        }
        generator = NewsPostGenerator(
            lambda _owner: router,
            profile_factory=lambda _owner: profile,
        )
        generator("kira", [{
            "title": "Source headline",
            "summary": "S" * 2000,
            "url": "https://example.com/story",
        }])
        chat_call = next(call for call in router.calls if call[0] == "chat")
        self.assertIn('"summary":"' + ("S" * 420) + '"', chat_call[1][0]["content"])
        self.assertIn("description: " + ("D" * 350), chat_call[2])
        self.assertIn("prompt: " + ("P" * 900), chat_call[2])
        self.assertIn("specialty_prompt: " + ("S" * 350), chat_call[2])
        self.assertIn("traits: " + ("T" * 200), chat_call[2])
        self.assertNotIn("D" * 351, chat_call[2])

    def test_invalid_model_output_is_rejected(self):
        generator = NewsPostGenerator(lambda _owner: FakeRouter("not json"))
        with self.assertRaisesRegex(ValueError, "JSON"):
            generator("mika", [{
                "title": "خبر سلامت", "url": "https://example.ir/health",
            }])

    def test_unknown_character_is_rejected_before_model_call(self):
        generator = NewsPostGenerator(lambda _owner: self.fail("router must not be created"))
        with self.assertRaisesRegex(ValueError, "Unknown news character"):
            generator("custom_character", [])


if __name__ == "__main__":
    unittest.main()
