"""Regression checks for the Python/Rust long-term memory ownership boundary."""
from __future__ import annotations

import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
KIRA = ROOT / "kira"
RETIRED_MODULES = (
    "persona_memory.py",
    "evidence_memory.py",
    "evidence_memory_index.py",
    "evidence_memory_models.py",
    "evidence_memory_repository.py",
    "evidence_memory_retrieval.py",
    "evidence_memory_storage.py",
)
RETIRED_IMPORT = re.compile(
    r"^\\s*(?:"
    r"from\\s+\\.{1,3}\\s+import\\s+(?:persona_memory|evidence_memory|"
    r"evidence_memory_(?:index|models|repository|retrieval|storage))\\b|"
    r"from\\s+\\.{0,3}(?:persona_memory|evidence_memory|"
    r"evidence_memory_(?:index|models|repository|retrieval|storage))\\s+import\\b|"
    r"import\\s+(?:kira\\.)?(?:persona_memory|evidence_memory|"
    r"evidence_memory_(?:index|models|repository|retrieval|storage))\\b"
    r")",
    re.MULTILINE,
)


class MemoryPythonBoundaryTests(unittest.TestCase):
    def test_legacy_memory_implementation_modules_are_absent(self):
        for name in RETIRED_MODULES:
            with self.subTest(module=name):
                self.assertFalse((KIRA / name).exists())

    def test_production_python_has_no_imports_of_retired_memory_modules(self):
        violations = []
        for source in KIRA.rglob("*.py"):
            if source.name in RETIRED_MODULES:
                continue
            content = source.read_text(encoding="utf-8")
            if RETIRED_IMPORT.search(content):
                violations.append(str(source.relative_to(ROOT)))
        self.assertEqual(violations, [])

    def test_memory_service_is_the_single_application_adapter(self):
        from kira.services.memory_service import MemoryService, MemoryServiceAdapter

        self.assertIs(MemoryService, MemoryServiceAdapter)
        self.assertFalse(hasattr(MemoryServiceAdapter, "writer_enabled"))

    def test_embedding_provider_boundary_has_no_legacy_domain_dependency(self):
        source = (KIRA / "evidence_memory_embeddings.py").read_text(encoding="utf-8")
        self.assertNotIn("evidence_memory_models", source)
        self.assertNotIn("EvidenceVector", source)

    def test_legacy_migration_reads_sources_without_importing_old_runtime(self):
        source = (KIRA / "memory_migration.py").read_text(encoding="utf-8")
        self.assertIn("?mode=ro", source)
        self.assertNotRegex(source, RETIRED_IMPORT)


if __name__ == "__main__":
    unittest.main()
