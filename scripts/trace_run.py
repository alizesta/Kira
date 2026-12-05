"""One timeline per request or Harness run (HNS-173): python scripts/trace_run.py [--run ID | --last] [--dir LOGDIR] [--json]

Merges the secret-safe request_trace.jsonl and gemini_trace.jsonl by request id (a Harness run uses its run id), so model attempts,
policy decisions, tool results and state changes of ONE request read top to bottom with relative times. Nothing but scalar
diagnostics is ever in these logs, so the output is safe to paste into an issue.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from trace_latency import load  # noqa: E402

LOGS = ("request_trace.jsonl", "gemini_trace.jsonl")
SKIP = {"ts", "mono", "request_id", "phase"}


def merged(directory: Path) -> list[dict]:
    rows = []
    for name in LOGS:
        path = directory / name
        if path.exists():
            rows += [dict(row, _log=name.split("_")[0]) for row in load(path)]
    rows.sort(key=lambda row: str(row.get("ts", "")))            # stable: same-millisecond records keep file order
    return rows


def last_run(rows: list[dict]) -> str:
    """The most recent request id that is a Harness run, else the most recent request id."""
    runs = [row.get("request_id") for row in rows if row.get("phase") == "run_state" and row.get("request_id")]
    any_id = [row.get("request_id") for row in rows if row.get("request_id")]
    return str((runs or any_id or [""])[-1])


def timeline(rows: list[dict], request_id: str) -> list[dict]:
    mine = [row for row in rows if row.get("request_id") == request_id]
    if not mine:
        return []
    from datetime import datetime
    start = datetime.fromisoformat(str(mine[0]["ts"]))
    out = []
    for row in mine:
        offset = int((datetime.fromisoformat(str(row["ts"])) - start).total_seconds() * 1000)
        detail = {k: v for k, v in row.items() if k not in SKIP and not k.startswith("_") and v is not None}
        out.append({"t_ms": offset, "log": row.get("_log", ""), "phase": row.get("phase"), "detail": detail})
    return out


def render(events: list[dict]) -> str:
    lines = []
    for event in events:
        detail = " ".join(f"{k}={v}" for k, v in event["detail"].items())
        lines.append(f"+{event['t_ms']:>6}ms  {event['log']:<8} {event['phase']:<28} {detail}".rstrip())
    return "\n".join(lines)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--run", default="", help="request id or Harness run id")
    parser.add_argument("--last", action="store_true", help="the most recent run (default)")
    parser.add_argument("--dir", default="")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)
    if args.dir:
        directory = Path(args.dir)
    else:
        from kira import config
        directory = Path(config.DATA_DIR) / "logs"
    rows = merged(directory)
    request_id = args.run or last_run(rows)
    events = timeline(rows, request_id)
    if not events:
        print(f"no trace records for {request_id or 'any request'} in {directory}", file=sys.stderr)
        return 1
    print(json.dumps({"request_id": request_id, "events": events}, ensure_ascii=False, indent=2) if args.json else
          f"request {request_id}\n{render(events)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
