"""Bounded, read-only access to Kira's approved runtime logs."""
from __future__ import annotations

import json
import os
import re
import stat
from pathlib import Path

from .registry import DENIED, ToolError
from .selfdiag import SENSITIVE_NAME_RX, scrub

MAX_OUTPUT_CHARS = 8000
MAX_SCAN_BYTES = 512 * 1024
MAX_SCAN_LINES = 1200
MAX_LINES = 100
RUNTIME_NAME_RX = re.compile(r"^runtime-[A-Za-z0-9_.-]+\.log$", re.I)
ISSUE_EXTENSIONS = {".log", ".txt", ".json", ".jsonl", ".md"}
EXACT_LOGS = ("gemini_trace.jsonl", "request_trace.jsonl", "vision_trace.jsonl", "crash_native.log")
TRACE_LOGS = ("request_trace.jsonl", "gemini_trace.jsonl")


def _inside(path: Path, root: Path) -> bool:
    try:
        path.relative_to(root)
        return True
    except ValueError:
        return False


class KiraLogReader:
    """Read bounded tails from a fixed allowlist under DATA_DIR/logs."""

    def __init__(self, policy):
        self.policy = policy

    def _root(self) -> Path:
        data_dir = getattr(self.policy, "data_dir", None)
        if not data_dir:
            raise ToolError("مسیر دادهٔ Kira برای خواندن لاگ‌ها مشخص نیست.", DENIED)
        data_root = Path(data_dir).expanduser().resolve()
        log_path = data_root / "logs"
        if log_path.is_symlink():
            raise ToolError("پوشهٔ logs نباید symlink باشد.", DENIED)
        try:
            root = log_path.resolve(strict=True)
        except OSError as exc:
            raise ToolError("پوشهٔ logs وجود ندارد یا قابل خواندن نیست.") from exc
        if not _inside(root, data_root) or not root.is_dir():
            raise ToolError("مسیر logs بیرون از پوشهٔ دادهٔ Kira است.", DENIED)
        return root

    @staticmethod
    def _safe_file(path: Path, root: Path, issue_file: bool = False) -> bool:
        try:
            if path.is_symlink() or stat.S_ISLNK(path.lstat().st_mode):
                return False
            resolved = path.resolve(strict=True)
            if not _inside(resolved, root):
                return False
            parent = (root / "issues") if issue_file else root
            if resolved.parent != parent.resolve(strict=True):
                return False
            return stat.S_ISREG(resolved.stat().st_mode)
        except (OSError, RuntimeError):
            return False

    def _candidates(self, root: Path, source: str) -> list[tuple[Path, bool]]:
        if source not in {"all", "runtime", "issues", *EXACT_LOGS}:
            raise ToolError("منبع لاگ مجاز نیست؛ فقط نام‌های تعریف‌شده قابل انتخاب‌اند.", DENIED)
        found: list[tuple[Path, bool]] = []
        if source in {"all", *EXACT_LOGS}:
            for name in (EXACT_LOGS if source == "all" else (source,)):
                item = root / name
                if self._safe_file(item, root):
                    found.append((item, False))
        if source in {"all", "runtime"}:
            try:
                items = [p for p in root.iterdir()
                         if RUNTIME_NAME_RX.fullmatch(p.name) and self._safe_file(p, root)]
                items.sort(key=lambda p: p.stat().st_mtime_ns, reverse=True)
                found.extend((p, False) for p in items[:5])
            except OSError:
                pass
        if source in {"all", "issues"}:
            folder = root / "issues"
            try:
                if folder.is_symlink() or not folder.is_dir():
                    items = []
                else:
                    issue_root = folder.resolve(strict=True)
                    if not _inside(issue_root, root):
                        raise ToolError("پوشهٔ issues بیرون از logs قرار دارد.", DENIED)
                    items = [p for p in issue_root.iterdir()
                             if p.suffix.lower() in ISSUE_EXTENSIONS
                             and not p.name.startswith(".")
                             and not SENSITIVE_NAME_RX.search(p.name)
                             and self._safe_file(p, root, issue_file=True)]
                    items.sort(key=lambda p: p.stat().st_mtime_ns, reverse=True)
                found.extend((p, True) for p in items[:8])
            except OSError:
                pass
        return found

    @staticmethod
    def _read_tail(path: Path) -> tuple[list[tuple[int, str, dict | None]], int]:
        flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
        fd = os.open(str(path), flags)
        try:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode):
                return [], 0
            offset = max(0, info.st_size - MAX_SCAN_BYTES)
            os.lseek(fd, offset, os.SEEK_SET)
            raw = os.read(fd, MAX_SCAN_BYTES)
            if offset:
                boundary = raw.find(b"\n")
                raw = raw[boundary + 1:] if boundary >= 0 else b""
            decoded = raw.decode("utf-8", "replace").replace("\r\n", "\n")
            lines = decoded.splitlines()
            if len(lines) > MAX_SCAN_LINES:
                lines = lines[-MAX_SCAN_LINES:]
            result = []
            first = max(0, len(decoded.splitlines()) - len(lines))
            for index, line in enumerate(lines):
                if not line.strip():
                    continue
                try:
                    value = json.loads(line)
                    obj = value if isinstance(value, dict) else None
                except (TypeError, ValueError):
                    obj = None
                result.append((first + index + 1, line, obj))
            return result, info.st_mtime_ns
        finally:
            os.close(fd)

    @staticmethod
    def _matches(line: str, obj: dict | None, request_id: str, model: str, query: str) -> bool:
        if request_id:
            actual = str((obj or {}).get("request_id") or "")
            if actual != request_id and request_id not in line:
                return False
        if model and model.casefold() not in str((obj or {}).get("model") or "").casefold():
            return False
        return not query or query.casefold() in line.casefold()

    @staticmethod
    def _event_time(record: dict) -> str:
        return str(record.get("ts") or record.get("timestamp") or "")

    def _summaries(self, root, cache, request_id, model, query, matched):
        events = []
        for name in TRACE_LOGS:
            path = root / name
            if name not in cache and self._safe_file(path, root):
                try:
                    cache[name] = self._read_tail(path)
                except OSError:
                    cache[name] = ([], 0)
            rows, modified = cache.get(name, ([], 0))
            for line_no, _line, obj in rows:
                if obj is not None and obj.get("request_id"):
                    events.append((self._event_time(obj), modified, line_no, name, obj))
        if request_id:
            ids = [request_id]
        else:
            matched_ids = {str(obj.get("request_id")) for _m, _n, _f, _s, obj in matched
                           if obj is not None and obj.get("request_id")}
            ids = ([str(obj.get("request_id")) for _ts, _m, _n, _f, obj in events
                    if str(obj.get("request_id")) in matched_ids]
                   if matched_ids else
                   ([] if model or query else [str(obj.get("request_id")) for _ts, _m, _n, _f, obj in events]))
        unique = []
        for rid in ids:
            if rid not in unique:
                unique.append(rid)
        summaries = []
        for rid in unique[-3:]:
            rows = [row for row in events if str(row[4].get("request_id")) == rid]
            rows.sort(key=lambda row: (row[0], row[1], row[2]))
            completed = [row[4] for row in rows
                         if row[4].get("phase") in {"request_completed", "request_finished"}]
            final = completed[-1] if completed else None
            failures, seen = [], set()
            for _ts, _mtime, _line, filename, item in rows:
                phase = str(item.get("phase") or "")
                code = item.get("status_code")
                kind = str(item.get("error_kind") or item.get("error_type") or "").lower()
                if not (phase == "route_failed"
                        or (phase == "response" and isinstance(code, int) and code >= 400)
                        or (phase in {"transport_error", "http_transport_error"} and "timeout" in kind)):
                    continue
                cause = f"HTTP {code}" if isinstance(code, int) and code >= 400 else (
                    "timeout" if "timeout" in kind else (kind or "خطای ثبت‌شده"))
                provider = str(item.get("provider") or item.get("route") or "")
                failed_model = str(item.get("model") or "")
                label = " / ".join(part for part in (provider, failed_model) if part) or filename
                signature = (failed_model or label, cause)
                if signature not in seen:
                    seen.add(signature)
                    failures.append((label, cause))
            if not final and not failures:
                continue
            report = [f"درخواست {rid}:"]
            if final:
                responder = " / ".join(part for part in (
                    str(final.get("provider") or ""), str(final.get("model") or "")) if part)
                report.append(f"مدل پاسخ‌دهنده: {responder or 'مدل نامشخص'} ({final.get('result') or 'ثبت‌شده'})")
            else:
                report.append("مدل پاسخ‌دهنده: در لاگ ثبت نشده")
            if failures:
                report.append("تلاش‌های ناموفق: " + "; ".join(
                    f"{label} ← {cause}" for label, cause in failures[-6:]))
            else:
                report.append("تلاش ناموفق ثبت نشده است.")
            summaries.append("\n".join(report))
        return summaries or ["خلاصهٔ مدل/تلاش‌ها در traceهای موجود برای این فیلتر پیدا نشد."]

    def run(self, args: dict) -> str:
        args = args if isinstance(args, dict) else {}
        source = str(args.get("source") or "all").strip()
        request_id = str(args.get("request_id") or "").strip()[:120]
        model = str(args.get("model") or "").strip()[:100]
        query = str(args.get("query") or "").strip()[:240]
        try:
            count = int(args.get("lines") or 35)
        except (TypeError, ValueError):
            count = 35
        count = max(1, min(count, MAX_LINES))
        root = self._root()
        candidates = self._candidates(root, source)
        cache = {}
        matches = []
        for path, _issue in candidates:
            name = path.relative_to(root).as_posix()
            try:
                cache[name] = self._read_tail(path)
            except OSError:
                continue
            rows, modified = cache[name]
            for line_no, line, obj in rows:
                if self._matches(line, obj, request_id, model, query):
                    matches.append((modified, line_no, name, line[:1600], obj))
        matches.sort(key=lambda item: (item[0], item[1]))
        selected = matches[-count:]
        output = ["خلاصهٔ درخواست‌ها (از trace ثبت‌شده):"]
        output.extend(self._summaries(root, cache, request_id, model, query, selected))
        output.append(f"\nلاگ‌های منطبق: {len(selected)} خط از {source}")
        if selected:
            output.extend(f"{name} (tail:{line_no}): {line}" for _mtime, line_no, name, line, _obj in selected)
        else:
            output.append("خط منطبق پیدا نشد.")
        return scrub("\n".join(output))[:MAX_OUTPUT_CHARS]
