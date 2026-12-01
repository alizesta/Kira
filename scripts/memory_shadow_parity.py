"""Optional owner-run shadow check against frozen memory retrieval fixtures.

This utility never reads or modifies the user's live memory directory. It creates
an isolated temporary Rust store and compares native ranking with the committed
fixture contract; it is deliberately not part of startup or the updater.
"""
from __future__ import annotations

import json
import sys
import tempfile
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "rust" / "memory_engine" / "fixtures" / "memory_task3_retrieval.json"


def main() -> int:
    try:
        import kira_memory_engine
    except ImportError as exc:
        print(f"Native memory extension is unavailable: {exc}", file=sys.stderr)
        return 2

    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    now = int(time.time())
    documents = fixture.get("documents")
    if not isinstance(documents, list) or not documents:
        raise RuntimeError("Frozen retrieval fixture has no documents")

    bundle = {
        "facts": [
            {
                "legacy_id": f"shadow-fixture-{index}",
                "legacy_aliases": [],
                "subject": "user",
                "predicate": "note",
                "value": str(text),
                "text": str(text),
                "category": "permanent",
                "status": "active",
                "tier": "active",
                "valid_from": now,
                "valid_to": None,
                "created_at": now,
                "updated_at": now,
                "supersedes": [],
                "evidence": [],
            }
            for index, text in enumerate(documents)
        ],
        "summaries": [],
        "voice": [],
        "quarantine": [],
        "metadata": {},
    }
    expected_indices = fixture.get("expected_order")
    expected = [str(documents[index]) for index in expected_indices]
    with tempfile.TemporaryDirectory(prefix="kira-memory-shadow-") as directory:
        engine = kira_memory_engine.MemoryEngine(directory, "kira", timeout_ms=5_000)
        engine.import_legacy_bundle_json(json.dumps(bundle, ensure_ascii=False), now)
        actual_rows = json.loads(engine.retrieve(
            str(fixture.get("query") or ""), None, None, 1, len(expected), now,
        ))
        actual = [str(item.get("text") or "") for item in actual_rows]
    if actual != expected:
        print(json.dumps({"expected": expected, "actual": actual}, ensure_ascii=False, indent=2))
        return 1
    print(f"Native memory parity fixture passed: {len(expected)} ranked results.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
