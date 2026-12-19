# Local Tester

> این فایل فقط چک‌لیست اجرای تست‌های مالک روی Windows است، نه Tracker مستقل. وضعیت رسمی هر مورد فقط در PROJECT_TRACKER.md یا Bugsbunny.md نگهداری می‌شود؛ بعد از تست، نتیجه را در همان مدخل رسمی ثبت کنید.
>
> فقط مواردی آمده‌اند که کدنویسی و بررسی‌های قابل‌اجرا تمام شده و تنها پذیرش باقی‌مانده، تست محلی مالک روی Windows است. موارد دارای مانع CI، کار سورسی یا Root Cause باز عمداً خارج‌اند.
>
> هر مورد جدید باید ابتدا در انتهای مدخل رسمی خودش در `PROJECT_TRACKER.md` یا `Bugsbunny.md` با عبارت «کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.» مشخص شود و سپس با چک‌لیست و معیار بستن به این فایل اضافه شود. وضعیت رسمی فقط در همان مدخل اصلی تغییر می‌کند.

## Bugs

### BUG-006 — SecretLease / Gemini Live lifecycle
**وضعیت رسمی:** [a] — CI سبز؛ پذیرش نصب‌شدهٔ Windows باقی است.  
**CI:** [Secret Lifecycle 50550684318](https://github.com/alizesta/Kira/actions/runs/50550684318) — موفق، ۱۴ مرحله سبز.
- [ ] اتصال واقعی Gemini Live در Kira نصب‌شده.
- [ ] توقف Session و آزادسازی SecretLease.
- [ ] reconnect و تأیید برقراری مجدد اتصال.
- [ ] مسیر خطا/قطع اتصال بدون باقی‌ماندن Secret یا تغییر رفتار اتصال.
**بستن:** فقط پس از موفقیت همهٔ سناریوها روی نسخهٔ نصب‌شدهٔ Windows.

### BUG-094 — Google/Gemini Credential Vault و چند Slot
**وضعیت رسمی:** [a] — Windows CI سبز؛ پذیرش روی پروفایل Windows مالک باقی است.  
**CI:** [Secret Lifecycle 50550684318](https://github.com/alizesta/Kira/actions/runs/50550684318) — موفق، ۱۴ مرحله سبز.
- [ ] مهاجرت Credentialهای موجود در Windows Credential Manager.
- [ ] رفتار Credential غیرقابل‌خواندن و وضعیت needs_reentry.
- [ ] افزودن و ویرایش چند کلید مستقل Google.
- [ ] حذف یک Slot بدون اثر بر Slotهای دیگر.
- [ ] فعال/غیرفعال‌کردن Slotها و حفظ ترتیب و وضعیت.
- [ ] Failover هنگام Quota و انتخاب کلید بعدی.
- [ ] Backup/Restore کامل و تطبیق ترتیب و وضعیت Slotها.
**بستن:** همهٔ سناریوها روی پروفایل واقعی Windows مالک موفق شوند؛ CI به‌تنهایی کافی نیست.

### BUG-086 — خاموش‌سازی درخت Process سرور MCP
**وضعیت رسمی:** پیاده‌سازی موجود؛ Windows descendant acceptance باقی است.
- [ ] اجرای Child و Grandchild که Pipeهای stdout/stderr را به ارث می‌برند.
- [ ] فراخوانی close() و تأیید پایان تمام Descendantها.
- [ ] تأیید پایان Reader threadها و نبود Handle/Thread معلق.
- [ ] تست timeout و خروج غیرعادی Child؛ Shutdown باید bounded بماند.
**بستن:** هیچ Descendant یا Reader پس از close باقی نماند و Shutdown در خطاها محدود به deadline بماند.

### BUG-098 — خواندن Windows Event Viewer
**وضعیت رسمی:** اصلاح سورس انجام شده؛ Windows verification باقی است.
- [ ] اجرای ابزار برای کانال‌های Application و System.
- [ ] دریافت نتیجهٔ ساختاریافته یا خطای دسترسی مستقل و روشن برای هر کانال.
- [ ] بررسی Redaction داده‌های حساس.
- [ ] بررسی Cancellation و محدودیت حجم خروجی.
**بستن:** رفتار هر دو کانال و Redaction، Cancellation و bounded output تأیید شوند.

## Tasks / UI acceptance

### OPT-033 — Windows junction / reparse-point behavior
**وضعیت رسمی:** [a] — تست Windows باقی است.
- [ ] اجرای تست Junction و Reparse Point روی Windows.
- [ ] ثبت نتیجه و محدودیت‌ها در مدخل OPT-033 در PROJECT_TRACKER.md.

### SEC-007 — Rendered lifecycle verification
**وضعیت رسمی:** [a] — بررسی Rendered lifecycle روی Windows باقی است.
- [ ] اجرای سناریوی Rendered lifecycle روی Windows.
- [ ] ثبت شواهد در مدخل SEC-007 در PROJECT_TRACKER.md.

### SEC-018 — Windows security acceptance
**وضعیت رسمی:** [a] — پذیرش Windows باقی است.
- [ ] اجرای معیارهای اصلی SEC-018 روی Windows.
- [ ] ثبت نتیجه و شواهد در مدخل SEC-018 در PROJECT_TRACKER.md.

### SEC-021 — Windows benchmark
**وضعیت رسمی:** [a] — Benchmark ویندوز باقی است.
- [ ] اجرای Benchmark طبق معیارهای SEC-021.
- [ ] ثبت اعداد خام، شرایط اجرا و نتیجه در PROJECT_TRACKER.md.

### SEC-022 — Windows security acceptance
**وضعیت رسمی:** [a] — پذیرش Windows باقی است.
- [ ] اجرای معیارهای اصلی SEC-022 روی Windows.
- [ ] ثبت نتیجه و شواهد در PROJECT_TRACKER.md.

### OPT-050 — WebView visual acceptance
**وضعیت رسمی:** [a] — بررسی بصری WebView روی Windows باقی است.
- [ ] بررسی WebView در Kira نصب‌شده روی Windows.
- [ ] ثبت نتیجهٔ بصری و ایرادها در مدخل OPT-050 در PROJECT_TRACKER.md.

### UI-001 — Mika/Ren chat visual acceptance
**وضعیت رسمی:** [~] — سورس و تست‌های UI سبز؛ بررسی بصری Windows باقی است.
- [ ] بررسی Palette، Portrait و Empty State چت Mika.
- [ ] بررسی Palette، Portrait و Empty State چت Ren.
- [ ] ثبت نتیجه در مدخل UI-001 در PROJECT_TRACKER.md.

---

## خارج از این فهرست
OPT-070، OPT-051، BUG-044، BUG-096، OPT-075 و KRP-026 هنوز مانع CI، بررسی سورس، تست‌های غیرمحلی یا معیارهای حل‌نشده دارند؛ بنابراین صرفاً منتظر تست محلی Windows نیستند.
