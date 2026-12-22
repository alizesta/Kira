[English](README.md) · [فهرست مستندات فارسی](docs/README_FA.md)

# Project Kira

کیرا یک همراه دسکتاپ برای Windows 11 است که با رابط React/TypeScript، میزبان Tauri 2 و Host/Runtime مبتنی بر Rust ساخته شده است. قابلیت‌های اصلی شامل Chat شخصیت‌محور، مسیریابی مدل، وضعیت پایدار دامنه‌ها، Voice، News/AIWU، Research محدود، ابزارهای MCP و عامل کدنویسی در Workspace مجاز است.

## نصب و اجرا

۱. install.bat را اجرا و پوشهٔ دائمی داده‌ها را انتخاب کنید.  
۲. نصب‌کننده برنامهٔ Rust و Web UI را Build می‌کند؛ فایل‌های صوت محلی Piper به‌صورت اختیاری و جداگانه نصب می‌شوند.  
۳. برنامه را با start_kira.bat یا Launcher پشتیبانی‌شده اجرا کنید.  
۴. برای به‌روزرسانی از update_kira.bat استفاده کنید. Update روی شاخهٔ new-main انجام می‌شود و مسیر دادهٔ انتخاب‌شده را حفظ می‌کند.

هنگام اجرای Kira دیتابیس‌ها و فایل‌های Credential را دستی جابه‌جا نکنید. پایان نصب یا Update به‌تنهایی به معنی پذیرش Runtime روی دستگاه مالک نیست.

## معماری

React/TypeScript → Tauri 2 → Rust Host → Rust Application Runtime → Crateهای دامنه.

- Host مالک Adapterهای سیستم‌عامل، Process، شبکه و ذخیره‌سازی است.
- Application و Crateهای دامنه مالک Use Caseها، قراردادهای تایپ‌شده و State دامنه هستند.
- UI فقط از Schema نسخه‌دار kira/ui_bridge/ui-bridge-v1.schema.json و TypeScript تولیدشده استفاده می‌کند.
- Chat، Memory، Emotion، Settings، Research و Provider Routing مالکیت State جدا دارند.

مراجع: [معماری](docs/ARCHITECTURE_REFERENCE.md) · [فضای کاری Rust](rust/README.md).

## مدل‌ها و Routeها

انتخاب Route بر اساس Policy صریح انجام می‌شود. حالت امن پیش‌فرض local-only است و استفاده از Cloud به مجوز و تنظیمات صریح نیاز دارد. وجود Provider در فهرست به معنی قابل‌اجرا بودن آن نیست؛ باید Driver سازگار در Runtime ثبت شده باشد. Credential فقط از مسیر محافظت‌شدهٔ Settings مدیریت می‌شود و در Export عادی قرار نمی‌گیرد.

مراجع: [Provider و Route Manager](docs/ROUTE_MANAGER_GUIDE.md)، [شخصیت و هوشمندی](docs/CHARACTER_INTELLIGENCE_REFERENCE.md)، [Settings و Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md).

## قابلیت‌ها

- **Chat و شخصیت‌ها:** گفتگوهای Scope‌شده و State مستقل برای Kira، Ren و Mika.
- **Memory و Emotion:** ذخیره‌سازی دامنه‌ای و وضعیت شخصیت‌محور تایپ‌شده.
- **Voice:** اجزای گفتار محلی در صورت نصب؛ Gemini Live یک Session جدا و متصل به Cloud است.
- **News و AIWU:** جمع‌آوری منبع‌محور، تولید محتوای تحریریه‌ای، Provenance و نمایش شخصیت‌محور.
- **Research:** زیرساخت اختیاری Rust برای Safe Fetch، سیاست URL، استخراج محدود محتوا، رتبه‌بندی و Provenance است. طبق وضعیت Workspace، اتصال کامل Use Case به Host هنوز Gate جداگانه دارد؛ فعال بودن تجربهٔ کامل Research را بدون تأیید ترکر فرض نکنید.
- **MCP:** سرورهای stdio یا Streamable HTTP؛ اجرای ابزارها از Capability Broker و مسیر تأیید مالک عبور می‌کند.
- **Kira Code:** Workspace محدود، تأیید صریح و فرمان‌های اعتبارسنجی پشتیبانی‌شده.

Vision با مجوز و محدودیت اجرا می‌شود. مسیر مستند فعلی Capture یک‌باره و متصل به درخواست صریح است؛ ضبط پیوستهٔ صفحه یا Eye Stream پس‌زمینه را فرض نکنید. راهنماهای عمومی Desktop Automation و File Agent مربوط به مسیر قدیمی Python بودند و دیگر به‌عنوان قابلیت فعلی نگه‌داری نمی‌شوند.

مراجع: [Runtime](docs/RUNTIME_REFERENCE.md)، [تحقیق وب](docs/WEB_RESEARCH.md)، [MCP](docs/MCP_AGENTS.md)، [عملیات KSE](docs/KSE_OPERATIONS_REFERENCE.md).

## زبان و شخصیت

زبان رابط، زبان پاسخ، زبان تشخیص گفتار و صدای TTS تنظیمات مستقل‌اند. تغییر زبان رابط به‌تنهایی صدای گفتار یا زبان مکالمه را عوض نمی‌کند.

مراجع: [راهنمای عملیات](docs/OPERATIONS_GUIDE.md) و [مرجع شخصیت و هوشمندی](docs/CHARACTER_INTELLIGENCE_REFERENCE.md).

## بررسی‌های توسعه

اسکریپت‌های UI در ui/package.json تعریف شده‌اند. از پوشهٔ ui فرمان‌های npm test، npm run contracts:check، npm run typecheck و npm run build اجرا می‌شوند.

فرمان‌های Format/Check/Test/Clippy مربوط به Rust در [rust/README.md](rust/README.md) آمده‌اند. تست Installer، Credential Manager، دستگاه صوتی، Capture، WebView و Migration باید روی محیط Windows پشتیبانی‌شده اجرا شود. وجود تست یا بررسی سورس به معنی Pass شدن تست نیست.

ترکر ریشهٔ [PROJECT_TRACKER.md](PROJECT_TRACKER.md) تنها مرجع وضعیت تسک‌های فعال است.