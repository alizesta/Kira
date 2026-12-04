"""Focused contract tests for signed Core history cursors.

Run from the repository root with PYTHONPATH=server and unittest discovery.
"""
from datetime import datetime, timezone
import os
import unittest
from unittest.mock import patch
import uuid

from fastapi import HTTPException

from kira_core.app import _decode_history_cursor, _encode_history_cursor


class HistoryCursorTests(unittest.TestCase):
    def setUp(self):
        self.account_id = str(uuid.uuid4())
        self.scope = "kira"
        self.row_id = str(uuid.uuid4())
        self.timestamp = datetime(2026, 12, 5, 12, 30, tzinfo=timezone.utc)
        self.secret = "test-only-token-secret-with-more-than-32-characters"
        self.environment = patch.dict(os.environ, {"KIRA_TOKEN_SECRET": self.secret})
        self.environment.start()
        self.addCleanup(self.environment.stop)

    def test_round_trip_preserves_position(self):
        cursor = _encode_history_cursor(
            "conversations", self.account_id, self.scope, self.timestamp, self.row_id
        )
        timestamp, row_id = _decode_history_cursor(
            cursor, "conversations", self.account_id, self.scope
        )
        self.assertEqual(timestamp, self.timestamp)
        self.assertEqual(row_id, self.row_id)

    def test_cursor_is_bound_to_account_and_scope(self):
        cursor = _encode_history_cursor(
            "messages", self.account_id, "conversation:" + self.scope,
            self.timestamp, self.row_id
        )
        with self.assertRaises(HTTPException) as error:
            _decode_history_cursor(cursor, "messages", str(uuid.uuid4()), "conversation:" + self.scope)
        self.assertEqual(error.exception.status_code, 422)
        with self.assertRaises(HTTPException):
            _decode_history_cursor(cursor, "messages", self.account_id, "another-conversation")

    def test_tampered_or_malformed_cursor_is_rejected(self):
        cursor = _encode_history_cursor(
            "conversations", self.account_id, self.scope, self.timestamp, self.row_id
        )
        tampered = cursor[:-1] + ("A" if cursor[-1] != "A" else "B")
        for value in (tampered, "not-a-cursor", "é" * 8, "a." + "b" * 43):
            with self.subTest(value=value[:20]):
                with self.assertRaises(HTTPException) as error:
                    _decode_history_cursor(value, "conversations", self.account_id, self.scope)
                self.assertEqual(error.exception.status_code, 422)

    def test_cursor_kind_cannot_be_reused_for_another_endpoint(self):
        cursor = _encode_history_cursor(
            "conversations", self.account_id, self.scope, self.timestamp, self.row_id
        )
        with self.assertRaises(HTTPException) as error:
            _decode_history_cursor(cursor, "messages", self.account_id, self.scope)
        self.assertEqual(error.exception.status_code, 422)


if __name__ == "__main__":
    unittest.main()
