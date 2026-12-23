[English](README.md) · [فهرست مستندات](docs/README_FA.md)

# Kira

کیرا یک دستیار دسکتاپ مستقل برای Windows 11 است. رابط آن با React/TypeScript، میزبان دسکتاپ با Tauri 2 و هستهٔ برنامه با Rust ساخته شده است.

Kira فقط یک هویت فعال دارد. Ren و Mika، انتخاب شخصیت و مسیرهای مربوط به شخصیت‌های جداگانه در محصول فعال نیستند؛ داده‌ها و گفتگوهای قدیمی آن‌ها بدون حذف مخرب حفظ می‌شوند. Kira محیط کدنویسی یا ایجنت توسعه نیست: Kode/Kira Code، IDE، Workspace قابل‌نوشتن و ابزار ویرایش سورس/اجرای Shell/Build/Test از Chat حذف شده‌اند.

## نصب و اجرا

۱. `install.bat` را اجرا و مسیر دائمی داده‌ها را انتخاب کنید.  
۲. نصب‌کننده برنامهٔ Rust و Web UI را Build می‌کند؛ دارایی‌های صوتی محلی Piper اختیاری و جداگانه‌اند.  
۳. برنامه را با `start_kira.bat` یا Launcher پشتیبانی‌شده اجرا کنید.  
۴. برای به‌روزرسانی از `update_kira.bat` روی شاخهٔ `new-main` استفاده کنید.

هنگام اجرای Kira دیتابیس‌ها و Credentialها را دستی جابه‌جا نکنید. پایان نصب یا Update به‌تنهایی پذیرش Runtime روی دستگاه مالک را ثابت نمی‌کند.

## معماری

React/TypeScript → Tauri 2 → Rust Host → Rust Application Runtime → Crateهای دامنه.

- UI فقط از Bridge نسخه‌دار `kira/ui_bridge/ui-bridge-v1.schema.json` و TypeScript تولیدشده استفاده می‌کند.
- Host مالک Adapterهای سیستم‌عامل، Process، دستگاه و ذخیره‌سازی است.
- Application و Crateهای دامنه مالک Use Caseها، قراردادها و State خود هستند.
- Chat، Memory، Emotion داخلی، Settings و Provider Routing مرز مالکیت جدا دارند.
- Self-Awareness می‌تواند سورس خود Kira و لاگ‌های Runtime را محدود و فقط‌خواندنی بررسی کند؛ ویرایش سورس، Shell، Compile یا اجرای تست در محصول وجود ندارد.

## قابلیت‌های اصلی

- **Chat و Reasoning:** گفتگو، صف درخواست، توقف، پیوست و اجرای ابزارهای مجاز.
- **Memory و Emotion داخلی:** بازیابی شواهد و پیوستگی شناختی؛ بدون نمایش بصری احساسات.
- **Voice:** گفتار محلی در صورت نصب؛ Gemini Live یک نشست صوتی بلادرنگ و جدا از Chat معمولی است.
- **Vision و Eye:** تصویر یک‌باره با درخواست صریح و Eye پیوسته با رضایت مستقل؛ هر دو تحت privacy gate هستند.
- **Desktop:** کشف و کنترل محدود برنامه/پنجره با Capability Authorizer، تأیید مالک و بررسی نتیجه.
- **MCP و Diagnostics:** ابزارهای متصل و گزارش خطا/لاگ با قرارداد و محدودیت مشخص.

Kira شخصیت زنده یا متحرک ندارد: Live2D/VRM، مدل 2D/3D، رقص، حرکت، ایموت، Mood Card و کنترلر بصری احساسات جزو محصول نیستند. نور/هاله/Orb شناور نیز در دامنهٔ محصول قرار ندارد. در صورت نیاز فقط یک پرترهٔ ثابت و بدون انیمیشن در کارت هویت Chat مجاز است.

درخواست صریح Screenshot فقط یک تصویر موقت می‌گیرد؛ Eye یا میکروفن را فعال نمی‌کند. Eye پیوسته فقط با consent، فعال بودن تنظیم Eye، Capture در دسترس و Gemini Live آماده شروع می‌شود. تصویر فقط به Conversation جاری و Route دارای قابلیت Vision تحویل داده می‌شود.

## مدل‌ها و تنظیمات

Route باید با capability واقعی Provider سازگار باشد؛ وجود نام مدل یا Provider به معنی فعال یا رایگان بودن آن نیست. انتخاب و fallback باید قطعی و قابل‌مشاهده باشد. Credential فقط از مسیر محافظت‌شدهٔ Settings مدیریت می‌شود و نباید در Log یا Export عادی ظاهر شود.

## بررسی‌های توسعه

فرمان‌های UI در `ui/package.json` و فرمان‌های Rust در [راهنمای Rust](rust/README.md) هستند. از `ui/` می‌توان `npm test`، `npm run contracts:check`، `npm run typecheck` و `npm run build` را اجرا کرد. تست‌های Windows، Installer، Credential Manager، Audio، Capture و WebView2 باید روی Windows انجام شوند. وجود تست یا بررسی سورس به معنی Pass نیست.

[معماری](docs/ARCHITECTURE_REFERENCE.md) · [Runtime](docs/RUNTIME_REFERENCE.md) · [Chat](docs/CHAT_ARCHITECTURE_REFERENCE.md) · [راهنمای عملیات](docs/OPERATIONS_GUIDE.md) · [ترکر فعال](PROJECT_TRACKER.md)
