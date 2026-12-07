"""HNS-094/095: task state lives in the RunStore; the legacy JSON is imported once and left untouched."""
import json

import kira_harness_core as core
from kira.tools.tasks import FILE_NAME, TaskStore


def _legacy(tmp_path):
    seed = TaskStore(tmp_path)
    seed.plans = []
    seed.save()
    return tmp_path / FILE_NAME


def test_save_goes_to_runstore_not_json(tmp_path):
    runs = core.RunStore(str(tmp_path / "kira_harness_runs.db"))
    store = TaskStore(tmp_path, runs=runs)
    store.save()
    assert runs.get_doc("tasks") is not None
    assert not (tmp_path / FILE_NAME).exists()


def test_legacy_json_is_imported_once_and_kept(tmp_path):
    (tmp_path / FILE_NAME).write_text(json.dumps({"version": 1, "plans": []}), encoding="utf-8")
    before = (tmp_path / FILE_NAME).read_text(encoding="utf-8")
    runs = core.RunStore()
    store = TaskStore(tmp_path, runs=runs)
    assert store.plans == [] and not store._load_failed
    store.save()
    assert (tmp_path / FILE_NAME).read_text(encoding="utf-8") == before
    assert json.loads(runs.get_doc("tasks"))["version"] == 1


def test_damaged_runstore_doc_blocks_overwrite(tmp_path):
    runs = core.RunStore()
    runs.put_doc("tasks", "{broken", 1)
    store = TaskStore(tmp_path, runs=runs)
    assert store._load_failed and store.save() is False
    assert runs.get_doc("tasks") == "{broken"
