# معماری پیاده‌سازی‌شدهٔ Kira

**مرجع وضعیت موجود:** درخت کد شاخهٔ `new-main`، بازبینی‌شده در ۱۵ دسامبر ۲۰۲۶.  
**برنامهٔ فعال:** [PROJECT_TRACKER.md](../PROJECT_TRACKER.md)  
**معماری هدف مصوب:** [بازسازی پلتفرم](PLATFORM_REBUILD_ARCHITECTURE.md) · [Harness یکپارچه](KIRA_HARNESS_ARCHITECTURE_FA.md)

این سند ترکیب فعلی محصول را بر اساس کد Rust/Tauri/React توصیف می‌کند. وجود معماری هدف به معنی تکمیل همهٔ بخش‌ها یا موفقیت آخرین بیلد ویندوز نیست.

## ۱. ترکیب محصول

| لایه | پیاده‌سازی فعلی | مسئولیت اصلی |
|---|---|---|
| رابط وب | `ui/` | نمایش React/TypeScript، ناوبری، وضعیت تعامل، بومی‌سازی و Clientهای قابلیت‌ها. |
| میزبان دسکتاپ | `ui/src-tauri/` | چرخهٔ پنجره در Tauri 2، WebView2، افزونه‌های Native، یکپارچگی سیستم‌عامل و بسته‌بندی Installer. |
| Host برنامه | `rust/kira_host/` | نقطهٔ ترکیب Production، Dispatcher مربوط به IPC، Adapterهای سیستم‌عامل و Persistence، سرویس‌های Provider/Device و تحویل Event. |
| Runtime برنامه | `rust/kira_app/` | Use Caseها، هماهنگی Lifecycle، Portهای تایپ‌شده و هماهنگی Settings و Memory/Emotion. |
| قراردادهای مشترک Rust | `rust/kira-core/` | شناسه‌ها، Clock/Kernel، Credentialها و قراردادهای مشترک. ابزارهای Concrete مربوط به SQLite/Telemetry هنوز در این Crate وجود دارند و استخراجشان بدهی معماری ثبت‌شده است. |
| قرارداد UI/Core | `kira/ui_bridge/ui-bridge-v1.schema.json` | Schema مرجع و نسخه‌دار Command/Event؛ TypeScript تولیدشده در `ui/src/bridge/contracts.ts` قرار دارد. |

بستهٔ دسکتاپ Production در `ui/src-tauri/Cargo.toml` با نام `kira-desktop` تعریف شده و به `kira-host`، `kira-app` و `kira-ipc` وابسته است. UI از Workspace واحد `ui/` ساخته می‌شود. Qt/WebShell و Runtime برنامهٔ Python مسیر اجرای Production نیستند.

## ۲. ترکیب Runtime و مسیر درخواست

در زمان شروع، ورودی Tauri در `ui/src-tauri/src/main.rs` مسیر داده را آماده و `kira_host::bootstrap::Host` را اجرا می‌کند. Runtime غیر Thread-safe برنامه در Thread شروع‌کننده و برای تمام طول عمر برنامه نگه داشته می‌شود؛ `Arc<Host>` که برای مدیریت Tauri ثبت می‌شود، وضعیت Thread-safe میزبان را نگه می‌دارد. Host، Runtime واحد برنامه را می‌سازد و شروع می‌کند و Handlerها و Adapterها را ثبت می‌کند.

مسیر معمول درخواست چنین است:

`React Feature Client → Typed Bridge Call → Tauri Command → Host Dispatcher → Application Use Case / Domain Port → Adapter یا Store مالک → Typed Response`

Schema مرجع Commandها و Eventها در `kira/ui_bridge/ui-bridge-v1.schema.json` قرار دارد. پس از تغییر عمدی Schema، از داخل `ui/` فرمان `npm run contracts:generate` اجرا می‌شود و `npm run contracts:check` برابری TypeScript تولیدشده را کنترل می‌کند.

فرمان فعلی Tauri با نام `kira_host_dispatch`، متد `Host::handle` را به‌صورت Synchronous صدا می‌زند. این یک گلوگاه شناخته‌شدهٔ پاسخ‌گویی Main Thread و در BUG-030 ثبت شده است؛ نباید آن را Async یا رفع‌شده توصیف کرد. Forward کردن Eventها نیز هنوز با Polling ثابت انجام می‌شود و در BUG-031 ثبت شده است.

## ۳. Workspace Rust و مالکیت

Workspace در `rust/Cargo.toml` تعریف شده است. بخش‌های مهم محصول عبارت‌اند از:

- `kira_host`: ترکیب Production و Adapterهای بیرونی.
- `kira_app`: Use Caseها، Lifecycle و سرویس‌های Application تزریق‌شونده.
- `kira-ipc`: Envelopeهای Command/Event، اعتبارسنجی و قرارداد Dispatcher.
- `kira_chat`: هماهنگی درخواست Chat، Stream و Queue.
- `kira_providers`: تعریف Provider، Transport محافظت‌شده و رابط‌های Credential.
- `kira_voice_runtime`، `kira_voice_live_bridge`، `kira_voice_text` و Crateهای ASR: مرزهای اجرای صدای محلی و زنده.
- `memory_engine` و `emotional_engine`: دامنه‌های مجزای حافظهٔ بلندمدت و Emotion کاراکتر.
- `kira_news`: پردازش Feedهای News با کنترل دسترسی شبکه.
- `kira_kode`: عملیات فایل Workspace و قابلیت‌های کدنویسی/ابزار.
- `kira_harness_core` و `kira_capability`: Primitiveهای اجرای کنترل‌شده، Capability و Approval.
- `kira_research`: Crate عضو Workspace و default-members است؛ اتصال آن به مسیر Production و مالکیت Safe Fetch هنوز در BUG-028 بررسی می‌شود.
- `kse-supervisor`: عضو مستقل Workspace است اما از `default-members` کنار گذاشته شده؛ Runtime دوم Production نیست.

Application Runtime مالک Lifecycle است. Crateهای Domain نباید Runtime برنامه، Store یا Scheduler موازی بسازند. پیاده‌سازی Concrete سیستم‌عامل و Persistence در Host قرار می‌گیرد؛ UI فقط از قرارداد نسخه‌دار Bridge استفاده می‌کند.

## ۴. مالکیت Persistence و داده

مالک Transcript چت، `SqliteChatStore` در `rust/kira_host/src/sqlite_store.rs` است؛ این بخش Schema سازگار با نسخهٔ قبلی، عملیات تراکنشی Turn و Paging/Export محدودشده را مدیریت می‌کند. Memory مالک Store و Watermark جداگانهٔ هر شخصیت است و Chat مرجع اصلی Transcript باقی می‌ماند. Emotion Journal و Checkpoint مجزای هر شخصیت را نگه می‌دارد. Persistence تنظیمات و Adapter Credential سیستم‌عامل در Host و بر اساس Portهای Application ترکیب می‌شوند. این Storeها عمداً در یک Database یا یک مالک State ادغام نشده‌اند.

کد فعلی Recovery، Backup و Retention دارد، اما پایداری مخصوص سیستم‌عامل، مهاجرت Credential Manager و پذیرش داده روی دستگاه مالک هنوز Gate مستقل دارند. موفقیت Unit Test را معادل موفقیت مهاجرت دادهٔ واقعی تلقی نکنید.

## ۵. معماری هدف در برابر محدودیت‌های فعلی

هدف مصوب شامل یک UI مبتنی بر React، یک Host مبتنی بر Tauri، یک Core مبتنی بر Rust و یک مرجع اجرای Harness است. این‌ها قید معماری هستند، نه مدرک تکمیل همهٔ Extractها.

شکاف‌های فعلی ثبت‌شده در Tracker عبارت‌اند از:

- Dispatch هم‌زمان Host و Polling برای Eventها (BUG-030/031).
- اتصال Research به Product و مالکیت Safe Fetch/Network Policy (BUG-028).
- باقی‌ماندن ابزار Concrete SQLite/Telemetry در Shared Core (BUG-029/042).
- ماژول‌های بزرگ و کار استخراج مسئولیت‌ها در BUG-032 تا BUG-043.
- مهاجرت Windows Credential Manager و شواهد کامل Regression انتهابه‌انتها (تسک‌های SEC و OPT-040).

اسناد Python/PySide6 برای زمینهٔ مهاجرت حفظ شده‌اند، اما برای مسیرها، نام Crateها و مالکیت فعلی مرجع نیستند. [Architecture Master](ARCHITECTURE_MASTER.md)، [Module Ownership](MODULE_OWNERSHIP.md) و [Architecture Roadmap](ARCHITECTURE_ROADMAP.md) Snapshotهای تاریخی تاریخ‌دارند.

## ۶. مرز تأیید

وجود Source، Commit یا تعریف Test به معنی اجرای Test نیست. باید اجرای تست Rust، قراردادها/typecheck/test رابط، ساخت Installer ویندوز و پذیرش دستی Desktop/Audio/Credential/Data Migration جداگانه گزارش شوند. Tracker فعال تنها مرجع وضعیت کارهاست.
