"""Static safety contracts for the Windows incremental updater and rollback scripts."""
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1]


def test_first_checkout_backup_contains_a_full_source_snapshot():
    backup = (ROOT / "scripts" / "backup_update.ps1").read_text(encoding="utf-8")
    assert "$snapshotAllFiles = -not $hasGitHead" in backup
    assert "if ($snapshotAllFiles -or $tracked.Count -eq 0)" in backup
    assert "FULL_SOURCE_SNAPSHOT.txt" in backup
    assert "if (-not $snapshotAllFiles -and $extensions -notcontains" in backup


def test_first_checkout_rollback_checks_revision_and_preserves_untracked_files():
    rollback = (ROOT / "scripts" / "rollback_update.ps1").read_text(encoding="utf-8")
    updater = (ROOT / "update_kira.bat").read_text(encoding="utf-8")
    assert "UPDATED_BRANCH.txt" in updater
    assert "$expectedCurrentBranch" in rollback
    assert "$expectedCurrentHead" in rollback
    assert "if ($fullSourceSnapshot -ne '1')" in rollback
    assert "git -C $RepoRoot diff --quiet" in rollback
    assert "git -C $RepoRoot diff --cached --quiet" in rollback
    assert "git -C $RepoRoot ls-files" in rollback
    assert ".Replace('\\','/')" in rollback
    assert "if (-not $savedPaths.ContainsKey($relativePath))" in rollback


def test_new_backups_are_hash_manifest_verified_before_restore():
    backup = (ROOT / "scripts" / "backup_update.ps1").read_text(encoding="utf-8")
    rollback = (ROOT / "scripts" / "rollback_update.ps1").read_text(encoding="utf-8")
    assert "BACKUP_MANIFEST.json" in backup
    assert "BACKUP_FORMAT_VERSION.txt" in backup
    assert "Get-FileHash -LiteralPath $target -Algorithm SHA256" in backup
    assert "metadata_sha256" in backup
    assert "Get-FileHash -LiteralPath $backupFull -Algorithm SHA256" in rollback
    assert "Backup file hash does not match its manifest" in rollback
    assert "[IO.Path]::IsPathRooted($normalized)" in rollback
    assert "[IO.FileAttributes]::ReparsePoint" in rollback


def test_startup_guard_uses_full_snapshot_rollback_for_first_checkout():
    guard = (ROOT / "scripts" / "startup_guard.ps1").read_text(encoding="utf-8")
    assert "$isFirstCheckoutSnapshot = ($fullSnapshot -eq '1' -and -not $previous)" in guard
    assert "$hasCommittedBaseline = ($previous -match '^[0-9a-f]{40}$')" in guard
    assert "$restoredFromFullSnapshot = $true" in guard
    assert "$sourceRestoreAttempted = [bool]$isFirstCheckoutSnapshot" in guard
    assert "$gitRollbackAttempted = [bool]$hasCommittedBaseline" in guard
    assert "source_restore_attempted = $sourceRestoreAttempted" in guard
    assert "restored_from_full_snapshot = $restoredFromFullSnapshot" in guard
    assert "$block.restored_from_full_snapshot" in guard
    assert "Recovery verification failed at stage" in guard
    assert "if (Test-Path -LiteralPath $fullSnapshotFile -PathType Leaf)" in guard


def test_startup_guard_records_authenticated_progress_and_rollback_stage():
    guard = (ROOT / "scripts" / "startup_guard.ps1").read_text(encoding="utf-8")
    assert "function Read-StartupProgress" in guard
    assert "Read-StartupProgress $nonce $launchRevision $process.Id" in guard
    assert "startup_phase_elapsed_ms" in guard
    assert "rollback_stage = $rollbackStage" in guard
    assert "Last startup phase:" in guard


def test_rollback_verifies_each_restored_destination_after_copy():
    rollback = (ROOT / "scripts" / "rollback_update.ps1").read_text(encoding="utf-8")
    assert "Restored file metadata does not match the verified snapshot" in rollback
    assert "Restored file hash does not match the verified snapshot" in rollback
    assert "Get-FileHash -LiteralPath $target -Algorithm SHA256" in rollback


def test_legacy_backups_remain_supported_but_v2_manifest_cannot_be_missing():
    rollback = (ROOT / "scripts" / "rollback_update.ps1").read_text(encoding="utf-8")
    assert "$formatVersion=1" in rollback
    assert "if ($formatVersion -eq 2)" in rollback
    assert "Version 2 backup manifest is missing" in rollback


def test_startup_guard_has_one_recovery_function_and_no_duplicate_helpers():
    guard = (ROOT / "scripts" / "startup_guard.ps1").read_text(encoding="utf-8")
    functions = re.findall(
        r"(?m)^function\s+([A-Za-z][A-Za-z0-9_-]*)\s*\{",
        guard,
    )
    assert functions
    assert len(functions) == len(set(functions))
    assert functions.count("Invoke-StartupRecovery") == 1
    assert functions.count("Invoke-Git") == 1
    assert functions.count("Test-CleanShutdownNonce") == 1
    assert functions.count("Read-StartupProgress") == 1
    assert guard.count("$block = [ordered]@{") == 1
    assert "$gitRollbackAttempted = [bool]$hasCommittedBaseline" in guard
    assert "$sourceRestoreAttempted = [bool]$isFirstCheckoutSnapshot" in guard
    assert "rollback_error_line = $rollbackErrorLine" in guard
