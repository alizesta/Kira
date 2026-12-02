"""SearchWorker must never send the literal chat message when query cleanup fails."""
import unittest
from unittest.mock import patch

from kira.ui.workers import SearchWorker


class SearchWorkerQuerySafetyTests(unittest.TestCase):
    def run_worker(self, worker):
        events = []
        worker.done.connect(lambda token, ok, result: events.append((token, ok, result)))
        worker.run()
        self.assertEqual(len(events), 1)
        return events[0]

    def test_missing_or_invalid_rewrite_never_calls_a_search_engine(self):
        worker = SearchWorker(1, "RAW FULL USER SENTENCE", "key", "basic", rewrite=lambda: "")
        with patch("kira.websearch.research") as research:
            result = self.run_worker(worker)
        research.assert_not_called()
        self.assertEqual(result[0], 1)
        self.assertFalse(result[1])
        self.assertIn("متن خام پیام جست‌وجو نشد", result[2])

    def test_google_route_defers_query_rewrite_until_external_fallback(self):
        rewrite_calls = []
        worker = SearchWorker(
            3,
            "RAW FULL USER SENTENCE",
            "key",
            "basic",
            rewrite=lambda: rewrite_calls.append("called") or "clean fallback query",
            user_text="RAW FULL USER SENTENCE",
            gemini=("google-key", "gemini-3.8-flash"),
            gemini_routes=(("google-key", "gemini-3.8-flash", "route-google"),),
        )
        expected = {"engine": "google", "query": "clean model query", "results": []}
        with patch("kira.websearch.research", return_value=expected) as research:
            result = self.run_worker(worker)
        self.assertTrue(result[1])
        self.assertEqual(rewrite_calls, [])
        self.assertEqual(research.call_args.args[0], "RAW FULL USER SENTENCE")
        self.assertEqual(research.call_args.kwargs["gemini"], ("google-key", "gemini-3.8-flash"))
        self.assertEqual(
            research.call_args.kwargs["gemini_routes"],
            (("google-key", "gemini-3.8-flash", "route-google"),),
        )
        self.assertIs(research.call_args.kwargs["query_rewrite"], worker.rewrite)

    def test_only_the_clean_model_query_reaches_search_engines(self):
        worker = SearchWorker(
            2, "RAW FULL USER SENTENCE", "key", "basic",
            rewrite=lambda: 'Query: "clean query"',
        )
        expected = {"engine": "tavily", "query": "clean query", "results": []}
        with patch("kira.websearch.research", return_value=expected) as research:
            result = self.run_worker(worker)
        self.assertTrue(result[1])
        research.assert_called_once_with(
            "clean query", "key", "basic", "clean query",
            gemini=None, fallback=True,
        )


if __name__ == "__main__":
    unittest.main()
