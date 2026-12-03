"""Static safety contracts for the Windows incremental updater and rollback scripts."""
from pathlib import Path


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


def test_legacy_backups_remain_supported_but_v2_manifest_cannot_be_missing():
    rollback = (ROOT / "scripts" / "rollback_update.ps1").read_text(encoding="utf-8")
    assert "$formatVersion=1" in rollback
    assert "if ($formatVersion -eq 2)" in rollback
    assert "Version 2 backup manifest is missing" in rollback
