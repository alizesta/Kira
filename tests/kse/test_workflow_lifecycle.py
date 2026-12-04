"""Security and lifecycle tests for KSE-05.3 (owner-run; not auto-executed)."""
from __future__ import annotations

import hashlib
import json
import os
import tempfile
import unittest
from unittest.mock import patch
from dataclasses import replace
from pathlib import Path

from kira.kse.staged_patch import PatchManifestRecord, StagedPatchArtifact, StagedPatchError, StagedPatchService
import kira.kse.workflow_lifecycle as workflow_lifecycle_module
from kira.kse.workflow_lifecycle import (
    AuditJournal, ToolCallAudit, WorkflowLifecycle, WorkflowLifecycleError,
)


class _FakePatchService:
    def __init__(self) -> None:
        self.cleaned: list[tuple[str, str]] = []

    def verify_artifact(self, artifact: StagedPatchArtifact) -> None:
        if len(artifact.manifest.patch_sha256) != 64:
            raise AssertionError("Unexpected patch digest.")

    def cleanup_patch(
        self, patch_id: str, *, staging_worktree: str | Path,
        expected_patch_sha256: str | None = None,
    ) -> bool:
        self.cleaned.append((patch_id, str(staging_worktree)))
        return True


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

    def make_workflow(self, patch_service=None) -> WorkflowLifecycle:
        journal = AuditJournal(self.audit_path, workflow_id=self.workflow_id)
        return WorkflowLifecycle(
            journal=journal,
            source_revision=self.revision,
            correlation_id=self.correlation_id,
            staging_worktree=self.staging,
            provider="openrouter",
            model="deepseek-v4",
            prompt_version="prompt-7",
            template_version="template-3",
            patch_service=patch_service,
        )

    def make_artifact(self) -> StagedPatchArtifact:
        digest = hashlib.sha256(b"patch").hexdigest()
        manifest = PatchManifestRecord(
            schema_version="1.0", patch_id="patch-" + "b" * 32,
            base_revision=self.revision, head_revision=self.revision,
            files=(), patch_sha256=digest, protected_paths_touched=(),
            created_at="2026-12-04T00:00:00Z", correlation_id=self.correlation_id,
        )
        artifact_root = self.staging / ".kse" / "staged-patches" / manifest.patch_id
        artifact_root.mkdir(parents=True, exist_ok=True)
        patch_bytes = b"diff"
        digest_payload = manifest.to_dict()
        digest_payload.pop("patch_sha256")
        canonical_payload = json.dumps(
            digest_payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
        ).encode("utf-8")
        manifest = replace(
            manifest,
            patch_sha256=hashlib.sha256(canonical_payload + b"\0" + patch_bytes).hexdigest(),
        )
        (artifact_root / "change.patch").write_bytes(patch_bytes)
        manifest_payload = manifest.to_dict()
        manifest_bytes = json.dumps(
            manifest_payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
        ).encode("utf-8") + b"\n"
        (artifact_root / "manifest.json").write_bytes(manifest_bytes)
        return StagedPatchArtifact(
            manifest=manifest, unified_diff="diff", diff_preview="diff",
            export_path=str(artifact_root / "change.patch"),
            manifest_path=str(artifact_root / "manifest.json"),
            staged_files=(),
        )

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

    def test_pause_resume_and_terminal_state_rules(self) -> None:
        workflow = self.make_workflow()
        self.assertEqual(workflow.start(), "RUNNING")
        self.assertEqual(workflow.pause("owner_requested"), "PAUSED")
        self.assertEqual(workflow.resume(), "RUNNING")
        self.assertEqual(workflow.complete(), "COMPLETED")
        with self.assertRaisesRegex(WorkflowLifecycleError, "terminal"):
            workflow.cancel()

    def test_cancel_cleans_unhanded_off_staged_patch(self) -> None:
        cleanup = _FakePatchService()
        workflow = self.make_workflow(cleanup)
        workflow.start()
        artifact = self.make_artifact()
        workflow.attach_patch(artifact)
        self.assertEqual(workflow.cancel(), "CANCELLED")
        self.assertEqual(cleanup.cleaned, [(artifact.manifest.patch_id, str(self.staging))])

    def test_owner_handoff_can_be_reopened_and_integrity_checked(self) -> None:
        cleanup = _FakePatchService()
        workflow = self.make_workflow(cleanup)
        workflow.start()
        artifact = self.make_artifact()
        workflow.attach_patch(artifact)
        workflow.owner_diff_handoff(artifact)
        reopened = self.make_workflow(StagedPatchService())
        handoff = reopened.owner_handoff_paths()
        self.assertEqual(handoff["patch_sha256"], artifact.patch_sha256)
        self.assertEqual(Path(handoff["diff_path"]).read_text(encoding="utf-8"), "diff")

    def test_owner_handoff_preserves_patch_on_cancel(self) -> None:
        cleanup = _FakePatchService()
        workflow = self.make_workflow(cleanup)
        workflow.start()
        artifact = self.make_artifact()
        workflow.attach_patch(artifact)
        handoff = workflow.owner_diff_handoff(artifact)
        self.assertEqual(handoff["patch_sha256"], artifact.patch_sha256)
        self.assertEqual(workflow.cancel(), "CANCELLED")
        self.assertEqual(cleanup.cleaned, [])

    def test_interrupted_running_work_recovers_paused_and_cleans_patch(self) -> None:
        cleanup = _FakePatchService()
        first = self.make_workflow(cleanup)
        first.start()
        artifact = self.make_artifact()
        first.attach_patch(artifact)
        recovered = self.make_workflow(cleanup)
        self.assertEqual(recovered.state, "PAUSED")
        self.assertEqual(len(cleanup.cleaned), 1)
        self.assertEqual(recovered.resume(), "RUNNING")

    def test_interrupted_cancel_finishes_cancellation(self) -> None:
        cleanup = _FakePatchService()
        first = self.make_workflow(cleanup)
        first.start()
        first.attach_patch(self.make_artifact())
        first._transition("CANCEL_REQUESTED", "CANCEL_REQUESTED")
        recovered = self.make_workflow(cleanup)
        self.assertEqual(recovered.state, "CANCELLED")
        self.assertEqual(len(cleanup.cleaned), 1)

    def test_tool_call_records_hashes_not_arguments_or_results(self) -> None:
        workflow = self.make_workflow()
        workflow.start()
        workflow.record_tool_call(
            tool_id="repo.read", status="SUCCEEDED",
            arguments={"path": "src/main.py", "token": "secret-value"},
            result={"content": "private source"},
        )
        raw = self.audit_path.read_text(encoding="utf-8")
        self.assertNotIn("secret-value", raw)
        self.assertNotIn("private source", raw)
        self.assertIn("arguments_sha256", raw)
        self.assertIn("result_sha256", raw)

    def test_invalid_transition_does_not_append_event(self) -> None:
        workflow = self.make_workflow()
        before = len(workflow.journal.events())
        with self.assertRaisesRegex(WorkflowLifecycleError, "Invalid lifecycle transition"):
            workflow.pause()
        self.assertEqual(len(workflow.journal.events()), before)

    def test_staged_patch_cleanup_removes_only_the_named_artifact(self) -> None:
        patch_id = "patch-" + "d" * 32
        target = self.staging / ".kse" / "staged-patches" / patch_id
        (target / "worktree").mkdir(parents=True)
        (target / "change.patch").write_text("diff", encoding="utf-8")
        (target / "manifest.json").write_text(
            '{"patch_id":"' + patch_id + '"}', encoding="utf-8",
        )
        self.assertTrue(StagedPatchService().cleanup_patch(patch_id, staging_worktree=self.staging))
        self.assertFalse(target.exists())
        self.assertTrue((self.staging / ".git" / "HEAD").is_file())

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

    def test_staged_patch_cleanup_rejects_wrong_manifest_identity(self) -> None:
        stage = self.staging
        patch_id = "patch-" + "c" * 32
        target = stage / ".kse" / "staged-patches" / patch_id
        target.mkdir(parents=True)
        (target / "manifest.json").write_text('{"patch_id":"other"}', encoding="utf-8")
        with self.assertRaisesRegex(StagedPatchError, "identity or digest mismatch"):
            StagedPatchService().cleanup_patch(patch_id, staging_worktree=stage)


if __name__ == "__main__":
    unittest.main()
