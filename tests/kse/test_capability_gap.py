"""Regression tests for KSE-14.1 read-only capability gap analysis."""
from __future__ import annotations

import json
import unittest
from dataclasses import dataclass
from pathlib import Path

from kira.kse.capability_gap import CapabilityGapAnalyzer, CapabilitySpec


@dataclass
class FakeParam:
    name: str


@dataclass
class FakeTool:
    name: str
    description: str
    categories: tuple[str, ...] = ()
    params: tuple[FakeParam, ...] = ()
    level: int = 1
    permission: int = 0
    backend: str = "python"


class FakeRegistry:
    def __init__(self, tools):
        self._tools = tuple(tools)
        self.calls = 0

    def all(self):
        self.calls += 1
        return list(self._tools)


def spec(**overrides):
    values = {
        "request_id": "capability:search-files",
        "user_outcome": "Find repository files matching a user query and return paths.",
        "trigger": "User asks Kira to search source files.",
        "required_operations": ("search files",),
        "inputs": ("query text",),
        "outputs": ("matching file paths",),
        "permission_requirements": (),
        "data_scope": ("repository source files",),
        "external_services": (),
        "dependencies": (),
        "threat_considerations": ("Do not read secrets or private user data.",),
        "acceptance_criteria": ("Return matching paths and report no results honestly.",),
    }
    values.update(overrides)
    return CapabilitySpec(**values)


class CapabilityGapAnalyzerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.analyzer = CapabilityGapAnalyzer()

    def test_existing_tool_is_reported_as_reuse_candidate_with_evidence(self) -> None:
        registry = FakeRegistry((
            FakeTool(
                "search_files",
                "Find files by name words and return matching paths.",
                categories=("files",),
                params=(FakeParam("query"), FakeParam("extension")),
                level=1,
                backend="python",
            ),
        ))
        report = self.analyzer.analyze(spec(), registry)
        self.assertEqual(report.decision, "REUSE_CANDIDATE")
        self.assertEqual(report.availability_status, "NOT_IMPLEMENTED")
        self.assertEqual(report.matches[0].tool_name, "search_files")
        self.assertIn("search files", report.matches[0].matched_operations)
        self.assertIn("query", report.matches[0].parameter_names)
        self.assertIn("files", report.matches[0].tool_categories)
        self.assertTrue(report.approval_required)
        self.assertEqual(registry.calls, 1)

    def test_partial_match_reports_unmatched_operations(self) -> None:
        registry = FakeRegistry((
            FakeTool(
                "search_files",
                "Find files by name and return paths.",
                params=(FakeParam("query"),),
            ),
        ))
        request = spec(required_operations=("search files", "generate images"))
        report = self.analyzer.analyze(request, registry)
        self.assertEqual(report.decision, "PARTIAL_REUSE")
        self.assertEqual(report.unmatched_operations, ("generate images",))

    def test_lexical_nonmatch_is_only_a_potential_gap_not_proven_absence(self) -> None:
        registry = FakeRegistry((
            FakeTool("image_search", "Search images on the web.", categories=("web",)),
        ))
        request = spec(
            user_outcome="Create a new illustration from a text prompt.",
            required_operations=("generate image",),
            inputs=("text prompt",),
            outputs=("image file",),
            data_scope=(),
        )
        report = self.analyzer.analyze(request, registry)
        self.assertEqual(report.decision, "POTENTIAL_GAP")
        self.assertIn("ABSENCE_NOT_PROVEN", report.reasons)
        self.assertEqual(report.availability_status, "NOT_IMPLEMENTED")

    def test_incomplete_spec_requires_clarification(self) -> None:
        registry = FakeRegistry(())
        report = self.analyzer.analyze(
            spec(required_operations=(), acceptance_criteria=()),
            registry,
        )
        self.assertEqual(report.decision, "NEEDS_CLARIFICATION")
        self.assertIn("CAPABILITY_SPEC_INCOMPLETE", report.reasons)

    def test_external_services_dependencies_and_permissions_require_approval(self) -> None:
        report = self.analyzer.analyze(
            spec(
                permission_requirements=("network.egress",),
                external_services=("approved image API",),
                dependencies=("image-client>=1.0",),
            ),
            FakeRegistry(()),
        )
        self.assertTrue(report.approval_required)
        self.assertIn("permission:network.egress", report.approval_items)
        self.assertIn("external_service:approved image API", report.approval_items)
        self.assertIn("dependency:image-client>=1.0", report.approval_items)

    def test_inventory_duplicates_and_excessive_size_are_rejected(self) -> None:
        duplicate = FakeRegistry((
            FakeTool("same_tool", "first"),
            FakeTool("same_tool", "second"),
        ))
        with self.assertRaisesRegex(ValueError, "duplicate names"):
            self.analyzer.analyze(spec(), duplicate)
        excessive = FakeRegistry(FakeTool(f"tool_{i}", "description") for i in range(501))
        with self.assertRaisesRegex(ValueError, "500-tool limit"):
            self.analyzer.analyze(spec(), excessive)

    def test_secrets_are_redacted_from_capability_spec_and_tool_inventory(self) -> None:
        request = spec(user_outcome="Use token=ghp_abcdefghijklmnopqrstuvwxyz123456 to search files.")
        registry = FakeRegistry((
            FakeTool("search_files", "Search with api-key=sk-abcdefghijklmnopqrstuvwxyz123456"),
        ))
        report = self.analyzer.analyze(request, registry)
        self.assertNotIn("ghp_abcdefghijklmnopqrstuvwxyz123456", repr(request))
        self.assertNotIn("sk-abcdefghijklmnopqrstuvwxyz123456", repr(report))

    def test_capability_report_schema_keeps_availability_unimplemented(self) -> None:
        schema_path = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1" / "workflow.schema.json"
        schema = json.loads(schema_path.read_text(encoding="utf-8"))
        report = schema["$defs"]["CapabilityGapReport"]
        self.assertEqual(
            report["properties"]["availability_status"]["const"],
            "NOT_IMPLEMENTED",
        )
        self.assertIn("approval_items", report["required"])
        self.assertEqual(report["properties"]["matches"]["maxItems"], 10)

    def test_tool_match_score_is_bounded_and_order_is_deterministic(self) -> None:
        registry = FakeRegistry((
            FakeTool("search_files", "Find files by name.", params=(FakeParam("query"),)),
            FakeTool("search_web", "Search web pages.", categories=("web",)),
        ))
        first = self.analyzer.analyze(spec(), registry)
        second = self.analyzer.analyze(spec(), registry)
        self.assertTrue(all(0.0 <= item.score <= 1.0 for item in first.matches))
        self.assertEqual(
            [item.tool_name for item in first.matches],
            [item.tool_name for item in second.matches],
        )


if __name__ == "__main__":
    unittest.main()
