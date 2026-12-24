# Bugsbunny — Active Defect Ledger

این فایل فقط باگ‌های حل‌نشده یا نیازمند تست/پذیرش واقعی را نگه می‌دارد. گزارش‌های حل‌شده و تاریخچهٔ CI در این دفتر جایی ندارند.

**آخرین بازبینی:** 2026-12-24  
**HEAD بازبینی‌شده:** `3e034073e5f5275a32d15e1847e7147184ebe53d`  
**دامنهٔ بررسی:** تغییرات پس از `d22648fa55b6521768a353fc8391339a092368c1`

تغییرات سورس و تست‌های اضافه‌شده بررسی شده‌اند؛ در این بازبینی هیچ تستی اجرا نشده و Pass بودن CI/Windows تأیید نشده است.

## خلاصهٔ فعال

| شناسه | شدت | وضعیت | موضوع |
|---|---|---|---|
| BUG-044 | Critical | [~] | Self-Observation و چرخهٔ عمر Host/Bootstrap |
| BUG-095 | Major | [~] | Desktop Agent، App discovery و دسترسی مستمر |
| BUG-109 | Major | [~] | Consent و ترتیب شروع Voice/Gemini Live/Eye |
| BUG-110 | Moderate | [~] | وضعیت واقعی Eye و علت قطع Live |
| BUG-111 | Major | [~] | Screenshot attachment در UI Bridge |
| BUG-112 | Moderate | [~] | خروج امن Kira هنگام Update |
| BUG-119 | Major | [~] | پیوستگی Eye → Chat، Vision routing و Tool terminal state |

## BUG-044 — Self-Observation و چرخهٔ عمر Host/Bootstrap

**ریشه/اثر:** لغو درخواست، Cache و چرخهٔ عمر Worker باید هماهنگ باشند. Worker رهاشده یا Shutdown ناقص می‌تواند پاسخ دیررس، شواهد نامعتبر یا ناپایداری Host ایجاد کند.

**باقی‌مانده:** تست‌های regression روی HEAD فعلی و پذیرش نصب‌شدهٔ Windows برای سخت‌افزار صوتی، Restart/Shutdown و رفتار واقعی سرویس‌ها. آمار p50/p95/p99 فقط با تعداد نمونه و روش اندازه‌گیری ثبت‌شده پذیرفته است.

**معیار بستن:** cancellation در تمام مرزها رعایت شود؛ shutdown Workerها را جمع کند؛ تست regression و پذیرش واقعی Windows نتیجهٔ مستند داشته باشند.

## BUG-095 — Desktop Agent و ابزارهای Chat/Live

**تغییرات سورس:** `desktop_task` چرخهٔ Look → Act → Look دارد؛ پیش از اولین عمل کل صفحه را می‌خواند، کوتاه‌ترین مسیر را انتخاب می‌کند، درخواست‌های مبهم یا دارای هزینهٔ ناخواسته را متوقف می‌کند و پس از هر مرحله نتیجه را بررسی می‌کند. سقف فعلی ۶۰ مرحله و ۱۰ دقیقه است. Live می‌تواند ابزارهای مستقیم Desktop را استفاده کند و در صورت ناتوانی، کل هدف را به `desktop_task` واگذار کند. مدل‌های Computer Use به‌ترتیب Flash-Lite، Flash، Helium و Argon امتحان می‌شوند.

دسترسی مستمر Owner در فایل دادهٔ برنامه نگه‌داری می‌شود و پس از Restart باقی می‌ماند. Kill Switch فایل Grant را حذف می‌کند. حذف، بستن و ارسال همچنان Approval جدا می‌خواهند.

**باقی‌مانده:** تست Windows برای کشف نام برنامه، ابهام/هدف stale، Deny/Approve، تأیید Process/Window پس از Launch، Gamepad، ورودی هم‌زمان، ماندگاری Grant پس از Restart و لغو آن با Kill Switch.

**معیار بستن:** Deny هیچ عملی انجام ندهد؛ ورودی مبهم fail-closed باشد؛ نتیجه با مشاهدهٔ تازه تأیید شود؛ Grant فقط در محدودهٔ مجاز عمل کند و Kill Switch آن را لغو کند.

## BUG-109 — Consent و ترتیب شروع Voice/Gemini Live/Eye

**تغییرات سورس:** مسیر شروع Eye همچنان به consent صریح، تنظیم فعال، Capture در دسترس و Voice Live آماده وابسته است. Gemini Live اکنون `gemini-4-live` را به‌عنوان مدل اصلی شروع می‌کند و در صورت شکست Handshake به `gemini-live-1` و سپس `gemini-3.8-live` می‌رود؛ fallback فقط هنگام شروع نشست است. startup budget کلی ۷۵ ثانیه است. شروع Live در نبود میکروفن یا بلندگو نباید صرفاً به‌خاطر نبود دستگاه شکست بخورد.

**باقی‌مانده:** اجرای تست‌های consent/rollback/cancellation روی HEAD و پذیرش Windows برای شروع و توقف Live/Eye، نبود دستگاه، permission و قطع شبکه.

**معیار بستن:** بدون consent هیچ capture پیوسته‌ای شروع نشود؛ Eye قبل از Ready شدن Live فعال نشود؛ شکست startup یا قطع نشست وضعیت واقعی و خطای قابل‌فهم بدهد.

## BUG-110 — وضعیت واقعی Eye/Vision و خطای Live

**تغییرات سورس:** Transport علت redacted آخرین شکست را نگه می‌دارد؛ Host نشست Live متوقف‌شده را reap می‌کند، status را از Ready خارج می‌کند و خطا را به Diagnostics می‌فرستد. Voice UI افت نشست را پایش می‌کند و علت خطا را نمایش می‌دهد. Eye با تنظیم پیش‌فرض هر ۲ ثانیه و سقف ۳۰ فریم در دقیقه کار می‌کند؛ روشن بودن Setting به‌تنهایی active بودن Eye را ثابت نمی‌کند.

**باقی‌مانده:** تست‌های stale/stalled/error، قطع Transport و restart روی HEAD فعلی؛ بررسی اینکه accepted-frame count و freshness با تصویر واقعاً رسیده به Live منطبق باشند.

**معیار بستن:** Live مرده Ready گزارش نشود؛ علت قطع تا حد امن حفظ شود؛ active فقط با فریم پذیرفته‌شده و تازه گزارش شود.

## BUG-111 — Screenshot attachment در قرارداد UI Bridge

**ریشه/اثر:** Screenshot باید از مسیر typed/versioned به Conversation هدف برسد و از transcript یا scope اشتباه نشت نکند.

**باقی‌مانده:** parity بین Schema، Generated TypeScript، Rust producer و UI listener؛ تست end-to-end اندازه/یک‌باره بودن Capture، ارسال به Conversation صحیح و رفتار Route بدون Vision.

**معیار بستن:** Screenshot دقیقاً به Conversation هدف برسد؛ payload تصویر به Route متنی ارسال نشود؛ شکست/رد Capture به‌درستی گزارش شود.

## BUG-112 — Updater graceful shutdown

**ریشه/اثر:** Update باید منتظر خروج واقعی process باشد؛ Close to Tray نباید به‌اشتباه خروج تلقی شود. رد Force Close باید Update را لغو کند و Kira را باز بگذارد.

**باقی‌مانده:** اجرای نصب‌شدهٔ Windows با Close to Tray روشن/خاموش، خروج process tree، رد Force Close و تأیید Force Close.

**معیار بستن:** هیچ فایل در حال استفاده‌ای هنگام Update جایگزین نشود؛ رد Force Close به توقف Update منجر شود؛ ادامه فقط پس از خروج واقعی انجام شود.

## BUG-119 — پیوستگی Eye → Chat و وضعیت Tool

**تغییرات سورس:** Chat می‌تواند فریم پذیرفته‌شدهٔ Eye را از Tool فقط‌خواندنی بخواند؛ Screenshot قبلی بدون Capture مجدد و فقط در همان Conversation قابل‌استفاده است؛ cache با Privacy denial پاک می‌شود؛ Gateway تصویر را بر اساس capability واقعی Vision route می‌کند؛ UI تا terminal event معتبر busy/activity را آزاد نمی‌کند. برای اشاره به نقطه‌ای از تصویر تمام‌صفحه، marker داخلی `[[at:X,Y]]` از متن نمایش‌داده‌شده حذف می‌شود و Reply Island کنار نقطه قرار می‌گیرد.

**باقی‌مانده:** اجرای تست‌های Rust/Host/UI روی HEAD فعلی و پذیرش Windows برای Eye تازه، سؤال پیگیری، Conversation دیگر، Route متنی، لغو درخواست و جای‌گذاری Island در DPI/چندمانیتور.

**معیار بستن:** فریم stale یا متعلق به Conversation دیگر استفاده نشود؛ Route متنی image bytes نگیرد؛ هر درخواست دقیقاً یک terminal event داشته باشد؛ marker داخلی هرگز به کاربر نمایش داده نشود.

---

باگ را فقط پس از تست مرتبط و تأیید معیار بستن حذف کنید. کار معماری/بهینه‌سازی که باگ نیست در `PROJECT_TRACKER.md` می‌ماند.
