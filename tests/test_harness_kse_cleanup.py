"""HNS-168: staged-artifact cleanup, owner handoff and orphan sweep live beside the Harness KSE Run."""
import os
import time
from types import SimpleNamespace

import pytest

from kira.harness.kse_cleanup import cleanup_staged, owner_handoff, sweep_orphans


class FakePatches:
    def __init__(self):
        self.cleaned, self.verified = [], []

    def cleanup_patch(self, patch_id, *, staging_worktree, expected_patch_sha256=None):
        self.cleaned.append((patch_id, expected_patch_sha256))
        return True

    def verify_artifact(self, artifact):
        self.verified.append(artifact)


def artifact():
    manifest = SimpleNamespace(patch_id="patch-" + "a" * 32)
    return SimpleNamespace(manifest=manifest, patch_sha256="b" * 64, export_path="d.patch", manifest_path="m.json")


def test_failed_run_cleans_its_staged_patch_once():
    svc, holder = FakePatches(), {"artifact": artifact(), "binding": object()}
    assert cleanup_staged(svc, holder, "stage") is True
    assert cleanup_staged(svc, holder, "stage") is False and len(svc.cleaned) == 1
    assert svc.cleaned[0][1] == "b" * 64


def test_handed_off_patch_is_kept():
    svc, holder = FakePatches(), {"artifact": artifact()}
    paths = owner_handoff(svc, holder)
    assert paths["diff_path"] == "d.patch" and svc.verified
    assert cleanup_staged(svc, holder, "stage") is False and not svc.cleaned
    with pytest.raises(RuntimeError):
        owner_handoff(svc, {})


def test_sweep_removes_only_old_patch_folders(tmp_path):
    root = tmp_path / ".kse" / "staged-patches"
    old, new, other = root / ("patch-" + "1" * 32), root / ("patch-" + "2" * 32), root / "notes"
    for d in (old, new, other):
        d.mkdir(parents=True)
    ago = time.time() - 5 * 86400
    os.utime(old, (ago, ago))
    os.utime(other, (ago, ago))
    assert sweep_orphans(tmp_path) == [old.name]
    assert new.exists() and other.exists()


def test_run_failure_triggers_the_cleanup_hook():
    from kira.harness.kse_profile import KseRun
    called = []
    run = KseRun.__new__(KseRun)
    run.steps, run.error = {"cleanup": lambda: called.append(1)}, ""
    run._cleanup()
    assert called == [1]
    run.steps = {"cleanup": lambda: 1 / 0}
    run._cleanup()
    assert "cleanup: ZeroDivisionError" in run.error
