"""Read-only self-diagnosis: Kira may LOOK at her own program files and trace logs, never change them.

Allowed: the program folder (source, docs, tests, assets listing) and DATA_DIR/logs. Not allowed: settings, keys, chat history,
memory, anything secret-looking, .git and caches. Files are only opened in binary read mode; there is no write or delete path
in this module. Output is scrubbed of key-like strings and capped.
"""
from __future__ import annotations

import os
import re
from pathlib import Path

from .access import SENSITIVE_NAME_RX
from .registry import ToolError, DENIED

MAX_FILE_BYTES = 2 * 1024 * 1024
MAX_OUT = 12000
SKIP_DIRS = {".git", "__pycache__", ".venv", "venv", "env", "node_modules", ".mypy_cache", ".ruff_cache", ".pytest_cache", "site-packages"}
TEXT_EXT = {".py", ".md", ".txt", ".json", ".jsonl", ".log", ".toml", ".yaml", ".yml", ".ini", ".cfg", ".bat", ".vbs", ".html", ".js",
            ".css", ".svg", ".csv", ".qss", ".rst", ""}
SECRET_RX = re.compile(r"(AIza[0-9A-Za-z_\-]{20,}|tvly-[0-9A-Za-z_\-]{10,}|sk-[0-9A-Za-z_\-]{16,}|gsk_[0-9A-Za-z]{16,}|"
                       r"(?i:bearer)\s+[0-9A-Za-z._\-]{16,}|(?i:(?:api[_-]?key|token|secret|password)[\"']?\s*[:=]\s*[\"']?)[0-9A-Za-z._\-]{12,})")


def scrub(text: str) -> str:
    return SECRET_RX.sub("[پنهان‌شده]", text)


def _inside(path: Path, root: Path) -> bool:
    try:
        path.relative_to(root)
        return True
    except ValueError:
        return False


class SelfDiagTools:
    def __init__(self, policy):
        self.policy = policy

    # ---- roots / path checks
    def _roots(self) -> dict[str, Path]:
        out = {}
        if self.policy.program_root:
            out["app"] = Path(self.policy.program_root).resolve()
        if self.policy.data_dir:
            out["logs"] = (Path(self.policy.data_dir) / "logs").resolve()
        if not out:
            raise ToolError("مسیر برنامه‌ی Kira برای خودعیب‌یابی مشخص نیست.")
        return out

    def _resolve(self, rel: str, must_exist: bool = True) -> tuple[Path, Path]:
        """rel: 'kira/websearch.py' (program folder) or 'logs/request_trace.jsonl'. -> (real path, its root)."""
        roots = self._roots()
        rel = str(rel or "").strip().replace("\\", "/").lstrip("/")
        is_logs = rel == "logs" or rel.startswith("logs/")
        base_key, sub = ("logs", rel[5:].lstrip("/")) if is_logs else ("app", rel)
        if base_key not in roots:
            raise ToolError("این بخش در دسترس نیست.", DENIED)
        root = roots[base_key]
        real = (root / sub).resolve() if sub else root
        if not _inside(real, root):
            raise ToolError("این مسیر بیرون از پوشه‌ی برنامه‌ی Kira است.", DENIED)
        for part in real.relative_to(root).parts:
            if part.lower() in SKIP_DIRS or SENSITIVE_NAME_RX.search(part):
                raise ToolError(f"«{part}» برای خودعیب‌یابی در دسترس نیست (کلید/رمز/کش/گیت).", DENIED)
        if must_exist and not real.exists():
            raise ToolError("چنین فایل یا پوشه‌ای وجود ندارد. با action=tree بگرد.")
        return real, root

    def _text(self, real: Path) -> str:
        if real.suffix.lower() not in TEXT_EXT:
            raise ToolError("فقط فایل متنی/کد قابل خواندن است.")
        if real.stat().st_size > MAX_FILE_BYTES:
            raise ToolError("فایل بزرگ است؛ برای لاگ‌ها از action=logs (آخرین خط‌ها) استفاده کن.")
        with open(real, "rb") as fh:                                   # binary read only
            return fh.read().decode("utf-8", "replace").replace("\r\n", "\n")

    # ---- actions
    def run(self, a: dict) -> str:
        action = str(a.get("action") or "tree").lower()
        fn = {"tree": self._tree, "read": self._read, "search": self._search, "logs": self._logs}.get(action)
        if not fn:
            raise ToolError("action باید tree، read، search یا logs باشد.")
        return scrub(fn(a))[:MAX_OUT]

    def _tree(self, a: dict) -> str:
        real, root = self._resolve(a.get("path") or "")
        if real.is_file():
            return f"{real.relative_to(root).as_posix()} — {real.stat().st_size} بایت"
        rows = []
        for p in sorted(real.iterdir(), key=lambda x: (x.is_file(), x.name.lower())):
            if p.name.lower() in SKIP_DIRS or SENSITIVE_NAME_RX.search(p.name):
                continue
            rows.append(f"{p.name}/" if p.is_dir() else f"{p.name} ({p.stat().st_size} B)")
        top = real.relative_to(root).as_posix() or "."
        return f"{top}:\n" + "\n".join(rows[:150]) + ("\n…" if len(rows) > 150 else "")

    def _read(self, a: dict) -> str:
        real, root = self._resolve(a.get("path") or "")
        if real.is_dir():
            raise ToolError("این یک پوشه است؛ با action=tree ببین.")
        lines = self._text(real).split("\n")
        start = max(1, int(a.get("start_line") or 1))
        n = max(10, min(int(a.get("max_lines") or 150), 400))
        chunk = lines[start - 1:start - 1 + n]
        body = "\n".join(f"{start + i}: {ln}" for i, ln in enumerate(chunk))
        more = f"\n[ادامه دارد: start_line={start + n}]" if start - 1 + n < len(lines) else "\n[پایان فایل]"
        return f"{real.relative_to(root).as_posix()} ({len(lines)} خط)\n{body}{more}"

    def _search(self, a: dict) -> str:
        query = str(a.get("query") or "").strip()
        if len(query) < 2:
            raise ToolError("query لازم است (متن یا regex).")
        try:
            rx = re.compile(query, re.I)
        except re.error:
            rx = re.compile(re.escape(query), re.I)
        real, root = self._resolve(a.get("path") or "")
        files = [real] if real.is_file() else [p for p in real.rglob("*") if p.is_file()]
        limit = max(1, min(int(a.get("max_results") or 25), 60))
        hits = []
        for p in files:
            if any(part.lower() in SKIP_DIRS for part in p.relative_to(root).parts) or SENSITIVE_NAME_RX.search(p.name):
                continue
            if p.suffix.lower() not in TEXT_EXT or p.stat().st_size > MAX_FILE_BYTES:
                continue
            try:
                lines = self._text(p).split("\n")
            except (OSError, ToolError):
                continue
            for i, ln in enumerate(lines, 1):
                if rx.search(ln):
                    hits.append(f"{p.relative_to(root).as_posix()}:{i}: {ln.strip()[:160]}")
                    if len(hits) >= limit:
                        return "\n".join(hits) + "\n[به سقف نتایج رسید؛ query را دقیق‌تر کن]"
        return "\n".join(hits) or "چیزی پیدا نشد."

    def _logs(self, a: dict) -> str:
        roots = self._roots()
        if "logs" not in roots or not roots["logs"].is_dir():
            raise ToolError("پوشه‌ی لاگ هنوز ساخته نشده است.")
        name = os.path.basename(str(a.get("path") or "request_trace.jsonl"))
        if not name:
            name = "request_trace.jsonl"
        real, _ = self._resolve("logs/" + name)
        if real.is_dir():
            return "\n".join(sorted(p.name for p in real.iterdir() if p.is_file()))
        n = max(5, min(int(a.get("max_lines") or 40), 120))
        with open(real, "rb") as fh:
            fh.seek(0, os.SEEK_END)
            size = fh.tell()
            fh.seek(max(0, size - 200_000))
            tail = fh.read().decode("utf-8", "replace").replace("\r\n", "\n").split("\n")
        tail = [ln for ln in tail if ln.strip()][-n:]
        q = str(a.get("query") or "").strip()
        if q:
            tail = [ln for ln in tail if q.lower() in ln.lower()]
        return f"{name} — آخرین {len(tail)} خط\n" + "\n".join(ln[:400] for ln in tail)
