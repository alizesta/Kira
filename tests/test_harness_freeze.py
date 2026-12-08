"""HNS-171 architecture freeze: the authorities that must stay single, and the retired paths that must stay gone."""
import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def exists(name):
    return importlib.util.find_spec(name) is not None


def test_retired_parallel_paths_stay_gone():
    for gone in ("kira.kse.maintenance_coordination", "kira.harness.worker_host"):
        assert not exists(gone), gone
    from kira.kse import workflow_lifecycle
    assert not hasattr(workflow_lifecycle, "WorkflowLifecycle")


def test_one_authority_per_concern():
    chat = (ROOT / "kira/harness/adapters_chat.py").read_text(encoding="utf-8")
    assert "HarnessRuntime" in chat                                   # chat has the Harness path
    runtime = (ROOT / "kira/harness/runtime.py").read_text(encoding="utf-8")
    assert "Dispatcher" in runtime                                    # one dispatch
    for module in ("kira.harness.broker", "kira.harness.gateway", "kira.harness.kse_cleanup", "kira.harness.kse_service"):
        assert exists(module)


def test_freeze_gate_documents_exist():
    for doc in ("docs/HARNESS_AUDIT.md", "docs/KIRA_HARNESS_ARCHITECTURE.md", "docs/HARNESS_ACCEPTANCE.md"):
        assert (ROOT / doc).is_file(), doc
