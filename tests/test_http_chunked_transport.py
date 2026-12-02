"""Regression coverage for HTTP chunked and gzip-compressed provider responses."""
import gzip
import threading
import time
import unittest
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import requests

from kira.hybrid_providers import BaseProvider, iter_sse


@contextmanager
def _chunked_response(payload, content_type, *, compressed=True):
    wire_body = gzip.compress(payload, mtime=0) if compressed else payload
    chunks = [wire_body[index:index + 7] for index in range(0, len(wire_body), 7)]

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Transfer-Encoding", "chunked")
            if compressed:
                self.send_header("Content-Encoding", "gzip")
            self.end_headers()
            try:
                for chunk in chunks:
                    self.wfile.write(f"{len(chunk):X}\\r\\n".encode("ascii") + chunk + b"\\r\\n")
                    self.wfile.flush()
                self.wfile.write(b"0\\r\\n\\r\\n")
                self.wfile.flush()
            except BrokenPipeError:
                pass

        def log_message(self, *_args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    worker = threading.Thread(target=server.serve_forever, daemon=True)
    worker.start()
    response = None
    try:
        response = requests.get(
            f"http://127.0.0.1:{server.server_port}/",
            stream=True,
            headers={"Accept-Encoding": "gzip" if compressed else "identity"},
            timeout=(2, 2),
        )
        yield response
    finally:
        if response is not None:
            response.close()
        server.shutdown()
        server.server_close()
        worker.join(timeout=2)


class ChunkedTransportTests(unittest.TestCase):
    def test_sse_reads_chunked_gzip_response_with_one_reader(self):
        payload = (
            b'data: {"candidates":[{"content":{"parts":[{"text":"hello"}]}}]}\\r\\n\\r\\n'
            b"data: [DONE]\\r\\n\\r\\n"
        )
        first_byte_events = []
        with _chunked_response(payload, "text/event-stream") as response:
            events = list(iter_sse(response, on_first_byte=lambda: first_byte_events.append(True)))

        self.assertEqual(events, ['{"candidates":[{"content":{"parts":[{"text":"hello"}]}}]}', "[DONE]"])
        self.assertEqual(first_byte_events, [True])

    def test_google_json_reader_reads_chunked_gzip_response_with_one_reader(self):
        expected = {"candidates": [{"content": {"parts": [{"text": "سلام"}]}}]}
        provider = BaseProvider({
            "base_url": "https://generativelanguage.googleapis.com/v1beta",
            "model": "gemini-4-hydrogen",
        })
        with _chunked_response(
            __import__("json").dumps(expected, ensure_ascii=False).encode("utf-8"),
            "application/json",
        ) as response:
            actual = provider._read_json_response(response, time.monotonic())

        self.assertEqual(actual, expected)


if __name__ == "__main__":
    unittest.main()
