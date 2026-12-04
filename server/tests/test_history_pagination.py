"""Focused contract tests for signed Core history cursors.

Run from the repository root with PYTHONPATH=server and unittest discovery.
"""
from datetime import datetime, timedelta, timezone
import os
import unittest
from unittest.mock import patch
import uuid

from fastapi import HTTPException

from sqlalchemy import create_engine
from sqlalchemy.orm import sessionmaker
from sqlalchemy.pool import StaticPool

from kira_core.app import (
    Account, Base, Conversation, Message, _decode_history_cursor, _encode_history_cursor,
    list_conversations, list_messages,
)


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
        self.engine = create_engine(
            "sqlite://", connect_args={"check_same_thread": False}, poolclass=StaticPool
        )
        Base.metadata.create_all(self.engine)
        self.db = sessionmaker(bind=self.engine, expire_on_commit=False)()
        self.account = Account(
            id=self.account_id,
            email="pagination-test@example.invalid",
            display_name="Pagination Test",
            password_hash="not-used-in-this-test",
        )
        self.db.add(self.account)
        self.db.commit()
        self.addCleanup(self.engine.dispose)
        self.addCleanup(self.db.close)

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


    def test_conversation_pages_are_stable_and_do_not_repeat_rows(self):
        rows = []
        base_time = datetime(2026, 12, 1, tzinfo=timezone.utc)
        for index in range(5):
            row = Conversation(
                id=str(uuid.uuid4()),
                account_id=self.account_id,
                character_id="kira",
                title=f"Conversation {index}",
                created_at=base_time + timedelta(minutes=index),
                updated_at=base_time + timedelta(minutes=index),
            )
            rows.append(row)
            self.db.add(row)
        self.db.commit()

        first = list_conversations(None, None, 2, self.account, self.db)
        second = list_conversations(None, first["next_cursor"], 2, self.account, self.db)
        third = list_conversations(None, second["next_cursor"], 2, self.account, self.db)
        ids = [item["id"] for page in (first, second, third) for item in page["items"]]
        expected = [row.id for row in sorted(rows, key=lambda item: (item.created_at, item.id), reverse=True)]
        self.assertEqual(ids, expected)
        self.assertTrue(first["has_more"])
        self.assertTrue(second["has_more"])
        self.assertFalse(third["has_more"])
        self.assertIsNone(third["next_cursor"])

    def test_message_pages_are_stable_with_equal_timestamps(self):
        conversation = Conversation(
            id=str(uuid.uuid4()), account_id=self.account_id, character_id="kira",
            title="Messages", created_at=self.timestamp, updated_at=self.timestamp,
        )
        self.db.add(conversation)
        self.db.flush()
        rows = []
        for index in range(5):
            row = Message(
                id=str(uuid.uuid4()), account_id=self.account_id,
                conversation_id=conversation.id, role="user", content=f"message {index}",
                created_at=self.timestamp,
            )
            rows.append(row)
            self.db.add(row)
        self.db.commit()

        first = list_messages(conversation.id, None, 2, self.account, self.db)
        second = list_messages(conversation.id, first["next_cursor"], 2, self.account, self.db)
        third = list_messages(conversation.id, second["next_cursor"], 2, self.account, self.db)
        ids = [item["id"] for page in (first, second, third) for item in page["items"]]
        expected = [row.id for row in sorted(rows, key=lambda item: (item.created_at, item.id))]
        self.assertEqual(ids, expected)
        self.assertTrue(first["has_more"])
        self.assertTrue(second["has_more"])
        self.assertFalse(third["has_more"])

    def test_message_history_is_account_scoped(self):
        other_account_id = str(uuid.uuid4())
        self.db.add(Account(id=other_account_id, email="other-pagination@example.invalid", display_name="Other", password_hash="unused"))
        self.db.flush()
        conversation = Conversation(
            id=str(uuid.uuid4()), account_id=other_account_id, character_id="kira",
            title="Other account", created_at=self.timestamp, updated_at=self.timestamp,
        )
        self.db.add(conversation)
        self.db.commit()
        with self.assertRaises(HTTPException) as error:
            list_messages(conversation.id, None, 10, self.account, self.db)
        self.assertEqual(error.exception.status_code, 404)

    def test_page_limits_are_enforced(self):
        from fastapi import HTTPException
        with self.assertRaises(HTTPException) as error:
            list_conversations(None, None, 201, self.account, self.db)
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
