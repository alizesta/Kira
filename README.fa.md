[English](README.md) · [فهرست مستندات](docs/README_FA.md)

# AOne

کیرا یک دستیار دسکتاپ مستقل برای Windows است که با React/TypeScript، Tauri 2 و Rust Host/Application Runtime ساخته شده است. تنها هویت فعال محصول AOne است.

کیرا ایجنت کدنویسی یا محیط توسعه نیست. Kode/AOne Code، IDE/Workspace قابل‌نوشتن، Project Registry و ابزارهای ویرایش سورس بازنشسته‌اند. Chat نمی‌تواند سورس را ویرایش کند، Shell اجرا کند، Build بگیرد یا تست اجرا کند. شخصیت زنده/متحرک، Live2D/VRM، مدل 2D/3D، رقص، حرکت، ایموت، Mood Card، کنترلر بصری Emotion و نور/هاله/Orb شناور نیز خارج از دامنه‌اند. گفتگوها و داده‌های قدیمی Ren/Mika بدون نمایش این هویت‌ها در محصول حفظ می‌شوند.

## نصب و اجرا

۱. `install.bat` را اجرا و مسیر دائمی داده‌ها را انتخاب کنید.  
۲. نصب‌کننده برنامهٔ Rust و Web UI را Build می‌کند؛ دارایی‌های گفتار محلی اختیاری و جداگانه‌اند.  
۳. برنامه را با `start_aone.bat` اجرا کنید.  
۴. برای Update از `update_aone.bat` استفاده کنید؛ به‌روزرسانی از `new-main` انجام می‌شود و مسیر دادهٔ انتخاب‌شده را حفظ می‌کند.

هنگام اجرای AOne دیتابیس‌ها و Credentialها را دستی جابه‌جا نکنید. پایان نصب یا Update به‌تنهایی پذیرش Runtime روی Windows را ثابت نمی‌کند.

## معماری

React/TypeScript → Tauri 2 → Rust Host → Rust Application Runtime → سرویس‌های دامنه و Adapterها.

- Host مالک Adapterهای سیستم‌عامل، Process، شبکه، دستگاه و ذخیره‌سازی است.
- Application و Crateهای دامنه مالک Use Caseها، قراردادها و State خود هستند.
- UI فقط از Schema نسخه‌دار `aone/ui_bridge/ui-bridge-v1.schema.json` و TypeScript تولیدشده استفاده می‌کند.
- Chat، Memory، Emotion داخلی، Settings و Provider Routing مرز مالکیت جدا دارند.
- Self-Inspection فقط‌خواندنی و محدود است؛ کیرا می‌تواند سورس خودش و Diagnostics را بخواند، اما نمی‌تواند سورس را ویرایش کند، Shell اجرا کند یا Build/Test بگیرد.

## قابلیت‌های اصلی

- **Chat و Reasoning:** گفتگوهای مستقل، صف محدود پیام، Stop، پیوست و نمایش پیشرفت/تأیید ابزار.
- **انتخاب مدل:** مدل‌های Free Gemini دارای قابلیت Chat کنار Composer انتخاب می‌شوند؛ Effort فقط برای مدل‌های پشتیبانی‌کننده نمایش داده می‌شود. مدل‌های Free کشف‌شده خودکار فعال می‌شوند و تنظیم مدل‌های Paid تغییر نمی‌کند. Free بودن تضمین سهمیه نیست.
- **Memory و Emotion داخلی:** زمینه و پیوستگی شناختی مخصوص AOne؛ بدون نمایش بصری احساسات یا آواتار متحرک.
- **Voice:** گفتار محلی در صورت نصب؛ Gemini Live یک نشست صوتی بلادرنگ و جدا از Chat معمولی است. مدل اصلی شروع Live برابر `gemini-4-live` است و در شکست Handshake به‌ترتیب `gemini-live-1` و `gemini-3.8-live` امتحان می‌شوند.
- **Vision/Eye:** Screenshot یک‌باره و Eye پیوسته با رضایت مستقل. نرخ پیش‌فرض Eye هر ۲ ثانیه و سقف ۳۰ فریم در دقیقه است. تصویر به Conversation جاری محدود و فقط به Route دارای Vision ارسال می‌شود.
- **Desktop:** Live می‌تواند ابزارهای مجاز دسکتاپ را مستقیم اجرا کند یا یک کار چندمرحله‌ای را به چرخهٔ محدود `desktop_task` بسپارد. Standing Access پس از Restart باقی می‌ماند؛ Kill Switch آن را لغو می‌کند و عملیات حساس همچنان Approval جدا می‌خواهند.
- **MCP و Diagnostics:** ابزارهای خارجی پیکربندی‌شده، لاگ ساختاریافته و Self-Inspection فقط‌خواندنی.

کنترل‌های Voice از Settings باز می‌شوند، نه Sidebar اصلی. Appearance شامل انتخاب فونت است. پاسخ بصری تمام‌صفحه می‌تواند Reply Island را کنار نقطهٔ مورد اشاره نمایش دهد؛ marker داخلی به کاربر نشان داده نمی‌شود.

[معماری](docs/ARCHITECTURE_REFERENCE.md) · [معماری Chat](docs/CHAT_ARCHITECTURE_REFERENCE.md) · [مرجع Runtime](docs/RUNTIME_REFERENCE.md) · [مرجع UI](docs/UI_REFERENCE.md) · [هوشمندی AOne](docs/CHARACTER_INTELLIGENCE_REFERENCE.md) · [Provider و Route Manager](docs/ROUTE_MANAGER_GUIDE.md) · [راهنمای عملیات](docs/OPERATIONS_GUIDE.md) · [فضای کاری Rust](rust/README.md)

## بررسی‌های توسعه

فرمان‌های UI در `ui/package.json` تعریف شده‌اند. از `ui/` می‌توان `npm test`، `npm run contracts:check`، `npm run typecheck` و `npm run build` را اجرا کرد.

فرمان‌های Rust در [راهنمای Rust](rust/README.md) هستند. تغییر مستندات یا کامنت کم‌ریسک به CI نیاز ندارد؛ تغییرات Runtime، امنیت، هم‌زمانی، پروتکل، Build/Release و اتصال پلتفرم باید متناسب با ریسک بررسی شوند. Installer، Credential Manager، صدا، Capture و WebView2 باید روی Windows واقعی تأیید شوند.

[ترکر فعال](PROJECT_TRACKER.md) تنها مرجع وضعیت کارهای باز است.
