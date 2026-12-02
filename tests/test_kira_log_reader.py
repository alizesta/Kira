import json
import os
import tempfile
import unittest
from pathlib import Path

from kira.tools.access import PathPolicy
from kira.tools.kira_log_reader import KiraLogReader, MAX_OUTPUT_CHARS
from kira.tools.registry import ToolError, READ


class KiraLogReaderTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        self.app = self.base / "app"
        self.data = self.base / "data"
        self.logs = self.data / "logs"
        self.app.mkdir()
        (self.logs / "issues").mkdir(parents=True)
        self.tool = KiraLogReader(PathPolicy({}, self.data, self.app))

    def tearDown(self):
        self.tmp.cleanup()

    def write_lines(self, name, rows):
        path = self.logs / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(row if isinstance(row, str)
                                  else json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
                        encoding="utf-8")
        return path

    def test_correlates_final_model_and_failed_status_codes(self):
        rid = "req-hydrogen-42"
        self.write_lines("request_trace.jsonl", [
            {"request_id": rid, "phase": "request_start"},
            {"request_id": rid, "phase": "route_failed", "provider": "google", "model": "gemini-4-hydrogen", "error_kind": "server", "status_code": 503},
            {"request_id": rid, "phase": "route_failed", "provider": "google", "model": "gemini-3.8-flash", "error_kind": "rate", "status_code": 429},
            {"request_id": rid, "phase": "request_completed", "provider": "google", "model": "gemini-3.8-flash", "result": "success"},
        ])
        self.write_lines("gemini_trace.jsonl", [
            {"request_id": rid, "phase": "request", "model": "gemini-4-hydrogen"},
            {"request_id": rid, "phase": "response", "model": "gemini-4-hydrogen", "status_code": 503},
        ])
        out = self.tool.run({"request_id": rid})
        self.assertIn("مدل پاسخ‌دهنده: google / gemini-3.8-flash", out)
        self.assertIn("HTTP 503", out)
        self.assertIn("HTTP 429", out)
        self.assertIn(rid, out)

    def test_timeout_is_reported(self):
        rid = "req-timeout"
        self.write_lines("request_trace.jsonl", [
            {"request_id": rid, "phase": "route_failed", "provider": "google", "model": "gemini-4-hydrogen", "error_kind": "timeout"},
            {"request_id": rid, "phase": "request_completed", "provider": "ollama", "model": "local-model", "result": "success"},
        ])
        out = self.tool.run({"request_id": rid})
        self.assertIn("timeout", out)
        self.assertIn("local-model", out)

    def test_filters_by_model_and_search_text(self):
        self.write_lines("gemini_trace.jsonl", [
            {"request_id": "a", "phase": "route_failed", "model": "gemini-4-hydrogen", "error_kind": "timeout"},
            {"request_id": "b", "phase": "route_failed", "model": "gemini-3.8-flash", "status_code": 503, "error_kind": "server"},
        ])
        by_model = self.tool.run({"source": "gemini_trace.jsonl", "model": "HYDROGEN"})
        self.assertIn("gemini-4-hydrogen", by_model)
        self.assertNotIn('"request_id": "b"', by_model)
        by_query = self.tool.run({"source": "gemini_trace.jsonl", "query": "gemini-3.8-flash"})
        self.assertIn('"request_id": "b"', by_query)
        self.assertNotIn('"request_id": "a"', by_query)

    def test_only_allowlisted_files_and_no_path_arguments(self):
        self.write_lines("secret.txt", ["ERROR must not be read"])
        self.write_lines("request_trace.jsonl", ["ERROR allowed-marker"])
        with self.assertRaises(ToolError):
            self.tool.run({"source": "../../secret.txt"})
        with self.assertRaises(ToolError):
            self.tool.run({"source": "secret.txt"})
        out = self.tool.run({"source": "request_trace.jsonl"})
        self.assertIn("allowed-marker", out)
        self.assertNotIn("must not be read", out)
        self.assertNotIn("tail:", out)

    def test_all_runtime_and_issue_files_are_scanned_not_sampled(self):
        for index in range(7):
            self.write_lines(f"runtime-W49-{index}.log", [f"ERROR runtime-marker-{index}"])
        for index in range(10):
            self.write_lines(f"issues/issue-{index}.md", [f"ERROR issue-marker-{index}"])
        out = self.tool.run({"source": "all", "lines": 100})
        self.assertIn("runtime-marker-6", out)
        self.assertIn("issue-marker-9", out)
        self.assertIn("runtime-W49-0.log", out)
        self.assertIn("issues/issue-0.md", out)

    def test_prefixed_runtime_json_event_is_parsed_and_correlated(self):
        self.write_lines("runtime-W49-2026.log", [
            '2026-12-02T07:48:33.153+03:30 [event] [thread=15264] {"event":"provider_error","request_id":"runtime-rid","component":"provider","model":"gemini-4-hydrogen","message":"ReadTimeout"}'
        ])
        out = self.tool.run({"source": "runtime"})
        self.assertIn("runtime-rid", out)
        self.assertIn("ReadTimeout", out)

    def test_symlinks_outside_logs_are_rejected(self):
        outside = self.base / "outside.log"
        outside.write_text("outside secret", encoding="utf-8")
        link = self.logs / "runtime-escape.log"
        try:
            os.symlink(outside, link)
        except (OSError, NotImplementedError):
            self.skipTest("symlinks unavailable")
        self.assertNotIn("outside secret", self.tool.run({"source": "runtime"}))

    def test_api_keys_are_scrubbed_and_output_is_capped(self):
        secret = "AIza" + "a" * 34
        self.write_lines("crash_native.log", [secret + " " + ("x" * 2000) for _ in range(12)])
        out = self.tool.run({"source": "crash_native.log", "lines": 100})
        self.assertNotIn(secret, out)
        self.assertLessEqual(len(out), MAX_OUTPUT_CHARS)

    def test_large_file_is_reported_as_partially_scanned(self):
        from kira.tools.kira_log_reader import MAX_SCAN_BYTES
        path = self.write_lines("runtime-large.log", ["ERROR large-log-marker"])
        with path.open("ab") as handle:
            handle.truncate(MAX_SCAN_BYTES + 1)
        out = self.tool.run({"source": "runtime"})
        self.assertIn("پوشش ناقص: 1 فایل", out)
        self.assertIn("فقط انتهای مجاز", out)

    def test_findings_are_bounded_and_raw_lines_are_not_returned(self):
        self.write_lines("request_trace.jsonl", [
            {"request_id": f"req-{i}", "phase": "route_failed", "model": "m", "error_kind": "timeout",
             "message": f"timeout-marker-{i}"}
            for i in range(120)
        ])
        out = self.tool.run({"source": "request_trace.jsonl", "lines": 7})
        self.assertIn("شواهد ارائه‌شده به مدل: 7", out)
        self.assertIn("timeout-marker-", out)
        self.assertNotIn('"phase": "route_failed"', out)
        self.assertNotIn("tail:", out)

    def test_reader_has_no_filesystem_mutation_calls(self):
        before = {p.relative_to(self.base): p.read_bytes() for p in self.base.rglob("*") if p.is_file()}
        self.tool.run({"source": "all", "lines": 5})
        after = {p.relative_to(self.base): p.read_bytes() for p in self.base.rglob("*") if p.is_file()}
        self.assertEqual(before, after)
        source = Path(__import__("kira.tools.kira_log_reader", fromlist=["x"]).__file__).read_text(encoding="utf-8")
        for forbidden in ("write_text(", "write_bytes(", "unlink(", "rmdir(", "os.remove(", "os.rename(", "os.replace(", "shutil."):
            self.assertNotIn(forbidden, source)

    def test_registered_as_read_only_model_function(self):
        from kira.tools.builtin import build_registry
        registry = build_registry(PathPolicy({}, self.data, self.app))
        tool = registry.get("kira_read_logs")
        self.assertIsNotNone(tool)
        self.assertEqual(tool.level, READ)
        self.assertEqual(tool.categories, ("selfdiag",))
        self.assertEqual(tool.max_chars, 14000)
        schema = tool.json_schema()
        self.assertIn("source", schema["parameters"]["properties"])
        self.assertNotIn("path", schema["parameters"]["properties"])


if __name__ == "__main__":
    unittest.main()
