> **الزامی: قبل از هر کاری، فایل [AGENTS.md](AGENTS.md) را کامل بخوانید و تمام قوانین آن را رعایت کنید.**

> موارد رفع‌شده پس از تأیید واقعی از فهرست فعال حذف می‌شوند؛ برای آن‌ها فایل آرشیو یا نسخهٔ تکمیل‌شدهٔ جداگانه نسازید.

# Bugsbunny — ممیزی عمیق باگ‌ها و ریسک‌های Kira

- شاخه بررسی‌شده: `new-main`
- Commit مبنا: آخرین سورس/testهای مرتبط تا `ce7e50badec9` (WASAPI COM owner، Host/Kode/provider-registry regressions)؛ آخرین HEAD بررسی‌شده `cced47e5ba06c818c9cd103c8bb36062343fc31d` (docs/status only).
- تاریخ مبنا: 2026-12-20
- دامنه: Rust Core، Host، Session/Identity، Settings، MCP، Research/Web Fetch، Memory، IPC و UI
- روش: بررسی و اصلاح سورس، تست‌های regression و workflowهای CI روی `new-main` از طریق GitHub MCP؛ Build/Test محلی اجرا نشده است. شواهد واقعی Windows/Linux CI با شناسهٔ Run ثبت شده‌اند.
- درجه‌بندی: **Major** یعنی احتمال خرابی رفتار یا نقض جدی قرارداد/حریم خصوصی؛ **Moderate** یعنی خطای قابل‌توجه یا ریسک عملیاتی؛ **Minor** یعنی اشکال محدود یا بدهی فنی.

> این سند گزارش ممیزی است، نه اعلام رفع باگ. مواردی که در ممیزی قبلی مطرح شده و مالک پروژه اعلام کرده اصلاح شده‌اند، بدون شواهد تازه تکرار نشده‌اند.

---

## خلاصه مدیریتی

پس از بازبینی مجدد سورس و CI تا `8159352ad9647563b5653b1bb877bd29fd3dca88`، **22 باگ مستقل/فعال یا نیازمند پذیرش** در این سند نگهداری می‌شوند؛ BUG-094 و BUG-107 در این بازبینی اضافه شدند. BUG-097 در BUG-044، BUG-099 و BUG-105 در BUG-095، و BUG-101 و BUG-102 در BUG-100 ادغام شده‌اند؛ جزئیات و معیارهای پذیرش در پروندهٔ اصلی حفظ شده‌اند. تعداد باگ‌ها بر اساس شناسه‌های مستقل است، نه تعداد زیرموضوع‌های ادغام‌شده.

تمرکز موارد باقی‌مانده، بر اساس شواهد HEAD:
1. **P0 — BUG-044 Self-Observation/Bootstrap stability:** Root cause was CPAL's process-global WASAPI enumerator being initialized on a short-lived DeviceInventory worker; its COM apartment died with that thread. The process-lifetime COM owner/serialized enumeration fix is `50dad24c` (based on `bb2bb714`). Dedicated Windows run `50593581533` passed full Bootstrap **19/19**, Kode lifecycle **7/7**, and isolated ProcDump attachment restart **1/1**; diagnostic artifact `17352678658`. Follow-up `50594785697` also passed on Windows. Full Installer `50593592989` remains in progress; latest-head Installer `50594796863` is pending. Keep P0 until the current full Installer gate is green, then only real-device/microphone acceptance remains for the owner.
2. **P1 — BUG-107 Host integration:** wiringهای Live/Emotion/Memory/Presence و fixtures اصلاح شده‌اند؛ IPC روی Linux و Windows سبز است. Kode/provider-registry fixture regressions نیز در `a55e6b6` و `ce7e50b` اصلاح شده‌اند. Windows Installer `50593592989` هنوز در desktop formatting/build/tests است و latest-head Installer `50594796863` pending است.
3. **P1 — BUG-095 Desktop Agent:** پوشش ناقص discovery برای برنامه‌های UWP/registered/portable، اثبات یادگیری Alias و Root Cause خطای click.
4. **P1 — OPT-051 Vision grounding:** اتصال same-turn فریم، HWND/UIA/مختصات، رد هدف stale و تأیید اثر عملیات.
5. **P2 — Architecture:** OPT-082 پس از fixture canonical در Run `50583914833` و rerun `50584060631` روی Linux و Windows سبز شد؛ BUG-096 نیز از نظر سورس و Linux/Windows CI بستهٔ فنی شده و فقط پذیرش UI نصب‌شده در Local Tester باقی دارد.
6. **P2 — Credential/Provider:** پذیرش پروفایل واقعی Credential Manager و تطبیق خطای Runtime Gemini روی نصب Windows (BUG-094، BUG-100؛ پذیرش‌های Windows در Local Tester).
7. **P2/P3 — معماری:** Memory SQLite boundary و تفکیک Shared Kernel/Telemetry (OPT-083 در Tracker؛ BUG-026، BUG-029، BUG-031 تا BUG-043).

**CI مربوط به BUG-085 (بسته‌شده):** Run `50540371210` روی commit `21036b5fe8e94f603978e8ba7d096d674672dea4` با نتیجهٔ نهایی `success` تمام شد. Windows: کتابخانه `122/122`، تست‌های `safe_fetch` برابر `21/21` و `web_fetch` برابر `1/1`. Linux: کتابخانه `130/130`، `safe_fetch` برابر `21/21` و `web_fetch` برابر `1/1`. تست‌های hard worker cap، absolute deadline، Slow-Drip deadline و لغو تکراری Reader در هر دو سیستم‌عامل موفق شدند. جزئیات Lifecycle و محدودیت 500 ms برای socket-read در `docs/WEB_RESEARCH.md` ثبت شده است. BUG-087 نیز پیش‌تر پس از Windows Provider verification در Run `50538916738` از فهرست فعال حذف شده است.

**BUG-086 بسته شد — Windows MCP Process Tree:** Web Fetch Cancellation Run `50553882069` سبز شد. Linux: `kira-research 130/130`؛ Windows: `kira-research 124/124`. هر دو تست Windows برای پایان‌دادن Child/Grandchild، بسته‌شدن inherited pipes، join شدن Readerها، bounded shutdown و خروج غیرعادی Child موفق شدند. `safe_fetch` و `web_fetch` نیز در هر دو سیستم‌عامل سبز بودند. Dedicated MCP Process Tree Run `50554264933` نیز در Linux و Windows سبز شد؛ `rustfmt --check` و تست‌های focused، شامل abnormal-child/idempotent-close، موفق شدند. این دو اجرای مستقل، shutdown درخت فرایند و چرخهٔ عمر Readerها را پوشش می‌دهند؛ هیچ پذیرش نصب‌شدهٔ اضافه‌ای برای بستن این باگ باقی نمانده است.

**BUG-098 بسته شد — Event Viewer:** IPC Dispatch Verification Run `50553397908` تست واقعی Windows `wevtutil qe` را با حداقل یک کانال قابل‌خواندن، خروجی ساختاریافته، سقف خروجی و cancellation تأیید کرد. تست Windows برای Application و System، خطای مستقل کانال غیرقابل‌خواندن، سقف حجم خروجی و cancellation سبز شد؛ تست‌های Redaction و UTF-8 bounding نیز موفق بودند. شکست نهایی همان Workflow مربوط به تست جداگانهٔ Tauri Host و `ui/src-tauri/Cargo.lock` با `--locked` بود و به تست Event Viewer مربوط نبود.

**BUG-096 — Compaction (آخرین وضعیت):** Run `50553397908` تست قرارداد IPC، parity قرارداد UI و integration test فشرده‌سازی را در Linux و Windows گذراند. در Run جدید `50583163010`، job Linux dispatcher با Success تمام شد و job Windows در آخرین بررسی هنوز در `Run Tauri Host dispatch pool tests` بود. اختلاف قدیمی `ui/src-tauri/Cargo.lock` رفع شده؛ Windows در Run `50583163042` مرحلهٔ locked-dependency reproducibility را پاس کرد. پذیرش واقعی `/compact` در UI نصب‌شده فقط بعد از سبزشدن job فعلی در Local Tester می‌ماند.

**وضعیت Windows/Bootstrap در BUG-044 — به‌روزرسانی با Run `50583162956`:** اجرای جدید پس از اصلاحات اخیر سورس تا Bootstrap isolation پیش رفت، اما `turn_attachments_survive_a_restart` با `0xc0000005 (STATUS_ACCESS_VIOLATION)` پردازش تست را متوقف کرد. WER dump در Artifact پیدا نشد؛ Artifact `17348258107` شامل logها و EXE/PDB متناظر است. این شاهد جدید جایگزین وضعیت قدیمی Run `50531429494` است؛ Root Cause انحصاری هنوز از Stack Trace اثبات نشده است.

---

## موارد باز، ناقص یا نیازمند تأیید

> فقط یافته‌های فعال، ناقص یا نیازمند تأیید در این سند نگهداری می‌شوند؛ برای موارد بسته‌شده فایل جداگانه نسازید.

## نقشهٔ ادغام و مالکیت واحد

- **BUG-044** مالک واحد Self-Observation است و جزئیات BUG-097 را در خود دارد.
- **BUG-095** مالک واحد Desktop Agent و کشف/اجرای برنامه است و BUG-099 و BUG-105 در آن ادغام شده‌اند.
- **BUG-100** مالک واحد صحت درخواست و پاسخ Gemini است و BUG-101 و BUG-102 در آن ادغام شده‌اند.
- شناسه‌های ادغام‌شده به‌عنوان تسک مستقل حذف شده‌اند؛ تاریخچه و معیارهای پذیرش آن‌ها در پروندهٔ اصلی حفظ شده است.
- سایر باگ‌ها مستقل مانده‌اند؛ صرف شباهت موضوعی دلیل ادغام معماری یا اجرایی نیست.

### BUG-006 — نسخهٔ عادی String از Secret رمزگشایی‌شده باقی می‌ماند
**مالکیت اجرا:** [a] Owner hold، 2026-12-20 — کد و CI تأیید شده؛ پذیرش نصب‌شدهٔ Windows در انتظار مالک.
**شدت: Moderate | اطمینان: بالا**

**مکان‌های فعلی**
- `rust/kira_host/src/bootstrap.rs` — ساخت تنظیمات Provider از Credential lease.
- `rust/kira_host/src/device.rs::gemini_live_config` — ساخت پیکربندی Gemini Live.

**شواهد فعلی**
- Settings مرز `SecretLease` را فراهم می‌کند و مسیر Live آن را دریافت می‌کند.
- پیش از اصلاح، `gemini_live_config` مقدار lease را به `String` تبدیل می‌کرد و آن را در `GeminiLiveConfig` نگه می‌داشت.
- اصلاح جدید، `SecretLease` اصلی را بدون Clone یا تبدیل به String از Settings به `GeminiLiveConfig`، Host adapter و Gemini Live bridge منتقل می‌کند.
- Transport کلید را به‌صورت borrow از lease می‌خواند؛ رشته‌های مشتق‌شدهٔ URL و Redaction داخل Wrapper مبتنی بر `Zeroizing<String>` نگهداری می‌شوند و Debug آن‌ها صریحاً `[REDACTED]` است.
- ساخت WebSocket URL دیگر یک `Url` معمولی حاوی کلید نمی‌سازد؛ مقدار percent-encoded و URL نهایی هر دو بافرهای zeroizing دارند.
- مسیر ورودی Secret نیز بدون کپی غیرضروری است: `parse_request` payload را از JSON Value با move جدا می‌کند؛ IPC schema روی `Map` قرض‌گرفته‌شده validate می‌کند؛ Dispatcher برای دو فرمان مدیریت Google از `register_mut` استفاده می‌کند و مقدار را به `ProtectedKeyLine` مبتنی بر `Zeroizing<String>` منتقل می‌کند. `CommandRequest` عمداً `Clone` ندارد.
- Windows Secret Lifecycle run `50537304872` روی commit `a41e74c7` با موفقیت کامل شد: Core Lease (۱)، Settings allocation transfer (۱)، Live session lifetime (۱)، Host lease validation (۳)، مدیریت کلیدهای Google (۱۵)، Providerها (۴۱) و Gemini Live Bridge (۱۹ تست) همگی سبز؛ مجموع ۸۱ تست متمرکز، بدون شکست.
- Windows/Linux IPC verification run `50537522746` روی commit `a9364dc2`: تست‌های کتابخانه IPC و Dispatch metadata روی هر دو سیستم‌عامل موفق شدند؛ تست mutable-handler نیز تأیید کرد مقدار payload با همان allocation منتقل می‌شود. در ادامهٔ همان Workflow، مرحلهٔ Tauri Host dispatch pool به‌علت ناهماهنگی مستقل `ui/src-tauri/Cargo.lock` با `--locked` متوقف شد؛ این خطا از تست‌های IPC/Secret نیست.
- اجرای ترکیبی جدیدتر `50537578227` روی commit `43aa3019`، شامل تغییرات بدون Clone در IPC، تست‌های Core، Settings، Live session و IPC را با موفقیت گذرانده و اکنون در مرحلهٔ Host است؛ نتیجهٔ نهایی این اجرا هنوز صادر نشده است.

**اثر**
نسخهٔ عادی Secret پس از مصرف می‌تواند تا زمان آزادسازی یا بازنویسی حافظه در Heap باقی بماند. این موضوع به‌تنهایی اثبات نشت نیست، اما سطح مواجهه با Crash Dump و Memory Dump را بالا می‌برد.

**کار باقی‌مانده**
- [x] انتقال move-only `SecretLease` تا مرز Gemini Live Transport بدون کپی String.
- [x] استفاده از `Zeroizing<String>` برای رشته‌های مشتق‌شدهٔ موقت URL و Redaction.
- [x] اجرای تست‌های متمرکز Rust مربوط به Core، App، Host، Google key management، Providerها و Gemini Live Bridge روی Windows در run `50537304872`.
- [x] اجرای تست‌های IPC library و Dispatch metadata روی Linux و Windows در run `50537522746`؛ تغییر جدید `CommandRequest` بدون Clone و انتقال mutable payload هم پوشش داده شد.
- [x] تست عدم افشای Secret در Debug و پیام خطای Transport، URL encoding و ردکردن کلید خالی/UTF-8 نامعتبر.
- [x] اجرای ترکیبی جایگزین روی revision جدیدتر `c09f4d4a` در Windows Secret Lifecycle run `50550684318`؛ تمام مراحل مربوط به Secret/IPC/Host/Windows Vault/Provider/Live سبز شدند.
- [ ] تأیید عملی روی Kira نصب‌شده در Windows: اتصال واقعی Gemini Live، توقف Session، reconnect و خروج در مسیر خطا بدون تغییر رفتار اتصال.

**وضعیت:** اصلاح منبع و Windows CI تأیید شده‌اند. Secret Lifecycle run `50550684318` روی commit `c09f4d4a` بدون شکست تمام شد؛ مراحل SecretLease، Settings، Gemini Live lifecycle، IPC move، Host lease، Google key management، Windows Credential Manager، Providerها و Gemini Live bridge همگی سبز بودند. طبق دستور مالک، BUG-006 از کار اجرایی Agent خارج و به وضعیت `[a]` منتقل شد؛ فقط پذیرش عملی Gemini Live روی Kira نصب‌شدهٔ Windows باقی است. این مورد تا تست مالک Completed محسوب نمی‌شود.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.

### BUG-026 — مستندات معماری با پیاده‌سازی فعلی و یکدیگر همگام نیستند
**شدت: Moderate | اطمینان: بالا**

**مکان**
- ARCHITECTURE.md
- docs/ARCHITECTURE_MASTER.md
- docs/MODULE_OWNERSHIP.md
- docs/ARCHITECTURE_ROADMAP.md
- docs/PLATFORM_REBUILD_ARCHITECTURE.md
- PROJECT_TRACKER.md

**شواهد**
- docs/ARCHITECTURE_MASTER.md صریحاً خودش را Snapshot تاریخی معماری Python/PySide6 معرفی می‌کند، اما ورودی معماری ریشه و برخی ارجاعات هنوز آن را مرجع وضعیت فعلی معرفی می‌کنند.
- docs/MODULE_OWNERSHIP.md و docs/ARCHITECTURE_ROADMAP.md نیز مالکیت‌های قدیمی Python/Qt را توصیف می‌کنند، نه ساختار واقعی Rust/Tauri فعلی.
- ARCHITECTURE.md هم‌زمان به مسیرها و Host قدیمی و جدید اشاره می‌کند؛ در حالی که Host فعلی Tauri در ui/src-tauri و Core در Workspace زیر rust/ است.
- لینک Tracker در docs/ARCHITECTURE_MASTER.md به ../rust/PROJECT_TRACKER.md resolve نمی‌شود؛ Tracker فعال در ریشه مخزن PROJECT_TRACKER.md قرار دارد.
- docs/ARCHITECTURE_DECISIONS_2026-12-14.md نیز بعضی وضعیت‌های قبلی Research/KSE را ثبت کرده که باید با وضعیت جدید Source و Tracker تطبیق داده شوند.

**اثر**
- عامل توسعه ممکن است فایل یا مالکیت اشتباه را مرجع بگیرد، کار مهاجرت انجام‌شده را دوباره پیاده‌سازی کند یا مرزهای منسوخ را به‌عنوان معماری زنده حفظ کند.
- تصمیم‌گیری برای حذف یا نگهداری ماژول‌ها بر اساس نقشه نادرست انجام می‌شود.

**تسک اصلاح**
1. یک نقشه کوتاه و دقیق As-Built Architecture در ARCHITECTURE.md بسازید که فقط ساختار فعلی محصول را نشان دهد.
2. docs/PLATFORM_REBUILD_ARCHITECTURE.md و PROJECT_TRACKER.md را به‌عنوان مراجع فعلی لینک کنید.
3. اسناد Python/Qt را حذف نکنید؛ آن‌ها را با عنوان Historical/Archived و تاریخ Snapshot مشخص کنید.
4. لینک‌های خراب و اشاره‌های منسوخ به ui-spike، Qt و Python را اصلاح یا به اسناد تاریخی محدود کنید.
5. یک بررسی خودکار لینک‌های داخلی و یک چک دستی برای تاریخ/HEAD آخرین بازبینی اضافه کنید.

**معیار پذیرش**
- یک مسیر روشن برای فهم معماری فعلی وجود داشته باشد.
- هیچ سند تاریخی به‌اشتباه به‌عنوان وضعیت فعلی معرفی نشود.
- تمام لینک‌های داخلی ارجاع‌شده از Index اصلی معتبر باشند.

### BUG-029 — پیاده‌سازی زیرساخت در Application/Core باقی مانده و Dependency Injection ناقص است
**شدت: High | اطمینان: بالا**

**مکان**
- rust/kira_app/src/settings.rs
- rust/kira_app/src/character_profiles.rs
- rust/kira-core/src/sqlite.rs
- rust/kira-core/src/telemetry.rs
- docs/PLATFORM_REBUILD_ARCHITECTURE.md بخش‌های Target Layers و Shared Kernel
- PROJECT_TRACKER.md قواعد مهندسی 4 تا 7

**شواهد**
- kira_app::settings علاوه بر Schema، Validation و Policy، پیاده‌سازی JSON File Repository و DPAPI/Win32 FFI را هم در خود دارد.
- SettingsRuntimeService::recover به‌صورت Concrete، JsonFileSettingsRepository و DpapiSecretStore را می‌سازد؛ در حالی که Repository و SecretStore Port تعریف شده‌اند.
- character_profiles.rs نیز JsonFileCharacterProfileRepository و FileSystemProfileDataCleaner را کنار منطق Profile نگه می‌دارد.
- kira-core ماژول SQLite و وابستگی اختیاری rusqlite دارد؛ telemetry.rs نیز Queue، File Sink، Redaction و Persistence را در Shared Kernel جا داده است.
- معماری هدف، Core را برای Primitiveها و Contractهای خنثی نگه می‌دارد و File/DPAPI/SQLite/OS را Adapter زیرساختی می‌داند.

**اثر**
- Core به جزئیات سیستم‌عامل، فایل و دیتابیس نزدیک‌تر از حد لازم می‌شود.
- تست Application با Fake Adapter، جایگزینی Persistence و اجرای Domainها در محیط‌های مستقل دشوارتر می‌شود.
- تغییر Adapter می‌تواند سطحی بزرگ‌تر از مالک واقعی تغییر را درگیر کند.

**تسک اصلاح**
1. SettingsRepository، SecretStore و ProfileDataCleaner را به Portهای قابل تزریق تبدیل کنید و Concrete Adapterها را در Host/Infrastructure قرار دهید.
2. نوع‌های Domain و Schema را در App نگه دارید؛ DPAPI و File IO را از آن خارج کنید.
3. SQLite primitives را به لایه Persistence/Infrastructure منتقل کنید؛ اگر چند مالک واقعاً به آن نیاز دارند، فقط یک Crate زیرساختی مشترک با Dependency Direction روشن بسازید.
4. Telemetry Queue/File Sink را از kira-core به Diagnostics/Infrastructure منتقل کنید؛ Shared Kernel فقط Event/Clock/ID/Contractهای خنثی را نگه دارد.
5. Dependency checker را طوری گسترش دهید که وابستگی App/Core به std::fs، Win32 FFI و Driverهای Concrete را با Allowlist محدود کنترل کند.

**معیار پذیرش**
- App/Core بدون Tauri، Windows API و Driver Concrete قابل Build و تست باشد.
- پیاده‌سازی Settings/Profile با Fake Adapter تست شود.
- هیچ Persistence یا Telemetry موازی ساخته نشود؛ همان Owner فعلی حفظ شود.

### BUG-031 — Event Forwarder با Polling ثابت و Global Event، برای Stream پرتعداد مناسب نیست
**شدت: Moderate | اطمینان: بالا برای ساختار؛ نیازمند اندازه‌گیری برای اثر کارایی**

**مکان**
- ui/src-tauri/src/main.rs::EVENT_POLL_INTERVAL
- ui/src-tauri/src/main.rs::start_event_forwarder
- rust/kira_host/src/bootstrap.rs محل ساخت EventHub
- ui/src/bridge/tauri-ipc.js::subscribeEvents

**شواهد**
- Event Forwarder هر ۲۰ میلی‌ثانیه Host::drain_events را Poll می‌کند؛ در حالت بدون Event نیز حدود ۵۰ بار در ثانیه بیدار می‌شود.
- رویدادها با app.emit روی Global Event Channel فرستاده می‌شوند؛ در نتیجه به همه Listenerهای مربوط تحویل داده می‌شوند.
- همین مسیر برای Eventهای سبک و همچنین Eventهای Stream/Chunk استفاده شده است.
- مستندات Tauri Events را برای بار کم/Notification می‌داند؛ برای داده حجیم، Throughput بالا و ترتیب تضمین‌شده، Channel را توصیه می‌کند.

**اثر قابل انتظار**
- Polling ثابت هزینه Wake-up و تأخیر وابسته به Interval ایجاد می‌کند.
- ارسال Chunkهای متعدد به‌شکل Global JSON Event ممکن است Serialization و Fan-out غیرضروری ایجاد کند و تضمین ترتیب پردازش Listenerهای Async را دشوار کند.
- سطح دریافت Event از نیاز Companion گسترده‌تر است؛ فعلاً Companion در کد UI با Polling دوره‌ای کار می‌کند و Listener Stream ندارد، بنابراین این مورد به‌خودی‌خود اثبات افشای داده نیست.

**تسک اصلاح**
1. Eventهای Notification/State کم‌حجم را از Streamهای پرتعداد جدا کنید.
2. برای Stream هر Request از Tauri Channel اختصاصی و Ordered استفاده کنید؛ Eventهای عمومی فقط برای اعلان‌های کم‌حجم باقی بمانند.
3. Event Forwarder را با Signal/Wakeup قابل انتظار بیدار کنید، نه Sleep ثابت؛ اگر طراحی فعلی با اندازه‌گیری بهتر بود، تغییر Polling را انجام ندهید.
4. Targeting پنجره و Scope مربوط به Character/Session/Request را در تحویل Event حفظ کنید.
5. برای Queue Full، Event Lag، Reconnect و Resync سیاست صریح و متریک داشته باشید.

**معیار پذیرش**
- ترتیب Chunkها و Terminal Event در بار هم‌زمان حفظ شود.
- Eventهای مربوط به Main Window به Listener پنجره Companion نشت نکنند.
- Idle wake-up، Event lag و زمان تحویل قبل/بعد اندازه‌گیری شوند.
- Notificationهای موجود و مسیر بازیابی بعد از Event Lag همچنان کار کنند.

---

## تسک‌های تفکیک فایل‌های بزرگ

**قاعده اجرا:** تعداد خط به‌تنهایی دلیل شکستن فایل نیست. هدف، جداکردن مسئولیت‌هایی است که مرز تست/تغییر مستقل دارند. ابتدا استخراج Module داخلی در همان Crate/Package؛ Crate جدید، Runtime دوم یا Service موازی فقط با دلیل معماری و اندازه‌گیری پذیرفته است. Facade عمومی و رفتار فعلی تا پایان Migration حفظ شوند.

### BUG-032 — تفکیک Settings به Schema، Service، Migration و Adapterهای مستقل
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/settings.rs — **3,886 خط، حدود 150.8 KB**

**مسئولیت‌های فعلی در یک فایل**
- Settings Schema، SettingSpec و Validation
- Query/Catalog/Scope و Settings Service
- JSON File Repository و Atomic Replace
- SecretStore و SecretMaterial
- DPAPI/Win32 FFI
- Runtime Service، Locking و Event Publication

**تسک اصلاح**
- ماژول‌های داخلی جدا برای schema، validation، service، migration و Contractهای Secret بسازید.
- Concrete File/DPAPI Adapter را هم‌زمان با BUG-029 به Host/Infrastructure منتقل کنید.
- API فعلی SettingsHandle و یک Settings Owner حفظ شود؛ این Refactor نباید Owner یا فایل تنظیمات دومی بسازد.

**معیار پذیرش**
- تست Schema و Policy بدون فایل واقعی/DPAPI اجرا شود.
- تست Repository و DPAPI در Adapter خودشان باشد.
- Migration فایل تنظیمات، حفاظت Secret و Atomic Commit بدون تغییر رفتار باقی بمانند.

### BUG-033 — کوچک‌سازی Application Adapter مربوط به Memory/Emotion بدون ایجاد Runtime دوم
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/memory_emotion.rs — **3,323 خط، حدود 125.3 KB**

**مسئولیت‌های قابل تفکیک**
- Emotion Recovery/Checkpoint و Lifecycle
- Memory Queue و Observation Worker
- History Backfill
- Legacy Import/Sidecar Recovery
- Character Scope و Composition مشترک
- Error/Status و Handleهای عمومی

**تسک اصلاح**
- مرز داخلی emotion، memory، observation، backfill و recovery را به Submodule تبدیل کنید.
- هر Engine فقط با Port/Handle مالک خودش فراخوانی شود؛ این فایل تنها Composition/Coordination لازم را نگه دارد.
- Recovery، Shutdown و Queue را از نظر ترتیب و مالکیت State به‌صورت مستقل تست کنید.

**معیار پذیرش**
- برای Memory و Emotion هیچ Runtime، Store یا Worker موازی ساخته نشود.
- تست‌های جداسازی Character و Recovery/Shutdown قبلی همچنان عبور کنند.
- Public API فقط در صورت نیاز واقعی تغییر کند.

### BUG-034 — تفکیک Chat Workspace و Settings Domain Panels در UI
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- ui/src/chat/ChatWorkspace.jsx — **1,806 خط، حدود 101.7 KB**
- ui/packages/settings/src/domain-panels.tsx — **1,584 خط، حدود 78.6 KB**

**شواهد و طرح**
- برای Chat، تفکیک ConversationRail، MessageList، Composer و SidePanels از قبل در docs/ARCHITECTURE_DECISIONS_2026-12-14.md، ADR-004 پیشنهاد شده است؛ این تسک تصمیم جدید یا طراحی موازی نیست، بلکه پیگیری همان تصمیم در سورس است.
- Domain Panels چندین گروه تنظیمات و فرم با State و عملیات متفاوت را در یک فایل جمع کرده است.

**تسک اصلاح**
- ADR-004 را با یک Component به‌ازای هر مسئولیت اجرا کنید؛ مالکیت Chat State واحد باقی بماند.
- domain-panels.tsx را به Panelهای جدا برای Character، Provider/Route، Vision، Voice، News و سایر Domainهای موجود تقسیم کنید.
- Hookهای ارتباط با API و Validation هر Panel در ماژول همان Domain قرار گیرند؛ SettingsDomainClient همچنان تنها Client قرارداد IPC باشد.
- برای Chat، React Profiler قبل از تغییر و پس از آن گرفته شود؛ Buffer کردن Chunkها و Flush حداکثر در هر Animation Frame فقط در صورت حفظ قرارداد و نتیجه Profiling انجام شود.

**معیار پذیرش**
- UI Test، Typecheck و Build بدون Regression.
- State هر Domain در یک Owner باشد و Panelها مستقیماً با Transport یا Host صحبت نکنند.
- تعداد Re-render پیام‌های قبلی هنگام Stream با Profiler مقایسه و ثبت شود.

### BUG-035 — تفکیک Voice Application و Host Adapter از ترکیب چند قابلیت
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/voice.rs — **1,661 خط، حدود 63.2 KB**
- rust/kira_host/src/device.rs — **1,529 خط، حدود 65.4 KB**
- ui/src/pages/VoicePage.jsx — **1,106 خط، حدود 55.5 KB**

**مسئولیت‌های فعلی**
- Voice Application: Session Lifecycle، Local TTS، Gemini Live، Profile Resolution، Route و Eventها.
- Host Device Adapter: تنظیم و مسیر فایل مدل Piper/ASR، Gemini Live Setup، Vision/Eye commands، Device Diagnostics و ثبت Commandها.
- UI Voice Page: Device Selection، Local Voice، Live Voice، تنظیمات و تست صدا.

**تسک اصلاح**
- Voice App را به Contract/Profile/Route، Local Session و Live Session/Lifecycle تفکیک کنید.
- Host ثبت Commandهای Vision را از Voice/Device Configuration جدا کند؛ Device Config/Model Resolver از Command Registration مستقل شود.
- Voice Page به Container و Component/Hookهای Device، Local TTS، Live Voice و Diagnostics شکسته شود.
- Portهای موجود حفظ شوند؛ Host مالک Policy مدل یا Emotion نشود و UI مالک Device/Provider نباشد.

**معیار پذیرش**
- هر عملیات Voice از UI تا Host از Contract یکسان عبور کند.
- Local و Live Voice همچنان یک Device Owner و یک Session Lifecycle داشته باشند.
- تست انتخاب Device، تعویض Route، Cancel و Shutdown مستقل اجرا شوند.

### BUG-036 — تفکیک Device Runtime، VAD و DSP با حفظ Real-Time Safety
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_voice_runtime/src/devices.rs — **1,217 خط، حدود 58.8 KB**
- rust/kira_voice_runtime/src/vad.rs — **1,023 خط، حدود 45.3 KB**

**مسئولیت‌های فعلی**
- Device Enumeration/Descriptor و Metrics
- Capture/Playback Queue و Buffer Pool
- CPAL Callback و Device Lifecycle
- Voice Activity Detection، Hysteresis، Endpointing
- FFT/Band Meter و Spectral Noise Reduction

**تسک اصلاح**
- Device Discovery، Capture و Playback را در Submoduleهای داخلی جدا کنید.
- VAD State Machine را از DSP Helperها (FFT/Band Meter/Noise Reduction) جدا کنید.
- هیچ Lock، Allocation یا کار سنگین جدیدی به CPAL Callback منتقل نشود.
- Ownership بافر، Queue ظرفیت‌دار، Sample Clock و Epoch/Cancellation حفظ شود.

**معیار پذیرش**
- تست‌های PCM Format، Overflow/Underrun، Device Switch و VAD Endpointing حفظ شوند.
- Latency Callback و First Audio قبل/بعد اندازه‌گیری شود.
- تمام عملیات سنگین بیرون Callback باقی بمانند.

### BUG-037 — تفکیک Diagnostics و Crash Evidence از Worker، Model و Persistence
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/diagnostics.rs — **1,529 خط، حدود 58.4 KB**
- rust/kira_app/src/crash_evidence.rs — **1,027 خط، حدود 39.9 KB**

**تسک اصلاح**
- Diagnostics را به Health Model/Probe Registry، Probe Worker، Event/History و Snapshot/Report تقسیم کنید.
- Crash Evidence را به مدل و Sanitizer، Bounded Queue/Producer و Worker/Panic Hook تفکیک کنید.
- Policyهای Privacy، Redaction و Queue Capacity در یک مالک باقی بمانند؛ Panic Hook سراسری یا Worker دوم ایجاد نشود.

**معیار پذیرش**
- Probe timeout، Worker panic، Queue Full، Shutdown و Redaction تست شوند.
- Recordها و Eventهای حساس یا Prompt/Path/Secret افشا نکنند.
- APIهای DiagnosticsHandle و CrashEvidenceHandle سازگار بمانند.

### BUG-038 — تفکیک Research Session Policy از مدل Evidence و Cache
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/research.rs — **1,464 خط، حدود 54.7 KB**
- مرتبط با BUG-028 و rust/kira_host/src/research_store.rs

**مسئولیت‌های قابل تفکیک**
- Research Scope و Limits
- Session State Machine و Expiry/Pause
- Search/Page Cache و Freshness
- Evidence، Citation و Finding Validation
- Repository Contract و Serialization/Recovery

**تسک اصلاح**
- فایل را به Submoduleهای Model/Limit، Session Lifecycle، Cache/Evidence و Validation تقسیم کنید.
- Host SQLite Adapter را خارج از Domain نگه دارید.
- پیوند Safe Fetch/SSRF فقط از مسیر صاحب مشخص در BUG-028 انجام شود؛ Research Session/Store دوم ساخته نشود.

**معیار پذیرش**
- State Machine و Budgetها بدون Network/SQLite قابل تست باشند.
- Repository با Fake و SQLite Adapter تست یکسانی را اجرا کنند.
- Persistence و Resume برای Character/Session حفظ شوند.

### BUG-039 — تفکیک Chat Host Orchestration از Attachment، Approval و SQLite Schema
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_host/src/chat.rs — **1,415 خط، حدود 58.2 KB**
- rust/kira_host/src/sqlite_store.rs — **1,049 خط، حدود 43.0 KB**

**مسئولیت‌های فعلی**
- Chat Host: Attachment Validation، ApprovalBoard، Worker/Deadline، Request Lifecycle، Stream و Host Event.
- SQLite Store: Legacy Schema Migration، DDL، Conversation CRUD، Message Query، Paging و Transaction.

**تسک اصلاح**
- Chat Host را به Attachment Adapter، Approval Adapter، Request/Worker Lifecycle و Command Registration تقسیم کنید؛ ChatService و سیاست اصلی در یک Owner بمانند.
- SQLite Store را به Schema/Migration، Conversation Queries و Message/Turn Persistence تقسیم کنید.
- Transaction و replace_turn اتمیک حفظ شود؛ هیچ Adapter نباید با Decorator، رفتار اتمیک Repository را دور بزند.

**معیار پذیرش**
- تست‌های Chat، Attachment، Approval، Cancel و Single Terminal Event.
- Migration از Schemaهای قدیمی و تمام داده‌ها با Backup/Restore تست شوند.
- تست Fault Injection نشان دهد Replace/Append نیمه‌کاره Transcript را خراب نمی‌کند.

### BUG-040 — تفکیک Character Profile Domain از Repository و Cleanup
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/character_profiles.rs — **1,405 خط، حدود 53.6 KB**

**مسئولیت‌های فعلی**
- CharacterProfile Model/Validation و Built-in Defaults
- Registry Snapshot و CRUD
- JSON File Repository و Corrupt Backup
- FileSystemProfileDataCleaner و حذف داده‌های وابسته
- Migration/Legacy Seeding

**تسک اصلاح**
- Model/Validation، Registry Service، Migration/Seed و Repository Port را از هم جدا کنید.
- Concrete File Repository و Cleaner طبق BUG-029 به Host/Infrastructure منتقل شوند.
- حذف Character فقط با Lifecycle و Data Cleanup مالک‌های واقعی انجام شود؛ این ماژول نباید مالک Chat/Memory/Emotion Storeها شود.

**معیار پذیرش**
- CRUD پروفایل با Fake Repository اجرا شود.
- حذف کاراکتر، Backup/Restore و خطای Cleanup بدون حذف ناقص یا داده یتیم تست شوند.
- Kira/Ren/Mika و شناسه فعال در یک مرجع معتبر باقی بمانند.

### BUG-041 — تفکیک Brain Classification، Reply Review و Reflection
**شدت: Minor | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_app/src/brain.rs — **1,271 خط، حدود 45.7 KB**

**شواهد**
- Classification/Decision، بررسی پاسخ و Safety Findingها، Model Reflection، Parser و مسیرهای Name/Memory Lookup در یک فایل قرار دارند.
- بخش‌های مختلف، ورودی/خروجی و معیار تست مستقل دارند؛ در عین حال همگی باید یک Brain Policy باقی بمانند.

**تسک اصلاح**
- Submoduleهای classification، reply_review و reflection ایجاد کنید.
- این ماژول Pure باقی بماند؛ Provider Routing، I/O و UI به آن منتقل نشوند.
- API عمومی BrainDecision/Review/Reflection حفظ شود.

**معیار پذیرش**
- تست‌های Classification، False Positive/Negative Review و Reflection Parsing مستقل شوند.
- تصمیم‌ها و Prompt/Response Contract قبلی تغییر نکند.

### BUG-042 — Runtime Telemetry و Sink/Queue هنوز بخشی از Shared Kernel هستند
**شدت: Moderate | اطمینان: بالا | وضعیت: اصلاح معماری ناقص**

**مکان‌های فعلی**
- `rust/kira-core/src/telemetry.rs`
- `rust/kira-core/src/telemetry/redact.rs`
- `rust/kira_host/src/telemetry_file.rs`

**وضعیت سورس در 2026-12-19**
- Persistence مربوط به JSONL به `kira_host/src/telemetry_file.rs` منتقل شده است؛ این فایل Sink محدودشده با سقف 16 MiB دارد.
- پیاده‌سازی Redaction اکنون در ماژول جداگانهٔ `kira-core/src/telemetry/redact.rs` قرار دارد.
- با این حال `kira-core/src/telemetry.rs` هنوز `RuntimeEvent`، `QUEUE_CAPACITY`، `SENDER` سراسری، `INSTALL_LOCK`، نصب Sink با `install_sink`، صف Worker، `record`، `measure_result`، `flush` و شمارنده‌های Runtime را نگه می‌دارد.

**اثر**
Shared Kernel هنوز مالک بخشی از Runtime Collector و Thread/Queue lifecycle است؛ بنابراین جداسازی کامل Contract از زیرساخت و Composition/Diagnostics انجام نشده است.

**کار باقی‌مانده**
- مالکیت Contract خنثی Event را از Collector/Queue و Sink installation جدا کنید.
- تصمیم بگیرید Queue/metrics در کدام لایهٔ application/diagnostics قرار می‌گیرند؛ Runtime یا Queue دوم موازی نسازید.
- حفظ API فعلی، Correlation ID، Redaction، Queue Full، Sink Failure و bounded shutdown را با تست‌های رگرسیون ثابت کنید.
- پس از انتقال، dependency rules را طوری به‌روز کنید که Domain crateها به File/Thread/Sink concrete وابسته نباشند.

**وضعیت:** بخشی از انتقال انجام شده، اما Runtime Collector/Queue هنوز در Core است؛ این مورد باز می‌ماند و با BUG-029 (باقی‌ماندهٔ انتقال Telemetry) هم‌پوشانی دارد.

### BUG-043 — تفکیک Run Engine در Harness Core به اجزای داخلی با حفظ یک Run Authority
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_harness_core/src/engine.rs — **1,089 خط، حدود 39.9 KB**
- rust/kira_harness_core/src/lib.rs
- rust/kira_capability و rust/kira_kode مصرف‌کنندگان فعلی

**شواهد**
- فایل Engine علاوه بر RunState/Message/Call و Portها، Transitionها، Approval Persistence/Restore، Metrics، Budget و اجرای Model/Action را در یک فایل جمع کرده است.
- معماری مصوب یک Run Execution Loop و یک Runtime Authority می‌خواهد؛ این Crate نباید به چند Agent Loop یا Scheduler تبدیل شود.

**تسک اصلاح**
- قراردادها و Modelها، State Transition/Validation، Approval Checkpoint و Engine Loop را در Submoduleهای داخلی جدا کنید.
- یک Engine و یک RunStore باقی بماند؛ kira_app::Runtime مسئول Lifecycle سرویس‌های برنامه و این Engine مسئول Run Transition باشد، با مرز و واژگان مستند و بدون هم‌پوشانی مالکیت.
- مسیر CapabilityBroker/Kode و Cancellation/Deadline با Contract تایپ‌شده حفظ شود.

**معیار پذیرش**
- تمام Transitionهای مجاز/غیرمجاز، Approval Replay، Restore، Timeout، Cancel و exactly-once Finalization تست شوند.
- هیچ Loop یا RunStore دومی اضافه نشود.
- وابستگی‌ها همچنان یک‌طرفه و بدون Cycle باشند.

---

## اولویت و ترتیب اجرای پیشنهادی

1. **P0 — BUG-107:** Build و Production Composition Root فعلاً روی HEAD جاری کامپایل نمی‌شوند؛ همهٔ پذیرش‌های متکی به نسخهٔ جدید تا اصلاح این مورد متوقف‌اند.
2. **P0/P1 — BUG-044:** چرخهٔ عمر Chat Workerها و Self-Observation؛ مالکیت قبلی حفظ شود و حذف `shutdown_workers` از Bootstrap جبران گردد.
3. **P1 — BUG-095:** کشف/اجرای برنامه، Approval، Memory alias learning و Tool progress؛ همچنین Root Cause خطای click باید مشخص شود.
4. **P1 — BUG-096 و BUG-094:** صحت Compaction/IPC و Credential migration/slot-aware Backup/Restore؛ BUG-094 در Local Tester فقط پس از عبور Build gate اجرا می‌شود.
5. **P2 — BUG-100 و BUG-006:** Provider diagnostics/schema/SSE و SecretLease؛ Provider CI فعلی سبز است و پذیرش‌های نصب‌شده در Local Tester قرار دارند.
6. **P2/P3 — BUG-026، BUG-029، BUG-031 و BUG-032 تا BUG-043:** معماری/Telemetry/Event Transport و Refactorهای مرزی؛ Claimهای عامل موازی دست‌نخورده بمانند.

**محدودیت کارایی:** هیچ Polling، Buffer، Worker، Cache یا Channel صرفاً به‌دلیل حدس تغییر نکند. برای Stream/UI/Voice، ابتدا Baseline و Profiler ثبت شود و بعد از تغییر همان سناریو دوباره اجرا شود. صرفاً کم‌کردن تعداد خط، افزایش تعداد Crate یا Async کردن تابع، به‌تنهایی بهینه‌سازی محسوب نمی‌شود.

## منابع تحقیق معماری

**مستندات رسمی**
- Tauri v2 — <https://v2.tauri.app/develop/calling-rust/> — تفاوت Commandهای Sync/Async و اجرای Commandهای سنگین.
- Tauri v2 — <https://v2.tauri.app/develop/calling-frontend/> — محدودیت Eventهای Global و توصیه Channel برای Stream مرتب و پرتعداد.
- Cargo Book — <https://doc.rust-lang.org/cargo/reference/workspaces.html> — رفتار Workspace، default-members و Dependencyهای Workspace.
- Tokio — <https://tokio.rs/tokio/tutorial/channels> — Message Passing، Queue ظرفیت‌دار و Backpressure.

**مقایسه مخازن متن‌باز**
- Zed — <https://github.com/zed-industries/zed> — تفکیک مسئولیت‌های محصول بزرگ به Crateهای حوزه‌ای؛ نمونه‌ای برای مرزهای پایدار، نه الگویی برای تقلید تعداد Crateها.
- Lapce — <https://github.com/lapce/lapce> — Workspace کوچک‌تر با مرز App/Core/RPC/Proxy؛ نمونه‌ای برای حفظ Modular Monolith در محصولی با مقیاس محدودتر.

**اصل تصمیم نهایی:** معماری Kira باید یک Modular Monolith با یک Rust Runtime، یک Host/Dispatcher، یک Event Authority و یک مالک برای هر داده باشد. اولویت با اصلاح Boundary و حذف مسیرهای موازی است؛ نه بازنویسی سراسری، Microservice یا ساخت Crateهای کوچک بدون نیاز واقعی.

---

## اجرای اصلاحات پس از ممیزی — 2026-12-14

این بخش تغییرات ثبت‌شده پس از ممیزی را خلاصه می‌کند؛ وضعیت و شواهد هر مورد در جدول آمده است.

| مورد | وضعیت | تغییر ثبت‌شده |
|---|---|---|
| BUG-001 | کد اصلاح شد؛ تست اجرایی باقی است | Handlerهای Production ساخت/حذف Character از CharacterSessionCoordinator عبور می‌کنند. Commit: 97f01f9 |
| BUG-002 | کد و تست رگرسیون اضافه شد؛ تست اجرا نشده | Forget All ابتدا Intent پایدار ثبت می‌کند؛ Startup عملیات نیمه‌تمام را پیش از بازکردن Store ادامه می‌دهد؛ Restore و Backup هنگام Pending مسدود می‌شوند؛ حذف Snapshotها پیش‌شرط پاک‌کردن Marker است. Commit نهایی: 4b480c2 |
| BUG-003 | کد و تست رگرسیون اضافه شد؛ تست اجرا نشده | env، headers_env و token_env فقط نام متغیر محیطی می‌پذیرند؛ مقدار Literal رد می‌شود؛ Host مقدار را در زمان اجرا Resolve می‌کند و در نبود متغیر مبدأ fail-closed می‌شود. مستندات EN/FA به‌روزرسانی شد. Commit تست نهایی: 35989a1 |
| BUG-004 | کد UI اصلاح شد؛ تست UI/Typecheck باقی است | در شکست ذخیره Credential پس از ذخیره Metadata، UI وضعیت Partial Success را دقیق اعلام می‌کند، Provider را Reload می‌کند و کلید واردشده را برای Retry در فرم نگه می‌دارد. Commit: bafbae4 |
| BUG-005 | کد و تست واحد اضافه شد؛ تست اجرا نشده | Resolver واحد Google Key هم برای دریافت Key و هم Credential State استفاده می‌شود؛ Fallback محیطی اکنون به‌درستی Configured گزارش می‌شود. Commit: 981c1d7 |
| BUG-006 | مسیر Gemini Live اصلاح شد؛ اجرای تست/CI در انتظار | `SecretLease` بدون Clone یا تبدیل به String از Settings تا Transport منتقل می‌شود؛ URL/Redaction با Wrapper zeroizing و Debug ماسک‌شده نگهداری می‌شوند؛ تست‌های pointer identity، UTF-8 نامعتبر، URL encoding و Debug redaction اضافه شده‌اند. Commitها: 775b6a5، c34b10e، 3c11801، 044e585، b4be832، 3a04ae6، 7b6da37، d1557e2، e65cad9. اجرای تست‌ها و Windows runtime acceptance باقی است. |
| BUG-007 | کد و تست واحد اضافه شد؛ تست اجرا نشده | وضعیت Configured برای DPAPI اکنون با Decrypt واقعی و بررسی مقدار غیرخالی تعیین می‌شود؛ SecretMaterial بلافاصله پس از Probe پاک‌سازی می‌شود. تست fake SecretStore نیز مقدار خراب/خالی را رد می‌کند. Commit: c74e30f |
| BUG-008 | کد و تست رگرسیون اضافه شد؛ تست اجرا نشده | Backupهای settings.json پس از Commit اتمیک به حداکثر ۱۰ نسل بر اساس زمان تغییر محدود می‌شوند؛ خطای Retention باعث گزارش شکست کاذب برای Commit موفق نمی‌شود. Commit: 3e51a39 |
| BUG-009 | باز؛ بدون تغییر کد | SettingsHandle::with هنوز عملیات Closure را زیر Mutex اجرا می‌کند. راه‌حل امن به تغییر مدل مالکیت/صف سریال‌شده و رفتار Panic/Shutdown نیاز دارد؛ تغییر سطحی انجام نشد. |
| BUG-010 | کد UI و تست واحد اضافه شد؛ تست UI/Host اجرا نشده | Host وضعیت MCP را به no_servers، starting، connected، degraded و failed تفکیک می‌کند و شمارنده Serverها را برمی‌گرداند؛ UI دیگر نبود اتصال را نقص پیاده‌سازی معرفی نمی‌کند و پیام متناسب با وضعیت نشان می‌دهد. Commit UI: 9083e2e |
| BUG-011 | UI اصلاح شد؛ Build UI اجرا نشده | فیلد Tavily در Settings به‌عنوان فاقد Consumer Production معرفی و ورودی ذخیره آن غیرفعال شد؛ مسیر ذخیره legacy برای سازگاری حفظ شد. Commit: 352a5b8 |
| BUG-012 | UI اصلاح شد؛ تست UI اجرا نشده | ورودی Secret عمومی پیش از ارسال پاک می‌شود، چه ذخیره موفق شود چه شکست بخورد؛ دکمه پاک‌کردن دستی نیز اضافه شد. Commit: c7a58a8 |
| BUG-013 | سند بازبینی و به‌روزرسانی شد | Inventory با UI و کد فعلی همگام شد؛ MCP env، مسیرهای واقعی Secret، DPAPI decryptability، Retention، zeroizing buffers و موارد باز ثبت شدند. Commit: 76403a1 |
| BUG-014 | کد و تست رگرسیون اضافه شد؛ تست اجرا نشده | .git به SENSITIVE_DIRS اضافه شد تا Workspace.resolve نیز مسیرهای مستقیم .git/config، .git/hooks و حالت حروف متفاوت را رد کند؛ List/Snapshot به‌تنهایی دیگر مرز امنیتی نیستند. Commit تست: f49e30d |
| BUG-015 | پیاده‌سازی از قبل در HEAD موجود بود؛ تست رگرسیون موجود، اجرا نشده | load_checkpoint در نبود Primary، Backupهای معتبر را بررسی و Restore می‌کند؛ has_database نیز وجود Backup را لحاظ می‌کند. تست missing_primary_database_is_restored_from_a_valid_backup موجود است. نیازمند اجرای تست است. |
| BUG-016 | پیاده‌سازی از قبل در HEAD موجود بود؛ Fault Injection باقی است | پس از Commit موفق، شکست Validation/Backup دیگر Save را ناموفق گزارش نمی‌کند؛ هشدار ثبت و Backup در Save بعدی Retry می‌شود. تست تزریق شکست Backup هنوز اضافه/اجرا نشده است. |
| BUG-017 | پیاده‌سازی از قبل در HEAD موجود بود؛ تست Composition باقی است | ObservingStore::replace_turn اکنون عملیات Atomic را به Store زیرین Delegate و پس از موفقیت پیام را Observe می‌کند. تست خطای Insert در Composition واقعی Host هنوز باید اجرا/تکمیل شود. |

وضعیت اعتبارسنجی: در این اجرا دسترسی به محیط محلی Rust/Windows و اجرای cargo test، cargo check، TypeScript و UI Test فراهم نبود. هیچ‌یک از این تست‌ها را موفق یا Pass اعلام نمی‌کنم. موارد بالا تا دریافت نتیجه اجرای واقعی باز می‌مانند.

### BUG-044 — بازطراحی و بهینه‌سازی Self-Observation و Wiring شواهد در Chat
**به‌روزرسانی Root Cause و اجرای Windows — 2026-12-20**
- Stack Trace واقعی نشان داد `0xc0000005` از CPAL 0.16 / WASAPI می‌آید: `IMMDeviceEnumerator::GetDefaultAudioEndpoint` روی COM apartmentای فراخوانی می‌شد که با خروج Thread اولیهٔ DeviceInventory از بین رفته بود. این Crash ناشی از ترتیب Drop کردن Host/Runtime نبود؛ فرض قبلی دربارهٔ Drop نادرست بود.
- Commit `50dad24c` (بر پایهٔ `bb2bb714`) یک مالک CPAL/WASAPI با عمر فرایند ایجاد می‌کند و Enumeration ویندوز را از طریق کانال محدود و همان Thread انجام می‌دهد؛ Host restart دیگر مالک COM را از بین نمی‌برد. تست `cpal_wasapi_owner_survives_service_restart` نیز پس از توقف سرویس اول، سرویس دوم را اجرا و موجودبودن Snapshot را الزام می‌کند.
- Windows run `50590429840` روی commit `7a162204` کامل و سبز شد: Build باینری Bootstrap، تست WASAPI owner restart (۱/۱)، کل Bootstrap suite (۱۹/۱۹)، و تست Attachment restart با ProcDump (۱/۱، خروجی فرایند `0x00000000`). این نتیجه با run جدیدتر `50593581533` تقویت شد: Bootstrap **19/19**، Kode lifecycle **7/7** و ProcDump attachment restart **1/1** موفق؛ Artifact `17352678658`.
- Full Windows Installer `50590417858` یک اجرای قدیمی است و دیگر معیار وضعیت جاری نیست. اجرای `50593592989` روی `1329701e7cca` هنوز در مرحلهٔ desktop formatting/build/tests است؛ اجرای latest-head `50594796863` روی `6205776d0f45` pending است. پس از سبزشدن Installer جدید، فقط پذیرش واقعی دستگاه/میکروفون روی Windows مالک باقی می‌ماند.
- Workflow متمرکز اجرای کل `cargo test -p kira-host --test bootstrap -- --test-threads=1` و اجرای مجزای تست attachment با ProcDump را دارد. `50593581533` هر دو را با موفقیت گذراند؛ follow-up `50594785697` نیز با موفقیت تمام شد. وضعیت سورس/Regression سبز است، اما full Installer CI و پذیرش واقعی دستگاه هنوز بازند.
- محدودیت باقی‌مانده: GitHub Runner دستگاه صوتی واقعی کاربر را ندارد؛ تست سخت‌افزار/میکروفون و رفتار نصب‌شده باید روی Windows مالک انجام شود.
**شدت: Critical | اولویت: P0 | وضعیت: WASAPI ROOT CAUSE FIXED / FOCUSED WINDOWS REGRESSIONS GREEN / FULL INSTALLER CI PENDING — GPT-6, 2026-12-20 | اطمینان: بالا**

**محدوده**
- `rust/kira_host/src/chat_tools.rs` — تشخیص Intent و اجرای Preflight ابزارهای Diagnostics
- `rust/kira_host/src/chat.rs` — تزریق Observation به Context و چرخه درخواست Chat
- `rust/kira_app/src/diagnostics.rs` و `rust/kira_app/src/crash_evidence.rs` — مصرف APIهای موجود؛ بدون ساخت Runtime/Worker/Store موازی
- تست‌های `rust/kira_host` و مستندات Self-Awareness/Harness

**مسئله فعلی**
- تشخیص درخواست Self-Observation عمدتاً واژه‌محور است و ممکن است با واژه‌های عمومی، چند منبع غیرضروری را فعال کند.
- انتخاب ابزار، اجرای Preflight و راهنمایی مدل در چند نقطه پخش شده‌اند و یک قرارداد واحد برای Intent/Plan/Result ندارند.
- نتیجه ابزارها به‌صورت متن به Context اضافه می‌شود؛ وضعیت منبع، زمان مشاهده، محدودیت پوشش و خطا ساختاریافته و قابل‌ردیابی نیست.
- رفتار خطای جزئی، Deadline، Cancellation، سقف خروجی و حفظ شواهد موفق هنگام شکست یک منبع باید صریح و قابل‌آزمون باشد.
- در نسخهٔ مبنای ثبت BUG، `RuntimeDiagnosticsAdapter::execute` پارامتر Cancellation را با نام `_cancel` نادیده می‌گرفت؛ این مسیر اکنون در کد اصلاح شده و باید با تست‌های اجراشده تأیید شود.
- Root Cause Crash تاریخی `0xc0000005` در `turn_attachments_survive_a_restart` با Stack Trace به CPAL 0.16/WASAPI و عمر COM apartment مربوط به Thread کوتاه‌عمر DeviceInventory رسید؛ اصلاح process-lifetime owner در `50dad24c` اعمال شد. اجرای متمرکز Windows `50593581533` تست attachment restart را با ProcDump، ۱/۱ و exit موفق گذراند. بنابراین یادداشت‌های قدیمی‌ترِ «Root Cause نامشخص» در ادامهٔ این پرونده تاریخی‌اند و وضعیت فعلی را توصیف نمی‌کنند.

**تسک اصلاح**
1. یک Intent Resolver قطعی و واحد بسازید که درخواست فارسی/انگلیسی را به Intentهای محدود و تایپ‌شده مانند ConsoleLogs، Telemetry، CrashEvidence، Health و CapabilityInventory نگاشت کند؛ واژه عمومی به‌تنهایی نباید همه منابع را فعال کند.
2. یک Observation Orchestrator واحد بسازید که فقط منابع لازم را از طریق همان Authorizer و ExecutionBroker فعلی اجرا کند؛ هیچ مسیر مستقیم filesystem/shell، دسترسی دلخواه به سیستم‌عامل یا دور زدن Policy اضافه نشود.
3. خروجی هر منبع را در Evidence Envelope تایپ‌شده شامل source، observed_at، status، bounded payload، error و coverage/limitations نگه دارید؛ خطای یک منبع نباید شواهد موفق سایر منابع را حذف کند.
4. Deadline، Cancellation، سقف تعداد رکورد/بایت، Redaction و رفتار SourceUnavailable/PermissionDenied را در یک محل اعمال کنید؛ Preflight و فراخوانی بعدی همان ابزار نباید باعث اجرای تکراری بی‌دلیل شوند.
5. Evidence را با مرز مشخص و قابل‌اعتماد به Chat Context متصل کنید؛ مدل باید بین «منبع بررسی شد و نتیجه خالی بود»، «منبع در دسترس نبود» و «اصلاً بررسی نشد» تفاوت بگذارد و هیچ‌گاه از شواهد ناقص نتیجه قطعی نسازد.
6. مسیر عادی Chat بدون Intent تشخیصی باید بدون Preflight و بدون سربار اضافه باقی بماند. APIهای عمومی Diagnostics/CrashEvidence و مالکیت Runtime فعلی حفظ شوند.
7. برای فارسی محاوره‌ای، غلط‌نویسی‌های رایج، انگلیسی، درخواست ترکیبی، False Positive، عدم دسترسی، خطای جزئی، Cancel، Timeout، خروجی بزرگ و جداسازی Character/Session تست رگرسیون اضافه کنید.
8. CI ویندوز را روی HEAD فعلی اجرا کنید؛ Regressionهای WASAPI owner و attachment restart باید سبز بمانند و Full Installer نیز بدون شکست تمام شود.

**معیار پذیرش**
- Intent فقط یک‌بار در هر Turn Resolve شود و Plan ابزارها deterministic و قابل تست باشد.
- درخواست عادی مانند «سلام چه خبر» هیچ ابزار تشخیصی را اجرا نکند.
- درخواست مشخص لاگ فقط منابع مرتبط را بخواند؛ درخواست Health یا Capability نیز فقط مسیر متناظر را اجرا کند.
- هر Evidence دارای وضعیت و محدودیت صریح باشد؛ شکست جزئی، Cancel و Timeout موجب حذف نتایج سالم نشوند.
- تمام فراخوانی‌ها از Authorizer/ExecutionBroker عبور کنند و هیچ مجوز یا سطح دسترسی جدید و ناخواسته‌ای ایجاد نشود.
- هیچ Runtime، Worker، Queue، Store یا Event Authority موازی ساخته نشود.
- تست‌های Rust مرتبط، تست‌های Integration ویندوز، `cargo fmt`، dependency boundary checks و Windows Installer CI سبز باشند.
- در تست عملی Kira، پرسش درباره لاگ‌های خودش به نتیجه واقعی و مستند منتهی شود؛ در صورت نبود داده، منبع و علت نبود آن صریح اعلام شود.

**محدودیت معماری**
- این تسک بازنویسی سراسری Harness نیست؛ فقط مسیر Self-Observation و اتصال Evidence به Chat را اصلاح می‌کند.
- لاگ‌های Provider/Server خارجی، Windows Event Viewer و فایل‌های دلخواه سیستم فقط در صورت وجود Capability صریح، مجاز و پیاده‌سازی‌شده قابل گزارش‌اند؛ نباید دسترسی موجود وانمود شود.
- بهینه‌سازی باید با تست و اندازه‌گیری سربار Preflight اثبات شود، نه صرفاً کاهش خطوط کد یا افزودن Async/Worker.

**شواهد اجرای Windows — گزارش مالک، 2026-12-18**
- روی Windows، `cargo test -p kira-host chat_tools`: تعداد ۱۴ تست، همگی `ok`.
- تست‌های `observation_cancellation_tests`: تعداد ۳ تست، همگی `ok`.
- تست‌های `runtime_diagnostics_tool_tests`: تعداد ۱۱ تست، همگی `ok`.
- کامپایل `kira-host` بدون خطا تمام شد.
- این نتایج از اجرای Windows که مالک گزارش کرده ثبت شده‌اند؛ خروجی خام/شناسه اجرای قابل‌بازیابی در این مخزن ضمیمه نشده است.
- `cargo test -p kira-host` کامل هنوز اجرا/گزارش نشده است.
- `cargo fmt --check` هنوز ناموفق است: Diffهای پیشین در چند crate و نیز `chat_tools.rs` گزارش شده؛ هیچ فایل فرمت‌شده‌ای commit نشده است.

**تکمیل ممیزی و اصلاح تکمیلی — 2026-12-18**
- بازبینی مجدد Composition Root و مسیر Chat روی HEAD انجام شد: `RuntimeDiagnosticsTools` در Bootstrap به `CompositeToolFactory` افزوده و همان Factory به `ChatService` متصل است؛ Preflight از همان Authorizer/ExecutionBroker استفاده می‌کند و Evidence Batch ساختاریافته واقعاً وارد System Context می‌شود.
- یک False Positive در انتخاب منابع اصلاح شد: درخواست مشخص «Kira crash logs» قبلاً Console، Telemetry و Startup Error را هم بی‌دلیل می‌خواند؛ اکنون فقط `CrashEvidence` را انتخاب می‌کند و تست Intent متناظر نیز به‌روز شده است.
- توضیح Coverage فایل Startup Error با مسیر واقعی هماهنگ شد: `%LOCALAPPDATA%/ProjectKira/diagnostics/startup-error.log` و در نبود `LOCALAPPDATA` مسیر Temp سیستم؛ این فایل جدا از Data Directory قابل‌انتخاب Kira است.
- Commit پیاده‌سازی: `470ed19c2f34f2a4f0c5949731be421b13dc6082`.
- **هنوز باز:** اجرای کامل `cargo test -p kira-host`، اصلاح و تأیید `cargo fmt` (شامل `chat_tools.rs` و Diffهای قبلی در crateهای دیگر)، سنجش p50/p95/p99 سربار Preflight، بررسی Root-Cause گزارش تاریخی `0xc0000005` و تست عملی روی نصب Windows. نتایج تست‌های محدود Windows ثبت‌شده در بخش بالا سبز هستند، اما به‌تنهایی معیارهای پذیرش کامل را پوشش نمی‌دهند. شناسه Commit/Workflow و لاگ Job تاریخی برای شکست `0xc0000005` هنوز مشخص نیست؛ بنابراین BUG-044 فعلاً باز می‌ماند.

**اصلاح سربار مسیر عادی Chat — 2026-12-18**
- `ToolContext` دیگر `ObservationPlan::resolve` را هنگام ساخت هر Turn اجرا و ذخیره نمی‌کند؛ مسیر زنده Chat از ابتدا Model-directed است و این Keyword Resolver را مصرف نمی‌کند.
- Adapter قدیمی `preflight_observation` برای سازگاری تست‌ها/فراخوانی صریح حفظ شده، اما Intent را فقط هنگام فراخوانی خودش و به‌صورت Lazy resolve می‌کند. بنابراین Turn عادی دیگر هزینهٔ نرمال‌سازی و اسکن عبارت‌های فارسی/انگلیسی را نمی‌پردازد.
- Commit: `1c08fe85e33d6757c1907474bb327ca0c6d981f4`.
- تأیید منبع پس از Commit: فیلد و محاسبهٔ eager از `ToolContext` حذف شده و resolver فقط داخل Adapter باقی است. Build، تست و اندازه‌گیری latency اجرا نشده‌اند و **UNVERIFIED** می‌مانند.

**پیشرفت پیاده‌سازی — 2026-12-17**
- `ObservationPlan` اکنون در `ToolContext::new` فقط یک‌بار ساخته می‌شود؛ Intentهای فارسی/انگلیسی با مرزبندی واژه و نشانه‌گذاری نرمال‌شده به منابع محدود نگاشت می‌شوند. Chat عادی، Capabilityهای Diagnostics را باز نمی‌کند.
- `RuntimeDiagnosticsTools::open` فقط Capabilityهای انتخاب‌شده را در اختیار همان مسیر Authorizer/ExecutionBroker می‌گذارد؛ Preflight و Tool Call بعدی نتیجهٔ همسان را از Cache همان Turn می‌گیرند.
- خروجی به Evidence Batch نسخه‌دار با Envelopeهای `source/observed_at/status/payload/error/coverage` تبدیل شده است. وضعیت‌های available، partial، unavailable، permission_denied، cancelled، timed_out و failed تفکیک می‌شوند.
- `RuntimeDiagnosticsAdapter` دیگر Cancellation را نادیده نمی‌گیرد؛ `DiagnosticsHandle::check_health_cancellable` بین Probeها و حین انتظار، لغو را می‌بیند و Worker فعال را به‌زور یا با ایجاد Worker موازی جایگزین نمی‌کند.
- `startup-error.log` ثابت Tauri از طریق Handle محافظت‌شدهٔ `data_dir::open_diagnostics_file` به Host متصل شده؛ هیچ مسیر دلخواهی از مدل پذیرفته نمی‌شود. خواندن به ۱۶ KiB محدود و پیش از Context با Redactor مشترک Capability پاک‌سازی می‌شود.
- تست‌های Regression برای Intent عمومی/False Positive، فارسی/انگلیسی، Envelopeهای جزئی/ناموجود/لغوشده/Timeout، Cache، Startup Log، Redaction و سقف اندازه اضافه شده‌اند.
- **باز مانده در زمان ثبت پیشرفت اولیه (یادداشت تاریخی):** `cargo fmt`، تست‌های کامل Rust و Integration، اندازه‌گیری سربار Preflight، Root-Cause تست قدیمی `0xc0000005` و تست عملی روی نصب Windows. شواهد اجرای محدود Windows در بخش «شواهد اجرای Windows» ثبت شده است؛ تست کامل crate و معیارهای باقی‌مانده هنوز تأیید نشده‌اند.

**ممیزی مجدد مسیر زنده و شواهد CI — 2026-12-18، HEAD `b1ba2a7c95d148956bf41ab5a830d0e136c4b113`**
- مسیر واقعی Chat اکنون Model-directed است: `ChatService` ابزارهای `RuntimeDiagnosticsTools` را از Factory باز می‌کند، راهنمای Self-Observation را به System Prompt می‌افزاید و همان ToolPort را مستقیماً به `run_tool_loop` می‌دهد. `RuntimeDiagnosticsTools::open` ابزارهای Diagnostics را در هر Turn در دسترس مدل می‌گذارد؛ انتخاب منبع با مدل است و از Keyword Gate عبور نمی‌کند. تست منبعی `runtime_evidence_tools_are_exposed_and_executable_without_keyword_triggers` این قرارداد را پوشش می‌دهد.
- نکتهٔ مهم: `ChatService` در مسیر زنده `preflight_observation` را فراخوانی نمی‌کند. بااین‌حال `ToolContext::new` هنوز `ObservationPlan::resolve` را محاسبه می‌کند و پیاده‌سازی Preflight/EvidenceEnvelope قدیمی در `chat_tools.rs` باقی است؛ این مسیر در حال حاضر در Chat زنده مصرف نمی‌شود. بنابراین اندازه‌گیری «Preflight p50/p95/p99» معیار معناداری برای مسیر فعلی نیست؛ باید یا مسیر قدیمی حذف/بازتعریف شود یا معیار اندازه‌گیری به latency واقعی tool-call در Model loop تغییر کند. هیچ تغییری در این طراحی بدون آزمون و تأیید مالک اعمال نشده است.
- Run تاریخی CI اکنون مشخص است: `50335084601`، commit `a3412d098febbca0db7f87b20635e16018e66efd`. Job ویندوز ۲۲۶ تست Unit را با موفقیت گذراند؛ شکست در Integration `bootstrap` و تست `a_user_added_local_route_serves_the_turn_through_the_openai_driver` رخ داد: assertion با پیام `the custom route did not answer`. سپس process با `0xc0000005 (STATUS_ACCESS_VIOLATION)` خارج شد. خود تست در HEAD فعلی نیز وجود دارد (`rust/kira_host/tests/bootstrap.rs`، حوالی خط 629)، پس یادداشت قبلی مبنی بر نبودن آن در HEAD نادرست بود.
- لاگ موجود علت پاسخ‌ندادن Custom route را مشخص نمی‌کند و Access Violation پس از panic ثبت شده؛ از این شواهد نمی‌توان آن را علت اصلی مستقل یا مرتبط با Self-Observation دانست. Root-Cause قطعی هنوز **UNVERIFIED** است. این تست به تغییرات Provider/Route مربوط است و خارج از محدودهٔ اصلاح BUG-044 باقی می‌ماند.
- طبق `AGENTS.md`، اجرای مجدد GitHub Actions تا تکمیل همهٔ Tracker tasks ممنوع است؛ در این مرحله هیچ CI یا تست تازه‌ای اجرا نشده است.

#### ادغام در BUG-044: Self-observation, runtime-selected diagnostics and evidence wiring (شناسهٔ قبلی BUG-097)

**Severity: High | Priority: P1 | Status: FIXED IN SOURCE / VERIFICATION PENDING | Confidence: Confirmed from production chat path**

**Affected paths**
- `rust/kira_host/src/chat.rs` — production prompt assembly and native tool loop.
- `rust/kira_host/src/chat_tools.rs` — legacy `ObservationPlan` / preflight path and runtime diagnostic capabilities.
- `rust/kira_host/tests/chat.rs` — deterministic end-to-end tool-loop regression.

**Root cause**
The production Chat path appended `preflight_observation` output before calling the model. That preflight path used `ObservationPlan::resolve`, a keyword classifier, to decide which runtime sources to read. Although diagnostics tools were also exposed to the model, this left a second, keyword-driven observation path in production and made the architecture depend on trigger phrases for automatic evidence collection.

**Source repair**
- Removed automatic preflight-observation injection from the production Chat prompt assembly. The model now receives the model-directed runtime self-observation policy and the registered read-only diagnostic tools; it must select the source through the native tool loop.
- Corrected a stale Chat comment that claimed native tool outcomes were not wired.
- Added a host integration regression using a deterministic provider fixture: an indirect question about the duration of the previous answer selects telemetry, receives the tool result on the next model round, and produces an evidence-backed response; an unrelated greeting does not invoke diagnostics.
- Clarified the lower-level diagnostics test name so it describes tool exposure/execution rather than claiming to test real model reasoning.
- Existing provider round-trip tests cover tool-call request/response handling for OpenAI-compatible, Anthropic, Gemini and Ollama adapters.

**Verification and acceptance still required**
1. Windows CI must pass formatting, focused tests, the full product Rust test set, Tauri bridge tests and installer build on the latest `new-main` commit.
2. The new deterministic host integration test must pass in CI. It verifies production tool-loop wiring and evidence replay, not the reasoning quality of a live LLM.
3. Run live-model checks with each supported provider: indirect timing question selects telemetry; indirect startup/crash question selects the correct OS/Kira source; unrelated conversation does not call diagnostics; unavailable evidence is reported as unavailable rather than guessed.
4. Verify real Windows Event Viewer and local Ollama log reads on the target Windows installation, including redaction, bounded output and cancellation.

**Known boundary**
Hosted provider server logs (for example Google/Gemini API infrastructure) are not accessible from the local Kira process. Local provider log access remains limited to the allowlisted Ollama files under `%LOCALAPPDATA%\\Ollama`.

**بازبینی تکمیلی Self-Observation — 2026-12-20**
- Commitهای تکمیلی روی `new-main`: `4313f5f` دو مقداردهی cache منسوخ را که با تعریف فعلی `CapabilityToolPort` سازگار نبودند حذف کرد؛ `4cef2be` اولویت Cancellation را بر Cache قرار داد تا لغو Turn نتواند نتیجهٔ موفق قبلی را بازپخش کند؛ `3d918f1` برای همین رفتار Regression Test اضافه کرد.
- بازبینی منبع تأیید کرد ابزارهای Diagnostics فقط برای Character کیرا و فقط طبق `ObservationPlan` انتخاب‌شده باز می‌شوند؛ مسیر زنده Chat از ToolPort و Authorizer/ExecutionBroker فعلی استفاده می‌کند و Preflight جداگانه‌ای در مسیر عادی اجرا نمی‌شود.
- بررسی CI عمداً به ایجنت موازی واگذار شده و در این مرحله منتظر آن نمی‌مانیم.
- **هنوز تأییدنشده:** اجرای محلی تست Regression جدید و کل Host suite، `cargo fmt --check`، اندازه‌گیری p50/p95/p99 سربار Resolver/Observation، پذیرش عملی روی Windows و Root-Cause تاریخی `0xc0000005`. بنابراین وضعیت BUG-044 همچنان IN_PROGRESS است.

- Commit `c799b66`: بررسی لغو را دوباره در مرز Cache Hit انجام می‌دهد تا Cancellation که بین بررسی اولیه و خواندن Cache رخ می‌دهد، تا حد ممکن پیش از بازپخش نتیجه تشخیص داده شود. همچنین تست اندازه‌گیری سربار `system_guidance` برای درخواست عادی و تشخیصی با ۱۰۰۰ نمونه و گزارش p50/p95/p99 اضافه شد؛ این تست هنوز اجرا و خروجی عددی آن ثبت نشده است.
- تلاش برای اجرای محلی در محیط فعلی انجام شد اما این محیط `cargo`، `rustc` و `rustfmt` ندارد و دسترسی DNS به GitHub نیز برقرار نیست؛ بنابراین اجرای محلی تست/فرمت از این محیط ممکن نشد. Push کد جدید مسیر اجرای Workflow مخزن را فعال می‌کند؛ بررسی نتیجه و پاک‌سازی CI با ایجنت موازی است و این اجرا را منتظر نمی‌مانیم.
- لاگ خام Run `50531429494` فقط نشان می‌دهد پردازش تست `bootstrap` بعد از موفقیت تست custom-route با کد `0xc0000005` خاتمه یافته؛ نه Panic/Assertion علت‌دار ثبت شده و نه dump یا stack trace در دسترس است. از این لاگ به‌تنهایی Root-Cause قابل اثبات نیست.

**اصلاحات تکمیلی — 2026-12-20**
- Commit `d0b733f`: مسیر Self-Observation پس از بازگشت اجرای Diagnostics و دوباره در مرز درج Cache، Cancellation را بررسی می‌کند. اگر Turn حین خواندن لغو شود، نتیجهٔ دیررس به‌عنوان Evidence موفق برگردانده یا در Cache همان Turn ذخیره نمی‌شود؛ کنترل‌های قبلی پیش از Cache و هنگام Cache Hit نیز حفظ شده‌اند.
- Commit `99561d7`: تست اندازه‌گیری ۱۰۰۰ نمونه‌ای اکنون p50/p95/p99 هر دو مرحلهٔ Intent Resolver و ساخت System Guidance را جداگانه برای پیام عادی و درخواست تشخیصی گزارش می‌کند؛ انتظار می‌رود اجرای CI خروجی عددی واقعی را ثبت کند.
- Commitهای `246a9dc` و `10147ed`: پردازش پس از اجرای Adapter به تابع مشترک `cache_observation_result` منتقل شد و دو Regression قطعی اضافه شد: لغو بلافاصله پس از بازگشت Diagnostics و لغو دقیقاً در مرز درج Cache. هر دو تست تضمین می‌کنند Envelope وضعیت `cancelled` داشته باشد، Payload موفق برنگردد و Cache خالی بماند. Commit `cdad5c3` هر دو تست را به مرحلهٔ متمرکز Windows CI اضافه کرد تا قبل از Bootstrap اجرا شوند.
- Commitهای `58d272d`، `833fbd0`، `616821c`، `84cdd4b` `cbf2eba` و `9cf9f69`: Windows Workflow اکنون WER LocalDumps را برای Full User-mode Dump فعال می‌کند، Bootstrap integration suite را ابتدا با یک test thread اجرا می‌کند و در صورت Crash هر تست را در پردازش جداگانه دوباره اجرا می‌کند. اگر CDB روی Runner موجود باشد، `!analyze -v` و `kp` را روی Dump اجرا و Stack Trace را ذخیره می‌کند؛ در غیر این صورت Dump کامل به‌همراه PDB/EXE متناظر برای WinDbg نگهداری می‌شود. لاگ اجرای کامل و لاگ هر تست نیز Artifact می‌شوند.

**اصلاح Lifecycle و Crash window — 2026-12-20**
- ممیزی مسیر Crash یک نقص Lifecycle واقعی پیدا کرد: `ChatService::submit` برای هر Session Worker با `spawn_or_run_inline` اجرا می‌کرد و `JoinHandle` را بلافاصله Drop می‌کرد؛ `Host::close` نیز پیش از `Runtime::shutdown` هیچ راهی برای Cancel/Join کردن Workerهای Chat نداشت. علاوه بر آن، رویداد نهایی قبل از `RequestRegistry::finish` و `SessionHandle::untrack_request` منتشر می‌شد. بنابراین مصرف‌کننده می‌توانست پس از مشاهدهٔ `request_failed`، Runtime را ببندد درحالی‌که Worker هنوز از Handleهای Runtime استفاده می‌کرد. این یک Race قطعی در ترتیب Shutdown است و با Crash هنگام خاتمهٔ Bootstrap سازگاری دارد؛ اما بدون اجرای مجدد/Stack Trace هنوز علت انحصاری `0xc0000005` اثبات نشده است.
- Commit `2024c05` در `RequestRegistry` متد `cancel_all_live` اضافه کرد: همهٔ درخواست‌های زنده لغو می‌شوند و درخواست‌هایی که وارد Finalizing شده‌اند مطابق قانون برنده‌شدن Completion دست‌نخورده می‌مانند؛ تست مستقیم برای این قرارداد اضافه شد.
- Commitهای `9395730`، `f6bbb93`، `4bf66e9` و `5ffa503` در `ChatService` Workerهای Chat و Session Compaction را Track می‌کنند، Handleهای تمام‌شده را Reap می‌کنند و با Admission Gate بین Submit/Compaction و Shutdown ترتیب قطعی می‌سازند. `shutdown_workers` ابتدا Admission را می‌بندد، درخواست‌های زنده و Model Callهای Compaction را Cancel می‌کند و سپس همهٔ Workerهای پس‌زمینه را Join می‌کند؛ Helper بدون Handle رهاشده حذف شد.
- Commit `bac06de`، `51a0edc` و `94b4f75`: `Host::close` پیش از Runtime teardown Workerها را Drain می‌کند؛ رویداد terminal فقط پس از تکمیل Registry و Session cleanup منتشر می‌شود؛ تست Bootstrap پس از دریافت `request_failed` خالی‌بودن `chat.activity_snapshot.active` را الزام می‌کند.
- Commit `ae5abda` تست می‌کند Worker دارای `JoinHandle` قبل از بازگشت Join واقعاً خاتمه یافته است. Workflow نیز در Commitهای `b5fa77a` و `8d4a8df` از تکهٔ تکراری/ناقص قبلی پاک‌سازی شد و `chat.rs`، `cancel.rs` و تست Bootstrap به فهرست rustfmt ویندوز اضافه شدند.
- **وضعیت Crash:** نقص Lifecycle اصلاح شده، ولی Root-Cause نهایی فقط زمانی تأیید می‌شود که اجرای Bootstrap روی Windows پس از این اصلاح بدون `0xc0000005` تمام شود؛ اگر Crash باقی ماند، Dump و PDB/EXE ثبت‌شده برای تعیین Faulting Module/Stack بررسی می‌شوند.
- **وضعیت Self-Observation:** اصلاحات Cancellation/Cache و تست‌های Regression/Latency در سورس و Workflow باقی‌اند؛ اعداد p50/p95/p99 و نتیجهٔ واقعی تست هنوز باید از اجرای Windows دریافت شوند. BUG-044 تا تأیید همهٔ معیارها باز می‌ماند.
- این تغییرات مسیر جمع‌آوری شواهد و ایزوله‌سازی را آماده کرده‌اند؛ هنوز هیچ Dump/Stack Trace تازه‌ای در دست نیست و بنابراین Root-Cause خطای `0xc0000005` حل‌شده اعلام نمی‌شود.
- **وضعیت تأیید:** تست Rust، فرمت، Build و Workflow جدید در این محیط اجرا نشده‌اند؛ ابزارهای Rust موجود نیستند. CI و بررسی Artifact به ایجنت موازی واگذار شده است. BUG-044 باز می‌ماند تا اجرای واقعی تست‌ها، percentileهای ثبت‌شده، علت Crash و پذیرش Windows تأیید شوند.

**بازممیزی سورس و Windows CI پس از اصلاح Lifecycle — 2026-12-20، source baseline `00ec233be928`:**
- نقص Host wiring در commit `b92e8c8` اصلاح شده است: `Host::close()` اکنون پس از `shutdown_reflection()`، `chat.shutdown_workers()` را صدا می‌زند و سپس Runtime-owned stores را teardown می‌کند. API موجود Workerها را cancel و join می‌کند؛ بنابراین ادعای قدیمی «فراخوانی shutdown در Host وجود ندارد» برای HEAD فعلی نادرست است.
- Windows Installer `50584371917` روی revision `d9c1b41` شامل اصلاح lifecycle (`b92e8c8`) و fixtureهای fake-Gemini (`e6a0460`) بود. در Bootstrap isolation، تست‌های `cloud_route_is_not_used_under_local_only`، `full_turn_through_the_composition_root` و `host_brain_reads_reflection_mode_from_the_rust_settings_owner` پاس شدند؛ اما `turn_attachments_survive_a_restart` همچنان با `0xc0000005 (STATUS_ACCESS_VIOLATION)` خارج شد. این نشان می‌دهد worker drain به‌تنهایی Crash را رفع نکرده است.
- Artifact [17348284813](https://github.com/alizesta/Kira/actions/runs/50584371917/artifacts/17348284813) شامل logها و EXE/PDB همان build است؛ WER dump تولید نشده، بنابراین Faulting module/stack هنوز مشخص نیست. در اجرای پیشین `50583793504` نیز crash بعد از worker-drain رخ داده بود؛ هر دو اجرا شاهد تکرار post-fix هستند.
- Self-Observation مرحلهٔ run `50583793504` false-green بود: هر چهار فیلتر `running 0 tests` اجرا کردند و هیچ p50/p95/p99 تولید نشد. Commit `a690c50` مسیر کامل module را اصلاح کرد و `f502ade` guard افزود تا اجرای صفر/چند تست failure شود.
- Installer run `50584779301` روی `fcb43cbb` اکنون در حال اجراست و فیلتر اصلاح‌شده + fail-if-zero guard را دارد؛ در آخرین بررسی در مرحلهٔ desktop-control formatting/build/tests بود. این run هنوز measurement/Bootstrap نتیجه نداده است.
- برای مشخص‌شدن محل دقیق Crash، commit `7e548e3f` به `turn_attachments_survive_a_restart` stage marker در اطراف first/second Host start، close، Runtime shutdown، drop و attachment lookup اضافه کرده است. Installer run `50585050230` روی این commit هنوز pending و بدون Job شروع‌شده است.
- BUG-044 همچنان P0 می‌ماند تا stage markerها محل دقیق AV را مشخص کنند، crash در مسیر Host close/Runtime shutdown/Host drop/second startup اصلاح و با Windows Bootstrap دوباره تأیید شود، و Self-Observation واقعاً چهار تست را اجرا کرده و p50/p95/p99 ثبت کند. مالکیت قبلی محفوظ است.
### BUG-095 — Desktop Agent قابلیت عمومی ویندوز و نمایش Tool progress در Chat,**شدت: Major | اولویت: P1 | وضعیت: IMPLEMENTED / UNVERIFIED | اطمینان: بالا از wiring و سورس؛ اجرای Windows تأیید نشده**,,**Wiring اصلی از ابتدا وصل بود؛ مشکل، فقدان capability و شکاف UI بود**,- `rust/kira_host/src/bootstrap.rs` — `WorkspaceTools`، `RuntimeDiagnosticsTools`، `DesktopTools` و `McpToolFactory` به یک `CompositeToolFactory` داده می‌شوند و همان Factory از طریق `ChatService::set_tools` به Chat متصل است.,- `rust/kira_host/src/chat.rs` — ابزارها در هر Turn باز می‌شوند؛ `ToolSpec`ها به Gemini می‌رسند و `run_tool_loop` نتیجهٔ function callها را اجرا می‌کند.,- `rust/kira_host/src/chat_tools.rs` — تمام مسیرهای built-in از همان Capability Authorizer و ExecutionBroker استفاده می‌کنند.,- `rust/kira_host/src/kode.rs` و `bootstrap.rs` — ApprovalBoard چت از قبل به `coding.approve` متصل بود؛ این مسیر قطع نبود. ایراد UI، swallow کردن خطا و نمایش‌ندادن Toolهای Chat معمولی بود.,,**قابلیت‌های فعلی پس از اصلاح سورس**,- `rust/kira_desktop/src/capabilities.rs` — کاتالوگ از ۷ به ۱۲ قابلیت رسیده است: snapshot/click/key/drag/scroll/open_app/type به‌علاوهٔ `desktop.processes`، `desktop.windows`، `desktop.activate_window`، `desktop.close_window` و `desktop.close_process`.,- `rust/kira_desktop/src/controller.rs` — فهرست‌های Process و Window محدود به ۱۲۸ مورد هستند. هدف‌ها با شناسهٔ نسل‌دار برگردانده می‌شوند؛ بعد از مشاهدهٔ جدید، توکن قبلی نمی‌تواند به آیتم دیگری اشاره کند. عملیات بستن پس از موفقیت cache قبلی را باطل می‌کند.,- `rust/kira_desktop/src/backend.rs` — مدل Window به HWND، PID و creation time فرایند bind می‌شود تا reuse شدن PID/HWND باعث retarget نشود.,- `rust/kira_desktop/src/windows.rs` — Processها از Tool Help و فقط از interactive session فعلی فهرست می‌شوند؛ فقط PID، نام exe و creation time نگه داشته می‌شود، نه command line یا حافظه. Windowهای top-level با عنوان/visibility فهرست می‌شوند. قبل از Activate/Close، HWND/PID و creation time دوباره بررسی می‌شوند.,- Close از `WM_CLOSE` استفاده می‌کند، حداکثر ۵ ثانیه منتظر بسته‌شدن واقعی می‌ماند و فقط پس از تأیید ناپدیدشدن همان Window یا خروج همان Process موفقیت می‌دهد. هیچ `TerminateProcess`، `taskkill /F` یا PID دلخواهی از مدل اجرا نمی‌شود. Process بدون top-level window یا برنامه‌ای که به WM_CLOSE پاسخ ندهد، خطای قابل‌مشاهده می‌دهد؛ force-kill خودکار نداریم.,- در `rust/kira_desktop/src/capabilities.rs`، فهرست‌کردن Process/Window از نوع Read است؛ Activate از سیاست Control موجود پیروی می‌کند؛ Close Window و Close Process از نوع Elevated هستند و طبق `confirmation_reason` برای هر فراخوانی به تأیید صریح مالک نیاز دارند.,- `rust/kira_host/src/desktop.rs` ابزارهای جدید را به همان ToolFactory فعلی اضافه می‌کند؛ Runtime یا Event Bus جدیدی ساخته نشده است.,,**Chat Tool progress اصلاح‌شده**,- `rust/kira_host/src/chat.rs` رویدادهای `tool_call/tool_result/tool_error/approval` را با Chat request id منتشر می‌کند.,- `ui/src/chat/tool-progress.js` و `ChatWorkspace.jsx` برای Chat عادی وضعیت ابزار را مستقل از Kode anchor نگه می‌دارند و در UI نشان می‌دهند؛ رویدادها با request id هم‌بسته می‌شوند.,- خطای `coding.approve` دیگر بی‌صدا بلعیده نمی‌شود. خطا به کاربر نشان داده می‌شود و همان Chat request از مسیر `chat.cancel_request` متوقف می‌شود.,- `ui/src/styles.css` نمایش progress را اضافه می‌کند؛ `ui/src/chat/tool-progress.test.js` تست‌های state helper را دارد.,,**اثر باقیمانده / محدودیت**,- Kode همچنان فقط Child Processهایی را مدیریت می‌کند که خودش در Workspace اجرا کرده است؛ آن را با Process Manager دسکتاپ یکی نکردیم.,- Desktop Tools طبق wiring فعلی فقط برای Character `kira` و Backend ویندوز عرضه می‌شود.,- بستن Processهایی که هیچ top-level window قابل‌بستن ندارند، عمداً fail می‌شود؛ اجرای tray-only appها باید روی Windows واقعی بررسی شود. اگر برنامه به WM_CLOSE پاسخ ندهد یا Save dialog باز کند، بعد از deadline خطا می‌گیریم و Process را force-kill نمی‌کنیم.,- هنوز Build/Test واقعی Rust روی Windows و رفتار زندهٔ WM_CLOSE/WaitForSingleObject اجرا نشده است؛ بنابراین این Bug از نظر کدنویسی پیاده‌سازی شده ولی فعلاً قابل‌بستن نیست.,,**پذیرش و verification باقی‌مانده**,1. اجرای `cargo test -p kira-desktop` و تست‌های مرتبط `kira-host` روی Windows؛ این تست‌ها در این مرحله اجرا نشده‌اند.,2. اجرای زندهٔ فهرست Process/Window و بررسی PID reuse، Activate، close یک Window، close یک Process، برنامهٔ بدون Window، Save prompt و timeout.,3. تأیید از UI که Chat عادی وضعیت Tool، انتظار Approval، success/error و لغو را نشان می‌دهد؛ تست‌های JS اضافه شده‌اند اما اجرا نشده‌اند.,4. تنها پس از این verification، وضعیت Bug به resolved و Tracker به completed تغییر کند.,,#### ادغام در BUG-095: Desktop Agent, unified app discovery, launch and colloquial/executable alias resolution (شناسهٔ قبلی BUG-099),,**Severity: Major | Priority: P1 | Status: UNIFIED TOOL + DETERMINISTIC CHAT DISPATCH IMPLEMENTED / UNVERIFIED — GPT-6, 2026-12-18 | Confidence: Confirmed from production source and owner reproduction**,,**Affected paths**,- `rust/kira_desktop/src/controller.rs` — unified `Controller::open_app` performs discovery, exact/partial matching and launch; the legacy allowlist is fallback-only.,- `rust/kira_desktop/src/capabilities.rs` — the model receives one free-form `desktop.open_app(app)` capability with `Elevated` permission.,- `rust/kira_desktop/src/backend.rs` and `windows.rs` — trusted Start Menu discovery and shortcut-bound launch.,- `rust/kira_host/src/desktop.rs` — exposes one `desktop_open_app` tool and guides model use/verification.,- `rust/kira_capability/src/authorize.rs` and `rust/kira_harness_core/src/lib.rs` — ordinary Control currently does not require explicit approval when the session is untainted.,,**Root cause**,The Desktop Agent had two disjoint model-facing paths: a fixed-list `desktop_open_app` and separate discovery/launch tools. The model repeatedly selected the legacy fixed-list tool and never initiated the newer discovery sequence, so it refused applications such as Steam. The tools existed in source but the model-facing contract encouraged the obsolete path.,,**Impact**,Kira cannot independently use the user's installed Windows applications. A user asking for an application by its ordinary name receives an allowlist refusal instead of discovery, a scoped approval request and a verified launch attempt. The current Control policy also means ordinary desktop mutations can proceed without an explicit owner confirmation.,,**Required repair**,1. Add bounded, read-only Windows application discovery from trusted OS sources. The first implementation scans user and all-users Start Menu shortcuts; extend it with validated registered-app sources so apps without shortcuts are covered. Do not expose arbitrary command lines, arguments, environment, registry data or file contents to the model.,2. Present one model-facing `desktop_open_app(app)` operation. Internally resolve the ordinary app name against bounded trusted discovery results, prefer an exact match, reject ambiguity, and revalidate the resolved target inside the Windows backend. Never pass model/user text to a shell or command line.,3. Keep discovery read-only. Treat launching an application as an externally visible OS side effect and require an explicit, per-action owner approval with a clear app identity before launch. Denial, timeout and missing approval must fail closed. Do not silently lower permission or reuse a broad session grant.,4. Wire the unified operation into the existing DesktopTools → Authorizer → ExecutionBroker → Chat tool loop. The model sees only `desktop_open_app`; discovery and target resolution stay internal. After approval and launch, verify via fresh process/window observations.,5. Add deterministic fake-backend tests for bounded results, opaque/stale IDs, ambiguity, approval/denial and launch verification; add Windows-specific tests for Start Menu and registered-app discovery, shortcut target validation, cancellation and launch. Keep the existing fixed fast-path phrases separate; do not hardcode individual applications.,6. End-to-end acceptance: with no app name or tool instruction in system prompts, a natural request to open an installed app such as Steam causes Kira to discover it, ask explicit approval naming the resolved app, launch only after approval, and verify the resulting process/window. Unknown or ambiguous apps must be reported accurately without guessing.,,**Security boundary**,No arbitrary shell/PowerShell/cmd execution, no model-supplied executable path or arguments, no elevation, no automatic force-kill, and no launch before explicit approval. Preserve existing kill switch, cancellation, bounded enumeration and current-session boundaries.,,**Source implementation — GPT-6, 2026-12-18**,- Added `desktop.discover_apps` with optional natural-language name query. Windows scans user and all-users Start Menu folders, bounded to 4,096 entries and depth 6; the model receives at most 128 sanitized names and generation-scoped opaque IDs. Query filtering happens before the 128-result cap, so a named app is not lost behind alphabetical truncation.,- Duplicate display names are preserved as separate targets so Kira can ask the user to disambiguate. The model never receives executable paths or shortcut locators.,- Added the model-facing discovery and launch operations, then unified them behind a single `desktop_open_app(app)` tool after reproducing the model's repeated selection of the legacy allowlist tool. The unified Controller now discovers internally, prefers exact display-name matches, rejects ambiguous matches, and invokes only the trusted backend launcher. The Windows backend re-canonicalizes the shortcut and verifies it remains inside a trusted Start Menu root before calling `ShellExecuteW`. No shell command, PowerShell, arbitrary executable path, or model-controlled arguments are used.,- Every desktop mutation is `Elevated`, including click/type/key/drag/scroll/window activation and the unified app launcher. The existing Authorizer/ExecutionBroker/Chat approval flow obtains explicit owner approval before discovery/launch; the approval summary includes the requested app name. The separate discovery/launch capabilities are no longer exposed to the model.,- Added Desktop fake-backend coverage for query filtering, duplicate names, opaque/stale IDs, mismatched names and kill-switch behavior; added Host tests for approval prompt identity, approval and denial, plus model guidance requiring discovery → disambiguation → approval → launch → fresh process/window verification.,- Changed: `rust/kira_desktop/{Cargo.toml,src/backend.rs,src/controller.rs,src/windows.rs,src/fake.rs,src/capabilities.rs,tests/desktop.rs}`, `rust/kira_host/src/desktop.rs`.,- **UNVERIFIED:** no Rust build or tests were run under the repository's GitHub-only policy; Windows-only ShellExecute/shortcut discovery and real approval UI have not been executed. Host tests now exercise the single `desktop_open_app(app)` call for approval and denial, but have not been run.,- Follow-up from Windows owner reproduction, GPT-6, 2026-12-18: the chat approval callback was reached, but Tauri rejected `plugin:dialog|confirm` because `ui/src-tauri/capabilities/main-window.json` granted `dialog:allow-open` and `dialog:allow-save` but omitted `dialog:allow-confirm`. Added only `dialog:allow-confirm` to the `main` window capability. The `companion` window permissions are unchanged; no shell/process permissions were added. Changed: `ui/src-tauri/capabilities/main-window.json`. Commit: `614cb51`. **UNVERIFIED:** no Tauri build or Windows approval/Steam launch test executed under AGENTS.md; owner must rebuild and verify that the prompt is shown, denial blocks launch, and approval proceeds to fresh process/window verification.,- Follow-up from owner reproduction, GPT-6, 2026-12-18: a second request such as “try again” could be answered by Gemini without any current-turn tool call; the model then invented an ACL explanation from prior conversation instead of retrying. The local fast-path table only covered a few fixed app names and did not resolve a retry against the immediately preceding user launch request. Added bounded single-step app-name parsing (including Persian “استیم رو باز کن” and English “open Steam”), plus history-aware retry that repeats only the immediately preceding user app-launch request. Chat filters the parsed action against the active ToolPort, so non-Kira characters cannot gain Desktop access. Desktop system guidance now requires current-turn tool evidence before claiming an attempt or attributing an ACL failure. The explicit Elevated owner-approval path remains mandatory. Changed: `rust/kira_chat/src/fastpath.rs`, `rust/kira_host/src/chat.rs`, `rust/kira_host/src/desktop.rs`. Commits: `3426cbe`, `fcaa506`, `ad370b9`, `d5e5d7d`, `f7e009e`.,- The owner also reported the approval popup looked like a warning even though approval correctly allowed Steam to open. The current DesktopTools path also offers a second, optional `STANDING_ACCESS_PROMPT` after an approved action; this is not the launch approval, but a separate request to suppress future per-action prompts for all mouse/keyboard desktop actions until Kira restarts or the kill switch is tripped. It must stay visually distinct and require its own affirmative Boolean result. Updated the native dialog adapter so ordinary per-action approval uses `kind: "info"`, while messages identifying `Standing access:` / `دسترسی دائمی:` retain `kind: "warning"`. Added native-platform tests for the normal approval's info style and the standing-access warning plus explicit denial. This does not auto-approve either prompt. Changed: `ui/src/platform/native-platform.js`, `ui/src/platform/native-platform.test.js`. Commits: `e8827cc`, `63567ad`, `60097ab`.,- **UNVERIFIED:** the new fast-path/history regressions, Tauri build and Windows runtime have not been run under AGENTS.md. Owner must confirm one prompt per attempt, denial prevents launch, approval opens Steam, and the returned message reflects only the actual tool result.,,**Remaining coverage gap**,- The current discovery source is Start Menu `.lnk` only. Microsoft Store/UWP apps, portable executables, and registered applications without a Start Menu shortcut are not yet guaranteed to appear. Add and verify additional trusted registration sources before calling the “any installed app” acceptance complete.,- Windows acceptance still required: discover Steam by query on the target machine; verify the owner prompt says `Steam`; deny and confirm no launch; approve and verify Steam appears in fresh process/window observations; repeat with duplicate names and stale target IDs.,,#### ادغام در BUG-095: Desktop Agent, unified app discovery, launch and colloquial/executable alias resolution (شناسهٔ قبلی BUG-105),,**Severity: Medium | Priority: P2 | Status: SOURCE REPAIR COMMITTED — FINAL WINDOWS CI / OWNER RUNTIME ACCEPTANCE PENDING — GPT-6, 2026-12-20 | Confidence: High (launcher contract, Fast Path dispatch and Runtime Memory path inspected; changes committed)**,,**Affected paths**,- `rust/kira_desktop/src/controller.rs` and `rust/kira_desktop/tests/desktop.rs` — safe executable-alias normalization and fixed legacy launcher fallback.,- `rust/kira_host/src/chat.rs` — Fast Path miss handoff, Gemini tool loop, Memory alias lookup/learning and regressions.,- `rust/kira_host/src/bootstrap.rs` — attach the existing Runtime-owned Memory handle to Chat.,- `rust/kira_host/src/desktop.rs` — model-facing ordinary-display-name guidance and approval contract.,- `rust/kira_desktop/src/windows.rs` — trusted Start Menu discovery and Paint launcher mapping (no arbitrary executable path is introduced).,,**Root cause**,- The Windows discovery path returns trusted Start Menu shortcut display names and the launcher compares the supplied `app` against those names. It does not itself understand Persian labels or all executable aliases.,- The safe legacy launcher knows the internal token `paint` and maps it to `mspaint.exe`, but previously did not normalize `mspaint` / `mspaint.exe` to `paint`; similarly for `notepad.exe` and `calc.exe`.,- Fast Path could extract a non-English app label such as `پینت` and send it unchanged to `desktop_open_app`. A trusted-discovery miss then became the final reply; Gemini did not get the original request to infer that “پینت” meant Paint.,- When Gemini handled a phrase that Fast Path could not parse, successful tool execution was not retained as a reusable alias in persistent character Memory.,,**Impact**,A user can clearly identify an app in natural language while the Windows launcher cannot match the raw string to an installed display name. The failure can also lead Kira to request an internal executable name from the user, even though the user’s intent was already clear.,,**Implemented repair**,1. A small explicit safe alias table now maps `mspaint` / `mspaint.exe` → `paint`, `notepad.exe` → `notepad`, and `calc` / `calc.exe` → `calculator`. It does not accept paths or commands and does not expand the allowlist.,2. An unknown non-English Fast Path app label is not passed raw to the OS. Kira gives Gemini the original request and conversation context and instructs it to identify the ordinary installed display name, then invoke the same `desktop_open_app` ToolPort. An ASCII Fast Path miss falls back only for the exact trusted-discovery “no match” result; owner denial, ambiguity, cancellation and real launch errors are not replayed.,3. Chat reuses the one Runtime-owned, character-scoped `MemoryHandle` already used by Kira; no parallel store or runtime is introduced. After exactly one successful `desktop_open_app` call, Kira saves the safe parsed alias and the exact natural-language request as Memory notes. It checks for an exact normalized alias before Fast Path parsing on later turns; a unique saved mapping becomes the canonical app display name and uses Fast Path without another Gemini round. Conflicting aliases, invalid strings and failed launches are not learned. A read-only process/window verification after the one launch does not suppress learning; repeated app-launch tool calls do.,4. The Elevated owner-approval boundary, trusted Start Menu shortcut validation, ambiguity refusal, kill/cancellation rules and fresh process/window verification remain in place.,,**Commits**,- [`450756b4`](https://github.com/alizesta/Kira/commit/450756b4ccac62f8fec84b1c2e366a6a7967b735) — Gemini fallback, safe executable aliases and Runtime Memory integration.,- [`b14e624b`](https://github.com/alizesta/Kira/commit/b14e624bba7c117d441d21adb46afd40cff6b558) — allow read-only post-launch verification while still requiring one successful app launch.,- [`da8c6ce`](https://github.com/alizesta/Kira/commit/da8c6ce384f31b40cb0f662e1145e74b820a7577) — persist and recall exact natural-language app requests even when the static Fast Path parser does not recognize the phrase.,,**Verification evidence**,- Latest [Desktop Pointer Regression run 50543068065](https://github.com/alizesta/Kira/actions/runs/50543068065), commit `da8c6ce`: **success**. All steps passed, including desktop unit tests, Settings schema/migration, Host desktop check, spoken Fast Path regression, UIA activation/focus-safe typing and raw-input/pointer regressions.,- [Windows Desktop Installer run 50542639985](https://github.com/alizesta/Kira/actions/runs/50542639985), parent commit `5d0869c`: completed its desktop formatting/build/test step successfully, including `cargo check -p kira-desktop -p kira-host`, focused spoken Fast Path and desktop activation/raw regressions. The full product suite and installer stages were still in progress at the time of this update.,- Latest-head [Windows Desktop Installer run 50543068130](https://github.com/alizesta/Kira/actions/runs/50543068130), commit `da8c6ce`: queued; final-head Windows compilation/full Host test result is not yet available.,- **Not yet verified:** launch of Paint in the owner’s installed Windows app and the second-request no-Gemini behavior.,,**Remaining acceptance**,1. On the installed Windows Kira build, issue a Persian/colloquial Paint request once; confirm Gemini identifies Paint, the normal owner-approval dialog appears, Paint launches and fresh process/window observation confirms the target.,2. Confirm the learned alias and exact natural-language request are stored in Kira’s existing character Memory.,3. Repeat the exact natural-language request; confirm the saved alias resolves before Gemini and runs through Fast Path without an additional model round.,4. Confirm denied, ambiguous and failed launches do not create a Memory mapping. Keep this finding active until latest-head Windows CI and owner runtime acceptance are complete.,,,**Latest Windows CI — 2026-12-19 (run 50543068130, commit da8c6ce3)**,- Desktop Pointer Regression run `50543068065` passed all desktop/settings/Host check/spoken Fast Path/UIA/raw-input steps.,- The Windows Installer workflow reached the Host library tests. One test failed because `desktop_guidance_requires_discovery_approval_and_post_launch_verification` still expects the obsolete text `ordinary display name` at `rust/kira_host/src/desktop.rs:592`.,- After reporting that assertion failure, the Host test process exited with `0xc0000005 (STATUS_ACCESS_VIOLATION)`. Fix the stale assertion first and rerun the Host library suite; investigate the access violation separately if it reproduces without the assertion failure.,- This is the current Desktop Agent CI blocker and supersedes older historical schema-fixture issue (no longer the latest CI blocker)/schema-fixture references for this run.


**ممیزی مجدد Production wiring — source 8159352ad964: اتصال chat.attach_memory(memory.clone())? در commit b0cc0e5 به Bootstrap برگشته است؛ بنابراین فرض قبلی مبنی بر قطع بودن Memory دیگر وضعیت سورس فعلی نیست. تست Desktop Pointer Regression شماره 50583163055 روی همین revision سبز شد؛ مسیر Voice/Chat باید با Host build سبز و پذیرش alias learning بررسی شود.
- Windows discovery فعلی همچنان Start Menu shortcutهای .lnk را منبع اصلی دارد؛ پوشش UWP/registered/portable apps تضمین نشده است.
- Memory alias learning باید ثابت کند فقط پس از یک launch موفق و approved ذخیره می‌شود؛ Denial، ambiguity، cancel و failure نباید learn یا retry ایجاد کنند.
- گزارش مالک درباره شکست desktop_click هنوز Root Cause ندارد؛ تا ثبت متن خطا/trace، آن را به takeover، approval یا backend خاصی نسبت ندهید.
- process/window post-launch verification باید fresh و به همان app identity bind باشد؛ click و launch نباید صرفاً از روی ارسال input موفق اعلام شوند.
### BUG-096 — Chat session compaction is registered outside the canonical IPC v1 contract
**Severity: Major | Priority: P2 | Status: [a] OWNER HOLD — SOURCE + LINUX/WINDOWS CI VERIFIED; INSTALLED-APP ACCEPTANCE ONLY — GPT-6, 2026-12-20 | Confidence: Confirmed by source and Linux/Windows CI**

**Affected paths**
- `rust/kira_host/src/chat.rs` — `ChatService::register` registers `chat.compact_session`.
- `ui/src/chat/ChatWorkspace.jsx` — `/compact` invokes `chat.compact_session` with `session_id`, `character_id` and `conversation_id`.
- `rust/kira_ipc/src/dispatch.rs` — `Dispatcher::register` rejects every handler absent from the canonical registry.
- `kira/ui_bridge/ui-bridge-v1.schema.json` — canonical command/event contract.
- `ui/src/bridge/contracts.ts` — generated TypeScript contract.

**Root cause**
The production Host registers `chat.compact_session`, but the canonical `x-kira-commands` omitted it. `Dispatcher::register` therefore returns the exact startup error `chat.compact_session is not in the v1 contract`; bootstrap fails before the desktop host can start. The same feature publishes `session_compaction_started`, `session_compacted` and `session_compaction_failed`, which were also absent from the canonical event list.

**Historical impact before repair**
The missing command caused bootstrap to reject `chat.compact_session` before desktop startup. This source defect is fixed; no settings reset is required.

**Source repair**
- Added the bounded, closed payload contract for `chat.compact_session` with required `session_id`, `character_id` and `conversation_id`.
- Added the three emitted compaction events to the canonical v1 event list.
- Regenerated `ui/src/bridge/contracts.ts`.
- Added Rust schema regression coverage for command presence, event presence, valid payload, missing required scope and rejected extra fields.
- Added UI parity regression coverage for the command payload and event union.

**Verification evidence**
- IPC Dispatch Verification Run `50553397908`: Linux IPC/dispatch regression, manual-compaction Host integration test and generated UI `contracts:check` passed.
- The same run's Windows steps passed IPC/dispatch regressions, real Event Viewer query and manual-compaction Host integration test. The ASR release build also passed.
- The integration regression `manual_compaction_emits_scoped_terminal_event_and_keeps_transcript` proves that `chat.compact_session` is accepted, emits correctly scoped started + terminal events, appends a tagged checkpoint, and preserves the original transcript.
- The workflow's later Tauri Host dispatch-pool test failed separately because `ui/src-tauri/Cargo.lock` needs an update under `--locked`; this did not fail the BUG-096 tests.

**Remaining acceptance — Windows owner only**
1. Start the Kira build produced from a fully green current Host/IPC workflow and invoke `/compact` from the UI.
2. Confirm busy/start and terminal success/failure states are scoped to that session and the UI never remains busy.
3. Restart Kira and confirm the tagged checkpoint persists without rewriting the original transcript.
**CI status:** IPC Dispatch run `50583163010` passed both Linux dispatcher regressions and Windows Tauri Host dispatch-pool/Event Viewer checks. The old `--locked` manifest drift is corrected; Windows locked-dependency reproducibility passed in run `50584060631`. No active source or CI task remains for BUG-096.

**وضعیت نهایی CI — 2026-12-20:**
- `50553397908`: Linux IPC/compaction + UI contracts, Windows Event Viewer + manual compaction integration all passed.
- `50583163010`: Linux dispatcher job and Windows Tauri Host dispatch metadata/dispatch-pool job both completed with Success.
- `50584060631`: Windows locked-dependency reproducibility, Emotion/App persistence-port consumers, Host SQLite adapter, recovery and legacy sidecar migration/restart all passed. OPT-082 is complete.
- تنها مورد باقی‌مانده اجرای `/compact` در UI نصب‌شده و بررسی state/checkpoint پس از Restart است؛ این پذیرش فقط در `LOCAL_TESTER.md` قرار دارد و دیگر در صف فعال `PROJECT_TRACKER.md` تکرار نمی‌شود.
### BUG-094 — Google/Gemini Credential Vault، Migration و Backup/Restore چند Slot
**شدت: Major | اولویت: P1 | وضعیت: [a] Owner hold — منطق Slot-aware پیاده‌سازی شده؛ پذیرش پروفایل Windows مالک باقی است.**

**Affected paths**
- Settings/Host Credential Vault و Windows Credential Manager؛ Google key slot lifecycle و migration journal.
- Backup/Restore فیلتر Google در App؛ import سازگار با aliasهای قدیمی و keyset جدید.

**وضعیت سورس و شواهد**
- Google API keyها به Slotهای مستقل و ordered تبدیل شده‌اند؛ Slot غیرفعال حفظ می‌شود و هنگام failover از آن استفاده نمی‌شود.
- Backup جدید keyset مرتب و وضعیت enabled/disabled را نگه می‌دارد؛ Import قالب‌های legacy `google_api_key` و `providers.google.api_key` را به keyset ارتقا می‌دهد.
- Restore پیش از side effect شناسه‌ها را validate می‌کند، write/deleteها را read-back verify می‌کند، Slotهای کهنه و target legacy را retire می‌کند و در failure تراکنش Vault را rollback می‌کند.
- Secret Lifecycle run `50550684318` تمام ۱۴ مرحله را روی Windows گذراند. در run `50582253252`، Core SecretLease، Settings ownership transfer، Live transport lifecycle، consent revocation و IPC move سبز شدند؛ مرحله Host آن پیش از اصلاحات `878ce81` شکست خورد و دیگر شاهد وضعیت source فعلی نیست. اجرای تازه Secret Lifecycle `50583141207` پس از اصلاحات کامل شد و Success گرفت؛ پس از اصلاحات Host/Live، تست‌های credential ownership و slot-aware Backup/Restore عبور کردند. فقط پذیرش روی پروفایل واقعی Windows مالک در Local Tester باقی است. بنابراین منطق پایین‌دستی را با وضعیت Build Host یکی نکنید.
- این پرونده همچنین پذیرش SEC-003 (قرارداد Credential Manager، Migration و Rollback روی پروفایل مالک) را جذب می‌کند تا دو چک‌لیست تکراری نشوند.

**پذیرش مالک باقی‌مانده**
- Migration و نیاز به re-entry برای Credentialهای DPAPI غیرقابل‌خواندن.
- افزودن/ویرایش/حذف/فعال‌سازی/غیرفعال‌سازی چند Slot و حفظ ترتیب.
- Quota failover به Slot بعدی.
- Backup/Restore کامل، بازگشت تراکنش و قطع/شکست Migration بدون حذف زودهنگام کلید قدیمی.

**بستن:** پس از عبور Build gate یعنی BUG-107، اجرای همهٔ سناریوها روی پروفایل واقعی Windows و ثبت شواهد در LOCAL_TESTER. تا آن زمان این مورد صرفاً Owner Hold است.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.
### BUG-100 — Chat UI hides safe provider diagnostics for `bad_request`
**Severity: Medium | Priority: P2 | Status: SOURCE FIX + PROVIDER CI VERIFIED (LINUX/WINDOWS) — WINDOWS RUNTIME CORRELATION PENDING — GPT-6, 2026-12-20 | Confidence: High**

**Affected paths**
- `rust/kira_providers/src/common.rs` — maps provider HTTP 400–499 responses (except separately handled auth, 404, 408/504 and 429) to `bad_request`; `map_status_with_detail` retains only HTTP status and allowlisted Google status/reason tokens.
- `rust/kira_host/src/chat.rs` — emits that sanitized provider message in the `request_failed.detail` field.
- `ui/src/chat/ChatWorkspace.jsx` — only appends the HTTP diagnostic when the error code exists in the local `known` map. `bad_request` is absent, so the UI falls back to the generic “response stopped” code and drops the available diagnostic.

**Root cause**
The UI's terminal error formatter conditionally appends `event.payload.detail` only in the `known[code]` branch. For the generic `bad_request` code, that branch is false; the fallback text does not include `detail`. As a result, an HTTP 400 such as Google's `INVALID_ARGUMENT` is displayed only as `bad_request`, even though the Host received a safe status/reason token.

**Impact**
The user cannot distinguish malformed/unsupported request parameters from other provider-side 4xx refusals using the visible error. Additional Google API keys do not fix a malformed request body; this display issue also prevents the user from seeing evidence needed to identify the actual rejected parameter. This finding does not establish that every observed `bad_request` was HTTP 400; the correlated request trace is still needed for each occurrence.

**Source repair — GPT-6, 2026-12-18**
- Added `ui/src/chat/request-error.js` to render only a bounded diagnostic matching `HTTP <status>` plus up to two uppercase provider status/reason tokens. Arbitrary detail text, response bodies, URLs and credential-like values are not copied.
- Added a bilingual `bad_request` explanation in `ChatWorkspace.jsx` and routed every terminal request error through the safe formatter, so known and unknown error codes retain eligible HTTP diagnostics.
- Added four focused UI tests covering Google-style `HTTP 400, INVALID_ARGUMENT`, known quota errors, rejection of credential-like/free-text suffixes, and omission of non-HTTP details.
- Extended `map_status_with_detail` to expose strictly allowlisted field paths from `contents`, `generationConfig`, `safetySettings`, `cachedContent` and `tools`, while rejecting unknown and secret-bearing paths.
- Gemini SSE events containing a structured `error` object now use the same bounded provider-status sanitizer as HTTP failures; HTTP-200 SSE quota/server errors retain correct retryability without exposing provider free text.
- Gemini function-call parts now require a non-empty bounded function name and object-shaped arguments; malformed provider calls fail as `bad_response` before reaching tool execution.
- Added regression coverage for malformed function calls, structured SSE provider errors and safe request field-path extraction.
- Extracted the SSE parser into a reader-backed function so the actual event-to-turn path can be tested without a live provider. Regression tests now cover complete STOP, EOF after partial output, MAX_TOKENS, CONTINUATION, HTTP-200 structured quota errors, malformed error events and cancellation after partial output.
- Fixed a second quota path: HTTP-200 SSE quota events now advance to the next configured Google key only when no text has been emitted and the request has not been cancelled. Once any user-visible text exists, the adapter returns the error without replaying the turn or duplicating output/tool effects. Added explicit policy tests for all retry boundaries.

**Verification**
- UI Checks run `50474370854` at `1685c940` passed contracts, TypeScript/JavaScript typecheck, all 188 UI tests and production build; this covers the safe error formatter regression tests.
- Gemini Provider Reliability run `50551557227` on commit `bea441917104daf149b1c28458995edd3d88fa3f`: complete `kira-providers` + `kira-chat` test command passed on both `ubuntu-latest` and `windows-latest`; this includes schema normalization, finish-reason, malformed-call, SSE error and provider diagnostic regressions.
- Latest Gemini Provider Reliability run [50552205182](https://github.com/alizesta/Kira/actions/runs/50552205182) on commit `96bf455`: `cargo test --manifest-path rust/Cargo.toml --locked -p kira-providers -p kira-chat -- --test-threads=1` passed on both `ubuntu-latest` and `windows-latest`; each platform reported 150 passed, 0 failed. This includes the new end-to-end SSE reader, cancellation, truncation, malformed-event and quota-retry-boundary tests.
- Still needed: reproduce the owner's actual provider `bad_request` on the installed Windows app, correlate request ID and confirm only safe HTTP/SSE status, reason and field-path diagnostics appear. CI does not replace installed-app runtime correlation.

**Required repair and acceptance**
1. Add a clear Persian/English explanation for `bad_request`.
2. Surface only a strictly allowlisted diagnostic token of the form `HTTP <status>[, <API_STATUS>][, <REASON>]` for any request error, independent of whether its code has a friendly translation.
3. Never display raw response bodies, URLs, keys, prompts or unvalidated provider text as diagnostics.
4. Add UI unit tests proving that `HTTP 400, INVALID_ARGUMENT` is shown for `bad_request`, non-HTTP/free-text details are not leaked, and existing known error messages remain intact.
5. After the UI fix, capture the correlated `request_failed` payload / request trace from the user's next reproduction to diagnose the underlying provider rejection. Do not claim the provider request itself is fixed by this UI-only repair.

#### ادغام در BUG-100: Gemini request-schema validation, SSE completion semantics and safe provider diagnostics (شناسهٔ قبلی BUG-101)

**Severity: Major | Priority: P1 | Status: SOURCE + LINUX/WINDOWS PROVIDER CI VERIFIED — INSTALLED-WINDOWS RUNTIME CORRELATION PENDING — GPT-6, 2026-12-20 | Confidence: Confirmed by source path; correlation to the supplied 22:06 conversation still requires its request trace**

**Affected paths**
- `rust/kira_providers/src/gemini.rs::read_stream`
- `rust/kira_providers/src/common.rs::for_each_line`
- `rust/kira_chat/src/gateway.rs::Gateway::drive`
- `rust/kira_host/src/chat.rs::ChatService::run`
- `ui/src/chat/ChatWorkspace.jsx`

**Root cause**
- Gemini's native SSE adapter parses text and tool calls but never reads `candidates[0].finishReason`.
- `for_each_line` returns `Ok(())` when its reader channel disconnects at EOF. A transport that ends before Gemini's final candidate event is therefore indistinguishable from a complete stream at this layer.
- `GeminiProvider::read_stream` unconditionally returns `Ok(TurnOutput)` after that EOF.
- `Gateway::drive` maps any provider `Ok(TurnOutput)` to `TurnOutcome::Completed`; Host consequently persists the partial text as an ordinary assistant reply and emits `request_completed`.

**Impact**
A provider stream can end mid-sentence and still be saved and shown as a successful completed answer. Multiple Google API keys do not solve this; the failure is response termination validation, not credential selection. A model's valid `STOP` may still intentionally end a semantically awkward sentence, so the request-specific trace is needed to distinguish natural model termination from transport truncation.

**Source repair — GPT-6, 2026-12-18**
- `gemini.rs::read_stream` now records the candidate `finishReason`; only `STOP` is accepted as a natural completion.
- `MAX_TOKENS` becomes `response_truncated`; `CONTINUATION` becomes `response_incomplete` until continuation-token resume is implemented; EOF without a terminal reason becomes retryable `stream_incomplete`; safety/policy and unknown reasons are explicit non-success outcomes.
- Cancellation is handled separately and still returns the partial turn as cancelled.
- The gateway's existing no-replay-after-partial-output policy is unchanged.
- `ChatWorkspace.jsx` shows explicit Persian/English messages for truncated, continuation-required and prematurely closed streams.
- Added five focused Rust unit tests for STOP, MAX_TOKENS, CONTINUATION, missing finish reason, and safety/unknown reasons.

**Verification after source repair**
- Provider and gateway Rust tests/build passed on Linux and Windows in Gemini Provider Reliability run `50551557227` (commit `bea4419`), including the finish-reason and stream parser regressions.
- **Still pending:** correlate the owner's 22:06 request trace and verify actual installed-Kira truncation and cancellation behavior on Windows.
- The prior failed updater attempt means the installed `kira-desktop.exe` may still be an older revision; stop any process holding the executable before rebuilding.
- The 22:06 transcript has no request ID, so it is not yet known whether that specific generation ended with `STOP`, `MAX_TOKENS`, or a premature EOF.

**Required repair**
1. Track the final candidate's `finishReason` from Gemini SSE events.
2. Treat `STOP` as a natural terminal success.
3. Treat `MAX_TOKENS` as an explicit truncated response, not a successful complete turn.
4. Treat `CONTINUATION` as incomplete unless the adapter actually consumes and follows the returned continuation token; never silently discard it.
5. Treat EOF without any terminal finish reason as an incomplete/broken stream. Respect cancellation separately; cancellation must not be mislabeled as a provider failure.
6. Treat safety, recitation, malformed-call and unknown terminal reasons as explicit non-success outcomes with safe, bounded error codes.
7. Preserve the gateway's no-replay-after-partial-output rule; do not switch keys/models after emitting text because that could duplicate output or tool effects.
8. Add Rust tests for STOP, MAX_TOKENS, CONTINUATION, safety/unknown reasons, missing finish reason, and cancellation; add bilingual UI messages for incomplete/truncated responses.

**Verification**
- Source-path defect confirmed by inspection on `new-main`.
- Gemini Provider Reliability run [50552205182](https://github.com/alizesta/Kira/actions/runs/50552205182) passed the provider and gateway suites on Windows and Linux (150 passed, 0 failed per platform). **Installed-app runtime correlation remains pending:** the supplied 22:06 transcript has no request ID, so its exact terminal reason is still unknown.
- This is distinct from BUG-031, which concerns Tauri stream-event channel delivery/polling; do not modify the other agent's claimed BUG-031 work.

#### ادغام در BUG-100: Gemini request-schema validation, SSE completion semantics and safe provider diagnostics (شناسهٔ قبلی BUG-102)

**Severity: Major | Priority: P1 | Status: SCHEMA FIX + LINUX/WINDOWS PROVIDER CI VERIFIED — INSTALLED-KIRA REQUEST CORRELATION PENDING — GPT-6, 2026-12-20 | Confidence: High (production wiring and documented schema contract confirmed; exact request correlation remains pending)**

**Affected paths**
- `rust/kira_host/src/bootstrap.rs` — registers `KodeAgentTools` in the production `CompositeToolFactory` for Kira chat.
- `rust/kira_host/src/chat_tools.rs::KodeAgentToolPort::specs` — declares the `kode_agent_run` parameter schema with `minLength`, `maxLength` and `additionalProperties`.
- `rust/kira_providers/src/gemini.rs::GeminiProvider::stream_turn` — sends every exposed tool schema as Gemini `FunctionDeclaration.parameters`.
- `rust/kira_providers/src/common.rs::map_status_with_detail` — retains a safe field path from Google `fieldViolations` for diagnosable HTTP 400 responses without exposing raw provider messages.
- `rust/kira_host/src/chat.rs` / `rust/kira_chat/src/gateway.rs` — open the composite tool surface for the chat turn and forward its specifications to the provider.

**Root cause**
The production Kira tool set includes `kode_agent_run` on ordinary chat turns, not only coding requests. Its schema contains `minLength`, `maxLength` and `additionalProperties`. Google's Gemini Function Calling `parameters` schema supports a restricted OpenAPI subset; those three keywords are not supported. The Gemini adapter originally forwarded tool schemas unchanged. A single unsupported function schema could therefore cause Google to reject the entire generation request with `400 INVALID_ARGUMENT`, before considering the user's prompt or executing a tool. This explains why ordinary questions and unrelated actions can fail together, not just Steam.

**Impact**
Gemini-backed Kira turns advertising the tool set could fail at request validation. This is a provider request-contract defect, not a Steam-specific launcher failure, quota exhaustion, or a need for more API keys. The supplied error is consistent with this mismatch; the request ID/trace is still needed to correlate the exact runtime occurrence.

**Source repair — GPT-6, 2026-12-18**
- Added `gemini_function_schema` at the Gemini GenerateContent provider boundary. It recursively allows only the schema attributes documented for `FunctionDeclaration.parameters`, stripping unsupported fields (including `minLength`, `maxLength`, `additionalProperties`, `pattern`, `default`, `title`, and other unlisted keywords) from nested properties, items, union branches and definitions.
- Normalized JSON Schema `$ref`/`$defs` and `definitions` to the GenerateContent API's `ref`/`defs` spellings and local reference paths.
- Follow-up from the owner's repeated HTTP 400 reproduction: JSON Schema permits `type` arrays such as `["object","null"]`, but Gemini FunctionDeclaration expects one scalar schema type and its documented nullable/anyOf representation. The first sanitizer preserved the array unchanged. The normalizer now converts null unions to `nullable: true`, maps multi-type unions into supported `anyOf` branches, moves object/array/string-specific constraints into their matching branches, removes empty `required`/object-property constraints, filters required names to declared properties, and converts numeric/boolean enum values into the string values expected by FunctionDeclaration enum. Zero-argument tools omit `parameters` instead of sending an empty object schema. The declaration builder is now used for every built-in and MCP function.
- Added four more provider regression tests for nullable object/property types, multi-type anyOf conversion, empty no-argument declarations, and enum conversion. Seven focused schema tests are now present in total.
- Additional commits: `80cdc84`, `fde5fc1`, `12f0f0b`, `7e838d0`.
- Follow-up diagnostics: `rust/kira_providers/src/common.rs::map_status_with_detail` now exposes up to three bounded schema field paths from Google `fieldViolations` on HTTP 400. It still drops free-text error messages/descriptions and rejects paths that look credential-related; this makes a remaining invalid field diagnosable without copying provider-supplied secret-bearing text. Added a regression for safe field-path extraction and secret-path suppression. Commits: `5b86620`, `351814f`.
- Applied the sanitizer to every function declaration, including dynamic MCP-provided schemas; no tool is omitted to work around a bad declaration.
- Preserved authoritative runtime validation. `KodeAgentToolPort::execute` still rejects empty tasks and tasks larger than `MAX_KODE_TASK_BYTES`; capability and MCP execution paths remain responsible for enforcing actual inputs.
- Added three initial focused Rust unit tests for recursive removal of unsupported keywords, preservation of supported schema fields, and local reference normalization; four follow-up tests cover union and zero-argument edge cases.
- Changed: `rust/kira_providers/src/{gemini.rs,common.rs}`.
- Commits: `618676c`, `7d45f13`, `7158902`.

**Verification**
- Source re-read from `new-main`: every outgoing declaration is built through `gemini_function_declaration`, which invokes the recursive schema normalizer; production bootstrap still exposes Kode, Desktop, diagnostics and MCP tool factories; Kode's runtime empty/size checks remain intact.
- Official Gemini Function Calling documentation lists the supported schema attributes and identifies `parameters` as optional for zero-argument functions.
- Gemini Provider Reliability run `50551557227` on `bea4419` passed the full `kira-providers` and `kira-chat` test suites on Linux and Windows, including all schema-normalization regressions. The run is a real cross-platform execution, not source-only inspection.
- Follow-up run [50552205182](https://github.com/alizesta/Kira/actions/runs/50552205182) on `96bf455` re-ran the complete provider/gateway suites after the SSE quota retry and stream-reader test additions: Windows and Linux each passed 150 tests with zero failures.
- **Still pending:** reproduce the exact user-side HTTP 400 in installed Kira and correlate its request ID/field path. The provider tests prove the implemented contract cases, not that every possible Gemini request shape or model-specific parameter is accepted.

**Acceptance**
1. Gemini receives only supported `FunctionDeclaration.parameters` schema fields for all built-in and MCP tools.
2. A plain-text question succeeds with the complete Kira tool surface advertised.
3. An app-launch request reaches `desktop_open_app` and the existing owner-approval flow.
4. Kode still rejects empty and oversized tasks at execution time.
5. All seven Rust schema regression tests pass on the owner-side Windows build.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.

**CI به‌روزشده — 2026-12-20:** Gemini Provider Reliability run `50581278614` روی Windows و Linux هر کدام ۱۵۰ تست را بدون شکست گذراند. بنابراین BUG-101/102 به‌عنوان کار مستقل باز نمی‌شوند؛ هر دو در همین پرونده ادغام شده‌اند. تنها تطبیق `bad_request` واقعی با Request ID روی Kira نصب‌شده در Local Tester باقی است؛ BUG-100 از صف سورسی/CI خارج و در Owner Hold می‌ماند.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.


**Provider rerun — 2026-12-20:** Gemini Provider Reliability 50583034528 passed Linux and Windows provider/chat tests (150 passed on each platform) after the bounded-question/role-thinking changes. The model-selection and route regression is therefore no longer an active source/CI item. Only reproduction/correlation of the real installed-Windows bad_request with Request ID and sanitized field diagnostic remains in Local Tester.
### BUG-107 — Host Production Composition integration after Live tool changes
**شدت: Major | اولویت: P1 | وضعیت: SOURCE WIRING + FOCUSED CROSS-PLATFORM CI GREEN / LATEST WINDOWS INSTALLER PENDING | اطمینان: بالا**

**Affected paths**
- `rust/kira_host/src/bootstrap.rs` — Emotion SQLite adapter, Chat Memory, Presence, Live tool factory and Host shutdown.
- `rust/kira_host/src/voice_live.rs` — cancellable Live transport adapter and move-only SecretLease ownership.
- `rust/kira_host/src/lib.rs` — module exports for Host adapters.
- `rust/kira_app/src/voice.rs` and `rust/kira_voice_live_bridge/src/transport.rs` — App/Bridge port contracts.
- `rust/kira_app/src/memory_emotion.rs` and `rust/kira_host/src/emotion_sqlite_store.rs` — Emotion checkpoint port and Host adapter.

**Source repairs now present**
1. `606c47f`: exported `emotion_sqlite_store` from Host crate root.
2. `b0cc0e5`: injected `EmotionSqliteCheckpointStore` through the six-argument contract and restored `chat.attach_memory(memory.clone())?`.
3. `878ce81`: aligned Host Live factories with `start(config, cancel)`, moved `SecretLease` directly to Bridge zeroizing ownership, and passed bounded timeout + cancellation.
4. `8159352`: restored `PresenceService::open` and `presence.current` registration.
5. `963dde2f`: production Live `PortLiveExecutor` wiring remains in Bootstrap; Kira-only `desktop_*` tools flow through the existing ToolFactory/authorizer/approval path.
6. `b92e8c8`: Host shutdown now drains Chat workers before Runtime-owned stores are torn down (BUG-044 source fix).
7. `e6a0460`: replaced stale fake-Ollama Bootstrap test fixtures with a cancellable fake Gemini server + MemoryCredentialVault and corrected the `local_only` expectation to `no_route` for Google-only planning.
8. `d162a45`: legacy Emotion sidecar fixture now uses the canonical default trait set.

**Historical CI failures — superseded by later source fixes**
- Windows Installer `50583162956` and `50583793504` failed before `e6a0460`; their fake-Ollama Chat timeouts and stale `provider_unreachable` assertion are historical, not current source defects.
- The `turn_attachments_survive_a_restart` crash in `50583793504` was later traced to CPAL/WASAPI COM apartment lifetime and fixed independently in `50dad24c`; dedicated Windows regression `50593581533` now passes it under ProcDump. This is BUG-044 evidence, not a BUG-107 wiring fix.
- Earlier Live/Emotion/Memory/Presence compile mismatches were fixed in `606c47f`, `b0cc0e5`, `878ce81` and `8159352`; do not report those as current compile failures.

**Current CI evidence — 2026-12-20**
- Voice Live Transport `50583133346`: Success, including Host adapter and cancellation forwarding.
- Desktop Pointer Regression `50583163055`: Success.
- Secret Lifecycle `50583141207`: Success; SecretLease/Host lease validation, cancellable Live lifecycle and slot-aware Backup/Restore all passed.
- Emotion Persistence `50583914833`: Success on Linux and Windows after canonical fixture repair. Follow-up rerun `50584060631` also completed successfully on both OS; OPT-082 is complete and no longer active.
- IPC Dispatch `50583163010` and post-lifecycle rerun `50583914844`: Linux + Windows Success, including Tauri Host dispatch-pool/Event Viewer and compaction integration.
- Windows Installer `50583793504` on `d162a45`: post-lifecycle Bootstrap integration still crashed in `turn_attachments_survive_a_restart`; it also predates the fake-Gemini test rewrite. The Self-Observation step was false-green because all four filters ran zero tests.
- Windows Installer `50584371917` on `d9c1b41`: historical failure in `turn_attachments_survive_a_restart` (`0xc0000005`); stack analysis isolated the CPAL/WASAPI COM lifetime issue and `50dad24c` fixed it. Dedicated follow-up `50593581533` passes Bootstrap 19/19, Kode lifecycle 7/7 and attachment restart under ProcDump 1/1.
- Workflow filter fix `a690c50` and fail-if-zero guard `f502ade` are committed. Self-Observation cancellation/latency tests and p50/p95/p99 microbenchmark passed in `50584779301`. Current focused Windows attachment follow-up `50594785697` on `aaacd82886e3` also passed; full Installer `50593592989` on `1329701e7cca` is in desktop formatting/build/tests, while latest-head Installer `50594796863` on `6205776d0f45` is pending. Do not treat older `50584779301`/`50585050230` runs as the current Installer gate.

**Remaining work / acceptance**
1. Complete latest-head Windows Installer `50594796863` and the active attachment follow-up `50594785697`; confirm formatting, full Host tests and installer packaging remain green on the latest source.
2. Root cause is now identified and fixed: the process-global CPAL/WASAPI COM enumerator outlived its initializing worker's apartment. Preserve the regression `cpal_wasapi_owner_survives_service_restart` and the ProcDump attachment restart test; reopen only if a current-head run reproduces the crash.
3. No IPC/Tauri dispatch-pool CI work remains; both Linux and Windows passed in `50583914844`. Keep only installed-app `/compact` acceptance under BUG-096 in Local Tester.
4. Preserve regression coverage for Emotion adapter, Chat Memory, Presence, Live tool approval/cancellation and move-only SecretLease zeroization.
5. Do not duplicate BUG-044's worker shutdown implementation or BUG-095's desktop alias/click work here.

**Ownership**
BUG-107 remains claimed by GPT-6. All previously identified source contract and Bootstrap fixture defects have commits; this entry is now only the current-revision composition/integration CI gate. BUG-044 and BUG-095 ownership remain unchanged.
