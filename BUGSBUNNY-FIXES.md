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



## BUG-095 — مسیر Vision پیوسته به Runtime تولیدی متصل نیست
- **شدت:** High — قابلیت اصلی مشاهدهٔ پیوسته در مسیر واقعی برنامه در دسترس نیست.
- **وضعیت:** Open؛ تسک اصلاح مرتبط: `OPT-051` در `PROJECT_TRACKER.md`.
- **مشاهدهٔ سورس:** `kira_vision::FrameGate` و `VisionService` و transport ویدیویی Gemini Live در مخزن وجود دارند، اما مسیر Capture یک‌بارهٔ Host از Gate/Service عبور نمی‌کند و caller تولیدی end-to-end برای رساندن Capture پیوسته به Live transport وجود ندارد.
- **اثر:** وجود اجزای Vision در کد به معنی فعال بودن آن‌ها در Runtime نیست؛ قابلیت مشاهدهٔ زنده نمی‌تواند به‌صورت یک جریان یکپارچه و consent-gated استفاده شود.
- **مرز تشخیص:** این گزارش فقط شکاف اتصال تأییدشده در سورس را ثبت می‌کند. کندی، نرخ فریم یا خطای عملیاتی روی Windows تا زمان اجرای تست واقعی ادعا نشده است.
- **معیار رفع:** اتصال Capture واقعی به تنها Vision authority موجود و Gemini Live transport، حفظ consent/freshness/cancellation و ثبت تست integration و Windows smoke test مطابق معیارهای OPT-051.
- **وابستگی/تکرار:** از ساخت Capture service یا Vision runtime موازی خودداری شود؛ OPT-051 محل اجرای اصلاح است.

