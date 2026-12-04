"""Regression tests for KSE-06.1 validation tier/report semantics.

These tests are authored for owner execution; implementation work does not run them.
"""
from __future__ import annotations

import json
import unittest
from pathlib import Path

from kira.kse.validation import (
    CheckStatus,
    ReportStatus,
    ValidationCheckDefinition,
    ValidationCheckResult,
    ValidationMode,
    ValidationRegistry,
    ValidationTier,
    default_validation_tiers,
)


EVIDENCE = ({"ref_id": "run:static-001", "kind": "tool_result", "revision": "a" * 40},)


class ValidationRegistryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.registry = ValidationRegistry()

    def test_default_registry_covers_all_required_validation_tiers(self) -> None:
        tiers = {check.tier for check in self.registry.checks}
        self.assertEqual(
            tiers,
            {
                ValidationTier.STATIC,
                ValidationTier.IMPORT_SYNTAX,
                ValidationTier.FOCUSED_TESTS,
                ValidationTier.REGRESSION_TESTS,
                ValidationTier.PACKAGE_BUILD,
                ValidationTier.OWNER_HARDWARE,
            },
        )
        hardware = next(item for item in self.registry.checks if item.tier is ValidationTier.OWNER_HARDWARE)
        self.assertTrue(hardware.owner_only)
        self.assertIsNone(hardware.command)

    def test_missing_results_are_explicit_not_run_and_never_promotable(self) -> None:
        report = self.registry.build_report(patch_sha256="a" * 64)
        payload = report.to_dict()
        self.assertEqual(report.status, ReportStatus.NOT_RUN)
        self.assertFalse(report.promotable)
        self.assertEqual(len(payload["checks"]), len(default_validation_tiers()))
        self.assertTrue(all(item["status"] == "NOT_RUN" for item in payload["checks"]))
        self.assertTrue(all("mandatory" in item and "tier" in item for item in payload["checks"]))

    def test_mandatory_pass_with_evidence_and_optional_waiver_is_promotable(self) -> None:
        registry = ValidationRegistry(
            (
                ValidationCheckDefinition(
                    "static.diff", ValidationTier.STATIC, "Diff check", "git diff --check",
                ),
                ValidationCheckDefinition(
                    "hardware.gpu", ValidationTier.OWNER_HARDWARE, "GPU check", None,
                    mandatory=False, owner_only=True,
                ),
            )
        )
        report = registry.build_report(
            patch_sha256="b" * 64,
            mode=ValidationMode.OWNER_LOCAL,
            results={
                "static.diff": ValidationCheckResult(
                    "static.diff", CheckStatus.PASS, evidence_refs=EVIDENCE,
                    exit_code=0, duration_ms=12,
                ),
                "hardware.gpu": ValidationCheckResult(
                    "hardware.gpu", CheckStatus.WAIVED, waiver_reason="No GPU hardware available for this review.",
                ),
            },
        )
        self.assertEqual(report.status, ReportStatus.PASS)
        self.assertTrue(report.promotable)
        statuses = {item["check_id"]: item["status"] for item in report.checks}
        self.assertEqual(statuses["hardware.gpu"], "WAIVED")
        self.assertEqual(
            next(item for item in report.checks if item["check_id"] == "hardware.gpu")["waiver_reason"],
            "No GPU hardware available for this review.",
        )

    def test_mandatory_check_cannot_be_waived(self) -> None:
        with self.assertRaisesRegex(ValueError, "cannot be waived"):
            self.registry.build_report(
                patch_sha256="c" * 64,
                results={
                    "static.diff_check": ValidationCheckResult(
                        "static.diff_check", CheckStatus.WAIVED, waiver_reason="Skipped by operator.",
                    )
                },
            )

    def test_missing_optional_result_remains_visible_without_becoming_pass(self) -> None:
        registry = ValidationRegistry(
            (
                ValidationCheckDefinition("required", ValidationTier.STATIC, "Required", "true"),
                ValidationCheckDefinition(
                    "optional", ValidationTier.OWNER_HARDWARE, "Optional", None,
                    mandatory=False, owner_only=True,
                ),
            )
        )
        report = registry.build_report(
            patch_sha256="d" * 64,
            results={
                "required": ValidationCheckResult("required", CheckStatus.PASS, evidence_refs=EVIDENCE),
            },
        )
        self.assertEqual(report.status, ReportStatus.PASS)
        # The absent optional check remains visible; it is not silently converted to PASS.
        optional = next(item for item in report.checks if item["check_id"] == "optional")
        self.assertEqual(optional["status"], "NOT_RUN")
        self.assertFalse(any(item["status"] == "PASS" for item in report.checks if item["check_id"] == "optional"))

    def test_mandatory_blocked_and_failed_results_are_not_passed(self) -> None:
        blocked = self.registry.build_report(
            patch_sha256="e" * 64,
            results={
                "static.diff_check": ValidationCheckResult(
                    "static.diff_check", CheckStatus.BLOCKED, detail="Toolchain unavailable.",
                )
            },
        )
        self.assertEqual(blocked.status, ReportStatus.BLOCKED)
        failed = self.registry.build_report(
            patch_sha256="f" * 64,
            results={
                "static.diff_check": ValidationCheckResult(
                    "static.diff_check", CheckStatus.FAIL, detail="Whitespace errors detected.", exit_code=2,
                )
            },
        )
        self.assertEqual(failed.status, ReportStatus.FAIL)

    def test_secret_values_are_redacted_from_report_summaries_and_commands(self) -> None:
        registry = ValidationRegistry((
            ValidationCheckDefinition("static.diff", ValidationTier.STATIC, "Diff", "tool --token placeholder"),
        ))
        report = registry.build_report(
            patch_sha256="2" * 64,
            results={
                "static.diff": ValidationCheckResult(
                    "static.diff", CheckStatus.FAIL,
                    detail="Request failed with token=ghp_abcdefghijklmnopqrstuvwxyz123456",
                    command="tool --api-key sk-abcdefghijklmnopqrstuvwxyz123456",
                )
            },
        )
        serialized = repr(report.to_dict())
        self.assertNotIn("ghp_abcdefghijklmnopqrstuvwxyz123456", serialized)
        self.assertNotIn("sk-abcdefghijklmnopqrstuvwxyz123456", serialized)
        self.assertIn("[REDACTED]", serialized)

    def test_passing_check_requires_evidence(self) -> None:
        with self.assertRaisesRegex(ValueError, "requires at least one evidence"):
            ValidationCheckResult("check", CheckStatus.PASS)

    def test_invalid_patch_hash_unknown_check_and_duplicate_registry_are_rejected(self) -> None:
        with self.assertRaises(ValueError):
            self.registry.build_report(patch_sha256="not-a-digest")
        with self.assertRaisesRegex(ValueError, "unknown check IDs"):
            self.registry.build_report(
                patch_sha256="1" * 64,
                results={"unknown": ValidationCheckResult("unknown", CheckStatus.NOT_RUN)},
            )
        definition = ValidationCheckDefinition("same", ValidationTier.STATIC, "Same", "true")
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            ValidationRegistry((definition, definition))

    def test_schema_declares_waiver_and_validation_evidence_fields(self) -> None:
        schema_path = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1" / "workflow.schema.json"
        schema = json.loads(schema_path.read_text(encoding="utf-8"))
        check = schema["$defs"]["ValidationReport"]["properties"]["checks"]["items"]["properties"]
        self.assertIn("WAIVED", check["status"]["enum"])
        self.assertEqual(check["tier"]["type"], "string")
        self.assertEqual(check["mandatory"]["type"], "boolean")
        self.assertEqual(check["command"]["maxLength"], 2048)
        self.assertEqual(check["waiver_reason"]["maxLength"], 2048)


if __name__ == "__main__":
    unittest.main()
