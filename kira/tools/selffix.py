"""Self-repair WITHOUT touching the running program: Kira copies a file of her own into `kira_fixes/<name>/`, edits the COPY, and the
user replaces the real file by hand. The folder layout mirrors the program folder, so "copy the folder over the program" is the whole
install step. Nothing here can write outside `kira_fixes/`, and the original files are only ever read.
"""
from __future__ import annotations

import difflib
import re
import shutil
from pathlib import Path

from .registry import ToolError, DENIED
from .selfdiag import SelfDiagTools, MAX_FILE_BYTES, MAX_OUT, TEXT_EXT, scrub

STAGE = "kira_fixes"
MARK = "[پنهان‌شده]"                                # what scrub() puts in place of a key; must never be written into code


class SelfFixTools:
    def __init__(self, policy):
        self.policy = policy
        self.diag = SelfDiagTools(policy)

    # ---- paths
    def _app_root(self) -> Path:
        if not self.policy.program_root:
            raise ToolError("مسیر برنامه‌ی Kira مشخص نیست.")
        return Path(self.policy.program_root).resolve()

    def _stage(self, name: str) -> Path:
        slug = re.sub(r"[^\w\-]+", "-", str(name or "latest").strip()).strip("-")[:40] or "latest"
        stage = (self._app_root() / STAGE / slug).resolve()
        if not stage.is_relative_to(self._app_root() / STAGE):
            raise ToolError("نام نامعتبر است.", DENIED)
        return stage

    def _paths(self, a: dict, must_exist_original: bool) -> tuple[Path, Path, str]:
        """-> (original, staged copy, relative posix path). The original must be a normal readable program file."""
        rel = str(a.get("path") or "").strip().replace("\\", "/").lstrip("/")
        if not rel or rel == STAGE or rel.startswith(STAGE + "/") or rel == "logs" or rel.startswith("logs/"):
            raise ToolError("path باید مسیر یک فایل برنامه باشد، مثل kira/websearch.py.", DENIED)
        orig, root = self.diag._resolve(rel, must_exist=must_exist_original)
        if orig.is_dir():
            raise ToolError("path باید فایل باشد نه پوشه.")
        if orig.suffix.lower() not in TEXT_EXT:
            raise ToolError("فقط فایل متنی/کد قابل اصلاح است.")
        stage = self._stage(a.get("name"))
        staged = (stage / orig.relative_to(root)).resolve()
        if not staged.is_relative_to(stage):
            raise ToolError("مقصد بیرون از پوشه‌ی اصلاحات است.", DENIED)
        return orig, staged, orig.relative_to(root).as_posix()

    # ---- actions
    def run(self, a: dict) -> str:
        action = str(a.get("action") or "list").lower()
        fn = {"copy": self._copy, "edit": self._edit, "write": self._write, "diff": self._diff, "list": self._list}.get(action)
        if not fn:
            raise ToolError("action باید copy، edit، write، diff یا list باشد.")
        return scrub(fn(a))[:MAX_OUT]

    def _ensure_copy(self, orig: Path, staged: Path):
        if staged.exists():
            return False
        if orig.exists():
            if orig.stat().st_size > MAX_FILE_BYTES:
                raise ToolError("فایل برای کپی خیلی بزرگ است.")
            staged.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(orig, staged)
            return True
        return False

    def _copy(self, a: dict) -> str:
        orig, staged, rel = self._paths(a, True)
        made = self._ensure_copy(orig, staged)
        self._manifest(self._stage(a.get("name")))
        return f"{'کپی ساخته شد' if made else 'از قبل کپی شده بود (دست نخورد)'}: {STAGE}/{self._stage(a.get('name')).name}/{rel}"

    def _check_py(self, rel: str, text: str) -> str:
        if not rel.endswith(".py"):
            return ""
        try:
            compile(text, rel, "exec")
        except SyntaxError as exc:
            return f"\n⚠ خطای نحوی در کپی: خط {exc.lineno}: {exc.msg} — اصلاحش کن."
        return "\nنحو پایتون سالم است."

    def _save(self, a: dict, orig: Path, staged: Path, rel: str, text: str) -> str:
        if MARK in text:
            raise ToolError("متن شامل نشانه‌ی «پنهان‌شده» است (از خروجی خوانده‌شده کپی شده)؛ کلیدها هرگز نوشته نمی‌شوند.")
        if len(text.encode("utf-8")) > MAX_FILE_BYTES:
            raise ToolError("فایل خیلی بزرگ می‌شود.")
        staged.parent.mkdir(parents=True, exist_ok=True)
        staged.write_text(text, encoding="utf-8", newline="\n")
        stage = self._stage(a.get("name"))
        self._manifest(stage)
        return f"ذخیره شد در {STAGE}/{stage.name}/{rel}" + self._check_py(rel, text) + "\n" + self._diff_one(orig, staged, rel, 60)

    def _edit(self, a: dict) -> str:
        orig, staged, rel = self._paths(a, False)
        old, new = str(a.get("old") or ""), str(a.get("new") if a.get("new") is not None else "")
        if not old:
            raise ToolError("old (متن فعلی که باید عوض شود) لازم است.")
        self._ensure_copy(orig, staged)
        if not staged.exists():
            raise ToolError("فایل اصلی وجود ندارد؛ برای فایل تازه از action=write استفاده کن.")
        text = staged.read_bytes().decode("utf-8", "replace").replace("\r\n", "\n")
        n = text.count(old)
        if n != 1:
            raise ToolError("old باید دقیقاً یک‌بار در فایل باشد" + (" (پیدا نشد)." if n == 0 else f" ({n} بار پیدا شد؛ بخش بیشتری از اطراف را بده)."))
        return self._save(a, orig, staged, rel, text.replace(old, new, 1))

    def _write(self, a: dict) -> str:
        orig, staged, rel = self._paths(a, False)
        if a.get("content") is None:
            raise ToolError("content (متن کامل فایل) لازم است.")
        return self._save(a, orig, staged, rel, str(a["content"]).replace("\r\n", "\n"))

    def _diff_one(self, orig: Path, staged: Path, rel: str, limit: int = 120) -> str:
        before = orig.read_bytes().decode("utf-8", "replace").replace("\r\n", "\n").splitlines() if orig.exists() else []
        after = staged.read_bytes().decode("utf-8", "replace").replace("\r\n", "\n").splitlines()
        lines = list(difflib.unified_diff(before, after, f"original/{rel}", f"fixed/{rel}", lineterm="", n=2))
        if not lines:
            return f"{rel}: بدون تفاوت با اصل."
        return "\n".join(lines[:limit]) + (f"\n… ({len(lines) - limit} خط دیگر)" if len(lines) > limit else "")

    def _staged_files(self, stage: Path) -> list[Path]:
        return sorted(p for p in stage.rglob("*") if p.is_file() and p.name != "CHANGES.txt") if stage.is_dir() else []

    def _diff(self, a: dict) -> str:
        stage = self._stage(a.get("name"))
        if a.get("path"):
            orig, staged, rel = self._paths(a, False)
            if not staged.exists():
                raise ToolError("این فایل هنوز کپی نشده.")
            return self._diff_one(orig, staged, rel)
        files = self._staged_files(stage)
        if not files:
            return "هنوز فایلی در این بسته‌ی اصلاحات نیست."
        root = self._app_root()
        return "\n\n".join(self._diff_one(root / p.relative_to(stage), p, p.relative_to(stage).as_posix(), 40) for p in files)

    def _list(self, a: dict) -> str:
        base = self._app_root() / STAGE
        if a.get("name"):
            stage = self._stage(a.get("name"))
            files = self._staged_files(stage)
            return "\n".join(p.relative_to(stage).as_posix() for p in files) or "این بسته خالی است."
        names = sorted(p.name for p in base.iterdir() if p.is_dir()) if base.is_dir() else []
        return "بسته‌های اصلاحات: " + (", ".join(names) if names else "هیچ (هنوز چیزی ساخته نشده)")

    def _manifest(self, stage: Path):
        root = self._app_root()
        rows = []
        for p in self._staged_files(stage):
            rel = p.relative_to(stage)
            orig = root / rel
            if not orig.exists():
                state = "فایل جدید"
            elif orig.read_bytes() == p.read_bytes():
                state = "بدون تغییر"
            else:
                state = "تغییر کرده"
            rows.append(f"{rel.as_posix()} — {state}")
        head = ("راهنما: ساختار پوشه‌ها دقیقاً مثل پوشه‌ی برنامه است. فایل‌هایی که «تغییر کرده» یا «فایل جدید» هستند را روی همان مسیر "
                "در پوشه‌ی برنامه کپی کن (برنامه بسته باشد). فایل‌های «بدون تغییر» را لازم نیست.\n\n")
        (stage / "CHANGES.txt").write_text(head + "\n".join(rows) + "\n", encoding="utf-8")
