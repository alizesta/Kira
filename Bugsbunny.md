# Bugsbunny — Active Defect Ledger

این فایل فقط باگ‌های حل‌نشده یا نیازمند تست/پذیرش واقعی را نگه می‌دارد. گزارش‌های حل‌شده و تاریخچهٔ CI در این دفتر جایی ندارند.

**آخرین بازبینی:** 2026-12-24  
**HEAD مبنای ثبت موارد تازه:** `8069331a6dd9a2c15c14e650c5d6c7b94ac18209`  
**دامنهٔ بررسی:** تغییرات پس از `d22648fa55b6521768a353fc8391339a092368c1`

تغییرات سورس و تست‌های اضافه‌شده بررسی شده‌اند؛ در این بازبینی هیچ تستی اجرا نشده و Pass بودن CI/Windows تأیید نشده است.

## خلاصهٔ فعال

| شناسه | شدت | وضعیت | موضوع |
|---|---|---|---|
| BUG-044 | Critical | [~] | Self-Observation و چرخهٔ عمر Host/Bootstrap |
| BUG-095 | Major | [~] | Desktop Agent، App discovery و دسترسی مستمر |
| BUG-109 | Major | [~] | Consent و ترتیب شروع Voice/Gemini Live/Eye |
| BUG-110 | Major | [~] | وضعیت واقعی Eye، تحویل end-to-end فریم و بازیابی Live |
| BUG-111 | Major | [~] | Screenshot attachment در UI Bridge |
| BUG-112 | Moderate | [~] | خروج امن Kira هنگام Update |
| BUG-119 | Critical | [~] | نابینایی Live با وجود Eye فعال، Vision routing و Tool terminal state |
| BUG-120 | Major | [~] | حافظهٔ بلندمدت گزینشی و بازیابی بین گفتگوها |
| BUG-121 | Major | [~] | خطای Gemini 400 INVALID_ARGUMENT در پیام‌های مربوط به نام |
| BUG-122 | Moderate | [~] | نشانگر دائمی وضعیت Real-time Vision در Island |
| BUG-123 | Major | [~] | امکان تعویض تب هنگام تولید پاسخ |
| BUG-124 | Major | [~] | تولید و به‌روزرسانی خودکار عنوان تب بر اساس موضوع گفتگو |
| BUG-125 | Major | [~] | تأخیر پاسخ، خطای بسته‌شدن درخواست و توضیح فنی بدون شواهد |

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

**افزوده برای بررسی Claude — تحویل واقعی و Recovery:**
- در مسیر فعلی، `send_live_video_frame` از App به `send_video_frame` Bridge می‌رسد و `queue_video` فریم را ابتدا در صف/حافظهٔ محلی قرار می‌دهد. افزایش `frames_sent_this_run` ممکن است فقط پذیرش محلی را نشان دهد، نه نوشتن موفق پیام تصویر روی WebSocket یا دریافت آن توسط Gemini. این فرضیه باید با کد حلقهٔ `run_one_session`، نتیجهٔ WebSocket send و Session فعال تأیید یا رد شود.
- `worker_running=true` به‌تنهایی اثبات گردش واقعی Worker نیست. وضعیت باید capture freshness، gate admission، queue، transport و Live session را جدا نشان دهد.
- شمارنده‌ها و زمان‌های `captured`، `admitted/queued` و `websocket_write_succeeded` جدا شوند. فقط با تأیید همان مرحله از واژهٔ sent/delivered استفاده شود؛ اگر Provider رسید دریافت فریم را expose نمی‌کند، این محدودیت روشن بماند.
- Telemetry برای Capture failure، FrameGate drop، queue replacement/drop، transport unavailable، socket write failure، session close/reconnect و stale frame با correlation/session ID اضافه/بررسی شود؛ payload تصویر و اطلاعات محرمانه log نشوند.
- قطع Transport، server close، websocket send rejection، session replacement، pause/resume، unchanged-frame heartbeat، cancellation و network recovery روی Windows تست شوند.
- بازیابی نشست مرده باید خودکار و بدون خاموش/روشن‌کردن دستی Eye یا Voice باشد؛ queue/cache متعلق به Session قدیمی پاک شود، reconnect با backoff محدود انجام شود و دو Worker/Session هم‌زمان ساخته نشوند.
- stateهای `disabled`، `starting`، `active`، `stalled`، `reconnecting` و `error` از هم تفکیک شوند؛ enabled یا worker spawned معادل active نیست.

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

**افزوده برای بررسی Claude — رفتار نابینایی Live:**
- رفتار گزارش‌شده: Eye Mode و Runtime گاهی `active`، `worker_running=true` و شمارندهٔ فریم افزایشی نشان می‌دهند، اما Gemini Live در مکالمه می‌گوید تصویر را نمی‌بیند. این علامت هنوز علت دقیق را مشخص نمی‌کند: Capture، FrameGate/Orchestrator، صف Bridge، Session اشتباه، مدل فاقد ورودی تصویر یا WebSocket send ممکن است درگیر باشند.
- یک فریم را با شناسهٔ یکتا از Capture تا FrameGate، `VisionService.submit`، Orchestrator، `queue_video`، `run_one_session`، ساخت پیام `realtimeInput.video` و WebSocket send دنبال کنید؛ Session ID و زمان هر مرز ثبت شود.
- مدل Live فعال، Session دریافت‌کننده، پشتیبانی مدل از تصویر، MIME، ابعاد، encoding/base64 و اعتبار payload واقعی بررسی شوند. دادهٔ تصویر یا کلیدها در log چاپ نشوند.
- پاسخ مدل به یک محتوای دیداری واضح روی صفحه در Session فعلی، Session تازه پس از reconnect، پس از چند دقیقه و پس از تغییر صفحه آزمایش شود. «نمی‌بینم» باید با correlation ID و آخرین مرحلهٔ موفق قابل ردیابی باشد.
- Screenshot tool و Eye Live جداگانه تست شوند؛ موفقیت یکی، سلامت دیگری را ثابت نمی‌کند. خطای `HTTP 400 / INVALID_ARGUMENT` در ابزار screen نیز باید با payload و خطای خام redacted جداگانه بررسی شود.


## BUG-120 — حافظهٔ بلندمدت گزینشی و بازیابی بین گفتگوها

**هدف محصول:** حافظهٔ Kira باید بین گفتگوهای مختلف همان شخصیت مشترک باشد، اما به معنی ذخیرهٔ متن کامل همهٔ گفتگوها نیست. تاریخچهٔ کامل در مالک Chat و دیتابیس Chat باقی می‌ماند؛ Memory فقط اطلاعات ماندگار و گزینش‌شده را نگه می‌دارد: هویت و ترجیحات پایدار، علایق و محدودیت‌ها، اهداف و تصمیم‌های مهم، رویدادها و وعده‌های زمان‌دار، و خلاصهٔ فشردهٔ موضوعات واقعاً مهم. احوال‌پرسی، تکرار، small talk و جزئیات گذرا نباید به‌عنوان خاطرهٔ پایدار ثبت شوند.

**وضعیت کد و تغییرات اخیر:** مخزن Memory با `character_id` scope می‌شود و Store پایدار SQLite دارد؛ Conversation ID نباید مرز حافظهٔ بلندمدت باشد. پیام‌های commit‌شده از طریق `ObservingStore` به Worker صف‌شده فرستاده می‌شوند و استخراج فعلی در `memory_engine::ingest::observe_message` عمدتاً rule-based است. `memory_engine/src/lifecycle.rs` منطق خلاصهٔ extractive و SummaryRecord دارد، اما اتصال کامل و خودکار آن به چرخهٔ واقعی Chat باید اثبات شود. واردکردن تاریخچهٔ قبلی فعلاً از صفحهٔ Memories و دکمهٔ «واردکردن تاریخچه گفتگو» انجام می‌شود؛ این مسیر دستی، صفحه‌ای و watermark-based است و نباید بهانه‌ای برای کپی‌کردن متن کامل گفتگوها در Memory شود.

در Commitهای `670b67a8d03ac4cf6fd63b64d464cf63ae079c50` و `5e05594994e7165bfdf1237c51d390b306400d99` خواندن Memory پیش از ساخت Prompt با `flush_observations()` همگام شده و چند الگوی نام فارسی به استخراج اضافه شده‌اند؛ تست‌های regression نیز اضافه شده‌اند، اما اجرا نشده‌اند و Pass بودنشان تأیید نشده است.

**باقی‌مانده:**
- اثبات end-to-end اینکه یک fact مهمِ گفته‌شده در Conversation A، پس از commit و حتی restart، در Conversation B همان شخصیت قابل بازیابی است؛ بدون وابستگی به transcript یا Conversation ID قبلی.
- بررسی اینکه `ObservingStore::append/append_turn` واقعاً برای پیام‌های کاربر به Memory متصل است؛ خطای queue، worker، extraction یا persistence نباید در مسیر Chat بی‌صدا گم شود. Telemetry باید stage، message ID، character ID، زمان و علت failure را ثبت کند، بدون ثبت متن خام یا اطلاعات حساس.
- تست ثبت نام فارسی در چند فرم («اسمم ...»، «اسم من ... است»، «نامم ...»، «من را ... صدا کن»)، بازیابی در چت تازه و عدم یادگیری از سؤال‌هایی مثل «اسمم چیه؟»، حدس، نقل‌قول یا پیام نامطمئن. اصلاح نام باید fact قبلی را کنترل‌شده supersede کند.
- قرارداد Memory Extraction ساختاریافته تعریف شود: `identity`، `preference`، `goal/decision`، `event/promise` و `summary`. فقط دادهٔ فشرده به‌همراه evidence/source IDs، timestamp، confidence، expiry و قابلیت correction/forget نگهداری شود. مدل می‌تواند candidate پیشنهاد دهد، اما schema validation، محدودیت طول، idempotency، provenance و جلوگیری از hallucination باید در Rust enforce شود.
- استخراج/خلاصه‌سازی فقط برای موارد با ارزش ماندگار یا رویداد مهم اجرا شود؛ پیام‌های عادی و transcriptها به‌صورت کامل یا خودکار به Memory کپی نشوند. Summary معنا، تصمیم‌ها و زمینهٔ لازم را نگه دارد، نه رشته‌ای از پیام‌ها را.
- اتصال واقعی `lifecycle::maintain` و `prompt::summarize` به lifecycle مناسب Chat (پایان گفتگو، threshold یا زمان‌بندی bounded) بررسی و در صورت فقدان طراحی/پیاده‌سازی شود؛ ادغام خلاصه‌ها idempotent و قابل اصلاح باشد.
- Retrieval برای هر Prompt بر اساس سؤال/موضوع انجام شود و فقط چند fact/summary مرتبط با بودجهٔ توکن محدود وارد شوند؛ حافظهٔ نامرتبط، منقضی یا متعلق به شخصیت دیگر تزریق نشود.
- Backfill تاریخچهٔ قدیمی انتخابی، bounded، resumable و idempotent باشد و از همان pipeline گزینش/خلاصه‌سازی استفاده کند. اجرای گسترده نباید تمام متن گفتگوها را به Memory منتقل کند.
- تست persistence بعد از restart، چت جدید، correction، forget، backfill، queue overflow، worker panic و isolation شخصیت اجرا شوند.

**معیار بستن:** اطلاعات ماندگار صریحاً اعلام‌شده در یک چت، پس از تکمیل ذخیره‌سازی در چت دیگر همان شخصیت قابل بازیابی باشد؛ فقط facts/events/summaries گزینش‌شده در Memory ذخیره شوند و متن کامل گفتگوها وارد Memory نشود؛ مکالمات عادی خاطرهٔ بی‌ارزش تولید نکنند؛ رویدادها با تاریخ/انقضا مدیریت شوند؛ اصلاح و Forget درست عمل کنند؛ retrieval محدود و مرتبط باشد؛ تمام failureهای حافظه قابل مشاهده و قابل بازیابی باشند.

## BUG-121 — خطای Provider با HTTP 400 / INVALID_ARGUMENT در پیام‌های مربوط به نام

**رفتار مشاهده‌شده:** هنگام گفتگوی Kira دربارهٔ نام کاربر، Provider گاهی درخواست را با `HTTP 400, INVALID_ARGUMENT` رد می‌کند. یک خطای مشابه برای ابزار `screen` نیز گزارش شده است؛ هنوز ثابت نشده هر دو از یک payload یا مسیر مشترک ناشی می‌شوند. پس از خطا، Kira توضیح حدسی دربارهٔ «فیلتر امنیتی/کلمهٔ حساس» داده است؛ این توضیح هیچ شاهد فنی ندارد و نباید علت پذیرفته شود.

**باقی‌مانده:**
- بازتولید با ورودی فارسی کوتاه دربارهٔ نام، همان ورودی در چت تازه، ورودی انگلیسی معادل و سؤال عادی غیرمرتبط؛ ثبت model/route، request correlation ID، endpoint، نوع پیام‌ها و ساختار پارامترها.
- مقایسهٔ Provider request پیش و پس از تزریق Memory block؛ بررسی system prompt، message parts، tool declarations، response modalities، schema و فیلدهای اختیاری. وجود نام فارسی یا Unicode را بدون مدرک علت فرض نکنید.
- استخراج خطای کامل و redacted Provider شامل `details` و `fieldViolations` در صورت وجود؛ فقط فیلد و مسیر خراب گزارش شود، نه کل محتوای شخصی یا تصویر.
- مسیر `screen` جداگانه با payload معتبر/نامعتبر بررسی شود تا مشخص شود آیا 400 از serialization عمومی Gemini، route خاص، image MIME/base64 یا درخواست name-related می‌آید.
- خطا نباید به‌عنوان safety/content filter ترجمه شود مگر پاسخ ساختاریافتهٔ Provider صریحاً همین را بگوید؛ UI باید نوع خطای واقعی و امکان retry را نشان دهد.

**معیار بستن:** علت با payload/correlation ID قابل بازتولید و یک فیلد/پارامتر مشخص یا محدودیت مستند Provider تعیین شود؛ درخواست‌های نام فارسی و screen معتبر بدون 400 اجرا شوند؛ گزارش خطا علت امنیتی حدسی نسازد و دادهٔ خصوصی را افشا نکند.

## BUG-122 — نشانگر دائمی وضعیت Real-time Vision در Island

**نیاز مشاهده‌پذیری UI:** در Island یک نشانگر بسیار کوچک و ثابت در لبهٔ بالایی صفحه نمایش داده شود تا کاربر فوراً بفهمد Real-time Vision واقعاً فعال است یا نه. این نشانگر تزئینی یا متصل به toggle نیست؛ باید از state معتبر Backend/Runtime تغذیه شود.

**باقی‌مانده:**
- یک آیکون/نشانگر جمع‌وجور و همیشه‌قابل‌مشاهده در بالای صفحه/Island پیاده‌سازی شود؛ در حالت فعال با glow ظریف متمایز باشد.
- stateهای `disabled`، `starting`، `active`، `stalled`، `reconnecting` و `error` از منبع واحد و واقعی به UI برسند؛ فعال بودن Setting یا وجود Worker به‌تنهایی active محسوب نشود.
- active فقط وقتی نمایش داده شود که Capture تازه و Transport/Live Session معتبر باشد؛ هنگام stale شدن frame، قطع Session یا خطای ارسال، نشانگر فوراً به state مناسب تغییر کند.
- دسترس‌پذیری، tooltip/title، مزاحمت بصری کم، DPI، چندمانیتور و visibility در layoutهای مختلف Island تست شوند.

**معیار بستن:** نشانگر در Island به‌صورت پایدار قابل مشاهده باشد؛ وضعیت واقعی Vision را بدون false-positive منعکس کند؛ در حالت stalled/disconnected هرگز active نشان داده نشود؛ تغییر state بدون refresh دستی UI انجام شود.


---

باگ را فقط پس از تست مرتبط و تأیید معیار بستن حذف کنید. کار معماری/بهینه‌سازی که باگ نیست در `PROJECT_TRACKER.md` می‌ماند.


## BUG-123 — قفل‌شدن تعویض تب هنگام تولید پاسخ

**رفتار مشاهده‌شده:** وقتی Kira در حال تولید پاسخ است، کاربر نمی‌تواند به تب دیگری سوییچ کند. این رفتار تعامل چندگفتگویی را مختل می‌کند؛ تولید پاسخ در یک Conversation نباید کل نوار تب یا انتخاب Conversation را قفل کند.

**باقی‌مانده:**
- مسیر stateهای streaming/busy در UI و Host بررسی شود تا مشخص شود چه چیزی tab selection یا pointer interaction را غیرفعال می‌کند؛ از جمله overlay، event capture، focus trap، shared loading state و قفل سراسری Conversation.
- تعویض تب در زمان تولید پاسخ، tool call، پاسخ طولانی، خطا، cancellation و پایان stream آزمایش شود.
- پاسخ در تب قبلی باید بدون توقف، جابه‌جایی اشتباه مقصد یا نشت پیام به تب فعال ادامه یابد؛ هر تب state مستقل خود را حفظ کند.
- بازگشت به تب قبلی باید stream و وضعیت درست همان Conversation را نشان دهد؛ کلیک سریع بین چند تب نباید subscription/listener تکراری یا پاسخ duplicate بسازد.
- رفتار در تب‌های متعدد، پنجره‌های مختلف و اندازه/چیدمان‌های پشتیبانی‌شدهٔ UI بررسی شود.

**معیار بستن:** کاربر در تمام مراحل پاسخ‌گویی بتواند آزادانه تب‌ها را عوض کند؛ پاسخ در Conversation اصلی ادامه یابد و فقط همان تب به‌روزرسانی شود؛ هیچ تب دیگری قفل یا آلوده نشود؛ تست regression برای streaming و cancellation پاس شود.

## BUG-124 — عنوان‌گذاری خودکار و معنایی تب‌های گفتگو

**رفتار مشاهده‌شده:** Kira عنوان تب‌ها را متناسب با موضوع گفتگو تولید نمی‌کند؛ در نتیجه تب‌ها نام‌های عمومی/نامناسب دارند و تشخیص گفتگوها از روی نوار تب دشوار است.

**باقی‌مانده:**
- lifecycle فعلی عنوان Conversation/Tab، محل ذخیره و مسیر نمایش در UI بررسی شود؛ مشخص شود عنوان دستی، پیش‌فرض یا تولیدشده از مدل کجا اولویت دارد.
- برای گفتگوهای تازه، پس از دریافت زمینهٔ کافی (نه صرفاً اولین پیام مبهم)، عنوان کوتاه و توصیفی از موضوع اصلی تولید شود؛ عنوان نباید پاسخ کامل یا متن طولانی باشد.
- تولید عنوان از مدل/خلاصهٔ موجود یا خروجی همان درخواست تا حد امکان reuse شود؛ برای عنوان‌گذاری یک API call پرهزینه در هر پیام ایجاد نشود.
- عنوان باید به زبان غالب گفتگو باشد، متن فارسی/Unicode را درست نمایش دهد و از نقل‌قول، prompt injection یا دستورهای داخل محتوای گفتگو به‌عنوان دستور اجرایی پیروی نکند؛ محتوا فقط دادهٔ عنوان‌گذاری است.
- عنوان اولیه پس از روشن‌شدن موضوع قابل اصلاح باشد، اما با هر پیام عادی بی‌دلیل تغییر نکند. عنوان دستی کاربر باید بر عنوان خودکار اولویت داشته باشد و دیگر overwrite نشود.
- طول محدود، حذف whitespace/کاراکترهای نامعتبر، fallback قطعی در صورت خطای مدل، persistence پس از restart و همگام‌سازی بین UI و ChatStore تست شوند.
- عنوان تب‌ها باید از عنوان Conversation همان شناسه استفاده کند؛ جابه‌جایی تب یا تغییر ترتیب نباید عنوان‌ها را به Conversation دیگری متصل کند.

**معیار بستن:** هر Conversation جدید پس از شکل‌گیری موضوع، عنوان کوتاه، دقیق و مرتبط داشته باشد؛ عنوان در تب و تاریخچه یکسان و پایدار بماند؛ عنوان دستی حفظ شود؛ شکست تولید باعث عنوان خالی یا قفل UI نشود؛ تست فارسی، انگلیسی، چندزبانه، restart و چندتب پاس شود.


## BUG-125 — تأخیر پاسخ، خطای بسته‌شدن درخواست و توضیح فنی بدون شواهد

**رفتار مشاهده‌شده:** بعضی سؤال‌ها با تأخیر زیاد پاسخ داده می‌شوند و گاهی خطای `That request failed and is closed` رخ می‌دهد. پس از آن Kira ممکن است علت را به مکانیزم‌هایی مانند «Guardrails»، «فیلتر تطبیقی»، بررسی امنیتی کلمات مربوط به نام یا حریم خصوصی نسبت دهد و ادعا کند همین بررسی باعث مکث شده است. این توضیح فعلاً صرفاً ادعای تولیدشده توسط مدل است و وجود چنین مکانیزم یا رابطهٔ علّی را ثابت نمی‌کند.

**باقی‌مانده:**
- مسیر کامل زمان‌بندی هر درخواست از UI تا Host، صف، Provider، اولین token، تکمیل پاسخ و نمایش نهایی بررسی شود. از timestamp و correlation/request ID موجود استفاده و نقاط فاقد instrumentation مشخص شوند.
- برای هر درخواست، حداقل `submitted_at`، `queue_wait_ms`، زمان شروع Provider، `first_token_ms`، زمان بین tokenها، `request_latency`، retry/fallback، timeout و terminal state ثبت یا سیم‌کشی شوند. زمان انتظار UI و زمان واقعی Provider از هم تفکیک شوند.
- خطای `That request failed and is closed` در مرز تولیدکنندهٔ آن ردیابی شود: مشخص شود درخواست در کدام لایه بسته شده، چه کسی آن را بسته، علت ساختاریافته چه بوده و آیا cancellation، timeout، stream termination، connection reset، provider rejection یا lifecycle race رخ داده است.
- برای تأخیرهای غیرعادی، نمونه‌های واقعی با request ID و مدل/route ثبت شوند؛ مقایسهٔ پرسش نام، پرسش عادی، چت تازه، Memory روشن/خاموش و مسیرهای مختلف Provider انجام شود. هم‌بستگی به‌تنهایی علت محسوب نشود.
- بررسی شود آیا Memory flush، استخراج حافظه، tool routing، queue contention، serialization، retry/fallback یا UI rendering پیش از اولین token یا پس از آن زمان مصرف می‌کند. هزینهٔ هر مرحله جدا اندازه‌گیری شود.
- هیچ Guardrail، فیلتر تطبیقی یا بررسی امنیتی به‌عنوان علت تأخیر گزارش نشود مگر آنکه چنین مرحله‌ای واقعاً در معماری وجود داشته باشد و telemetry همان درخواست اجرای آن و مدت صرف‌شده را اثبات کند.
- قرارداد پاسخ دربارهٔ خطا و latency اصلاح شود: مدل فقط علت‌های موجود در diagnostic context معتبر را بیان کند؛ در نبود شواهد بگوید علت هنوز مشخص نیست و از ساختن توضیح امنیتی، حریم خصوصی یا داخلی خودداری کند. متن خام حساس و اطلاعات محرمانه وارد پاسخ یا log نشوند.
- regression برای تأخیر، timeout، cancellation، stream بسته‌شده، retry، Provider 4xx/5xx، Memory failure و پاسخ‌های چندزبانه اجرا شود.

**معیار بستن:** علت تأخیر و خطای بسته‌شدن درخواست با trace و correlation ID در لایهٔ واقعی تعیین‌پذیر باشد؛ latency هر مرحله قابل‌اندازه‌گیری باشد؛ گلوگاه‌های اثبات‌شده اصلاح شوند؛ و Kira هیچ علت داخلی یا امنیتی را بدون شواهد runtime به‌عنوان واقعیت به کاربر اعلام نکند.
