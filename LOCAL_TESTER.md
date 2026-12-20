# Local Tester

> **توقف به درخواست مالک (2026-12-20): تمام موارد این فایل فعلاً غیرفعال‌اند؛ هیچ تستی را شروع یا اجرا نکنید تا مالک صریحاً فعال‌سازی را اعلام کند.**

> این فایل چک‌لیست پذیرش Windows مالک است. کار سورسی/CI در PROJECT_TRACKER.md و یافته‌های باگ در Bugsbunny.md نگهداری می‌شوند؛ موارد صرفاً Windows-only اینجا فهرست می‌شوند تا در صف فعال تکرار نشوند.
>
> فقط مواردی آمده‌اند که کدنویسی و بررسی‌های قابل‌اجرا تمام شده و تنها پذیرش باقی‌مانده، تست محلی مالک روی Windows است. موارد دارای مانع CI، کار سورسی یا Root Cause باز عمداً خارج‌اند.
>
> این موارد چک‌لیست اجرایی‌اند، نه کار مجاز برای شروع پیش از عبور از دروازهٔ Build. اجرای همهٔ سناریوهای زیر **تا زمان رفع BUG-107 و سبزشدن Build/Host CI روی HEAD جدید ممنوع/متوقف است**؛ پس از آن مواردی را که واقعاً فقط پذیرش Windows می‌خواهند اجرا کنید.
>
> موردی که هنوز کار سورسی، Root Cause یا CI باز دارد نباید به‌عنوان تست آماده وارد این فهرست شود. بعد از هر تست، شواهد و نتیجهٔ نهایی را در مدخل باگ/تسک مربوط ثبت کنید.

## Bugs

### BUG-044 — پذیرش سخت‌افزار صوتی و رفتار نصب‌شده (غیرفعال)

- **وضعیت:** [d] متوقف به درخواست مالک؛ اجرا نکنید تا اعلام فعال‌سازی.
- **پیش‌نیاز:** Full Windows Installer CI روی HEAD مربوطه باید سبز باشد.
- روی نسخهٔ نصب‌شدهٔ Kira، شروع/توقف سرویس صوتی و restart Host را با دستگاه صوتی واقعی بررسی کنید.
- ورودی و خروجی میکروفون واقعی را در چرخهٔ عادی اجرا و پس از restart بررسی کنید؛ نبود دستگاه/دسترسی باید خطای کنترل‌شده بدهد و Crash یا hang رخ ندهد.
- شواهد: نسخه/commit نصب‌شده، مدل دستگاه، مراحل اجرا و لاگ مرتبط را ثبت کنید.
- **معیار پذیرش:** بدون Access Violation یا Crash؛ سرویس پس از restart سالم بماند و مسیر صوتی واقعی کار کند.

### BUG-095 — پذیرش زندهٔ Desktop Agent و ابزارهای Chat (غیرفعال)

- **وضعیت:** [d] متوقف به درخواست مالک؛ اجرا نکنید تا اعلام فعال‌سازی.
- **پیش‌نیاز:** latest-head Windows CI شامل Desktop و Host tests و Installer باید سبز باشد.
- از UI چت عادی، فهرست Process/Window را بخواهید؛ نمایش ابزار، انتظار Approval، نتیجه و خطا را بررسی کنید.
- برای یک برنامهٔ عادی، Approval را رد کنید و مطمئن شوید برنامه اجرا/بسته نمی‌شود؛ سپس با تأیید، launch/activate را انجام دهید و نتیجه را از مشاهدهٔ تازهٔ Process/Window تأیید کنید.
- بستن Window و Process را جداگانه آزمایش کنید؛ برنامهٔ بدون Window، tray-only، Save prompt و timeout باید بدون force-kill رفتار fail-closed داشته باشند.
- Steam را با نام طبیعی جست‌وجو/باز کنید؛ prompt باید نام Steam را نشان دهد. Deny نباید launch کند؛ Approve باید در مشاهدهٔ تازهٔ Process/Window دیده شود. Duplicate name و stale target باید رد شوند.
- درخواست محاوره‌ای فارسی برای Paint را یک‌بار اجرا کنید؛ Gemini باید نام برنامه را تشخیص دهد، Approval نمایش داده شود و Paint باز شود. Alias و عبارت طبیعی در Memory ذخیره شوند؛ تکرار همان درخواست باید بدون دور Gemini از Fast Path استفاده کند. Denial/ambiguity/failure نباید چیزی یاد بگیرد.
- UIA named click را پس از scan روی foreground window زنده آزمایش کنید؛ هدف stale/hidden/sensitive نباید کلیک شود.
- **معیار پذیرش:** تمام سناریوها با نتیجهٔ واقعی، بدون اعلام موفقیت بر اساس صرفاً ارسال input، تأیید شوند.

### BUG-006 — SecretLease / Gemini Live lifecycle
**وضعیت رسمی:** [a] — CI سبز؛ پذیرش نصب‌شدهٔ Windows باقی است.  
**CI:** [Secret Lifecycle 50583141207](https://github.com/alizesta/Kira/actions/runs/50583141207) — ۱۴ بررسی امنیتی/چرخه‌عمر روی Windows سبز؛ [Voice Live Transport 50583141217](https://github.com/alizesta/Kira/actions/runs/50583141217) نیز هر چهار مرحله consent/Host/Bridge را گذراند.
- [ ] اتصال واقعی Gemini Live در Kira نصب‌شده.
- [ ] توقف Session و آزادسازی SecretLease.
- [ ] reconnect و تأیید برقراری مجدد اتصال.
- [ ] مسیر خطا/قطع اتصال بدون باقی‌ماندن Secret یا تغییر رفتار اتصال.
**بستن:** فقط پس از موفقیت همهٔ سناریوها روی نسخهٔ نصب‌شدهٔ Windows.

### BUG-094 — Google/Gemini Credential Vault و چند Slot (شامل پذیرش SEC-003)
**وضعیت رسمی:** [a] — Windows CI سبز؛ پذیرش روی پروفایل Windows مالک باقی است.  
**CI:** [Secret Lifecycle 50583141207](https://github.com/alizesta/Kira/actions/runs/50583141207) — همهٔ تست‌های SecretLease، Google key slots، Backup/Restore و Windows Credential Manager سبز.
- [ ] مهاجرت Credentialهای موجود در Windows Credential Manager.
- [ ] رفتار Credential غیرقابل‌خواندن و وضعیت needs_reentry.
- [ ] افزودن و ویرایش چند کلید مستقل Google.
- [ ] حذف یک Slot بدون اثر بر Slotهای دیگر.
- [ ] فعال/غیرفعال‌کردن Slotها و حفظ ترتیب و وضعیت.
- [ ] Failover هنگام Quota و انتخاب کلید بعدی.
- [ ] Backup/Restore کامل و تطبیق ترتیب و وضعیت Slotها.
- [ ] مهاجرت/rollback قرارداد SEC-003: failure injection یا قطع فرایند حین migration، بازیابی journal و عدم حذف کلید پیش از تأیید همهٔ slotها.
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

### BUG-096 — Chat session compaction UI acceptance
**وضعیت رسمی:** [a] — سورس و CI قرارداد/dispatch روی Linux و Windows سبز؛ فقط پذیرش UI روی Kira نصب‌شدهٔ Windows باقی است.
**CI:** [IPC Dispatch Verification 50583914844](https://github.com/alizesta/Kira/actions/runs/50583914844) — هر دو Job موفق؛ Windows Event Viewer، manual compaction/checkpoint، ASR host build و Tauri Host dispatch pool همگی سبز. [Emotion Persistence 50584060631](https://github.com/alizesta/Kira/actions/runs/50584060631) نیز روی هر دو سیستم‌عامل و با lockfile reproducibility موفق شد.
- [ ] پس از سبزشدن دروازهٔ سراسری BUG-107، Kira نصب‌شده را به build تأییدشده به‌روزرسانی کن و commit/version را ثبت کن.
- [ ] در یک Session معتبر `/compact` را اجرا کن؛ وضعیت busy/start باید فقط برای همان Session نمایش داده شود.
- [ ] پایان موفق و شکست باید state را ببندند و UI در حالت busy باقی نماند.
- [ ] پس از Restart، checkpoint فشرده‌شده باقی باشد و transcript اصلی ناخواسته بازنویسی نشده باشد.
**بستن:** اجرای واقعی UI و checkpoint پایدار تأیید شود؛ صرف عبور تست قرارداد کافی نیست.

### OPT-059 — Gemini Live warm-start Windows performance acceptance
**وضعیت رسمی:** [a] — پیاده‌سازی و تست اختصاصی Windows CI سبز؛ اندازه‌گیری نصب‌شدهٔ مالک باقی است.  
**CI:** [Voice Live Transport 50583141217](https://github.com/alizesta/Kira/actions/runs/50583141217) — هر چهار مرحلهٔ no-prewarm، consent revocation، Host adapter و Bridge lifecycle موفق.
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

### OPT-063 — Minimal thinking and bounded fast-model acceptance
**وضعیت رسمی:** [a] — پیاده‌سازی و CI متمرکز Linux/Windows سبز؛ پذیرش Runtime روی Windows باقی است.
**CI:** [Gemini Provider Reliability 50583034528](https://github.com/alizesta/Kira/actions/runs/50583034528) — تست‌های kira-chat و kira-providers روی هر دو سیستم‌عامل موفق.
- [ ] Kira نصب‌شده را به build شامل تغییرات OPT-063 به‌روزرسانی کن و نسخه/commit را ثبت کن.
- [ ] چند سؤال کوتاه فارسی و انگلیسی دربارهٔ وضعیت اقدام، ریسک و شمارهٔ عنصر بپرس؛ تأیید کن Usage/diagnostic مدل انتخاب‌شده را gemini-flash-lite-latest نشان می‌دهد.
- [ ] چند درخواست طولانی/چندبخشی شامل واژه‌هایی مثل «انجام شد» یا «خطرناک» اجرا کن؛ باید روی مدل تنظیم‌شدهٔ اصلی بمانند و به مسیر Fast-Lite نروند.
- [ ] برای یک مجموعهٔ ثابت از پرسش‌های کوتاه، پاسخ‌ها را با baseline پیش از تغییر مقایسه کن؛ تعداد نمونه، صحت/خطا و موارد ابهام را ثبت کن.
- [ ] زمان اولین توکن و زمان تکمیل را برای حداقل ۳۰ نمونه قبل/بعد، با مدل/شبکه/دستگاه یکسان ثبت و p50/p95 را محاسبه کن؛ شکست‌ها را جداگانه گزارش کن.
- [ ] تأیید کن Role Minimal Thinking به‌صورت مستقل عمل می‌کند و مدل‌های پشتیبانی‌نشده پارامتر ناسازگار دریافت نمی‌کنند.
**بستن:** مدل واقعی انتخاب‌شده، نمونه‌های accuracy، p50/p95 و خطاها روی Windows ثبت شوند؛ بدون دادهٔ baseline ادعای بهبود مطرح نشود.
## Tasks / UI acceptance

### OPT-072 — Smooth pointer trajectory (disabled)
- **Status:** [d] متوقف به درخواست مالک؛ اجرا نکنید تا اعلام فعال‌سازی.
- روی دسکتاپ واقعی، حرکت اشاره‌گر را با مدت کوتاه و بلند بررسی کنید؛ مسیر باید نرم و مقصد دقیق باشد.
- لغو درخواست، Kill Switch و User Takeover را هنگام حرکت امتحان کنید؛ حرکت متوقف و فقط ورودی متعلق به Kira آزاد شود.
- **بستن:** تمام سناریوها روی دسکتاپ واقعی Windows موفق شوند؛ CI fake-backend به‌تنهایی کافی نیست.

### OPT-085 — Conversation memory continuity (disabled)
- **Status:** [d] متوقف به درخواست مالک؛ اجرا نکنید تا اعلام فعال‌سازی.
- یک واقعیت بی‌خطر را در چت Kira بیان کنید؛ در چت متنی جدید و جلسهٔ Gemini Live جدید بررسی کنید که بازیابی شود.
- همان سناریو را برای Ren و Mika اجرا کنید؛ اطلاعات Kira نباید به شخصیت‌های دیگر نشت کند.
- یک واقعیت جدید را در Live یاد بگیرید و بررسی کنید در جلسهٔ بعدی قابل استفاده باشد.
- **بستن:** تداوم حافظه در چت و Live تأیید و جداسازی حافظهٔ هر سه شخصیت اثبات شود.

### OPT-087 — Structured-first desktop tool selection (disabled)
- **Status:** [d] متوقف به درخواست مالک؛ اجرا نکنید تا اعلام فعال‌سازی.
- در چت عادی و Gemini Live از Kira بخواهید یک برنامه را باز کند و یک shortcut را اجرا کند؛ باید از `desktop_open_app` و `desktop_key_combo` استفاده کند.
- از Kira بخواهید روی یک دکمهٔ نام‌دار کلیک کند؛ باید مسیر named UIA و `desktop_click` را انتخاب کند.
- از Kira بخواهید یک دایره رسم کند؛ استفاده از pixel path در این سناریو مجاز و مورد انتظار است.
- **بستن:** انتخاب ابزار در هر سه سناریو با مشاهدهٔ واقعی tool callها تأیید شود.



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

### OPT-052 — Desktop keyboard, drag and kill-switch acceptance
**وضعیت:** پیاده‌سازی در سورس؛ تست تعاملی مالک بعد از رفع دروازه BUG-107.
- [ ] `desktop_key` فقط کلیدهای allowlist را بپذیرد و کلید ناشناخته را رد کند.
- [ ] `desktop_drag` بین دو کنترل مشخص انجام شود و دکمه در تمام مسیرهای خطا/لغو آزاد شود.
- [ ] Ctrl+Alt+Pause و دکمهٔ Kill در Composer هر دو Kill Switch را فعال/غیرفعال کنند.
- [ ] هنگام Kill یا لغو، هیچ ورودی متعلق به Kira باقی نماند و پس از `engaged:false` کنترل دوباره فعال شود.
**بستن:** تمام موارد روی نسخهٔ Windows ساخته‌شده از HEAD سبز، با ثبت نسخه و نتیجه.

### OPT-054 / OPT-055 / OPT-056 — UIA snapshot، کلیک بدون جابه‌جایی Cursor و User-takeover
**وضعیت:** سورس/آزمون‌های Fake موجود؛ پذیرش تعاملی Windows پس از رفع BUG-107.
- [ ] Snapshot کنترل‌های Password/Secure را حذف کند و کنترل پوشیده/غیرقابل‌مشاهده را به‌عنوان هدف قابل کلیک عرضه نکند.
- [ ] در Notepad و یک پنجره با منو/Popup، UIA Invoke/Toggle بدون حرکت Cursor اجرا شود؛ مسیر fallback فقط وقتی لازم است استفاده شود.
- [ ] روی DPIهای 100/125/150/200 درصد و چند مانیتور، مختصات هدف اشتباه نشود؛ پنجرهٔ Foreground تغییرکرده به‌عنوان target stale رد شود.
- [ ] حرکت عمدی Cursor یا ورودی دستی مالک، عملیات Kira را متوقف کند؛ Kira فقط ورودی‌ای را آزاد کند که خودش فشرده است.
- [ ] kill switch در میانهٔ Type/Drag/Click فوراً اثر کند و هیچ دکمه/کلیدی گیر نکند.
**بستن:** تمام سناریوها روی Windows واقعی با ثبت DPI، مانیتورها و نتیجهٔ هر مورد.

### OPT-053 — Local command Fast Path benchmark
**وضعیت:** سورس OPT-057 + OPT-061 ادغام شده و تست‌های parser/Host روی Linux و Windows سبز هستند؛ بنچمارک واقعی Windows پس از رفع BUG-107 و پذیرش تعاملی باقی است.
- [ ] دستورات فارسی و انگلیسی یک‌مرحله‌ای را با Fast Path اجرا و زمان شروع تا نتیجه را ثبت کن.
- [ ] همان مجموعه را با Gemini round-trip مقایسه کن؛ تعداد نمونه‌ها و شرایط شبکه/مدل را ثابت نگه دار.
- [ ] p50/p95/p99 را جداگانه برای Fast Path و Gemini گزارش کن؛ شکست‌ها/تأییدها/لغوها را از داده حذف نکن.
- [ ] فرمان ناشناخته به Gemini برسد؛ رد تأیید، ابهام و لغو نباید اجرا یا یادگیری Alias ایجاد کند.
**بستن:** دادهٔ خام، شرایط و اعداد p50/p95/p99 در مدخل OPT-057 ثبت شود.

### OPT-057 + OPT-061 — Bilingual Desktop Fast Path (Owner Windows acceptance)
**وضعیت:** سورس ادغام شده؛ تست‌های parser در Linux و Windows موفق، Host compile و هر دو regression مربوط به Fast Path روی Windows موفق‌اند. فقط پذیرش تعاملی روی Windows واقعی و بنچمارک OPT-053 باقی است.
- [ ] از Local Voice، فرمان‌های فارسی و انگلیسی «اسکرول پایین»، «scroll up»، «page down» و scroll عددی را اجرا کن؛ فقط همان Action تشخیص‌داده‌شده اجرا شود.
- [ ] پس از یک scroll موفق، «again» و «a little more» را در همان نشست و زیر ۱۵ ثانیه امتحان کن؛ جهت حفظ شود، «a little more» یک notch باشد.
- [ ] پس از گذشت ۱۵ ثانیه، پس از Action غیر-Scroll، و از نشست/شخصیت دیگر، تکرار نباید Scroll قبلی را اجرا کند.
- [ ] متن انگلیسی داخل `"…"` و متن فارسی داخل `«…»` را تایپ کن؛ متن باید دقیقاً حفظ شود و تأیید Elevated همان Action الزامی باشد. تایپ بدون نقل‌قول نباید Fast Path شود.
- [ ] فرمان مرکب مثل `scroll down and click save` و `type "hello" and scroll down` را امتحان کن؛ هیچ Action محلی جزئی اجرا نشود و transcript کامل و بدون تغییر به Gemini برسد.
- [ ] تعداد درخواست‌های Provider را بررسی کن: فرمان یک‌مرحله‌ای موفق نباید درخواست Gemini بسازد؛ فرمان مرکب باید دقیقاً از مسیر Gemini عبور کند.
- [ ] نتیجهٔ واقعی page scroll و تکرار را روی پنجرهٔ هدف بررسی کن؛ از حرکت ناخواستهٔ Pointer یا تغییر Focus جلوگیری شود.
**بستن:** همهٔ موارد روی Windows واقعی سبز؛ برای بنچمارک OPT-053 تعداد نمونه، شرایط شبکه/مدل و دادهٔ خام ثبت و p50/p95/p99 Fast Path و Gemini جداگانه گزارش شود.

### OPT-068 — Google-only Keys UI و پاک‌سازی Provider/Routeهای سفارشی
**وضعیت:** UI قبلاً در Kira تأیید شده؛ Reset واقعی و Credential Manager روی Windows هنوز پذیرش می‌خواهد.
- [ ] قبل از Reset از `providers_user.json` و `settings.json` نسخهٔ پشتیبان سالم ایجاد شود.
- [ ] مسیرهای سفارشی و metadata مربوط پاک شوند؛ Google key slots و وضعیت فعال/غیرفعال آن‌ها حفظ شوند.
- [ ] Credentialهای Providerهای غیر-Google بازنشسته شوند؛ کلیدها و Credentialهای نامرتبط بدون تغییر بمانند.
- [ ] پس از Restart، Gemini/Google همچنان کار کند و هیچ Route سفارشی قدیمی دوباره ظاهر نشود.
**بستن:** Backup قابل‌بازیابی، پاک‌سازی Credential Manager و سلامت Google روی نسخهٔ نصب‌شده تأیید شود.

### OPT-081 — Gemini Live desktop control with screen vision
**وضعیت:** سورس کامل و تست‌های Linux سبز (bridge 18، kira-host lib 19 تست `live`)؛ فقط پذیرش Windows باقی است. پس از رفع BUG-107 اجرا شود. Commitها: `c34c7e5`، `0b26b42`، `4e357c1`، `3309a70`، `e459379`.
- [ ] Kira را با شخصیت Kira اجرا کن، Eye mode/اشتراک زندهٔ صفحه (OPT-051) را با رضایت صریح روشن کن و Gemini Live را شروع کن.
- [ ] با صدا بگو «Notepad را باز کن و یک خط تایپ کن»؛ برای هر عمل Elevated پیام تأیید در UI بیاید، با رد کردن اجرا نشود و با تأیید اجرا شود.
- [ ] با اشتراک صفحه خاموش بگو روی جایی کلیک کند؛ باید با خطای «اشتراک صفحه خاموش است» رد شود و کلیکی انجام نشود.
- [ ] کلیک/درگ بدون `desktop_screen`/`desktop_scan` تازه (۲۰ ثانیه) رد شود و بعد از باز کردن برنامه/تغییر پنجره/کلید دوباره نگاه بخواهد.
- [ ] کیرا پس از هر عمل فریم بعدی را بررسی کند و اگر صفحه تغییر نکرد موفقیت را ادعا نکند.
- [ ] Ctrl+Alt+Pause وسط یک عمل Live همه‌چیز را متوقف کند و هیچ دکمه/کلیدی گیر نکند؛ کاراکتر دیگری (Mika/Ren) هیچ ابزار desktop نبیند.
- [ ] نتیجه (نسخه/commit، شرایط، موفق/ناموفق هر مورد) در مدخل OPT-081 در `PROJECT_TRACKER.md` ثبت شود.
**بستن:** همهٔ موارد روی Kira نصب‌شدهٔ Windows موفق باشند. اتصال دقیق مختصات به یک فریم/پنجره/مانیتور مشخص و تبدیل OPT-066 هنوز کار سورسی OPT-073 است و با این تست بسته نمی‌شود.


---

## خارج از این فهرست
دروازهٔ مشترک همهٔ چک‌لیست‌های ویندوز، BUG-107 است. تا Build/Host CI سبز نشود هیچ نتیجهٔ دستی معتبر نیست. پس از رفع آن، مواردی که هنوز کار سورسی/CI مستقل دارند همچنان در PROJECT_TRACKER.md می‌مانند: BUG-044، BUG-095، OPT-051، OPT-057، OPT-062، OPT-066/067/073، OPT-083 و KRP-026. خطای click در BUG-095 هنوز Root Cause می‌خواهد؛ تست Paint به‌تنهایی آن را نمی‌بندد.
