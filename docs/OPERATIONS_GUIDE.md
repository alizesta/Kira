# Kira Operations and User Guide

This guide covers the current Kira desktop product. Detailed architecture and acceptance rules live in the linked references.

## 1. Install, launch and update

- Use the supported Windows scripts: `install.bat`, `start_kira.bat` and `update_kira.bat`.
- Select the data root deliberately. Updates must reuse the selected root.
- Do not move databases or credential files while Kira is running.
- A successful file copy is not proof that migration, startup or rollback succeeded.

## 2. Chat and model selection

- Chat supports scoped conversations, attachments, a bounded message queue, Stop and tool progress/approval feedback.
- The model picker under the composer lists eligible Free Gemini Chat models. Auto clears the manual model preference.
- Thinking effort is model-specific. Unsupported models do not expose an Effort choice.
- Newly discovered eligible Free models are enabled automatically by the UI. Paid model preferences are not modified by this process.
- Automatic Free enablement does not guarantee quota, availability or a successful response.

## 3. Providers and credentials

Add a supported Provider in Settings, enter credentials only through protected fields, and use Check All when a fresh model catalogue is needed. A listed Provider/model does not automatically mean that a route is enabled or reachable. Review the actual model and route used after fallback.

See [Provider and Route Manager](ROUTE_MANAGER_GUIDE.md) and [Settings and Secrets](SETTINGS_SECRETS_ARCHITECTURE.md).

## 4. Voice and Gemini Live

Voice controls are opened from Settings rather than the main sidebar. UI language, response language, ASR language and TTS voice are independent.

Gemini Live is a real-time voice session, separate from ordinary Chat and local TTS. The current startup chain prefers `gemini-4-live`, then `gemini-live-1`, then `gemini-3.8-live` when an earlier handshake fails. The chain is startup-only and shares a bounded startup budget.

Live can start when a microphone or speaker is unavailable; that device absence must not be mistaken for successful audio input/output. A dropped Live transport should leave Ready state, expose its safe failure reason in UI/Diagnostics and release the dead session before another start.

Local ASR/TTS components require their actual runtime assets and device checks; a configured engine is not proof that its model files are installed.

## 5. Vision and Eye

A one-shot Screenshot is an explicit temporary capture; it does not enable Eye or activate the microphone. Continuous Eye requires its own setting and explicit consent, available Capture and a ready Gemini Live session.

Current default Eye cadence is one frame every 2 seconds, with a maximum of 30 frames per minute. These are configurable defaults, not a guarantee of actual frame delivery. Active status must be based on a recently accepted frame. Images are scoped to the current Conversation and only sent to a route with actual Vision capability.

See [Runtime Reference](RUNTIME_REFERENCE.md) and [Chat Architecture](CHAT_ARCHITECTURE_REFERENCE.md).

## 6. Desktop tools

Live can use the permitted Desktop observation/action tools directly. It should inspect the screen before coordinate input, verify the result after a mutation and avoid repeating an action that already worked. When the direct path cannot safely complete the task, it can delegate the whole goal to `desktop_task`, a bounded Gemini Computer Use loop.

The task agent reads the screen before acting, chooses the shortest safe path, checks each result and stops to ask if the control is ambiguous or would spend something not requested. The current limits are 60 steps and 10 minutes.

Standing Access can persist across restarts after the owner accepts it. The Kill Switch removes that grant. Deleting, closing and sending actions still require separate approval. Never report success based only on dispatch; verify the resulting process, window or state.

## 7. Appearance and typography

Appearance Settings include a font picker. A font option is available only when matching font files exist under `ui/src/fonts/`. The selection is persisted locally and shared by Main and Companion windows; if the chosen font file is absent, a readable fallback is used.

The Chat reply island can appear over another app. For a full-screen visual answer, an internal normalized point marker positions the island near the referenced location; the marker is removed from user-visible text.

## 8. Troubleshooting and verification

| Symptom | First checks |
|---|---|
| No model available | Provider credential, model discovery, eligibility, enabled route and network policy |
| Free model not selected | Catalogue discovery, Free eligibility and actual route diagnostics |
| Voice unavailable | Voice engine, Live provider/model, consent, device availability and safe error detail |
| Eye inactive | Explicit consent, enabled setting, Capture availability, Live readiness and last accepted frame |
| Desktop action denied | Capability policy, target-window privacy, Approval, Kill Switch and Windows backend |
| Update/startup failure | Exact log, selected data root, active commit and rollback state |

Keep logs bounded and redact secrets and private payloads. A performance report must identify the exact commit, environment, workload and capture method. Hardware-dependent audio, capture, installer, migration and WebView behavior must be checked on supported Windows hardware. Do not treat source inspection or a test definition as a test pass.

## 9. راهنمای فارسی

### نصب و اجرا
از اسکریپت‌های پشتیبانی‌شدهٔ نصب، اجرا و Update ویندوز استفاده کنید. مسیر Data را هنگام نصب با دقت انتخاب کنید؛ Update باید همان مسیر را حفظ کند. هنگام اجرای برنامه دیتابیس و Credential را دستی جابه‌جا نکنید.

### Chat و مدل
مدل Chat از انتخاب‌گر کنار Composer انتخاب می‌شود. مدل‌های Free واجد شرایط پس از کشف به‌صورت خودکار فعال می‌شوند؛ مدل‌های Paid تغییر نمی‌کنند. Effort فقط برای مدل‌هایی نمایش داده می‌شود که واقعاً از آن پشتیبانی می‌کنند. Free بودن به معنی تضمین سهمیه یا پاسخ موفق نیست.

### Voice و Gemini Live
Voice از Settings باز می‌شود. Gemini Live نشست صوتی بلادرنگ است و با Chat معمولی یا TTS محلی یکی نیست. مدل اصلی شروع `gemini-4-live` است و در صورت شکست اتصال، fallbackهای `gemini-live-1` و `gemini-3.8-live` امتحان می‌شوند. نبود میکروفون یا بلندگو نباید به‌تنهایی شروع نشست را متوقف کند؛ اما نباید نبود ورودی/خروجی صدا را موفقیت صوتی تلقی کرد.

### Vision و Eye
Screenshot یک‌باره Eye را روشن نمی‌کند. Eye پیوسته به تنظیم فعال، consent صریح، Capture در دسترس و Gemini Live آماده نیاز دارد. نرخ پیش‌فرض هر ۲ ثانیه و سقف ۳۰ فریم در دقیقه است. تصویر فقط در Conversation جاری نگه داشته می‌شود و به Route دارای Vision می‌رسد.

### ابزارهای دسکتاپ
Live می‌تواند ابزارهای مجاز دسکتاپ را مستقیماً اجرا کند؛ ابتدا صفحه را می‌خواند و پس از عمل نتیجه را بررسی می‌کند. در صورت نیاز، کل هدف به `desktop_task` واگذار می‌شود. دسترسی مستمر پس از موافقت مالک بین Restartها حفظ می‌شود و Kill Switch آن را لغو می‌کند. حذف، بستن و ارسال همچنان تأیید جدا می‌خواهند.

### ظاهر و عیب‌یابی
فونت از Appearance انتخاب می‌شود و فقط گزینه‌هایی که فایل واقعی دارند فعال‌اند. برای خطای Voice علت امن در UI/Diagnostics نمایش داده می‌شود. تست‌های وابسته به صدا، Capture، Installer، Migration و WebView باید روی Windows واقعی انجام شوند.
