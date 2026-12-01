"""Safely audit legacy memory migration using disposable copies of source files.

The script never opens the supplied data directory with MemoryEngine. It copies
only the legacy source files into a temporary directory, runs a fresh native
migration there, compares record identities/counts, and verifies the copied
legacy files remained byte-for-byte unchanged.
"""
from __future__ import annotations

import argparse
import gc
import hashlib
import json
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path
from typing import Iterable

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from kira.memory_migration import build_legacy_bundle, migrate_character  # noqa: E402

CHARACTERS = ("kira", "ren", "mika")


def _legacy_paths(data_dir: Path, character: str) -> tuple[Path, ...]:
    if character == "kira":
        return (
            data_dir / "kira_persona_memory.json",
            data_dir / "kira_evidence.sqlite3",
        )
    return (
        data_dir / f"kira_persona_memory_{character}.json",
        data_dir / "characters" / character / "voice_memory.json",
        data_dir / "characters" / character / "kira_evidence.sqlite3",
    )


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _source_snapshot_paths(data_dir: Path, character: str) -> tuple[Path, ...]:
    paths: list[Path] = []
    for source in _legacy_paths(data_dir, character):
        if not source.is_file():
            continue
        paths.append(source)
        if source.name.endswith(".sqlite3"):
            for suffix in ("-wal", "-shm"):
                sidecar = Path(str(source) + suffix)
                if sidecar.is_file():
                    paths.append(sidecar)
    return tuple(paths)


def _copy_sources(data_dir: Path, target_dir: Path, character: str) -> list[tuple[Path, Path]]:
    copied: list[tuple[Path, Path]] = []
    staging_root = target_dir / ".legacy-snapshots"
    for source in _legacy_paths(data_dir, character):
        if not source.is_file():
            continue
        relative = source.relative_to(data_dir)
        target = target_dir / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        if source.name.endswith(".sqlite3"):
            staged = staging_root / relative
            staged.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, staged)
            for suffix in ("-wal", "-shm"):
                sidecar = Path(str(source) + suffix)
                if sidecar.is_file():
                    shutil.copy2(sidecar, Path(str(staged) + suffix))
            staged_uri = staged.resolve().as_uri() + "?mode=ro"
            with sqlite3.connect(staged_uri, uri=True, timeout=5) as source_connection:
                with sqlite3.connect(target) as target_connection:
                    source_connection.backup(target_connection)
            shutil.copystat(source, target)
        else:
            shutil.copy2(source, target)
        copied.append((source, target))
    return copied


def _audit_character(data_dir: Path, character: str) -> dict:
    original_hashes = {
        str(path.relative_to(data_dir)): _sha256(path)
        for path in _source_snapshot_paths(data_dir, character)
    }
    with tempfile.TemporaryDirectory(prefix=f"kira-memory-audit-{character}-") as temporary:
        copied = _copy_sources(data_dir, Path(temporary), character)
        if not copied:
            return {
                "character": character,
                "status": "no_legacy_sources",
                "source_files": [],
            }

        copied_hashes = {
            str(target.relative_to(temporary)): _sha256(target)
            for _, target in copied
        }
        bundle, expected = build_legacy_bundle(Path(temporary), character)

        import kira_memory_engine

        engine = kira_memory_engine.MemoryEngine(temporary, character, timeout_ms=5_000)
        try:
            migration = migrate_character(engine, Path(temporary), character)
            actual = json.loads(engine.verification_json())
            expected_fact_ids = {str(item["legacy_id"]) for item in bundle["facts"]}
            actual_fact_ids = {str(value) for value in actual.get("fact_origins", [])}
            expected_summary_ids = {str(item["id"]) for item in bundle["summaries"]}
            actual_summary_ids = {str(value) for value in actual.get("summary_ids", [])}
            expected_voice_ids = {str(item["id"]) for item in bundle["voice"]}
            actual_voice_ids = {str(value) for value in actual.get("voice_ids", [])}

            checks = {
                "fact identities": expected_fact_ids == actual_fact_ids,
                "evidence count": int(actual.get("evidence", -1)) == int(expected["evidence"]),
                "summary identities": expected_summary_ids == actual_summary_ids,
                "voice identities": expected_voice_ids == actual_voice_ids,
                "quarantine count": int(actual.get("quarantine", -1)) == int(expected["quarantine"]),
                "habit presence": bool(actual.get("habits")) == bool(expected["habits"]),
                "import rejection count": int(migration.get("imported", {}).get("rejected", -1)) == 0,
            }
            if not all(checks.values()):
                raise RuntimeError(
                    f"{character} native migration audit failed: "
                    + ", ".join(name for name, passed in checks.items() if not passed)
                )
        finally:
            del engine
            gc.collect()

        after_copy_hashes = {
            str(target.relative_to(temporary)): _sha256(target)
            for _, target in copied
        }
        if copied_hashes != after_copy_hashes:
            raise RuntimeError(f"{character} migration modified a copied legacy source file")

    after_original_hashes = {
        str(path.relative_to(data_dir)): _sha256(path)
        for path in _source_snapshot_paths(data_dir, character)
    }
    if original_hashes != after_original_hashes:
        raise RuntimeError(f"{character} migration audit modified the original data directory")

    return {
        "character": character,
        "status": "passed",
        "source_files": sorted(original_hashes),
        "expected": expected,
        "actual": {
            "fact_origins": len(actual_fact_ids),
            "evidence": int(actual.get("evidence", 0)),
            "summary_ids": len(actual_summary_ids),
            "voice_ids": len(actual_voice_ids),
            "quarantine": int(actual.get("quarantine", 0)),
            "habits": bool(actual.get("habits")),
        },
        "source_files_unchanged": True,
        "checks": checks,
    }


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data-dir", required=True, type=Path, help="Existing application data directory (read-only input)")
    parser.add_argument("--characters", nargs="+", choices=CHARACTERS, default=list(CHARACTERS))
    args = parser.parse_args(argv)
    data_dir = args.data_dir.expanduser().resolve()
    if not data_dir.is_dir():
        parser.error(f"--data-dir is not a directory: {data_dir}")

    try:
        import kira_memory_engine  # noqa: F401
    except ImportError as exc:
        print(f"Native memory extension is unavailable: {exc}", file=sys.stderr)
        return 2

    reports = []
    try:
        for character in args.characters:
            reports.append(_audit_character(data_dir, character))
    except Exception as exc:
        print(json.dumps({"status": "failed", "error": f"{type(exc).__name__}: {exc}", "completed": reports},
                         ensure_ascii=False, indent=2))
        return 1

    print(json.dumps({"status": "completed", "characters": reports}, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
