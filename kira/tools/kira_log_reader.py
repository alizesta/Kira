"""Read every approved Kira log and return diagnostic findings, not raw logs."""
from __future__ import annotations
import json
import os
import re
import stat
from pathlib import Path
from .registry import DENIED, ToolError
from .selfdiag import SENSITIVE_NAME_RX, scrub

MAX_OUTPUT_CHARS = 14000
MAX_SCAN_BYTES = 4 * 1024 * 1024
MAX_SCAN_LINES = 20000
MAX_FINDINGS = 100
RUNTIME_NAME_RX = re.compile(r"^runtime-[A-Za-z0-9_.-]+\.log$", re.I)
LOG_EXTENSIONS = {".log", ".jsonl", ".json", ".txt"}
ISSUE_EXTENSIONS = LOG_EXTENSIONS | {".md"}
EXACT_LOGS = ("gemini_trace.jsonl", "request_trace.jsonl", "vision_trace.jsonl", "crash_native.log")
ERROR_RX = re.compile(
    r"\b(?:ERROR|CRITICAL|FATAL|EXCEPTION|TRACEBACK|PANIC|CRASHED|FAILED|FAILURE)\b|"
    r"InvalidChunkLength|Connection broken|ReadTimeout|ConnectTimeout|"
    r"HTTP(?: error)?\s*[45]\d\d|status[_ ]code\s*[=:]\s*[45]\d\d|"
    r"Unhandled exception|Segmentation fault|Access violation", re.I)
WARNING_RX = re.compile(r"\b(?:WARNING|WARN)\b", re.I)
FAIL_PHASES = {"route_failed", "transport_error", "http_transport_error",
               "request_failed", "provider_error", "exception", "crash", "panic"}


def _inside(path: Path, root: Path) -> bool:
    try:
        path.relative_to(root)
        return True
    except ValueError:
        return False


class KiraLogReader:
    """Read all approved logs under DATA_DIR/logs; each file has a bounded tail."""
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
            parent = (root / "issues") if issue_file else root
            return _inside(resolved, root) and resolved.parent == parent.resolve(strict=True) and stat.S_ISREG(resolved.stat().st_mode)
        except (OSError, RuntimeError):
            return False

    def _candidates(self, root: Path, source: str):
        if source not in {"all", "runtime", "issues", *EXACT_LOGS}:
            raise ToolError("منبع لاگ مجاز نیست؛ فقط نام‌های تعریف‌شده قابل انتخاب‌اند.", DENIED)
        found = {}
        if source in {"all", "runtime"}:
            try:
                for item in root.iterdir():
                    if (item.is_file() and item.suffix.lower() in LOG_EXTENSIONS
                        and not item.name.startswith(".") and not SENSITIVE_NAME_RX.search(item.name)
                        and self._safe_file(item, root)):
                        if source == "runtime" and (item.suffix.lower() != ".log" or not RUNTIME_NAME_RX.fullmatch(item.name)):
                            continue
                        found[item.name] = (item, False)
            except OSError:
                pass
        elif source in EXACT_LOGS:
            item = root / source
            if self._safe_file(item, root):
                found[item.name] = (item, False)
        if source in {"all", "issues"}:
            folder = root / "issues"
            try:
                if not folder.is_symlink() and folder.is_dir():
                    issue_root = folder.resolve(strict=True)
                    if not _inside(issue_root, root):
                        raise ToolError("پوشهٔ issues بیرون از logs قرار دارد.", DENIED)
                    for item in issue_root.iterdir():
                        if (item.suffix.lower() in ISSUE_EXTENSIONS and not item.name.startswith(".")
                            and not SENSITIVE_NAME_RX.search(item.name)
                            and self._safe_file(item, root, issue_file=True)):
                            found[f"issues/{item.name}"] = (item, True)
            except OSError:
                pass
        return sorted(found.values(), key=lambda pair: (pair[1], pair[0].name.casefold()))

    @staticmethod
    def _parse_object(line: str):
        candidates = [line]
        pos = line.find("{")
        if pos > 0:
            candidates.append(line[pos:])
        for candidate in candidates:
            try:
                value = json.loads(candidate)
            except (TypeError, ValueError):
                continue
            if isinstance(value, dict):
                return value
        return None

    @classmethod
    def _read_tail(cls, path: Path):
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
            first_line = max(0, len(decoded.splitlines()) - len(lines))
            rows = [(first_line+i+1, line, cls._parse_object(line)) for i, line in enumerate(lines) if line.strip()]
            return rows, info.st_mtime_ns
        finally:
            os.close(fd)

    @staticmethod
    def _matches(line, obj, request_id, model, query):
        if request_id:
            rid = str((obj or {}).get("request_id") or "")
            if rid != request_id and request_id not in line:
                return False
        if model and model.casefold() not in (str((obj or {}).get("model") or "") + " " + line).casefold():
            return False
        return not query or query.casefold() in line.casefold()

    @staticmethod
    def _severity(line, obj):
        item = obj or {}
        phase = str(item.get("phase") or "").casefold()
        event = str(item.get("event") or item.get("operation") or "").casefold()
        level = str(item.get("level") or item.get("severity") or item.get("status") or "").casefold()
        kind = str(item.get("error_kind") or item.get("error_type") or "").casefold()
        code = item.get("status_code", item.get("http_status"))
        failed = (phase in FAIL_PHASES
                  or (isinstance(code, int) and code >= 400)
                  or level in {"error", "critical", "fatal", "failed", "failure", "exception", "panic", "crash"}
                  or bool(kind)
                  or any(item.get(k) not in (None, "", False) for k in ("exception", "error", "error_message"))
                  or any(token in event for token in ("error", "exception", "crash", "panic", "failed")))
        if failed or ERROR_RX.search(line):
            return "error"
        if level in {"warning", "warn"} or WARNING_RX.search(line):
            return "warning"
        return ""

    @staticmethod
    def _detail(line, obj, filename, line_no, severity):
        item = obj or {}
        parts = [f"{severity.upper()} · {filename}:{line_no}"]
        timestamp = str(item.get("ts") or item.get("timestamp") or "")
        if not timestamp:
            match = re.match(r"(\d{4}-\d\d-\d\d[T ]\S+)", line)
            timestamp = match.group(1) if match else ""
        if timestamp:
            parts.append(timestamp[:40])
        for key in ("component", "operation", "provider", "model", "request_id"):
            value = str(item.get(key) or "").strip()
            if value:
                parts.append(f"{key}={value[:100]}")
        code = item.get("status_code", item.get("http_status"))
        if isinstance(code, int):
            parts.append(f"HTTP={code}")
        message = next((item.get(k).strip() for k in
                        ("error_message", "error", "exception", "reason", "message", "detail", "error_kind", "error_type")
                        if isinstance(item.get(k), str) and item.get(k).strip()), line.strip())
        parts.append("evidence=" + scrub(" ".join(message.split()))[:260])
        return " | ".join(parts)

    @staticmethod
    def _request_summaries(cache, request_id, matched):
        events = []
        for filename, (rows, modified) in cache.items():
            for number, _line, obj in rows:
                if obj and obj.get("request_id"):
                    events.append((str(obj.get("ts") or obj.get("timestamp") or ""), modified, number, filename, obj))
        if request_id:
            ids = [request_id]
        else:
            match_ids = {str(obj.get("request_id")) for _m, _n, _f, _l, obj in matched if obj and obj.get("request_id")}
            ids = [str(obj.get("request_id")) for _t, _m, _n, _f, obj in events if str(obj.get("request_id")) in match_ids] if match_ids else []
        output = []
        for rid in list(dict.fromkeys(ids))[-8:]:
            rows = sorted((row for row in events if str(row[4].get("request_id")) == rid), key=lambda r: (r[0], r[1], r[2]))
            completed = [row[4] for row in rows if row[4].get("phase") in {"request_completed", "request_finished"}]
            final = completed[-1] if completed else None
            failures, seen = [], set()
            for _ts, _mtime, _line, filename, item in rows:
                phase = str(item.get("phase") or "").casefold()
                code = item.get("status_code", item.get("http_status"))
                kind = str(item.get("error_kind") or item.get("error_type") or "").lower()
                message = str(item.get("error_message") or item.get("error") or item.get("message") or "").strip()
                failed = (phase in FAIL_PHASES or (isinstance(code, int) and code >= 400) or bool(kind)
                          or any(item.get(k) not in (None, "", False) for k in ("error", "exception", "error_message")))
                if not failed:
                    continue
                cause = f"HTTP {code}" if isinstance(code, int) and code >= 400 else (kind or scrub(message)[:140] or "خطای ثبت‌شده")
                provider = str(item.get("provider") or item.get("route") or "")
                model = str(item.get("model") or "")
                label = " / ".join(x for x in (provider, model) if x) or filename
                if (label, cause) not in seen:
                    seen.add((label, cause))
                    failures.append((label, cause))
            lines = [f"درخواست {rid}:"]
            if final:
                responder = " / ".join(x for x in (str(final.get("provider") or ""), str(final.get("model") or "")) if x)
                lines.append(f"مدل پاسخ‌دهنده: {responder or 'نامشخص'} ({final.get('result') or 'ثبت‌شده'})")
            else:
                lines.append("مدل نهایی در trace ثبت نشده است.")
            if failures:
                lines.append("تلاش‌های ناموفق: " + "; ".join(f"{name} ← {cause}" for name, cause in failures[-8:]))
            else:
                lines.append("خطای Route ثبت‌شده‌ای برای این درخواست پیدا نشد.")
            output.append("\n".join(lines))
        return output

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
        count = max(1, min(count, MAX_FINDINGS))
        root = self._root()
        candidates = self._candidates(root, source)
        cache, findings = {}, []
        errors = warnings = 0
        truncated_files = 0
        for path, _issue in candidates:
            name = path.relative_to(root).as_posix()
            try:
                if path.stat().st_size > MAX_SCAN_BYTES:
                    truncated_files += 1
                cache[name] = self._read_tail(path)
            except OSError:
                continue
            rows, modified = cache[name]
            for number, line, obj in rows:
                if not self._matches(line, obj, request_id, model, query):
                    continue
                severity = self._severity(line, obj)
                if not severity:
                    continue
                errors += severity == "error"
                warnings += severity == "warning"
                findings.append((modified, number, name, line, obj, severity))
        findings.sort(key=lambda x: (x[0], x[1]))
        selected = findings[-count:]
        output = [
            "گزارش عیب‌یابی داخلی Kira — خلاصهٔ شواهد، بدون رونوشت خام لاگ‌ها",
            f"فایل‌های مجاز بررسی‌شده: {len(cache)} از {len(candidates)}",
            f"رویدادهای خطا: {errors} · هشدارها: {warnings} · شواهد ارائه‌شده به مدل: {len(selected)}",
        ]
        if truncated_files:
            output.append(
                f"پوشش ناقص: {truncated_files} فایل بزرگ‌تر از سقف {MAX_SCAN_BYTES // (1024 * 1024)} مگابایت بوده؛ "
                "فقط انتهای مجاز هرکدام بررسی شده است."
            )
        if candidates and len(cache) < len(candidates):
            output.append(f"هشدار پوشش: خواندن {len(candidates)-len(cache)} فایل به علت خطای سیستم‌عامل ناموفق بود.")
        if not candidates:
            output.append("هیچ فایل لاگ مجاز در پوشهٔ logs پیدا نشد.")
        elif not findings:
            output.append("در بخش‌های اسکن‌شدهٔ همهٔ فایل‌های مجاز، خطا یا هشدار صریحی با این فیلتر پیدا نشد.")
        else:
            counts = {}
            for _m, _n, name, _line, _obj, severity in findings:
                pair = counts.setdefault(name, [0, 0])
                pair[0 if severity == "error" else 1] += 1
            output.append("توزیع رخدادها بر اساس فایل:")
            output.extend(f"- {name}: {value[0]} خطا، {value[1]} هشدار" for name, value in sorted(counts.items()))
            output.append("شواهد منتخب:")
            for i, (_m, number, name, line, obj, severity) in enumerate(selected, 1):
                output.append(f"- شاهد {i}: {self._detail(line, obj, name, number, severity)}")
        correlated = self._request_summaries(
            cache, request_id,
            [(m, n, name, line, obj) for m, n, name, line, obj, _severity in selected],
        )
        if correlated:
            output.append("خلاصهٔ درخواست‌های هم‌بسته:")
            output.extend(correlated)
        return scrub("\n".join(output))[:MAX_OUTPUT_CHARS]
