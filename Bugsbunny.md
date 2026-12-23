> **الزامی: قبل از هر کاری، فایل [AGENTS.md](AGENTS.md) را کامل بخوانید و تمام قوانین آن را رعایت کنید.**

> موارد رفع‌شده پس از تأیید واقعی از فهرست فعال حذف می‌شوند؛ برای آن‌ها فایل آرشیو یا نسخهٔ تکمیل‌شدهٔ جداگانه نسازید.

# Bugsbunny — ممیزی عمیق باگ‌ها و ریسک‌های Kira

- شاخه بررسی‌شده: `new-main`
- مبنای ممیزی کد: `7627244e01ed864a2effb5182dd7f5b77f02de01` روی `new-main`؛ commitهای بعدی این دور فقط اسناد/ترکر را تغییر داده‌اند و کد Production از این مبنا جلوتر نرفته است. این کد مبنا 164 commit از baseline قبلی `01de728f` جلوتر است و شامل تغییرات واقعی Production است.
- تاریخ مبنا: 2026-12-22
- دامنه: Rust Core، Host، Session/Identity، Settings، MCP، Memory، IPC و UI
- روش: ممیزی read-only سورس و مستندات، تطبیق وضعیت تسک‌ها با کد و شواهد workflowهای موجود روی new-main؛ در این به‌روزرسانی کد production تغییر نکرده و Build/Test محلی اجرا نشده است.
- درجه‌بندی: **Major** یعنی احتمال خرابی رفتار یا نقض جدی قرارداد/حریم خصوصی؛ **Moderate** یعنی خطای قابل‌توجه یا ریسک عملیاتی؛ **Minor** یعنی اشکال محدود یا بدهی فنی.

> این سند گزارش ممیزی است، نه اعلام رفع باگ. مواردی که در ممیزی قبلی مطرح شده و مالک پروژه اعلام کرده اصلاح شده‌اند، بدون شواهد تازه تکرار نشده‌اند.

---

## خلاصه مدیریتی

**۲۶ یافتهٔ فعال** پس از ممیزی سورس و CI باقی است؛ BUG-026 به‌دلیل رفع ناسازگاری مستندات و حذف مسیرهای قدیمی از درخت فعلی، و BUG-108 پس از رفع و عبور Regression/Windows CI از فهرست فعال حذف شدند. BUG-097 داخل BUG-044 و BUG-099/BUG-105 داخل BUG-095 ادغام‌اند.

| شدت | تعداد | نمودار | شناسه‌ها |
|---|---:|---|---|
| Critical | 1 | █ | BUG-044 |
| High | 1 | █ | BUG-029 |
| Major | 6 | ██████ | BUG-095، BUG-109، BUG-110، BUG-111، BUG-112، BUG-114 |
| Moderate | 17 | ████████████████ | BUG-031، BUG-032 تا BUG-037، BUG-039، BUG-040، BUG-042، BUG-043، BUG-113، BUG-115، BUG-116، BUG-117، BUG-118، BUG-119 |
| Minor | 1 | █ | BUG-041 |
| **جمع یافته‌های فعال** | **26** | **26** | |

| وضعیت واقعی | تعداد |
|---|---:|
| یافته‌های دارای دامنهٔ کدنویسی/معماری | 23 (۲۲ workstream مستقل؛ BUG-042 با BUG-029 هم‌پوشانی دارد) |
| فقط پذیرش مالکانه؛ بدون کار سورسی/CI باز | 3 |
| **جمع موارد طبقه‌بندی‌شده** | **26** |

**مهم‌ترین وضعیت‌ها و گلوگاه‌ها:**

1. **BUG-044 — Self-Observation/Bootstrap:** Full Windows Installer run 50646387060 روی abc81c12 سبز است؛ Bootstrap برابر 19/19 بدون 0xc0000005 و p50/p95/p99 ثبت شده‌اند. فقط پذیرش سخت‌افزار صوتی/میکروفون مالک باقی است.
2. **BUG-095 — Desktop Agent:** discovery برای Start Menu، App Paths، UWP/AppX و portable، Memory alias با observation هم‌هویت و foreground snapshot در سورس موجود است؛ Full Windows CI سبز است. فقط پذیرش زندهٔ مالک باقی است. OPT-071 به همین دامنه ادغام شد.
3. **BUG-108 / OPT-075 — رفع‌شده در سورس و CI:** کامیت `4902e8f` Cancellation را تا حلقهٔ اجرای Path منتقل می‌کند و Regressionهای لغو میانهٔ مسیر و شکست Backend را اضافه می‌کند. Windows Desktop Pointer Regression `50661350535` و Windows Desktop Installer `50661350498` هر دو روی همان کامیت با نتیجهٔ success تمام شدند. BUG-108 از یافته‌های فعال حذف شد؛ پذیرش واقعی Paint/freehand برای OPT-075 همچنان مالکانه است. توجه: CI این دو Workflow روی `4902e8f` اجرا شده، نه روی HEAD بعدی `01de728f`.
4. **Vision / Desktop grounding:** FrameGate فقط sample/signature و heartbeat دارد و capture در cadence ثابت انجام می‌شود. نکتهٔ اصلاح‌شده: VisionService.submit، live_ready=true و cloud=true می‌گیرد و Gate را با force=false اجرا می‌کند؛ ادعای قبلیِ force=true نادرست بود. FrameTransform و metadata فریم تا حدی پیاده شده‌اند؛ diff خاکستری، crop ناحیهٔ تغییر، DPI/layer کامل، bind شدن action به frame تازه و post-condition واقعی هنوز باقی‌اند. OPT-062 و OPT-084 یک workstream هستند؛ OPT-074 زیر OPT-066/067/073 ادغام شد.
5. **Gemini routing/catalogue:** parsing مربوط به RetryInfo.retryDelay و Retry-After، reset روزانهٔ Pacific و cooldown gateway پیاده شده‌اند. تست gateway، 429 دقیقه‌ای با wait=20s را در 21s آزاد می‌کند؛ تست روزانه فقط block ماندن پس از 20s را می‌سنجد، نه >301s. project-pool grouping، زنجیرهٔ مستقل Live، capability filtering و Host/UI integration کاتالوگ هنوز ناقص‌اند. OPT-092 هنوز اجرا نشده است.
6. **Architecture backlog:** BUG-029/031/032..043 زیر Claim فعال Claude 6 هستند. Polling ثابت BUG-031 با Condvar جایگزین شده، اما Global Event Channel باقی است. ماژول‌های جدا برای Diagnostics، Brain و Harness در سورس دیده می‌شوند؛ Settings، Memory/Emotion، Chat، Voice، Device و VAD هنوز فایل‌های بزرگ دارند. BUG-042 یک انتقال مستقل نیست و با Telemetry باقی‌ماندهٔ BUG-029 هم‌پوشانی دارد.

**نتیجه:** مانع Build/Installer سراسری فعلاً وجود ندارد؛ گلوگاه واقعی کدنویسی Vision grounding/frame selection، Gemini project-aware routing/catalogue، cancellation مسیر Pointer و بدهی معماری است.
## ممیزی پیشرفت سورس — 2026-12-22

درصدها برآورد پوشش پیاده‌سازی نسبت به معیارهای همان Finding هستند؛ **درصد تست یا تضمین پایداری نیستند**. هر جا CI/Windows acceptance سبز نشده، وضعیت همچنان باز می‌ماند.

| Finding | پیشرفت تخمینی سورس | آنچه اکنون در کد وجود دارد | باقی‌ماندهٔ واقعی |
|---|---:|---|---|
| BUG-029 | 90% | Settings فایل/DPAPI به Host منتقل شده؛ Profile repository/cleanup از App خارج شده؛ Telemetry به Contract در Core، Queue در App و Sink در Host تفکیک شده | بازبینی Dependency rules و تست‌های تزریق‌پذیری/قراردادهای نهایی؛ CI روی HEAD جاری |
| BUG-031 | 40% | polling ثابت 20ms با Condvar/Wakeup جایگزین شده | Global app.emit هنوز مسیر Stream است؛ Tauri Channel اختصاصی Request، backpressure، ordering/resync و اندازه‌گیری lag باقی است |
| BUG-032 | 90% | settings.rs به contracts/migration/schema/secret/validation تقسیم شده؛ File/DPAPI در kira_host::settings_runtime است | آزمون کامل Migration/Atomicity و CI جاری؛ facade هنوز بزرگ است ولی مسئولیت‌ها جدا شده‌اند |
| BUG-033 | 90% | Memory/Emotion به emotion/memory/observation/backfill/recovery تقسیم شده؛ یک Runtime حفظ شده | اجرای Regressionهای Recovery/Shutdown/Character isolation روی HEAD جاری |
| BUG-034 | 15% | چند Component/Hook جانبی جدا شده‌اند | ChatWorkspace.jsx هنوز 2,258 خط و domain-panels.tsx هنوز 1,183 خط است؛ استخراج ConversationRail/MessageList/Composer و Panelهای Domain و Profiler قبل/بعد باقی است |
| BUG-035 | 20% | Live transport در Host و برخی قراردادهای Voice جدا هستند | voice.rs حدود 1,809 خط، device.rs حدود 1,889 خط و VoicePage.jsx حدود 1,242 خط است؛ تفکیک Local/Live/Device/Diagnostics باقی است |
| BUG-036 | 10% | برخی قراردادها و تست‌های DSP موجودند | devices.rs و vad.rs هنوز مسئولیت‌های چندگانه دارند؛ استخراج داخلی با حفظ RT safety و اندازه‌گیری callback latency باقی است |
| BUG-037 | 90% | Diagnostics به faults/handle/probe_worker/service و Crash Evidence به queue/sanitizer/worker تقسیم شده | Regressionهای timeout/panic/queue/shutdown/redaction و CI نهایی روی HEAD جاری |
| BUG-039 | 90% | Chat به attachments/commands/desktop_alias/memory/worker و SQLite به conversations/messages/schema تقسیم شده | تست‌های اتمیک Replace/Append، cancel/approval و full Host suite روی HEAD جاری |
| BUG-040 | 85% | Profile به error/normalization/runtime تقسیم شده؛ File repository و Cleaner در App دیده نمی‌شوند | CRUD/cleanup/backup/restore با Fake و خطاهای نیمه‌تمام؛ تأیید Windows |
| BUG-041 | 90% | Brain به classification/prompt/reflection/reply_review تقسیم شده | Regressionهای مستقل و parity رفتار در CI جاری |
| BUG-042 | 95% | Core فقط Event contract/redaction؛ Queue در App؛ File sink در Host | بازبینی dependency rule و تست bounded queue/sink failure/shutdown روی HEAD جاری |
| BUG-043 | 50% | kira_harness_core/src/engine.rs از 1,089 به حدود 593 خط رسیده؛ یک Run Authority حفظ شده | Model/Transition/Approval/Engine Loop هنوز submoduleهای مستقل ندارند؛ تست replay/restore/timeout/cancel/exactly-once باقی است |

**CI روی revisionهای جدید:**
- Desktop Pointer Regression 50896930506: success روی 766686e؛ Settings schema/migration و Desktop/Host regressionها سبز.
- Secret Lifecycle Verification 50896930618: success روی 766686e؛ zeroization، Live consent revocation، Windows Credential Manager و slot backup/restore سبز.
- UI checks 50899047756: success روی 7627244؛ شامل rollback وضعیت Eye در صورت شکست شروع Share.
- Dependency Direction Gate 50899047757: در آخرین بررسی in progress.
- Windows Desktop Installer 50899803282 روی کد فعلی pending و بدون Job شروع‌شده است؛ full Host/Product/Installer هنوز تأیید نشده. Run 50899048545 قبل از شروع Job cancelled شد. Run 50896930609 روی 766686e در مرحلهٔ Product Rust/Host tests شکست خورد: 293 passed, 1 failed, 1 ignored؛ تنها failure، `voice_live::tests::startup_cancellation_is_forwarded_to_the_live_bridge` بود. start_transport برای token از قبل لغوشده `VoiceError::NotReady` می‌دهد ولی assertion تست `LiveInitializationFailed` می‌خواهد؛ فعلاً آن را mismatch تست/قرارداد ثبت می‌کنیم، نه نقص قطعی رفتار Production.
- Windows Installer قبلی 50896893442 سه تست fixture قدیمی schema را fail کرد (371 passed / 3 failed)؛ اصلاح در 440fd89 و 766686e آمده و باید Run جدید آن را تأیید کند.
- Eye Vision Runtime 50842079556: Job ویندوز success؛ Job Ubuntu به‌علت نبود ALSA development package شکست خورد. Workflow فعلی نصب pkg-config libasound2-dev را دارد، اما اجرای تازه پس از این تغییر هنوز دیده نشده است.

## CI blocker ثبت‌شده — Voice Live cancellation

Windows Installer run `50896930609` روی commit `766686e` در تست‌های Host با یک failure متوقف شد: `voice_live::tests::startup_cancellation_is_forwarded_to_the_live_bridge`. علت assertion قدیمی بود، نه رفتار Production: `start_transport` برای token از قبل لغوشده `VoiceError::NotReady` می‌دهد. Commit `b2152ca9` تست را همسو کرد. Windows Installer run `50901642619` روی HEAD `4d20acb` در آخرین بررسی pending و بدون Job است.

## موارد باز، ناقص یا نیازمند تأیید

### BUG-109 — Vision toggle authorization و ترتیب شروع Eye/Gemini Live
**شدت: Major | وضعیت: [~] GPT-6 — اصلاح ترتیب/زمان‌بندی شروع Live و مسیر Eye/Voice؛ CI اختصاصی Live سبز؛ Full Windows Installer و Runtime مالک باقی است**

**علت ریشه‌ای تأییدشده**
- desktop_vision_enabled و desktop_vision_allowlist protected keys بودند.
- HostSettingsAuthorizer فقط grant یک‌بارمصرف می‌پذیرفت، اما IPCهای صریح Eye هیچ grant مجازی نمی‌گرفتند؛ mutation با SettingsError::Unauthorized رد می‌شد.
- UI شروع Vision را پیش از آماده‌شدن واقعی Voice Live درخواست می‌کرد؛ Host هنوز در حالت opening بود.
- UI قرارداد واقعی voice.status را با فیلدهای اشتباه می‌خواند و آمادگی Live را غلط تشخیص می‌داد.

**اصلاح موجود در سورس**
- SettingsAuthorizer::grant_once و forwarding برای Arc<Mutex<A>> اضافه شده است؛ پیش‌فرض همچنان deny است.
- SettingsHandle::set_with_owner_confirmation و append_unique_string_with_owner_confirmation grant و mutation را در یک writer transaction اتمیک انجام می‌دهند.
- فقط IPCهای مشخص vision.set_eye_enabled و vision.allow_window با user_confirmed=true و تعامل مستقیم مالک مجاز به grant همان protected key هستند؛ settings.set عمومی آزاد نشده است.
- ChatWorkspace تا phase=ready, active_route=gemini_live, opening=false منتظر می‌ماند و سپس Vision Live را شروع می‌کند؛ refreshLive از قرارداد واقعی Host استفاده می‌کند.
- Commit 7627244 اگر شروع screen sharing شکست بخورد، نشست نیمه‌کاره را متوقف می‌کند، Eye را خاموش می‌کند و capture availability را false می‌گذارد؛ دکمه دیگر به‌صورت کاذب روشن نمی‌ماند.

**اثر و وضعیت فعلی**
- خطای دائمی «The settings change is not authorized.» از نظر مسیر کدنویسی اصلاح شده است؛ این هنوز به معنی تأیید روی نصب واقعی نیست.
- خاموش/روشن‌کردن Eye، allowlist، Voice readiness و Vision start/stop باید روی همان مسیر واحد و با grant یک‌بارمصرف انجام شوند.

**شواهد**
- Desktop Pointer Regression 50896930506: success؛ تست‌های Settings schema/migration و Host desktop settings wiring اجرا شدند.
- UI checks 50899047756: success روی commit 7627244.
- Secret Lifecycle Verification 50896930618: success؛ شامل مالکیت Secret و revocation در Live startup.
- Windows Desktop Installer 50899803282 روی HEAD `c6ca768` pending و بدون Job شروع‌شده است؛ Full Host/Product tests هنوز تأیید نشده‌اند. Run قبلی 50899048545 قبل از شروع Job cancelled شد.
- Windows Installer قبلی 50896893442 به‌علت سه fixture قدیمی schema شکست خورد؛ تست‌ها در 440fd89 و 766686e اصلاح شده‌اند و Run جدید باید نتیجه را ثابت کند.

**معیار پذیرش باقی‌مانده**
1. بدون user_confirmed=true هر دو protected key همچنان Unauthorized باشند.
2. تأیید Eye از UI، تنظیم را تغییر دهد و Live را تا Ready شدن Voice آغاز نکند.
3. اگر Capture/Provider/Live شروع نشد، Eye UI خاموش و وضعیت خطا دقیق باشد؛ هیچ state کاذب active نماند.
4. در نسخه نصب‌شده Windows، Eye روشن/خاموش، allowlist و شروع/توقف stream واقعی با وضعیت Runtime تطبیق داده شود.
5. Full Windows Installer و تست‌های Host جاری سبز شوند.

**تکمیل مسیر Eye و ساده‌سازی Voice UI — GPT-6، 2026-12-22**
- Helper مشترک `ui/packages/settings/src/gemini-live-session.js` وضعیت را فقط با `phase=ready`، `active_route=gemini_live` و `opening=false` Ready می‌شناسد؛ نشست آماده را reuse می‌کند، نشست درحال‌راه‌اندازی را دوباره Start نمی‌کند، نشست Local را بی‌اجازه قطع/جایگزین نمی‌کند و پیام واقعی `voice.status` را در خطاها نشان می‌دهد.
- `ui/packages/settings/src/domain-panels.tsx`: Eye panel پیش از `vision.start_live`، نشست Gemini Live را از همان Voice Host lifecycle شروع/منتظر می‌ماند؛ رضایت UI صریحاً شامل میکروفن و فریم‌های صفحه است. اگر شروع Capture شکست بخورد، نشست Voice که همین عملیات ساخته بود rollback می‌شود و Voice/Vision state دوباره از Host خوانده می‌شود. نشست Live موجودِ کاربر در rollback بسته نمی‌شود.
- صفحهٔ اصلی Voice اکنون از `ui/src/pages/VoiceControlPage.jsx` استفاده می‌کند: وضعیت واقعی Live، Start/Stop و انتخاب میکروفن/بلندگو. صفحهٔ پیشین `VoicePage.jsx` دست‌نخورده و فقط در بخش Advanced، بسته و on-demand mount می‌شود؛ بنابراین Local ASR/TTS، WAV، پروفایل‌ها و Diagnostics حذف فیزیکی نشده‌اند و از صفحهٔ روزمره کنار رفته‌اند. `ui/src/App.jsx` مسیر را به صفحهٔ ساده‌شده وصل می‌کند.
- `ui/packages/settings/src/gemini-live-session.test.js`: هشت Regression برای readiness، reuse، startup، already-opening، Local-active refusal، propagation خطای واقعی و timeout، و عبور از startup طولانی افزوده شد.
- **UI CI روی آخرین کد commit `e94cddbe` — run 50986665257: success.** Bridge contracts check موفق، TypeScript و JavaScript typecheck موفق (JS typecheck: صفر خطای جدید)، تست‌های UI: **204 passed / 0 failed** و production Vite build موفق؛ شامل helper تست‌شده و import عمومی از `@kira/settings`.
- **هنوز باز و تأییدنشده:** Windows Desktop Installer run `50986665209` و Dependency Direction Gate run `50986665211` روی commit `e94cddbe` pending هستند و در آخرین بررسی هنوز Job نداشتند. راه‌اندازی واقعی میکروفن، provider handshake، دریافت فریم و نمایش نتیجه روی Windows مالک نیز باید انجام شود. این تغییر را به‌عنوان رفع‌شده یا Windows-verified علامت نزنید.
 
**Startup diagnostic loss — GPT-6، 2026-12-22**
- علت پیام عمومی «Gemini Live could not be initialized» در سورس تأیید شد: rust/kira_host/src/voice_live.rs::start_transport خطاهای آخرین تلاش WebSocket/Setup/Audio را در last_error جمع می‌کرد، ولی با let _ = last_error دور می‌ریخت و فقط VoiceError::LiveInitializationFailed را برمی‌گرداند. در نتیجه HTTP/API code و دلیل رد Setup/Audio به voice.status نمی‌رسید.
- اصلاح: خطای نهایی به LiveInitializationFailedWithDetail تبدیل می‌شود؛ متن خطا از کلید خام redact، نویسه‌های کنترلی حذف و به 512 نویسه محدود می‌شود و مدل/slot کلید به‌صورت metadata غیرمحرمانه همراه آن ثبت می‌شود.
- kira_app::VoiceRuntimeStatus یک last_error_detail جداگانه نگه می‌دارد؛ IPC voice.status آن را expose می‌کند. پیام عمومی و code پایدار voice.live_initialization_failed تغییر نکرده‌اند.
- UI helper مشترک و صفحه‌های Voice/Eye اکنون last_error_detail را بر پیام عمومی ترجیح می‌دهند؛ اگر Provider، WebSocket یا Audio initialization رد شود، دلیل امن و دقیق نمایش داده می‌شود.
- Regressionهای جدید: Host detail redaction/bounds/model identity؛ App runtime status propagation؛ UI detail precedence.
- UI checks روی HEAD 2779b0b — run 50988440176: success؛ قراردادها، TypeScript/JavaScript، 204 تست و production build موفق.
- **هنوز در انتظار:** Voice Live Transport Verification run 50988435373 روی commit cca4874 و Windows Desktop Installer run 50988440251 روی commit 2779b0b در حال اجرا هستند. این اصلاح فقط diagnostic visibility را تضمین می‌کند؛ تأیید اتصال واقعی Gemini و Eye/Audio روی Windows همچنان لازم است.

**Shared Gemini Live startup deadline — GPT-6، 2026-12-22**
- علت ناهماهنگی تازه: UI فقط 36 ثانیه برای Ready شدن منتظر می‌ماند، درحالی‌که Host برای هر مدل/کلید تلاش مستقل با مهلت‌های اتصال و Setup جداگانه انجام می‌داد؛ بنابراین UI می‌توانست پیش از پایان تلاش‌های واقعی Host شکست کاذب اعلام کند و زنجیرهٔ مدل/کلید نیز سقف زمانی کل نداشت.
- اصلاح Host: بودجهٔ واحد 75 ثانیه‌ای برای تمام زنجیرهٔ مورد تأیید مالک `gemini-live-1 → gemini-4-live → gemini-3.8-live`؛ زمان باقی‌مانده به هر تلاش داده می‌شود و WebSocket connect، Setup، audio activation و انتظار پاسخ شروع همگی از همان deadline تبعیت می‌کنند. با پایان بودجه، تلاش‌های باقی‌مانده صریحاً متوقف و علت اتمام deadline به خطای امن افزوده می‌شود.
- reconnect نشست فعال همچنان timeout مستقل و قبلی خود را دارد؛ محدودیت جدید فقط برای startup اولیه است و مدل وسط Session تغییر نمی‌کند.
- UI helper مشترک Voice و Eye از 36 به 90 ثانیه افزایش یافت تا Host بتواند deadline و زمان cleanup خود را کامل کند؛ تست جدید تأیید می‌کند نشست در ثانیهٔ 80 هم پیش از timeout UI به Ready می‌رسد.
- تست‌های Host برای زنجیرهٔ مدل و محاسبهٔ بودجه، تست Bridge برای محدودسازی هر فاز به deadline مشترک، تست‌های consent/cancellation و تست مهاجرت تنظیمات موفق شدند. **Voice Live Transport Verification run 51006547584 روی commit `76a974e`: success؛ هر دو Job ویندوز و Ubuntu سبز.** UI checks run 51005349240 و Secret Lifecycle run 51005349174 روی commit کد `c2a82d6`: success.
- **باقی‌مانده:** Windows Desktop Installer run 51005829044 روی commit `ef32751` در آخرین بررسی همچنان در تست‌های Bootstrap بود؛ مراحل preflight، Host compile/test و Host IPC تا آن مرحله موفق شده‌اند. اتصال واقعی Kira نصب‌شده با کلید/پروژهٔ فعلی Google و سخت‌افزار صوتی روی دستگاه مالک هنوز قابل‌دسترسی یا تأیید نشده است؛ این باگ را به‌عنوان Live/Windows runtime verified نبندید.

**One-shot desktop screenshot vs continuous Eye Live — GPT-6، 2026-12-22**
- علت دقیق پیام «Eye Vision is off» در مسیر ابزار `desktop_screenshot`: منبع Capture در `rust/kira_host/src/bootstrap.rs` پیش از `capture_frame`، تنظیم `desktop_vision_enabled` را بررسی می‌کرد و یک Snapshot صریح را به اشتباه به مجوز Continuous Eye گره زده بود. مسیر `vision.capture_attachment` نیز همین اشتباه را با `require_eye_mode_enabled` تکرار می‌کرد؛ درحالی‌که `capture.rs` برای هر درخواست Snapshot مجوز یک‌بارمصرف `Purpose::Snapshot` را صادر و سپس revoke می‌کند.
- اصلاح Host: هر دو گیت وابسته به Eye از مسیرهای one-shot حذف شدند. `desktop_screenshot` همچنان فقط برای Kira ثبت است و Capture worker همچنان foreground-window، allowlist/blocklist و سیاست پنجره‌های حساس را اعمال می‌کند. IPC پیوست دستی نیز همچنان `user_confirmed=true` می‌خواهد. این تغییر Eye Mode را روشن نمی‌کند و Live sharing را شروع نمی‌کند.
- راهنمای `ScreenshotTools` اکنون صریحاً می‌گوید درخواست صریح «اسکرین‌شات بگیر/بفرست/نشان بده» یک Snapshot واحد است و باید حتی با Eye خاموش یک‌بار اجرا شود؛ سؤال عمومی دربارهٔ صفحه به‌تنهایی مجوز Capture نیست. متن راهنما بین نمایش تصویر برای مالک و توانایی دیدن تصویر توسط Provider فعال تفاوت می‌گذارد.
- تحویل تصویر به Chat: پس از موفقیت `desktop_screenshot`، Host یک رویداد scoped به Kira/session/request منتشر می‌کند. رویداد فقط PNG موفق، Base64 معتبر و محدودشده به ۸ MiB (هم‌اندازهٔ سقف تصویر ابزار مدل) را می‌پذیرد؛ UI run، character و session فعال را دوباره اعتبارسنجی می‌کند و تصویر را به‌شکل پیام تصویری موقت در Chat نمایش می‌دهد. تصویر در transcript دائمی ذخیره نمی‌شود.
- دکمهٔ Snapshot پایین Chat و IPC `vision.capture_attachment` نیز مستقل از Eye Live هستند؛ `captureAvailable` حالا فقط دسترسی سرویس Capture را نشان می‌دهد. وضعیت دکمه/حالت Live همچنان جداگانه از Eye setting استفاده می‌کند.
- Regressionهای اضافه‌شده: جدایی Snapshot از Eye در ScreenshotTools guidance؛ کانال جداگانهٔ `ToolObserver` برای باینری تصویر بدون Base64 در متن progress/model؛ دو تست Host برای تحویل امن تصویر؛ دو تست `kira-chat` برای عبور تصویر از Tool Loop به Observer و حفظ آن حتی در Provider غیرتصویری؛ تطبیق request/character/session و اعتبار PNG در UI؛ نمایش inline تصویر در Chat.
- **CI تأییدشده:** UI checks run `50991272460` روی commit `87ffbc9`: success؛ 208 تست UI، TypeScript/JavaScript typecheck و production build موفق.
- Gemini Provider Reliability run `50990773726` روی commit `625ee3a`: هر دو runner ویندوز و Ubuntu موفق؛ شامل تمام 60 تست `kira-chat` و قرارداد Observer/Tool Loop.
- Eye Vision Runtime Verification run `50991366867` روی HEAD `9ec070f`: Ubuntu موفق؛ Host compile، 6 تست Vision runtime، 2 تست Host screenshot delivery، 1 تست Screenshot guidance و 60 تست `kira-chat` موفق. Windows نیز Host compile را موفق گذرانده؛ تست‌های runtime و screenshot delivery هنوز در حال اجرا هستند.
- **هنوز تأیید لازم است:** Windows Desktop Installer run `50991272275` pending و بدون Job شروع‌شده است. اجرای واقعی روی نصب Windows مالک باید درخواست «اسکرین‌شات بگیر و بفرست» را با Eye خاموش، نمایش PNG در Chat، حفظ privacy refusal برای پنجرهٔ حساس و عدم روشن‌شدن Eye/Live تأیید کند.

- **UI CI:** run `50991272460` روی commit `87ffbc9`: success؛ 208 تست UI، TypeScript/JavaScript typecheck و production build موفق.
- **Gemini Provider Reliability:** run `50990773726` روی commit `625ee3a`: Windows و Ubuntu هر دو success؛ کل 60 تست `kira-chat` روی هر دو سیستم‌عامل پاس شد، شامل قرارداد Observer/Tool Loop.
- **Eye Vision Runtime Verification:** run `50991366867` روی commit `9ec070f`: Windows و Ubuntu هر دو success. در هر سیستم‌عامل Host compile، 6 تست Vision runtime، 2 تست Host screenshot delivery، 1 تست Screenshot guidance و 60 تست `kira-chat` همگی پاس شدند.
- **Desktop Pointer Regression:** run `50990868805` روی commit `6e04062`: success.
- **Installer:** Windows Desktop Installer run `50991272275` هنوز pending و بدون Job شروع‌شده است؛ یک Installer قدیمی‌تر در run `50990731774` هنوز روی commit قبلی در حال اجرا بود. Compile و تست‌های هدفمند Windows سبز شده‌اند، اما نصب/اجرای واقعی Kira روی دستگاه مالک هنوز تأیید نشده است.
- **Owner acceptance باقی‌مانده:** پس از دریافت build نصب‌شده، یک بار درخواست «اسکرین‌شات بگیر و بفرست» را با Eye خاموش اجرا و نمایش واقعی PNG در Chat را بررسی کن؛ پنجرهٔ حساس باید همچنان طبق Privacy رد شود و Eye/Live نباید خودکار روشن شود.
### BUG-111 — Screenshot attachment event is not registered in the canonical UI Bridge
**Severity: Major | Status: [~] source fix committed; Eye Vision Windows/Ubuntu CI green; full Windows Installer and owner reproduction pending | 2026-12-22**

**Observed behavior**
The `desktop_screenshot` attempt visibly minimized Kira and restored it again, then returned `The foreground window is blocked by the privacy policy`. The earlier PNG delivery failure was a separate Bridge-contract issue.

**Confirmed root causes**
- `rust/kira_host/src/chat/worker.rs` publishes `chat.screenshot_attachment` after a successful screenshot tool result, and `ui/src/chat/ChatWorkspace.jsx` consumes it with Kira/request/session checks.
- The canonical event registry, `kira/ui_bridge/ui-bridge-v1.schema.json` (`x-kira-events`), did not contain `chat.screenshot_attachment`; the generated `ui/src/bridge/contracts.ts` union was missing it too. The event therefore had no canonical Bridge registration.
- `rust/kira_host/src/bootstrap.rs` called `StepAside::own_window()` before the snapshot. `rust/kira_host/src/capture.rs` implemented this by minimizing Kira, waiting for another app to become foreground, then restoring Kira. The Capture worker consequently evaluated the app behind Kira against the privacy policy; a protected foreground app was correctly rejected. This also changed the owner's desktop state just to prepare a screenshot.
- The screenshot tool guidance did not explicitly forbid minimizing/hiding Kira. A screenshot is meant to capture the current screen state without changing foreground focus.

**Fix committed**
- Added `chat.screenshot_attachment` to the canonical `x-kira-events` registry and regenerated the `BridgeEventType` union.
- Added a contract regression asserting schema registration, generated type presence, Host publication and Chat consumption.
- Updated `ScreenshotTools` guidance to capture the current screen as-is and prohibit scrolling/navigation/zoom/tab/window changes unless explicitly requested; added a guidance regression.
- Removed `StepAside` and its call from the screenshot path. Kira remains visible and foreground focus is not changed; the existing foreground/allowlist/blocklist/sensitive-window privacy policy remains active.
- Added a guidance regression for the no-minimize invariant and documented the behavior in `docs/DESKTOP_SCREENSHOT_FLOW.md`.
- Split the former generic privacy-denied result into safe diagnostic classes: selected-monitor mismatch, blocked foreground window, another protected window on the monitor, foreground change during capture and unidentified window. No window title, executable path or screenshot pixels are added to diagnostics.
- Confirmed limitation: the current full-monitor scan is not occlusion-aware. A protected app behind Kira may still be treated as visible and deny the capture. Kira's guidance now relays the actual safe reason and forbids misattributing it to Windows capture permissions or Gemini Live.

**Verification still required**
- Eye Vision Runtime Verification run `51004630966` on commit `a5b03c1`: **Windows and Ubuntu succeeded**. Both compiled `kira-host`, passed the Capture denial classification tests, screenshot Chat-delivery regressions and one-shot-vs-Eye guidance regression.
- UI checks run `51005349240` on commit `c2a82d6`: success; TypeScript/JavaScript checks, UI tests and production build passed.
- Full Windows Desktop Installer run `51004083235` on commit `c138ea8` failed in the unrelated existing test `vision_live::screenshot_library_tests::screenshot_library_returns_empty_when_missing_and_rejects_non_png` (314 passed, 1 failed, 1 ignored). The latest Installer run `51005829044` is still in progress; do not treat the Eye workflow as proof of full installer success.
- Run the Host/Windows screenshot delivery workflow and verify on the owner's Windows installation.
- On the owner's Windows install, request one screenshot with Eye off; verify that Kira remains visible, the screen is not scrolled or switched, the PNG renders in Chat and Library, no Eye/Live/microphone state is enabled, and genuinely sensitive-window capture remains denied.
  
### BUG-112 — Updater cannot gracefully close Kira before updating
**Severity: Major | Status: [a] — source + Windows helper/Tauri CI verified; only owner-installed Windows acceptance remains (2026-12-23)**

**Observed behavior**
The updater detected `kira-desktop.exe` but only asked the owner to close Kira manually, then waited in an unbounded loop. Closing the main window could also hide Kira to the tray instead of exiting the process.

**Confirmed root causes**
- `update_kira.bat` had no close request; `tasklist` was used only to detect the process and a manual wait loop followed.
- The Tauri main-window close handler honors `close_to_tray`; the Companion close handler hides itself. Neither behavior guarantees process exit for an updater.
- A force-close may interrupt active writes and lose unsaved work, so it must never run automatically; the owner must explicitly approve it after the graceful timeout.

**Fix committed**
- Added `scripts/request-kira-shutdown.ps1`: it writes an owner-local marker and sends `WM_CLOSE` to top-level windows owned by each Kira process.
- The Tauri main-window close handler recognizes only the exact marker and exits the app even when `close_to_tray` is enabled. Normal user close behavior is unchanged.
- `update_kira.bat` waits up to 15 seconds for graceful exit and removes the marker before offering a force-close. It warns that unsaved work may be lost and asks for an explicit Y/N decision. N cancels the update and leaves Kira running; Y runs `taskkill /IM kira-desktop.exe /T /F`, then verifies process exit for up to five seconds. The force-close is never automatic.
- Added a regression test for exact marker matching.

**Owner Windows acceptance remaining (implementation and agent-runnable checks are complete)**
- Windows updater helper smoke run `51005829044` (commit `ef32751`) passed: PowerShell parser, C# Win32 helper compile, no-running-Kira path, timeout, explicit Y/N approval order, decline route and exactly one force-close command.
- Windows Tauri/IPC verification run `51004083143` succeeded; its Windows job passed `updater_shutdown_tests::updater_shutdown_requires_the_exact_owner_marker` with 26 tests passed, 0 failed.
- Windows Tauri marker regression passed in Installer run `51184470515` on source HEAD `de82dfaf`: `updater_shutdown_requires_the_exact_owner_marker`, 26 passed / 0 failed. The same full Windows Installer run completed successfully.
- Newer full Installer run `51187629832` failed in a separate `kira-app` memory-embedding test (`memory_embedding_provider_indexes_and_query_failure_falls_back_to_lexical`), not in updater code. Keep the latest full-CI status red until that failure is resolved/reproduced; it does not invalidate the successful updater-specific evidence above.
- Owner Windows acceptance only: run the updater with both `close_to_tray=false` and `close_to_tray=true`; verify the main and Companion windows close gracefully and the updater proceeds.
- Simulate an unresponsive/older build: decline force-close and verify Kira remains running and the update is cancelled; separately approve force-close and verify the process tree exits before update continues.

کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.

### BUG-110 — مدل وضعیت واقعی Eye Vision / Gemini Live را نمی‌شناسد و قابلیت موجود را انکار می‌کند
**شدت: Major | وضعیت: [~] Runtime truth در سورس پیاده شده؛ تأیید کامل CI و Windows Runtime باقی است | 2026-12-22**

**مکان‌های بررسی**
- `rust/kira_host/src/chat.rs` — ساخت System Prompt و فهرست ابزارهای در دسترس مدل در هر Turn.
- `rust/kira_host/src/vision_live.rs` — وضعیت واقعی Vision Live، خطاها و چرخهٔ عمر Worker.
- `ui/src/chat/ChatWorkspace.jsx` — فعال‌سازی Eye، شروع Voice Live و سپس Vision Live.
- مسیرهای Voice Live و ToolPortهای ثبت‌شده در Host — منبع حقیقت وضعیت نشست و قابلیت‌ها.

**رفتار مشاهده‌شده**
پس از آن‌که مالک Eye Vision را روشن کرد و از کیرا پرسید «الان ریل‌تایمت فعاله؟»، مدل ابتدا بدون بررسی Runtime ادعا کرد قابلیت Real-time و Vision در این Runtime وجود ندارد و ابزار/کانال آن متصل نیست. پس از تصحیح صریح کاربر که منظورش اسکرین‌شات نیست و دید زنده است، مدل دوباره گفت ورودی ویدیو دریافت نمی‌کند و فقط متن می‌بیند. سپس پاسخ‌دهی با `HTTP 503 UNAVAILABLE` متوقف شد.

**علت ریشه‌ای — تأیید شد با بازبینی مسیر Production، 2026-12-21**
- `RuntimeDiagnosticsTools::open` و `system_guidance` فقط وقتی ابزار/راهنمای تشخیصی را به مدل می‌دهند که `ObservationPlan::resolve` متن پیام را تشخیصی تشخیص دهد.
- سؤال طبیعی «الان ریل تایمت فعاله؟» فاقد self-reference و محرک‌های تشخیصی شناخته‌شده بود؛ بنابراین هیچ ابزار تشخیصی و هیچ وضعیت Self-Observation به مدل داده نمی‌شد.
- فرمان موجود `vision.live_status` نیز فقط `running` و `last_error` را برمی‌گرداند؛ وضعیت Eye setting، آماده‌بودن Voice/Route و اثبات تحویل فریم را یکجا ارائه نمی‌کرد.
- در نتیجه مدل در نبود شواهد Runtime، محدودیت ذاتی برای خود استنتاج کرد و نادرست گفت این Runtime اصلاً کانال Real-time/Vision ندارد.
- HTTP 503 شکست سرویس/Transport است و به‌تنهایی اثبات نمی‌کند Eye Vision خاموش یا فاقد پشتیبانی است.
- این Finding با BUG-109 (مجوز تغییر Protected Settings) متفاوت است: BUG-110 دربارهٔ آگاهی مدل از قابلیت و وضعیت پس از فعال‌سازی است، نه مجوز روشن‌کردن Eye.

**اثر**
- مدل قابلیت واقعی محصول را انکار می‌کند و اطلاعات نادرست دربارهٔ معماری و دسترسی‌های خودش می‌دهد.
- کاربر نمی‌تواند بفهمد نشست واقعاً فعال است، در حال اتصال است، قطع شده یا ارسال فریم شکست خورده است.
- پاسخ نامعتبر ممکن است کاربر را به عیب‌یابی اشتباهِ Screenshot/Privacy هدایت کند و خطای 503 را از علت اصلی پنهان کند.

**تسک اصلاح**
1. یک منبع حقیقت read-only برای وضعیت Eye Mode، Voice Live، Vision Live، مدل/Route فعال، مرحلهٔ اتصال و آخرین خطای امن تعریف یا از Handleهای موجود expose کنید؛ Runtime یا State Store موازی نسازید.
2. وضعیت خلاصه و به‌روز را در هر Turn به مدل بدهید یا ابزار تشخیصی صریحی در ToolPort موجود ثبت کنید تا مدل پیش از ادعای فعال/غیرفعال بودن، وضعیت را بخواند.
3. قابلیت‌های واقعی همان Character/Session را از Registry جاری ابزارها به مدل معرفی کنید؛ راهنمای ثابت یا حدس مدل نباید جایگزین وضعیت Runtime شود.
4. اگر وضعیت در دسترس نیست، قدیمی است یا ابزار شکست می‌خورد، مدل باید عدم قطعیت را صریح بگوید و هرگز وجود/عدم وجود قابلیت را از خودش نتیجه نگیرد.
5. شکست 503 را به‌عنوان خطای Provider/Transport با کد پایدار و safe message ثبت و به مدل بازگردانید؛ خطا نباید به ادعای «این Runtime اصلاً Vision ندارد» تبدیل شود. سیاست retry/failover فقط در مالکیت مسیر Voice Live و بدون تعویض مدل وسط نشست باقی بماند.
6. متن‌های راهنمای Chat را طوری اصلاح کنید که مدل هرگز ادعا نکند اسکرین‌شات تنها مسیر دید است، مگر آن‌که Runtime واقعاً همین محدودیت را گزارش کرده باشد.

**پیاده‌سازی ثبت‌شده — GPT-6، 2026-12-21**
- `rust/kira_host/src/vision_live.rs`: منبع اصلی وضعیت اکنون تعداد فریم‌های پذیرفته‌شده توسط Gemini Live، زمان آخرین فریم و cadence/heartbeat موردانتظار را نگه می‌دارد؛ فرمان `vision.live_status` نیز این فیلدها را برمی‌گرداند.
- `rust/kira_host/src/vision_runtime.rs`: Factory مستقلِ فقط‌خواندنی، Snapshot فعلی Eye Mode، Capture availability، Voice phase/route، وضعیت Worker و شمارندهٔ فریم را از Handleهای موجود می‌خواند و راهنمای Runtime را در هر Turn کیرا تزریق می‌کند؛ این مسیر به طبقه‌بندی Keyword وابسته نیست و Runtime/Worker/Store موازی نمی‌سازد.
- راهنمای مدل Stateهای `active`، `starting_no_frame_yet`، `stalled`، `not_started`، `connecting`، `disabled`، `capture_unavailable`، `error` و `status_unknown` را از هم جدا می‌کند. فعال‌بودن تنها وقتی گزارش می‌شود که آخرین فریم پذیرفته‌شده حداکثر در دو برابر بازهٔ heartbeat موردانتظار باشد؛ فریم کهنه دیگر به‌عنوان جریان فعال معرفی نمی‌شود. مدل حق ندارد از روی هویت خودش نبود Vision را نتیجه بگیرد یا بدون دریافت پیکسل، محتوای صفحه را حدس بزند؛ 503 نیز از وضعیت Eye جدا شده است.
- `rust/kira_host/src/bootstrap.rs` و `lib.rs`: Factory جدید به Composition Root و Host crate متصل شده است.
- Regressionهای جدید در `vision_runtime.rs` پاسخ فعال را به پذیرش فریم در همان Run و تازگی آن وابسته می‌کنند، وضعیت‌های disabled/unavailable/connecting/error/unknown/stalled را تفکیک می‌کنند، تزریق Snapshot برای سؤال فارسی بدون Keyword Gate را پوشش می‌دهند و عدم افشای این راهنمای Kira به Ren را بررسی می‌کنند.
- `.github/workflows/eye-vision-runtime.yml`: Workflow دائمی هدفمند روی Runnerهای Windows و Ubuntu اضافه شده تا `cargo check -p kira-host` و تست‌های `vision_runtime::tests` را اجرا کند.
- **وضعیت تأیید — 2026-12-22:** vision_runtime.rs اکنون 6 Regression دارد و Eye Vision Runtime run 50842079556 روی Windows، هم Host compile و هم vision_runtime::tests را با موفقیت اجرا کرد. Job Ubuntu همان Run به‌علت نبود libasound2-dev fail شد؛ Workflow فعلی مرحلهٔ نصب pkg-config libasound2-dev دارد، اما پس از این تغییر هنوز Run تازه‌ای ثبت نشده است. UI rollback در commit 7627244 و UI checks 50899047756 سبز است. Windows Desktop Installer روی HEAD جدید 50899048545 هنوز pending است. Runtime acceptance روی Windows مالک (واقعاً دریافت فریم، heartbeat تازه، Live و status response) انجام نشده است.

**معیار پذیرش**
- با Eye خاموش، مدل وضعیت خاموش را از Runtime گزارش کند؛ با Eye روشن و Vision Live آماده، فعال‌بودن را تأیید کند.
- در حالت Connecting، Voice آماده ولی Vision متوقف، نشست قطع‌شده و خطای Capture/ارسال فریم، پاسخ‌ها هرکدام وضعیت واقعی و متمایز را منعکس کنند.
- پرسش مستقیم «الان ریل‌تایم فعاله؟» باید باعث خواندن وضعیت جاری شود؛ بدون شواهد Runtime، مدل حق ادعای فعال یا غیرفعال بودن ندارد.
- هیچ پاسخ یا System Promptی نباید بگوید قابلیت Real-time/Vision در معماری وجود ندارد، وقتی Registry/Runtime آن را ارائه می‌کند.
- 503 باید به‌عنوان شکست سرویس با علت و کد امن گزارش شود و با خاموش‌بودن Eye اشتباه نشود.
- Regression تست Host برای پاسخ مبتنی بر وضعیت Runtime، نبود وضعیت، وضعیت stale و 503 اضافه شود؛ UI/Host tests و Windows CI سبز باشند.
- تست زنده روی Windows: Eye را روشن کنید، وضعیت Live را از UI و Runtime تطبیق دهید، یک پرسش وضعیت بپرسید و اطمینان حاصل کنید پاسخ بر اساس وضعیت واقعی است.

> فقط یافته‌های فعال، ناقص یا نیازمند تأیید در این سند نگهداری می‌شوند؛ برای موارد بسته‌شده فایل جداگانه نسازید.

### BUG-119 — Chat نمی‌تواند از فریم Eye Vision فعال استفاده کند و برای سؤال دربارهٔ تصویر قبلی اسکرین‌شات را تکرار می‌کند
**Severity: Moderate | Priority: P1 | Status: [~] GPT-6 — source fixes committed; Rust/Windows verification pending, 2026-12-23 | Confidence: Confirmed by live-frame, ToolExchange and screenshot tool data flow**

**Affected paths**
- `rust/kira_host/src/vision_live.rs` — live frame worker and accepted-frame lifecycle.
- `rust/kira_host/src/vision_runtime.rs` — model-facing read-only Eye Vision guidance and tools.
- `rust/kira_host/src/screenshot_tool.rs` — one-shot screenshot tool lifecycle.
- `rust/kira_host/src/chat_tools.rs` — request/session context and tool composition.
- `rust/kira_host/src/chat/worker.rs` — request-scoped tool context and tool results.
- `rust/kira_chat/src/gateway.rs` — vision-capable route selection and image payload delivery.
- `rust/kira_chat/src/tools.rs` — tool-loop image regression and observer separation.

**Root cause**
- The Eye worker submits accepted frames only to `VoiceHandle::send_live_video_frame`; no bounded, read-only host surface exposes the freshest frame to a normal text-chat turn.
- `VisionRuntimeGuidance` explicitly says the Live stream may not be attached as pixels to a separate text-chat request. Therefore the model can know that Eye is active without receiving visual pixels in its Chat request.
- A one-shot screenshot image is attached to the current tool exchange and optionally emitted to the UI, but it is not persisted in model history or made retrievable by a follow-up turn. Asking about that earlier screenshot can therefore cause a second capture.

**Source repair committed — GPT-6, 2026-12-23**
- `VisionLiveController` keeps exactly one bounded (4 MiB) copy of the latest JPEG/PNG frame only after the existing Eye worker's Gemini Live transport accepts it. The read-only accessor applies the same two-heartbeat freshness budget, rejects stopped/stale workers, and the cache is cleared on start, stop, worker exit, capture/privacy denial and invalid frame failures.
- `VisionRuntimeGuidance` exposes `desktop_live_frame` for Kira. It returns pixels from that cached frame and never invokes Capture, starts a second worker or opens another Live session. Model guidance forbids falling back to `desktop_screenshot` when the live frame is stale/unavailable.
- A one-image screenshot cache is kept in memory per (character, session, conversation), capped at 4 MiB and 16 conversations, with a five-minute TTL. `desktop_previous_screenshot` returns the exact earlier PNG without recapture. Switching conversations, expiry, or a failed new capture cannot reuse stale pixels. Cache bytes are not written to chat history, telemetry or logs.
- `desktop_screenshot` now refuses capture unless the current owner message explicitly requests a new one-shot screenshot; common Persian/English negations are rejected. Current-screen questions use `desktop_live_frame`; references to the earlier screenshot use `desktop_previous_screenshot`.
- `ToolContext` carries a conversation ID through the request worker while retaining its backward-compatible constructor. This prevents a screenshot from one conversation being reused in another.
- `ModelGateway::run_turn` routes image-bearing tool turns only through an already-planned, permitted route with `supports_vision`; if none exists it returns `no_vision_route` instead of sending pixels to a text-only route. The UI displays a specific explanation for this error.
- Chat terminal events now clear both the local Busy state and the activity lock. Tool rows are finalized only by the authoritative terminal request event; stream completion no longer marks an in-flight tool as cancelled prematurely.

**Verification**
- Added Rust regression coverage in `vision_live.rs` for JPEG/PNG bounds, heartbeat freshness, stop clearing and privacy/capture-error invalidation.
- Added a `vision_runtime.rs` regression proving `desktop_live_frame` returns the exact image marker with no new capture.
- Added `screenshot_tool.rs` regressions for exact-byte reuse, no recapture, conversation/session isolation, TTL expiry, explicit capture intent and negated requests.
- Added `kira_chat/src/tools.rs` coverage proving a non-Google but explicitly vision-enabled route can receive image payloads, and a plan with no permitted vision route fails closed as `no_vision_route`.
- Node test `tool-progress.test.js` executed from a temporary verification copy: **6 passed, 0 failed**.
- Rust/Cargo tests, full UI typecheck/build, CI and Windows runtime were not executed in this environment. No CI run was triggered under the daily agent limit.

**Acceptance**
- Normal text-chat questions can receive pixels from the active Eye Vision stream without a new capture or a second Live session.
- A follow-up about a previous screenshot reuses its exact image bytes and does not invoke `desktop_screenshot`.
- Stale/disabled/failed Eye and expired/cross-conversation screenshots fail closed with an honest explanation.
- No image bytes are written to persistent chat history, telemetry or logs.

## نقشهٔ ادغام و مالکیت واحد

- **BUG-044** مالک واحد Self-Observation است و جزئیات BUG-097 را در خود دارد.
- **BUG-095** مالک واحد Desktop Agent و کشف/اجرای برنامه است و BUG-099 و BUG-105 در آن ادغام شده‌اند.
- شناسه‌های ادغام‌شده به‌عنوان تسک مستقل حذف شده‌اند؛ تاریخچه و معیارهای پذیرش آن‌ها در پروندهٔ اصلی حفظ شده است.
- سایر باگ‌ها مستقل مانده‌اند؛ صرف شباهت موضوعی دلیل ادغام معماری یا اجرایی نیست.

### BUG-029 — پیاده‌سازی زیرساخت در Application/Core باقی مانده و Dependency Injection ناقص است
**شدت: High | اطمینان: بالا**

**مکان**
- rust/kira_app/src/settings.rs
- rust/kira_app/src/character_profiles.rs
- rust/kira-core/src/telemetry.rs
- docs/PLATFORM_REBUILD_ARCHITECTURE.md بخش‌های Target Layers و Shared Kernel
- PROJECT_TRACKER.md قواعد مهندسی 4 تا 7

**شواهد**
- kira_app::settings علاوه بر Schema، Validation و Policy، پیاده‌سازی JSON File Repository و DPAPI/Win32 FFI را هم در خود دارد.
- SettingsRuntimeService::recover به‌صورت Concrete، JsonFileSettingsRepository و DpapiSecretStore را می‌سازد؛ در حالی که Repository و SecretStore Port تعریف شده‌اند.
- character_profiles.rs نیز JsonFileCharacterProfileRepository و FileSystemProfileDataCleaner را کنار منطق Profile نگه می‌دارد.
- فایل rust/kira-core/src/sqlite.rs در revision فعلی وجود ندارد؛ telemetry.rs همچنان Queue، File Sink، Redaction و Persistence را در Shared Kernel جا داده است.
- معماری هدف، Core را برای Primitiveها و Contractهای خنثی نگه می‌دارد و File/DPAPI/OS را Adapter زیرساختی می‌داند.

**بازممیزی سورس 2026-12-22:** فرض‌های قدیمی این Finding دیگر درست نیستند. Settings schema/service در kira_app باقی مانده، اما File/DPAPI concrete adapter به rust/kira_host/src/settings_runtime.rs منتقل شده است؛ character_profiles.rs فقط Domain/Registry و submoduleهای error/normalization/runtime را نگه می‌دارد و Repository/Cleanup concrete در آن یافت نشد. Telemetry نیز به سه مرز تقسیم شده: Event contract/redaction در kira-core، bounded queue/worker در kira_app::telemetry_runtime و JSONL sink در kira_host::telemetry_file.rs. بنابراین شکاف اصلیِ ثبت‌شده در نسخهٔ قبلی تا حد زیادی رفع شده است. باقی‌مانده: audit کامل dependency_rules، اثبات Fake Repository/SecretStore/ProfileDataCleaner در composition واقعی، و Regressionهای Queue/Sink/Shutdown روی HEAD جاری. برآورد سورس: 90%.
**اثر**
- Application/Core به جزئیات سیستم‌عامل، File/DPAPI و Telemetry نزدیک‌تر از حد لازم می‌شود.
- تست Application با Fake Adapter، جایگزینی Persistence و اجرای Domainها در محیط‌های مستقل دشوارتر می‌شود.
- تغییر Adapter می‌تواند سطحی بزرگ‌تر از مالک واقعی تغییر را درگیر کند.

**تسک اصلاح**
1. SettingsRepository، SecretStore و ProfileDataCleaner را به Portهای قابل تزریق تبدیل کنید و Concrete Adapterها را در Host/Infrastructure قرار دهید.
2. نوع‌های Domain و Schema را در App نگه دارید؛ DPAPI و File IO را از آن خارج کنید.
3. SQLite persistence را در owner زیرساختی فعلی نگه دارید؛ primitive یا crate موازی نسازید. دامنهٔ زندهٔ این Finding، Settings/Profile adapters و Telemetry است.
4. Telemetry Queue/File Sink را از kira-core به Diagnostics/Infrastructure منتقل کنید؛ Shared Kernel فقط Event/Clock/ID/Contractهای خنثی را نگه دارد.
5. Dependency checker را طوری گسترش دهید که وابستگی App/Core به std::fs، Win32 FFI و Driverهای Concrete را با Allowlist محدود کنترل کند.

**معیار پذیرش**
- App/Core بدون Tauri، Windows API و Driver Concrete قابل Build و تست باشد.
- پیاده‌سازی Settings/Profile با Fake Adapter تست شود.
- هیچ Persistence یا Telemetry موازی ساخته نشود؛ همان Owner فعلی حفظ شود.

### BUG-031 — Global Event Channel برای Stream پرتعداد و مستقل مناسب نیست
**شدت: Moderate | اطمینان: بالا برای ساختار؛ نیازمند اندازه‌گیری برای اثر کارایی**

**مکان**
- ui/src-tauri/src/main.rs::start_event_forwarder
- rust/kira_host/src/bootstrap.rs محل ساخت EventHub
- ui/src/bridge/tauri-ipc.js::subscribeEvents

**شواهد**
- در revision فعلی Event Forwarder با host.drain_events_wait و Condvar منتظر می‌ماند؛ polling ثابت ۲۰ms حذف شده است.
- رویدادها با app.emit روی Global Event Channel فرستاده می‌شوند؛ در نتیجه به همه Listenerهای مربوط تحویل داده می‌شوند.
- همین مسیر برای Eventهای سبک و همچنین Eventهای Stream/Chunk استفاده شده است.
- مستندات Tauri Events را برای بار کم/Notification می‌داند؛ برای داده حجیم، Throughput بالا و ترتیب تضمین‌شده، Channel را توصیه می‌کند.

**بازممیزی سورس 2026-12-20:** start_event_forwarder روی host.drain_events_wait و Condvar منتظر می‌ماند و با wake_events بیدار می‌شود. بخش Polling ثابت رفع شده است. باقی‌ماندهٔ واقعی: تحویل هنوز با app.emit(EVENT_CHANNEL, envelope) روی Global Event انجام می‌شود؛ Tauri Channel اختصاصی هر Request، backpressure و resync/ordering مستقل هنوز پیاده نشده‌اند.
**اثر قابل انتظار**
- ارسال Chunkهای متعدد به‌شکل Global JSON Event ممکن است Serialization و Fan-out غیرضروری ایجاد کند و تضمین ترتیب پردازش Listenerهای Async را دشوار کند.
- سطح دریافت Event از نیاز Companion گسترده‌تر است؛ فعلاً Companion در کد UI با Polling دوره‌ای کار می‌کند و Listener Stream ندارد، بنابراین این مورد به‌خودی‌خود اثبات افشای داده نیست.

**تسک اصلاح**
1. Eventهای Notification/State کم‌حجم را از Streamهای پرتعداد جدا کنید.
2. برای Stream هر Request از Tauri Channel اختصاصی و Ordered استفاده کنید؛ Eventهای عمومی فقط برای اعلان‌های کم‌حجم باقی بمانند.
3. مسیر Condvar/Wakeup فعلی را حفظ کنید؛ هیچ fixed polling loop جدیدی اضافه نشود.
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
- domain-panels.tsx را به Panelهای جدا برای Character، Provider/Route، Vision، Voice و سایر Domainهای موجود تقسیم کنید.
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
**شدت: Moderate | وضعیت: سورس اصلی انتقال انجام شده؛ Regression/CI نهایی باقی | اطمینان: بالا**

**ممیزی سورس 2026-12-22**
- rust/kira-core/src/telemetry.rs اکنون فقط قرارداد خنثی RuntimeEvent و Redaction را نگه می‌دارد؛ Queue، Thread و Sink installation دیگر در Kernel نیستند.
- rust/kira_app/src/telemetry_runtime.rs مالک bounded queue، Worker و اتصال Sink است؛ Producerها non-blocking هستند.
- rust/kira_host/src/telemetry_file.rs مالک JSONL persistence و bounded file sink است.
- بنابراین ادعای قدیمی این پرونده که QUEUE_CAPACITY, SENDER, Worker و flush در Core هستند، برای HEAD فعلی نادرست است.

**اثر/معیار پذیرش باقی‌مانده**
- مرز Contract / Application collector / Host sink اکنون در سورس جدا شده است.
- تست Queue Full، Sink failure، redaction و bounded shutdown باید روی HEAD فعلی اجرا شوند؛ dependency checker نیز باید ممنوعیت وابستگی Domain به File/Thread/Sink concrete را enforce کند.
- تا ثبت CI جدید، این Finding را از فهرست فعال حذف نکنید؛ برآورد پیشرفت سورس 95% است.

### BUG-043 — تفکیک Run Engine در Harness Core به اجزای داخلی با حفظ یک Run Authority
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira_harness_core/src/engine.rs — **593 خط، حدود 20.3 KB در HEAD فعلی**
- rust/kira_harness_core/src/lib.rs
- rust/kira_capability و rust/kira_kode مصرف‌کنندگان فعلی

**شواهد ممیزی 2026-12-22 — پیشرفت حدود 50%**
- engine.rs از حدود 1,089 به 593 خط کاهش یافته و lib.rs حدود 265 خط است؛ یک Run Authority حفظ شده است.
- با این حال Model/Transition/Approval/Engine Loop هنوز به Submoduleهای داخلی مستقل استخراج نشده‌اند و چند مسئولیت همچنان در Engine جمع‌اند.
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

**ممیزی CI جدید — 2026-12-22:** Run قدیمی 50646387060 روی abc81c12 سبز بود، اما دیگر HEAD فعلی را پوشش نمی‌دهد. روی 766686e، Desktop Pointer Regression 50896930506 و Secret Lifecycle 50896930618 سبز شدند؛ Windows Installer 50896930609 روی 766686e در Product Rust/Host tests شکست خورد: 293 passed, 1 failed, 1 ignored؛ تنها failure، mismatch تست startup cancellation بود (NotReady در برابر انتظار LiveInitializationFailed). Run 50899048545 روی 7627244 پیش از شروع Job cancelled شد؛ Run 50899803282 روی همان کد، در آخرین بررسی pending و بدون Job است. بنابراین Full Installer/Bootstrap و اندازه‌گیری جدید BUG-044 روی HEAD جاری هنوز تأیید نشده؛ پذیرش واقعی میکروفون نیز همچنان غیرفعال به درخواست مالک است.

**وضعیت نهایی CI — 2026-12-20 (بر این یادداشت بر تمام وضعیت‌های تاریخی pending در ادامه اولویت دارد):** Windows Installer run [50646387060](https://github.com/alizesta/Kira/actions/runs/50646387060) روی `abc81c12` تمام مراحل را با موفقیت گذراند؛ Bootstrap برابر 19/19 و بدون `0xc0000005` بود. اندازه‌گیری‌های p50/p95/p99 در خلاصهٔ مدیریتی ثبت شده‌اند. **کدنویسی، تست‌های قابل‌اجرا و Full Installer CI تکمیل‌اند؛ فقط تست واقعی دستگاه صوتی/میکروفون روی Windows مالک باقی است.** این پذیرش تا فعال‌سازی صریح مالک در `LOCAL_TESTER.md` متوقف است.
- **تست مالک روی Windows: [d] غیرفعال به درخواست مالک (2026-12-20).** پس از سبزشدن Full Windows Installer CI و اعلام فعال‌سازی، فقط تست واقعی دستگاه صوتی/میکروفون و رفتار نسخهٔ نصب‌شده را اجرا کنید؛ تا آن زمان اجرا ممنوع است.
**به‌روزرسانی Root Cause و اجرای Windows — 2026-12-20**
- Stack Trace واقعی نشان داد `0xc0000005` از CPAL 0.16 / WASAPI می‌آید: `IMMDeviceEnumerator::GetDefaultAudioEndpoint` روی COM apartmentای فراخوانی می‌شد که با خروج Thread اولیهٔ DeviceInventory از بین رفته بود. این Crash ناشی از ترتیب Drop کردن Host/Runtime نبود؛ فرض قبلی دربارهٔ Drop نادرست بود.
- Commit `50dad24c` (بر پایهٔ `bb2bb714`) یک مالک CPAL/WASAPI با عمر فرایند ایجاد می‌کند و Enumeration ویندوز را از طریق کانال محدود و همان Thread انجام می‌دهد؛ Host restart دیگر مالک COM را از بین نمی‌برد. تست `cpal_wasapi_owner_survives_service_restart` نیز پس از توقف سرویس اول، سرویس دوم را اجرا و موجودبودن Snapshot را الزام می‌کند.
- Windows run `50590429840` روی commit `7a162204` کامل و سبز شد: Build باینری Bootstrap، تست WASAPI owner restart (۱/۱)، کل Bootstrap suite (۱۹/۱۹)، و تست Attachment restart با ProcDump (۱/۱، خروجی فرایند `0x00000000`). این نتیجه با run جدیدتر `50593581533` تقویت شد: Bootstrap **19/19**، Kode lifecycle **7/7** و ProcDump attachment restart **1/1** موفق؛ Artifact `17352678658`.
- Full Windows Installer `50590417858` یک اجرای قدیمی است و دیگر معیار وضعیت جاری نیست. اجرای `50593592989` روی `1329701e7cca` هنوز در مرحلهٔ desktop formatting/build/tests است؛ اجرای latest-head `50594796863` روی `6205776d0f45` pending است. پس از سبزشدن Installer جدید، فقط پذیرش واقعی دستگاه/میکروفون روی Windows مالک باقی می‌ماند.
- Workflow متمرکز اجرای کل `cargo test -p kira-host --test bootstrap -- --test-threads=1` و اجرای مجزای تست attachment با ProcDump را دارد. `50593581533` هر دو را با موفقیت گذراند؛ follow-up `50594785697` نیز با موفقیت تمام شد. وضعیت سورس/Regression سبز است، اما full Installer CI و پذیرش واقعی دستگاه هنوز بازند.
- محدودیت باقی‌مانده: GitHub Runner دستگاه صوتی واقعی کاربر را ندارد؛ تست سخت‌افزار/میکروفون و رفتار نصب‌شده باید روی Windows مالک انجام شود.
**شدت: Critical | اولویت: P0 | وضعیت: WASAPI ROOT CAUSE FIXED / FULL WINDOWS INSTALLER CI GREEN / OWNER AUDIO HARDWARE ACCEPTANCE PENDING — GPT-6, 2026-12-20 | اطمینان: بالا**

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
- Existing provider round-trip tests cover tool-call request/response handling for Gemini, OpenAI-compatible and Anthropic adapters.

**Verification and acceptance still required**
1. Windows CI must pass formatting, focused tests, the full product Rust test set, Tauri bridge tests and installer build on the latest `new-main` commit.
2. The new deterministic host integration test must pass in CI. It verifies production tool-loop wiring and evidence replay, not the reasoning quality of a live LLM.
3. Run live-model checks with each supported provider: indirect timing question selects telemetry; indirect startup/crash question selects the correct OS/Kira source; unrelated conversation does not call diagnostics; unavailable evidence is reported as unavailable rather than guessed.
4. Verify real Windows Event Viewer and Kira-owned runtime/Host log reads on the target Windows installation, including redaction, bounded output and cancellation.

**Known boundary**
Hosted provider server logs (for example Google/Gemini API infrastructure) are not accessible from the local Kira process. Local diagnostics must read only Kira-owned, explicitly allowlisted logs.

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
**Latest CI verification — 2026-12-20:** Windows Installer run `50646387060` on `abc81c12` passed all steps, including full Rust product tests, Desktop/Host build and tests, UI checks/build, and installer creation. The Host guidance regression and structured-first pixel-tool-order regression both passed. The owner-run microphone acceptance remains disabled; no real hardware test was performed.

### BUG-095 — Desktop Agent قابلیت عمومی ویندوز و نمایش Tool progress در Chat
- **ممیزی CI — 2026-12-22:** Desktop Pointer Regression 50896930506 روی 766686e موفق است و تست‌های alias، named click و fast-path را اجرا کرده؛ UI checks 50899047756 روی 7627244 سبز است. Full Windows Installer 50899048545 پیش از شروع Job cancelled شد؛ Run جدیدتر 50899803282 pending و بدون Job است. Run قبلی 50896930609 در Host test به mismatch assertion مربوط به cancellation شکست خورد. پذیرش مالک روی Windows: [d] غیرفعال به درخواست مالک (2026-12-20).** چک‌لیست اجرای زندهٔ Desktop Agent، Approval/Denial، کشف و اجرای برنامه، Memory alias و UIA click به `LOCAL_TESTER.md` منتقل شد؛ prerequisite: سبزشدن latest-head Windows CI و اعلام فعال‌سازی مالک. تا آن زمان اجرا ممنوع است.,**شدت: Major | اولویت: P1 | وضعیت: SOURCE IMPLEMENTED / WINDOWS DESKTOP STEP PASSED / FINAL CI + OWNER RUNTIME PENDING | اطمینان: بالا از سورس و تست‌های Windows desktop؛ پذیرش روی سیستم مالک باقی است**,,**Wiring اصلی از ابتدا وصل بود؛ مشکل، فقدان capability و شکاف UI بود**,- `rust/kira_host/src/bootstrap.rs` — `WorkspaceTools`، `RuntimeDiagnosticsTools`، `DesktopTools` و `McpToolFactory` به یک `CompositeToolFactory` داده می‌شوند و همان Factory از طریق `ChatService::set_tools` به Chat متصل است.,- `rust/kira_host/src/chat.rs` — ابزارها در هر Turn باز می‌شوند؛ `ToolSpec`ها به Gemini می‌رسند و `run_tool_loop` نتیجهٔ function callها را اجرا می‌کند.,- `rust/kira_host/src/chat_tools.rs` — تمام مسیرهای built-in از همان Capability Authorizer و ExecutionBroker استفاده می‌کنند.,- `rust/kira_host/src/kode.rs` و `bootstrap.rs` — ApprovalBoard چت از قبل به `coding.approve` متصل بود؛ این مسیر قطع نبود. ایراد UI، swallow کردن خطا و نمایش‌ندادن Toolهای Chat معمولی بود.,,**قابلیت‌های فعلی پس از اصلاح سورس**,- `rust/kira_desktop/src/capabilities.rs` — کاتالوگ از ۷ به ۱۲ قابلیت رسیده است: snapshot/click/key/drag/scroll/open_app/type به‌علاوهٔ `desktop.processes`، `desktop.windows`، `desktop.activate_window`، `desktop.close_window` و `desktop.close_process`.,- `rust/kira_desktop/src/controller.rs` — فهرست‌های Process و Window محدود به ۱۲۸ مورد هستند. هدف‌ها با شناسهٔ نسل‌دار برگردانده می‌شوند؛ بعد از مشاهدهٔ جدید، توکن قبلی نمی‌تواند به آیتم دیگری اشاره کند. عملیات بستن پس از موفقیت cache قبلی را باطل می‌کند.,- `rust/kira_desktop/src/backend.rs` — مدل Window به HWND، PID و creation time فرایند bind می‌شود تا reuse شدن PID/HWND باعث retarget نشود.,- `rust/kira_desktop/src/windows.rs` — Processها از Tool Help و فقط از interactive session فعلی فهرست می‌شوند؛ فقط PID، نام exe و creation time نگه داشته می‌شود، نه command line یا حافظه. Windowهای top-level با عنوان/visibility فهرست می‌شوند. قبل از Activate/Close، HWND/PID و creation time دوباره بررسی می‌شوند.,- Close از `WM_CLOSE` استفاده می‌کند، حداکثر ۵ ثانیه منتظر بسته‌شدن واقعی می‌ماند و فقط پس از تأیید ناپدیدشدن همان Window یا خروج همان Process موفقیت می‌دهد. هیچ `TerminateProcess`، `taskkill /F` یا PID دلخواهی از مدل اجرا نمی‌شود. Process بدون top-level window یا برنامه‌ای که به WM_CLOSE پاسخ ندهد، خطای قابل‌مشاهده می‌دهد؛ force-kill خودکار نداریم.,- در `rust/kira_desktop/src/capabilities.rs`، فهرست‌کردن Process/Window از نوع Read است؛ Activate از سیاست Control موجود پیروی می‌کند؛ Close Window و Close Process از نوع Elevated هستند و طبق `confirmation_reason` برای هر فراخوانی به تأیید صریح مالک نیاز دارند.,- `rust/kira_host/src/desktop.rs` ابزارهای جدید را به همان ToolFactory فعلی اضافه می‌کند؛ Runtime یا Event Bus جدیدی ساخته نشده است.,,**Chat Tool progress اصلاح‌شده**,- `rust/kira_host/src/chat.rs` رویدادهای `tool_call/tool_result/tool_error/approval` را با Chat request id منتشر می‌کند.,- `ui/src/chat/tool-progress.js` و `ChatWorkspace.jsx` برای Chat عادی وضعیت ابزار را مستقل از Kode anchor نگه می‌دارند و در UI نشان می‌دهند؛ رویدادها با request id هم‌بسته می‌شوند.,- خطای `coding.approve` دیگر بی‌صدا بلعیده نمی‌شود. خطا به کاربر نشان داده می‌شود و همان Chat request از مسیر `chat.cancel_request` متوقف می‌شود.,- `ui/src/styles.css` نمایش progress را اضافه می‌کند؛ `ui/src/chat/tool-progress.test.js` تست‌های state helper را دارد.,,**اثر باقیمانده / محدودیت**,- Kode همچنان فقط Child Processهایی را مدیریت می‌کند که خودش در Workspace اجرا کرده است؛ آن را با Process Manager دسکتاپ یکی نکردیم.,- Desktop Tools طبق wiring فعلی فقط برای Character `kira` و Backend ویندوز عرضه می‌شود.,- بستن Processهایی که هیچ top-level window قابل‌بستن ندارند، عمداً fail می‌شود؛ اجرای tray-only appها باید روی Windows واقعی بررسی شود. اگر برنامه به WM_CLOSE پاسخ ندهد یا Save dialog باز کند، بعد از deadline خطا می‌گیریم و Process را force-kill نمی‌کنیم.,- هنوز Build/Test واقعی Rust روی Windows و رفتار زندهٔ WM_CLOSE/WaitForSingleObject اجرا نشده است؛ بنابراین این Bug از نظر کدنویسی پیاده‌سازی شده ولی فعلاً قابل‌بستن نیست.,,**پذیرش و verification باقی‌مانده**,1. اجرای `cargo test -p kira-desktop` و تست‌های مرتبط `kira-host` روی Windows؛ این تست‌ها در این مرحله اجرا نشده‌اند.,2. اجرای زندهٔ فهرست Process/Window و بررسی PID reuse، Activate، close یک Window، close یک Process، برنامهٔ بدون Window، Save prompt و timeout.,3. تأیید از UI که Chat عادی وضعیت Tool، انتظار Approval، success/error و لغو را نشان می‌دهد؛ تست‌های JS اضافه شده‌اند اما اجرا نشده‌اند.,4. تنها پس از این verification، وضعیت Bug به resolved و Tracker به completed تغییر کند.,,#### ادغام در BUG-095: Desktop Agent, unified app discovery, launch and colloquial/executable alias resolution (شناسهٔ قبلی BUG-099),,**Severity: Major | Priority: P1 | Status: UNIFIED TOOL + DETERMINISTIC CHAT DISPATCH IMPLEMENTED / UNVERIFIED — GPT-6, 2026-12-18 | Confidence: Confirmed from production source and owner reproduction**,,**Affected paths**,- `rust/kira_desktop/src/controller.rs` — unified `Controller::open_app` performs discovery, exact/partial matching and launch; the legacy allowlist is fallback-only.,- `rust/kira_desktop/src/capabilities.rs` — the model receives one free-form `desktop.open_app(app)` capability with `Elevated` permission.,- `rust/kira_desktop/src/backend.rs` and `windows.rs` — trusted Start Menu discovery and shortcut-bound launch.,- `rust/kira_host/src/desktop.rs` — exposes one `desktop_open_app` tool and guides model use/verification.,- `rust/kira_capability/src/authorize.rs` and `rust/kira_harness_core/src/lib.rs` — ordinary Control currently does not require explicit approval when the session is untainted.,,**Root cause**,The Desktop Agent had two disjoint model-facing paths: a fixed-list `desktop_open_app` and separate discovery/launch tools. The model repeatedly selected the legacy fixed-list tool and never initiated the newer discovery sequence, so it refused applications such as Steam. The tools existed in source but the model-facing contract encouraged the obsolete path.,,**Impact**,Kira cannot independently use the user's installed Windows applications. A user asking for an application by its ordinary name receives an allowlist refusal instead of discovery, a scoped approval request and a verified launch attempt. The current Control policy also means ordinary desktop mutations can proceed without an explicit owner confirmation.,,**Required repair**,1. Add bounded, read-only Windows application discovery from trusted OS sources. The first implementation scans user and all-users Start Menu shortcuts; extend it with validated registered-app sources so apps without shortcuts are covered. Do not expose arbitrary command lines, arguments, environment, registry data or file contents to the model.,2. Present one model-facing `desktop_open_app(app)` operation. Internally resolve the ordinary app name against bounded trusted discovery results, prefer an exact match, reject ambiguity, and revalidate the resolved target inside the Windows backend. Never pass model/user text to a shell or command line.,3. Keep discovery read-only. Treat launching an application as an externally visible OS side effect and require an explicit, per-action owner approval with a clear app identity before launch. Denial, timeout and missing approval must fail closed. Do not silently lower permission or reuse a broad session grant.,4. Wire the unified operation into the existing DesktopTools → Authorizer → ExecutionBroker → Chat tool loop. The model sees only `desktop_open_app`; discovery and target resolution stay internal. After approval and launch, verify via fresh process/window observations.,5. Add deterministic fake-backend tests for bounded results, opaque/stale IDs, ambiguity, approval/denial and launch verification; add Windows-specific tests for Start Menu and registered-app discovery, shortcut target validation, cancellation and launch. Keep the existing fixed fast-path phrases separate; do not hardcode individual applications.,6. End-to-end acceptance: with no app name or tool instruction in system prompts, a natural request to open an installed app such as Steam causes Kira to discover it, ask explicit approval naming the resolved app, launch only after approval, and verify the resulting process/window. Unknown or ambiguous apps must be reported accurately without guessing.,,**Security boundary**,No arbitrary shell/PowerShell/cmd execution, no model-supplied executable path or arguments, no elevation, no automatic force-kill, and no launch before explicit approval. Preserve existing kill switch, cancellation, bounded enumeration and current-session boundaries.,,**Source implementation — GPT-6, 2026-12-18**,- Added `desktop.discover_apps` with optional natural-language name query. Windows scans user and all-users Start Menu folders, bounded to 4,096 entries and depth 6; the model receives at most 128 sanitized names and generation-scoped opaque IDs. Query filtering happens before the 128-result cap, so a named app is not lost behind alphabetical truncation.,- Duplicate display names are preserved as separate targets so Kira can ask the user to disambiguate. The model never receives executable paths or shortcut locators.,- Added the model-facing discovery and launch operations, then unified them behind a single `desktop_open_app(app)` tool after reproducing the model's repeated selection of the legacy allowlist tool. The unified Controller now discovers internally, prefers exact display-name matches, rejects ambiguous matches, and invokes only the trusted backend launcher. The Windows backend re-canonicalizes the shortcut and verifies it remains inside a trusted Start Menu root before calling `ShellExecuteW`. No shell command, PowerShell, arbitrary executable path, or model-controlled arguments are used.,- Every desktop mutation is `Elevated`, including click/type/key/drag/scroll/window activation and the unified app launcher. The existing Authorizer/ExecutionBroker/Chat approval flow obtains explicit owner approval before discovery/launch; the approval summary includes the requested app name. The separate discovery/launch capabilities are no longer exposed to the model.,- Added Desktop fake-backend coverage for query filtering, duplicate names, opaque/stale IDs, mismatched names and kill-switch behavior; added Host tests for approval prompt identity, approval and denial, plus model guidance requiring discovery → disambiguation → approval → launch → fresh process/window verification.,- Changed: `rust/kira_desktop/{Cargo.toml,src/backend.rs,src/controller.rs,src/windows.rs,src/fake.rs,src/capabilities.rs,tests/desktop.rs}`, `rust/kira_host/src/desktop.rs`.,- **UNVERIFIED:** no Rust build or tests were run under the repository's GitHub-only policy; Windows-only ShellExecute/shortcut discovery and real approval UI have not been executed. Host tests now exercise the single `desktop_open_app(app)` call for approval and denial, but have not been run.,- Follow-up from Windows owner reproduction, GPT-6, 2026-12-18: the chat approval callback was reached, but Tauri rejected `plugin:dialog|confirm` because `ui/src-tauri/capabilities/main-window.json` granted `dialog:allow-open` and `dialog:allow-save` but omitted `dialog:allow-confirm`. Added only `dialog:allow-confirm` to the `main` window capability. The `companion` window permissions are unchanged; no shell/process permissions were added. Changed: `ui/src-tauri/capabilities/main-window.json`. Commit: `614cb51`. **UNVERIFIED:** no Tauri build or Windows approval/Steam launch test executed under AGENTS.md; owner must rebuild and verify that the prompt is shown, denial blocks launch, and approval proceeds to fresh process/window verification.,- Follow-up from owner reproduction, GPT-6, 2026-12-18: a second request such as “try again” could be answered by Gemini without any current-turn tool call; the model then invented an ACL explanation from prior conversation instead of retrying. The local fast-path table only covered a few fixed app names and did not resolve a retry against the immediately preceding user launch request. Added bounded single-step app-name parsing (including Persian “استیم رو باز کن” and English “open Steam”), plus history-aware retry that repeats only the immediately preceding user app-launch request. Chat filters the parsed action against the active ToolPort, so non-Kira characters cannot gain Desktop access. Desktop system guidance now requires current-turn tool evidence before claiming an attempt or attributing an ACL failure. The explicit Elevated owner-approval path remains mandatory. Changed: `rust/kira_chat/src/fastpath.rs`, `rust/kira_host/src/chat.rs`, `rust/kira_host/src/desktop.rs`. Commits: `3426cbe`, `fcaa506`, `ad370b9`, `d5e5d7d`, `f7e009e`.,- The owner also reported the approval popup looked like a warning even though approval correctly allowed Steam to open. The current DesktopTools path also offers a second, optional `STANDING_ACCESS_PROMPT` after an approved action; this is not the launch approval, but a separate request to suppress future per-action prompts for all mouse/keyboard desktop actions until Kira restarts or the kill switch is tripped. It must stay visually distinct and require its own affirmative Boolean result. Updated the native dialog adapter so ordinary per-action approval uses `kind: "info"`, while messages identifying `Standing access:` / `دسترسی دائمی:` retain `kind: "warning"`. Added native-platform tests for the normal approval's info style and the standing-access warning plus explicit denial. This does not auto-approve either prompt. Changed: `ui/src/platform/native-platform.js`, `ui/src/platform/native-platform.test.js`. Commits: `e8827cc`, `63567ad`, `60097ab`.,- **UNVERIFIED:** the new fast-path/history regressions, Tauri build and Windows runtime have not been run under AGENTS.md. Owner must confirm one prompt per attempt, denial prevents launch, approval opens Steam, and the returned message reflects only the actual tool result.,,**Remaining coverage gap**,- Discovery combines Start Menu `.lnk`, validated App Paths registrations (HKCU/HKLM, 32/64-bit views), current-user UWP/AppX package entries, and unregistered portable executables.
- UWP discovery uses `PackageManager.FindPackagesForUser` with an empty SID (current user only), extracts each app's display name and AUMID, and revalidates the AUMID before `AppListEntry.LaunchAsync`. Package operations run on a dedicated WinRT MTA worker with bounded waits and single-operation admission.
- Portable discovery scans common user folders, the broader current-user profile, PATH directories and local fixed drives. It is restricted to `.exe` files, depth 4, 8,192 visited entries, 2,048 entries per directory, 512 candidates and a 650 ms scan budget. Symlinks and Windows/system directories are skipped; network/removable drives are outside the current scan scope.
- Portable launch re-canonicalizes the executable, checks it remains inside a supported discovery root, and compares file size/modified-time identity captured during discovery. It never forwards arguments or invokes a shell command.
- Windows desktop unit tests now cover App Paths, UWP package-catalog access, portable discovery/revalidation, and the foreground UIA scan-to-click path. Discovery is not an exhaustive search of network/removable drives or arbitrary paths deeper than the bounded scan.,- Windows acceptance still required: discover Steam by query on the target machine; verify the owner prompt says `Steam`; deny and confirm no launch; approve and verify Steam appears in fresh process/window observations; repeat with duplicate names and stale target IDs.,,#### ادغام در BUG-095: Desktop Agent, unified app discovery, launch and colloquial/executable alias resolution (شناسهٔ قبلی BUG-105),,**Severity: Medium | Priority: P2 | Status: SOURCE REPAIR COMMITTED — FINAL WINDOWS CI / OWNER RUNTIME ACCEPTANCE PENDING — GPT-6, 2026-12-20 | Confidence: High (launcher contract, Fast Path dispatch and Runtime Memory path inspected; changes committed)**,,**Affected paths**,- `rust/kira_desktop/src/controller.rs` and `rust/kira_desktop/tests/desktop.rs` — safe executable-alias normalization and fixed legacy launcher fallback.,- `rust/kira_host/src/chat.rs` — Fast Path miss handoff, Gemini tool loop, Memory alias lookup/learning and regressions.,- `rust/kira_host/src/bootstrap.rs` — attach the existing Runtime-owned Memory handle to Chat.,- `rust/kira_host/src/desktop.rs` — model-facing ordinary-display-name guidance and approval contract.,- `rust/kira_desktop/src/windows.rs` — trusted Start Menu discovery and Paint launcher mapping (no arbitrary executable path is introduced).,,**Root cause**,- The Windows discovery path returns trusted Start Menu shortcut display names and the launcher compares the supplied `app` against those names. It does not itself understand Persian labels or all executable aliases.,- The safe legacy launcher knows the internal token `paint` and maps it to `mspaint.exe`, but previously did not normalize `mspaint` / `mspaint.exe` to `paint`; similarly for `notepad.exe` and `calc.exe`.,- Fast Path could extract a non-English app label such as `پینت` and send it unchanged to `desktop_open_app`. A trusted-discovery miss then became the final reply; Gemini did not get the original request to infer that “پینت” meant Paint.,- When Gemini handled a phrase that Fast Path could not parse, successful tool execution was not retained as a reusable alias in persistent character Memory.,,**Impact**,A user can clearly identify an app in natural language while the Windows launcher cannot match the raw string to an installed display name. The failure can also lead Kira to request an internal executable name from the user, even though the user’s intent was already clear.,,**Implemented repair**,1. A small explicit safe alias table now maps `mspaint` / `mspaint.exe` → `paint`, `notepad.exe` → `notepad`, and `calc` / `calc.exe` → `calculator`. It does not accept paths or commands and does not expand the allowlist.,2. An unknown non-English Fast Path app label is not passed raw to the OS. Kira gives Gemini the original request and conversation context and instructs it to identify the ordinary installed display name, then invoke the same `desktop_open_app` ToolPort. An ASCII Fast Path miss falls back only for the exact trusted-discovery “no match” result; owner denial, ambiguity, cancellation and real launch errors are not replayed.,3. Chat reuses the one Runtime-owned, character-scoped `MemoryHandle` already used by Kira; no parallel store or runtime is introduced. After exactly one successful `desktop_open_app` call, Kira saves the safe parsed alias and the exact natural-language request as Memory notes. It checks for an exact normalized alias before Fast Path parsing on later turns; a unique saved mapping becomes the canonical app display name and uses Fast Path without another Gemini round. Conflicting aliases, invalid strings and failed launches are not learned. A read-only process/window verification after the one launch does not suppress learning; repeated app-launch tool calls do.,4. The Elevated owner-approval boundary, trusted Start Menu shortcut validation, ambiguity refusal, kill/cancellation rules and fresh process/window verification remain in place.,,**Commits**,- [`450756b4`](https://github.com/alizesta/Kira/commit/450756b4ccac62f8fec84b1c2e366a6a7967b735) — Gemini fallback, safe executable aliases and Runtime Memory integration.,- [`b14e624b`](https://github.com/alizesta/Kira/commit/b14e624bba7c117d441d21adb46afd40cff6b558) — allow read-only post-launch verification while still requiring one successful app launch.,- [`da8c6ce`](https://github.com/alizesta/Kira/commit/da8c6ce384f31b40cb0f662e1145e74b820a7577) — persist and recall exact natural-language app requests even when the static Fast Path parser does not recognize the phrase.,,**Verification evidence**,- Latest [Desktop Pointer Regression run 50543068065](https://github.com/alizesta/Kira/actions/runs/50543068065), commit `da8c6ce`: **success**. All steps passed, including desktop unit tests, Settings schema/migration, Host desktop check, spoken Fast Path regression, UIA activation/focus-safe typing and raw-input/pointer regressions.,- [Windows Desktop Installer run 50542639985](https://github.com/alizesta/Kira/actions/runs/50542639985), parent commit `5d0869c`: completed its desktop formatting/build/test step successfully, including `cargo check -p kira-desktop -p kira-host`, focused spoken Fast Path and desktop activation/raw regressions. The full product suite and installer stages were still in progress at the time of this update.,- Latest-head [Windows Desktop Installer run 50543068130](https://github.com/alizesta/Kira/actions/runs/50543068130), commit `da8c6ce`: queued; final-head Windows compilation/full Host test result is not yet available.,- **Not yet verified:** launch of Paint in the owner’s installed Windows app and the second-request no-Gemini behavior.,,**Remaining acceptance**,1. On the installed Windows Kira build, issue a Persian/colloquial Paint request once; confirm Gemini identifies Paint, the normal owner-approval dialog appears, Paint launches and fresh process/window observation confirms the target.,2. Confirm the learned alias and exact natural-language request are stored in Kira’s existing character Memory.,3. Repeat the exact natural-language request; confirm the saved alias resolves before Gemini and runs through Fast Path without an additional model round.,4. Confirm denied, ambiguous and failed launches do not create a Memory mapping. Keep this finding active until latest-head Windows CI and owner runtime acceptance are complete.,,,**Latest Windows CI — 2026-12-19 (run 50543068130, commit da8c6ce3)**,- Desktop Pointer Regression run `50543068065` passed all desktop/settings/Host check/spoken Fast Path/UIA/raw-input steps.,- The Windows Installer workflow reached the Host library tests. One test failed because `desktop_guidance_requires_discovery_approval_and_post_launch_verification` still expects the obsolete text `ordinary display name` at `rust/kira_host/src/desktop.rs:592`.,- After reporting that assertion failure, the Host test process exited with `0xc0000005 (STATUS_ACCESS_VIOLATION)`. Fix the stale assertion first and rerun the Host library suite; investigate the access violation separately if it reproduces without the assertion failure.,- This is the current Desktop Agent CI blocker and supersedes older historical schema-fixture issue (no longer the latest CI blocker)/schema-fixture references for this run.


**ممیزی مجدد Production wiring — source 8159352ad964: اتصال chat.attach_memory(memory.clone())? در commit b0cc0e5 به Bootstrap برگشته است؛ بنابراین فرض قبلی مبنی بر قطع بودن Memory دیگر وضعیت سورس فعلی نیست. تست Desktop Pointer Regression شماره 50583163055 روی همین revision سبز شد؛ مسیر Voice/Chat باید با Host build سبز و پذیرش alias learning بررسی شود.
- Windows discovery فعلی همچنان Start Menu shortcutهای .lnk را منبع اصلی دارد؛ پوشش UWP/registered/portable apps تضمین نشده است.
- Memory alias learning باید ثابت کند فقط پس از یک launch موفق و approved ذخیره می‌شود؛ Denial، ambiguity، cancel و failure نباید learn یا retry ایجاد کنند.
- گزارش مالک درباره شکست desktop_click هنوز Root Cause ندارد؛ تا ثبت متن خطا/trace، آن را به takeover، approval یا backend خاصی نسبت ندهید.
- process/window post-launch verification باید fresh و به همان app identity bind باشد؛ click و launch نباید صرفاً از روی ارسال input موفق اعلام شوند.

**BUG-095 source follow-up — GPT-6, 2026-12-20**
- `rust/kira_host/src/chat.rs` (`942545a`): alias learning requires exactly one successful `desktop_open_app` followed by a later successful `desktop_processes` or `desktop_windows` observation whose app identity matches the requested target. A launch acknowledgement alone is not proof; unrelated, stale-order, failed or duplicate observations do not teach Memory.
- `rust/kira_desktop/src/windows.rs`: discovery now includes bounded App Paths enumeration from HKCU/HKLM in both registry views; current-user AppX/UWP enumeration through `PackageManager.FindPackagesForUser` and `Package.GetAppListEntriesAsync`; and unregistered `.exe` discovery across bounded user/fixed-drive/PATH roots. AppX targets use validated AUMIDs and `LaunchAsync`; portable targets use canonical path plus file-size/modified-time revalidation and are launched without arguments.
- Portable scan limits: depth 4, 8,192 total visited entries, 2,048 entries per directory, 512 candidates, 650 ms deadline. It skips symlinks and Windows/system directories; network and removable drives are intentionally excluded. Query matching happens before the candidate cap and can match the containing folder for generic portable launchers.
- `rust/kira_desktop/src/controller.rs`: source inspection and regression tests proved the `desktop_click` failure mode. Before the fix, a click without a fresh Controller snapshot returns `NoSnapshot`. `desktop_scan` traversed several HWNDs and called backend snapshots but did not set `Controller.last`; the backend's one-window UIA cache could also be left pointing at the last enumerated HWND. The fix clears stale state, re-captures the current foreground HWND last, rechecks foreground identity, and publishes the matching Controller snapshot. A named click after scan now succeeds; if the foreground is hidden/sensitive or was not scanned, guidance requires `desktop_snapshot`.
- `rust/kira_host/src/desktop.rs`: the model-facing click guidance now describes the foreground scan snapshot and retains coordinate clicks as a separate `desktop_mouse_click` path. The unified `desktop_open_app` contract and explicit per-action owner approval remain unchanged.
- Verification: Desktop Pointer Regression run `50602626427` on commit `584d38c` completed successfully, including desktop unit tests and Host guidance checks. Windows Desktop Installer run `50602537859` on commit `2189a00` passed step 11 (`cargo check -p kira-desktop -p kira-host`, Windows Desktop Agent unit tests, App Paths/portable tests and current-user PackageManager smoke test). That run's later product test step 17 failed only in two stale-snapshot expectations in `rust/kira_desktop/tests/desktop.rs` (`key_allowlist_focus_and_kill` and `drag_resolves_both_ends`); those tests were corrected in `584d38c` to refresh UIA snapshots after successful input/drag and restore the target before the kill-switch assertion.
- Latest source adds a bounded WinRT worker (`ee8a21e`) and refreshes the UIA stale-snapshot integration tests. Latest Windows Desktop Installer run `50602977902` is pending; its final Windows product-test result is not yet available.
- **Still open:** final latest-head Windows CI, plus owner-machine verification that Store/UWP and portable apps are discovered, owner approval gates launch, and actual UIA named clicks work on a live foreground window. Keep BUG-095 active until those acceptance checks pass.

**به‌روزرسانی وضعیت نهایی CI — 2026-12-20:** Windows Desktop Pointer Regression و Full Windows Installer run [50646387060](https://github.com/alizesta/Kira/actions/runs/50646387060) روی آخرین revision کد موفق‌اند؛ مرحلهٔ کامل Desktop/Host و تست‌های محصول نیز سبز شدند. این نتیجه، وضعیت‌های قدیمی «Installer pending» و runهای قدیمی شکست‌خورده را supersede می‌کند. Discovery مربوط به App Paths، UWP/AppX و portable، Memory alias با شرط مشاهدهٔ هم‌هویت، و اصلاح foreground snapshot برای named click در سورس موجودند. **مانع کدنویسی/CI فعلی ثبت نشده؛ فقط پذیرش زندهٔ مالک (Steam/Paint، Approval/Denial، Alias و UIA click) باقی است** و طبق درخواست مالک در `LOCAL_TESTER.md` غیرفعال است.

### BUG-113 — React shell Error Boundary discards the original UI exception
**Severity: Moderate | Priority: P2 | Status: [~] GPT-6, 2026-12-23 | Confidence: Confirmed from production UI source**

**Affected paths**
- `ui/src/App.jsx` — `ShellErrorBoundary` renders the generic fatal screen.
- `ui/src/platform/error-report.js` — the MutationObserver reports only rendered alert text.
- `rust/kira_host/src/device.rs` — `console.report` is the existing local diagnostic sink.

**Root cause**
`ShellErrorBoundary` implements `getDerivedStateFromError` but has no `componentDidCatch`. The existing reporter watches the fallback `[role="alert"]` node and records its user-facing text; it does not receive the thrown exception or React component stack. Consequently the console records only the generic Persian/English fallback and loses the information needed to identify the failing component.

**Impact**
A render-time exception replaces the whole shell with the retry screen, while the current diagnostics path cannot identify which component threw or why. The screenshot alone cannot establish whether the source is Chat, Settings, Voice, or another child component. This finding is separate from Emotion Engine: the recent Emotion change executes in the Rust chat worker and does not itself throw a React render exception.

**Required repair**
1. Add `componentDidCatch` and report a bounded exception summary plus React component stack through the existing `console.report` IPC.
2. Keep the on-screen fallback generic; do not render raw exception details to the user.
3. Preserve the existing report redaction and bounded console capacity; reporting must never throw a second UI error.
4. Add/adjust focused tests for diagnostic formatting and verify that a controlled render exception creates a useful local console entry while the user-facing screen remains generic.
5. Separate CI blocker discovered during diagnosis: UI checks run `51270345041` failed before UI tests/build because `ui/src/chat/screenshot-viewer.js` has three fresh TypeScript errors (`tabIndex` on `Element`; `closest` and `matches` on `EventTarget`). Resolve those type errors before claiming UI verification. They are not established as the cause of the displayed runtime exception.

**Source repair — GPT-6, 2026-12-23**
- `ui/src/platform/error-report.js`: `formatBoundaryError` now creates a bounded (500-character) local diagnostic from the exception name/message and React component stack.
- `ui/src/App.jsx`: `ShellErrorBoundary.componentDidCatch` sends that detail through the existing `console.report` IPC. The visible fatal screen remains generic.
- `ui/src/platform/error-report.test.js`: tests added for exception/component-stack formatting, bounds and avoiding stringification of arbitrary thrown values.
- `ui/src/chat/screenshot-viewer.js`: DOM targets are narrowed to `HTMLElement`/`Element`, repairing the three new JS typecheck errors reported by UI checks run `51270345041` on the earlier commit `ef3985dc`.
- Source commits: `a693142`, `adff52a`, `881c8d9`, `d397363`, `acce6da`, `fcc62c7`.
- Follow-up — `ae63467`, `834c448`, `e9fe1cb`, `fac1223`: add bounded JavaScript stack frames to the diagnostic, a user-triggered Copy diagnostic button on the fallback (clipboard API with WebView fallback), and an explicit `kira` scope for `console.report`. The stack fixture and test assertion separators were corrected after source review. The fatal message remains generic; only clicking Copy exposes the local diagnostic to the owner.
- **Not yet verified:** no UI tests, JS/TS typecheck or production build has been run after these changes. The prior UI check failed before tests/build on the old source; no new CI run was started under the daily CI limit. The Windows Installer run `51270345021` was still pending when inspected.

**Acceptance**
- A real Error Boundary catch is recorded through `console.snapshot` with exception name/message and a useful component stack.
- No raw details appear on the fatal screen.
- Clicking retry still attempts rendering.
- UI typecheck, tests and production build pass; Windows Installer remains subject to its own result.

### BUG-114 — ChatWorkspace با ارجاع باقی‌مانده به refreshMood در زمان Render کرش می‌کند
**Severity: Major | Priority: P1 | Status: SOURCE FIX COMMITTED / CI + RUNTIME VERIFICATION PENDING — GPT-6, 2026-12-23 | Confidence: Confirmed from exact failing render path**

**Affected paths**
- `ui/src/chat/ChatWorkspace.jsx` — stale `refreshMood()` call and undefined identifier in a `useEffect` dependency array.
- `ui/src/main.jsx` — temporary global no-op shim, now removed.

**Root cause**
Commit `75ac0a0` removed the visual mood state, its `refreshMood` callback and polling because animated mood presentation was retired. Two references were left behind in `ChatWorkspace.jsx`: `void refreshMood()` after a completed request and `refreshMood` in the dependency array of the Chat event subscription effect. JavaScript evaluates that dependency array while rendering the component; the undefined identifier therefore throws a `ReferenceError` and React replaces the shell with the generic fatal Error Boundary screen. The call site would also have failed when reached.

A later commit `74546eee` added `globalThis.refreshMood = () => {}` as a stopgap. This hid the undefined identifier globally without restoring the removed feature and was not retained.

**Repair**
- Commit `2296630af845fff9cbb8fb37abfa13368552f68e` removes the stale call and dependency from `ChatWorkspace.jsx`, and removes the temporary global shim from `main.jsx`.
- Repository-wide code search on the new commit found no remaining `refreshMood` references.

**Verification**
- UI checks run [`51273121532`](https://github.com/alizesta/Kira/actions/runs/51273121532) on source commit `2296630`: **success**. Generated bridge contracts, JavaScript/TypeScript typecheck, UI tests and production UI build all passed.
- Windows Desktop Installer run [`51273121328`](https://github.com/alizesta/Kira/actions/runs/51273121328) on the same source commit: **pending** at the latest check.
- No local UI runtime has been executed in this environment.
- Runtime acceptance: launch the newly built app, open Chat, switch conversations, complete and fail one chat request, and verify the fatal shell screen no longer appears.

**Acceptance**
- No `refreshMood` references remain in active UI source.
- UI typecheck, tests and production build pass on the fixed commit.
- Windows Installer completes successfully and a rebuilt Windows app renders Chat without the generic fatal screen.

### BUG-115 — Compaction درخواست خلاصه‌سازی را به مدل Flash-Lite منحرف می‌کند
**Severity: Moderate | Priority: P2 | Status: SOURCE FIX COMMITTED / EXECUTION VERIFICATION PENDING — GPT-6, 2026-12-23 | Confidence: Confirmed from request construction and Gemini routing code**

**Affected paths**
- `rust/kira_host/src/chat.rs` — compaction `ModelRequest` construction.
- `rust/kira_providers/src/gemini.rs` — `effective_request_model` interprets `minimal_thinking=true` as a bounded-question signal and replaces a Google route model with `gemini-flash-lite-latest`.

**Root cause**
The compaction path set `minimal_thinking: true` for a long-form summarization task. In the Gemini adapter, the same boolean is explicitly used to select Flash-Lite, a shortcut intended only for short, bounded action-status questions. This silently bypassed the user's configured Gemini route model during manual and automatic compaction. The observed provider response was HTTP 400 / `INVALID_ARGUMENT`; the provider response did not include a safe field-violation path, so that exact rejection detail cannot be proven from the surfaced message alone. The route-selection defect itself is confirmed.

**Repair**
- Commit `1ed3a03c188ab02e55c4a67dc20a58b943ede8b7` introduces `compaction_model_request`, which keeps `ReplayPolicy::ReadOnly`, the configured timeout and the compaction prompt, while setting `minimal_thinking: false`.
- `compact_messages` now uses that helper, so Gemini keeps the route's configured model instead of being redirected to Flash-Lite.
- Added a regression test asserting that long-history compaction does not set the bounded-question flag.

**Verification**
- Source re-read confirms `compact_messages` uses `compaction_model_request` and the helper sets `minimal_thinking: false`.
- No Cargo tests or local Host build were executed in this environment.
- No new CI run was started by this repair; CI budget is reserved under the daily agent limit.
- Runtime acceptance: retry manual compaction on the same conversation, verify the operation completes and reports its input/output token counts. If HTTP 400 remains, capture the sanitized `session_compaction_failed` event and the selected route/model; the provider response supplied so far contains no field path to identify a second invalid request field.

**Acceptance**
- Focused Rust test for `compaction_model_request` passes.
- Gemini compaction uses the configured route model, not Flash-Lite.
- Manual and automatic compaction complete successfully on a long conversation without losing the transcript.

### BUG-116 — حذف گفتگوی فعال، یک گفتگوی خالی جایگزین می‌سازد و حس خالی‌شدن به‌جای حذف ایجاد می‌کند
**Severity: Moderate | Priority: P2 | Status: SOURCE FIX COMMITTED / CI + WINDOWS RUNTIME VERIFICATION PENDING — GPT-6, 2026-12-23 | Confidence: Confirmed from UI lifecycle path**

**Affected path**
- `ui/src/chat/ChatWorkspace.jsx` — `trashConversation`.

**Root cause**
When the active conversation was moved to the trash, the UI first called `createConversation()` so the composer would remain populated. That inserted a new empty conversation into the visible list before the old conversation was marked `trashed`. The old record was soft-deleted correctly, but the newly created blank row made the action look like the selected conversation had merely been emptied.

**Repair**
- Commit `436db35400bc5b8ebc1d6f7ce1877cb704448195` removes the eager replacement creation.
- The UI now requires the Host acknowledgement to match both the target conversation ID and `status: "trashed"`.
- It removes the row immediately, reloads the authoritative `active/closed` list from Host, and selects an existing conversation only when one remains.
- If no conversation remains, the active selection and transcript are cleared without creating another row. A new conversation is created lazily when the user sends the next message.
- The stored conversation remains in `trashed` state; this is a recoverable trash operation, not physical erasure of the transcript.

**Verification**
- Source review confirms Host maps `chat.trash_conversation` to status `trashed`; `list_conversations` filters to the requested statuses and the UI requests only `active/closed`.
- UI Checks run triggered by commit `436db35` is queued; no local UI test/runtime was executed in this environment.
- Windows acceptance: delete the active conversation, confirm its row disappears; if another chat exists it becomes active; if it was the last chat, the list stays empty until the next message creates a new conversation. Repeat with an inactive conversation and verify the selected chat remains unchanged.

**Acceptance**
- No empty replacement row is created by deleting the active conversation.
- Trashed rows never reappear in the active/closed list after a refresh or app restart.
- Existing conversation history remains recoverable through the trash status.

### BUG-117 — Eye Vision startup silently accepts Local fallback and waits until timeout
**Severity: Moderate | Priority: P2 | Status: SOURCE FIX COMMITTED / WINDOWS RUNTIME VERIFICATION PENDING — GPT-6, 2026-12-23 | Confidence: Confirmed from Voice routing and UI startup path**

**Affected paths**
- `ui/src/chat/ChatWorkspace.jsx` — `startLive`, `waitForLiveReady`, and `toggleEye`.
- `ui/src/chat/live-status.js` — startup outcome classification.
- `rust/kira_host/src/device.rs` — `voice.command` route fallback policy.

**Root cause**
Eye Vision can only stream frames through a ready `gemini_live` Voice session. The existing UI started Live through the generic `voice.command` path, which always honored `voice_local_fallback`. When Gemini Live failed or its configuration was unavailable, Host could successfully activate the Local route instead. That is a valid Voice fallback but cannot satisfy `VisionLiveController::start`, which explicitly requires `VoiceRoute::GeminiLive`. The UI then ignored the completed Local route and provider startup errors, waiting for the full 36-second deadline before rolling Eye Mode back off. It also attempted to open Gemini Live without first releasing an existing Local Voice session, which can be rejected as `AlreadyOpen`.

**Repair**
- `voice.command` accepts the restrictive `require_gemini_live: true` option. For that request only, Host disables Local fallback; ordinary Voice starts still honor the owner's `voice_local_fallback` setting.
- `startLive` reconciles an existing non-Gemini/unfinished Voice session before opening the Gemini Live route and reuses a session already ready on Gemini Live.
- Eye Vision starts with `require_gemini_live: true`, so it cannot report or treat Local Voice as a working screen stream.
- `waitForLiveReady` now fails early when Host reports a provider startup error or a Local route instead of waiting the full 36 seconds.
- Live/Eye startup errors are surfaced in the chat error box and Settings → Errors.
- Regression tests cover strict no-fallback routing and Voice startup result classification.

**Verification**
- Source review confirms the strict Eye request disables Local fallback without changing normal Voice fallback preference.
- UI/Rust test source is added; no tests/build were executed locally in this environment.
- No new CI run was started, per the daily CI budget. The earlier Eye Vision verification run was triggered on the preceding UI-only change and does not cover this source patch.
- Runtime acceptance: click Eye Vision with a valid Gemini Live key; the Voice status must become `ready/gemini_live`, Vision worker must start, and at least one frame must be accepted. If Live setup is rejected or credentials are unavailable, the UI must show the actual safe Voice error promptly and leave Eye off, without silently opening Local Voice.

**Acceptance**
- Eye Vision never treats a Local fallback as a successful screen-sharing session.
- Existing active Local Voice is released before Eye starts Gemini Live.
- Provider/route startup errors are visible promptly and Eye remains off on failure.
- Ordinary Live Voice behavior retains the configured Local fallback preference.

### BUG-118 — Chat tool approval event type does not match the UI listener; desktop tasks silently wait
**Severity: Moderate | Priority: P1 | Status: SOURCE FIX COMMITTED / UI + WINDOWS RUNTIME VERIFICATION PENDING — GPT-6, 2026-12-23 | Confidence: Confirmed by direct producer/consumer mismatch**

**Affected paths**
- `rust/kira_host/src/chat/worker.rs` — approval callback event producer.
- `ui/src/chat/ChatWorkspace.jsx` — approval event consumer.
- `rust/kira_host/src/chat/approval.rs` — approval wait deadline.

**Root cause**
The Chat worker published owner approvals as `event_type: "chat.code_output"` with `kind: "approval"`. The UI's approval handler only accepts `event_type === "chat.tool_approval"`; it does not interpret `chat.code_output` as an approval. As a result, a tool such as `desktop_task` opened an approval slot and blocked synchronously while the interface kept showing the request as writing, but the owner never received the confirmation prompt. The wait deadline was 600 seconds (10 minutes), so queued follow-up messages could appear to hang as well.

**Repair**
- The worker now publishes the approval with the exact event type expected by ChatWorkspace: `chat.tool_approval`. The existing payload remains `run_id` + `text`, and the existing scoped UI confirmation calls `chat.approve_tool`.
- The fail-closed approval deadline is reduced from 600 seconds to 90 seconds. No unanswered approval is implicitly accepted; it expires as a refusal.
- Added a regression test requiring the approval wait to remain bounded at 90 seconds.
- Commit `7aa466e`: ChatWorkspace now consumes `chat.code_output` tool-call/result events and the approval event, updating the existing tool-activity panel so multi-step desktop work is not represented only by the generic typing indicator.
- Terminal `request_completed/request_failed/request_cancelled` events now authoritatively clear both `busy` and `activityActive`; tool progress is finalized only from that terminal event, not prematurely from a stream-done notification.

**Verification**
- Source inspection confirms the producer event type matches the UI listener exactly and the terminal event releases the Chat composer/activity lock.
- The exact `tool-progress.js` + `tool-progress.test.js` source was copied to a temporary verification directory and run with Node: **6 passed, 0 failed**.
- Rust tests, full UI typecheck/build, Windows runtime and CI remain pending. CI was deliberately not triggered under the daily agent limit.
- Runtime acceptance: submit a multi-step desktop task; verify the owner confirmation dialog appears immediately, approve it, confirm the action begins, then decline another request and verify it ends as a refusal rather than waiting indefinitely.

**Acceptance**
- Every chat tool approval reaches the existing UI confirmation handler with the matching run/session scope.
- Approve/decline flows resolve the wait receiver correctly.
- Unanswered approvals fail closed within 90 seconds.
- A desktop task no longer leaves Chat indefinitely in the writing state solely because its approval prompt was not delivered.

