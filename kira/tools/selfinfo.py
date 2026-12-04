"""Kira's self-knowledge (HNS-179): running version, revision, docs and the live capability catalogue."""
from __future__ import annotations

from pathlib import Path

from .. import build_info, config


def _revision(root: Path) -> str:
    try:
        git = root / ".git"
        head = (git / "HEAD").read_text(encoding="utf-8").strip()
        if not head.startswith("ref: "):
            return head[:12]
        ref = head[5:]
        try:
            return f"{ref.rsplit('/', 1)[-1]} {(git / ref).read_text(encoding='utf-8').strip()[:12]}"
        except OSError:
            return ref.rsplit("/", 1)[-1]
    except OSError:
        return "unknown"


def describe(registry, program_root, args: dict) -> str:
    root = Path(program_root or Path(__file__).resolve().parents[2])
    query = str(args.get("query") or "").strip().lower()
    tools = [t for t in registry._tools.values() if not query or query in f"{t.name} {t.description}".lower()]
    docs = sorted(p.relative_to(root).as_posix() for p in (root / "docs").glob("*.md"))
    lines = [f"version {config.VERSION} | build {build_info.BUILD_DATE} | revision {_revision(root)}",
             "source: kira_files (local, read-only), kira_github_read (repository); logs: kira_read_logs",
             "docs: " + (", ".join(docs[:20]) or "-"),
             f"capabilities ({len(tools)}):"]
    lines += [f"- {t.name}: {t.description[:90]}" for t in sorted(tools, key=lambda t: t.name)]
    return "\n".join(lines)
