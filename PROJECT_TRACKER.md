# Kira — Active Tracker

این فایل تنها صف کارهای فعال است. فقط کارهای واقعاً باز، در حال انجام یا نیازمند پذیرش را نگه دارید. کارهای بسته، تکراری یا خارج از دامنه را به صف برنگردانید.

**آخرین بازبینی:** 2026-12-24  
**شاخه:** `new-main`  
**HEAD سورس مبنای بازبینی:** `3e034073e5f5275a32d15e1847e7147184ebe53d`  
**بازهٔ بررسی:** ۵۶ کامیت پس از `d22648fa55b6521768a353fc8391339a092368c1`

## تغییرات کد تأییدشده در سورس از بازبینی قبل

- **Chat:** صف پیام، Stop، میانبرهای سراسری، وضعیت نهایی Tool، انتخاب مدل Gemini و سطح تلاش فکری متناسب با قابلیت هر مدل اضافه/تکمیل شدهاند. درخواست شکستخورده نباید بیاجازه با درخواست بعدی تکرار شود.
- **Model catalogue:** مدلهای Free کشفشده بهصورت خودکار فعال میشوند؛ مدلهای Paid تغییر داده نمیشوند. این رفتار در UI اصلی با تلاش مجدد دورهای اجرا میشود. Model picker در Chat فقط مدلهای واجد شرایط Chat را نشان میدهد.
- **Voice / Gemini Live:** مدل اصلی شروع نشست `gemini-4-live` است؛ زنجیرهٔ fallback شروع نشست شامل `gemini-live-1` و `gemini-3.8-live` است. شکست Handshake، پاسخ Binary JSON، نبود دستگاه صوتی، لغو Startup و پایان Transport مسیرهای مشخصتری دارند. خطای Live با علت redacted در Diagnostics ثبت و نشست مرده آزاد میشود.
- **Vision / Eye:** نرخ پیشفرض فریم Eye به ۲ ثانیه و سقف پیشفرض به ۳۰ فریم در دقیقه تغییر کرده است. فریمهای تازهٔ پذیرفتهشده در Chat قابلخواندناند؛ Cache به Conversation محدود است و Gateway فقط به Route دارای Vision تصویر میدهد.
- **Desktop:** Live از ابزارهای مشاهده و Desktop استفاده میکند و برای کارهایی که نمیتواند مستقیم انجام دهد به `desktop_task` واگذار میکند. Task Agent قبل از عمل صفحه را میخواند، کوتاهترین مسیر را انتخاب میکند و نتیجه را مرحلهبهمرحله بررسی میکند؛ سقف فعلی ۶۰ مرحله و ۱۰ دقیقه است.
- **Desktop authorization:** دسترسی مستمر Owner در فایل دادهٔ برنامه نگهداری میشود و پس از Restart باقی میماند؛ Kill Switch آن را لغو میکند. حذف، بستن و ارسال همچنان Approval مستقل میخواهند.
- **UI:** Voice از Sidebar حذف و از Settings قابلدسترسی شده است. Font picker شش گزینهٔ قابلافزودن از فایلهای `ui/src/fonts/` دارد. Free-model activation و Model/Effort picker در Startup نصب میشوند.
- **Screen-point reply:** مدل میتواند برای اشاره به نقطهای از تصویر تمامصفحه marker داخلی `[[at:X,Y]]` بدهد؛ marker از متن کاربر مخفی میشود و Reply Island کنار نقطه نمایش داده میشود.
- **راهنمای Agentها:** محدودیت روزانهٔ CI حذف شده است. تغییر کوچک و کمریسک نباید منتظر Actions بماند؛ CI برای ریسکهای یکپارچگی، Runtime، امنیت، همزمانی، پروتکل، Build/Release و Platform استفاده میشود.

این موارد از سورس و تاریخچهٔ Commit بررسی شدهاند؛ در این بازبینی تستها اجرا نشدهاند و Pass بودن CI یا پذیرش Windows ادعا نمیشود.

## وضعیتها

`[ ]` باز · `[~]` نیازمند پیادهسازی/بررسی/تست ایجنت · `[a]` بررسی و تست ایجنت کامل، فقط پذیرش مالک باقی · `[x]` تست مرتبط اجرا و معیار پذیرش تکمیل شده

## P0 — دامنهٔ محصول و پایداری

- [~] **OPT-095 — یکپارچهسازی دامنهٔ محصول Kira.** فقط هویت Kira؛ Ren/Mika، Kira Code/Kode، IDE/Workspace کدنویسی، شخصیت زنده/متحرک، Live2D/VRM، مدل 2D/3D، رقص، حرکت، ایموت، Mood Card و نور/هاله/Orb شناور خارج از محصول باشند. Memory و Emotion داخلی، Chat، Voice، Vision، Desktop و Self-Inspection فقطخواندنی حفظ شوند. دادهها و گفتگوهای قدیمی حذف نشوند. باقیمانده: ممیزی کامل کد/دارایی/Import/Installer و حذف هر مسیر فعال باقیمانده.
- [~] **BUG-044 — Self-Observation و چرخهٔ عمر Host/Bootstrap.** لغو، Cache، Worker join، Shutdown و شواهد Latency باید قابلاتکا باشند. پذیرش نصبشدهٔ Windows، سختافزار صوتی و Restart/Shutdown باقی است؛ جزئیات در [Bugsbunny](Bugsbunny.md).
- [~] **CI-001 — Emotion Persistence Boundary lockfile.** همگام‌سازی فقط ورودی‌های مفقود `vigem-client` در `ui/src-tauri/Cargo.lock`، بدون ارتقای crateهای دیگر؛ معیار پذیرش: `cargo metadata --manifest-path ui/src-tauri/Cargo.toml --locked` موفق شود.
- [ ] **OPT-040 — بازبینی مستقل معماری.** ارزیابی مستقل معماری و ثبت فقط ریسکهای واقعی باز؛ خودارزیابی مجری برای تأیید نهایی کافی نیست.

## P1 — Chat، Desktop و Vision

- [~] **BUG-095 / OPT-093 — Desktop Agent و Computer Use.** کشف برنامه، رفع ابهام، Approval، اجرای `desktop_task`، خواندن صفحه پیش از عمل، انتخاب کوتاهترین مسیر، rate-limit handling و بررسی اثر پیادهسازی شدهاند. دسترسی مستمر بین Restartها ذخیره میشود؛ Kill Switch آن را پاک میکند و عملیات حساس همچنان Approval میخواهند. تستهای واقعی Windows برای App discovery، Gamepad، Approval، persisted grant و اثبات اثر باقی است.
- [~] **OPT-094 — یکپارچگی Desktop input و cancellation.** InputLease مشترک برای Chat/Live/desktop_task، لغو Tool با نشست مالک و privacy policy واحد حفظ شود. تست concurrency، cancellation و Kill Switch روی Windows باقی است.
- [~] **OPT-087 — اولویت ابزار ساختاریافته.** Observation تازه پیش از input، UIA/ابزار ساختاریافته پیش از مختصات، بررسی اثر پس از هر عمل و واگذاری به Computer Use فقط در صورت نیاز. رفتار واقعی Chat/Live روی Windows تأیید شود.
- [ ] **OPT-055/056/057/061/072 — کنترل اشارهگر و Fast Path.** کلیک بدون جابهجایی Pointer در صورت امکان UIA، محافظ takeover، Fast Path دوزبانه و Pointer محدود/قابللغو را بهعنوان یک Workstream نگه دارید؛ تست تعاملی و بنچمارک Windows باقی است.
- [~] **OPT-062/084/066/067/073 — انتخاب فریم و Grounding دسکتاپ.** Frame selection رویدادمحور، DPI/monitor transform، اتصال مختصات به فریم/پنجرهٔ تازه و بررسی اثر پس از عمل را در یک Workstream نگه دارید؛ Runtime یا Event Bus موازی نسازید.
- [~] **BUG-109/110/111/119 — Eye، Screenshot و Chat continuity.** کد مسیر Consent/Readiness، تشخیص شکست Live، Frame freshness، Screenshot attachment، Conversation-scoped cache، Vision-capability routing و terminal-state UI توسعه یافته است. تستهای مرتبط روی HEAD فعلی و پذیرش Windows هنوز لازماند؛ جزئیات در [Bugsbunny](Bugsbunny.md).

## P1 — Provider، Memory و امنیت

- [~] **OPT-090/091/092 — Model catalogue و routing.** Free-model auto-enable، مدل/اولویت انتخابشده در Chat، effort سطحمدل و مسیر Gemini Live بهروزرسانی شدهاند. باقیمانده: تکمیل اتصال ProjectCatalog و Gateway، eligibility/capability، اولویت Key/Model، cooldown و fallback قطعی؛ هیچ مدل یا سهمیهای را بدون شواهد زنده تضمین نکنید.
- [ ] **OPT-068 — Keys UI و بازیابی تنظیمات Provider.** مدیریت کلیدها باید ساده، امن و مبتنی بر قرارداد typed باشد؛ وضعیت ذخیرهشده و خطاهای واقعی روی Windows تأیید شوند.
- [~] **OPT-085 — پیوستگی Memory در گفتگوهای Kira.** بازیابی Memory در Chat جدید و نشست Gemini Live، correction/provenance و جداسازی Memory از transcript تأیید شود. هیچ هویت یا مسیر Ren/Mika به محصول فعال برنگردد.
- [ ] **OPT-086 — سطح ریسک ابزارها و دادهٔ غیرقابلاعتماد.** ابزارها بر اساس read-only/reversible/irreversible طبقهبندی شوند؛ ورودی/خروجی خارجی tainted بماند و عملیات حساس Approval صریح بخواهد.
- [~] **BUG-094 — Credential Vault و Google key slots.** مهاجرت، چند Slot، failover و Backup/Restore روی پروفایل واقعی Windows تأیید شوند.

## P2 — Voice و رفتار Chat

- [~] **OPT-059 — Gemini Live warm-start و پایداری نشست.** مدل اصلی/fallback، startup budget، شروع بدون دستگاه صوتی، لغو startup، تشخیص قطع Transport، ثبت علت و بازیابی نشست روی Windows واقعی بررسی و p50/p95 ثبت شوند.
- [~] **OPT-060 — کیفیت ASR فارسی/انگلیسی.** مکث، resume، نویز ثابت، early cutoff و عدم اجرای Tool توسط draft روی Windows واقعی اندازهگیری شوند.
- [ ] **OPT-053 — بنچمارک Fast Path.** p50/p95/p99 فرمانهای محلی در برابر round-trip مدل، با ثبت شکست/لغو و شرایط یکسان، اندازهگیری شود.
- [~] **BUG-096 — پذیرش UI برای Chat compaction.** busy state، پایان موفق/شکست و ماندگاری checkpoint پس از restart روی Windows بررسی شود.
- [~] **BUG-112 — Updater graceful shutdown.** Close to Tray، انتظار خروج، رد/تأیید Force Close و لغو امن Update روی نصب واقعی Windows تأیید شوند.

## قواعد بستن

- وضعیت را فقط با تست واقعاً اجراشده و شواهد همان HEAD تغییر دهید.
- `LOCAL_TESTER.md` فقط مراحل پذیرش مالک روی Windows را نگه میدارد؛ وضعیت رسمی در همین Tracker یا Bugsbunny است.
- باگهای محصول در [Bugsbunny](Bugsbunny.md) نگهداری میشوند؛ شرح تکراری در Tracker ننویسید.
- CI سهمیهٔ روزانهٔ اجباری ندارد. برای تغییر کوچک مستنداتی/کمریسک Actions را دستی اجرا نکنید؛ ابتدا بررسی محلی متناسب انجام دهید. نبود CI به معنی Pass نیست.

## Line-by-line code review (owner request 2026-12-25)

Reviewed files are listed here so no agent re-reads them.

- [x] `rust/kira_host/src/chat/worker.rs` (Claude)
- [x] `rust/kira_host/src/chat.rs` (Claude)
- [x] `rust/kira_host/src/{computer_agent,gamepad_tool,desktop}.rs`, `chat/approval.rs` (Claude)
- [x] `rust/kira_host/src/{live_tool_port,screenshot_tool,vision_live}.rs`; all of `chat_tools.rs` non-test code (Claude)
- [x] `rust/kira_voice_live_bridge/src/transport.rs` lines 200-1180 (Claude)
- [x] `rust/kira_host/src/voice_live.rs` (Claude)
- [x] `rust/memory_engine` (lifecycle, index, ingest, retrieve, prompt, store, vectors, extract; schema/ skimmed only), `kira_app/src/memory_emotion/{memory,observation,backfill}.rs`, `kira_host/src/chat/memory.rs` (Claude)
- [x] `chat/{attachments,commands,desktop_alias}.rs`, `settings.rs`; `settings_runtime.rs` lines 1-1040 only (Claude)
- [x] `settings_runtime.rs` up to line 1300 (tests not reviewed); `kira_providers/src/{common,gemini,openai,anthropic}.rs` (Claude)
- [ ] Note: `settings.import` can never succeed for changed keys (no grant path); no UI uses it today
- [x] Conversation summaries wired: after each completed chat turn, the oldest 30 aged-out messages are folded into Memory (`summary_cursor` is a message id) (Claude)
