# Kira Operations and User Guide

This is the concise bilingual guide for installing, configuring and using the production desktop application. Detailed capability behavior is documented in the linked references.

## 1. Install, launch and update

- Use the repository's supported Windows installer and launcher scripts: install.bat, start_kira.bat and update_kira.bat.
- Select the data root deliberately during setup. Updates must reuse the selected root; do not silently switch to another directory if it is unavailable.
- Keep the application, user data and optional model assets in their documented locations. Do not manually move databases or credential files while Kira is running.
- Review installer/update output. A successful file copy is not proof that migration, startup or rollback succeeded.

## 2. Configure providers and models

1. Open provider/route settings.
2. Add a supported provider and enter its credential through the protected field.
3. Run the provider connection check and inspect its typed status.
4. Select an available model, enable a route and configure priority/fallback.
5. Save and verify the active route.

A provider entry or model catalog item does not automatically mean that the route is enabled or reachable. Do not paste credentials into Chat, logs or ordinary settings exports. See [Character and Intelligence](CHARACTER_INTELLIGENCE_REFERENCE.md), [Route Manager](ROUTE_MANAGER_GUIDE.md) and [Provider Compatibility](PROVIDER_COMPATIBILITY_MATRIX.md).

## 3. Local models and optional components

Local inference engines and model weights are separate installations. Check engine availability, service status, installed model identity and a real inference probe independently. Downloading a model requires explicit consent and enough disk space. Optional voice/OCR components must not be treated as installed merely because their configuration exists.

## 4. Language, characters and conversations

- UI language controls interface text and direction only.
- Response language, ASR language and TTS voice are independent.
- Kira, Ren and Mika have separate character profiles and conversation state.
- Switching character must not mix conversation history, Memory, Emotion or voice settings.
- Create a new conversation when a separate thread is needed; do not delete history to change the active thread.

## 5. Chat, research and attachments

Quick web search and multi-source Research are different operations. The Rust Research foundation is currently documented as an opt-in prototype pending production Host integration; do not assume a complete user-facing Research workflow is enabled. When available, reports must expose sources, uncertainty and disagreement.

Use the attachment control or supported drag/drop/paste path. Respect file type and size limits. Do not attach credentials or unrelated private data. Image understanding requires an enabled, permitted vision route and explicit capture permission where applicable.

## 6. Voice, desktop tools and coding

- Voice settings select the speech engine, microphone and output device; Gemini Live requires its own provider configuration.
- Eye/Vision capture is permission-gated and bounded; do not assume continuous recording.
- Desktop actions and file operations are capability-based. Sensitive actions require confirmation.
- Kira Code operates within an approved workspace and bounded execution policy. Review the diff and test results; it is not an unrestricted administrator shell.

See [Runtime Reference](RUNTIME_REFERENCE.md), [MCP Server Integration](MCP_AGENTS.md) and [KSE Operations](KSE_OPERATIONS_REFERENCE.md).

## 7. Troubleshooting

| Symptom | First checks |
|---|---|
| No model available | Active provider, credential status, enabled route, model ID and network reachability |
| Local inference unavailable | Engine process/service, installed model and actual inference probe |
| Voice unavailable | Engine selection, microphone/output device, permission, model assets and provider status |
| Wrong interface language | Saved language preference, settings save and page reload |
| Desktop capability denied | Feature permission, target-window policy, user approval and Windows API availability |
| Update/startup failure | Exact log, selected data root, active commit and rollback state; preserve user data |

Do not report an OS action as successful until the resulting process, window, device or file state is verified.

## 8. Logs, performance and verification

Keep logs bounded and redact secrets and private payloads. A startup or performance report must identify the exact commit, environment, workload and capture method. Compare like-for-like runs; do not treat fixture timings as hardware benchmarks.

For development checks use the repository's current README and [Rust workspace verification guide](../rust/README.md). Hardware-dependent audio, capture, installer, migration and WebView behavior must be checked on the supported Windows machine. Never reuse an old test command without confirming that its runner still exists.

## 9. راهنمای فارسی

### نصب و اجرا
از اسکریپت‌های پشتیبانی‌شدهٔ نصب، اجرا و به‌روزرسانی ویندوز استفاده کنید. مسیر Data را هنگام نصب با دقت انتخاب کنید؛ Update نباید بی‌اجازه مسیر دیگری بسازد یا داده‌ها را جابه‌جا کند. هنگام اجرا یا مهاجرت، فایل‌های دیتابیس و Credential را دستی تغییر ندهید.

### Provider و مدل
Provider را از تنظیمات اضافه کنید، کلید را فقط در فیلد محافظت‌شده وارد کنید، تست اتصال را اجرا کنید و سپس Model و Route را فعال کنید. وجود Provider یا Model به معنی فعال یا در دسترس بودن Route نیست. کلید را در Chat، لاگ یا Export عادی قرار ندهید.

### زبان و شخصیت
زبان رابط فقط متن و جهت UI را کنترل می‌کند. زبان پاسخ، ASR و صدای TTS تنظیمات جدا هستند. Kira، Ren و Mika تاریخچه، حافظه، احساسات و پروفایل صدای مستقل دارند.

### Chat، Research و پیوست
جست‌وجوی سریع با Research چندمنبعی متفاوت است. گزارش Research باید منبع، عدم‌قطعیت و اختلاف منابع را نشان دهد. فایل را فقط از مسیرهای پشتیبانی‌شده پیوست کنید و محدودیت حجم/نوع را رعایت کنید. اطلاعات محرمانه یا Credential را ارسال نکنید.

### Voice و ابزارهای دسکتاپ
Voice به انتخاب Engine، میکروفون، خروجی صدا و در حالت Gemini Live به Provider نیاز دارد. Vision و Eye Mode باید مجوز و محدودیت داشته باشند. عملیات فایل، دسکتاپ و کدنویسی از Capabilityهای محدود اجرا می‌شوند و اقدامات حساس تأیید کاربر می‌خواهند.

### عیب‌یابی و تست
برای نبود مدل، Route و Credential را بررسی کنید؛ برای Voice دستگاه، مجوز و مدل محلی را؛ برای قابلیت دسکتاپ مجوز و وضعیت Windows API را. گزارش عملکرد باید Commit، محیط و روش اندازه‌گیری را ثبت کند. تست‌های وابسته به صدا، Capture، Installer، Migration و WebView باید روی Windows واقعی اجرا شوند.