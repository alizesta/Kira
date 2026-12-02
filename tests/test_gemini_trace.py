"""The dedicated Gemini log remains available as an asynchronous compatibility sidecar."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira import config, websearch
from kira.hybrid_providers import OpenAICompatibleProvider, ProviderError
from kira.runtime_logging import get_runtime_log_writer
from tests.helpers import Resp

MESSAGES = [{"role": "user", "content": "سلام SECRET-PROMPT"}]


def make(model="gemini-3.8-flash", base="https://generativelanguage.googleapis.com/v1beta/openai"):
    return OpenAICompatibleProvider({"base_url": base, "api_key": "KEY-12345", "model": model}, name="google-ai")


def events(folder):
    get_runtime_log_writer(Path(folder) / "logs").flush()
    path = Path(folder) / "logs" / "gemini_trace.jsonl"
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


class GeminiTraceTests(unittest.TestCase):
    def test_empty_length_reply_is_logged_with_thinking_tokens_and_a_clear_error(self):
        body = {"choices": [{"message": {"content": ""}, "finish_reason": "length"}],
                "usage": {"prompt_tokens": 9, "completion_tokens": 48, "total_tokens": 57,
                          "completion_tokens_details": {"reasoning_tokens": 48}}}
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch("requests.post", return_value=Resp(200, body)):
            with self.assertRaises(ProviderError) as ctx:
                make().chat(MESSAGES, "system", 0.3)
            ev = events(folder)
        self.assertIn("thinking", str(ctx.exception))
        self.assertEqual([e["phase"] for e in ev], ["request", "response", "result"])
        req, _resp, res = ev
        self.assertEqual(req["model"], "gemini-3.8-flash")
        self.assertEqual(req["host"], "generativelanguage.googleapis.com")
        self.assertEqual(req["path"], "/v1beta/models/gemini-3.8-flash:generateContent")
        self.assertEqual(req["api"], "native")
        self.assertEqual(req["reasoning_effort"], "low")
        self.assertTrue(res["empty"])
        self.assertEqual(res["finish_reason"], "length")
        self.assertEqual(res["thinking_tokens"], 48)
        text = json.dumps(ev, ensure_ascii=False)
        self.assertNotIn("KEY-12345", text)
        self.assertNotIn("SECRET-PROMPT", text)

    def test_http_error_body_message_is_logged(self):
        resp = Resp(429, {"error": {"message": "quota exceeded"}}, headers={"Retry-After": "7"})
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch("requests.post", return_value=resp):
            with self.assertRaises(ProviderError):
                make("gemini-4-hydrogen").chat(MESSAGES, "system", 0.3)
            ev = events(folder)
        self.assertEqual(ev[1]["status_code"], 429)
        self.assertEqual(ev[1]["retry_after"], "7")

    def test_grounding_falls_back_across_free_models_and_traces_each_http_result(self):
        def response(status, payload):
            item = mock.Mock()
            item.status_code = status
            item.text = json.dumps(payload)
            item.json.return_value = payload
            return item

        good = {
            "candidates": [{
                "groundingMetadata": {
                    "groundingChunks": [{
                        "web": {"uri": "https://example.com/result", "title": "Grounded result"}
                    }],
                    "webSearchQueries": ["clean model query"],
                }
            }]
        }
        websearch._CACHE.clear()
        long_error = "model not found: " + ("diagnostic-detail-" * 24)
        responses = [
            response(404, {"error": {
                "code": 404, "message": long_error, "status": "NOT_FOUND",
                "details": [{"reason": "MODEL_NOT_FOUND"}],
            }}),
            response(503, {"error": {"message": "backend unavailable"}}),
            response(200, good),
        ]
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch("kira.settings_schema.GOOGLE_FREE_VISION_CHAIN", (
                    "gemini-3.8-flash", "gemini-3.6-flash", "gemini-3.5-flash-lite",
                )), \
                mock.patch("kira.websearch.requests.post", side_effect=responses) as post, \
                mock.patch("kira.websearch.tavily_search", side_effect=AssertionError("Tavily ran before Gemini fallback")):
            found = websearch.research(
                "clean search phrase", "tavily-key",
                gemini=("KEY-12345", "gemini-2.5-flash"), fallback=True,
            )
            ev = events(folder)
        websearch._CACHE.clear()

        self.assertEqual(found["engine"], "google")
        self.assertEqual(found["model"], "gemini-3.5-flash-lite")
        models = [
            call.args[0].split("/models/", 1)[1].split(":", 1)[0]
            for call in post.call_args_list
        ]
        self.assertEqual(models, ["gemini-3.8-flash", "gemini-3.6-flash", "gemini-3.5-flash-lite"])
        self.assertNotIn("gemini-2.5-flash", models)
        self.assertEqual(found["query"], "clean model query")
        self.assertIn(
            "create ONE short, precise search query",
            post.call_args_list[-1].kwargs["json"]["contents"][0]["parts"][0]["text"],
        )
        requests_logged = [item for item in ev if item["phase"] == "web_search_request"]
        responses_logged = [item for item in ev if item["phase"] == "web_search_response"]
        self.assertEqual([item["model"] for item in requests_logged], models)
        self.assertEqual([item["status_code"] for item in responses_logged], [404, 503, 200])
        self.assertIn('"code":404', responses_logged[0]["error"])
        self.assertIn('"status":"NOT_FOUND"', responses_logged[0]["error"])
        self.assertIn("MODEL_NOT_FOUND", responses_logged[0]["error"])
        self.assertIn("diagnostic-detail-" * 24, responses_logged[0]["error"])
        self.assertGreater(len(responses_logged[0]["error"]), 240)
        self.assertIn("backend unavailable", responses_logged[1]["error"])
        for call in post.call_args_list:
            self.assertEqual(call.kwargs["json"]["tools"], [{"googleSearch": {}}])
        serialized = json.dumps(ev, ensure_ascii=False)
        self.assertNotIn("KEY-12345", serialized)
        self.assertNotIn("clean search phrase", serialized)

    def test_query_rewrite_is_gemini_traced_without_google_search_tool(self):
        body = {"candidates": [{"content": {"parts": [{"text": 'Query: "clean query"'}]}}]}
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch("kira.websearch.requests.post", return_value=Resp(200, body)) as post:
            query = websearch.gemini_query_rewrite(
                [{"role": "user", "content": "A long original sentence"}],
                "Write a short search query",
                "KEY-12345",
                "gemini-3.8-flash",
            )
            ev = events(folder)
        self.assertEqual(query, "clean query")
        self.assertNotIn("tools", post.call_args.kwargs["json"])
        self.assertEqual([item["phase"] for item in ev], ["web_search_request", "web_search_response"])
        self.assertEqual(ev[0]["operation"], "query_rewrite")
        self.assertEqual(ev[0]["model"], "gemini-3.8-flash")
        self.assertEqual(ev[1]["status_code"], 200)
        serialized = json.dumps(ev, ensure_ascii=False)
        self.assertNotIn("KEY-12345", serialized)
        self.assertNotIn("A long original sentence", serialized)

    def test_image_grounding_uses_gemini_rest_camel_case_fields(self):
        body = {
            "candidates": [{
                "content": {"parts": [{"text": "A test image"}]},
                "groundingMetadata": {
                    "groundingChunks": [{
                        "web": {"uri": "https://example.com/image-result", "title": "Image result"}
                    }],
                    "webSearchQueries": ["clean image query"],
                },
            }]
        }
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch("kira.websearch.requests.post", return_value=Resp(200, body)) as post:
            found = websearch.gemini_image_search(
                [{"b64": "QUJD", "mime": "image/png"}],
                "raw image hint",
                "KEY-12345",
                "gemini-3.8-flash",
            )
        payload = post.call_args.kwargs["json"]
        self.assertEqual(
            payload["contents"][0]["parts"][0],
            {"inlineData": {"mimeType": "image/png", "data": "QUJD"}},
        )
        self.assertEqual(payload["tools"], [{"googleSearch": {}}])
        self.assertEqual(found["model"], "gemini-3.8-flash")

    def test_legacy_grounding_alias_is_replaced_by_the_free_flash_chain(self):
        models = websearch._gemini_search_models("gemini-flash-latest")
        self.assertEqual(models[0], "gemini-3.8-flash")
        self.assertNotIn("gemini-flash-latest", models)
        self.assertTrue(all(model.startswith("gemini-") for model in models))

    def test_non_google_endpoint_writes_no_gemini_log(self):
        body = {"choices": [{"message": {"content": "hi"}}]}
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch("requests.post", return_value=Resp(200, body)):
            make(base="https://example.com/v1").chat(MESSAGES, "system", 0.3)
            self.assertEqual(events(folder), [])


if __name__ == "__main__":
    unittest.main()
