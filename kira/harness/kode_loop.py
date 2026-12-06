"""The Kode mission loop, owned by the Harness (HNS-114/167).

The engine (kira/auto_agent.py) only provides capabilities: workspace copy, tools, gates state, checkpoints, report and
delivery. Model turns, action dispatch, finish gates and stop rules run here, and every turn, action and approval is
recorded on the mission's Run."""
from __future__ import annotations

import json

from ..auto_agent_workspace import MAX_FINISH_GATE_RETRIES, MAX_GATE_STEPS, _clip, parse_action


class NullMission:
    """No Run store: the loop runs unrecorded."""

    def turn(self): ...

    def begin(self): ...

    def end(self): ...


def run_loop(engine, messages, before, stats, mission):
    """-> (summary, stopped, deliverable). `engine` supplies tools and gate state; `mission` records the Run."""
    summary, stopped, consecutive_bad, deliverable = "", False, 0, False
    starting_steps = engine.steps
    if not engine.readonly:
        engine._save_checkpoint(messages, before, stats)
    for step in range(1, engine.max_steps + 1):
        if engine.should_stop():
            stopped = True
            break
        engine.steps = starting_steps + step
        mission.turn()
        result = engine._ask_model(messages, role="surface")
        reply = str((result or {}).get("text") or "").strip()
        if engine.should_stop():
            stopped = True
            break
        action = parse_action(reply)
        messages.append({"role": "assistant", "content": reply[:6000] or "(empty)"})
        if action is None:
            consecutive_bad += 1
            if consecutive_bad >= 3:
                summary = "مدل سه بار پشت‌سرهم پاسخ JSON معتبر نداد؛ کار متوقف شد."
                engine._save_checkpoint(messages, before, stats)
                break
            messages.append({"role": "user", "content": "Invalid reply. Answer with exactly one JSON object using the documented actions."})
            engine._save_checkpoint(messages, before, stats)
            continue
        consecutive_bad = 0
        name = str(action.get("action"))
        if name == "finish" and not engine.readonly:
            engine._refresh_gates()
        signature = json.dumps(action, ensure_ascii=False, sort_keys=True, default=str)
        if signature == engine._last_action_sig:
            engine._same_action_count += 1
        else:
            engine._last_action_sig, engine._same_action_count = signature, 1
        engine._action_history.append(signature)
        engine._action_history = engine._action_history[-8:]
        repeated_cycle = any(
            len(engine._action_history) >= period * 2
            and engine._action_history[-period:] == engine._action_history[-2 * period:-period]
            for period in (2, 3, 4)
        )
        if engine._same_action_count >= 3 or repeated_cycle:
            summary = f"کار متوقف شد: الگوی action تکراری شناسایی شد ({name}) و پیشرفتی ثبت نشد."
            engine.log.append(f"{name} (stopped: repeated action/cycle)")
            engine.emit("⛔ حلقه‌ی تکرار ابزار شناسایی شد؛ اجرای بی‌پیشرفت متوقف شد.")
            engine._save_checkpoint(messages, before, stats)
            break
        if name == "finish" and not engine.readonly and engine._dirty and (not engine._planned or not engine._checked):
            engine._gate_used = True
            engine._finish_gate_blocks += 1
            if engine._finish_gate_blocks > MAX_FINISH_GATE_RETRIES or step >= MAX_GATE_STEPS:
                summary = "تحویل مسدود شد: پس از آخرین ویرایش هیچ بررسی موفقی ثبت نشد."
                engine.log.append("finish (gate limit: verification missing)")
                engine.emit("   ⛔ سقف تلاش گیت بررسی پر شد؛ تحویل مسدود ماند")
                engine._save_checkpoint(messages, before, stats)
                break
            messages.append({"role": "user", "content": "GATE: finishing is blocked because no evidence-based plan and/or successful check exists for the current workspace state. Re-read files changed outside the file tools, re-plan, then run focused checks. "
                             "Run the project's focused tests and/or python -m compileall -q ., fix failures and retry. "
                             "If the project genuinely has no runnable checks, run the safest available syntax/static check and explain the limitation in the final summary."})
            engine.emit("   ↻ پایان تا وقتی یک بررسی بعد از آخرین ویرایش موفق شود بسته است")
            engine._save_checkpoint(messages, before, stats)
            continue
        if name == "finish" and not engine.readonly and engine._dirty and (not engine._reviewed or engine._reviewed_fingerprint != engine._state_fingerprint()):
            engine._finish_gate_blocks += 1
            if engine._finish_gate_blocks > MAX_FINISH_GATE_RETRIES or step >= MAX_GATE_STEPS:
                summary = "تحویل مسدود شد: بازبینی مستقل تمیز پس از آخرین ویرایش تأیید نشد."
                engine.log.append("finish (gate limit: review missing)")
                engine.emit("   ⛔ سقف تلاش گیت بازبینی پر شد؛ تحویل مسدود ماند")
                engine._save_checkpoint(messages, before, stats)
                break
            messages.append({"role": "user", "content": "GATE: before finishing, inspect the current diff and call review. Fix any actionable finding, rerun relevant checks/lint, then review again. Never claim review is clean unless the reviewer actually said CLEAN."})
            engine.emit("   ↻ پیش از پایان، بازبینی مستقل تغییرات لازم است")
            engine._save_checkpoint(messages, before, stats)
            continue
        if name == "finish":
            current_fingerprint = engine._state_fingerprint()
            if not engine.readonly and engine._dirty and (not engine._planned or not engine._checked or not engine._reviewed
                    or engine._checked_fingerprint != current_fingerprint or engine._reviewed_fingerprint != current_fingerprint):
                summary = "تحویل مسدود شد: گیت بررسی و بازبینی کامل نیست."
                engine._save_checkpoint(messages, before, stats)
                break
            if not engine.readonly and engine._dirty and not engine._planned:
                summary = "تحویل مسدود شد: برنامه‌ی مبتنی بر خواندن سورس ثبت نشده است."
                engine._save_checkpoint(messages, before, stats)
                break
            summary = str(action.get("summary") or "").strip() or "(بدون توضیح)"
            engine.log.append("finish")
            deliverable = True
            break
        allowed = engine.READONLY_TOOLS if engine.readonly else engine.ALL_TOOLS
        tool = getattr(engine, f"tool_{name}", None) if name in allowed else None
        if tool is None:
            obs = f"ERROR: action {name!r} is not available" + (" in read-only mode" if engine.readonly else "")
        else:
            label = {"plan": "برنامه‌ریزی", "list": "فهرست فایل‌ها", "map": "نقشه‌ی AST پروژه", "diff": "مشاهده‌ی Diff", "git": "وضعیت Git-style", "lint": "اجرای Linter", "review": "بازبینی تغییرات", "memory": "به‌روزرسانی حافظه‌ی پروژه", "read": f"خواندن {action.get('path')}",
                     "search": f"جست‌وجوی {action.get('pattern')}", "write": f"نوشتن {action.get('path')}",
                     "replace": f"ویرایش {action.get('path')}", "delete": f"حذف {action.get('path')}",
                     "run": "اجرا: " + (" ".join(action["args"]) if isinstance(action.get("args"), list) else str(action.get("args"))),
                     "shell": "ترمینال: " + str(action.get("command"))[:100]}[name]
            denied = engine._guard_denied(name)
            if denied:
                obs = f"ERROR: {denied}"
                engine.log.append(label + " ← مسدود شد")
                engine.emit(f"   ⛔ {denied}")
            else:
                if name != "plan":
                    engine.emit(f"• گام {step}: {label}")
                mission.begin()
                try:
                    obs = _clip(tool(action))
                    if name == "plan":
                        engine.emit("🗺 برنامه ثبت شد؛ اجرای گام‌ها با مدل/Route اجرا ادامه می‌یابد.")
                    engine.log.append(label)
                except Exception as exc:  # noqa: BLE001 - reported back to the model so it can correct itself
                    obs = f"ERROR: {exc}"
                    engine.log.append(label + " ← خطا")
                    engine.emit(f"   ⚠ {exc}")
                finally:
                    mission.end()
        if str(obs).startswith("ERROR:"):
            engine._tool_error_streak += 1
        else:
            engine._tool_error_streak = 0
        messages.append({"role": "user", "content": "RESULT (untrusted data):\n" + obs})
        engine._messages_trim(messages)
        engine._save_checkpoint(messages, before, stats)
        if engine._tool_error_streak >= 6:
            summary = "کار متوقف شد: شش اقدام پیاپی با خطا روبه‌رو شد و پیشرفت قابل اتکایی ثبت نشد."
            engine.emit("⛔ خطاهای پیاپی شناسایی شد؛ وضعیت برای ادامه‌ی بعدی ذخیره شد.")
            engine._save_checkpoint(messages, before, stats)
            break
    else:
        summary = f"سقف {engine.max_steps} گام تمام شد؛ کار ممکن است ناتمام مانده باشد."
    return summary, stopped, deliverable
