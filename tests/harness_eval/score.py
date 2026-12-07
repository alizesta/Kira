"""Summarise manual eval results: python score.py results.json
results.json: [{"id": "E01", "ok": true, "seconds": 2.1, "tokens": 900}, ...]  (copy results.template.json; null = not run yet)
"""
import json
import statistics
import sys
from pathlib import Path


def score(path) -> float:
    """Fraction of the fixed scenarios that passed (0.0 to 1.0); a missing or unrun scenario counts as not passed."""
    ids = {s["id"] for s in json.loads(Path(__file__).with_name("scenarios.json").read_text(encoding="utf-8"))}
    rows = {r["id"]: r for r in json.loads(Path(path).read_text(encoding="utf-8")) if r["id"] in ids}
    return sum(bool(r.get("ok")) for r in rows.values()) / len(ids) if ids else 0.0


def main(path):
    ids = {s["id"] for s in json.loads(Path(__file__).with_name("scenarios.json").read_text(encoding="utf-8"))}
    rows = {r["id"]: r for r in json.loads(Path(path).read_text(encoding="utf-8")) if r["id"] in ids}
    passed = sum(bool(r.get("ok")) for r in rows.values())
    ran = sum(r.get("ok") is not None for r in rows.values())
    print(f"passed {passed}/{len(ids)}, run {ran}")
    for key in ("seconds", "tokens"):
        values = [r[key] for r in rows.values() if r.get(key) is not None]
        if values:
            print(f"median {key}: {statistics.median(values)}")
    print("failed or missing:", ", ".join(sorted(i for i in ids if not rows.get(i, {}).get("ok"))) or "-")


if __name__ == "__main__":
    main(sys.argv[1])
