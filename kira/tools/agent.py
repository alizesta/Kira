"""ToolAgent: connects the tool registry to the Hybrid Brain.

One user turn =  request -> (tool needed?) -> model writes a tool block -> tool runs -> REAL result goes back to the model ->
final natural answer.  The loop talks to the router only through HybridRouter.chat_stream, so every Provider / Route / Failover
behaves exactly as before; the chat history is never touched by intermediate tool messages (only the final answer is saved by the
caller as usual).

Safety rules enforced here, in code (not by trusting the model):
  * the model never runs a level-3 tool: it only gets "needs_confirmation"; the user's own next message ("تأیید") runs the exact
    arguments that were stored, once, within 5 minutes;
  * an identical call in the same user turn is answered from its first result and never executed twice;
  * a tool call cut off by a broken connection is never executed;
  * if the model fails after tools already ran, the user still gets the real tool results.
"""
from __future__ import annotations

from ..harness.activity import ActivityLog
from ..harness.contracts.result import outcome_of

import json
import logging
import re
import threading
import time
from collections import deque
from contextlib import contextmanager, nullcontext
from contextvars import ContextVar
from dataclasses import dataclass, field, replace

from . import protocol
from .cancellation import cancellation_scope
from .autonomy import AutonomyMixin
from .access import PathPolicy
from .builtin import build_registry
from ..harness import adapters_chat as harness_bridge
from ..harness.contracts.run import RunStatus
from ..harness.dispatcher import Dispatcher
from ..harness.plan_profile import run_planned_turn, verified_executor
from ..harness.verifiers import file_verifiers
from ..harness.store import make_pending_store
from .registry import ToolResult, NEEDS_CONFIRM, BAD_ARGS, DENIED, OK, ACTION, LEVEL_NAMES, clip
from . import fast_commands
from ..webintel.session import CANCEL as WEB_CANCEL

_LOGGER = logging.getLogger(__name__)

CONFIRM_TTL = 300                 # seconds a pending confirmation stays valid
MEMO_TTL = 1800                   # seconds a "recent tool result" note stays in the prompt (session only, never saved)
MEMO_MAX_CHARS = 900
RESTORE_FAILED = "This approval cannot safely resume after restart. Please submit the request again; nothing was executed."
TOOL_LABELS = {
    "get_datetime": "خواندن ساعت سیستم", "get_system_info": "خواندن مشخصات سیستم", "get_resource_usage": "خواندن مصرف منابع",
    "get_disks": "خواندن فضای درایوها", "get_network_info": "بررسی شبکه و اینترنت", "list_running_apps": "فهرست برنامه‌های باز",
    "get_active_window": "خواندن پنجره‌ی فعال", "find_app": "جست‌وجوی برنامه", "list_allowed_folders": "پوشه‌های مجاز",
    "search_files": "جست‌وجوی فایل", "list_folder": "فهرست پوشه", "file_info": "اطلاعات فایل", "read_file": "خواندن فایل",
    "open_app": "باز کردن برنامه", "open_path": "باز کردن فایل/پوشه", "open_url": "باز کردن لینک",
    "bluetooth_status": "بررسی وضعیت بلوتوث", "bluetooth_on": "روشن کردن بلوتوث", "bluetooth_off": "خاموش کردن بلوتوث", "windows_control_info": "فهرست کامل توانایی‌ها و ابزارهای کیرا",
    "make_folder": "ساخت پوشه", "create_file": "ساخت فایل", "append_text": "افزودن متن به فایل", "copy_item": "کپی فایل/پوشه", "rename_item": "تغییر نام",
    "write_file": "جایگزینی محتوای فایل (نیازمند تأیید)", "delete_folder": "حذف پوشه (نیازمند تأیید)", "batch_files": "عملیات گروهی روی فایل‌ها (نیازمند تأیید)",
    "organise_folder": "مرتب‌سازی پوشه (نیازمند تأیید)", "undo_file_operation": "برگرداندن آخرین عملیات فایل (نیازمند تأیید)",
    "delete_file": "حذف فایل (نیازمند تأیید)", "move_file": "انتقال فایل (نیازمند تأیید)",
    "agent_ask": "سپردن کار به ایجنت (نیازمند تأیید)", "agent_status": "وضعیت کار ایجنت", "agent_answer": "ارسال جواب کاربر به ایجنت",
    "window_list": "فهرست پنجره‌ها", "window_active": "پنجره‌ی فعال", "window_focus": "آوردن پنجره به جلو", "window_close": "بستن برنامه", "window_terminate": "توقف اجباری برنامه (نیازمند تأیید)", "window_set_state": "تغییر اندازه‌ی پنجره",
    "screen_look": "بررسی آخرین وضعیت قابل مشاهدهٔ دسکتاپ",
    "type_text": "تایپ متن", "press_keys": "زدن کلید", "clipboard_set": "قرار دادن متن در کلیپ‌بورد", "clipboard_get": "خواندن کلیپ‌بورد (نیازمند تأیید)",
    "ui_list_controls": "فهرست کنترل‌های پنجره", "ui_click": "کلیک روی کنترل", "ui_click_confirmed": "کلیک روی کنترل حساس (نیازمند تأیید)",
    "ui_set_text": "پر کردن فیلد متنی", "mouse_click": "کلیک روی نقطه (نیازمند تأیید)",
    "agent_stop": "توقف کار ایجنت", "agent_health": "بررسی ایجنت", "mcp_info": "وضعیت سرورهای MCP",
    "web_search": "جست‌وجوی وب", "web_read": "خواندن صفحه‌ی وب", "web_research": "تحقیق چندمنبعی در وب", "web_research_status": "وضعیت تحقیق وب",
    "get_weather": "دریافت آب‌وهوا و پیش‌بینی",
}
_NORM = str.maketrans({"ي": "ی", "ك": "ک", "\u200c": " ", "\u200f": " "})
# A confirmation is ONLY a bare "yes" (optionally with polite filler). A message that names an operation ("حذفش کن", "delete it", "فایل دیگه رو پاک کن")
# is a NEW request, never a confirmation of the pending one: the pending question is dropped and the new message is handled normally.
_CONFIRM_CORE = ("تایید می کنم", "تأیید می کنم", "تاییدش می کنم", "تایید", "تأیید", "تاییده", "تأییده", "بله", "بلی", "آره", "اره", "اوکی", "باشه", "درسته", "انجام بده",
                 "انجامش بده", "انجام بدید", "ok", "okay", "yes", "yep", "yeah", "confirm", "confirmed", "sure", "go ahead", "do it")
_CONFIRM_FILLER = ("لطفا", "لطفاً", "ممنون", "مرسی", "همین", "همینو", "همین رو", "خب", "خوب", "دیگه", "هم", "please", "thanks", "thank you", "then", "now")
_CORE_RX = re.compile(r"(?<![\w])(?:" + "|".join(re.escape(w) for w in sorted(_CONFIRM_CORE, key=len, reverse=True)) + r")(?![\w])")
_FILLER_RX = re.compile(r"(?<![\w])(?:" + "|".join(re.escape(w) for w in sorted(_CONFIRM_FILLER, key=len, reverse=True)) + r")(?![\w])")


def is_bare_confirmation(t: str) -> bool:
    """True only for a message that consists of nothing but confirmation words (already lower-cased / normalised, punctuation stripped)."""
    if not _CORE_RX.search(t):
        return False
    rest = _FILLER_RX.sub(" ", _CORE_RX.sub(" ", t))
    return not re.sub(r"[\s.!؟?،,؛;:~\-]+", "", rest)


CANCEL_RX = re.compile(r"(?:\bنه\b|نکن|لغو|کنسل|منصرف|بیخیال|بی\s*خیال|نخیر|\bno\b|cancel|don'?t|stop|never\s*mind)", re.I)

_ACCESS_DENIAL_RX = re.compile(
    r"(?:دسترسی.{0,40}ندارم|ندارم.{0,40}دسترسی|ابزار.{0,35}(?:ندارم|در اختیارم نیست|موجود نیست)|قابلیت.{0,35}(?:ندارم|در اختیارم نیست)|"
    r"هیچ.{0,45}(?:ابزار|مرحله|قابلیت).{0,80}(?:تعریف|ثبت|موجود|فراهم|ارائه).{0,24}(?:نشده|نشد|نیست|وجود ندارد)|"
    r"(?:دست|اختیار).{0,25}(?:من|ما|تو).{0,25}(?:نیست|ندارم|نداریم)|"
    r"نمی.?توانم.{0,45}(?:دسترسی|کنترل|باز|اجرا|کلیک|تایپ)|"
    r"(?:don't have access|do not have access|cannot access|can't access|unable to access|"
    r"not available to me|don't have the ability|cannot control|can't control))",
    re.I,
)


@dataclass
class ToolPlan:
    categories: set
    strong: bool = False              # the request clearly concerns this PC: automatic web search is skipped for it
    complex: bool = False             # looks multi-step (or a task is being continued): goes through the planner (autonomy.py)
    resume: bool = False              # continue / answer an unfinished task instead of planning a new one
    reasons: tuple = ()
    web: bool = False                 # the request is a web research / page reading request (the tool route handles it, the old one-shot auto search is skipped)
    session_id: str = ""               # bind plans to the character whose request created them
    fast_call: dict | None = None       # deterministic allow-listed command; still executed via ToolRegistry
    direct: bool = False                # single-call bridge: native tools from the first call, no triage/planner round trips
    index_only: bool = False            # cheap triage round: the model sees only a short capability index and either answers or asks for the PC (escalates)
    schema_categories: set | None = None  # model-visible tool scope; independent from the full security/availability categories


@dataclass
class _ToolTurnState:
    session_id: str = ""
    turn_id: int = 0
    turn_cache: dict[str, ToolResult] = field(default_factory=dict)
    memos: deque = field(default_factory=lambda: deque(maxlen=6))
    last_categories: set = field(default_factory=set)
    last_used_turn: int = -99
    last_results: list[ToolResult] = field(default_factory=list)
    cancel: threading.Event = field(default_factory=threading.Event)


@dataclass
class Pending:
    tool: str
    args: dict
    summary: str
    created: float = field(default_factory=time.time)
    step_id: int | None = None        # the step of a task this confirmation belongs to (autonomy.py)
    plan_id: str = ""
    session_id: str = ""
    restored: bool = False           # approval survived a restart: it continues only through its persisted Run checkpoint (HNS-036)
    run_id: str = ""                 # the durable Run this restored approval belongs to


class ToolAgent(AutonomyMixin):
    def __init__(self, settings: dict, data_dir=None, program_root=None):
        self.settings = settings
        self.policy = PathPolicy(settings, data_dir, program_root)
        self.registry = build_registry(self.policy)
        self._competitive_safe_mode = False
        self.registry.execution_guard = self._game_mode_execution_guard
        self.registry.access.require_grants = True           # production: a confirmed execution needs a grant made from the user's own confirmation message
        # Optional Windows discovery and MCP integrations are activated only for matching requests.
        self._app_catalog_warmup_started = False
        self._app_catalog_warmup_lock = threading.Lock()
        self.mcp = None
        self._mcp_attempted = False
        self._mcp_lock = threading.Lock()
        self._init_session_turn_states()
        self._pending_by_session: dict[str, Pending] = {}
        self._pending_new_sessions: set[str] = set()
        self._harness_paused: dict = {}
        self.activity = ActivityLog()
        self._restore_harness_pending(data_dir)
        self._init_autonomy(data_dir, runs=getattr(self._harness_store, "runs", None))   # task state lives in the RunStore

    def set_desktop_context_provider(self, provider):
        """Inject the UI-owned, privacy-filtered local desktop summary into screen_look."""
        if provider is not None and not callable(provider):
            raise TypeError("desktop context provider must be callable or None")
        self.registry.desktop_context_provider = provider

    def _ensure_app_catalog_warmup(self):
        """Warm Windows app indexes only when a request actually uses app tools."""
        with self._app_catalog_warmup_lock:
            if self._app_catalog_warmup_started:
                return
            self._app_catalog_warmup_started = True
        try:
            from . import appcatalog
            appcatalog.start_background_warmup()
        except Exception:                                      # noqa: BLE001 - optional capability
            _LOGGER.exception("App catalog warm-up could not be scheduled")

    def _ensure_mcp(self):
        """Load optional MCP/independent-agent integrations only for explicit MCP requests."""
        with self._mcp_lock:
            if self._mcp_attempted:
                return self.mcp
            self._mcp_attempted = True
            try:
                from .. import mcp as _mcp
                self.mcp = _mcp.install(
                    self.registry, self.policy.data_dir, lambda: self.settings
                )
            except Exception:                                 # noqa: BLE001 - MCP is optional
                _LOGGER.exception("Optional MCP integration could not be imported or initialized")
                self.mcp = None
            return self.mcp

    def _init_session_turn_states(self):
        """Create isolated ToolAgent request state while keeping one shared tool catalogue."""
        self._session_states: dict[str, _ToolTurnState] = {}
        self._fallback_turn_state = _ToolTurnState()
        self._session_states_lock = threading.RLock()
        self._active_turn_state = ContextVar(
            f"toolagent_turn_state_{id(self)}", default=None
        )
        self._active_schema_scope = ContextVar(
            f"toolagent_schema_scope_{id(self)}", default=None
        )
        self._runtime_lock = threading.RLock()
        self._running_sessions: set[str] = set()
        self._active_web_sessions: set[str] = set()
        # WebIntel's current research store and cancellation signal are still
        # process-wide. Serialize its long-running tool calls so two characters
        # cannot overwrite one another's active research at the same time.
        self._web_research_lock = threading.Lock()

    def _state_for(self, session_id: str | None = None) -> _ToolTurnState:
        owner = str(session_id or "")
        if not owner:
            return self._fallback_turn_state
        with self._session_states_lock:
            return self._session_states.setdefault(owner, _ToolTurnState(session_id=owner))

    def _current_turn_state(self) -> _ToolTurnState:
        state = self._active_turn_state.get()
        return state if state is not None else self._fallback_turn_state

    @contextmanager
    def _use_session(self, session_id: str):
        """Apply the same character scope to ToolAgent bookkeeping and system-access policy."""
        owner = str(session_id or "")
        state = self._state_for(owner)
        token = self._active_turn_state.set(state)
        try:
            with self.registry.access.use_session(owner):
                yield state
        finally:
            self._active_turn_state.reset(token)

    @property
    def _turn_session_id(self) -> str:
        return self._current_turn_state().session_id

    @property
    def _turn_id(self) -> int:
        return self._current_turn_state().turn_id

    @_turn_id.setter
    def _turn_id(self, value: int) -> None:
        self._current_turn_state().turn_id = int(value)

    @property
    def _turn_cache(self) -> dict[str, ToolResult]:
        return self._current_turn_state().turn_cache

    @_turn_cache.setter
    def _turn_cache(self, value: dict[str, ToolResult]) -> None:
        self._current_turn_state().turn_cache = value

    @property
    def _memos(self) -> deque:
        return self._current_turn_state().memos

    @_memos.setter
    def _memos(self, value: deque) -> None:
        self._current_turn_state().memos = value

    @property
    def _last_cats(self) -> set:
        return self._current_turn_state().last_categories

    @_last_cats.setter
    def _last_cats(self, value: set) -> None:
        self._current_turn_state().last_categories = set(value)

    @property
    def _last_used_turn(self) -> int:
        return self._current_turn_state().last_used_turn

    @_last_used_turn.setter
    def _last_used_turn(self, value: int) -> None:
        self._current_turn_state().last_used_turn = int(value)

    @property
    def last_results(self) -> list[ToolResult]:
        return self._current_turn_state().last_results

    @last_results.setter
    def last_results(self, value: list[ToolResult]) -> None:
        self._current_turn_state().last_results = list(value)

    @property
    def _cancel(self) -> threading.Event:
        return self._current_turn_state().cancel

    # ------------------------------------------------------------ game-mode permission boundary
    def set_competitive_safe_mode(self, enabled: bool):
        """Track the gameplay profile without disabling ordinary local tools or observations."""
        self._competitive_safe_mode = bool(enabled)

    def _game_mode_execution_guard(self, tool):
        """The ONE app-level gate for tool execution (ToolRegistry.execution_guard). It must hold on every path,
        including AutoAgent tools and direct shell / file access: fail closed, never bypassed."""
        if self.mode() == "off":
            return ("ابزارها خاموش است (tools_mode = off)؛ هیچ ابزاری اجرا نمی‌شود. "
                    "برای اجرای ابزار، حالت ابزارها را در تنظیمات از Off خارج کن.")
        scope_context = getattr(self, "_active_schema_scope", None)
        visible = scope_context.get() if scope_context is not None else None
        if visible is not None and not set(getattr(tool, "categories", ()) or ()).intersection(visible):
            return ("این ابزار در دامنه‌ی قابلیت‌های ارائه‌شده برای درخواست فعلی نبود؛ "
                    "هیچ عملیاتی اجرا نشد. درخواست را با موضوع دقیق‌تر دوباره مطرح کن.")
        return None

    # ------------------------------------------------------------ settings
    def set_settings(self, settings: dict):
        self.settings = settings
        self.policy.settings = settings

    def mode(self) -> str:
        m = str(self.settings.get("tools_mode", "auto")).lower()
        return m if m in ("auto", "always", "off") else "auto"

    def enabled(self) -> bool:
        return self.mode() != "off"

    def max_rounds(self) -> int:
        try:
            return max(1, min(int(self.settings.get("tools_max_rounds", 4)), 6))
        except (TypeError, ValueError):
            return 4

    # ------------------------------------------------------------ planning (cheap, deterministic, no model call)
    def begin_turn(self, session_id: str | None = None):
        """Reset only the request state belonging to the character receiving a new turn."""
        owner = self._current_turn_state().session_id if session_id is None else str(session_id or "")
        with self._use_session(owner):
            self._turn_id += 1
            self._turn_cache.clear()
            self._pending_new_sessions.discard(owner)
            self.last_results = []
            self._cancel.clear()
            self._turn_reset()
            WEB_CANCEL.clear_session(owner)

    def plan(self, text: str, *, session_id: str | None = None) -> ToolPlan | None:
        """Plan inside the owning Session so user intent and follow-up state cannot leak across characters."""
        owner = self._current_turn_state().session_id if session_id is None else str(session_id or "")
        with self._use_session(owner):
            self.registry.user_text = str(text or "")
            if self.mode() == "off":
                return None
            # No keyword/category matcher may activate a tool or bypass Gemini.
            # In auto mode the model first sees a compact local capability index;
            # it must explicitly escalate through the tool protocol before schemas
            # are exposed and any operation can execute.
            plan = self.decide(text, self._plan_simple(text))
            if plan is not None:
                plan.web = False
                plan.fast_call = None
                plan.session_id = owner
                # Explicit Kira-log reads are deterministic, read-only and safe to
                # dispatch without asking the model to rediscover an existing tool.
                # Other diagnostic questions expose self-diagnostic schemas on the
                # first model round so the model can query real evidence.
                log_call = fast_commands.parse_log_request(text) if not plan.resume else None
                if not plan.resume and "selfdiag" in protocol.detect_categories(text):
                    plan.index_only = False
                    plan.schema_categories = {"selfdiag"}
                    plan.complex = False
                if log_call:
                    plan.categories = {"selfdiag"}
                    plan.schema_categories = {"selfdiag"}
                    plan.index_only = False
                    plan.complex = False
                    plan.fast_call = log_call
            if plan is not None and plan.categories & {"mcp", "agents"}:
                self._ensure_mcp()
            return plan

    def _web_resume(self, text: str) -> bool:
        """A short 'continue' while a web research is paused."""
        ctx = getattr(self.registry, "web_context", None)
        cur = ctx.store.current() if ctx else None
        return bool(cur is not None and cur.status == "paused" and len(str(text).split()) <= 6 and re.search(r"ادامه|بده|بزن|continue|resume", str(text), re.I))

    def _plan_simple(self, text: str) -> ToolPlan | None:
        mode = self.mode()
        if mode == "off":
            return None
        if mode == "always":
            all_categories = set(protocol.ALL_CATEGORIES)
            return ToolPlan(
                all_categories,
                protocol.is_strong(text),
                schema_categories=set(all_categories),
            )
        # Keep the first pass small and category-neutral. The model sees the
        # compact inventory on every ordinary turn and decides whether to ask
        # for the full schemas; no message keyword selects web, desktop or files.
        cats = set(protocol.ALL_CATEGORIES) - {"mcp", "agents"}
        return ToolPlan(
            cats,
            protocol.is_strong(text),
            index_only=True,
            schema_categories=set(),
        )

    def temperature(self, temperature: float) -> float:
        return min(float(temperature), 0.4)                  # tool blocks and exact facts do not need a high temperature

    @staticmethod
    def _schema_categories(plan: ToolPlan) -> set:
        """Return the intentionally exposed tool categories, never the wider execution allow-list."""
        selected = getattr(plan, "schema_categories", None)
        return set(plan.categories or ()) if selected is None else set(selected)

    def native_block(self, plan: ToolPlan) -> str:
        """Short behaviour prompt; the native tool schemas are limited to the selected request topics."""
        visible = self._schema_categories(plan)
        extra = []
        if getattr(plan, "web", False) and "web" in visible:
            extra.append(protocol.WEB_RULES)
        if "desktop" in visible:
            extra.append(protocol.DESKTOP_RULES)
        if visible & {"mcp", "agents"}:
            extra.append(protocol.MCP_RULES)
        if visible:
            extra.append(
                "Use the supplied functions for this request. If another capability may exist but is not listed, call the always-available windows_control_info inventory; the system will then expose the full local tool catalog. "
                "Never invent tool names or claim a capability is missing without checking the live inventory."
            )
        return protocol.build_native_block(self._memo_block(), "\n\n".join(extra))

    def tools_block(self, plan: ToolPlan, last_round: bool = False) -> str:
        if last_round:
            return protocol.build_block("", last_round=True)
        if getattr(plan, "index_only", False):
            # The compact index intentionally names every local capability but sends no argument schemas.
            return protocol.build_index_block(self.registry.for_categories(plan.categories), self._memo_block())
        visible = self._schema_categories(plan)
        extra = ""
        if "web" in visible:
            extra = protocol.WEB_RULES
            ctx = getattr(self.registry, "web_context", None)
            cur = ctx.store.current() if ctx else None
            if cur is not None and cur.status == "paused" and cur.subtopics:
                extra += f"\nA paused research exists: «{cur.topic}» ({len(cur.done_subtopics)}/{len(cur.subtopics)} sub-topics done). If the user wants it continued, call web_research with resume=true."
        if "desktop" in visible:
            extra = (extra + "\n\n" if extra else "") + protocol.DESKTOP_RULES
        if visible & {"mcp", "agents"}:
            extra = (extra + "\n\n" if extra else "") + protocol.MCP_RULES
        if visible:
            extra = (extra + "\n\n" if extra else "") + (
                "The tools listed for this request are the initial selection, not the complete inventory. If the requested workflow needs "
                "a capability that is not listed, call windows_control_info to inspect the live registry; the system will expose the full local catalog. "
                "Only ask a clarifying question if the inventory still shows no suitable capability or required user information is missing."
            )
        catalog = self.registry.catalog_for_selected_categories(visible)
        return protocol.build_block(catalog, self._memo_block(), extra=extra)

    # ------------------------------------------------------------ session-only notes
    def _memo_block(self) -> str:
        now = time.time()
        while self._memos and now - self._memos[0][0] > MEMO_TTL:
            self._memos.popleft()
        if not self._memos:
            return ""
        lines, used = [], 0
        for ts, text in reversed(self._memos):
            line = f"- [{time.strftime('%H:%M', time.localtime(ts))}] {text}"
            if used + len(line) > MEMO_MAX_CHARS:
                break
            lines.append(line)
            used += len(line)
        return ("RECENT PC TOOL RESULTS (temporary notes from this session only; they may be outdated; they are NOT long-term memory; "
                "re-run the tool if freshness matters):\n" + "\n".join(reversed(lines)))

    def _memoize(self, res: ToolResult):
        tool = self.registry.get(res.tool)
        if tool and tool.memo and res.ok:
            try:
                line = tool.memo(res.args, res.text)
            except Exception:                                # noqa: BLE001 - memoization must not fail a completed tool operation
                _LOGGER.debug("Could not create a recent-result memo for tool %s", res.tool, exc_info=True)
                line = None
            if line:
                self._memos.append((time.time(), line[:300]))

    def release_session(self, session_id: str) -> bool:
        """Release ephemeral ToolAgent state after the character's Chat workers have drained.

        Durable TaskStore and WebIntel JSON state are retained for a later reopen;
        pending one-shot confirmations and in-memory results are deliberately discarded.
        """
        owner = str(session_id or "")
        if not owner:
            return False
        self.request_cancel(owner)
        with self._runtime_lock:
            if owner in self._running_sessions or owner in self._active_web_sessions:
                return False
        self._pending_by_session.pop(owner, None)
        self._pending_new_sessions.discard(owner)
        getattr(self, "_harness_paused", {}).pop(owner, None)
        if getattr(self, "_harness_store", None):
            self._harness_store.forget(owner)                   # a discarded approval must not come back after a restart
        self._resume_sessions.discard(owner)
        self._pause_requests.discard(owner)
        self._cancel_plan_requests.discard(owner)
        self._running_plan_sessions.discard(owner)
        self._turn_plan_ids.pop(owner, None)
        cache = getattr(self, "_ctx_cache", None)
        if cache is not None:
            for key in {(k[0], k[1]) for k in list(cache._d)}:
                if key[1] == owner:
                    cache.clear_session(*key)
        with self._session_states_lock:
            self._session_states.pop(owner, None)
        self.registry.access.release_session(owner)
        WEB_CANCEL.release_session(owner)
        ctx = getattr(self.registry, "web_context", None)
        store = getattr(ctx, "store", None) if ctx is not None else None
        release_store = getattr(store, "release_session", None)
        if callable(release_store):
            release_store(owner)
        return True

    def clear_session(self, session_id: str | None = None):
        """Clear per-character tool notes, confirmations and task history."""
        if session_id is None:
            self.clear_tasks()
            with self._session_states_lock:
                states = [self._fallback_turn_state, *self._session_states.values()]
            for state in states:
                state.memos.clear()
                state.turn_cache.clear()
                state.last_results.clear()
                state.cancel.set()
            self._pending_by_session.clear()
            self._pending_new_sessions.clear()
            self.registry.access.revoke_grants()
            WEB_CANCEL.cancel_all()
            ctx = getattr(self.registry, "web_context", None)
            if ctx is not None:
                clear_all = getattr(ctx.store, "clear_all", None)
                (clear_all if callable(clear_all) else ctx.store.clear)()
            return

        owner = str(session_id)
        self.clear_tasks(owner)
        with self._use_session(owner):
            self._cancel.set()
            self._memos.clear()
            self._turn_cache.clear()
            self._last_cats = set()
            self._last_used_turn = -99
            self.last_results = []
            self._pending_by_session.pop(owner, None)
            self._pending_new_sessions.discard(owner)
            self.registry.access.begin_turn("")
            self.registry.access.revoke_grants(owner)
            WEB_CANCEL.cancel_session(owner)
            ctx = getattr(self.registry, "web_context", None)
            if ctx is not None:
                ctx.store.clear()

    # ------------------------------------------------------------ confirmation of level-3 tools
    def has_pending(self, session_id: str | None = None) -> bool:
        owner = self._turn_session_id if session_id is None else str(session_id)
        pending = self._pending_by_session.get(owner)
        return pending is not None and time.time() - pending.created <= CONFIRM_TTL

    def has_new_pending_confirmation(self, session_id: str | None = None) -> bool:
        owner = self._turn_session_id if session_id is None else str(session_id)
        return owner in self._pending_new_sessions

    def handle_confirmation_reply(self, text: str, *, session_id: str | None = None):
        """Resolve a confirmation using only the intent/grant state of its owning Session."""
        owner = self._current_turn_state().session_id if session_id is None else str(session_id or "")
        with self._use_session(owner):
            return self._resolve_confirmation_reply(text, owner)

    def _answer_restored(self, pending: Pending, approved: bool) -> str:
        """Answer an approval that survived a restart inside its own persisted Run (HNS-036).

        The Run is rebuilt only if its checkpoint, ticket and policy version are intact; the one approved action then runs
        (or is refused) and the Run ends. Anything else fails closed: nothing is executed."""
        store = getattr(self, "_harness_store", None)
        runs = getattr(store, "runs", None)
        try:
            state = None
            if runs is not None and pending.run_id:
                runtime = harness_bridge.create_runtime(
                    None,
                    harness_bridge._Capabilities(self),
                    max_turns=1,
                    verifiers=file_verifiers(getattr(self, "policy", None)),
                    store=runs,
                )
                state = runtime.restore(pending.run_id)
            if state is None:
                return RESTORE_FAILED
            runtime.resume(state, approved, finish=True)
            if state.run.status == RunStatus.COMPLETED:
                return state.output or RESTORE_FAILED
            if state.run.status == RunStatus.PAUSED:
                return "This action asks for approval again, so nothing further was run. Please submit the request again."
            return f"❌ {state.error or 'the action did not complete'}"
        except Exception:                                          # noqa: BLE001 - a restored approval never runs half-way
            _LOGGER.exception("Restored approval could not be answered")
            return RESTORE_FAILED
        finally:
            if store:
                store.forget(pending.session_id)                  # the approval is consumed or dropped, never kept

    def _resolve_confirmation_reply(self, text: str, owner: str):
        pending = self._pending_by_session.get(owner)
        if pending is None:
            return None
        store = getattr(self, "_harness_store", None)
        paused = getattr(self, "_harness_paused", {}).get(owner)
        in_memory_paused = bool(paused and paused[0] is pending)

        # The Rust Engine owns take_pending() for an in-memory paused Run. Do not remove its
        # durable ticket before resume/cancel; legacy and restored paths retain their own cleanup.
        if store and not pending.restored and not in_memory_paused:
            store.forget(owner)

        if time.time() - pending.created > CONFIRM_TTL:
            if in_memory_paused:
                self._cancel_paused_runs(owner)
            else:
                self._pending_by_session.pop(owner, None)
                self._pending_new_sessions.discard(owner)
                if pending.restored:
                    self._answer_restored(pending, False)
            return None

        normalized = re.sub(
            r"\s+", " ", str(text or "").lower().translate(_NORM)
        ).strip(" .!؟?،,")
        words = len(normalized.split())
        if normalized and words <= 8 and CANCEL_RX.search(normalized):
            if in_memory_paused:
                self._cancel_paused_runs(owner)
            else:
                self._pending_by_session.pop(owner, None)
                self._pending_new_sessions.discard(owner)
                if pending.restored:
                    self._answer_restored(pending, False)
            return "باشه، لغو شد. هیچ تغییری ندادم." + self._after_confirm(pending, None, False)

        if normalized and words <= 8 and is_bare_confirmation(normalized):
            self._pending_by_session.pop(owner, None)
            self._pending_new_sessions.discard(owner)
            if pending.restored:
                return self._answer_restored(pending, True)
            if in_memory_paused:
                _pending, turn, state = self._harness_paused.pop(owner)
                state.cancel.clear()
                try:
                    turn.resume(state)
                except Exception:
                    # A bridge/provider failure may leave the original paused state and ticket intact.
                    # Restore the owner mapping so the approval remains resumable in this process.
                    if state.run.status == RunStatus.PAUSED and state.pending:
                        self._pending_by_session[owner] = _pending
                        self._pending_new_sessions.add(owner)
                        self._harness_paused[owner] = (_pending, turn, state)
                    raise
                finally:
                    # Rust consumes the old ticket during resume. Retain the mapping only when
                    # the same Run paused again and wrote a fresh approval record.
                    if store and not (state.run.status == RunStatus.PAUSED and state.pending):
                        store.forget(owner)
                return self._harness_outcome(turn, state, None)["text"]
            self.registry.access.grant(pending.tool, pending.args)
            executor = verified_executor(self.registry, getattr(self, "policy", None))
            result = executor.execute(pending.tool, pending.args, confirmed=True)
            tool_meta = self.registry.get(result.tool)
            if result.ok and tool_meta is not None and tool_meta.verifies_result:
                self._memoize(result)
            return (("✅ " + result.text) if result.ok else f"❌ انجام نشد: {result.text}") + self._after_confirm(pending, result, True)

        # A new request replaces an in-memory paused Run; it must never leave the old ticket executable.
        if in_memory_paused:
            self._cancel_paused_runs(owner)
        else:
            self._pending_by_session.pop(owner, None)
            self._pending_new_sessions.discard(owner)
            if pending.restored:
                self._answer_restored(pending, False)
        return None

    # ------------------------------------------------------------ cancel (Stop button)
    def _cancel_paused_runs(self, owner: str | None = None):
        """Cancel paused runtimes before clearing their UI/store ownership."""
        paused_runs = getattr(self, "_harness_paused", {})
        targets = list(paused_runs.items()) if owner is None else (
            [(owner, paused_runs[owner])] if owner in paused_runs else []
        )
        store = getattr(self, "_harness_store", None)
        for session, paused in targets:
            try:
                _pending, turn, run_state = paused
                turn.runtime.cancel(run_state)
            except Exception:  # noqa: BLE001 - preserve the ticket if durable cancellation failed
                _LOGGER.exception("Could not synchronously cancel paused Harness Run for session %s", session)
                continue
            paused_runs.pop(session, None)
            self._pending_by_session.pop(session, None)
            self._pending_new_sessions.discard(session)
            if store:
                store.forget(session)

        # A restored approval has no live paused tuple. Resolve it as declined so Rust
        # consumes the durable ticket and closes the Run without executing its action.
        targeted_owners = {session for session, _paused in targets}
        if owner is not None and owner not in targeted_owners:
            pending = self._pending_by_session.pop(owner, None)
            self._pending_new_sessions.discard(owner)
            if pending is not None:
                if pending.restored:
                    try:
                        self._answer_restored(pending, False)
                    except Exception:  # noqa: BLE001 - a Stop must still remove an orphaned approval
                        _LOGGER.exception("Could not decline restored Harness approval for session %s", owner)
                        if store:
                            store.forget(owner)
                elif store:
                    store.forget(owner)
            elif store:
                store.forget(owner)

    def drop_all_pending(self):
        """Global stop: nothing that was waiting for approval may run later."""
        self._cancel_paused_runs()
        store = getattr(self, "_harness_store", None)
        runs = getattr(store, "runs", None)
        if runs is not None:
            runs.stop_all(int(time.time()))                         # every live Run is cancelled in the durable store too
        for owner in list(self._pending_by_session):
            self._pending_by_session.pop(owner, None)
            if store:
                store.forget(owner)
        self._pending_new_sessions.clear()

    def request_cancel(self, session_id: str | None = None):
        """Cancel one character's tool turn, or all tools for an application-wide safety/shutdown action."""
        if session_id is None:
            with self._session_states_lock:
                states = [self._fallback_turn_state, *self._session_states.values()]
            for state in states:
                state.cancel.set()
            self.drop_all_pending()
            self.registry.access.revoke_grants()
            WEB_CANCEL.cancel_all()
            return

        owner = str(session_id or "")
        with self._use_session(owner):
            self._cancel.set()
            self._cancel_paused_runs(owner)
            self.registry.access.revoke_grants(owner)
            WEB_CANCEL.cancel_session(owner)

    # ------------------------------------------------------------ running tools
    def _run_calls(self, calls, errors, on_tool):
        results = [ToolResult("?", BAD_ARGS, msg) for msg in errors]
        awaiting_confirmation = self.has_pending(self._turn_session_id)
        for call in calls[:protocol.MAX_CALLS_PER_ROUND]:
            if self._cancel.is_set():
                break
            name, args = call["tool"], call.get("args") or {}
            sig = name + json.dumps(args, sort_keys=True, ensure_ascii=False, default=str)
            if sig in self._turn_cache:                      # never repeat the same operation in one turn
                prev = self._turn_cache[sig]
                results.append(replace(prev, cached=True, text=prev.text + "\n[این همان فراخوانی قبلی است؛ دوباره اجرا نشد. از همین نتیجه استفاده کن.]"))
                continue
            label = TOOL_LABELS.get(name, name)
            if on_tool:
                on_tool({"phase": "tool_start", "tool": name, "label": label})
            if awaiting_confirmation:
                # One Session has one user-facing confirmation slot. Do not
                # overwrite it with another sensitive call from this model round.
                res = ToolResult(
                    name,
                    DENIED,
                    "این فراخوانی اجرا نشد؛ یک عملیات دیگر منتظر تأیید صریح کاربر است. "
                    "پس از تعیین تکلیف آن، درخواست باقی‌مانده را دوباره بفرست.",
                    args if isinstance(args, dict) else {},
                )
            else:
                res = self._dispatch(name, args)
            self._turn_cache[sig] = res
            if res.status == NEEDS_CONFIRM:
                self._pending_by_session[self._turn_session_id] = Pending(
                    res.tool, dict(res.args), res.summary,
                    session_id=self._turn_session_id,
                )
                self._pending_new_sessions.add(self._turn_session_id)
                awaiting_confirmation = True
            else:
                self._memoize(res)
            if on_tool:
                on_tool({"phase": "tool_done", "tool": name, "label": label, "status": res.status, "outcome": outcome_of(res).value, "ms": res.ms})
            results.append(res)
        return results

    def run_ui_tool(self, name, args=None, *, confirmed=False):
        """Explicit UI/system commands use the same validator and policy gate as model calls (HNS-069)."""
        from ..harness.adapters_chat import _Capabilities
        from ..harness.ui_commands import run_ui_command
        return run_ui_command(None, name, args, confirmed=confirmed,
                              dispatcher=Dispatcher(_Capabilities(self), file_verifiers(getattr(self, "policy", None))))

    def _dispatch(self, name, args):
        """Fast-path calls reach the registry through the same Harness Dispatcher as every other path (HNS-075)."""
        from ..harness.adapters_chat import _Capabilities
        return Dispatcher(_Capabilities(self), file_verifiers(getattr(self, "policy", None))).execute(name, args)

    def _execute_guarded(self, name, args):
        """Execute one tool. In a single-call (direct) turn the web-research lock is taken only around web tools,
        so ordinary chat/PC turns of several characters never queue behind each other."""
        owner = self._turn_session_id
        tool = self.registry.get(name)
        if tool is not None and "apps" in (getattr(tool, "categories", ()) or ()):
            self._ensure_app_catalog_warmup()
        needs_lock = (tool is not None and "web" in (getattr(tool, "categories", ()) or ())
                      and owner not in self._active_web_sessions)
        def execute():
            # Keep the owning character's Stop event visible to process-backed
            # tools without changing every public handler signature.
            with cancellation_scope(self._cancel):
                return self.registry.execute(name, args)

        if not needs_lock:
            return execute()
        while not self._web_research_lock.acquire(timeout=0.1):
            if self._cancel.is_set():
                return ToolResult(name, DENIED, "جست‌وجوی وب متوقف شد؛ ابزار اجرا نشد.", args if isinstance(args, dict) else {})
        try:
            WEB_CANCEL.activate(owner)
            with self._runtime_lock:
                self._active_web_sessions.add(owner)
            try:
                return execute()
            finally:
                with self._runtime_lock:
                    self._active_web_sessions.discard(owner)
                WEB_CANCEL.deactivate(owner)
        finally:
            self._web_research_lock.release()

    @staticmethod
    def _results_message(results) -> str:
        blocks = [protocol.result_block(r.tool, r.status, r.text) for r in results]
        return "\n\n".join(blocks) + "\n\n" + protocol.FOLLOW_UP

    @staticmethod
    def _plain_summary(results, reason: str) -> str:
        lines = [reason]
        for r in results:
            mark = "✅" if r.status == OK else ("⏸" if r.status == NEEDS_CONFIRM else "❌")
            lines.append(f"{mark} {TOOL_LABELS.get(r.tool, r.tool)} [{r.status}]:\n{clip(r.text, 700)}")
        return "\n\n".join(lines)

    # ------------------------------------------------------------ the turn loop
    @staticmethod
    def _claims_missing_access(text: str) -> bool:
        """Detect a model's unsupported 'I have no access/tool' claim before accepting it as final."""
        return bool(_ACCESS_DENIAL_RX.search(str(text or "")))

    def run(self, router, messages, system_prompt, temperature, plan, retry_index=0, on_chunk=None, on_event=None, on_tool=None):
        """Run a ToolPlan; an access-denial answer gets one retry with the complete local catalog."""
        if self._direct_bridge(router, plan):
            plan.index_only, plan.complex, plan.reasons, plan.direct = False, False, (), True
        # Hold only the opening sentence while checking for the common unsupported
        # access-denial claim. Once it is safe, the rest of the answer streams normally.
        # If a denial is detected, hold the rest until the retry decision is known.
        pending_chunks = []
        pending_text = ""
        released = False

        def guarded_chunk(piece):
            nonlocal pending_text, released
            if not piece:
                return
            piece = str(piece)
            if released:
                if callable(on_chunk):
                    on_chunk(piece)
                return
            pending_chunks.append(piece)
            pending_text += piece
            if self._claims_missing_access(pending_text):
                # Keep the opening denial private until the retry decision is made.
                return
            if len(pending_text) >= 240 or re.search(r"[.!?؟\n]", pending_text):
                released = True
                if callable(on_chunk):
                    for chunk in pending_chunks:
                        on_chunk(chunk)
                pending_chunks.clear()
                pending_text = ""

        def flush_pending():
            if callable(on_chunk):
                for chunk in pending_chunks:
                    on_chunk(chunk)
            pending_chunks.clear()

        try:
            result = self._run_once(router, messages, system_prompt, temperature, plan, retry_index,
                                    guarded_chunk, on_event, on_tool)
        except Exception:
            # No retry decision is available after a transport failure; preserve partial output.
            flush_pending()
            raise
        if isinstance(result, dict):
            model_escalated = bool(result.pop("_escalate", False))
            full_local_catalog = set(protocol.ALL_CATEGORIES) - {"mcp", "agents"}
            tool_results = result.get("tools") or []
            no_capability_result = (
                not tool_results
                or all(item.get("status") == "unknown_tool" for item in tool_results)
            )
            has_full_local_catalog = full_local_catalog.issubset(self._schema_categories(plan))
            requested_inventory = any(item.get("tool") == "windows_control_info" for item in tool_results)
            # Expanding the catalog is a retry, so it must not replay even a
            # successful inventory call. Retry only when every reported tool
            # result is unknown and no tool has actually executed.
            no_tool_executed = not any(
                item.get("status") != "unknown_tool" for item in tool_results
            )
            inventory_needs_catalog = requested_inventory and no_tool_executed
            if inventory_needs_catalog and not has_full_local_catalog:
                model_escalated = True
            unsupported_denial = (
                no_capability_result
                and not has_full_local_catalog
                and self._claims_missing_access(result.get("text", ""))
            )
            if model_escalated or unsupported_denial:
                plan.index_only = False
                # A narrow category guess must never make Kira claim that a registered capability is absent.
                # On this one fallback only, expose every built-in local category; MCP/agents stay opt-in.
                plan.schema_categories = set(protocol.ALL_CATEGORIES) - {"mcp", "agents"}
                plan.web = "web" in plan.schema_categories
                if self.planning_enabled():
                    plan.complex = True
                    plan.reasons = ("بررسی دوباره با فهرست کامل قابلیت‌های محلی",)
                # Discard the buffered denial text; it must not flash before the retry.
                return self._run_once(router, messages, system_prompt, temperature, plan, retry_index, on_chunk, on_event, on_tool)
        # If a denial was not eligible for a full-catalog retry, preserve the model's answer.
        flush_pending()
        return result

    def _direct_bridge(self, router, plan) -> bool:
        """Single-call bridge: when the route can use native function calling, the model gets the tools in the very
        first call and decides itself (answer / call / chain calls). This removes the wasted triage round, the
        planner round and the review rounds for ordinary requests. Resumed tasks keep the planner."""
        if str(self.settings.get("agent_single_call", "on")).lower() in ("off", "false", "0"):
            return False
        # Unknown wording stays on the cheap capability-index triage path; bypassing it
        # with a native call would otherwise attach the entire local schema set to ordinary chat.
        if getattr(plan, "index_only", False):
            return False
        if getattr(plan, "resume", False) or getattr(plan, "fast_call", None):
            return False
        if not getattr(plan, "complex", False):
            return False
        return callable(getattr(router, "chat_with_tools", None))

    def _run_once(self, router, messages, system_prompt, temperature, plan, retry_index=0, on_chunk=None, on_event=None, on_tool=None):
        """Run a ToolPlan in its creating character's state and serialize shared WebIntel access."""
        owner = str(getattr(plan, "session_id", "") or self._current_turn_state().session_id)
        with self._use_session(owner):
            web_locked = False
            # Fast Path returns after one allow-listed local tool; it never enters web research.
            uses_web_tools = (not getattr(plan, "fast_call", None)
                              and "web" in self._schema_categories(plan)
                              and not getattr(plan, "index_only", False)
                              and (getattr(plan, "web", False) or not getattr(plan, "direct", False)))
            if uses_web_tools:
                while not self._web_research_lock.acquire(timeout=0.1):
                    if self._cancel.is_set():
                        return self._final({}, "جست‌وجوی وب متوقف شد.", [], stopped=True)
                try:
                    WEB_CANCEL.activate(owner)
                except Exception:
                    self._web_research_lock.release()
                    raise
                web_locked = True

            schema_scope_token = self._active_schema_scope.set(self._schema_categories(plan))
            with self._runtime_lock:
                self._running_sessions.add(owner)
                if web_locked:
                    self._active_web_sessions.add(owner)
            try:
                if getattr(plan, "fast_call", None):
                    call = dict(plan.fast_call)
                    if call.get("tool") == "kira_read_logs":
                        results = self._run_calls([call], [], on_tool)
                        if self._cancel.is_set():
                            return self._final({}, "", results, stopped=True)
                        analysis_messages = list(messages) + [
                            {"role": "assistant", "content": protocol.canonical_call(call)},
                            {"role": "user", "content": self._results_message(results)},
                        ]
                        analysis_prompt = (
                            system_prompt + "\n\n"
                            + protocol.build_block("", last_round=True) + "\n\n"
                            + protocol.LAST_ROUND_NOTE + "\n\n"
                            + protocol.LOG_ANALYSIS_RULES
                        )
                        gate = protocol.ToolGate(on_chunk or (lambda _piece: None))
                        try:
                            response = router.chat_stream(
                                analysis_messages, analysis_prompt, self.temperature(temperature),
                                on_chunk=gate.feed, on_event=on_event, retry_index=retry_index,
                            )
                        except Exception as exc:  # noqa: BLE001 - never expose raw logs when synthesis fails
                            gate.finish()
                            summary = (
                                "لاگ‌های مجاز خوانده شدند، اما مرحلهٔ جمع‌بندی تحلیلی ناموفق بود. "
                                f"{type(exc).__name__}: {str(exc)[:160]}"
                            )
                            if callable(on_chunk):
                                on_chunk(summary)
                            return self._final({}, summary, results)
                        gate.finish()
                        summary = gate.visible.strip()
                        if not summary:
                            summary = "لاگ‌ها خوانده شدند، اما گزارش تحلیلی از مدل دریافت نشد."
                            if callable(on_chunk):
                                on_chunk(summary)
                        return self._final(response, summary, results)
                    return self._run_fast(call, on_chunk or (lambda s: None), on_tool)
                # Every model round that reasons about or invokes tools belongs to
                # the heavy tier, including multi-step planning and native calls.
                # The deterministic local fast-command path above makes no model
                # request and intentionally bypasses this scope.
                role_scope = getattr(router, "role_scope", None)
                scope = role_scope("deep") if callable(role_scope) else nullcontext()
                with scope:
                    if getattr(plan, "complex", False) and self.planning_enabled():
                        runs = getattr(getattr(self, "_harness_store", None), "runs", None)
                        return run_planned_turn(self, lambda: self.run_planned(
                            router, messages, system_prompt, temperature, plan, retry_index, on_chunk, on_event, on_tool),
                            runs, resume_plan=bool(getattr(plan, "resume", False)))
                    return self._run_harness(router, messages, system_prompt, self.temperature(temperature), plan, on_chunk, on_event, on_tool)
            finally:
                self._active_schema_scope.reset(schema_scope_token)
                with self._runtime_lock:
                    self._running_sessions.discard(owner)
                    if web_locked:
                        self._active_web_sessions.discard(owner)
                if web_locked:
                    WEB_CANCEL.deactivate(owner)
                    self._web_research_lock.release()

    def _restore_harness_pending(self, data_dir):
        self._harness_store = make_pending_store(data_dir)
        for owner, item in self._harness_store.load().items():
            try:
                pending = Pending(str(item["tool"]), dict(item["args"]), str(item["summary"]), float(item["created"]), session_id=owner, restored=True,
                                  run_id=str(self._harness_store.run_id_of(owner) or ""))
            except (KeyError, TypeError, ValueError):
                continue
            if time.time() - pending.created <= CONFIRM_TTL:       # a restored approval continues only through its persisted Run checkpoint
                self._pending_by_session[owner] = pending

    def _run_harness(self, router, messages, system_prompt, temp, plan, emit, on_event, on_tool=None):
        turn = harness_bridge.ChatHarnessTurn(self, router, messages, system_prompt, temp, plan, on_event, emit, on_tool)
        return self._harness_outcome(turn, turn.start(self._cancel), emit)

    def _harness_outcome(self, turn, state, emit):
        owner, text = self._turn_session_id, turn.text(state)
        if state.escalate:                               # triage found out the turn needs the PC: nothing was shown or executed
            return dict(self._final(turn.gateway.response, "", turn.capabilities.results), _escalate=True)
        if state.pending:
            pending = Pending(state.pending["tool"], dict(state.pending["args"]), state.pending["summary"], session_id=owner)
            self._pending_by_session[owner] = pending
            self._pending_new_sessions.add(owner)
            self._harness_paused[owner] = (pending, turn, state)
            self._harness_store.save(owner, {"tool": pending.tool, "args": pending.args,
                                             "summary": pending.summary, "created": pending.created}, state.run.run_id.value)
        if callable(emit) and not (state.output and turn.gateway.streamed.strip() == state.output.strip()):
            emit(text)
        turn.gateway.on_chunk = None                     # a resumed run returns its text instead of streaming
        return self._final(turn.gateway.response, text, turn.capabilities.results, stopped=state.cancel.is_set() or None)

    def _run_fast(self, call, emit, on_tool):
        """Execute one unambiguous allow-listed command without a model round trip."""
        results = self._run_calls([call], [], on_tool)
        if self._cancel.is_set() and not results:
            return self._final({"fast_path": True}, "عملیات متوقف شد؛ ابزار جدیدی اجرا نشد.", [], stopped=True)
        parts = []
        for result in results:
            mark = "✅" if result.status == OK else ("⏸" if result.status == NEEDS_CONFIRM else "❌")
            parts.append(f"{mark} {result.text}")
        text = "\n\n".join(parts) if parts else "عملیات اجرا نشد."
        if self.has_new_pending_confirmation(self._turn_session_id) and not re.search(r"تأیید|تایید|confirm", text):
            text += "\n\n(برای انجام همین کار «تأیید» بنویس؛ برای انصراف «لغو».)"
        emit(text)
        return self._final({"fast_path": True}, text, results)

    def _final(self, res: dict, text: str, executed, stopped=None, task=None) -> dict:
        out = dict(res or {})
        was_stopped = bool(stopped) or bool(out.get("stopped"))
        if was_stopped and not str(text or "").strip():
            text = "باشه، لغو شد. عملیات متوقف شد و اقدام دیگری انجام نمی‌شود."
        out["text"] = text
        if task is not None:
            done, total = task.counts()
            out["task"] = {"id": task.id, "status": task.status, "done": done, "total": total}
        out["tools"] = [{"tool": r.tool, "status": r.status, "level": LEVEL_NAMES.get(r.level, "?"), "ms": r.ms, "cached": r.cached} for r in executed]
        out.setdefault("stopped", False)
        out.setdefault("interrupted", None)
        if stopped is not None:
            out["stopped"] = stopped
        self.last_results = list(executed)
        if any(r.status != BAD_ARGS and r.tool != "?" for r in executed):
            cats = set()
            for r in executed:
                t = self.registry.get(r.tool)
                if t:
                    cats |= set(t.categories)
            self._last_cats, self._last_used_turn = cats, self._turn_id
        return out
