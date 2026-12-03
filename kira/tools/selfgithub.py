"""Kira edits her own code ONLY on GitHub (never the local install). Fixed repo and branch; every write is one commit
that the user confirms first. Token: environment variable KIRA_GITHUB_TOKEN (fine-grained, this repo, Contents: read/write)."""
from __future__ import annotations

import base64
import json
import os
import urllib.error
import urllib.parse
import urllib.request

from .registry import ToolError, DENIED
from .selfdiag import SENSITIVE_NAME_RX, MAX_FILE_BYTES, TEXT_EXT, scrub

REPO = "alizesta/Kira"
BRANCH = "new-main"
TOKEN_ENV = "KIRA_GITHUB_TOKEN"
MARK = "[پنهان‌شده"
# Kira must not change CI or the guard rails that limit her own writes.
PROTECTED = (".github/", "kira/tools/selfgithub.py", "kira/tools/registry.py", "kira/tools/sysaccess.py", "kira/tools/access.py", "kira/tools/selfdiag.py",
             "kira/secret_store.py")
PAGE = 11000


class SelfGitHubTools:
    def __init__(self, opener=None):
        self._open = opener or urllib.request.urlopen

    def _api(self, url_path: str, body: dict | None = None):
        token = os.environ.get(TOKEN_ENV, "").strip()
        if not token:
            raise ToolError(f"توکن گیت‌هاب تنظیم نشده: متغیر محیطی {TOKEN_ENV} را بساز و کیرا را دوباره اجرا کن.")
        req = urllib.request.Request(
            f"https://api.github.com/repos/{REPO}/{url_path}",
            data=json.dumps(body).encode() if body is not None else None,
            method="PUT" if body is not None else "GET",
            headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json", "User-Agent": "Kira"})
        try:
            with self._open(req, timeout=30) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as exc:
            if exc.code == 404:
                return None
            reason = {401: "توکن نامعتبر یا منقضی است.", 403: "توکن اجازه ندارد یا محدودیت درخواست پر شده.",
                      409: "فایل در این فاصله روی گیت‌هاب عوض شده؛ دوباره بخوان."}.get(exc.code, "درخواست رد شد.")
            raise ToolError(f"گیت‌هاب {exc.code}: {reason}")
        except (urllib.error.URLError, TimeoutError, ValueError):
            raise ToolError("ارتباط با گیت‌هاب برقرار نشد.")

    @staticmethod
    def _path(a: dict, writing: bool) -> str:
        rel = str(a.get("path") or "").strip().replace("\\", "/").strip("/")
        parts = rel.split("/")
        if not rel or any(p in ("", ".", "..") for p in parts) or SENSITIVE_NAME_RX.search(parts[-1]):
            raise ToolError("path مجاز نیست.", DENIED)
        if "." in parts[-1] and "." + parts[-1].rsplit(".", 1)[1].lower() not in TEXT_EXT:
            raise ToolError("فقط فایل متنی/کد مجاز است.", DENIED)
        if writing and any(rel.lower() == p or (p.endswith("/") and rel.lower().startswith(p)) for p in PROTECTED):
            raise ToolError("این فایل محافظت‌شده است و کیرا اجازه‌ی تغییرش را ندارد.", DENIED)
        return rel

    def _fetch(self, rel: str) -> tuple[str | None, str | None]:
        data = self._api(f"contents/{urllib.parse.quote(rel)}?ref={BRANCH}")
        if data is None:
            return None, None
        if not isinstance(data, dict) or data.get("encoding") != "base64" or data.get("size", 0) > MAX_FILE_BYTES:
            raise ToolError("این مسیر پوشه است یا فایلش خیلی بزرگ است.")
        return base64.b64decode(data["content"]).decode("utf-8"), data["sha"]

    def read(self, a: dict) -> str:
        rel = self._path(a, False)
        text, _ = self._fetch(rel)
        if text is None:
            raise ToolError("فایل روی گیت‌هاب پیدا نشد (یا توکن به مخزن دسترسی ندارد).")
        start = max(0, int(a.get("start") or 0))
        more = f"\n[ادامه: start={start + PAGE}]" if len(text) > start + PAGE else ""
        return scrub(text[start:start + PAGE]) + more

    def prepare(self, a: dict) -> dict:
        """Validate everything BEFORE the user is asked: path, exact-match edit, secrets, Python syntax."""
        rel = self._path(a, True)
        current, sha = self._fetch(rel)
        old, new = str(a.get("old") or ""), str(a.get("new") or "")
        content = str(a.get("content") or "")
        if old:
            if current is None:
                raise ToolError("فایل روی گیت‌هاب وجود ندارد.")
            current_lf = current.replace("\r\n", "\n")
            if current_lf.count(old) != 1:
                raise ToolError("old باید دقیقاً یک‌بار در فایل باشد.")
            content = current_lf.replace(old, new, 1)
            if "\r\n" in current:
                content = content.replace("\n", "\r\n")
        elif current is not None:
            raise ToolError("برای فایل موجود از old/new استفاده کن؛ content فقط برای فایل تازه است.")
        if not content:
            raise ToolError("old/new یا content لازم است.")
        if MARK in content and MARK not in (current or ""):
            raise ToolError("متن شامل نشانه‌ی پنهان‌شده است؛ کلیدها هرگز نوشته نمی‌شوند.")
        if len(content.encode("utf-8")) > MAX_FILE_BYTES:
            raise ToolError("فایل خیلی بزرگ می‌شود.")
        if rel.endswith(".py"):
            try:
                compile(content.lstrip("﻿"), rel, "exec")
            except SyntaxError as exc:
                raise ToolError(f"خطای نحوی در خط {exc.lineno}: {exc.msg}")
        message = " ".join(str(a.get("message") or f"update {rel}").split())[:120]
        return {"path": rel, "message": message, "content": content, "sha": sha}

    def precheck(self, a: dict) -> dict:
        self.prepare(a)                                    # validate only: the confirmed arguments stay exactly as asked
        return a

    @staticmethod
    def summary(a: dict) -> str:
        change = f"\n- {a['old'][:300]}\n+ {str(a.get('new') or '')[:300]}" if a.get("old") else "\n(فایل تازه)"
        return f"ثبت تغییر روی گیت‌هاب ({REPO}، شاخه {BRANCH}): {a['path']}\n{a['message']}{change}"

    def commit(self, a: dict) -> str:
        a = self.prepare(a)
        body = {"message": f"kira: {a['message']} [skip ci]", "branch": BRANCH,
                "content": base64.b64encode(a["content"].encode("utf-8")).decode("ascii")}
        if a["sha"]:
            body["sha"] = a["sha"]
        data = self._api(f"contents/{urllib.parse.quote(a['path'])}", body)
        if not data:
            raise ToolError("ثبت نشد: توکن دسترسی نوشتن ندارد.")
        return f"ثبت شد: {data['commit']['html_url']}\nبرای اعمال روی برنامه update_kira.bat را اجرا کن."
