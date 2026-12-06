"""Unified tool registry: one place that defines, validates and runs every Kira tool.

Nothing here knows about a model or a Provider. A tool is plain data (name, description, parameters, access level,
handler); the text protocol in protocol.py and the loop in agent.py are the only parts that talk to a model.

Access levels:
  READ       (1)  only reads information; runs when the user asks.
  ACTION     (2)  ordinary, low-risk actions (open an app / file / folder / link); runs when the user asks, inside fixed limits.
  SENSITIVE  (3)  changes or removes something; NEVER runs without the user's explicit confirmation (see agent.py).
"""
from __future__ import annotations

import math
import re
import threading
from decimal import Decimal, InvalidOperation
import time
from dataclasses import dataclass, field
from typing import Any, Callable

from ..request_trace import trace

READ, ACTION, SENSITIVE = 1, 2, 3
MAX_ARGS_SIZE = 2_000_000                       # generic ceiling on argument payload (HNS-071)
LEVEL_NAMES = {READ: "read", ACTION: "action", SENSITIVE: "sensitive"}

OK, ERROR, DENIED, NEEDS_CONFIRM, BAD_ARGS, UNKNOWN = "ok", "error", "denied", "needs_confirmation", "bad_args", "unknown_tool"
DEFAULT_MAX_CHARS = 6000                 # a tool result is cut here so it never swallows a small context window


class ToolError(Exception):
    """A failure whose message is safe and useful to show (it goes to the model and to the user as the REAL reason)."""

    def __init__(self, message: str, status: str = ERROR):
        super().__init__(message)
        self.status = status


@dataclass(frozen=True)
class Param:
    name: str
    type: str = "string"                 # string | integer | number | boolean
    description: str = ""
    required: bool = False
    default: Any = None
    enum: tuple = ()


@dataclass
class Tool:
    name: str
    description: str                     # one short line: it is shown to the model on every tool turn
    handler: Callable[[dict], str]
    params: tuple = ()
    level: int = READ
    categories: tuple = ()               # time | system | apps | files  (the catalog sent to the model is limited to what the request is about)
    confirm_summary: Callable[[dict], str] | None = None     # level 3: what exactly will happen, in plain Persian
    precheck: Callable[[dict], dict] | None = None           # level 3: validate / normalise the arguments BEFORE asking the user
    memo: Callable[[dict, str], str | None] | None = None    # short line worth keeping for follow-ups in this session only
    max_chars: int = DEFAULT_MAX_CHARS
    intent_rx: Any = None                # optional: the user's CURRENT message must match this regex, otherwise the tool refuses to run (explicit-request guard)
    # Declared by Windows-control capabilities; every other tool leaves them empty and sysaccess.AccessManager derives them from `level` / `categories`.
    permission: int = 0                  # sysaccess: READ(1) CONTROL(2) FILE(3) ELEVATED(4) PROTECTED(5); 0 = derive from `level`
    domain: str = ""
    backend: str = ""                    # sysaccess.BACKENDS key of the code that really does the work
    verifies_result: bool = False        # the handler re-reads the real state after changing it
    intent_alt: Any = None               # optional extra way to satisfy intent_rx: callable(normalised user text) -> bool (e.g. 'continue the paused research')
    external: bool = False               # its RESULT is content written by somebody else (web page, document, MCP / agent output)
    always_visible: bool = False          # model can discover this meta/tool-introspection capability in every tool turn

    @property
    def capability_id(self) -> str:
        """Stable non-display ID (HNS-062): never derived from the description or category."""
        return f"kira.{self.name}"

    @property
    def side_effect(self) -> str:
        """HNS-063: read | action | sensitive, from the declared level."""
        return LEVEL_NAMES[self.level]

    @property
    def idempotent(self) -> bool:
        return self.level == READ                    # anything that acts is assumed unsafe to repeat

    @property
    def schema_version(self) -> int:
        return 1

    @property
    def limits(self) -> dict:
        """HNS-063: input/output ceilings and timeout every capability runs under (MCP and plugin tools inherit the same)."""
        return {"max_input": MAX_ARGS_SIZE, "max_output": self.max_chars, "timeout_seconds": 600}

    @property
    def scope(self) -> str:
        return "external" if self.external else ("local_write" if self.level > READ else "local_read")

    def signature(self) -> str:
        parts = [f"{p.name}{'*' if p.required else '?'}: {p.type}" for p in self.params]
        return f"{self.name}({', '.join(parts)})"

    def catalog_line(self) -> str:
        tag = {READ: "", ACTION: " [action]", SENSITIVE: " [needs user confirmation]"}[self.level]
        return f"- {self.signature()} — {self.description}{tag}"

    def json_schema(self) -> dict:
        """OpenAI-style function schema. Not used by the text protocol; kept so a native function-calling adapter can be added later."""
        props = {}
        for p in self.params:
            entry = {"type": p.type, "description": p.description}
            if p.enum:
                entry["enum"] = list(p.enum)
            props[p.name] = entry
        return {"name": self.name, "description": self.description,
                "parameters": {"type": "object", "properties": props,
                               "required": [p.name for p in self.params if p.required],
                               "additionalProperties": False}}


@dataclass
class ToolResult:
    tool: str
    status: str
    text: str                            # exactly what the model sees
    args: dict = field(default_factory=dict)
    level: int = READ
    ms: int = 0
    summary: str = ""                    # level 3 needing confirmation: what will happen
    cached: bool = False

    @property
    def ok(self) -> bool:
        return self.status == OK


_TRUE = {"1", "true", "yes", "y", "on", "بله", "آره"}
_FALSE = {"0", "false", "no", "n", "off", "نه", "خیر"}


def _validate_json_value(value: Any) -> None:
    """Reject values that cannot safely cross a JSON tool boundary."""
    pending = [(value, 0)]
    visited = 0
    while pending:
        current, depth = pending.pop()
        visited += 1
        if visited > 10000:
            raise ValueError("ساختار آرگومان بیش از حد بزرگ است")
        if depth > 32:
            raise ValueError("عمق ساختار آرگومان بیش از حد مجاز است")
        if current is None or isinstance(current, (str, bool, int)):
            continue
        if isinstance(current, float):
            if not math.isfinite(current):
                raise ValueError("مقادیر عددی باید متناهی باشند")
            continue
        if isinstance(current, list):
            pending.extend((item, depth + 1) for item in current)
            continue
        if isinstance(current, dict):
            for key, item in current.items():
                if not isinstance(key, str):
                    raise ValueError("کلیدهای شیء باید متن باشند")
                pending.append((item, depth + 1))
            continue
        raise ValueError("ساختار آرگومان باید JSON معتبر باشد")


def _coerce(param: Param, value: Any) -> Any:
    if value is None:
        raise ValueError("مقدار خالی است")
    if param.type == "string":
        if isinstance(value, (dict, list)):
            raise ValueError("باید متن باشد")
        return str(value).strip()
    if param.type == "array":
        if not isinstance(value, list):
            raise ValueError("باید فهرست باشد")
        _validate_json_value(value)
        return value
    if param.type == "object":
        if not isinstance(value, dict):
            raise ValueError("باید شیء باشد")
        _validate_json_value(value)
        return value
    if param.type == "integer":
        if isinstance(value, bool):
            raise ValueError("باید عدد صحیح باشد")
        raw = str(value).strip()
        if len(raw) > 64:
            raise ValueError("ورودی عددی بیش از حد طولانی است")
        try:
            number = Decimal(raw)
        except (InvalidOperation, ValueError):
            raise ValueError("باید عدد صحیح باشد")
        if not number.is_finite() or number != number.to_integral_value():
            raise ValueError("باید عدد صحیح و متناهی باشد")
        if number < -(2**63) or number > (2**63 - 1):
            raise ValueError("عدد صحیح بیرون از محدوده‌ی ۶۴ بیتی است")
        return int(number)
    if param.type == "number":
        raw = str(value).strip()
        if len(raw) > 128:
            raise ValueError("ورودی عددی بیش از حد طولانی است")
        try:
            number = float(raw)
        except (ValueError, TypeError) as exc:
            raise ValueError("باید عدد باشد") from exc
        if not math.isfinite(number):
            raise ValueError("باید عدد متناهی باشد")
        return number
    if param.type == "boolean":
        if isinstance(value, bool):
            return value
        low = str(value).strip().lower()
        if low in _TRUE:
            return True
        if low in _FALSE:
            return False
        raise ValueError("باید true یا false باشد")
    return value


_SECRET_PATTERNS = [
    re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)", re.S),
    re.compile(r"\bsk-[A-Za-z0-9_\-]{20,}"),
    re.compile(r"\bAIza[0-9A-Za-z_\-]{30,}"),
    re.compile(r"\bgsk_[A-Za-z0-9]{20,}"),
    re.compile(r"\b(?:ghp|gho|ghs|github_pat)_[A-Za-z0-9_]{20,}"),
    re.compile(r"\bxox[baprs]-[A-Za-z0-9\-]{10,}"),
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),
    re.compile(r"\beyJ[A-Za-z0-9_\-]{15,}\.[A-Za-z0-9_\-]{15,}\.[A-Za-z0-9_\-]{10,}"),        # JWT
    re.compile(r"(?i)\b(?:api[_\- ]?key|secret|token|password|passwd)\b\s*[:=]\s*[\"']?[A-Za-z0-9_\-./+=]{12,}"),
]


def redact_secrets(text: str) -> str:
    """Obvious keys / tokens inside a tool result are masked before the model (possibly a cloud one) sees them."""
    for rx in _SECRET_PATTERNS:
        text = rx.sub("[پنهان‌شده: شبیه کلید/رمز]", text)
    return text


def clip(text: str, limit: int) -> str:
    text = str(text or "")
    if len(text) <= limit:
        return text
    return text[:limit].rstrip() + f"\n[... خروجی بعد از {limit} نویسه بریده شد ...]"


class ToolRegistry:
    def __init__(self):
        self._tools: dict[str, Tool] = {}
        self._tools_lock = threading.RLock()   # external tools (MCP) are added from a background thread
        self.execution_guard = None             # optional app-level gate, checked before every tool execution
        from .sysaccess import AccessManager            # lazy: sysaccess imports this module
        self.access = AccessManager(self)             # the ONE permission / confirmation / journal authority (see sysaccess.py)

    @property
    def user_text(self) -> str:
        """The user's latest message (the agent sets it at the start of every turn; it also resets the 'external content seen' flag)."""
        return self.access.user_text

    @user_text.setter
    def user_text(self, value: str):
        self.access.begin_turn(value)

    def register(self, tool: Tool) -> Tool:
        with self._tools_lock:
            if tool.name in self._tools:
                raise ValueError(f"ابزار «{tool.name}» قبلاً ثبت شده است.")
            self._tools[tool.name] = tool
        return tool

    def unregister_where(self, predicate) -> int:
        """Remove every tool for which predicate(tool) is true (used to refresh the tools of an external MCP server). Returns the count."""
        with self._tools_lock:
            gone = [n for n, t in self._tools.items() if predicate(t)]
            for n in gone:
                del self._tools[n]
        return len(gone)

    def get(self, name: str) -> Tool | None:
        with self._tools_lock:
            return self._tools.get(str(name or "").strip())

    def by_capability_id(self, capability_id: str) -> Tool | None:
        prefix, _, name = str(capability_id or "").partition(".")
        return self.get(name) if prefix == "kira" and name else None

    def names(self) -> list[str]:
        with self._tools_lock:
            return list(self._tools)

    def all(self) -> list[Tool]:
        with self._tools_lock:
            return list(self._tools.values())

    def for_categories(self, categories) -> list[Tool]:
        wanted = set(categories or ())
        return [t for t in self.all() if t.always_visible or not wanted or wanted & set(t.categories)]

    def catalog(self, categories=None) -> str:
        return "\n".join(t.catalog_line() for t in self.for_categories(categories))

    def schemas(self, categories=None) -> list[dict]:
        return [t.json_schema() for t in self.for_categories(categories)]

    def for_selected_categories(self, categories) -> list[Tool]:
        """Return selected tools plus explicitly always-visible meta capabilities."""
        wanted = set(categories or ())
        return [tool for tool in self.all() if tool.always_visible or wanted.intersection(tool.categories)]

    def catalog_for_selected_categories(self, categories) -> str:
        """Build a model catalog without treating an empty selection as permission to expose everything."""
        return "\n".join(tool.catalog_line() for tool in self.for_selected_categories(categories))

    def schemas_for_selected_categories(self, categories) -> list[dict]:
        """Build native function schemas for the selected request topics only."""
        return [tool.json_schema() for tool in self.for_selected_categories(categories)]

    # ---- validation ----
    def clean_args(self, tool: Tool, args: Any) -> dict:
        if args is None:
            args = {}
        if not isinstance(args, dict):
            raise ToolError("آرگومان‌های ابزار باید یک شیء JSON باشند.", BAD_ARGS)
        if len(args) > 64 or sum(len(v) for v in args.values() if isinstance(v, (str, bytes, list, dict))) > MAX_ARGS_SIZE:
            raise ToolError("آرگومان‌های ابزار از سقف مجاز بزرگ‌ترند؛ اجرا نشد.", BAD_ARGS)
        known = {p.name: p for p in tool.params}
        internal_keys = {"_kse_head", "_kse_digest"} if tool.name.startswith("kira_github_") and tool.precheck else set()
        unknown = [str(key) for key in args if key not in known and key not in internal_keys]
        if unknown:
            shown = ", ".join(unknown[:5])
            suffix = "، ..." if len(unknown) > 5 else ""
            raise ToolError(f"پارامتر ناشناخته برای ابزار «{tool.name}»: {shown}{suffix}. فقط پارامترهای تعریف‌شده پذیرفته می‌شوند.", BAD_ARGS)
        out: dict[str, Any] = {}
        for key, value in args.items():
            if key in internal_keys:
                if not isinstance(value, str) or len(value) > 128:
                    raise ToolError("شناسهٔ تأیید داخلی معتبر نیست.", BAD_ARGS)
                out[key] = value
                continue
            param = known[key]
            if value is None or (isinstance(value, str) and not value.strip() and param.type != "string"):
                continue
            try:
                out[key] = _coerce(param, value)
            except (ValueError, TypeError) as exc:
                raise ToolError(f"آرگومان «{key}» درست نیست: {exc}.", BAD_ARGS) from exc
            if param.enum and out[key] not in param.enum:
                raise ToolError(f"آرگومان «{key}» باید یکی از این‌ها باشد: {', '.join(map(str, param.enum))}.", BAD_ARGS)
        missing = [p.name for p in tool.params if p.required and (p.name not in out or out[p.name] == "")]
        if missing:
            raise ToolError("آرگومان‌های لازم ارسال نشده: " + "، ".join(missing), BAD_ARGS)
        for p in tool.params:
            if p.name not in out and p.default is not None:
                out[p.name] = p.default
        return out

    # ---- execution ----
    def execute(self, name: str, args: Any, confirmed: bool = False) -> ToolResult:
        """Run one tool through the central access manager: arguments -> permission / confirmation / explicit-request gate -> handler -> journal."""
        started = time.monotonic()
        tool = self.get(name)
        if tool is None:
            return ToolResult(str(name), UNKNOWN, f"ابزاری به نام «{name}» وجود ندارد. ابزارهای معتبر: {', '.join(self._tools)}.")
        acc = self.access
        pol = acc.policy_for(tool)
        why = [""]

        def done(status, text, a=None, summary=""):
            res = ToolResult(tool.name, status, clip(redact_secrets(text), tool.max_chars), a if a is not None else {}, tool.level,
                             int((time.monotonic() - started) * 1000), summary)
            acc.record(tool, pol, res, confirmed, why[0])
            trace("tool_result", tool=tool.name, status=status, ms=res.ms, confirmed=bool(confirmed), gate=why[0])
            return res

        try:
            if self.execution_guard is not None:
                blocked_reason = self.execution_guard(tool)
                if blocked_reason:
                    return done(DENIED, str(blocked_reason), args if isinstance(args, dict) else {})
            clean = self.clean_args(tool, args)
            why[0] = acc.confirmation_reason(tool, pol)
            if why[0]:
                granted = bool(confirmed) and (acc.consume_grant(tool.name, clean) or not acc.require_grants)      # the grant is bound to exactly these arguments
                if tool.precheck and (pol.always_confirm or granted):
                    clean = tool.precheck(clean)                  # a denied / missing target is reported now, not after a question
                if not granted:
                    what = tool.confirm_summary(clean) if tool.confirm_summary else f"اجرای «{tool.name}»"
                    if why[0] == "elevated":
                        what = "[نیازمند دسترسی Administrator؛ ویندوز فقط برای همین عملیات UAC می‌پرسد] " + what
                    elif why[0] == "tainted":
                        what = "[محتوای خارجی (وب/فایل/ابزار بیرونی) در این پیام خوانده شده؛ کاربر باید خودش تأیید کند] " + what
                    note = "؛ تأیید قبلی با این پارامترها معتبر نبود" if confirmed else ""
                    return done(NEEDS_CONFIRM, "این عملیات هنوز اجرا نشده؛ منتظر تأیید صریح کاربر است" + note + ": " + what, clean, what)
            elif not acc.check_intent(tool, pol):
                return done(DENIED, f"«{tool.name}» فقط در پاسخ به درخواست صریح کاربر در همین پیام اجرا می‌شود و چیزی تغییر نکرد. اگر کاربر واقعاً این را خواسته، از او بخواه صریح‌تر بنویسد.", clean)
            text = tool.handler(clean)
            return done(OK, str(text if text is not None else "انجام شد."), clean)
        except ToolError as exc:
            return done(exc.status, str(exc), args if isinstance(args, dict) else {})
        except PermissionError as exc:
            return done(DENIED, f"ویندوز اجازه‌ی این کار را نداد: {exc}", args if isinstance(args, dict) else {})
        except FileNotFoundError as exc:
            return done(ERROR, f"پیدا نشد: {exc}", args if isinstance(args, dict) else {})
        except OSError as exc:
            return done(ERROR, f"خطای سیستم‌عامل: {exc}", args if isinstance(args, dict) else {})
        except Exception as exc:                                    # noqa: BLE001 - a tool may never crash the chat; the REAL error goes back
            return done(ERROR, f"خطای پیش‌بینی‌نشده در ابزار: {type(exc).__name__}: {exc}", args if isinstance(args, dict) else {})
