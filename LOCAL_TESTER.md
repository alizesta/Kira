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

### BUG-100 — Gemini Reliability
**وضعیت رسمی:** [a] — پیاده‌سازی و CI لینوکس/ویندوز سبز؛ پذیرش Runtime و تطبیق خطای واقعی روی Kira نصب‌شده باقی است.  
**Source commit:** `96bf455`  
**CI:** [Gemini Provider Reliability 50552205182](https://github.com/alizesta/Kira/actions/runs/50552205182) — موفق؛ ۱۵۰ تست در Linux و ۱۵۰ تست در Windows، بدون شکست.
- [ ] Kira نصب‌شده را به build شامل commit `96bf455` به‌روزرسانی و اجرای واقعی آن را تأیید کن.
- [ ] یک گفت‌وگوی عادی Gemini اجرا کن؛ پاسخ باید با پایان طبیعی `STOP` تکمیل شود.
- [ ] هنگام دریافت پاسخ، Cancellation را بعد از مشاهده بخشی از متن امتحان کن؛ درخواست باید Cancelled بماند، نه Completed، و Tool Call معلق اجرا نشود.
- [ ] یک پاسخ محدودشده/قطع‌شده را بررسی کن؛ `MAX_TOKENS`، `CONTINUATION` و EOF بدون finish reason نباید پاسخ موفق کامل نمایش دهند.
- [ ] خطای واقعی `bad_request` را بازتولید کن و Request ID، HTTP status، Google status/reason و field path امن را ثبت کن؛ بدنه خام، Prompt، URL یا کلید نباید در UI/diagnostic ظاهر شود.
- [ ] نتیجه را با Request ID به این مدخل در `Bugsbunny.md` و `PROJECT_TRACKER.md` برگردان.
**بستن:** گفت‌وگوی عادی، Cancellation و رفتار stream روی build نصب‌شده موفق باشند و خطای واقعی با Request ID و جزئیات امن قابل تشخیص باشد. `CONTINUATION` در نسخه فعلی عمداً incomplete گزارش می‌شود؛ resume خودکار هنوز پیاده‌سازی نشده است.

### OPT-059 — Gemini Live warm-start Windows performance acceptance
**وضعیت رسمی:** [a] — پیاده‌سازی و تست اختصاصی Windows CI سبز؛ اندازه‌گیری نصب‌شدهٔ مالک باقی است.  
**CI:** [Voice Live Transport 50555321913](https://github.com/alizesta/Kira/actions/runs/50555321913) — هر چهار مرحله موفق.
- [ ] روی یک دستگاه Windows و یک نسخهٔ نصب‌شدهٔ Kira، baseline پیش از تغییر و build شامل OPT-059 را با provider/model، شبکه، ورودی/خروجی صوتی و شرایط یکسان اجرا کن.
- [ ] برای هر build حداقل ۳۰ شروع مستقل Live ثبت کن؛ از زمان فرمان صریح شروع تا اولین audio واقعاً ارسال‌شده به مدل، فقط با timestamp یکنواخت/monotonic و بدون ثبت transcript، audio یا API key.
- [ ] برای هر دو مجموعه p50 و p95 را جداگانه محاسبه و تعداد نمونه‌ها و شرایط اجرا را ثبت کن؛ خطاها، timeoutها و reconnectها را از نمونه‌های موفق پنهان یا حذف نکن و جداگانه گزارش کن.
- [ ] تأیید کن پیش از رضایت صریح هیچ media ارسال نمی‌شود و لغو consent هنگام startup باعث فعال‌شدن Local Voice نمی‌شود؛ این موارد در CI پوشش داده شده‌اند اما در نسخهٔ نصب‌شده نیز smoke-test شوند.
- [ ] نتیجه و اعداد خام را در مدخل OPT-059 در `PROJECT_TRACKER.md` ثبت کن.
**بستن:** p50/p95 قبل و بعد با روش یکسان ثبت شوند، رفتار consent در نسخهٔ نصب‌شده تأیید شود و نتیجهٔ واقعی بدون ادعای بهبودِ اثبات‌نشده گزارش شود.

### OPT-060 — Speculative ASR / Persian-English Windows speech acceptance
**وضعیت رسمی:** [a] — پیاده‌سازی و CI اختصاصی Linux/Windows سبز؛ اندازه‌گیری گفتار واقعی روی Kira نصب‌شده باقی است.  
**CI:** [Voice Runtime Speculative ASR 50581008345](https://github.com/alizesta/Kira/actions/runs/50581008345) — Linux: 83 passed؛ Windows: 82 passed.
- [ ] از build قبل از OPT-060 و build شامل commit `ebd3fee` روی همان دستگاه Windows استفاده کن؛ میکروفون، مدل، gain، محیط و نسخهٔ ASR را ثابت نگه دار.
- [ ] برای هر build حداقل ۳۰ utterance مستقل اجرا کن؛ فارسی و انگلیسی را متوازن کن و متن مرجع هر utterance را پیش از اجرا ثبت کن.
- [ ] در بخشی از utteranceها مکث طبیعی ۲۵۰ تا ۳۵۰ میلی‌ثانیه‌ای وسط جمله ایجاد کن و سپس ادامه بده؛ هیچ draft نباید باعث قطع جمله شود و نتیجهٔ draft قدیمی پس از resume نباید نمایش داده شود.
- [ ] چند utterance کوتاه و بلند، مکث انتهای جمله و گفتار با نویز ثابت پس‌زمینه را آزمایش کن؛ transcript نهایی نباید کلمات انتهایی را زودتر از موعد حذف کند.
- [ ] با ضبط صفحه/صدا، فاصلهٔ پایان واقعی گفتار تا نمایش transcript نهایی را برای هر utterance اندازه بگیر؛ p50 و p95 را جداگانه برای baseline و build جدید محاسبه کن.
- [ ] تعداد early-cutoffها را در هر build ثبت کن: transcriptی که واژه/بخش انتهایی متن مرجع را به علت endpoint زودهنگام از دست داده باشد.
- [ ] هنگام مکث و resume بررسی کن draft به‌تنهایی هیچ Tool، Fast Path یا درخواست provider را فعال نمی‌کند؛ فقط transcript نهایی مجاز است.
- [ ] چند دقیقه صدای ثابت محیط (مثل فن) بدون گفتار و سپس همراه گفتار پخش کن؛ false transcript و قطع زودهنگام را ثبت کن. فعلاً steady-noise escape جدیدی فعال نیست.
- [ ] تعداد نمونه‌ها، شرایط ضبط، p50/p95 و early-cutoff count قبل/بعد را در مدخل OPT-060 در `PROJECT_TRACKER.md` ثبت کن.
**بستن:** اعداد واقعی قبل/بعد و early-cutoff count ثبت شوند؛ مکث-و-resume، نویز ثابت و عدم اجرای ابزار توسط draft روی نسخهٔ نصب‌شده تأیید شوند. اگر نویز ثابت failure واقعی نشان نداد، endpoint اضافی اضافه نکن.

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
