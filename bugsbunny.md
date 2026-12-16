# گزارش اصلاح باگ‌ها و گلوگاه‌های IPC — 2026-12-15

شاخه: `new-main`  
دامنه: Voice UI، Companion، Rust Core و Tauri event forwarding.

## تغییرات اعمال‌شده

| مورد | اصلاح / وضعیت |
|---|---|
| VoicePage تایمرهای مستقل | یک زمان‌بند deadline-driven جایگزین pollerهای جدا شد؛ در هر لحظه فقط یک چرخه telemetry اجرا می‌شود؛ وضعیت Voice در idle هر ۵ ثانیه و هنگام session فعال هر ۱٫۵ ثانیه تازه می‌شود. |
| IPC تکراری و بارگذاری اولیه | کلاینت صفحه درخواست‌های یکسان را coalesce و تمام IPCهای همان صفحه را سریالی می‌کند؛ `load()` دیگر پنج IPC را هم‌زمان به Host نمی‌فرستد. |
| CompanionWindow | refresh به ۳۰ ثانیه کاهش یافت و چهار درخواست وضعیت به‌ترتیب اجرا می‌شوند؛ refresh هنگام focus و نمایش صفحه همچنان برقرار است. |
| EmotionHandle::view | نسل Runtime با کپی ارزان `Arc` زیر قفل گرفته می‌شود؛ clone عمیق و projection پس از آزادشدن قفل انجام می‌شود. عملیات view همچنان read-only می‌ماند. |
| BrainStateRepository | قفل سراسری با ۶۴ قفل hash-sharded جایگزین شد تا عملیات کاراکترهای مستقل غالباً موازی باشند؛ کنترل revision فایل حفظ شده است؛ تست عدم برخورد stripe برای Kira/Ren/Mika نیز اضافه شد. |
| Host event drain | فاصله بیدارسازی worker از ۲۰ به ۱۰۰ میلی‌ثانیه تغییر کرد. |
| Tauri event forwarder | polling worker از ۲۰ به ۵۰ میلی‌ثانیه تغییر کرد؛ forwarder در thread مستقل باقی می‌ماند و روی UI thread اجرا نمی‌شود. |
| MicTestService | انتظار startup بیرون از قفل registry انجام می‌شود و هر ۵۰ms cancellation را بررسی می‌کند؛ `stop` حداکثر ۱ ثانیه برای پایان worker صبر می‌کند و در صورت گیرکردن native open، handle را detach می‌کند. پرچم `active` تا خروج واقعی worker باقی می‌ماند تا بازشدن هم‌زمان میکروفن دوم رخ ندهد؛ guard تکمیل حتی هنگام panic سیگنال می‌دهد؛ اگر device-open پس از cancellation موفق شود، رخداد جعلی `Started` منتشر نمی‌شود. تست panic و device-open مسدود نیز اضافه شد. |
| Model Install | timeout اتصال و read-idle هر دو از env قابل تنظیم‌اند: `KIRA_MODEL_DOWNLOAD_CONNECT_TIMEOUT_SECS` (پیش‌فرض ۱۰، بازه ۲ تا ۶۰ ثانیه) و `KIRA_MODEL_DOWNLOAD_READ_TIMEOUT_SECS` (پیش‌فرض ۳۰، بازه ۵ تا ۱۸۰ ثانیه). برای هر دو parser تست واحد اضافه شد. |
| Tauri request IDs | در نبود/خطای `crypto.randomUUID()`، شناسه‌ها علاوه بر entropy تصادفی از sequence یکنواخت داخل runtime استفاده می‌کنند؛ تکرار هم‌زمان ساعت و `Math.random()` دیگر ID تکراری نمی‌سازد. تست regression برای این حالت اضافه شد. |
| Voice events polling | فاصله poll از ۷۰۰ به ۱۵۰۰ میلی‌ثانیه افزایش یافت؛ event queue همچنان مستقل از status خوانده می‌شود چون رخدادهای یک‌باره‌ی transcription/install/mic در status جایگزین ندارند. |
| Capture worker shutdown | grace period پایان worker از ۵۰۰ms به ۲۰۰۰ms افزایش یافت تا native capture روی Windows فرصت cleanup بیشتری داشته باشد؛ تست stalled adapter سقف shutdown را زیر ۳ ثانیه نگه می‌دارد. |

## مواردی که در HEAD از قبل محافظت شده بودند

- **News Scheduler:** انتظار scheduler با `Condvar::wait_timeout_while` انجام می‌شود و shutdown با `notify_all` بلافاصله بیدارش می‌کند؛ تیک ۶۰ ثانیه‌ای مانع shutdown سریع نیست.
- **Settings get_many:** همه کلیدها از یک `SettingsReadSnapshot` revisioned خوانده می‌شوند؛ snapshot در طول خواندن ثابت است و درخواست چند کلید ناهمگن نمی‌شود.
- **Memory Worker:** صف علاوه بر سقف ۵۰۰۰ job، سقف تجمیعی ۲۴ MiB، سقف ۳۲ KiB برای observation و backpressure صریح `WorkerQueueFull` دارد. صف نامحدود نیست؛ کاهش ظرفیت بدون اندازه‌گیری بار واقعی می‌تواند ingestion را زودتر رد کند.
- **MicTestService `recv_timeout`:** sender در اختیار worker است و `RecvTimeoutError::Disconnected` صریحاً مدیریت می‌شود. timeout ده‌ثانیه‌ای startup اکنون cancellation را درخواست می‌کند؛ `stop` حداکثر یک ثانیه منتظر completion می‌ماند و سپس handle را detach می‌کند. تا خروج واقعی worker، RAII flag فعال می‌ماند و شروع تست دوم رد می‌شود. انتظار startup قفل registry را نگه نمی‌دارد و درخواست stop می‌تواند آن را ظرف حدود ۵۰ms لغو کند.
- **Capture shutdown:** مهلت انتظار worker به ۲ ثانیه افزایش یافته است. این فقط grace period است؛ GDI/native call قابل force-kill نیست و در صورت طولانی‌تر شدن، worker همچنان detach می‌شود تا shutdown برنامه نامحدود نماند.
- **ASR `drain_events`:** receiver از نوع `std::sync::mpsc::Receiver` در wrapper انحصاری `SyncReceiver` است، نه داخل Mutex؛ پس mutex poisoning در این مسیر وجود ندارد. `try_recv` رخدادهای صف‌شده را drain می‌کند و disconnect را به خطای صریح تبدیل می‌کند؛ رخدادهای drain‌شده در همان خروجی برگردانده می‌شوند.
- **Voice endpoint:** نماد/تابع `selected_endpoint` و مسیر `Ok(None)` در سورس فعلی پیدا نشد. API فعلی `resolve_device` یک `AudioResult<(Device, EndpointId)>` برمی‌گرداند و در نبود endpoint انتخابی به default دستگاه رجوع می‌کند؛ این رفتار باید در تست سخت‌افزار واقعی نیز بررسی شود.

## دقت تحلیل اولیه

- اگر چهار فاصلهٔ ۷۰۰، ۶۰۰۰، ۴۰ و ۱۵۰۰ میلی‌ثانیه از یک فاز شروع شوند، کمترین مضرب مشترک آن‌ها **۴۲٬۰۰۰ میلی‌ثانیه (۴۲ ثانیه)** است، نه ۹٬۸۰۰ میلی‌ثانیه. هم‌فازی نیز به زمان شروع واقعی هر timer وابسته است؛ بنابراین LCM به‌تنهایی علت فریز را اثبات نمی‌کند.
- Host event drainer در thread مستقل اجرا می‌شود؛ فاصلهٔ ۱۰۰ms نرخ بیدارسازی آن را کم می‌کند، اما ادعای «بلاک شدن UI thread» از این sleep به‌تنهایی نتیجه نمی‌شود.
- تغییرات polling و serialization بار هم‌زمانی را محدود می‌کنند، ولی تأیید علت فریز و رفع قطعی آن نیازمند trace و اجرای واقعی روی Windows است.

## اعتبارسنجی و موارد باقی‌مانده

- تغییرات در `new-main` ثبت شده‌اند؛ GitHub Actions اجرا نشده است.
- تست‌های regression جدید برای timeout اتصال/خواندن مدل، cancellation و چرخه‌عمر worker میکروفن، و bounded capture shutdown در سورس ثبت شده‌اند؛ اجرای آن‌ها در checkout محلی هنوز انجام نشده است.
- در این نشست اجرای `cargo test`، `npm test`، typecheck و build محلی ممکن نبود؛ بنابراین هیچ‌کدام به‌عنوان پاس‌شده ثبت نمی‌شوند.
- تست روی Windows، اندازه‌گیری قبل/بعد IPC و سنجش واقعی فریز UI هنوز لازم است. تغییر فاصله polling به‌تنهایی اثبات رفع فریز نیست.


## صف تسک‌های جدید — ممیزی تطبیقی Freefall و OpenSky (2026-12-16)

این تسک‌ها از بررسی سورس پروژه‌های Freefall و OpenSky استخراج شده‌اند. وضعیت همه `[ ]` است؛ صرفاً ثبت در باگزبانی به معنی پیاده‌سازی یا تأیید عملکرد نیست. پیش از اجرا، مسیرهای موجود در Rust Core و Host دوباره بررسی شوند و از ساخت Runtime، Broker، Queue یا Crate موازی خودداری شود.

### BUG-095 — اتصال کامل Vision پیوسته به Capture واقعی و Gemini Live
- [ ] **هدف:** تکمیل مسیر واقعی Capture → VisionService → Orchestrator → Gemini Live در Runtime ویندوز؛ زیرساخت موجود `kira_vision` و `kira_voice_live_bridge` باید مصرف شود.
- **کارها:**
  - اتصال Capture worker واقعی به سرویس Vision و مصرف‌کننده Live؛ حذف مسیرهای موازی یا Capture یک‌باره‌ای که مانع حالت پیوسته‌اند.
  - حفظ consent، privacy/window policy، freshness، budget، generation و cancellation در تمام مسیر.
  - مدیریت start/stop، reconnect، خطای capture و خاموشی بدون نشت worker یا باقی‌ماندن session.
- **معیار پذیرش:**
  - در حالت مجاز، فریم تازه به‌صورت پیوسته به Live می‌رسد و در خاموش‌کردن Vision یا لغو session هیچ فریم قدیمی ارسال نمی‌شود.
  - حالت Eye فقط مشاهده/خواندن مجاز را انجام می‌دهد و امکان Click/Type/Launch از مسیر Vision ندارد.
  - تست‌های واحد و integration برای consent، قطع اتصال، stale frame، cancellation و shutdown اضافه و محلی اجرا شوند؛ تست سخت‌افزار واقعی Windows جداگانه گزارش شود.

### BUG-096 — بهینه‌سازی هوشمند نرخ فریم و صف آخرین فریم
- [ ] **هدف:** کاهش مصرف CPU، پهنای باند، هزینه مدل و تأخیر Vision بدون ازدست‌دادن تغییرات مهم صفحه.
- **کارها:**
  - بررسی تغییر فریم در رزولوشن پایین و Grayscale پیش از ارسال تصویر کامل؛ استفاده از threshold قابل تنظیم و جلوگیری از ارسال فریم‌های تکراری.
  - حفظ heartbeat محدود برای تازه نگه‌داشتن context حتی در صفحه ثابت.
  - اعمال backpressure با سیاست latest-frame-wins؛ فریم قدیمی pending در حضور فریم جدیدتر کنار گذاشته شود.
  - اندازه‌گیری زمان capture، gate، صف، ارسال و پاسخ؛ ثبت شمارنده‌های accepted/dropped و علت drop.
- **معیار پذیرش:**
  - فریم بدون تغییر از مسیر پرهزینه تحلیل/ارسال عبور نکند، اما heartbeat و تغییرات معنادار از دست نروند.
  - صف bounded بماند و تحت بار، فریم‌های کهنه به مدل نرسند.
  - تست‌های threshold، heartbeat، burst، queue eviction و freshness؛ benchmark قبل/بعد روی Windows با ثبت سخت‌افزار و تنظیمات. هیچ بهبود عددی بدون اندازه‌گیری ادعا نشود.

### BUG-097 — کنترل دسکتاپ Windows با اولویت UI Automation
- [ ] **هدف:** فراهم‌کردن Desktop Control قابل اتکا با استفاده از Accessibility/UI Automation پیش از fallback تصویری.
- **کارها:**
  - ارزیابی و استفاده از UI Automation/Accessibility Tree برای یافتن کنترل‌ها با role، name، state و شناسه پایدار؛ مختصات Vision فقط fallback باشد.
  - تعریف قرارداد typed برای element locator و action؛ محدودسازی دسترسی به foreground window و process مجاز.
  - اعتبارسنجی یکتایی و قابل‌دسترسی‌بودن هدف و بررسی enabled/visible بودن کنترل پیش از اقدام.
  - اتصال به Capability Broker و Execution Broker موجود؛ مجوزها و سیاست‌های امنیتی در Core بمانند.
- **معیار پذیرش:**
  - تست روی برنامه‌های Windows با کنترل‌های استاندارد و موارد بدون Accessibility metadata.
  - هدف مبهم/تکراری، پنجره نامجاز و کنترل غیرفعال به‌صورت fail-closed رد شوند.
  - مسیر مختصات تصویری فقط در نبود عنصر قابل اتکای UIA و با تأیید سیاست مجاز اجرا شود.
  - هیچ API یا سرویس کنترل دسکتاپ موازی با Broker فعلی ایجاد نشود.

### BUG-098 — راستی‌آزمایی Action، تشخیص تغییر صفحه و توقف امن
- [ ] **هدف:** اطمینان از اینکه هر فرمان واقعاً روی هدف موردنظر اجرا شده و نتیجه آن قابل مشاهده است.
- **کارها:**
  - درست پیش از اجرا، locator و وضعیت هدف را دوباره resolve و اعتبارسنجی کن تا stale target یا تغییر پنجره باعث کلیک اشتباه نشود.
  - پس از اجرا، نتیجه را با UIA state یا تغییر محدود و هدفمند صفحه بررسی کن؛ صرف ارسال فرمان به‌عنوان موفقیت گزارش نشود.
  - لغو فوری عملیات در صورت دخالت کاربر، تغییر foreground window، revoke consent یا تغییر generation.
  - برای عملیات حساس، تأیید صریح و policy جداگانه؛ ثبت نتیجه قطعی، ناموفق یا نامشخص.
- **معیار پذیرش:**
  - تست stale locator، تغییر پنجره، کنترل ناپدیدشده، user interruption، timeout و revoke consent.
  - پاسخ موفق تنها پس از مشاهده post-condition معتبر صادر شود؛ نتیجه نامشخص موفقیت تلقی نشود.
  - لغو عملیات مانع اجرای Actionهای بعدی همان generation شود.

### BUG-099 — مسیر Fast Command محلی بدون فراخوانی مدل
- [ ] **هدف:** اجرای فرمان‌های قطعی و کم‌ریسک با کمترین latency، بدون ارسال درخواست غیرضروری به LLM.
- **کارها:**
  - شناسایی مجموعه محدود فرمان‌های deterministic و پرتکرار (مانند کنترل‌های ساده UI/سیستم که مجوزشان از قبل تعریف شده است).
  - افزودن classifier سبک و deterministic در مرز موجود Tool/Command؛ در ابهام یا عدم تطابق، fallback به مسیر عادی مدل.
  - اعتبارسنجی schema، capability، foreground target، deadline و cancellation پیش از اجرا.
  - ثبت hit/miss، latency و fallback reason برای تصمیم‌گیری مبتنی بر داده.
- **معیار پذیرش:**
  - فرمان شناخته‌شده و مجاز بدون network/model round-trip اجرا شود.
  - ورودی مبهم، چندمعنا یا خارج از allowlist هرگز حدس زده نشود و به مسیر امن مدل/تأیید برود.
  - تست‌های مثبت، منفی، adversarial و benchmark محلی؛ هیچ keyword routing شکننده‌ای جایگزین policy نشود.

### BUG-100 — اجرای تدریجی Actionها و Batch محدود و اعتبارسنجی‌شده
- [ ] **هدف:** کاهش زمان اولین اقدام و جلوگیری از اجرای ناامن یا تکراری ابزارها در جریان تولید پاسخ.
- **کارها:**
  - Action مستقل را به‌محض کامل‌شدن و اعتبارسنجی اجرا کن؛ برای اجرای آن منتظر پایان کل پاسخ مدل نمان.
  - پشتیبانی از batch کوچک با سقف اولیه حداکثر ۸ عملیات، schema validation کامل و بررسی capability برای تک‌تک عملیات.
  - ترتیب و وابستگی عملیات را صریح کن؛ عملیات وابسته تا تأیید post-condition مرحله قبل اجرا نشوند.
  - cancellation/deadline را در سطح کل batch و هر Action اعمال کن؛ پس از خطای بحرانی یا دخالت کاربر، ادامه batch متوقف شود.
  - retry فقط برای عملیات صریحاً idempotent و خطاهای transient مجاز باشد؛ عملیات غیر idempotent بدون تشخیص نتیجه تکرار نشوند.
- **معیار پذیرش:**
  - زمان اولین Action از زمان پایان پاسخ کامل مدل مستقل باشد و در trace قابل اندازه‌گیری ثبت شود.
  - batch بزرگ‌تر از سقف، payload نامعتبر، capability غیرمجاز و زنجیره وابستگی ناقص پیش از اجرا رد شوند.
  - تست ترتیب، partial failure، retry، idempotency، timeout، cancellation و user interruption.
  - هیچ Actionای صرفاً به دلیل تولیدشدن توسط مدل مجاز تلقی نشود؛ تمام اجراها از Execution Broker و policy مرکزی عبور کنند.

## وابستگی و ترتیب اجرا
1. BUG-095 اتصال مسیر واقعی Vision؛ سپس BUG-096 بهینه‌سازی نرخ فریم و صف.
2. BUG-097 زیرساخت UI Automation؛ سپس BUG-098 راستی‌آزمایی و توقف امن.
3. BUG-099 مسیر Fast Command.
4. BUG-100 اجرای تدریجی و Batch؛ وابسته به قرارداد و کنترل‌های BUG-097/098 و قابلیت لغو موجود.

**قواعد مشترک:** فقط روی `new-main`؛ بدون ساخت branch جدید؛ بدون اجرای GitHub Actions تا پایان همه تسک‌های Tracker؛ تست محلی و ثبت دقیق موارد اجرا‌نشده؛ پیش از تغییر کد، claim و بررسی مالکیت طبق `AGENTS.md`. این تسک‌ها باید با تسک‌های OPT موجود تطبیق داده شوند تا کار تکراری ایجاد نشود.
