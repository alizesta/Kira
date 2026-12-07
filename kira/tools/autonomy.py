"""Model-driven task autonomy for ToolAgent: planning, execution, semantic review and replanning.

Exact deterministic one-shot commands keep their Fast Path. Other tool-relevant
requests are classified by the selected model using the user's goal, context and
tool catalog rather than task-specific verb rules. Successful tool execution
is not accepted as proof of goal completion: the model compares real outputs
with explicit success criteria and per-step postconditions. The central registry
continues to enforce permissions, confirmations and execution safety.
"""
from __future__ import annotations

import logging
import re
import time

from . import protocol
from ..harness.plan_loop import PlanLoop
from .registry import ToolResult, clip
from .tasks import (TaskStore, TaskPlan, Step, call_sig, summarize_result, parse_control, _safe,
                    PENDING, RUNNING, REVIEW, DONE, FAILED, UNMET, AWAITING,
                    P_RUNNING, P_WAIT_USER, P_WAIT_CONFIRM, P_PAUSED, P_DONE, P_FAILED, P_CANCELLED)

_LOGGER = logging.getLogger(__name__)

_PREF_TASK_RX = re.compile(r"(?:همیشه|هر\s*بار|از\s*این\s*به\s*بعد)\s+(.{6,140})", re.I)
_PREF_TASK_TOPIC = re.compile(r"گزارش|مرتب|فایل|پوشه|پیدا|لیست|فهرست|بپرس|تأیید|تایید|خلاصه|کوتاه|جزئیات", re.I)


def _clamp(value, lo, hi, default):
    try:
        return max(lo, min(int(value), hi))
    except (TypeError, ValueError):
        return default


class AutonomyMixin(PlanLoop):
    # ------------------------------------------------------------------ setup / settings
    def _init_autonomy(self, data_dir, runs=None):
        self.tasks = TaskStore(data_dir, runs=runs)
        self._running_plan_sessions: set[str] = set()
        self._turn_plan_ids: dict[str, str] = {}
        self._resume_sessions: set[str] = set()
        self._pause_requests: set[str] = set()
        self._cancel_plan_requests: set[str] = set()

    def planning_enabled(self) -> bool:
        return str(self.settings.get("agent_planning", "auto")).lower() != "off"

    def max_steps(self) -> int:
        return _clamp(self.settings.get("agent_max_steps", 8), 2, 15, 8)

    def max_replans(self) -> int:
        return _clamp(self.settings.get("agent_max_replans", 3), 0, 5, 3)

    def clear_tasks(self, session_id: str | None = None):
        """Clear task history globally or only for one character session."""
        self.tasks.clear(session_id)
        if session_id is None:
            self._resume_sessions.clear()
            self._pause_requests.clear()
            self._cancel_plan_requests.clear()
            self._turn_plan_ids.clear()
        else:
            owner = str(session_id)
            self._resume_sessions.discard(owner)
            self._pause_requests.discard(owner)
            self._cancel_plan_requests.discard(owner)
            self._turn_plan_ids.pop(owner, None)

    def _turn_reset(self):
        owner = getattr(self, "_turn_session_id", "")
        self._turn_plan_ids.pop(owner, None)
        self._pause_requests.discard(owner)
        self._cancel_plan_requests.discard(owner)

    # ------------------------------------------------------------------ decisions made BEFORE any model call
    def decide(self, text: str, base):
        """Fold the task state into the ordinary tool plan of this message. Returns a ToolPlan (maybe complex / resuming) or None (plain chat)."""
        from .agent import ToolPlan
        if not self.planning_enabled():
            return base
        active = self.tasks.active(self._turn_session_id)
        if active is not None and active.status == P_WAIT_USER:                    # the user answers the question the task is waiting for
            active.answers.append(_safe(text, 160))
            active.question = ""
            active.status = P_RUNNING
            self.tasks.save()
            visible = self._cats_for(active, text)
            return ToolPlan(
                visible, True, complex=True, resume=True,
                reasons=("جواب به سؤال وظیفه",), schema_categories=set(visible),
            )
        if self._turn_session_id in self._resume_sessions and active is not None:
            self._resume_sessions.discard(self._turn_session_id)
            visible = self._cats_for(active, text)
            return ToolPlan(
                visible, True, complex=True, resume=True,
                reasons=("ادامه‌ی وظیفه",), schema_categories=set(visible),
            )
        self._resume_sessions.discard(self._turn_session_id)
        self._remember_task_preference(text)
        if base is not None:
            # Exact, deterministic one-shot commands keep their Fast Path. Every
            # other tool-relevant request is classified by the model itself using
            # the goal, context and complete local tool catalog—not verb regexes.
            from .fast_commands import parse_fast_command
            if parse_fast_command(text) is None and not getattr(base, "index_only", False):
                base.complex = True
                base.reasons = ("ارزیابی معنایی هدف توسط Planner مدل",)
        return base

    def _cats_for(self, plan: TaskPlan, text: str) -> set:
        cats = set(protocol.detect_categories(text))
        for s in plan.steps:
            t = self.registry.get(s.tool) if s.tool else None
            if t:
                cats |= set(t.categories)
        return cats or (set(protocol.ALL_CATEGORIES) - {"mcp", "agents"})        # external tools join a task only when named

    def _remember_task_preference(self, text: str):
        """A standing preference about HOW to do tasks ("همیشه قبل از حذف بپرس") goes to the long-term memory as a short note. Tool results never do."""
        m = _PREF_TASK_RX.search(str(text or ""))
        if not m or "؟" in text or "?" in text or not _PREF_TASK_TOPIC.search(m.group(1)):
            return
        try:
            from ..services.memory_service import get_default_memory_service
            from ..services.mood_service import MoodStateService

            character_id = MoodStateService().current_character_id()
            get_default_memory_service().add_note(
                character_id, "ترجیح در انجام کارها: " + _safe(m.group(0), 150)
            )
        except Exception:                                    # noqa: BLE001 - memory is a bonus
            _LOGGER.debug("Could not store the task preference in native memory", exc_info=True)

    # ------------------------------------------------------------------ the user's commands about the task
    def handle_task_command(self, text: str, *, session_id: str | None = None):
        """Apply task controls inside the owning Session's ToolAgent state."""
        owner = self._turn_session_id if session_id is None else str(session_id or "")
        with self._use_session(owner):
            return self._handle_task_command(text, owner)

    def _handle_task_command(self, text: str, owner: str):
        """Resolve status / pause / cancel / resume / add-step / change commands."""
        if not self.planning_enabled():
            return None
        plan = self.tasks.active(owner)
        if plan is None:
            return None
        kind, payload = parse_control(text)
        if kind is None or (plan.status == P_WAIT_USER and kind == "change"):
            return None
        if kind == "status":
            return plan.report()
        if kind == "pause":
            if plan.status in (P_RUNNING, P_WAIT_CONFIRM):
                plan.status = P_PAUSED
                self.tasks.save()
            return "باشه، وظیفه متوقف شد و وضعیتش نگه داشته شد. برای ادامه «ادامه بده» بنویس."
        if kind == "cancel":
            self._cancel_task(plan)
            return "وظیفه لغو شد. هیچ مرحله‌ی دیگری اجرا نمی‌شود (کارهایی که تا الان انجام شده بود برنمی‌گردند)."
        if kind == "add_step":
            if not payload:
                return None
            st = Step(plan.next_id(), _safe(payload, 140))
            plan.steps.append(st)
            plan.updated = time.time()
            self.tasks.save()
            return f"مرحله‌ی {st.id} اضافه شد: «{st.title}». برای اجرا «ادامه بده» بنویس."
        if kind == "resume":
            if plan.status == P_WAIT_CONFIRM and self.has_pending(owner):
                return "اول باید به درخواست تأییدِ قبلی جواب بدهی: «تأیید» یا «لغو»."
            self._prepare_resume(plan)
            self._resume_sessions.add(owner)
            return None
        if kind == "change":
            plan.user_updates.append(_safe(payload, 200))
            self._prepare_resume(plan)
            self._resume_sessions.add(owner)
            return None
        return None

    def is_task_running(self, session_id: str | None = None) -> bool:
        """Return whether a task is currently executing for the requested character session."""
        owner = self._turn_session_id if session_id is None else str(session_id)
        return owner in self._running_plan_sessions

    def control_running(self, text: str, *, session_id: str | None = None):
        """While a task is being executed (the GUI is busy): a few short commands act at once, between two steps. Returns a text for the user or None
        (then the message waits in the queue as usual)."""
        owner = self._turn_session_id if session_id is None else str(session_id)
        if owner not in self._running_plan_sessions:
            return None
        plan = self.tasks.active(owner)
        if plan is None:
            return None
        kind, payload = parse_control(text)
        if kind == "status":
            return plan.report()
        if kind == "pause":
            self._pause_requests.add(owner)
            return "باشه، بعد از مرحله‌ی جاری وظیفه را متوقف می‌کنم."
        if kind == "cancel":
            self._cancel_plan_requests.add(owner)
            return "وظیفه لغو می‌شود؛ مرحله‌ای که همین الان در حال اجراست تمام می‌شود و بقیه اجرا نمی‌شوند."
        if kind == "add_step" and payload:
            plan.steps.append(Step(plan.next_id(), _safe(payload, 140)))
            self.tasks.save()
            return f"مرحله‌ی جدید اضافه شد: «{_safe(payload, 80)}». بعد از مرحله‌ی جاری در برنامه می‌آید."
        if kind == "change":
            plan.user_updates.append(_safe(payload, 200))
            self.tasks.save()
            return "دستور جدیدت را ثبت کردم؛ در مرحله‌ی بعد برنامه را با آن تطبیق می‌دهم."
        return None

    def _cancel_task(self, plan: TaskPlan):
        plan.status = P_CANCELLED
        plan.question = ""
        for s in plan.steps:
            if s.status in (AWAITING, RUNNING):
                s.status = PENDING
        pending = self._pending_by_session.get(self._turn_session_id)
        if pending is not None and getattr(pending, "plan_id", "") == plan.id:
            self._pending_by_session.pop(self._turn_session_id, None)
            self._pending_new_sessions.discard(self._turn_session_id)
        plan.updated = time.time()
        self.tasks.save()

    def _prepare_resume(self, plan: TaskPlan):
        """Resume unfinished steps without forgetting failures for identical tool calls."""
        for s in plan.steps:
            if s.declined:
                continue
            if s.status in (FAILED, UNMET, RUNNING, AWAITING):
                s.status, s.attempts, s.error = PENDING, 0, ""
        # Keep fail_sigs: clearing it lets Resume bypass the per-call retry budget
        # and repeat an operation that has already failed with identical arguments.
        plan.status = P_RUNNING
        plan.question = ""
        plan.updated = time.time()
        self.tasks.save()

    # ------------------------------------------------------------------ confirmation of a sensitive step that belongs to a task
    def _after_confirm(self, pending, res: ToolResult, confirmed: bool) -> str:
        plan = self.tasks.get(
            getattr(pending, "plan_id", ""),
            session_id=getattr(pending, "session_id", self._turn_session_id),
        ) if getattr(pending, "plan_id", "") else None
        if plan is None:
            return ""
        st = plan.step(pending.step_id)
        if st is None:
            return ""
        if not confirmed:
            st.status, st.declined, st.error = FAILED, True, "کاربر انجامش را لغو کرد"
            plan.status = P_PAUSED
        elif res.ok:
            tool = self.registry.get(res.tool)
            st.result = summarize_result(res.tool, res.status, res.text)
            st.data = clip(res.text, 1500)
            plan.goal_reviewed, plan.goal_verified, plan.goal_review_reason = False, False, ""
            if tool is not None and tool.verifies_result:
                st.status, st.verified = DONE, "ok"
                plan.done_sigs[call_sig(res.tool, res.args)] = st.result
            else:
                st.status, st.verified = REVIEW, ""
                plan.done_sigs[call_sig(res.tool, res.args)] = "عملیات اجرا شد؛ ارزیابی هدف در ادامه لازم است."
        else:
            st.status, st.error = FAILED, clip(res.text, 200)
            plan.fail_sigs[call_sig(res.tool, res.args)] = 1
        left = [s for s in plan.steps if s.tool and s.status in (PENDING, UNMET, RUNNING, REVIEW)]
        failed = [s for s in plan.steps if s.status == FAILED]
        goal_pending = bool(plan.success_criteria and res.ok and not plan.goal_verified)
        if confirmed and res.ok and not left and not failed and not goal_pending:
            for s in plan.steps:
                if not s.tool and s.status == PENDING:
                    s.status, s.result = DONE, "گزارش نهایی"
            plan.status = P_DONE
            suffix = ""
        else:
            plan.status = P_PAUSED if (left or goal_pending or not confirmed) else P_FAILED
            if any(s.status == REVIEW for s in plan.steps):
                suffix = "\n\nعملیات اجرا شد اما نتیجه هنوز از نظر تحقق هدف ارزیابی نشده است؛ برای بررسی وضعیت و ادامه‌ی وظیفه «ادامه بده» بنویس."
            elif goal_pending:
                suffix = "\n\nعملیات تأیید شد، اما معیارهای نهایی کار هنوز بررسی نشده‌اند؛ برای بررسی وضعیت فعلی «ادامه بده» بنویس."
            else:
                suffix = f"\n\n📋 وظیفه هنوز تمام نشده است ({'، '.join(str(s.id) for s in left) or 'بدون مرحله‌ی باقی‌مانده'}). برای ادامه «ادامه بده»، برای انصراف «لغو کار» را بنویس." if left or failed else ""
        plan.updated = time.time()
        self.tasks.save()
        return suffix

    # ------------------------------------------------------------------ one model call (shared by every phase)
