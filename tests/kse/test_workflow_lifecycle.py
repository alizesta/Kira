"""Security and lifecycle tests for KSE-05.3 (owner-run; not auto-executed)."""
from __future__ import annotations

import hashlib
import os
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

import kira.kse.workflow_lifecycle as workflow_lifecycle_module
from kira.kse.workflow_lifecycle import (
    AuditJournal, ToolCallAudit, WorkflowLifecycleError,
)


class AuditLifecycleTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.audit_path = self.root / ".kse" / "workflows" / "wf-test" / "audit.jsonl"
        self.staging = self.root / "staging"
        self.staging.mkdir()
        (self.staging / ".git").mkdir()
        (self.staging / ".git" / "HEAD").write_text("ref: refs/heads/staging\n", encoding="utf-8")
        self.workflow_id = "wf-test"
        self.correlation_id = "corr-test"
        self.revision = "a" * 40

    def test_audit_journal_is_correlated_and_hash_chained(self) -> None:
        journal = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        event = journal.append(
            event_type="TEST_EVENT", correlation_id=self.correlation_id,
            source_revision=self.revision,
            tool_calls=(ToolCallAudit(
                tool_id="shell.inspect", status="SUCCEEDED",
                arguments_sha256=hashlib.sha256(b"args").hexdigest(),
            ),),
        )
        self.assertEqual(event.sequence, 1)
        self.assertEqual(event.correlation_id, self.correlation_id)
        self.assertTrue(journal.verify())
        self.assertEqual(len(journal.events()), 1)

    def test_secrets_are_redacted_and_raw_tool_payload_is_never_written(self) -> None:
        journal = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        journal.append(
            event_type="REDACTION_TEST", correlation_id=self.correlation_id,
            source_revision=self.revision,
            details={
                "api_key": "do-not-store-this",
                "message": "Authorization: Bearer abcdefghijklmnopqrstuvwxyz",
                "safe": "normal diagnostic",
            },
        )
        raw = self.audit_path.read_text(encoding="utf-8")
        self.assertNotIn("do-not-store-this", raw)
        self.assertNotIn("abcdefghijklmnopqrstuvwxyz", raw)
        self.assertIn("[REDACTED]", raw)
        self.assertIn("normal diagnostic", raw)

    def test_audit_redacts_private_keys_cloud_keys_and_jwt_values(self) -> None:
        journal = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        pem = (
            "-----BEGIN PRIVATE KEY-----\n"
            "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC fake-private-material\n"
            "-----END PRIVATE KEY-----"
        )
        aws_access_key = "AKIAIOSFODNN7EXAMPLE"
        github_token = "ghu_abcdefghijklmno1234567890"
        jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyIn0.signaturepayloadvalue123"
        journal.append(
            event_type="REDACTION_HARDENING",
            correlation_id=self.correlation_id,
            source_revision=self.revision,
            details={
                "diagnostic": f"key={aws_access_key}; session={jwt}; github={github_token}",
                "certificate": pem,
                "private key": "unarmored-private-material",
                "jwt": "sensitive-jwt-claim",
                "safe": "redaction remains selective",
            },
        )

        raw = self.audit_path.read_text(encoding="utf-8")
        self.assertNotIn("MIIEvQIBADANBgkqhkiG9w0BAQEFAASC", raw)
        self.assertNotIn("unarmored-private-material", raw)
        self.assertNotIn("sensitive-jwt-claim", raw)
        self.assertNotIn(aws_access_key, raw)
        self.assertNotIn(github_token, raw)
        self.assertNotIn(jwt, raw)
        self.assertIn("[REDACTED]", raw)
        self.assertIn("redaction remains selective", raw)

    def test_tampered_audit_record_fails_closed(self) -> None:
        journal = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        journal.append(
            event_type="TEST_EVENT", correlation_id=self.correlation_id,
            source_revision=self.revision,
        )
        raw = self.audit_path.read_text(encoding="utf-8").replace("TEST_EVENT", "ALTERED_EVENT")
        self.audit_path.write_text(raw, encoding="utf-8")
        with self.assertRaisesRegex(WorkflowLifecycleError, "hash verification"):
            journal.verify()

    def test_audit_journal_rejects_hard_link_alias_before_append(self) -> None:
        self.audit_path.parent.mkdir(parents=True, exist_ok=True)
        outside = self.root / "outside-audit-sentinel.jsonl"
        outside.write_text("must not be appended to", encoding="utf-8")
        try:
            os.link(outside, self.audit_path)
        except (OSError, NotImplementedError) as exc:
            self.skipTest(f"hard-link creation is unavailable on this filesystem: {type(exc).__name__}")
        with self.assertRaisesRegex(WorkflowLifecycleError, "symbolic link or hard link"):
            AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        self.assertEqual(outside.read_text(encoding="utf-8"), "must not be appended to")

    def test_audit_append_rechecks_hard_link_count_on_open_handle(self) -> None:
        journal = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        journal.append(
            event_type="BEFORE_RACE",
            correlation_id=self.correlation_id,
            source_revision=self.revision,
        )
        outside = self.root / "audit-alias-created-between-check-and-open.jsonl"
        original_bytes = self.audit_path.read_bytes()
        real_open = os.open

        def link_before_append_open(path, flags, *args, **kwargs):
            if Path(path) == self.audit_path and flags & os.O_APPEND and not outside.exists():
                os.link(self.audit_path, outside)
            return real_open(path, flags, *args, **kwargs)

        with patch.object(workflow_lifecycle_module.os, "open", side_effect=link_before_append_open):
            with self.assertRaisesRegex(WorkflowLifecycleError, "Audit append failed"):
                journal.append(
                    event_type="RACE_MUST_NOT_APPEND",
                    correlation_id=self.correlation_id,
                    source_revision=self.revision,
                )

        self.assertTrue(outside.is_file())
        self.assertEqual(outside.read_bytes(), original_bytes)
        self.assertEqual(self.audit_path.read_bytes(), original_bytes)

    def test_audit_journal_can_append_after_verified_restart(self) -> None:
        first = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        first.append(
            event_type="FIRST_EVENT", correlation_id=self.correlation_id,
            source_revision=self.revision,
        )
        reopened = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        second = reopened.append(
            event_type="SECOND_EVENT", correlation_id=self.correlation_id,
            source_revision=self.revision,
        )
        self.assertEqual(second.sequence, 2)
        self.assertEqual(len(reopened.events()), 2)

