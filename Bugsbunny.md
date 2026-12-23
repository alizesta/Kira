# Bugsbunny — Active Defect Ledger

این فایل فقط باگ‌های حل‌نشده یا نیازمند پذیرش واقعی را نگه می‌دارد. گزارش‌های قدیمیِ حل‌شده، تسک‌های Refactor معماری و تاریخچهٔ طولانی CI از فهرست فعال حذف شده‌اند؛ وضعیت فعلی را از سورس و تست همان HEAD بررسی کنید.

**آخرین بازبینی:** 2026-12-23  
**HEAD بازبینی:** `ece45cdb18b387454bf0fa1fac20d2e370146d6f`  
**یادآوری:** نتیجهٔ CI روی commit قدیمی، سبز بودن HEAD فعلی را ثابت نمی‌کند. برای این HEAD نتیجهٔ کامل CI/Windows در این بازبینی تأیید نشده است.

## خلاصهٔ فعال

| شناسه | شدت | وضعیت | موضوع |
|---|---|---|---|
| BUG-044 | Critical | [~] | Self-Observation و چرخهٔ عمر Host/Bootstrap |
| BUG-095 | Major | [a] | Desktop Agent، کشف برنامه و تأیید/راستی‌آزمایی عمل |
| BUG-109 | Major | [~] | مجوز Eye و ترتیب شروع Voice/Gemini Live |
| BUG-110 | Moderate | [~] | آگاهی Kira از وضعیت واقعی Eye/Vision |
| BUG-111 | Major | [~] | قرارداد رسمی Screenshot attachment در UI Bridge |
| BUG-112 | Moderate | [a] | خروج امن Kira هنگام Update |
| BUG-119 | Major | [~] | پیوستگی فریم Eye با Chat و پایان درست وضعیت Tool |

## BUG-044 — Self-Observation و چرخهٔ عمر Host/Bootstrap

**ریشه/اثر:** لغو درخواست، cache و worker lifecycle باید به‌صورت یکپارچه رعایت شوند. Worker رهاشده یا shutdown ناقص می‌تواند باعث پاسخ دیررس، ثبت شواهد نامعتبر یا ناپایداری Host شود.

**باقی‌مانده:** پذیرش نصب‌شدهٔ Windows برای سخت‌افزار صوتی، restart/shutdown و رفتار واقعی سرویس‌ها. آمار p50/p95/p99 فقط از اجرای واقعی و با تعداد نمونهٔ ثبت‌شده پذیرفته است.

**معیار بستن:** cancellation در تمام مرزها رعایت شود؛ shutdown همهٔ workerها را جمع کند؛ تست‌های regression و پذیرش صوت/Windows نتیجهٔ واقعی داشته باشند.

## BUG-095 — Desktop Agent و ابزارهای Chat

**ریشه/اثر:** کشف برنامه، رفع ابهام نام، تأیید مالک و بررسی نتیجه باید یک مسیر امن و قابل‌ردیابی باشند. صرف ارسال input یا پاسخ launcher اثبات اجرای برنامه نیست.

**باقی‌مانده:** روی Windows واقعی Steam/Paint و برنامه‌های معمولی را با approve/deny، نام تکراری، هدف stale، UIA scan/click و مشاهدهٔ تازهٔ Process/Window بررسی کنید. یادگیری Alias فقط پس از اجرای موفق و مشاهدهٔ هم‌هویت مجاز است.

**معیار بستن:** رد تأیید هیچ عملی انجام ندهد؛ تأیید فقط برنامهٔ موردنظر را اجرا کند؛ Kira نتیجه را از مشاهدهٔ تازه تأیید کند؛ ورودی مبهم یا stale fail-closed باشد.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.

## BUG-109 — مجوز Eye و ترتیب شروع Voice/Gemini Live

**ریشه/اثر:** تغییر تنظیمات محافظت‌شدهٔ Eye باید فقط از عملیات صریح و تأییدشدهٔ مالک مجاز باشد. شروع Vision پیش از Ready شدن Voice باعث وضعیت نیمه‌فعال یا خطای گمراه‌کننده می‌شود.

**باقی‌مانده:** تست‌های مجوز بدون تأیید، readiness، rollback هنگام شکست Capture/Provider و اجرای واقعی start/stop روی Windows.

**معیار بستن:** بدون تأیید مالک mutation رد شود؛ Vision فقط پس از Ready شدن Gemini Live شروع شود؛ شکست startup وضعیت Eye را خاموش و خطای واقعی را گزارش کند.

## BUG-110 — آگاهی از وضعیت واقعی Eye/Vision

**ریشه/اثر:** وجود تنظیم فعال یا روشن بودن دکمه به معنی دریافت فریم نیست. Kira نباید وضعیت فعال، stalled، unavailable یا unknown را حدس بزند.

**باقی‌مانده:** تطبیق snapshot داخلی با آخرین فریم پذیرفته‌شده، freshness و خطاهای Capture/Provider؛ پاسخ Chat باید فقط بر شواهد Runtime تکیه کند.

**معیار بستن:** حالت‌های disabled/connecting/starting/active-with-fresh-frame/stalled/error/unknown بدون false-positive تشخیص داده شوند.

## BUG-111 — Screenshot attachment در قرارداد UI Bridge

**ریشه/اثر:** تصویر Captureشده باید از مسیر typed و versioned به Conversation فعال برسد؛ رویداد UI بدون ثبت در Schema/Generated TypeScript می‌تواند در Runtime ناپدید شود.

**باقی‌مانده:** parity بین Schema، generated contracts، Rust producer و UI listener؛ تأیید یک‌باره بودن capture، محدودیت اندازه و عدم ذخیرهٔ ناخواستهٔ payload تصویر در transcript.

**معیار بستن:** regression end-to-end نشان دهد تصویر فقط به Conversation هدف متصل می‌شود و متن/route بدون قابلیت Vision تصویر دریافت نمی‌کند.

## BUG-112 — Updater graceful shutdown

**ریشه/اثر:** Update باید منتظر خروج واقعی process باشد؛ Close to Tray نباید به‌اشتباه خروج تلقی شود. رد Force Close باید Update را لغو کند و Kira را باز بگذارد.

**باقی‌مانده:** اجرای نصب‌شدهٔ Windows با Close to Tray روشن/خاموش، خروج process tree، رد Force Close و تأیید Force Close.

**معیار بستن:** هیچ فایل در حال استفاده‌ای هنگام Update جایگزین نشود؛ رد Force Close به توقف Update منجر شود؛ ادامه فقط پس از خروج واقعی انجام شود.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.

## BUG-119 — پیوستگی Eye → Chat و وضعیت Tool

**ریشه/اثر:** Chat باید بتواند فریم تازهٔ Eye را از Tool فقط‌خواندنی دریافت کند و سؤال پیگیری دربارهٔ همان تصویر را بدون Capture مجدد پاسخ دهد. Cache تصویر باید به Conversation جاری محدود باشد. تصویر فقط به Route دارای قابلیت Vision ارسال شود. رویداد نهایی درخواست باید busy/activity را آزاد کند.

**تغییرات ثبت‌شده از آخرین مستندات:** فریم Eye به Tool Chat متصل شده؛ cache تصویر قبلی به Conversation محدود شده؛ route تصویر بر اساس capability انتخاب می‌شود؛ مسیرهای privacy و terminal-state UI اصلاح شده‌اند.

**باقی‌مانده:** اجرای Rust/Host و UI regressionهای مرتبط روی HEAD فعلی، تست route متنی که نباید image bytes بگیرد، و پذیرش واقعی Windows برای تصویر اولیه/سؤال پیگیری/Conversation دیگر/لغو درخواست.

**معیار بستن:** تصویر stale یا متعلق به Conversation دیگر قابل‌استفاده نباشد؛ route متنی هیچ image payload نگیرد؛ هر درخواست دقیقاً یک terminal event داشته باشد و UI پس از success/failure/cancel آزاد شود.

---

باگ حل‌شده را پس از اجرای تست مرتبط از این فهرست حذف کنید؛ شرح تاریخیِ باگ‌های بسته‌شده را در این فایل نگه ندارید. تسک‌های معماری یا بهینه‌سازی که باگ نیستند باید در `PROJECT_TRACKER.md` باشند.
