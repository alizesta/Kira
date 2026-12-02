import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira import websearch as ws

DDG_HTML = '''
<div class="result results_links web-result"><h2 class="result__title">
<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa%3Fx%3D1&amp;rut=abc">Example <b>Title</b></a></h2>
<a class="result__snippet" href="//duckduckgo.com/l/?uddg=x">First <b>snippet</b> text</a></div>
<div class="result"><h2><a class="result__a" href="https://second.org/page">Second</a></h2>
<a class="result__snippet" href="x">Second snippet</a></div>
'''


class Resp:
    def __init__(self, text="", status=200, js=None):
        self.text, self.status_code, self._js = text, status, js

    def json(self):
        return self._js

    def raise_for_status(self):
        pass


class PlanTests(unittest.TestCase):
    def test_chitchat_does_not_search(self):
        self.assertEqual(ws.plan("سلام کیرا، حالت چطوره؟"), (None, False))
        self.assertEqual(ws.plan(""), (None, False))

    def test_current_information_words_do_not_trigger_automatic_search(self):
        for text in ("قیمت دلار الان چنده؟", "latest news about Python", "آب و هوای تهران", "نتیجه بازی دیشب"):
            self.assertEqual(ws.plan(text), (None, False), text)
        self.assertEqual(ws.plan("/web نرخ دلار"), ("نرخ دلار", True))

    def test_casual_voice_check_ins_do_not_trigger_web_search(self):
        for text in (
            "الو الان صدامو می‌شنوی؟",
            "الان صدامو داری؟",
            "الو صدای منو داری؟",
            "هنوز گوش می‌دی؟",
        ):
            self.assertEqual(ws.plan(text), (None, False), text)

    def test_explicit_command_is_forced(self):
        self.assertEqual(ws.plan("/web تاریخ ایران"), ("تاریخ ایران", True))

    def test_search_keywords_need_an_explicit_web_command(self):
        self.assertEqual(ws.plan("سرچ کن بهترین لپ تاپ ۱۴۰۵"), (None, False))
        self.assertEqual(ws.plan("/web بهترین لپ تاپ ۱۴۰۵"), ("بهترین لپ تاپ ۱۴۰۵", True))


class SongQueryTests(unittest.TestCase):
    def test_lyric_questions_need_an_explicit_web_command(self):
        for text in ("تو به حرف من گوش کن نگو منو فراموش کن آهنگ از کیه؟", "آهنگ تو که معنای عشقی از کیه", "این ترانه رو کی خونده"):
            self.assertEqual(ws.plan(text), (None, False), text)
        self.assertEqual(ws.plan("/web آهنگ تو که معنای عشقی از کیه؟"), ("آهنگ تو که معنای عشقی از کیه؟", True))

    def test_explicit_web_query_is_only_a_model_input_not_a_search_rewrite(self):
        text = "آهنگ تو که معنای عشقی از کیه؟"
        query, forced = ws.plan("/web " + text)
        self.assertTrue(forced)
        self.assertEqual(query, text)

    def test_only_followups_are_rewritten(self):
        self.assertTrue(ws.is_followup("نه بابا بهتر سرچ کن"))
        self.assertFalse(ws.is_followup("تو به حرف من گوش کن نگو منو فراموش کن آهنگ از کیه"))

    def test_core_tokens_drop_question_words_and_normalise(self):
        self.assertEqual(ws.core_tokens("آهنگ «تو كه معنای عشقی» از کیه؟"), ["تو", "که", "معنای", "عشقی"])


class EvidenceTests(unittest.TestCase):
    def found(self, **texts):
        return {"results": [{"title": t, "url": "https://x.org/" + t[:1], "snippet": s, "text": x} for t, s, x in texts["rows"]]}

    def test_phrase_found_in_source_page(self):
        found = self.found(rows=[("a", "", "متن ترانه: تو که معنای عشقی بگو چرا رفتی"), ("b", "", "unrelated")])
        a = ws.assess(found, "آهنگ تو که معنای عشقی از کیه")
        self.assertEqual(a["matched"], [1])
        self.assertEqual(a["checked"], 2)

    def test_phrase_missing_everywhere_is_flagged(self):
        found = self.found(rows=[("Puzzle Band", "روزهای بهتر", ""), ("x", "y", "z")])
        a = ws.assess(found, "آهنگ تو که معنای عشقی از کیه")
        self.assertEqual(a["matched"], [])
        found.update({"query": "q", "date": "d", "engine": "duckduckgo", "assessment": a})
        block = ws.format_block(found)
        self.assertIn("هیچ تأییدی نداریم", block)
        self.assertIn("مطمئن نیستم", block)
        self.assertIn("نه دستور", block)

    def test_model_summary_is_not_evidence(self):
        found = {"results": [{"title": "t", "snippet": "", "text": ""}], "answer": "تو که معنای عشقی از فلانی است"}
        self.assertEqual(ws.assess(found, "تو که معنای عشقی")["matched"], [])


TAVILY_REPLY = {"results": [
    {"title": "Song &amp; lyrics", "url": "https://a.org/1", "content": "snippet one", "raw_content": "متن ترانه: تو که معنای عشقی بگو چرا رفتی"},
    {"title": "Other", "url": "https://b.org/2", "content": "snippet two", "raw_content": None},
    {"title": "bad", "url": "javascript:alert(1)", "content": "x"}]}


class TavilyTests(unittest.TestCase):
    def post(self, status=200, js=None):
        return mock.patch("kira.websearch.requests.post", return_value=Resp(status=status, js=js if js is not None else TAVILY_REPLY))

    def test_request_shape_and_parsing(self):
        with self.post() as post:
            found = ws.research("آهنگ تو که معنای عشقی", " tvly-KEY ", "advanced")
        kw = post.call_args.kwargs
        self.assertEqual(post.call_args.args[0], "https://api.tavily.com/search")
        self.assertEqual(kw["headers"]["Authorization"], "Bearer tvly-KEY")
        self.assertEqual(kw["json"]["search_depth"], "advanced")
        self.assertEqual(kw["json"]["include_raw_content"], "text")
        self.assertEqual([r["url"] for r in found["results"]], ["https://a.org/1", "https://b.org/2"])   # non-http dropped
        self.assertEqual(found["results"][0]["title"], "Song & lyrics")
        self.assertEqual(found["engine"], "tavily")
        self.assertEqual(found["assessment"]["matched"], [1])

    def test_missing_key_never_calls_the_network(self):
        with mock.patch("kira.websearch.requests.post") as post:
            with self.assertRaises(ws.SearchError):
                ws.research("x", "  ", fallback=False)
            post.assert_not_called()

    def test_http_errors_have_persian_messages(self):
        for status, word in ((401, "نامعتبر"), (432, "سهمیه"), (429, "زیاد")):
            with self.post(status=status, js={"detail": {"error": "boom"}}):
                with self.assertRaises(ws.SearchError) as cm:
                    ws.research("x", "k")
            self.assertIn(word, str(cm.exception))

    def test_network_failure_and_empty_results(self):
        import requests as rq
        with mock.patch("kira.websearch.requests.post", side_effect=rq.ConnectionError()):
            with self.assertRaises(ws.SearchError) as cm:
                ws.research("x", "k")
        self.assertIn("فیلترشکن", str(cm.exception))
        with self.post(js={"results": []}):
            with self.assertRaises(ws.SearchError):
                ws.research("x", "k")

    def test_diagnose_checks_google_before_tavily_and_ddg(self):
        calls = []
        good = {
            "query": "q", "results": [{"title": "t", "url": "https://example.com", "snippet": "", "text": ""}],
            "engine": "mock", "date": "d",
        }
        with mock.patch.object(ws, "gemini_search", side_effect=lambda *a, **k: calls.append("google") or good), \
                mock.patch.object(ws, "tavily_search", side_effect=lambda *a, **k: calls.append("tavily") or good), \
                mock.patch.object(ws, "ddg_search", side_effect=lambda *a, **k: calls.append("ddg") or good):
            report = ws.diagnose("key", "basic", "query", gemini=("google-key", "gemini-3.8-flash"))
        self.assertEqual(calls, ["google", "tavily", "ddg"])
        self.assertTrue(report["engines"]["google"]["ok"])
        self.assertTrue(report["engines"]["tavily"]["ok"])
        self.assertTrue(report["engines"]["ddg"]["ok"])

    def test_diagnose_reports_every_engine(self):
        with self.post():
            rep = ws.diagnose("k", "basic", "آهنگ تو که معنای عشقی")
        self.assertTrue(rep["engines"]["tavily"]["ok"])
        self.assertEqual(rep["engines"]["tavily"]["sources"], 2)
        self.assertFalse(rep["engines"]["google"]["ok"])            # no Gemini key given
        self.assertEqual(rep["assessment"]["matched"], [1])
        with self.post(status=401, js={}):
            rep = ws.diagnose("bad", "basic", "q")
        self.assertFalse(rep["engines"]["tavily"]["ok"])
        self.assertIn("نامعتبر", rep["engines"]["tavily"]["error"])


class LinkRenderTests(unittest.TestCase):
    def test_bare_urls_become_short_clickable_links(self):
        from kira.chat_render import message_html
        out = message_html("assistant", "Kira", "ببین https://www.youtube.com/watch?v=abc123&t=5. خوب بود")
        self.assertIn('<a href="https://www.youtube.com/watch?v=abc123&amp;t=5"', out)
        self.assertIn(">youtube.com/watch?v=abc123&amp;t=5</a>.", out)       # trailing dot stays outside the link

    def test_persian_percent_encoded_url_is_shown_decoded_and_short(self):
        from kira.chat_render import short_url
        url = "https://gandommusic.ir/music/%D8%A7%D9%87%D9%86%DA%AF-%D8%A8%D8%B3%D8%AA%DB%8C-%D8%B2%D9%88%D8%AF-%D8%A8%D8%A7%D8%B1%D8%AA%D9%88"
        label = short_url(url)
        self.assertTrue(label.startswith("gandommusic.ir/music/اهنگ"))
        self.assertLessEqual(len(label), 56)

    def test_sources_bubble_links_the_title(self):
        from kira.chat_render import message_html, sources_html
        html = sources_html([{"title": "Page", "url": "https://a.org/x"}, {"title": "bad", "url": "javascript:alert(1)"}])
        self.assertIn('<a href="https://a.org/x"', html)
        self.assertNotIn("javascript", html)
        bubble = message_html("system", "", "", "rtl", html)
        self.assertNotIn("&nbsp;</p></td>", bubble)


class FailureReplyTests(unittest.TestCase):
    def test_failure_says_unknown_and_never_guesses(self):
        from kira import websearch
        for reason in ("Tavily نتیجه‌ای پیدا نکرد.", "مهلت پاسخ Tavily تمام شد."):
            text = websearch.failure_reply(reason)
            self.assertIn("نمی‌دونم", text)
            self.assertIn(reason, text)
        self.assertIn("هیچ نتیجه‌ای", websearch.failure_reply("Tavily نتیجه‌ای پیدا نکرد."))
        self.assertIn("نتونستم سرچ کنم", websearch.failure_reply("مهلت پاسخ Tavily تمام شد."))


class RetryTests(unittest.TestCase):
    def test_alternate_queries_are_bare_phrase_variants(self):
        alts = ws.alternate_queries("آهنگ حالا که عشقه تو خورده در دیوار دورت شده پر تفریحات از کیه؟")
        self.assertTrue(alts[0].startswith('"') and "آهنگ" not in alts[0] and "کیه" not in alts[0])
        self.assertTrue(any("متن آهنگ" in a for a in alts))
        self.assertEqual(ws.alternate_queries("سلام"), [])

    def test_retry_finds_matching_source_and_puts_it_first(self):
        calls = []

        def fake(query, key, depth="basic", timeout=25, mode="fact"):
            calls.append(query)
            if query.startswith('"'):
                return {"query": query, "date": "d", "results": [{"title": "متن آهنگ", "url": "http://x/1", "snippet": "حالا که عشقه تو خورده در دیوار", "text": ""}]}
            return {"query": query, "date": "d", "results": [{"title": "نامربوط", "url": "http://x/0", "snippet": "چیز دیگر", "text": ""}]}
        with mock.patch.object(ws, "tavily_search", fake):
            found = ws.research("q", "k", "basic", "آهنگ حالا که عشقه تو خورده در دیوار از کیه")
        self.assertTrue(found["assessment"]["matched"])
        self.assertEqual(found["results"][0]["url"], "http://x/1")
        self.assertGreater(len(calls), 1)


DDG_PAGE = ('<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fa%3Fx%3D1&amp;rut=z">Title <b>A</b></a>'
            '<a class="result__snippet" href="x">Snippet <b>one</b></a>'
            '<a rel="nofollow" class="result__a" href="https://duckduckgo.com/y.js?ad=1">Ad</a>'
            '<a rel="nofollow" class="result__a" href="https://b.org/2">B</a><a class="result__snippet" href="x">two</a>')


class FallbackTests(unittest.TestCase):
    def test_ddg_parse_unwraps_redirect_and_skips_ads(self):
        res = ws.parse_ddg(DDG_PAGE)
        self.assertEqual([r["url"] for r in res], ["https://example.org/a?x=1", "https://b.org/2"])
        self.assertEqual(res[0]["title"], "Title A")
        self.assertEqual(res[0]["snippet"], "Snippet one")

    def test_grounding_uses_sources_not_gemini_answer(self):
        data = {"candidates": [{"content": {"parts": [{"text": "MODEL ANSWER"}]}, "groundingMetadata": {
            "groundingChunks": [{"web": {"uri": "https://a.org", "title": "a.org"}}],
            "groundingSupports": [{"segment": {"text": "the supported sentence"}, "groundingChunkIndices": [0]}],
            "webSearchQueries": ["concise search phrase"]}}]}
        found = ws.parse_grounding(data, "q")
        self.assertEqual(found["engine"], "google")
        self.assertEqual(found["results"][0]["snippet"], "the supported sentence")
        self.assertEqual(found["query"], "concise search phrase")
        self.assertEqual(found["search_queries"], ["concise search phrase"])
        self.assertNotIn("MODEL ANSWER", str(found))

    def test_order_google_then_tavily_then_ddg(self):
        calls = []
        ok = lambda eng: {"query": "q", "date": "d", "engine": eng, "results": [{"title": "t", "url": "http://x/1", "snippet": "s", "text": ""}]}

        def tav(*a, **k):
            calls.append("tavily"); raise ws.SearchError("سهمیه‌ی Tavily تمام شد")

        def goo(*a, **k):
            calls.append("google"); raise ws.SearchError("google down")

        def ddg(*a, **k):
            calls.append("ddg"); return ok("ddg")
        with mock.patch.object(ws, "tavily_search", tav), mock.patch.object(ws, "gemini_search", goo), mock.patch.object(ws, "ddg_search", ddg):
            found = ws.research("قیمت دلار", "k", gemini=("gk", "m"))
        self.assertEqual(calls, ["google", "tavily", "ddg"])
        self.assertEqual(found["engine"], "ddg")
        self.assertIn("Google (Gemini) کار نکرد", found["note"])

    def test_phrase_search_tries_gemini_before_tavily_page_text(self):
        calls = []
        good = {"query": "q", "date": "d", "engine": "tavily", "results": [{"title": "t", "url": "http://x/1", "snippet": "s", "text": ""}]}
        def google(*a, **k):
            calls.append("google")
            raise ws.SearchError("grounding did not confirm the phrase")
        with mock.patch.object(ws, "tavily_search", lambda *a, **k: calls.append("tavily") or dict(good)), \
                mock.patch.object(ws, "gemini_search", google):
            ws.research("آهنگ حالا که عشقه تو خورده در دیوار از کیه", "k", gemini=("gk", "m"))
        self.assertEqual(calls, ["google", "tavily"])

    def test_google_success_skips_tavily_and_deferred_rewrite(self):
        rewrite_calls = []
        good = {
            "query": "clean model query",
            "search_queries": ["clean model query"],
            "date": "d",
            "engine": "google",
            "results": [{"title": "t", "url": "http://x/1", "snippet": "s", "text": ""}],
        }
        with mock.patch.object(ws, "gemini_search", lambda *a, **k: dict(good)), mock.patch.object(
            ws, "tavily_search", side_effect=AssertionError("Tavily must not run")
        ):
            found = ws.research(
                "RAW FULL USER SENTENCE",
                "k",
                user_text="RAW FULL USER SENTENCE",
                gemini=("gk", "m"),
                query_rewrite=lambda: rewrite_calls.append("called") or "fallback query",
            )
        self.assertEqual(found["engine"], "google")
        self.assertEqual(found["query"], "clean model query")
        self.assertEqual(rewrite_calls, [])

    def test_gemini_failure_rewrites_before_tavily_fallback(self):
        google_inputs, tavily_inputs, rewrites = [], [], []

        def google(query, *args, **kwargs):
            google_inputs.append(query)
            raise ws.SearchError("grounding unavailable")

        good = {
            "query": "clean fallback query",
            "date": "d",
            "engine": "tavily",
            "results": [{"title": "t", "url": "http://x/2", "snippet": "s", "text": ""}],
        }

        def tavily(query, *args, **kwargs):
            tavily_inputs.append(query)
            return dict(good)

        with mock.patch.object(ws, "gemini_search", google), mock.patch.object(ws, "tavily_search", tavily):
            found = ws.research(
                "RAW FULL USER SENTENCE",
                "k",
                user_text="RAW FULL USER SENTENCE",
                gemini=("gk", "m"),
                query_rewrite=lambda: rewrites.append("called") or "clean fallback query",
            )
        self.assertEqual(google_inputs, ["RAW FULL USER SENTENCE"])
        self.assertEqual(rewrites, ["called"])
        self.assertEqual(tavily_inputs, ["clean fallback query"])
        self.assertEqual(found["engine"], "tavily")

    def test_google_search_chain_excludes_gemini_25_flash_variants_even_when_selected(self):
        with mock.patch(
            "kira.settings_schema.GOOGLE_FREE_VISION_CHAIN",
            ("gemini-2.5-flash", "gemini-2.5-flash-lite", "gemini-3.8-flash"),
        ):
            models = ws._gemini_search_models("gemini-2.5-flash")
        self.assertEqual(models[0], "gemini-3.8-flash")
        self.assertNotIn("gemini-2.5-flash", models)
        self.assertNotIn("gemini-2.5-flash-lite", models)

    def test_free_tier_google_search_restriction_falls_back_to_next_supported_model(self):
        good = {
            "candidates": [{
                "groundingMetadata": {
                    "groundingChunks": [{
                        "web": {"uri": "https://example.com/result", "title": "Grounded result"}
                    }],
                    "webSearchQueries": ["clean query"],
                }
            }]
        }
        responses = [
            Resp(status=403, js={"error": {
                "code": 403,
                "status": "PERMISSION_DENIED",
                "message": "Google Search grounding is not available in the Free tier for this model",
            }}),
            Resp(status=200, js=good),
        ]
        ws._CACHE.clear()
        with mock.patch("kira.settings_schema.GOOGLE_FREE_VISION_CHAIN", ("gemini-3.8-flash", "gemini-3.6-flash")), mock.patch(
            "kira.websearch.requests.post", side_effect=responses
        ) as post:
            found = ws.gemini_search("search request", "google-key", "gemini-3.8-flash")
        ws._CACHE.clear()
        attempted = [
            call.args[0].split("/models/", 1)[1].split(":", 1)[0]
            for call in post.call_args_list
        ]
        self.assertEqual(attempted, ["gemini-3.8-flash", "gemini-3.6-flash"])
        self.assertEqual(found["model"], "gemini-3.6-flash")
        self.assertEqual(found["query"], "clean query")

    def test_unrelated_google_403_is_still_treated_as_account_wide(self):
        response = Resp(status=403, js={"error": {
            "status": "PERMISSION_DENIED",
            "message": "The API key does not have permission for this project",
        }})
        with mock.patch("kira.websearch.requests.post", return_value=response) as post:
            with self.assertRaises(ws.SearchError):
                ws._gemini_grounded_request(
                    [{"text": "q"}], "google-key", "gemini-3.8-flash", 2,
                    "text_grounding", 64,
                )
        post.assert_called_once()

    def test_no_fallback_uses_tavily_only(self):
        calls = []
        with mock.patch.object(ws, "gemini_search", lambda *a, **k: calls.append("google")), \
                mock.patch.object(ws, "tavily_search", lambda *a, **k: (_ for _ in ()).throw(ws.SearchError("x"))):
            with self.assertRaises(ws.SearchError):
                ws.research("قیمت دلار", "k", gemini=("gk", "m"), fallback=False)
        self.assertEqual(calls, [])

    def test_ddg_uses_ddgs_package_then_html_backup(self):
        ws._CACHE.clear()
        rows = [{"title": "T", "href": "https://example.com/a", "body": "B"}]
        with mock.patch.object(ws, "_ddgs_results", lambda q, t: [{"title": "T", "url": rows[0]["href"], "snippet": "B", "text": ""}]), \
                mock.patch.object(ws.requests, "post", side_effect=AssertionError("html must not be used")):
            self.assertEqual(ws.ddg_search("q1")["results"][0]["url"], "https://example.com/a")
        ws._CACHE.clear()
        resp = mock.Mock(status_code=200, text=DDG_PAGE)
        with mock.patch.object(ws, "_ddgs_results", lambda q, t: []), mock.patch.object(ws.requests, "post", return_value=resp):
            self.assertTrue(ws.ddg_search("q2")["results"])

    def test_tavily_success_skips_fallbacks(self):
        calls = []
        good = {"query": "q", "date": "d", "engine": "tavily", "results": [{"title": "t", "url": "http://x/1", "snippet": "s", "text": ""}]}
        with mock.patch.object(ws, "tavily_search", lambda *a, **k: dict(good)), \
                mock.patch.object(ws, "ddg_search", lambda *a, **k: calls.append("ddg")):
            found = ws.research("قیمت دلار", "k")
        self.assertEqual(found["engine"], "tavily")
        self.assertEqual(calls, [])

    def test_all_engines_fail_raises_combined_error(self):
        boom = lambda *a, **k: (_ for _ in ()).throw(ws.SearchError("x-fail"))
        with mock.patch.object(ws, "tavily_search", boom), mock.patch.object(ws, "ddg_search", boom):
            with self.assertRaises(ws.SearchError) as cm:
                ws.research("q", "k")
        self.assertIn("x-fail", str(cm.exception))


class GeminiQuotaBackoffTests(unittest.TestCase):
    def setUp(self):
        with ws._GEMINI_SEARCH_STATE_LOCK:
            ws._GEMINI_SEARCH_KEY_COOLDOWNS.clear()
            ws._GEMINI_SEARCH_GLOBAL_COOLDOWN_UNTIL = 0.0
            ws._GEMINI_SEARCH_QUOTA_STATE_LOADED = False
        self._quota_path_patch = mock.patch.object(ws, "_gemini_search_quota_state_path", return_value=None)
        self._quota_path_patch.start()
        ws._CACHE.clear()

    def tearDown(self):
        self._quota_path_patch.stop()

    def test_http_429_stops_same_key_model_chain_and_skips_key_during_cooldown(self):
        response = Resp(status=429, js={"error": {"status": "RESOURCE_EXHAUSTED", "message": "quota exceeded"}})
        with mock.patch("kira.settings_schema.GOOGLE_FREE_VISION_CHAIN", ("gemini-3.8-flash", "gemini-3.6-flash")), \
                mock.patch("kira.websearch.requests.post", return_value=response) as post:
            with self.assertRaises(ws.GeminiSearchRateLimited):
                ws.gemini_search("query", "limited-key", "gemini-3.8-flash")
            with self.assertRaises(ws.GeminiSearchRateLimited):
                ws.gemini_search("query 2", "limited-key", "gemini-3.8-flash")
        post.assert_called_once()
        self.assertGreater(ws._gemini_key_cooldown_remaining("limited-key"), 0)

    def test_key_cooldown_trace_does_not_reuse_retired_gemini_25_model(self):
        events = []
        with mock.patch.object(
            ws, "_trace_gemini_search",
            side_effect=lambda *args, **fields: events.append((args, fields)),
        ):
            ws._cooldown_gemini_search_key(
                "limited-key", "text_grounding", "gemini-3.8-flash", "route-a"
            )
            events.clear()
            with self.assertRaises(ws.GeminiSearchRateLimited):
                ws._gemini_grounded_request(
                    [{"text": "query"}], "limited-key", "gemini-2.5-flash",
                    10, "text_grounding", 64, route_id="route-a",
                )

        skips = [(args, fields) for args, fields in events if args[0] == "web_search_quota_skip"]
        self.assertEqual(len(skips), 1)
        self.assertEqual(skips[0][0][2], "key-cooldown")
        self.assertEqual(skips[0][1]["fallback_model"], "gemini-3.8-flash")
        self.assertNotIn("gemini-2.5-flash", [args[2] for args, _ in events])

    def test_key_cooldown_trace_does_not_reuse_retired_gemini_25_model(self):
        events = []
        with mock.patch.object(
            ws, "_trace_gemini_search",
            side_effect=lambda *args, **fields: events.append((args, fields)),
        ):
            ws._cooldown_gemini_search_key(
                "limited-key", "text_grounding", "gemini-3.8-flash", "route-a"
            )
            events.clear()
            with self.assertRaises(ws.GeminiSearchRateLimited):
                ws._gemini_grounded_request(
                    [{"text": "query"}], "limited-key", "gemini-2.5-flash",
                    10, "text_grounding", 64, route_id="route-a",
                )

        skips = [(args, fields) for args, fields in events if args[0] == "web_search_quota_skip"]
        self.assertEqual(len(skips), 1)
        self.assertEqual(skips[0][0][2], "key-cooldown")
        self.assertEqual(skips[0][1]["fallback_model"], "gemini-3.8-flash")
        self.assertNotIn("gemini-2.5-flash", [args[2] for args, _ in events])

    def test_key_and_daily_cooldowns_survive_process_state_reload(self):
        with tempfile.TemporaryDirectory() as directory:
            state_path = Path(directory) / "gemini_search_quota.json"
            with mock.patch.object(ws, "_gemini_search_quota_state_path", return_value=state_path):
                ws._cooldown_gemini_search_key("persisted-key", "text_grounding", "gemini-3.8-flash")
                self.assertTrue(ws._pause_gemini_search_for_day_if_all_routes_limited(
                    (("persisted-key", "gemini-3.8-flash", "route-a"),)
                ))
                self.assertTrue(state_path.exists())
                self.assertNotIn("persisted-key", state_path.read_text(encoding="utf-8"))

                with ws._GEMINI_SEARCH_STATE_LOCK:
                    ws._GEMINI_SEARCH_KEY_COOLDOWNS.clear()
                    ws._GEMINI_SEARCH_GLOBAL_COOLDOWN_UNTIL = 0.0
                    ws._GEMINI_SEARCH_QUOTA_STATE_LOADED = False

                self.assertGreater(ws._gemini_key_cooldown_remaining("persisted-key"), 0)
                self.assertGreater(ws._gemini_global_cooldown_remaining(), 0)


    def test_secondary_google_route_is_attempted_before_tavily_after_primary_429(self):
        events = []
        good = {
            "query": "concise",
            "search_queries": ["concise"],
            "date": "d",
            "engine": "google",
            "results": [{"title": "t", "url": "https://example.com", "snippet": "supported", "text": ""}],
        }

        def google(query, key, model, route_id=""):
            events.append(("google", key, route_id))
            if key == "key-a":
                ws._cooldown_gemini_search_key(key, "text_grounding", model, route_id)
                raise ws.GeminiSearchRateLimited("429")
            return dict(good)

        routes = (("key-a", "gemini-3.8-flash", "route-a"), ("key-b", "gemini-3.6-flash", "route-b"))
        with mock.patch.object(ws, "gemini_search", side_effect=google), \
                mock.patch.object(ws, "tavily_search", side_effect=AssertionError("Tavily must wait for Route B")):
            found = ws.research("query", "tavily-key", gemini_routes=routes)
        self.assertEqual(found["engine"], "google")
        self.assertEqual(events, [("google", "key-a", "route-a"), ("google", "key-b", "route-b")])

    def test_all_routes_429_pause_gemini_for_a_day_and_use_tavily_without_rewrite(self):
        calls = []
        tavily_result = {
            "query": "clean query",
            "date": "d",
            "engine": "tavily",
            "results": [{"title": "t", "url": "https://example.com", "snippet": "s", "text": ""}],
        }

        def google(query, key, model, route_id=""):
            calls.append(key)
            ws._cooldown_gemini_search_key(key, "text_grounding", model, route_id)
            raise ws.GeminiSearchRateLimited("429")

        routes = (("key-a", "gemini-3.8-flash", "route-a"), ("key-b", "gemini-3.6-flash", "route-b"))
        rewrite_calls = []
        with mock.patch.object(ws, "gemini_search", side_effect=google), \
                mock.patch.object(ws, "tavily_search", return_value=dict(tavily_result)) as tavily:
            found = ws.research(
                "clean query", "tavily-key", user_text="longer user message",
                gemini_routes=routes, query_rewrite=lambda: rewrite_calls.append("rewrite") or "rewritten",
            )
        self.assertEqual(calls, ["key-a", "key-b"])
        self.assertEqual(tavily.call_args.args[0], "clean query")
        self.assertEqual(rewrite_calls, [])
        self.assertEqual(found["engine"], "tavily")
        self.assertGreater(ws._gemini_global_cooldown_remaining(), 0)

        with mock.patch("kira.websearch.requests.post", side_effect=AssertionError("Gemini must stay paused")), \
                mock.patch.object(ws, "tavily_search", return_value=dict(tavily_result)):
            found_again = ws.research("next query", "tavily-key", gemini_routes=routes)
        self.assertEqual(found_again["engine"], "tavily")


class ImageSearchQuerySafetyTests(unittest.TestCase):
    def test_failed_image_description_never_falls_back_to_raw_user_text(self):
        images = [{"b64": "encoded", "mime": "image/png"}]
        with mock.patch.object(ws, "gemini_image_search", side_effect=ws.SearchError("model unavailable")), \\
                mock.patch.object(ws, "research") as research:
            with self.assertRaises(ws.SearchError) as ctx:
                ws.image_research(
                    images, "Please search this whole sentence exactly as written",
                    gemini=("key", "gemini-3.8-flash"), describe=None,
                )
        research.assert_not_called()
        self.assertIn("متن خام پیام", str(ctx.exception))


class SavingsTests(unittest.TestCase):
    def test_modes(self):
        self.assertEqual(ws.mode_for("آهنگ حالا که عشقه تو خورده در دیوار از کیه"), "phrase")
        self.assertEqual(ws.mode_for("اخبار امروز"), "news")
        self.assertEqual(ws.mode_for("پایتخت استرالیا"), "fact")

    def test_plain_fact_requests_no_page_text(self):
        seen = {}

        class R:
            status_code = 200
            def json(self): return {"results": [{"title": "t", "url": "http://a/1", "content": "c"}]}

        def post(url, json=None, **k):
            seen.update(json); return R()
        ws._CACHE.clear()
        with mock.patch("kira.websearch.requests.post", post):
            ws.tavily_search("پایتخت استرالیا", "k", mode="fact")
        self.assertNotIn("include_raw_content", seen)

    def test_focus_keeps_the_relevant_window_and_block_is_capped(self):
        long = "x " * 3000 + "حالا که عشقه تو خورده در دیوار" + " y" * 3000
        out = ws.focus_text(long, ws.core_tokens("حالا که عشقه تو خورده"), 300)
        self.assertIn("عشقه تو خورده", out)
        self.assertLessEqual(len(out), 300)
        found = {"query": "q", "date": "d", "engine": "tavily",
                 "results": [{"title": "t", "url": "http://a/%d" % i, "snippet": "s" * 400, "text": "z" * 900} for i in range(30)]}
        self.assertLess(len(ws.format_block(found)), ws.BLOCK_CHARS + len(ws.RULES) + 100)

    def test_cache_avoids_second_request(self):
        n = []

        class R:
            status_code = 200
            def json(self): return {"results": [{"title": "t", "url": "http://a/1", "content": "c"}]}
        ws._CACHE.clear()
        with mock.patch("kira.websearch.requests.post", lambda *a, **k: n.append(1) or R()):
            ws.tavily_search("same query here", "k"); ws.tavily_search("same query here", "k")
        self.assertEqual(len(n), 1)
