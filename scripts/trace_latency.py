"""Latency baseline from the request trace (HNS-174): python scripts/trace_latency.py [request_trace.jsonl] [--since ISO] [--json]

Reads the secret-safe lifecycle log Kira already writes (no prompts are stored there). Reports, per provider/model and overall:
total and first-token time, failed routes / retries per request, Harness model-turn and tool times, and how Harness runs ended.
Run it on the owner's machine after a normal session; the default log is <data dir>/logs/request_trace.jsonl.
"""
from __future__ import annotations

import argparse
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path


def load(path: Path, since: str = "") -> list[dict]:
    rows = []
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            row = json.loads(line)
        except ValueError:
            continue                                            # a torn last line is not an error
        if isinstance(row, dict) and (not since or str(row.get("ts", "")) >= since):
            rows.append(row)
    return rows


def pct(values: list[float], q: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, int(q * len(ordered)))]


def stats(values) -> dict:
    values = [float(v) for v in values if isinstance(v, (int, float)) and not isinstance(v, bool)]
    return {"n": len(values), "median": statistics.median(values) if values else None, "p90": pct(values, 0.9)}


def analyse(rows: list[dict]) -> dict:
    by_request = defaultdict(list)
    for row in rows:
        by_request[row.get("request_id") or "-"].append(row)
    models = defaultdict(lambda: defaultdict(list))
    tools = defaultdict(list)
    harness_turns, run_end, failures, retries = [], defaultdict(int), 0, 0
    requests = 0
    for events in by_request.values():
        done = [e for e in events if e.get("phase") == "request_completed"]
        failed = [e for e in events if e.get("phase") == "route_failed"]
        retries += sum(e.get("phase") == "retry_decision" for e in events)
        failures += len(failed)
        requests += any(e.get("phase") == "request_start" for e in events)
        for e in done:
            key = f"{e.get('provider')}/{e.get('model')}"
            models[key]["total_ms"].append(e.get("total_ms"))
            models[key]["first_token_ms"].append(e.get("first_token_ms"))
            models[key]["connect_ms"].append(e.get("connect_ms"))
        for e in events:
            if e.get("phase") == "model_turn":
                harness_turns.append(e.get("ms"))
            elif e.get("phase") == "tool_result":
                tools[str(e.get("tool"))].append(e.get("ms"))
        states = [e for e in events if e.get("phase") == "run_state"]
        if states:
            run_end[str(max(states, key=lambda e: e.get("sequence") or 0).get("status"))] += 1
    return {
        "requests": requests, "failed_routes": failures, "retry_decisions": retries,
        "models": {k: {m: stats(v) for m, v in sorted(d.items())} for k, d in sorted(models.items())},
        "harness_model_turn_ms": stats(harness_turns),
        "tools_ms": {k: stats(v) for k, v in sorted(tools.items())},
        "harness_run_final_status": dict(sorted(run_end.items())),
    }


def render(report: dict) -> str:
    def cell(s):
        return "-" if s["n"] == 0 else f"n={s['n']} median={s['median']:.0f} p90={s['p90']:.0f}"
    out = [f"requests: {report['requests']}  failed routes: {report['failed_routes']}  retry decisions: {report['retry_decisions']}"]
    for model, metrics in report["models"].items():
        out.append(model)
        out += [f"  {name}: {cell(s)}" for name, s in metrics.items()]
    out.append(f"harness model turn ms: {cell(report['harness_model_turn_ms'])}")
    out += [f"tool {name} ms: {cell(s)}" for name, s in report["tools_ms"].items()]
    out.append(f"harness runs ended: {report['harness_run_final_status'] or '-'}")
    return "\n".join(out)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("log", nargs="?")
    parser.add_argument("--since", default="", help="ISO timestamp; older records are ignored")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)
    if args.log:
        path = Path(args.log)
    else:
        from kira import config
        path = Path(config.DATA_DIR) / "logs" / "request_trace.jsonl"
    if not path.exists():
        print(f"no trace log at {path}", file=sys.stderr)
        return 1
    report = analyse(load(path, args.since))
    print(json.dumps(report, ensure_ascii=False, indent=2) if args.json else render(report))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
