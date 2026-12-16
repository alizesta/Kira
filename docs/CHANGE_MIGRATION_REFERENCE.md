# Change History and Migration Reference

> Consolidated change/integration history, active-pointer follow-up, model reflection, Windows command policy and Python/Qt retirement migration records. Dated status statements remain historical.


---

# Source: `docs/CHANGES_INTEGRATION.md`

# Kira T0–T5 Change and Integration History

This file is a historical handoff record. Its original development-stage statements about tests and runtime validation are retained as historical facts; they must not be interpreted as current test results.

## v7 — T0: Remove Chinese/Japanese source characters

**Finding:** only 13 lines in seven Python files contained Chinese/Japanese characters. They were functional characters, not explanatory prose.

**Change:** characters were represented with Unicode escapes (`\uXXXX`) and each occurrence received an English comment. Final string values and regex behavior were checked for semantic equivalence by comparing parsed ASTs and parsing the before/after regexes.

| File | Original content | Result |
|---|---|---|
| `kira/cloud_voice.py` | Sentence terminators `。！？` | Retained with a comment |
| `kira/emotion/parser.py` | Chinese keyword for “emotion” and `：` | Escaped with a comment |
| `kira/leak_guard.py` | Full-width colon (3 occurrences) | Retained with comments |
| `kira/persona_memory.py` | Full-width question mark (4 occurrences) | Retained with comments |
| `kira/speech_split.py` | `TERMS` and docstring text | Escaped and documented in English |
| `kira/strings.py` | Japanese TTS sample sentence | Escaped with an English translation comment |
| `kira/tools/tasks.py` | Full-width colon in “add a step” separator | Retained with a comment |

**Intentionally unchanged:** Persian user-facing text, Persian regexes, and `*_FA.md` documents. They are part of the product language and translating them would change behavior.

**Policy recorded at that stage:** new code, comments, and prompts should be written in English; only user-facing product text should remain Persian.

---

## v8 — T1: Evidence-based memory

Full documentation: `docs/MEMORY_EVIDENCE_FA.md`.

**New files**
- `kira/evidence_memory.py` — fact-plus-evidence storage, contradiction/uncertainty handling, BM25, optional embeddings, RRF, quarantine, and history backfill.
- `docs/MEMORY_EVIDENCE_FA.md`.

**Changed files**
- `kira/persona_memory.py` — `extract_facts_detailed` (existing rules plus quotations); `extract_facts` retains its previous output; `observe` also writes to the evidence layer; delete/edit/forget operations synchronize both layers; `build_block(query, budget)` falls back fully to the previous behavior.
- `kira/memory.py` — read-only `rows_with_ids` and `max_message_id`.
- `kira/main.py` — three integration points: configure at startup and after settings save, and pass the current message and budget to `build_block`.
- `kira/config.py` — five default settings.
- `kira/storage.py` — backup of `kira_evidence.sqlite3`.

**Intentionally unchanged:** Active Mode, character behavior, Relationship Memory (moments, habits, summaries), the memory window, Web Research, and Tasks.

**Not implemented at that stage:** automatic model calls for fact extraction (would consume API usage); an Embedding settings UI (out of scope).

**Windows validation requested by the original handoff**
1. First launch with an old database: verify creation of `kira_evidence.sqlite3` and no errors.
2. Memory window: add, edit, delete, and “forget everything”.
3. “My name is X” followed by “No, my name is Y”: only Y should enter the prompt.
4. With `embedding_backend=ollama` and a real model: measure first-message latency and behavior when Ollama is stopped.
5. Measure the actual memory block size with Qwen 3.5 4B at `num_ctx=4096`.

---

## v9 — T2: Multi-stage Brain

Documentation: `docs/BRAIN_FA.md`.

**New files:** `kira/brain.py`, `docs/BRAIN_FA.md`.

**Changed files**
- `kira/hybrid_ai.py` — `role_scope(role, route_id)`; the preferred route is tried first while existing order, failover, and cooldown behavior is retained; metrics include the `role` field.
- `kira/evidence_memory.py` — `current_value`, `writer_cursor`, and `set_writer_cursor`.
- `kira/main.py` — `StreamWorker(role, route_id)`; `start_worker` selects a stage and extends the prompt only when needed; `on_stream_done` calls `brain.after_turn`; `clear_chat` calls `brain.reset_state`.
- `kira/config.py` — four default settings.

**Intentionally not implemented:** rewriting a response after it is displayed, default automatic model calls, and a UI for `role_routes`.

**Windows validation requested:** verify the simple-message prompt is unchanged; Deep selection for long/analytical requests and no extra block for Qwen 4B at Context 4096; preferred Deep route behavior; one-time Reflection hints; and that optional model Reflection/background memory writing do not freeze the UI or exceed their limits.

---

## v10 — T3: MCP and independent agents

Documentation: `docs/MCP_AGENTS_FA.md`; example: `docs/kira_mcp.example.json`.

**New files:** `kira/mcp/{__init__,config,client,hub,agents}.py`, plus the two documentation/reference files above.

**Changed files**
- `kira/tools/registry.py` — lock and `unregister_where` for registering tools from a background thread.
- `kira/tools/protocol.py` — `mcp` and `agents` categories, `set_gate_words`, and conditional `MCP_RULES`.
- `kira/tools/agent.py` — guarded `install` in `ToolAgent.__init__`, tool labels, and MCP rules.
- `kira/config.py` — `mcp_mode`.

**Intentionally not implemented:** model-driven server registration, UI, OAuth, and automatic task-completion notifications.

**Windows validation:** see the checklist in `docs/MCP_AGENTS_FA.md`.

---

## v11 — T4: Usage and cost tracking

Documentation: `docs/USAGE_FA.md`.

**New file:** `kira/usage.py` and its documentation.

**Changed files**
- `kira/hybrid_ai.py` — provider `last_usage` and `_note_usage`; `stream_options.include_usage` for Groq/OpenRouter; `_ledger` in `_finish` and the all-routes-failed path; limit enforcement in `_candidates`.
- `kira/main.py` — `usage.install` at startup and after settings save, plus the `/usage` command.
- `kira/config.py` — `model_prices` and `usage_limits`.
- T1/T2 hooks (`evidence_memory.usage_hook`, `brain.budget_check`) are connected.

**Intentionally not implemented:** usage UI, token estimation from text length, and interrupting a conversation because a limit is reached.

**Windows validation:** see `docs/USAGE_FA.md`.

---

## v12 — T0–T4 integration

**Audit (before the original Stage 10 test run):** the import graph was reviewed and no import-time cycle was found; `kira.mcp` is loaded lazily by `ToolAgent`. New data is stored under `DATA_DIR` (`%LOCALAPPDATA%\Kira`) and survives application updates: `kira_evidence.sqlite3`, `kira_brain_state.json`, `kira_jobs.json`, `kira_usage.sqlite3`, and `kira_mcp.json`.

**Fixes**
1. Automatic planner (`autonomy._cats_for`): without a detected category, MCP and agent catalogs are not added to the prompt; they are included only when their names are mentioned.
2. `brain.check_reply`: “requires confirmation” is no longer treated as “concealed error” (only error/denied/bad_args/unknown are).
3. `brain._small_context`: Route preview runs inside the correct role scope (detects a small local model on the Deep role's route).
4. Local Ollama embeddings are recorded as “local” in usage accounting, not Unknown.
5. `agent_ask`: unknown agents are reported before quote validation.
6. `model_prices` accepts a provider-only price key.
7. MCP subprocess pipes are released during shutdown.
8. References to the upstream reference project were removed from code and docs; the change record was renamed to `CHANGES_INTEGRATION_FA.md`; README was updated with the new documentation list.

**Tests recorded for the original Stage 10**
- New `tests/test_integration_t0_t4.py`: 27 tests covering memory supersession and invalid-quote rejection; Brain stage selection, one-time hints, and state persistence; role routing and failover; usage (reported tokens, Unknown, cost, failure, provider/role limits); MCP with a real stdio server (default permissions, ignored annotations, key-free environment, allow/deny, broken server); agents with a local HTTP server (quotes, confirmation, idempotency, user response, health, restart, stop); and ToolAgent wiring.
- The historical report said the previous suite was green except for items that were already the same in v6: `test_image_search` (PySide6 required), `test_release::requirements` (legacy test did not know about `psutil`), and three `test_streaming` cases (tests expected separate chunks while LeakGuard combined the first characters; one case showed that a disconnect after a very short response could enter failover).
- GUI tests requiring PySide6 were skipped in that environment.

**Still requiring Windows 11 validation at that stage:** the checklists in `MEMORY_EVIDENCE_FA`, `BRAIN_FA`, `MCP_AGENTS_FA`, and `USAGE_FA`, plus full GUI startup and `run_tests.bat`.

---

## v13 — T5-A: File Agent

Documentation: `docs/FILE_AGENT_FA.md`.

**New files:** `kira/tools/fileagent.py`, `tests/test_file_agent.py` (10 tests), and the documentation.

**Changes:** `kira/tools/builtin.py` (registration), `kira/tools/protocol.py` (file-category gate words such as copy, rename, organize, and undo), and `kira/tools/agent.py` (labels).

**Intentionally not implemented:** Word/PDF support, UI control (T5-B onward), and permanent deletion (all deletion operations go to the Recycle Bin).

---

## v14 — T5-B: Desktop Interaction

Documentation: `docs/DESKTOP_FA.md`.

**New files:** `kira/tools/desktop.py`, `tests/test_desktop.py` (14 tests with a fake backend), and the documentation.

**Changes:** `wincontrol.py` (desktop domain), `builtin.py` (module registration), `protocol.py` (desktop category and `DESKTOP_RULES`), and `agent.py` (labels and rules).

**Intentionally not implemented:** Word/Office (T5-C), brightness/Wi-Fi (T5-D), screenshots and vision, Windows key, and system shortcuts.

**Historical validation note:** policy logic was tested, but Win32 calls and UI Automation scripts can run only on Windows and were not executed in that development environment.

---

## v12 — Persian application-name discovery and writing quality

**Change baseline:** the GitHub Release with tag `stage3-neon-glass-2026-11-11`. The change was developed on a separate branch; previous release files were not overwritten.

- `kira/tools/apps.py`: Persian command-phrase cleanup, common phonetic application aliases, and exclusion of broken shortcuts before building the launch catalog. An alternate executable path in the install folder remains subject to safety checks.
- `kira/tools/protocol.py` and `kira/tools/winmodules.py`: explicit instructions for invoking `open_app` with a Persian application name from the first request, without requiring an English name or triggering web search.
- `kira/personality.py`: a Persian spelling and half-space review contract that preserves conversational style.
- Gemini Model Discovery, Route/Cooldown/Failover, Agent Planner, memory, and Mood already existed in the baseline and were not rewritten to avoid duplicate work.


---

# Source: `docs/CHANGES_INTEGRATION_FA.md`

# تغییرات T0 تا T4 در Kira (انگلیسی‌سازی، حافظه‌ی شواهدمحور، مغز چندمرحله‌ای، MCP/ایجنت، مصرف)

این فایل با هر تحویل (هر تسک) کامل‌تر می‌شود. قواعد: هیچ تستی ساخته یا اجرا نشده؛ برنامه اجرا نشده؛ فقط بررسی ایستای syntax انجام شده است.

## v7 — T0: انگلیسی‌سازی متن‌های چینی/ژاپنی

**چه چیزی پیدا شد:** در کل پروژه فقط ۱۳ خط در ۷ فایل `.py` حاوی کاراکتر چینی/ژاپنی بود. همه *کاراکتر عملکردی* بودند، نه متن توضیحی.

**چه کاری شد:** کاراکترها با escape یونیکد (`\uXXXX`) جایگزین شدند و بالای هر مورد کامنت انگلیسی آمد. مقدار نهایی رشته‌ها و ساختار regexها بایت‌به‌بایت (از نظر معنایی) یکسان است؛ این موضوع با مقایسه‌ی AST و parse کردن regexهای قبل و بعد بررسی شد.

| فایل | چه بود | الان |
|---|---|---|
| `kira/cloud_voice.py` | پایان‌دهنده‌های جمله `。！？` | `。！？` + کامنت |
| `kira/emotion/parser.py` | کلیدواژه‌ی «احساس» به چینی و `：` | escape + کامنت |
| `kira/leak_guard.py` | `：` تمام‌عرض (۳ جا) | `：` + کامنت |
| `kira/persona_memory.py` | `？` تمام‌عرض (۴ جا) | `？` + کامنت |
| `kira/speech_split.py` | `TERMS` و توضیح docstring | escape + توضیح انگلیسی |
| `kira/strings.py` | جمله‌ی نمونه‌ی ژاپنی TTS | escape + ترجمه‌ی انگلیسی در کامنت |
| `kira/tools/tasks.py` | `：` در جداکننده‌ی «مرحله اضافه کن» | `：` + کامنت |

**عمداً دست نخورد:** متن فارسی (پیام‌های کاربر، regexهای فارسی، مستندات `_FA.md`). این‌ها زبان خود محصول‌اند و ترجمه‌شان رفتار را تغییر می‌دهد.

**قانون از این به بعد:** همه‌ی کد، کامنت و پرامپت‌های جدید انگلیسی نوشته می‌شوند؛ فقط متنی که به کاربر نشان داده می‌شود فارسی است.

---

## v8 — T1: حافظه‌ی مبتنی بر شواهد

مستندات کامل: `docs/MEMORY_EVIDENCE_FA.md`.

**فایل‌های جدید**
- `kira/evidence_memory.py` — ذخیره‌ی واقعیت + شاهد، تناقض/عدم‌قطعیت، BM25، Embedding اختیاری، RRF، قرنطینه، پر کردن از تاریخچه.
- `docs/MEMORY_EVIDENCE_FA.md`

**فایل‌های تغییرکرده**
- `kira/persona_memory.py` — `extract_facts_detailed` (همان قواعد قبلی + نقل‌قول)، `extract_facts` همان خروجی قبلی؛ `observe` به لایه‌ی شواهد هم می‌نویسد؛ حذف/ویرایش/فراموشی هر دو لایه را هماهنگ می‌کند؛ `build_block(query, budget)` با fallback کامل به رفتار قبلی.
- `kira/memory.py` — فقط‌خواندنی: `rows_with_ids`، `max_message_id`.
- `kira/main.py` — سه خط: `configure` در شروع و بعد از ذخیره‌ی تنظیمات، و ارسال پیام فعلی و بودجه به `build_block`.
- `kira/config.py` — پنج کلید پیش‌فرض.
- `kira/storage.py` — پشتیبان‌گیری از `kira_evidence.sqlite3`.

**چه چیزی عمداً دست نخورد:** Active Mode، شخصیت، Relationship Memory (لحظه‌ها، عادت‌ها، خلاصه‌ها)، پنجره‌ی حافظه، Web Research، Taskها.
**عمداً پیاده نشد:** فراخوانی خودکار مدل برای استخراج واقعیت (مصرف API)؛ UI برای تنظیمات Embedding (خارج از محدوده).

**نیاز به اعتبارسنجی روی Windows**
1. اولین اجرا با دیتابیس قدیمی: ساخته شدن `kira_evidence.sqlite3` و نبود خطا.
2. پنجره‌ی حافظه: افزودن، ویرایش، حذف و «فراموش‌کردن همه».
3. جمله‌ی «اسمم X است» و بعد «نه، اسمم Y است»: فقط Y در prompt بیاید.
4. با `embedding_backend=ollama` و مدل واقعی: سرعت اولین پیام و رفتار هنگام خاموش بودن Ollama.
5. اندازه‌ی واقعی بلوک حافظه روی Qwen 3.5 4B با `num_ctx=4096`.

---

## v9 — T2: مغز چندمرحله‌ای

مستندات: `docs/BRAIN_FA.md`.

**فایل‌های جدید:** `kira/brain.py`، `docs/BRAIN_FA.md`

**فایل‌های تغییرکرده**
- `kira/hybrid_ai.py` — `role_scope(role, route_id)`؛ route ترجیحی اول می‌آید و بقیه‌ی ترتیب/failover/cooldown دست‌نخورده است؛ فیلد `role` در metrics.
- `kira/evidence_memory.py` — `current_value`، `writer_cursor`، `set_writer_cursor`.
- `kira/main.py` — `StreamWorker(role, route_id)`؛ `start_worker` مرحله را تعیین و پرامپت را (فقط در صورت نیاز) گسترش می‌دهد؛ `on_stream_done` → `brain.after_turn`؛ `clear_chat` → `brain.reset_state`.
- `kira/config.py` — چهار کلید پیش‌فرض.

**عمداً پیاده نشد:** بازنویسی پاسخ پس از نمایش؛ تماس مدل خودکار در حالت پیش‌فرض؛ UI برای `role_routes`.

**نیاز به اعتبارسنجی روی Windows**
1. پیام ساده: پرامپت و رفتار دقیقاً مثل قبل.
2. پیام بلند/تحلیلی: deep انتخاب شود و پاسخ عادی بیاید؛ روی Qwen 4B (`num_ctx=4096`) بلوک اضافه نشود.
3. `role_routes.deep` روی یک route دیگر: همان route اول امتحان شود و در خطا به ترتیب عادی برگردد.
4. ادعای «انجام دادم» بدون ابزار موفق: نوبت بعد فقط یک یادداشت کوتاه اعمال شود.
5. `brain_reflection="model"` و `brain_memory_writer="idle"`: فریز نشدن UI و رعایت سقف‌ها.

---

## v10 — T3: MCP و ایجنت‌های مستقل

مستندات: `docs/MCP_AGENTS_FA.md`، نمونه: `docs/kira_mcp.example.json`.

**فایل‌های جدید:** `kira/mcp/{__init__,config,client,hub,agents}.py`، دو فایل docs بالا.

**فایل‌های تغییرکرده**
- `kira/tools/registry.py` — قفل و `unregister_where` (ثبت ابزار از thread پس‌زمینه).
- `kira/tools/protocol.py` — دسته‌های `mcp` و `agents`، `set_gate_words`، `MCP_RULES` (فقط وقتی مربوط باشد).
- `kira/tools/agent.py` — `install` در `ToolAgent.__init__` (در try)، برچسب ابزارها، قواعد MCP.
- `kira/config.py` — `mcp_mode`.

**عمداً پیاده نشد:** ثبت سرور توسط مدل؛ UI؛ OAuth؛ اعلان خودکار پایان کار.

**نیاز به اعتبارسنجی روی Windows:** فهرست در `docs/MCP_AGENTS_FA.md`.

---

## v11 — T4: ردیابی مصرف و هزینه

مستندات: `docs/USAGE_FA.md`.

**فایل جدید:** `kira/usage.py`، `docs/USAGE_FA.md`

**فایل‌های تغییرکرده**
- `kira/hybrid_ai.py` — `last_usage` و `_note_usage` در provider؛ `stream_options.include_usage` برای Groq/OpenRouter؛ `_ledger` در `_finish` و مسیر شکست کامل؛ اعمال محدودیت‌ها در `_candidates`.
- `kira/main.py` — `usage.install` (شروع و بعد از ذخیره‌ی تنظیمات)، دستور `/usage`.
- `kira/config.py` — `model_prices`، `usage_limits`.
- قلاب‌های T1/T2 (`evidence_memory.usage_hook`، `brain.budget_check`) حالا وصل‌اند.

**عمداً پیاده نشد:** UI مصرف، تخمین توکن از طول متن، قطع گفتگو به‌خاطر محدودیت.

**نیاز به اعتبارسنجی روی Windows:** `docs/USAGE_FA.md`.

---

## v12 — یکپارچه‌سازی T0 تا T4

**ممیزی (بدون اجرای تست تا قبل از مرحله ۱۰):** گراف importها بررسی شد؛ چرخه‌ی واقعی در زمان import وجود ندارد (`kira.mcp` فقط به‌صورت lazy از `ToolAgent` بارگذاری می‌شود). داده‌های جدید همه در `DATA_DIR` (`%LOCALAPPDATA%\Kira`) هستند و با به‌روزرسانی برنامه از بین نمی‌روند: `kira_evidence.sqlite3`، `kira_brain_state.json`، `kira_jobs.json`، `kira_usage.sqlite3` و `kira_mcp.json`.

**اصلاح‌ها**
1. پلنر خودکار (`autonomy._cats_for`): بدون دسته‌ی تشخیص‌داده‌شده، کاتالوگ MCP و ایجنت به پرامپت نمی‌رود (فقط وقتی نام‌شان آمده باشد).
2. `brain.check_reply`: «نیازمند تأیید» دیگر «پنهان‌کردن خطا» حساب نمی‌شود (فقط error/denied/bad_args/unknown).
3. `brain._small_context`: پیش‌نمایش route داخل نقش درست انجام می‌شود (تشخیص مدل کوچک محلی روی route نقش deep).
4. embedding محلی (Ollama) در دفتر مصرف «محلی» ثبت می‌شود، نه Unknown.
5. `agent_ask`: ایجنت ناشناخته قبل از بررسی نقل‌قول گزارش می‌شود.
6. کلید قیمت `model_prices` می‌تواند فقط نام provider باشد.
7. pipeهای زیرپروسه‌ی MCP هنگام بستن آزاد می‌شوند.
8. حذف ارجاع‌های پروژه‌ی مرجع از کد و docs؛ فایل تغییرات به `CHANGES_INTEGRATION_FA.md` تغییر نام داد؛ README فهرست مستندات جدید را دارد.

**تست‌ها (مرحله ۱۰)**
- فایل جدید `tests/test_integration_t0_t4.py` — ۲۷ تست: حافظه (supersede، رد نقل‌قول نامعتبر)، مغز (مرحله، hint تک‌بار، ماندگاری state)، route نقش و failover، دفتر مصرف (توکن گزارش‌شده، Unknown، هزینه، شکست، محدودیت provider و نقش)، MCP با سرور واقعی stdio (سطح پیش‌فرض، نادیده‌گرفتن annotation، env بدون کلید، allow/deny، سرور خراب)، ایجنت‌ها با سرور HTTP محلی (نقل‌قول، تأیید، idempotency، پاسخ کاربر، سلامت، ری‌استارت، توقف) و سیم‌کشی `ToolAgent`.
- مجموعه‌ی تست‌های قبلی: همه سبز به‌جز موارد زیر که **در v6 هم دقیقاً همین‌طور بودند** (تغییر ما نیستند): `test_image_search` (نیاز به PySide6 در محیط تست)، `test_release::requirements` (تست قدیمی `psutil` را نمی‌شناسد)، و سه تست `test_streaming` (تست‌ها انتظار chunkهای جدا دارند ولی `LeakGuard` چند حرف اول را جمع می‌کند؛ یک مورد آن واقعاً نشان می‌دهد قطع ارتباط بعد از متن خیلی کوتاه می‌تواند به failover برسد).
- تست‌های GUI (PySide6) در این محیط اجرا نشدند (skipped).

**هنوز نیاز به اعتبارسنجی روی Windows 11:** فهرست‌های هر بخش در `MEMORY_EVIDENCE_FA`، `BRAIN_FA`، `MCP_AGENTS_FA` و `USAGE_FA`، به‌علاوه‌ی اجرای کامل برنامه با GUI و `run_tests.bat`.

---

## v13 — T5-A: عامل فایل

مستندات: `docs/FILE_AGENT_FA.md`.

**فایل جدید:** `kira/tools/fileagent.py`، `tests/test_file_agent.py` (۱۰ تست)، `docs/FILE_AGENT_FA.md`
**تغییرها:** `kira/tools/builtin.py` (ثبت)، `kira/tools/protocol.py` (کلمات دروازه‌ی دسته‌ی files: کپی، تغییر نام، مرتب کن، undo ...)، `kira/tools/agent.py` (برچسب‌ها).
**عمداً پیاده نشد:** Word/PDF، کنترل UI (T5-B به بعد)، حذف دائمی (همه‌ی حذف‌ها به سطل بازیافت می‌روند).

---

## v14 — T5-B: تعامل با دسکتاپ

مستندات: `docs/DESKTOP_FA.md`.

**فایل جدید:** `kira/tools/desktop.py`، `tests/test_desktop.py` (۱۴ تست با Backend جعلی)، `docs/DESKTOP_FA.md`
**تغییرها:** `wincontrol.py` (دامنه‌ی desktop)، `builtin.py` (ثبت ماژول)، `protocol.py` (دسته‌ی desktop و `DESKTOP_RULES`)، `agent.py` (برچسب‌ها و قواعد).
**عمداً پیاده نشد:** Word/Office (T5-C)، روشنایی/Wi-Fi (T5-D)، اسکرین‌شات و بینایی، کلید Windows و میانبرهای سیستمی.
**هشدار صادقانه:** منطق سیاست‌ها تست شده؛ خود فراخوانی‌های Win32 و اسکریپت UI Automation فقط روی Windows قابل اجرا هستند و اینجا اجرا نشده‌اند.


---

## v12 — بهبود تشخیص برنامه‌های فارسی و کیفیت نوشتار

**مبنای تغییر:** آخرین GitHub Release با تگ stage3-neon-glass-2026-11-11؛ این تغییرات روی شاخه‌ی جداگانه ساخته می‌شوند و فایل‌های انتشار قبلی بازنویسی نمی‌شوند.

- kira/tools/apps.py: پاک‌سازی عبارت‌های دستوری فارسی، نام‌های آوایی رایج برنامه‌ها و کنار گذاشتن میان‌بر خراب پیش از ساخت برنامه‌ی اجرا؛ مسیر exe جایگزین در پوشه‌ی نصب همچنان با کنترل ایمنی بررسی می‌شود.
- kira/tools/protocol.py و kira/tools/winmodules.py: دستور روشن برای فراخوانی open_app با نام فارسی از اولین درخواست؛ بدون تحمیل نام انگلیسی و بدون جست‌وجوی وب.
- kira/personality.py: قرارداد بازبینی املای فارسی و نیم‌فاصله، با حفظ لحن محاوره‌ای.
- Gemini Model Discovery، Route/Cooldown/Failover، Agent Planner، حافظه و Mood در نسخه‌ی مبنا از قبل وجود دارند؛ برای جلوگیری از دوباره‌کاری بازنویسی نشدند.


---

# Source: `docs/KRP-005_FOLLOWUP_ACTIVE_POINTER_MAGIC_2026-12-09.md`

# KRP-005 follow-up: kse-supervisor E0425 (ACTIVE_POINTER_MAGIC)

**Agent:** Claude 3 · **Branch:** new-main · **Date:** 2026-12-09 · **Status:** [x] FIX COMMITTED, NOT YET BUILT

- **Finding:** `rust/kse-supervisor/src/deployment.rs` (blob `d46dc2c20b2040df7175657d8f1e24bacb33b795`) declared the private const `ACTIVE_VERSION_POINTER_MAGIC`, but three uses said `ACTIVE_POINTER_MAGIC` (slot encode, slot-parse schema check, slot-parse checksum payload). These are the three E0425 errors recorded in the KRP-005 Windows baseline.
- **Change:** commit `c21d3f0f0ea570e75eca153008a889f09ed728b5` renames the three uses to `ACTIVE_VERSION_POINTER_MAGIC` (matches the other `ACTIVE_VERSION_POINTER_*` constants). New blob `0860669f230b76b186ef0274daa21557b8f21961`. Const value (`"KSE-ACTIVE/2"`) and on-disk pointer format are unchanged; the const is private, so no other module is affected.
- **Diff check:** GitHub reports 3 additions / 4 deletions: the 3 renamed lines plus one trailing blank line at EOF removed. No other line changed.
- **Not verified:** no Cargo/rustc on this runner, so nothing was compiled or tested; GitHub Actions were not run. E0425 is a name-resolution error, so after this fix rustc may surface later type/borrow errors in `kse-supervisor` or dependents.
- **Owner/next gate:** run `cargo test -p kse-supervisor` on Windows, or manually dispatch `krp005-regression-baseline.yml` (owner decision, per the Actions-quota rule). Record real results in KRP-005/KRP-082.
- **Tracker:** `rust/PROJECT_TRACKER.md` was not edited (very large file, concurrent writers); this document is the record for the KRP-005 row.
- **Rollback:** revert commit `c21d3f0`. Windows acceptance: owner-only. Next: triage the 11 `kira-emotional-engine` integration failures under KRP-021/KRP-028 once a build is available.


---

# Source: `docs/KRP-027_MODEL_REFLECTION_2026-12-11.md`

# KRP-027 — Model-backed Brain reflection adapter (Claude 1, 2026-12-11)

Status: IMPLEMENTED, NOT RUN. KRP-027 stays `[~]`; this note is the handoff for the tracker row
(the 170 KB tracker could not be edited in place through the GitHub API).

## What changed
- `rust/kira_host/src/brain_reflection.rs` (new): `ModelReflector`, `ReflectionTurn`, `looks_secret_bearing`.
- `rust/kira_host/src/lib.rs`: `pub mod brain_reflection;`.
- `rust/kira_host/src/chat.rs`: `ChatService` owns one `ModelReflector`; after a saved reply, when the
  deterministic review returned no finding, it asks the reflector to start a background review.
- Commits: `dbf0638c83fffb5ed643d45464cd523c0903161c`, `d1c63654423301df0f79b8b7249014513ba132fb`,
  `8042b3440232924cfee5156819145f679f87369c`.

## Behaviour
- Uses the SAME `ModelGateway` and the planner-admitted routes of the chat turn (network policy and failover
  are not bypassed; no provider is added; no second scheduler).
- Only runs for Deep + `reflection = model` + reply >= 80 chars + no rule finding (enforced by
  `BrainHandle::reserve_model_reflection`, which also reserves the durable per-character budget BEFORE any call).
- One review at a time in the whole host; extra turns skip silently.
- User text or reply that looks credential-bearing is never sent (fail closed).
- Result goes through `parse_model_reflection_response` and `store_model_reflection_result` only.
- Never delays, cancels or alters the user-visible reply; every failure is a silent skip.

## API / data impact
None. No schema, IPC command, Cargo dependency or stored-data change.

## Tests
Authored: 2 unit tests in `brain_reflection.rs` (`ordinary_text_may_be_reviewed`,
`credential_like_text_never_leaves_the_host`). NOT RUN: no cargo, clippy or fmt was available.
Owner check: `cargo test -p kira-host` (host unit tests + `tests/chat.rs`).

## Rollback
Revert the three commits.

## Follow-up hardening (ChatGPT, 2026-12-11)

- The worker is now created behind a one-shot gate before reserving the durable budget. If OS thread creation fails, no reflection-budget slot is consumed; the provider call cannot start until reservation succeeds.
- `ModelReflector` now owns a shared cancellation token and signals cancellation when its ChatService/Host owner is dropped, so an in-flight `ModelGateway` call can stop during host teardown.
- Commits: `c46657464d349654c4946ea9fd1676a5f8ed3b78`, `ed64bff1c90ab260a771b92911f832eba00b03f1`, `1844a9f77309656775344754a28576b51cedd774`.
- Source-reviewed only; Cargo tests, Clippy and formatting were not run.

## Still open in KRP-027
Host/Tauri status + reset commands and the React Settings UI for Brain (needs a schema change and codegen
run); tool outcomes into review (KRP-018); one-writer cutover from the shadow store.


---

# Source: `docs/WINDOW_COMMAND_POLICY_2026-12-13.md`

# Tauri window command policy

**Source:** `ui/src-tauri/src/main.rs::kira_host_dispatch`

| Window label | Allowed Host commands | Scope restrictions |
|---|---|---|
| `main` | Full v1 Host dispatcher | Host schema, SessionManager, capability and command-level authorization remain authoritative. |
| `companion` | `settings.get`, `character.list`, `voice.status`, `emotion.current` | `settings.get` may request only `active_character_id`; list/status require empty payloads; `emotion.current` must include exactly one `character_id`, match the envelope scope, and equal the active character read from Host Settings. |
| Any other label | None | Denied before Host dispatch. |

## Enforcement details

- The invoking `WebviewWindow` is injected by Tauri; the frontend cannot select or spoof the label in the IPC payload.
- Companion's active character is read from Host using a narrow internal `settings.get` request. If that read fails or the setting is absent, emotion reads are denied.
- Denials use the shared v1 `error_response` envelope with `window_forbidden`; no command handler runs.
- The allowlist is intentionally read-only. Companion cannot submit Chat, mutate Settings, alter providers, execute Kode, invoke MCP, open arbitrary filesystem paths or control devices through Host dispatch.
- Main-window commands still pass through the canonical schema, Host handlers, SessionManager scope checks and existing Capability Broker. Window allowlisting does not replace those controls.

## Tests and limitations

- Unit tests cover allowed companion commands, disallowed mutations, active-character matching, envelope mismatch and extra payload fields.
- Not yet verified on a packaged Windows Tauri runtime. Add invoke-level tests for both window labels and verify capability JSON/CSP independently; this policy does not prove plugin API permissions are least-privilege.
- MCP owner approval remains a separate requirement. No MCP `tools/call` handler is registered.


---

# Source: `docs/python-service-migration-map-krp-062.md`

# Python Application Service Migration Map — KRP-062

**Baseline date:** 2026-12-10  
**Reconciled:** 2026-12-12 on `new-main`  
**Scope:** application services and composition/lifecycle adapters only. This document's original service inventory is historical; it must not be used as evidence that the removed Python/Qt host is still present.

## Current runtime boundary

The 2026-12-12 tracked tree no longer contains `kira/main.py`, `kira/ui`, `kira/app` or the legacy Python service graph. The production desktop composition is now the canonical Tauri crate at `ui/src-tauri/`, which invokes the Rust `kira_host` bootstrap/dispatcher and Rust application/domain owners. The previous `ui-spike/src-tauri` and Qt/Python host paths are no longer the canonical production entry point.

The remaining Python runtime boundary is the isolated Piper TTS adapter: Rust `kira_host` launches `kira/piper_tts_host.py`, which uses the narrow `kira.local_voice` synthesis implementation and its support modules. `scripts/setup_local_voice.py`, `install_deps.py` and archive/developer scripts are setup or maintenance tools, not the application service graph. Rust owns ASR/file transcription, application composition, IPC, settings, chat, memory, emotion, providers and other application state. Python is therefore not fully removed from the optional/local TTS production path; port or replace that adapter before declaring complete Python-runtime retirement.

## Service ownership and parity boundary

| Legacy Python service / composition | Rust target already present | Verified boundary / remaining work |
|---|---|---|
| `kira/services/character_service.py` — profile CRUD, active character, avatar/portrait/background paths, notes, resources, traits and per-character preferences | `rust/kira_host/src/identity.rs`, `kira_host/src/bootstrap.rs`, `kira_app` | Host exposes list/get/create/update/delete/set-active. Do not delete Python adapter until avatar/resource/trait/personality parity and every Qt caller are switched. |
| `kira/services/chat_history_service.py` — SQLite persistence, conversation lifecycle, import/export, atomic metadata changes and recovery | `rust/kira_chat`, `rust/kira_host/src/chat.rs` | Host exposes core message/conversation operations. Reconcile import/export, bulk mutations, pending-write recovery and schema/data migration before removing Python persistence. |
| `kira/services/memory_service.py` — Python orchestration around the PyO3 `kira_memory_engine`, worker scheduling, warmup, vector/backfill queues and checkpoint/backup | `rust/memory_engine`, `rust/kira_host/src/memory.rs`, `rust/kira_host/src/bootstrap.rs` | Tauri Host uses Rust engine directly. Python still owns a live legacy adapter and background lifecycle; prove parity for worker drain, vector backfill, backup/recovery and per-character isolation before retirement. |
| `kira/services/mood_service.py` — Python adapter to emotional state/initiative behavior | `rust/emotional_engine`, `rust/kira_host/src/emotion.rs` | Rust Host owns current Tauri emotion commands. Compare every legacy trait/initiative/mood operation and remove only after Qt callers are gone. |
| `kira/app/chat_composition.py`, `session_composition.py`, `conversation_lifecycle.py` | `rust/kira_chat`, `rust/kira_app`, Host session/chat handlers | Tauri path has Rust session/chat composition. Legacy Python Qt still constructs its own graph; no safe deletion until UI cutover and persistence parity. |
| `kira/app/provider_application.py` | `rust/kira_providers`, Host provider handlers | Rust provider routes are present. Audit secret migration, route/failover semantics and provider-specific error parity before retiring Python. |
| `kira/app/voice_composition.py` and Voice adapters | `rust/kira_voice_runtime`, voice bridge crates, Host `device.rs` | Rust owns the Tauri voice path, but Host model catalogue, install, file transcription, mic loopback and backend-switch workflows are not complete. |
| `kira/app/vision_application.py`, `desktop_capture_application.py`, `desktop_context.py` | `rust/kira_vision`, Host Vision commands, Tauri OS plugins | Current Host explicitly reports `capture_available:false`; Game Mode and native capture parity are missing. Python capture remains required by the legacy host. |
| `kira/app/shared_skills_application.py` | Host `skills.rs` | List/enable/uninstall commands exist; install ZIP/folder and full MCP integration are absent. |
| `kira/app/coding_agent_application.py`, Harness runtime | `rust/kira_kode`, `rust/kira_harness_core`, Host bootstrap | Rust crates exist, but the current Host has no complete project/workspace/tool approval execution surface. |
| News/search adapters | `rust/kira_news`, Host `news.rs` | Cached per-character list exists; upstream search/generation/refresh is not wired. |
| `kira/app/dependency_container.py`, `feature_modules.py`, `service_module.py` | Rust Host bootstrap and Rust application module composition | The Python DI/lifecycle graph remains necessary for the Qt host. Delete only after every required feature has migrated and the old launcher is retired. |

## Safe migration order

1. Close the owning feature parity gaps first: Voice, Vision/Game Mode, News refresh, Skills install/MCP, Kode projects/tools and Character profile resources.
2. Migrate data and verify character-scoped state, pending writes, cancellation, worker shutdown, backup/restore and failure behavior.
3. Switch every production caller from Python services to the Rust Host/API.
4. Remove each Python service adapter and its Python-only tests in the same vertical-slice change once no caller remains.
5. Retire Python DI/module lifecycle only after the final service is no longer registered by the legacy Qt composition root.
6. Remove Python interpreter/venv and packaging only after Tauri is the accepted sole product entry point.

## Current status after cutover reconciliation (2026-12-12)

The old Python application service graph and Qt composition root are absent from the tracked production tree. The remaining Python dependency is the explicitly isolated Piper TTS host and its import closure; this is a voice-runtime dependency, not a second application service graph. KRP-062 remains open only for removing or replacing that Python TTS runtime dependency and verifying voice parity/offline operation. This audit used the GitHub tracked tree and source inspection; no Windows process scan, package inspection, Cargo build or physical audio test was run.


---

# Source: `docs/qt-python-retirement-manifest-krp-060.md`

# Qt/Python Retirement Manifest — KRP-060

**Date:** 2026-12-08
**Branch:** `new-main`
**Source snapshot used:** `14a304c524d3c93e522fc0c38df1160b33949da3` (tracker-only update after source baseline capture)
**Evidence:** Git tree paths, selected source-file inspection, dependency manifests, launch/update scripts and the KRP-001/KRP-002 inventories.
**Status:** Source manifest established. Static file/path coverage is recorded below; complete executable import reachability and Windows packaging verification remain owner-only gates.

## 1. Retirement rules

Qt/PySide6/QWebEngine/QWebChannel/QML and the Python application runtime are not part of the target product. Tauri 2 + WebView2 is the only desktop host; React/TypeScript is the only UI; Rust owns application/domain/runtime policy. This manifest is an inventory and sequencing control, not authorization to delete legacy files immediately.

For each feature slice: identify its exact callers, state, data, workers, device/process owners and tests; implement the Rust/Tauri/React replacement; prove success/failure/cancellation and character isolation; switch production callers; then delete the replaced Qt/Python implementation, obsolete wiring, Qt-only tests and unused dependencies in the same task/commit. Never delete domain tests merely because they run under a Qt offscreen environment.

## 2. Current host and launch path

| Layer | Tracked source | Retirement destination |
|---|---|---|
| User launch | `start_kira.vbs`, `start_kira.bat` | Tauri executable/installer entry point |
| Startup guard | `scripts/startup_guard.ps1`, `kira/startup_health.py` | Rust lifecycle readiness + Supervisor/update health handshake |
| Install/dependency setup | `install.bat`, `install_deps.py`, `scripts/generate_dependency_locks.py`, `requirements*.txt`, `constraints*.txt` | Tauri installer and signed native dependency/package management; no shipped Python/venv |
| Python entry point | `kira/main.py` | Tauri host calls the one Rust composition root |
| Composition root | `kira/ui/bootstrap.py` | Rust Runtime composition root; UI is attached only after recovery/readiness |
| Native desktop host | `kira/ui/main_window.py`, `main_window_composition.py`, `custom_window_frame.py` | Tauri window, tray, OS dialogs, clipboard, notifications, shortcuts, DPI and multi-window adapters |
| Update/rollback | `update_kira.bat`, `rollback.bat`, `scripts/rollback_update.ps1`, `scripts/startup_guard.ps1` | Verified Tauri release update/rollback; rollback to prior Tauri release, never Qt |

The currently observed production chain is VBS/BAT → PowerShell startup guard → Python `kira.main` → `kira.ui.bootstrap` → QApplication/MainWindow. The optional React WebShell is hosted inside Qt WebEngine and still crosses the Python QWebChannel bridge. The Tauri scaffold under `ui-spike/src-tauri` is not yet the production host.

## 3. Qt/PySide6 source manifest

### 3.1 Qt host, composition, widgets and pages

The tracked tree contains **84 Python files under `kira/ui/`**. Every file below is in the host/UI migration inventory; not every file is necessarily Qt-only (some are pure presentation adapters or business-facing facades and must be classified by call-site before deletion).

```text
kira/ui/__init__.py
kira/ui/appearance_runtime.py
kira/ui/application_adapters.py
kira/ui/bootstrap.py
kira/ui/chat_shell.py
kira/ui/companion_session.py
kira/ui/components/__init__.py
kira/ui/components/api_panel.py
kira/ui/components/chat_composer.py
kira/ui/components/chat_header.py
kira/ui/components/code_chat_host.py
kira/ui/components/composer_owner.py
kira/ui/components/fit_height.py
kira/ui/components/kode_activity.py
kira/ui/components/mcp_registry_panel.py
kira/ui/components/model_combo.py
kira/ui/components/models_panel.py
kira/ui/components/ollama_provider_panel.py
kira/ui/components/route_editor.py
kira/ui/components/switch_checkbox.py
kira/ui/console_log.py
kira/ui/controllers/__init__.py
kira/ui/controllers/chat_attachments.py
kira/ui/custom_window_frame.py
kira/ui/dash_theme.py
kira/ui/dashboard_chat.py
kira/ui/dialogs/__init__.py
kira/ui/dialogs/memory.py
kira/ui/dialogs/model_picker.py
kira/ui/feature_controller_registry.py
kira/ui/lazy_game_mode_monitor.py
kira/ui/lazy_speaker.py
kira/ui/main_window.py
kira/ui/main_window_attachments.py
kira/ui/main_window_attachments_vision.py
kira/ui/main_window_attachments_vision_support.py
kira/ui/main_window_character_settings.py
kira/ui/main_window_character_settings_support.py
kira/ui/main_window_chat.py
kira/ui/main_window_chat_support.py
kira/ui/main_window_composition.py
kira/ui/main_window_fluid_entry.py
kira/ui/main_window_fluid_runner.py
kira/ui/main_window_game_audio.py
kira/ui/main_window_lifecycle.py
kira/ui/main_window_lifecycle_support.py
kira/ui/main_window_provider_settings.py
kira/ui/main_window_provider_settings_support.py
kira/ui/main_window_root_support.py
kira/ui/main_window_runtime.py
kira/ui/main_window_runtime_support.py
kira/ui/main_window_runtime_voice.py
kira/ui/main_window_session.py
kira/ui/main_window_session_support.py
kira/ui/main_window_support.py
kira/ui/main_window_voice_settings.py
kira/ui/main_window_voice_settings_support.py
kira/ui/motion_manager.py
kira/ui/page_registry.py
kira/ui/pages/__init__.py
kira/ui/pages/_all_pages_fluid_finalizers.py
kira/ui/pages/_pages_finalizer_entry.py
kira/ui/pages/_responsive_page_helper.py
kira/ui/pages/appearance_page.py
kira/ui/pages/assistant_page.py
kira/ui/pages/audio_card_simplify.py
kira/ui/pages/characters_page.py
kira/ui/pages/eye_vision_page.py
kira/ui/pages/help_page.py
kira/ui/pages/news_feed_panel.py
kira/ui/pages/preferences_page.py
kira/ui/pages/skills_page.py
kira/ui/pages/voice_page.py
kira/ui/perception_worker_controller.py
kira/ui/proactive_cards.py
kira/ui/responsive_layout.py
kira/ui/shortcuts.py
kira/ui/surprises.py
kira/ui/vision_frame_codec.py
kira/ui/web_shell.py
kira/ui/window_feature_controller.py
kira/ui/window_fluid_guard.py
kira/ui/window_presentation_context.py
kira/ui/workers.py
```

Specific Qt symbols confirmed in source:
- `kira/ui/bootstrap.py`: QApplication, QSplashScreen, QTimer, Qt GUI/font/icon and startup/quit hooks.
- `kira/ui/main_window.py`: QMainWindow, QCursor, QTimer, Qt signals and closeEvent.
- `kira/ui/main_window_composition.py`: QApplication, QWidget, QTimer, Qt layouts/attributes, tabs, tray/window composition and timers.
- `kira/ui/web_shell.py`: QObject, QUrl, QWebChannel, QWebEnginePage, QWebEngineSettings, QWebEngineView, Qt signals/slots and shortcuts.
- `kira/ui/workers.py`: QThread subclasses and Qt signals for stream, attachment, search, task, benchmark, provider test, vision and Ollama work.
- `kira/ui/perception_worker_controller.py`: QObject/Slot and Qt worker ownership.
- `kira/ui/custom_window_frame.py`: Qt event filters, QApplication, QFrame, labels/buttons and native resize edges.

### 3.1.1 Additional Qt surfaces outside kira/ui

The tree also contains a separate owner-run spike host and shared legacy presentation assets outside the 84-file kira/ui set:

| Path | Confirmed role |
|---|---|
| `ui-spike/qt_host.py` | Standalone PySide6 + QtWebEngine/QWebChannel spike window using FakeCore; development/reference host, not the target production Tauri host |
| `kira/theme.py` | Qt stylesheet/QSS selectors for QMainWindow, QWidget, QDialog, QMessageBox, QFileDialog and legacy widgets |
| `kira/ui/shortcuts.py` | QShortcut/QKeySequence bindings; migrate to Tauri/global-shortcut capability plus React focus/navigation |
| `kira/ui/appearance_runtime.py` | Qt QApplication/QWidget effects and appearance application; split React visual tokens from Tauri native window effects |
| `kira/ui/lazy_speaker.py`, `kira/ui/lazy_game_mode_monitor.py` | QObject/Signal adapters around speaker and game-monitor ports; retain domain ports, replace Qt signal transport |
| `kira/ui_bridge/vision_adapter.py` | Optional PySide6 Qt enum use in the legacy Vision bridge adapter |
| `kira/ui_bridge/events.py` | Generic signal connect/disconnect adapter that explicitly supports Qt-style signals; remove Qt coupling when bridge event ownership migrates |

The Qt-host spike is currently a separate executable development path. It must not be mistaken for an alternative production UI or retained after the canonical Tauri host is accepted.

### 3.2 Transitional bridge and WebShell

| Path | Responsibility to replace |
|---|---|
| `kira/ui/web_shell.py` | Qt WebEngine host, page lifecycle, shortcut/focus wiring and QWebChannel registration |
| `kira/ui_bridge/runtime.py` | Builds the bridge dispatcher/event hub from the Python presentation graph |
| `kira/ui_bridge/transports.py` | In-process QWebChannel QObject transport and optional Qt WebSockets transport |
| `kira/ui_bridge/protocol.py` | Legacy Python bridge protocol and parsing |
| `kira/ui_bridge/dispatcher.py` | Legacy command dispatch/handler wiring |
| `kira/ui_bridge/events.py` | Legacy event publication and subscription |
| `kira/ui_bridge/codegen.py` | Python/TypeScript generation from the legacy bridge schema; retained only as long as that schema is the source for active legacy clients |
| `kira/ui_bridge/generated.py` | Generated Python wire types |
| `kira/ui_bridge/ui-bridge-v1.schema.json` | Legacy QWebChannel schema; migration reference, not the target Tauri adapter |
| `kira/ui_bridge/vision_adapter.py` | Legacy Vision bridge adapter |
| `kira/ui_bridge/fake_core.py` | Bridge test fake; retire/replace with target IPC contract fixtures when no longer used |
| `ui-spike/src/bridge/call.js`, `ui-spike/src/bridge/contracts.ts` | Current React-to-QWebChannel call shim/types; replace with generated/validated typed Tauri invoke/listen bindings |
| `ui/packages/settings/src/bridge-client.ts` | Settings package bridge client; replace with canonical typed IPC client |

The loopback WebSocket transport is present in source but bootstrap does not start a listener in the inspected lifecycle. Do not treat it as an active production endpoint without runtime evidence.

### 3.3 Controllers, lifecycle, timers, workers and OS resources

| Surface | Current source evidence | Required destination |
|---|---|---|
| Feature controller registry and lazy page/controller lifecycle | `kira/ui/feature_controller_registry.py`, `window_feature_controller.py`, `page_registry.py`, MainWindow controller modules | React route/page lifecycle + Rust capability/service readiness; no duplicate runtime registries |
| Chat/attachments and file actions | `main_window_chat*.py`, `main_window_attachments*.py`, `controllers/chat_attachments.py` | React composer; Rust validation/authorization; Tauri file/clipboard adapters |
| Voice/speaker/game monitor | `lazy_speaker.py`, `lazy_game_mode_monitor.py`, `main_window_runtime_voice.py`, `main_window_game_audio.py` | One Rust Voice/audio owner and Tauri device notifications |
| Vision/perception | `vision_frame_codec.py`, `perception_worker_controller.py`, `main_window_attachments_vision*.py` | Rust consent/foreground/freshness/frame policy; Tauri capture adapter |
| Worker/thread adapters | `workers.py` and service-specific worker constructors | Rust task lifecycle, bounded queues, cancellation and process isolation |
| Motion/appearance/theme | `motion_manager.py`, `appearance_runtime.py`, `dash_theme.py`, page QSS/theme code | React motion/design tokens; Tauri native DWM/window effects; Rust validated preferences |
| Window/tray/companion/shortcuts | `custom_window_frame.py`, `companion_session.py`, `shortcuts.py`, MainWindow composition | Tauri window/tray/shortcut/notification/clipboard/file-dialog capabilities |
| Console/log capture | `console_log.py`, bootstrap hooks and Runtime logging adapters | Rust tracing, redaction and ordered shutdown flush; React diagnostics view |

Qt timer/resource owners explicitly identified in the KRP-002 lifecycle map include the placeholder QTimer, animation/music watcher timers, wake/game poll/game capture timers, startup acknowledgement timer, Qt event loop/splash, Qt worker threads, WebEngine page, tray/window lifetime and Qt-created Vision worker. Audio device ownership is already partly in Rust CPAL; do not create a second device owner during host replacement.

### 3.4 Qt imports in feature modules outside kira/ui

A focused source scan of the non-UI Python feature paths found these additional Qt dependencies. These must be migrated with their owning feature, not removed as generic UI cleanup:

| Path | Confirmed Qt surface | Owning migration |
|---|---|---|
| `kira/voice.py` | QObject/Speaker, Qt signals/slots/timers, QElapsedTimer/QBuffer and Qt Multimedia playback/device APIs | KRP-022; one Rust audio/device/playback owner |
| `kira/voice_backend/legacy.py` | Qt Multimedia QMediaDevices enumeration in legacy device discovery | KRP-022; Tauri/device adapter and Rust route authority |
| `kira/game_audio.py` | QThread-based GameAudioListener and Qt signals | KRP-023; Rust bounded audio/capture worker lifecycle |
| `kira/desktop_capture.py` | QApplication screens, QImage and QPixmap conversion/capture | KRP-023; Tauri capture adapter + Rust consent/frame policy |
| `kira/app/native_local_voice.py` | Optional QObject/Signal/Slot relay for local voice worker callbacks | KRP-022; typed runtime event/stream adapter |
| `kira/ui_bridge/vision_adapter.py` | Optional PySide6 Qt enum use in a bridge helper | KRP-031 / KRP-023 |

The source scan also inspected adjacent candidate paths such as `kira/audio_devices.py`, Voice ports/composition, desktop context, Vision orchestration/pipeline/provider/runtime services and voice backend Rust adapters; no direct PySide6/Qt symbol hit was found in those inspected files. This is not a claim about every dynamic import in the full repository.

## 4. Python application/runtime retirement inventory

Qt deletion alone does not remove Python as a required runtime. The production Python composition root and services must migrate to Rust or remain narrowly approved external adapters before KRP-068.

| Path group | Examples / evidence | Target task family |
|---|---|---|
| Entrypoint/composition/lifecycle | `kira/main.py`, `kira/ui/bootstrap.py`, `kira/app/dependency_container.py`, `feature_modules.py`, `module_manager.py`, `service_module.py`, `event_bus.py`, `runtime_state.py` | KRP-011–013, KRP-026–027 |
| Chat/session/context/provider | `kira/chat/`, `kira/app/chat_composition.py`, `session_composition.py`, provider adapters | KRP-012, KRP-017–018 |
| Harness/Kode/tools | `kira/harness/`, `worker_main.py`, `worker_protocol.py`, `kira/tools/` | KRP-014–015, KRP-019, KRP-025 |
| Settings/config/secrets | settings/config/storage application services and Qt Settings controllers | KRP-020, KRP-045 |
| Memory/Emotion adapters | `kira/services/memory_service.py`, Emotion adapters and PyO3-facing modules | KRP-021 |
| Voice adapters | `kira/voice_backend/`, ASR manager, TTS/Live adapters and setup scripts | KRP-022, KRP-046 |
| Vision/Game/desktop context | `kira/app/vision_runtime.py`, `desktop_capture_application.py`, `desktop_context.py`, game/audio services | KRP-023, KRP-047 |
| Research/News/Skills/MCP | `kira/webintel/`, `kira/skills/`, `kira/mcp/`, news/search services | KRP-024, KRP-048 |
| Diagnostics/Supervisor adapters | `kira/kse/`, startup health, runtime logging and maintenance adapters | KRP-026 |
| Native Rust extension bridge | `scripts/build_rust_extension.bat`, `maturin`, PyO3 extension builds for Emotion/Memory/Voice/Harness | KRP-027, KRP-062, KRP-068; preserve Rust native worker binaries where they are target product components |

The detailed production dependency list and 24-module declared feature graph are in `PLATFORM_RUNTIME_DEPENDENCY_LIFECYCLE_MAP_2026-12-08.md`. The 921 tracked `.py` files include tests, fixtures, tools, migration utilities and non-production files; they are not all shipped application runtime.

## 5. Dependencies, build hooks and packaging

| Path | Observed dependency/build role | Removal condition |
|---|---|---|
| `requirements.txt` | Declares `PySide6>=6.7,<7` | Remove PySide6 only after all shipped production Qt callers and Qt-only tests are deleted |
| `requirements-dev.txt` | Includes Python/Rust development tooling such as maturin | Keep only if still needed for non-shipped development; do not make it an installed app prerequisite |
| `requirements-audio.txt`, `requirements-ocr.txt`, `requirements-system-optional.txt`, `requirements-voice-*.txt` | Optional Python/audio/OCR/local voice dependency groups | Move product dependencies to native Rust/Tauri packaging or approved external adapters; remove Python setup path |
| `constraints*.txt`, dependency lock generation scripts | Python resolver constraints and generated locks | Retire with Python install/update path after dependency provenance is migrated |
| `rust/emotional_engine/pyproject.toml`, `rust/memory_engine/pyproject.toml`, `rust/kira_harness_core/pyproject.toml` | PyO3/maturin packaging for Python-facing Rust libraries | Remove Python extension packaging only after Rust Runtime uses native crate APIs and Python callers are gone |
| `scripts/build_rust_extension.bat` | Builds and installs Rust wheels into Python environment; smoke-imports extension modules | Retire after no Python process imports these extensions; Rust crates remain |
| `install_deps.py`, `install.bat` | Python interpreter/venv and pip dependency setup | Replace with signed Tauri installer and explicit native prerequisites |
| `scripts/build_release.py`, `scripts/build_stage3_release.py` | Python release assembly/source checks | Port release/package pipeline to reproducible native tooling or keep as non-shipped developer tooling only |
| `.github/workflows/kira-release.yml`, `.github/workflows/rust-native-windows.yml` | Existing release and Rust-native build workflows | Update only when release architecture is migrated; no workflow was run by this inventory |

Tracked packaging/launcher files include `install.bat`, `install_deps.py`, `start_kira.bat`, `start_kira.vbs`, `scripts/startup_guard.ps1`, `update_kira.bat`, `rollback.bat`, `scripts/rollback_update.ps1`, `run_tests.bat`, `scripts/build_rust_extension.bat`, `scripts/build_release.py`, `scripts/build_stage3_release.py`, and `scripts/generate_dependency_locks.py`.

## 6. Test and verification manifest

The following 64 tracked Python test paths were identified by UI/Qt/window/desktop/bridge/worker/Voice/Vision-related filename. This is a **candidate impact list**, not a declaration that all 64 are Qt-only. Tests for domain behavior, native Voice, capture policy, Rust backends and service contracts must be retained and migrated; delete only tests that exclusively verify removed Qt implementation details.

```text
tests/kse/test_windows_trust_scripts.py
tests/test_appearance_runtime_glow.py
tests/test_application_qt_independence.py
tests/test_casual_checkin_and_theme.py
tests/test_chat_code_gui.py
tests/test_companion_tray_shutdown_contracts.py
tests/test_console_log_capture.py
tests/test_custom_window_frame.py
tests/test_desktop.py
tests/test_desktop_capture.py
tests/test_desktop_capture_application.py
tests/test_desktop_context.py
tests/test_eye_vision_page.py
tests/test_gui_offscreen.py
tests/test_gui_routes.py
tests/test_harness_chat_bridge.py
tests/test_harness_worker_host.py
tests/test_image_search_gui.py
tests/test_local_voice_auto_setup.py
tests/test_local_voice_discovery.py
tests/test_local_voice_process.py
tests/test_main_window_feature_dependencies.py
tests/test_main_window_syntax.py
tests/test_native_local_voice.py
tests/test_native_voice_flags.py
tests/test_runtime_voice_engine_label_lazy_page.py
tests/test_single_call_bridge.py
tests/test_stream_worker.py
tests/test_theme_custom_color.py
tests/test_tray_exit_wiring.py
tests/test_tts_bridge.py
tests/test_ui_bridge_dispatcher.py
tests/test_ui_bridge_events.py
tests/test_ui_bridge_protocol.py
tests/test_ui_bridge_vision_adapter.py
tests/test_ui_design_guidance.py
tests/test_vision_application.py
tests/test_vision_ocr.py
tests/test_vision_orchestrator.py
tests/test_vision_pipeline.py
tests/test_vision_provider.py
tests/test_vision_routing.py
tests/test_vision_runtime_composition.py
tests/test_vision_runtime_services.py
tests/test_vision_trace.py
tests/test_voice_application.py
tests/test_voice_application_wiring.py
tests/test_voice_audio_cache.py
tests/test_voice_backend_fake.py
tests/test_voice_backend_legacy.py
tests/test_voice_cache_integrity.py
tests/test_voice_input.py
tests/test_voice_memory.py
tests/test_voice_page_model_selection.py
tests/test_voice_partial_behavior.py
tests/test_voice_performance.py
tests/test_voice_prosody.py
tests/test_voice_routing.py
tests/test_voice_rust_backend.py
tests/test_voice_settings_map.py
tests/test_voice_stop.py
tests/test_voice_tts.py
tests/test_web_search_worker.py
tests/window_factory.py
```

Direct PySide6/Qt imports or concrete Qt widget setup were confirmed in these test files:

- `tests/test_appearance_runtime_glow.py`
- `tests/test_chat_code_gui.py`
- `tests/test_console_log_capture.py`
- `tests/test_custom_window_frame.py`
- `tests/test_eye_vision_page.py`
- `tests/test_gui_offscreen.py`
- `tests/test_gui_routes.py`
- `tests/test_main_window_feature_dependencies.py`
- `tests/test_voice_page_model_selection.py`
- `tests/test_voice_stop.py`
- `tests/test_voice_tts.py`
- `tests/window_factory.py`

Additional source-contract tests that assert Qt host structure or guard Qt independence, but are not necessarily Qt runtime tests, include `tests/test_application_qt_independence.py`, `tests/test_voice_application_wiring.py`, `tests/test_companion_tray_shutdown_contracts.py` and `tests/test_main_window_syntax.py`. Several bridge/Voice/Vision tests use fake signal objects and must be retained as domain/contract tests even after Qt is removed.

Other test surfaces include Rust unit/integration tests under each crate, Python bridge/codegen tests, Harness lifecycle/security tests and KSE Supervisor tests. The baseline command matrix and actual test status are maintained in `REGRESSION_BASELINE_2026-12-08.md`; no tests were executed for this source inventory.

## 7. Known completeness boundary and next scan

This manifest is source-backed and broad, but it does not claim that every dynamic import, indirect Qt symbol, runtime plugin, optional dependency, generated import, native DLL or local-only file has been discovered. GitHub code search did not return usable repository-wide symbol results in this session; the paths above were established from the tracked tree and selected source inspection. Before deleting the final shared host, run an executable whole-repository import/reference scan in the owner Windows checkout and reconcile every hit with the file groups above. Also inspect the actual installed package and process/module list.

Unverified owner-only items: local untracked files and dirty worktree; Python import graph under the actual venv; dynamic/plugin imports; Qt DLL/runtime deployment; Windows tray/window/DPI/WebEngine behavior; audio/capture device handles; clean install/update/rollback; target WebView2 launch; and all test/build results.

## 8. Required deletion order

1. Migrate each product feature vertically under KRP-011–029 and KRP-030–053. Delete that slice's Qt widget/controller/bridge adapter and Qt-only tests in the same commit once parity is proven.
2. Replace QWebChannel per migrated UI traffic under KRP-031; delete bridge handlers/transports only when their final caller is gone.
3. Replace host window/OS, workers/timers/audio/capture and companion/overlay ownership under KRP-032–034; keep exactly one owner for each device and process.
4. Replace install/start/update/rollback under KRP-065 and prove clean installation/recovery.
5. Remove remaining shared Qt infrastructure and dependencies under KRP-064/067 only after the last dependent feature slice is gone.
6. Remove Python application runtime, venv and PyO3 packaging under KRP-062/068 only after every shipped production call site is migrated.
7. Prove no legacy process/import/dependency/package remains under KRP-069.

**No Qt or Python source was deleted or modified by this task.**
