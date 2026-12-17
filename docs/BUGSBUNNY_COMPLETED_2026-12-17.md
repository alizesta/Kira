# Bugsbunny — completed findings archive (2026-12-17)

> Historical record only; these entries were removed from the active `Bugsbunny.md` queue based on completion records in `AGENTS.md` and `docs/BUGSBUNNY_STATUS_2026-12-15.md`. The technical descriptions are retained for traceability. This archive is not a fresh independent re-test of every fix; consult the referenced commits and test evidence before relying on platform-specific acceptance.

## Archived as completed

Archived BUG IDs: 053, 054, 057, 058, 059, 060, 061, 062, 063, 064, 066, 067, 068, 069, 070, 071, 072, 073, 074, 077, 078, 079, 080, 081, 083, 084, 088, 090, 091, 092, 094.

### BUG-053 — تنظیم Failover در Settings به Route Planner وصل نشده است
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی**

**مکان‌ها**
- `rust/kira_host/src/bootstrap.rs:408-443` — ساخت PolicySettings برای Planner
- `rust/kira_host/src/providers.rs:584-650` — خواندن و ذخیرهٔ `manual_route_id` و `failover_enabled`
- `rust/kira_chat/src/route.rs:205-224` — رفتار انتخاب Manual Route و Failover

**Root Cause**
- Handlerهای Provider مقدار `failover_enabled` و `manual_route_id` را در Registry ذخیره می‌کنند و `providers.get_routes` نیز آن‌ها را برمی‌گرداند.
- اما Planner در Bootstrap فقط `network_policy` و یک Preferred Route را می‌خواند. فیلدهای `PolicySettings.manual_route_id` و `PolicySettings.failover_enabled` هرگز از Settings مقداردهی نمی‌شوند و روی مقدار پیش‌فرض می‌مانند.
- در نتیجه `select` مسیر انتخابی را صرفاً Preferred می‌داند و حتی وقتی کاربر Failover را خاموش کرده، مسیرهای جایگزین را نگه می‌دارد.

**اثر**
- خاموش‌کردن Failover در Settings رفتار واقعی Chat را تغییر نمی‌دهد؛ Gateway همچنان می‌تواند به Route دیگری منتقل شود.
- انتخاب دستی Route نیز به‌جای Manual Route با محدودیت Failover، فقط یک ترجیح در ترتیب مسیرهاست.

**اصلاح و پذیرش**
- در Planner مقدار `manual_route_id` و `failover_enabled` را در هر نوبت از همان Registry بخوانید و به `PolicySettings` بدهید؛ رفتار Default Route را از Manual Route جدا نگه دارید.
- تست Integration در سطح Host: Failover روشن → مسیر جایگزین اجرا شود؛ Failover خاموش + Manual Route معتبر → فقط همان Route در Plan بماند؛ Manual Route غیرمجاز → انتخاب fail-closed و بدون دور زدن Network Policy.
- تغییر Settings باید در نوبت بعدی Chat اعمال شود، بدون نیاز به Restart.

### BUG-054 — Custom Provider URL می‌تواند Secret را به‌صورت Plaintext در Registry ذخیره کند
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی**

**مکان‌ها**
- `rust/kira_host/src/providers.rs:32-40` — `clean_url`
- `rust/kira_host/src/providers.rs:294-305` — ذخیرهٔ `base_url` در `providers_user.json`
- `rust/kira_providers/src/common.rs:115-145` — ردکردن Queryهای حساس فقط هنگام ساخت HTTP Agent

**Root Cause**
- `clean_url` فقط scheme، بخش host و وجود `@` را بررسی می‌کند؛ Query و Fragment را parse یا رد نمی‌کند.
- بنابراین URLهایی مثل `https://api.example.com/v1?api_key=SECRET` یا `?token=...` از اعتبارسنجی عبور کرده و همان‌طور در فایل Registry ذخیره می‌شوند.
- `guarded_agent` بعداً Query حساس را رد می‌کند؛ اما در آن زمان Secret قبلاً به‌صورت Plaintext روی دیسک نوشته شده و Provider هم قابل استفاده نیست.

**اثر**
- افشای API Key/Token از طریق فایل Registry، Backupها یا ابزارهای پشتیبان‌گیری؛ برخلاف قرارداد ذخیره‌سازی امن اعتبارنامه‌ها.
- Provider با چنین URLای پس از ذخیره هم در زمان اجرا رد می‌شود.

**اصلاح و پذیرش**
- `clean_url` را با `url::Url` پیاده‌سازی کنید؛ userinfo، تمام Queryها و Fragmentها را رد کنید و فقط URL پاک‌شده را ذخیره کنید.
- برای URLهای HTTP غیر-loopback، پیش از ذخیره خطای واضح بدهید؛ HTTP فقط برای loopback مجاز باشد.
- تست برای `api_key`, `token`, `access_token`, `password`, userinfo، fragment، query بی‌خطر و HTTP remote اضافه شود.
- تست ثابت کند هیچ Secret از ورودی نامعتبر وارد فایل Registry نمی‌شود.

### BUG-057 — Race در Barge-in می‌تواند Audio قدیمی را پس از تغییر Turn Epoch پخش کند
**شدت: Critical | اولویت: P0 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از مسیر داده**

**مکان‌ها**
- `rust/kira_voice_runtime/src/devices.rs:235-265` — `PlaybackSender::submit_for_request` Epoch را فقط یک بار قبل از enqueue می‌خواند.
- `rust/kira_voice_runtime/src/devices.rs:409-423, 506-520` — هر دو Runtime ابتدا `frame.metadata.turn_epoch` را بررسی می‌کنند، اما هنگام enqueue آن Epoch را منتقل نمی‌کنند.
- `rust/kira_voice_runtime/src/devices.rs:886-915` — `render_f32` فقط هنگام مشاهدهٔ تغییر Epoch، صف را Flush می‌کند.
- `rust/kira_voice_runtime/src/devices.rs:976-1014` — `next_sample` پارامتر Epoch را دریافت می‌کند اما آن را نادیده می‌گیرد و هر Buffer فعلی/جدید را پخش می‌کند.

**Root Cause**
1. Producer در `try_submit_tts_frame_at` بررسی می‌کند که `frame.metadata.turn_epoch` با Epoch فعلی برابر است.
2. قبل از enqueue، Barge-in مقدار Epoch را افزایش می‌دهد.
3. `submit_for_request` به‌جای استفاده از Epoch خود Frame، Epoch جدید را دوباره از Atomic می‌خواند و Audio قدیمی را به‌اشتباه متعلق به Turn جدید ثبت می‌کند.
4. در حالت دیگر، Producer می‌تواند Epoch قدیمی را در Buffer ثبت کند، Flush انجام شود و سپس Buffer قدیمی enqueue شود.
5. Output callback تغییر Epoch را می‌بیند و صف فعلی را Flush می‌کند.
6. Producerِ درحال‌اجرا ممکن است بعد از Flush، Buffer قدیمی را enqueue کند.
7. Callback بعدی چون Epoch را قبلاً به‌روز کرده، وارد مسیر Flush نمی‌شود؛ `next_sample` هم `entry.epoch` را بررسی نمی‌کند و صدای Turn قبلی را پخش می‌کند.

**اثر**
- پس از قطع صحبت یا Barge-in ممکن است بخشی از TTS قبلی دوباره/با تأخیر پخش شود؛ نقض جداسازی Turn و تجربهٔ صوتی نامطمئن.
- همین Race می‌تواند Buffer قدیمی را حتی بعد از ورود Buffer جدید در صف باقی بگذارد.

**اصلاح و پذیرش**
- Epoch اصلی `frame.metadata.turn_epoch` را تا نقطهٔ enqueue حفظ کنید؛ `submit_for_request` نباید Buffer را با Epoch جدید برچسب‌گذاری کند. اعتبارسنجی قبل و بعد از enqueue باید تغییر Epoch را تشخیص دهد.
- در خود `next_sample` قبل از مصرف هر Buffer، Epoch آن را با Epoch فعال مقایسه کنید؛ هر Buffer قدیمی باید بدون پخش به مسیر reclaim برود. هم `current` و هم هر ورودی تازهٔ صف باید بررسی شوند.
- هر دو Runtime (`AudioDeviceRuntime` و `AudioPlaybackRuntime`) باید همین قرارداد را رعایت کنند؛ تنها Flush یک‌باره کافی نیست.
- تست deterministic با Barrier: producer Epoch قدیمی را بخواند، callback Epoch جدید را Flush کند، سپس producer Buffer قدیمی را enqueue کند؛ هیچ sample قدیمی نباید به خروجی برسد.
- تست ورود Bufferهای قدیمی پس از Buffer جدید و حفظ FIFO/عدم نشت صوت نیز اضافه شود.

### BUG-058 — ASR QueueFull هنگام پایان گفتار Retry نمی‌شود و می‌تواند نوبت تشخیص را معلق/ادغام کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_voice_runtime/src/asr.rs:255-285` — `finish_turn` در QueueFull نمونه‌ها را برمی‌گرداند و `active_turn` را فعال نگه می‌دارد.
- `rust/kira_voice_runtime/src/local.rs:513-543` — `finish_asr_turn` فقط یک بار صدا زده می‌شود و خطای QueueFull را مستقیم برمی‌گرداند.
- `rust/kira_voice_runtime/src/local.rs:495-507, 545-559` — پس از خطای poll، هیچ صف Retry برای پایان ASR نگهداری نمی‌شود.

**Root Cause**
- کانال فرمان ASR ظرفیت ۲ دارد و صف داخلی Worker نیز ۲ Job نگه می‌دارد.
- اگر چند گفتار پشت‌سرهم در حال پردازش باشند، `finish_turn` می‌تواند `QueueFull` برگرداند؛ در این مسیر samples به Engine بازگردانده می‌شود و `active_turn` پاک نمی‌شود.
- LocalVoiceRuntime خطا را از `poll_capture` propagate می‌کند، اما رخداد `SpeechEnded` دوباره تکرار نمی‌شود و هیچ Retry/Deferred Finish برای آن Epoch ثبت نشده است.

**اثر**
- Transcript یک گفتار ممکن است گم شود یا نمونه‌های آن در شروع گفتار بعدی با همان Epoch باقی بماند و دو utterance ناخواسته به هم بچسبند.
- خطای موقت فشار صف به خطای پایدار در جریان Voice تبدیل می‌شود.

**اصلاح و پذیرش**
- پایان گفتار را تا پذیرش موفق در ASR به‌صورت یک PendingFinish با Epoch و دادهٔ محدود نگه دارید؛ QueueFull باید Retry/backpressure کنترل‌شده داشته باشد، نه رهاکردن مسیر.
- پس از Cancel/تغییر Epoch، PendingFinish قدیمی باید حذف شود و هیچ utteranceای به Epoch جدید منتقل نشود.
- تست با Worker کند و چند utterance متوالی: QueueFull موقت باید در نهایت به یک Transcript برای هر utterance منجر شود؛ بدون ادغام، حذف یا تکرار.

### BUG-059 — Gemini Live reconnect، PCM Framer ورودی را Reset نمی‌کند و می‌تواند Audio قدیمی را به Session جدید بفرستد
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_voice_live_bridge/src/transport.rs:242-260` — قبل از هر Reconnect فقط صف Input پاک و Epoch عوض می‌شود.
- `rust/kira_voice_live_bridge/src/lib.rs:384-404` — در تغییر Epoch فقط Output Resampler/Frame پاک می‌شود؛ Input Framer و Input Resampler Reset نمی‌شوند.
- `rust/kira_voice_live_bridge/src/lib.rs:528-568` — Capture samples بدون بررسی/تفکیک Epoch وارد همان Framer می‌شوند.
- `rust/kira_voice_live_bridge/src/lib.rs:399-414` — پس از تغییر Epoch، صف Capture دستگاه Drain می‌شود اما `frame.metadata.turn_epoch` اعتبارسنجی نمی‌شود.
- `rust/kira_voice_live_bridge/src/lib.rs:328-360` — PcmPacketAssembler/Framer دارای state داخلی و buffer ناقص است.

**Root Cause**
- `run_transport` هنگام reconnect، `audio.clear_input_queue()` و `audio.interrupt()` را اجرا می‌کند.
- Worker صوتی Epoch جدید را می‌بیند، اما فقط state خروجی را Reset می‌کند؛ نمونه‌های نیمه‌کارهٔ ورودی در `input_framer` و history در `input_resampler` باقی می‌مانند.
- Captureهای قدیمی که پیش از تغییر Epoch در صف داخلی `runtime.capture` بوده‌اند نیز پس از `clear_input_queue` پردازش می‌شوند؛ چون `process_capture_frame`، `frame.metadata.turn_epoch` را بررسی نمی‌کند، آن‌ها دوباره به صف Inputِ Session جدید وارد می‌شوند. علاوه بر آن، نمونه‌های ناقص در `input_framer` و history در `input_resampler` نیز حفظ می‌شوند.

**اثر**
- پس از Reconnect، بخشی از صدای قبل از قطع اتصال ممکن است به Session جدید Gemini Live ارسال شود؛ این هم آلودگی context صوتی است و هم نقض جداسازی Session.

**اصلاح و پذیرش**
- هنگام تغییر Epoch، Capture Frameهای قدیمی قبل از تبدیل/ارسال با Epoch فعال مقایسه و recycle شوند؛ در Reconnect صف Capture نیز Drain شود.
- state ورودی طبق قرارداد مشخص Reset شود: `input_resampler.reset()`، `input_framer.clear()` و پاک‌سازی بافرهای موقت؛ رفتار برای barge-in و reconnect صریحاً تعریف شود.
- Packetهای ورودی باید Epoch داشته باشند یا قبل از enqueue/ارسال با Epoch فعال اعتبارسنجی شوند تا بستهٔ قدیمی پس از Clear وارد Session جدید نشود.
- تست deterministic: Framer را با یک Packet ناقص پر کنید، Reconnect/Epoch change انجام دهید، سپس نمونه‌های جدید را بدهید؛ هیچ sample قدیمی نباید در Packet جدید دیده شود.

### BUG-060 — Gemini Live متن Transcript پاسخ قطع‌شده را به پاسخ بعدی می‌چسباند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_voice_live_bridge/src/transport.rs:572-589` — پردازش `serverContent.interrupted`
- `rust/kira_voice_live_bridge/src/transport.rs:613-646` — جمع‌آوری و ارسال `output_transcript` فقط در `turnComplete`

**Root Cause**
- هنگام `interrupted=true`، خروجی صوتی و `output_assembler` پاک می‌شوند و Epoch افزایش می‌یابد، اما `output_transcript` و `output_language` پاک یا جدا نمی‌شوند.
- این رشته‌ها فقط در `turnComplete` خالی می‌شوند. اگر turn قطع‌شده قبل از آن متن خروجی تولید کرده باشد، متن ناقص قبلی با Transcript پاسخ بعدی ترکیب و به‌عنوان یک پاسخ واحد منتشر می‌شود.

**اثر**
- Transcriptهای Gemini Live بعد از Barge-in ممکن است جملهٔ نیمه‌تمام پاسخ قبلی را به پاسخ جدید بچسبانند و متن/زیرنویس اشتباه نمایش دهند.

**اصلاح و پذیرش**
- در رخداد Interrupted، سیاست صریحی برای Transcript ناقص تعیین کنید: انتشار با وضعیت interrupted یا پاک‌سازی؛ متن پاسخ قطع‌شده نباید به turn بعدی منتقل شود.
- `output_language` نیز همراه متن reset شود؛ ورودی کاربر جداگانه حفظ شود.
- تست چند پیام outputTranscription، سپس interrupted، سپس پاسخ جدید و turnComplete اضافه شود؛ فقط متن turn جدید باید به‌عنوان پاسخ کامل منتشر شود.

### BUG-061 — انتخاب Kitten و Gemini Cloud در تنظیمات Voice به Engine واقعی وصل نیست
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از Wiring فعلی**

**مکان‌ها**
- `rust/kira_host/src/bootstrap.rs:214-220` — VoiceRuntimeService فقط با Settings، Live Transport و Crash Evidence ساخته می‌شود؛ هیچ TTS Engine Factory تزریق نشده است.
- `rust/kira_app/src/voice.rs:188-240` — Profile Provider مقادیر `kitten` و `cloud_wav` را معتبر و قابل انتخاب Resolve می‌کند.
- `rust/kira_app/src/voice.rs:765-779` — `VoiceHandle::speak` برای هر Engine غیر Piper در نبود `tts_engine_factory` خطای UnsupportedTtsEngine می‌دهد.
- `ui/src/pages/VoicePage.jsx:1000-1050` — UI گزینه‌های Piper، Kitten و Gemini Cloud را نمایش و ذخیره می‌کند.
- `rust/kira_voice_runtime/src/tts_wav.rs:63-114` — RoutedWavTtsEngine پیاده‌سازی شده، اما در Host به Voice تزریق نشده است.

**Root Cause**
- Settings و UI انتخاب Engineهای Kitten و Gemini Cloud را می‌پذیرند؛ Profile Provider نیز آن‌ها را به `TtsEngineKind::Kitten/CloudWav` تبدیل می‌کند.
- اما Bootstrap هیچ `with_tts_engine_factory` یا `with_tts_engine_factory_with_exit_observer` ثبت نمی‌کند؛ بنابراین VoiceHandle برای این دو Engine همیشه خطای UnsupportedTtsEngine می‌دهد (به‌جز fallback فارسی Kitten به Piper).
- شرط فعلی فقط `tts_engine_factory` را بررسی می‌کند و حتی Factory نوع observer-aware را نیز در نظر نمی‌گیرد.

**اثر**
- کاربر می‌تواند Engine را با موفقیت در Settings ذخیره کند، اما هنگام صحبت هیچ صدایی تولید نمی‌شود و درخواست با UnsupportedTtsEngine رد می‌شود.

**اصلاح و پذیرش**
- RoutedWavTtsEngine و Backendهای واقعی Kitten/Gemini Cloud را از طریق یک Factory واحد و موجود به VoiceRuntimeService تزریق کنید؛ هیچ TTS Scheduler موازی نسازید.
- شرط capability باید هر دو نوع Factory را بررسی کند و Engine بدون Backend قابل انتخاب نباشد.
- تست Host-level برای هر Engine: انتخاب در Settings → resolve profile → speak → synthesis event → playback؛ اگر Backend پیکربندی نشده، UI باید گزینه را غیرفعال/Unavailable نشان دهد، نه اینکه ذخیرهٔ موفق ولی اجرای ناموفق داشته باشد.

### BUG-062 — Host Dispatch Timeout/Shutdown کار فعال را Cancel نمی‌کند و Runtime می‌تواند زودتر متوقف شود
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: بالا**

**مکان‌ها**
- `ui/src-tauri/src/main.rs:34-39` — Timeout پاسخ ۹۰ ثانیه و Grace خاموشی ۵۰۰ms
- `ui/src-tauri/src/main.rs:213-247` — `dispatch_host` پس از Timeout فقط پاسخ خطا می‌دهد؛ Job را Cancel نمی‌کند.
- `ui/src-tauri/src/main.rs:735-747` — در صورت ناتمام‌ماندن Workerها پس از ۵۰۰ms، برنامه با وجود Workerهای فعال به `host.close()` و `runtime.shutdown()` ادامه می‌دهد.

**Root Cause**
- `recv_timeout` فقط انتظار Tauri برای پاسخ را محدود می‌کند؛ Job همچنان در Worker اجرا می‌شود و هیچ Cancellation Token یا Request Handle به آن متصل نیست.
- هنگام Shutdown نیز اگر هر Worker در عملیات طولانی‌تر از ۵۰۰ms باشد، `wait_for_shutdown` مقدار false می‌دهد، اما Runtime بدون انتظار برای پایان/لغو آن Worker متوقف می‌شود.

**اثر**
- یک فرمان غیر-idempotent می‌تواند بعد از دریافت `request_timeout` همچنان اجرا شود؛ Retry کاربر ممکن است همان عملیات را دوباره اجرا کند.
- Shutdown درحالی‌که Worker هنوز از Host/Services استفاده می‌کند می‌تواند با توقف Runtime تداخل داشته و باعث خطاهای دیرهنگام، وضعیت نیمه‌کاره یا Crash شود.

**اصلاح و پذیرش**
- برای هر Dispatch یک Request Context با Cancellation/Deadline مشترک ایجاد کنید؛ Timeout باید به خود عملیات منتقل شود، نه فقط به انتظار پاسخ.
- برای فرمان‌هایی که امکان Cancel ندارند، پس از Timeout وضعیت `still_running`/request handle بدهید و Retry را idempotent یا deduplicated کنید.
- Shutdown باید ابتدا پذیرش درخواست جدید را ببندد، درخواست‌های فعال را Cancel/Drain کند و تا پایان امن آن‌ها Runtime را متوقف نکند؛ اگر عملیات غیرقابل‌قطع است، ترتیب Shutdown باید آن را لحاظ کند.
- تست با Handler کند: Timeout نباید باعث اجرای دوبارهٔ side effect شود؛ Shutdown نباید قبل از پایان/لغو Handler، Runtime را متوقف کند.

### BUG-063 — شکست Build در Update در اجرای بعدی تشخیص داده نمی‌شود و Binary قدیمی دوباره به‌عنوان Up-to-date پذیرفته می‌شود
**شدت: Critical | اولویت: P0 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی**

**مکان‌ها**
- `update_kira.bat:52-63` — مقایسهٔ Commit فعلی و Remote؛ در اجرای بعدی هر دو برابرند.
- `update_kira.bat:130-158` — تشخیص Build فقط بر اساس اختلاف Commit فعلی، وجود فایل‌های خروجی و تغییرات Worktree است.
- `update_kira.bat:160-165` — در شکست Build فقط خطا اعلام و خارج می‌شود؛ هیچ نشانگر Build ناموفق ثبت نمی‌شود.

**Root Cause**
1. Update کد را Fast-forward می‌کند؛ بنابراین `HEAD` روی Commit جدید قرار می‌گیرد.
2. اگر Build شکست بخورد، خروجی‌های قدیمی قبلی همچنان روی دیسک باقی می‌مانند و فایل‌های revision/build marker به‌روزرسانی نمی‌شوند.
3. اجرای بعدی، `OLD_REV == REMOTE_REV` می‌بیند و چون exe، ASR exe و `ui/dist/index.html` قدیمی هنوز وجود دارند و Worktree تمیز است، `BUILD_REQUIRED` خالی می‌ماند.
4. Updater بدون Build، Binary قدیمی را اجرا و پیام SUCCESS نمایش می‌دهد؛ درحالی‌که Source جدید هرگز Build موفق نشده است.

**اثر**
- پس از یک Build ناموفق، اجرای بعدی Updater می‌تواند نسخهٔ قدیمی را به‌عنوان نسخهٔ جدید و سالم معرفی کند؛ باگ‌های سورس جدید در برنامهٔ اجراشده باقی می‌مانند و کاربر تصور می‌کند Update موفق شده است.

**اصلاح و پذیرش**
- یک `built_revision.txt` یا Build Manifest مستقل از Git revision نگه دارید؛ فقط پس از موفقیت کامل Build، SHA فعلی را در آن ثبت کنید.
- در ابتدای هر اجرا، اگر `built_revision != HEAD` باشد Build اجباری شود، حتی اگر exe و dist قدیمی وجود داشته باشند.
- در شکست Build، manifest نباید تغییر کند و اجرای برنامهٔ قدیمی باید با پیام صریح `source updated / build pending` گزارش شود، نه Success.
- تست اسکریپت: Build اول عمداً Fail شود؛ اجرای دوم بدون تغییر Git باید دوباره Build را اجرا کند و تا موفقیت Build اجازهٔ اعلام Up-to-date ندهد.

### BUG-064 — Local Voice در نسخهٔ نصب‌شده مسیر ASR Host را پیدا نمی‌کند و Installer آن را Bundle نمی‌کند
**شدت: Critical | اولویت: P0 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از مسیرهای فعلی**

**مکان‌ها**
- `rust/kira_host/src/device.rs:184-195` — `project_root` فقط Ancestor دارای `rust/Cargo.toml` را می‌پذیرد.
- `rust/kira_host/src/device.rs:249-268` — `asr_host` فقط از `KIRA_VOICE_ASR_HOST` یا `<project_root>/rust/target/{release,debug}/kira_voice_asr_host.exe` استفاده می‌کند.
- `build_kira.bat:38-43` — ASR Host جداگانه در `rust/target/release` Build می‌شود، اما کپی/Bundle نمی‌شود؛ شکست این Build نیز فقط Warning می‌دهد و Exit Code موفق برمی‌گرداند.
- `update_kira.bat:137-158` — وجود ASR exe بررسی می‌شود، اما نسخهٔ جدید آن در Installer/Resource قرار نمی‌گیرد.
- `ui/src-tauri/tauri.conf.json:39-53` — `bundle.resources` برای ASR Host تعریف نشده است.
- `.github/workflows/windows-desktop.yml:64-89` — Workflow Installer فقط پکیج‌های مشخص‌شده را تست و Tauri Installer را Build می‌کند؛ ASR Host جداگانه Build/Bundle نمی‌شود.

**Root Cause**
- در اجرای Development، مسیر exe زیر `rust/target/release` است و یکی از Ancestorها Repository Root را پیدا می‌کند.
- پس از نصب، exe داخل مسیر نصب (مثلاً Program Files) قرار می‌گیرد؛ هیچ Ancestor آن `rust/Cargo.toml` ندارد.
- Installer نیز `kira_voice_asr_host.exe` را به‌عنوان Resource همراه برنامه قرار نمی‌دهد و هیچ‌کدام از `KIRA_PROJECT_ROOT` یا `KIRA_VOICE_ASR_HOST` در Launcher/Installer تنظیم نمی‌شوند.
- بنابراین `local_voice_config` در نسخهٔ نصب‌شده با خطای Configuration برمی‌گردد و Local Voice/ASR بالا نمی‌آید، حتی اگر مدل‌ها و Piper در Data Directory نصب باشند.

**اثر**
- Local Voice در اجرای Development می‌تواند کار کند اما در نسخهٔ نصب‌شده از کار می‌افتد؛ این یک اختلاف جدی بین Build و Installer است.

**اصلاح و پذیرش**
- ASR Host را در Windows Installer به‌صورت Resource/sidecar نسخه‌بندی‌شده Bundle کنید و مسیر آن را از Tauri resource directory یا مسیر نصب معتبر resolve کنید؛ وابستگی به Repository Root حذف شود.
- Workflow ویندوز باید ASR Host را با همان target/profile بسازد، وجود فایل را assert کند و محتوای Installer را برای حضور آن بررسی کند. اگر Build آن شکست خورد، Pipeline باید Fail شود؛ Warning همراه Exit Code صفر کافی نیست.
- تست نصب واقعی روی ماشین/مسیر فاقد سورس Git: اجرای Local Voice باید ASR host را از مسیر نصب پیدا کند؛ هیچ متغیر محیطی دستی یا Repository checkout نباید لازم باشد.

### BUG-066 — خروج عادی Workerها به‌عنوان Crash Evidence با Exit Code نامشخص ثبت می‌شود
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی**

**مکان‌ها**
- `rust/kira_host/src/chat.rs:351-359` — `ChatWorkerExitGuard::drop` برای خروج عادی و Panic هر دو `exit_code: None` ثبت می‌کند.
- `rust/kira_host/src/device.rs:47-60` — `DeviceWorkerExitGuard` همین رفتار را دارد.
- `rust/kira_voice_runtime/src/asr.rs` و `tts.rs` — Guardهای Worker مشابه.
- `rust/kira_app/src/crash_evidence.rs:35-58` — `None` فقط «نامشخص» است و وضعیت Normal/Panic را مشخص نمی‌کند.
- `rust/kira_host/src/chat_tools.rs:445-470` — این رکوردها به ابزار `kira_crash_evidence` ارائه می‌شوند.

**Root Cause**
- Guardها در Drop بدون بررسی `std::thread::panicking()`، برای هر پایان Thread یک `NativeWorkerExit` با `exit_code=None` ثبت می‌کنند.
- همان رکورد برای پایان عادی Worker چت پس از اتمام صف و خروج ناشی از Panic استفاده می‌شود؛ بنابراین ابزار تشخیصی نمی‌تواند این دو را از هم تفکیک کند.

**اثر**
- هر پایان عادی Worker می‌تواند به‌صورت Crash/Worker Exit نامشخص در گزارش تشخیصی ظاهر شود؛ نرخ false-positive بالا می‌رود و شواهد واقعی Panic در میان رکوردهای عادی گم می‌شوند.
- رکوردهای عادی به صف و فایل Crash Evidence فشار می‌آورند و ظرفیت محدود آن را زودتر مصرف می‌کنند.

**اصلاح و پذیرش**
- در Drop، پایان عادی را با `exit_code: Some(0)` یا رویداد lifecycle جدا ثبت کنید؛ Panic را با وضعیت صریح abnormal ثبت کنید.
- بهتر است فقط Panic/abnormal exit وارد Crash Evidence شود و lifecycle عادی در Telemetry بماند.
- تست برای Drop عادی و unwinding: Normal نباید به‌عنوان Crash گزارش شود؛ Panic باید با kind و status قابل تشخیص ثبت شود.

### BUG-067 — ExecutionBroker هنگام Cancel منتظر Adapter می‌ماند و Threadهای Timeoutشده را بدون مالکیت رها می‌کند
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از منطق Broker**

**مکان‌ها**
- `rust/kira_capability/src/broker.rs:101-145` — `run_with_deadline`
- `rust/kira_capability/src/broker.rs:205-229` — مدیریت Timeout/Cancelled در `execute`
- `rust/kira_host/src/chat_tools.rs:370-430` — Adapterهای Diagnostics؛ پارامتر Cancel نادیده گرفته می‌شود.

**Root Cause**
- `run_with_deadline` با Cancel شدن درخواست فقط `worker_cancel=true` می‌کند، اما حلقه همچنان تا دریافت پاسخ یا پایان Deadline منتظر می‌ماند؛ مسیر فوری برای بازگشت Cancelled ندارد.
- اگر Deadline برسد، تابع `None` برمی‌گرداند و JoinHandle Worker را نگه نمی‌دارد؛ Adapter غیرهمکار پس از Timeout به‌صورت Detached ادامه می‌دهد.
- `RuntimeDiagnosticsAdapter::execute` نیز `cancel` را با نام `_cancel` نادیده می‌گیرد؛ بنابراین Health/File Read پس از Cancel یا Timeout می‌تواند ادامه پیدا کند.
- `rust/kira_host/src/mcp_http.rs:226-255, 262-296` — `HttpTransport::take_response` بدنهٔ پاسخ را با `read_to_end` تا سقف ۳MB به‌صورت blocking می‌خواند؛ `request_inner` فقط قبل از درخواست و پس از پایان کامل Read، Cancel را بررسی می‌کند. در نتیجه Cancel در حین پاسخ HTTP تا پایان Read یا Timeout (حداکثر ۴۰ ثانیه) اثر نمی‌کند.
- `rust/kira_host/src/mcp_runtime.rs:470-493` — هر درخواست برای همان Server روی `client.lock()` به‌صورت blocking منتظر می‌ماند؛ این انتظار نه cancellation-aware است و نه Deadline جداگانه دارد. یک Tool call گیرکرده می‌تواند تمام درخواست‌های بعدی همان MCP Server را تا پایان قفل معطل کند؛ حتی اگر درخواست منتظرکننده از سمت Broker Timeout شده باشد.
- `rust/kira_research/src/mcp/http.rs:80-103` و `rust/kira_research/src/adapter_ureq.rs:186-258` — HTTP MCP نیز فقط پیش از شروع POST، Cancel را بررسی می‌کند؛ `ureq` POST به‌صورت blocking تا Timeout ادامه می‌یابد و Cancel حین ارسال/انتظار پاسخ نمی‌تواند آن را متوقف کند.

**اثر**
- لغو Tool ممکن است تا پایان Adapter یا کل Deadline تأخیر داشته باشد؛ چت در وضعیت Cancelled سریع به پایان نمی‌رسد.
- Adapterهای گیرکرده می‌توانند Threadهای Detached باقی بگذارند؛ اجرای درخواست‌های متعدد با Deadlineهای متفاوت می‌تواند منابع را مصرف کند و Single-flight فقط تا لحظهٔ Timeout محافظت می‌کند.

**اصلاح و پذیرش**
- قرارداد Adapter را صریح کنید: Cancel باید در تمام مسیرهای blocking رعایت شود و عملیات‌های فایل/Health باید cancellation-aware باشند.
- Broker پس از Cancel باید وضعیت را سریع و قطعی تعیین کند؛ برای Worker غیرقابل‌قطع، مالکیت/ظرفیت محدود و سیاست reaping لازم است تا Threadهای Detached نامحدود نشوند.
- برای Timeout نیز Workerهای باقی‌مانده باید در شمارندهٔ active باقی بمانند تا Single-flight و ظرفیت اجرا تا پایان واقعی رعایت شود.
- تست Adapterهای cooperative و non-cooperative: Cancel سریع، Timeout، عدم رشد نامحدود Threadها، عدم اجرای موازی همان digest و حفظ نتیجهٔ terminal دقیقاً یک‌بار.

### BUG-068 — Redactor در ExecutionBroker مقدار Secret چندکلمه‌ای/JSON را کامل نمی‌پوشاند
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از الگوریتم**

**مکان‌ها**
- `rust/kira_capability/src/broker.rs:38-67` — `redact`
- `rust/kira_capability/src/broker.rs:84-99` — `args_brief`
- `rust/kira_capability/src/broker.rs:168-177` — Redaction خروجی Adapter پیش از تحویل/ثبت
- `rust/kira_host/src/mcp_runtime.rs:603-614` — تبدیل نتیجهٔ MCP به JSON که از همین Redactor عبور می‌کند.

**Root Cause**
- Redactor مقدار Secret را فقط تا اولین whitespace بعد از marker می‌پوشاند و quoted value را به‌عنوان یک مقدار کامل parse نمی‌کند.
- برای خروجی JSON مانند `{"api_key":"my secret phrase"}`، فقط بخش اول مقدار ممکن است پوشانده شود و ادامهٔ `secret phrase` در متن خروجی باقی بماند.
- مقدارهای Authorization به شکل `Bearer abc...` نیز مشکل دارند: Redactor ممکن است فقط کلمهٔ `Bearer` را بپوشاند و خود Token را باقی بگذارد. توکن‌های unstructured مانند `sk-...`، Cookie، Credential و Private Key نیز پوشش کامل ندارند؛ درحالی‌که Telemetry sanitizer مسیر مستقل و قوی‌تری دارد.

**اثر**
- بخشی از Secret خروجی ابزار خارجی/MCP می‌تواند به مدل و Journal نشت کند و سپس در درخواست Provider بعدی ارسال شود.
- تفاوت Redactor بین Capability Broker و Telemetry باعث می‌شود کاربر تصور کند همهٔ خروجی‌ها یکسان محافظت می‌شوند، درحالی‌که چنین نیست.

**اصلاح و پذیرش**
- یک Sanitizer مرکزی و ساختاریافته برای JSON و متن بسازید؛ مقدارهای کلیدهای حساس باید کامل، از شروع تا پایان quoted/multiline value حذف شوند.
- الگوهای توکن‌های شناخته‌شده و PEM/JWT نیز در خروجی‌های خارجی پوشش داده شوند، بدون حذف بی‌دلیل متن عادی.
- تست برای JSON quoted multiword, escaped quotes, multiline values, Bearer, JWT, PEM, `sk-`, `ghp_`, Google keys و متن فارسی/انگلیسی اضافه شود.
- تست ثابت کند Secret نه در متن Tool Result و نه در Audit Journal باقی نمی‌ماند.

### BUG-069 — Race در CancelToken::child می‌تواند Child Token را از Cancel والد جا بیندازد
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از ترتیب هم‌زمانی**

**مکان‌ها**
- `rust/kira_app/src/cancel.rs:25-31` — `CancelToken::child`
- `rust/kira_app/src/cancel.rs:34-40` — `CancelToken::cancel`

**Root Cause**
- `child()` ابتدا Flag والد را بدون قفل بررسی می‌کند و سپس جداگانه قفل `children` را می‌گیرد و Child را اضافه می‌کند.
- اگر Thread اول بین این دو مرحله متوقف شود، Thread دوم می‌تواند Flag والد را Set کند و لیست Childها را درحالی‌که هنوز خالی است Clone کند؛ سپس Thread اول Child را به لیست اضافه می‌کند، بدون اینکه Cancel شود.
- Child تازه‌ساخته‌شده درحالی زنده می‌ماند که والدش Cancel شده است؛ این نقض قرارداد cancellation tree است.

**اثر**
- عملیات فرزند (Tool/Worker/Reflection) ممکن است پس از Cancel درخواست والد همچنان اجرا شود؛ در عملیات غیرقابل‌قطع یا دارای Side Effect، Cancel دیگر مرز قابل‌اعتماد نیست.

**اصلاح و پذیرش**
- بررسی Flag والد و ثبت Child باید زیر همان قفل `children` انجام شود؛ `cancel()` نیز باید ترتیب Lock/Flag را طوری حفظ کند که یا Child در Snapshot لغو قرار بگیرد یا هنگام ثبت، وضعیت Cancel شده را ببیند.
- از Lock Ordering ثابت استفاده شود و هیچ مسیر بازگشتی/Deadlock ایجاد نشود.
- تست هم‌زمانی deterministic با Barrier برای هر دو ترتیب race اضافه شود: Cancel پیش از ثبت Child و Cancel پس از بررسی اولیه اما پیش از ثبت؛ در هر حالت Child باید Cancel شده باشد.

### BUG-070 — ProjectStore خطای خواندن فایل را به‌عنوان Registry خالی تفسیر می‌کند و امکان بازنویسی داده‌ها را می‌دهد
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از مسیر خطا**

**مکان‌ها**
- `rust/kira_host/src/project.rs:38-49` — `ProjectStore::open`
- `rust/kira_host/src/project.rs:56-62` — Persist روی همان فایل اصلی

**Root Cause**
- `read(&file)` برای تمام خطاهای I/O غیر از موفقیت، از جمله `PermissionDenied`، `SharingViolation` و خطاهای موقت دیسک، وارد `Err(_)` می‌شود و `State::default()` برمی‌گرداند.
- این وضعیت از فایل واقعاً وجودنداشته (NotFound) تفکیک نمی‌شود؛ در نتیجه UI فهرست خالی نشان می‌دهد و اولین تغییر بعدی می‌تواند روی همان `projects.json` ذخیره شود، بدون اینکه دادهٔ قبلی بارگذاری شده باشد.

**اثر**
- اختلال موقت دسترسی به فایل می‌تواند به ظاهر خالی‌شدن Project Registry و در صورت موفق‌شدن Persist بعدی، از دست‌رفتن فهرست پروژه‌های قبلی منجر شود.

**اصلاح و پذیرش**
- فقط `NotFound` باید Registry خالی بسازد؛ سایر خطاهای I/O باید با خطای startup/registry unavailable fail-closed شوند و فایل اصلی دست‌نخورده بماند.
- خطای JSON خراب را نیز جدا از خطای I/O نگه دارید؛ انتقال فایل خراب باید collision-safe باشد و شکست انتقال نباید به‌صورت نادیده گرفته‌شده پنهان شود.
- تست با فایل غیرقابل‌خواندن/خطای I/O تزریق‌شده: Registry نباید خالی و قابل‌نوشتن شود و هیچ Persist نباید روی دادهٔ قبلی انجام شود.

### BUG-071 — character.create در شکست ذخیرهٔ Prompt پروفایل ساخته‌شده را یتیم باقی می‌گذارد
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از تراکنش چندمرحله‌ای**

**مکان‌ها**
- `rust/kira_host/src/identity.rs:232-267` — Handler مربوط به `character.create`
- `rust/kira_app/src/session.rs:330-343` — `CharacterSessionCoordinator::create_profile`
- `rust/kira_app/src/character_profiles.rs:500-544` — Create و Update دو Commit مستقل دارند.

**Root Cause**
- Handler ابتدا `coordinator.create_profile` را اجرا می‌کند؛ این عملیات پروفایل را در Repository ذخیره و Character را در SessionManager ثبت می‌کند.
- اگر payload شامل `prompt` باشد، Handler بعداً در یک Commit جداگانه `system_prompt` را ذخیره می‌کند.
- اگر Commit دوم به علت خطای Repository/دیسک شکست بخورد، Handler خطا برمی‌گرداند اما پروفایل و Character ثبت‌شده باقی می‌مانند؛ درخواست از دید UI ناموفق بوده ولی اثر جانبی کامل پاک‌سازی نشده است.

**اثر**
- پروفایل ناخواسته یا ناقص در فهرست Characterها باقی می‌ماند و ممکن است کاربر با Retry پروفایل تکراری دیگری بسازد.

**اصلاح و پذیرش**
- ساخت پروفایل و اعمال Prompt اولیه باید در یک Repository transaction/یک Commit انجام شود؛ یا در صورت شکست مرحلهٔ دوم، rollback امن و unregister کردن Character تضمین شود.
- تست با Repository که Commit دوم را عمداً Fail می‌کند: پس از پاسخ خطا، هیچ پروفایل یا Character اضافه‌ای نباید باقی بماند و retry باید idempotent باشد.

### BUG-072 — Kode Process Runner پس از خروج Process اصلی روی Pipe Readerهای فرزندِ باقی‌مانده بی‌نهایت Join می‌کند
**شدت: Critical | اولویت: P0 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از ترتیب اجرا**

**مکان‌ها**
- `rust/kira_kode/src/process.rs:192-218` — ساخت و نگهداری stdout/stderr readerها و تشخیص خروج Process اصلی
- `rust/kira_kode/src/process.rs:238-241` — Join بدون Deadline روی Readerها
- `rust/kira_kode/src/process.rs:104-120` — Kill process tree فقط در Timeout/Cancel انجام می‌شود.

**Root Cause**
- اگر فرمان اجراشده یک Child/Background Process بسازد و آن Process handleهای stdout یا stderr را به ارث ببرد، Process اصلی می‌تواند با Exit Code موفق خارج شود ولی Pipeها همچنان باز بمانند.
- Runner خروج Process اصلی را تشخیص می‌دهد و از حلقهٔ Timeout خارج می‌شود، اما سپس روی هر دو Reader با `join()` بدون مهلت منتظر EOF می‌ماند.
- چون در مسیر Exit عادی process tree خاتمه داده نمی‌شود، Readerها ممکن است تا پایان Process فرزند (حتی نامحدود) باز بمانند؛ Timeout اصلی دیگر اعمال نمی‌شود.

**اثر**
- یک دستور Kode که Child Process پس‌زمینه ایجاد کند می‌تواند Worker چت/Kode را برای مدت نامحدود متوقف کند، با اینکه Process اصلی با موفقیت تمام شده و Timeout هم تنظیم شده است.
- Shutdown یا ادامهٔ Tool Loop همان Session می‌تواند معطل بماند.

**اصلاح و پذیرش**
- پایان Process اصلی نباید به معنی EOF قطعی Pipeها فرض شود؛ Join Readerها باید Deadline مستقل داشته باشد.
- پس از خروج عادی Process اصلی، اگر Pipeها تا Grace Deadline بسته نشدند، تمام descendants همان process group/job object خاتمه داده شوند و سپس Readerها Drain/Join شوند.
- در Windows از Job Object با `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` یا سازوکار معادل استفاده شود؛ در Unix process group باید در مسیر خروج عادی نیز قابل جمع‌آوری باشد.
- تست: فرمانی که یک Process پس‌زمینه با stdout/stderr موروثی ایجاد می‌کند و والد فوراً خارج می‌شود؛ Runner باید در زمان محدود برگردد، Child را پاک‌سازی کند و هیچ Reader Threadی باقی نگذارد.

### BUG-073 — Host Shutdown، Kode Runهای مستقل را Cancel نمی‌کند و Processهای اجراشده می‌توانند بعد از بسته‌شدن برنامه ادامه دهند
**شدت: Critical | اولویت: P0 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: بالا از Wiring فعلی**

**مکان‌ها**
- `rust/kira_host/src/bootstrap.rs:726-744` — KodeService در Host نگهداری می‌شود، اما `Host::close` فقط Dispatcher را می‌بندد.
- `rust/kira_host/src/kode.rs:297-317` — فقط `stop_session` برای Cancel کردن Kode Runها وجود دارد.
- `rust/kira_host/src/kode.rs:331-420` — `coding.start` Worker مستقل می‌سازد و Control را در Map نگه می‌دارد.
- `rust/kira_host/src/identity.rs:344-367` — Stop Hook فقط برای فرمان `coding.stop` استفاده می‌شود.

**Root Cause**
- Kode Runهای `coding.start` یک `AtomicBool` مستقل دارند و در RequestRegistry/SessionManager به‌عنوان Chat Request ثبت نمی‌شوند.
- Shutdown Runtime از طریق SessionRuntimeService فقط Requestهای ثبت‌شدهٔ Session را Cancel می‌کند؛ Kode Runهای مستقل در آن فهرست نیستند.
- `Host::close` نیز `KodeService::stop_session` یا معادل Cancel-all را فراخوانی نمی‌کند و KodeService هیچ Drop/Shutdown hook برای Cancel کردن Runهای فعال ندارد.
- Worker closure خودش `Arc<KodeService>` را نگه می‌دارد؛ بنابراین Drop شدن Host به‌تنهایی Worker را متوقف نمی‌کند.

**اثر**
- با بستن Kira درحالی‌که Kode در حال اجرای فرمان یا انتظار Approval است، عملیات و Child Processها می‌توانند بعد از بسته‌شدن UI ادامه یابند؛ احتمال تغییر فایل‌های Workspace پس از خروج کاربر و باقی‌ماندن Processهای ناخواسته وجود دارد.

**اصلاح و پذیرش**
- KodeService باید Shutdown صریح و Cancel-all داشته باشد؛ پیش از بستن Dispatcher/Runtime، تمام Controlها Cancel و Approvalهای منتظر با `false` بیدار شوند.
- Host Shutdown باید تا یک Grace Deadline محدود، پایان Workerها و خاتمهٔ Process Treeها را Drain کند؛ پس از Deadline، وضعیت باقی‌مانده باید قابل‌گزارش باشد و هیچ عملیات جدیدی پذیرفته نشود.
- Kode Runها باید در چرخهٔ عمر Session/Runtime ثبت شوند یا Service-owned شوند؛ بستن Session و Shutdown باید دقیقاً همان Runهای متعلق را Cancel کند.
- تست Integration: Kode در یک Process طولانی یا Approval wait قرار بگیرد، Host shutdown شود؛ Process باید در مهلت مشخص خاتمه یابد، هیچ write بعد از shutdown رخ ندهد و Registry خالی شود.

### BUG-074 — دکمهٔ Stop در UI برای Kode پاسخ Object را با Boolean مقایسه می‌کند و توقف موفق را خطا نشان می‌دهد
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از قرارداد IPC**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:1485-1499` — تابع `cancel`
- `rust/kira_host/src/identity.rs:344-367` — Handler فرمان `coding.stop`

**Root Cause**
- Host برای `coding.stop` یک Object با شکل `{ stopped: number, result: boolean }` برمی‌گرداند.
- UI کل پاسخ را در متغیر `stopped` می‌گیرد و شرط `stopped !== true` را بررسی می‌کند؛ چون پاسخ همیشه Object است، حتی وقتی `result: true` و تعداد توقف‌ها مثبت است، UI خطای «Kode did not confirm an active operation» نشان می‌دهد.

**اثر**
- درخواست توقف Kode به Host می‌رسد و ممکن است واقعاً اجرا شود، اما UI موفقیت را تشخیص نمی‌دهد، پیام خطا نشان می‌دهد و وضعیت کاربر گمراه‌کننده می‌شود.

**اصلاح و پذیرش**
- قرارداد را با بررسی `stopped?.result === true` و `stopped?.stopped > 0` مصرف کنید؛ حالت صفر باید پیام مستقل «عملیات فعالی برای توقف وجود ندارد» داشته باشد.
- تست UI با پاسخ‌های `{stopped: 1, result: true}`، `{stopped: 0, result: false}` و خطای IPC اضافه شود.

### BUG-077 — News Fetch فقط Read Timeout دارد و پاسخ قطره‌ای می‌تواند Refresh را برای مدت نامحدود نگه دارد
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از semantics timeout**

**مکان‌ها**
- `rust/kira_news/src/fetch.rs:118-174` — `fetch` و `AgentBuilder::timeout_read`
- `rust/kira_news/src/collect.rs:63-78` — Fetch هر Feed بدون Deadline کلی
- `rust/kira_news/src/service.rs:112-178` — Worker Refresh تا پایان Collect در حالت refreshing می‌ماند.

**Root Cause**
- `timeout_read(timeout)` مهلت هر عملیات Read را محدود می‌کند، نه مدت کل Fetch را.
- سرور می‌تواند هر بار پیش از پایان Read Timeout مقدار بسیار کمی داده بفرستد؛ در این حالت `read_to_end` تا رسیدن به EOF یا سقف بایت‌ها ادامه می‌دهد و Deadline کلی وجود ندارد.
- Refresh Worker در این مدت در `collect_character` می‌ماند؛ وضعیت refreshing برای Character آزاد نمی‌شود و Refresh بعدی رد می‌شود.

**اثر**
- یک Feed کند یا مخرب می‌تواند Refresh یک Character را عملاً برای مدت نامحدود معلق کند؛ چون News generation بین Characterها نیز Serialize شده، در صورت رسیدن Worker به مرحلهٔ مدل می‌تواند صف سایر Refreshها را هم عقب بیندازد.

**اصلاح و پذیرش**
- برای هر Fetch یک Deadline monotonic کلی مستقل از Read Timeout تعریف کنید و در طول دریافت، با Readهای chunked و قابل‌قطع آن را بررسی کنید.
- سقف تعداد بایت، تعداد Redirect و سقف زمان کلی هر چرخهٔ Collect نیز مستقل و قابل‌آزمون باشند.
- تست سرور آهسته‌ای که هر چند ثانیه یک بایت می‌فرستد: Fetch باید در Deadline کلی قطع شود و وضعیت Refresh آزاد بماند.

### BUG-078 — Orchestrator پس از Finish، Reservation و Decision را نگه می‌دارد و حافظهٔ Capture در طول عمر برنامه رشد می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از مسیر موفق Capture**

**مکان‌ها**
- `rust/kira_vision/src/orchestrator.rs:118-156` — ثبت `decisions` و `reserved`
- `rust/kira_vision/src/orchestrator.rs:220-222` — `finish` فقط `in_flight` را پاک می‌کند.
- `rust/kira_host/src/capture.rs:124-136` — مسیر موفق Capture پس از `take()`، `finish()` را فراخوانی می‌کند.

**Root Cause**
- هر تصمیم موفق `Analysis/Live` یک Entry در `reserved` و `decisions` ایجاد می‌کند.
- در مسیر موفق، `finish()` فقط `in_flight` را حذف می‌کند و Reservation باقی می‌ماند.
- Cleanup در `decide()` هنگام رسیدن `decisions` به ۴۰۹۶، تمام کلیدهای `reserved` را نگه می‌دارد؛ چون `finish()` آن‌ها را حذف نمی‌کند، تعداد Entryهای نگه‌داشته‌شده هیچ‌وقت کاهش نمی‌یابد.
- `sent` باید تا پایان پنجرهٔ ۶۰ ثانیه برای Rate Limit باقی بماند، اما `reserved` فقط برای rollback مسیرهای شکست لازم است و نباید پس از Finish باقی بماند.

**اثر**
- در Capture موفق و مکرر، Mapهای `reserved` و `decisions` به‌صورت نامحدود رشد می‌کنند؛ حتی اگر صف و تعداد Frameهای هم‌زمان محدود باشد.
- Capture Worker در طول عمر طولانی Kira به‌تدریج حافظهٔ بیشتری مصرف می‌کند و Cleanup فعلی عملاً نمی‌تواند Entryهای موفق قدیمی را آزاد کند.

**اصلاح و پذیرش**
- در `finish()`، Reservation و Decision مربوط به Frame نهایی را حذف کنید اما Timestamp آن را در `sent` نگه دارید تا Rate Limit شصت‌ثانیه‌ای درست بماند.
- برای Decisionهای Drop نیز سیاست پاک‌سازی bounded با سقف ثابت و بدون نگه‌داشتن Frameهای تمام‌شده اعمال شود.
- تست هزاران Capture موفق: `reserved` و `decisions` باید bounded بمانند و `sent` فقط پنجرهٔ Rate Limit را نگه دارد؛ تست `abandon()` نیز باید بودجه را فوراً آزاد کند.

### BUG-079 — انتخاب Device هنگام بازشدن Voice Session، Session درحال‌راه‌اندازی را متوقف نمی‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از شرط‌های Handler**

**مکان‌ها**
- `rust/kira_host/src/device.rs:1109-1147` — شاخهٔ `select_devices`
- `rust/kira_host/src/device.rs:1098-1107` — شاخهٔ `set_route` برای مقایسهٔ رفتار صحیح

**Root Cause**
- `set_route` در صورت `active_route.is_some() || opening`، Session فعلی را می‌بندد.
- اما `select_devices` فقط `active_route.is_some()` را بررسی می‌کند و `opening` را نادیده می‌گیرد.
- در نتیجه اگر کاربر هنگام `VoicePhase::Opening` دستگاه ورودی/خروجی را تغییر دهد، Handler تنظیمات جدید را ذخیره می‌کند ولی Worker بازشدن Voice که قبلاً با Config قدیمی ساخته شده، بدون Cancel ادامه می‌دهد و ممکن است با Device قبلی فعال شود.

**اثر**
- UI انتخاب دستگاه جدید را موفق نشان می‌دهد اما Voice Session تازه‌فعال‌شده می‌تواند همچنان از دستگاه قبلی استفاده کند؛ وضعیت ذخیره‌شده و Runtime از هم واگرا می‌شوند.

**اصلاح و پذیرش**
- شرط توقف Session در `select_devices` باید `active_route.is_some() || opening` باشد؛ ترتیب Stop و Persist نیز باید اتمیک/قابل‌بازیابی باقی بماند.
- تست Integration با Voice open worker مسدودشده: انتخاب دستگاه در حالت Opening باید Open قبلی را Cancel کند، تنظیمات جدید ذخیره شود و هیچ Session با Device قدیمی Active نشود.

### BUG-080 — پاسخ دیررس Load Older Messages می‌تواند تاریخچهٔ گفتگوی قبلی را به گفتگوی جدید تزریق کند
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از نبود Guard پس از await**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:567-585` — `loadOlderMessages`
- `ui/src/chat/ChatWorkspace.jsx:700-756` — مسیرهای بارگذاری و Refresh فعلی که برای بعضی درخواست‌ها Guard نسل دارند.

**Root Cause**
- `loadOlderMessages` شناسهٔ Character و Conversation را از Refها در ابتدای درخواست می‌خواند و `chat.get_messages` را await می‌کند.
- پس از برگشت پاسخ، بدون بررسی اینکه کاربر هنوز در همان Character/Conversation است، `setMessages(current => [...older, ...current])` و `setHasMoreMessages` را اجرا می‌کند.
- اگر کاربر حین درخواست گفتگوی دیگری را باز کند، پاسخ قدیمی به state گفتگوی جدید prepend می‌شود. در مقایسه، `refreshActiveConversation` از `streamGenerationRef` برای جلوگیری از اعمال پاسخ stale استفاده می‌کند.

**اثر**
- پیام‌های دو گفتگو در UI مخلوط می‌شوند؛ ممکن است کاربر محتوای خصوصی گفتگوی قبلی را داخل گفتگوی فعلی ببیند و عملیات بعدی روی Transcript اشتباه انجام شود.

**اصلاح و پذیرش**
- پیش از await، هویت Character/Conversation و یک generation مشخص ثبت شود؛ پس از پاسخ و در finally، فقط اگر هر سه هنوز با state فعال برابرند، messages/hasMore/loading/error تغییر کنند.
- هنگام تعویض گفتگو، درخواست قبلی با AbortController یا generation invalidation بی‌اثر شود.
- تست UI با دو درخواست کنترل‌شده: درخواست صفحهٔ قدیمی A دیرتر از بارگذاری گفتگوی B برگردد؛ هیچ پیام، خطا یا pagination state متعلق به A نباید در B اعمال شود.

### BUG-081 — بارگذاری اولیهٔ Messages بدون Generation Guard می‌تواند پاسخ گفتگوی قبلی را روی گفتگوی جدید بنویسد
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از مسیر state update پس از await**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:533-562` — `loadMessages`
- `ui/src/chat/ChatWorkspace.jsx:590-602` — `loadConversations` بلافاصله پس از تغییر Conversation، بارگذاری را await می‌کند.
- `ui/src/chat/ChatWorkspace.jsx:608-680` — `loadWorkspace` نیز چند درخواست متوالی و بارگذاری Transcript دارد.
- `ui/src/chat/ChatWorkspace.jsx:724-738` — `refreshActiveConversation` فقط `streamGenerationRef` را بعد از await بررسی می‌کند؛ تعویض Conversation این Generation را افزایش نمی‌دهد، بنابراین پاسخ Transcript مربوط به A می‌تواند پس از بازشدن B روی UI نوشته شود.
- `ui/src/chat/ChatWorkspace.jsx:923-943, 960-1028` — `selectConversation` و `changeCharacter` نیز چند IPC متوالی را بدون selection-generation guard اجرا می‌کنند؛ نتایج دیررس می‌توانند session/conversation و Transcript را با انتخاب جدید ناسازگار کنند.

**Root Cause**
- `loadMessages(characterId, conversationId)` بعد از `await call("chat.get_messages", ...)` بدون بررسی فعال‌بودن همان Character/Conversation، `setMessages`, `setHasMoreMessages` و `setLoadingOlderMessages` را اجرا می‌کند.
- اگر بارگذاری A دیرتر از بارگذاری B تمام شود، پاسخ A می‌تواند Transcript گفتگوی B را جایگزین کند؛ حتی شاخهٔ ورودی خالی نیز می‌تواند state گفتگوی جدید را پاک کند.
- در همان فایل، `refreshActiveConversation` از `streamGenerationRef` استفاده می‌کند، اما `loadMessages` چنین محافظی ندارد.

**اثر**
- تاریخچهٔ دو گفتگو در UI جابه‌جا یا مخلوط می‌شود و ممکن است محتوای Character/Conversation قبلی در پنجرهٔ فعلی نمایش داده شود.

**اصلاح و پذیرش**
- یک Conversation Load Generation مرکزی اضافه شود؛ هر تعویض Character/Conversation نسل را افزایش دهد و تمام نتایج load فقط در صورت تطبیق generation و هر دو شناسه مجاز به تغییر state باشند.
- همین Guard باید برای success، empty result، error و finally اعمال شود تا درخواست stale نتواند loading/error/pagination state را نیز تغییر دهد.
- تست کنترل‌شدهٔ دو بارگذاری هم‌زمان A و B با ترتیب پاسخ معکوس؛ فقط Transcript و وضعیت B باید در UI باقی بماند.

### BUG-083 — vision.set_budget دو تنظیم مرتبط را در دو Commit مستقل ذخیره می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از Handler**

**مکان‌ها**
- `rust/kira_host/src/device.rs:966-980` — Handler مربوط به `vision.set_budget`
- `rust/kira_host/src/settings_runtime.rs:888-893` — API اتمیک `SettingsHandle::set_many`

**Root Cause**
- Handler ابتدا `eye_live_min_interval_seconds` را با `SettingsHandle::set` ذخیره می‌کند و سپس در یک فراخوانی مستقل `eye_live_max_frames_per_minute` را می‌نویسد.
- اگر Commit دوم به علت خطای I/O، Revision Conflict یا خطای Repository شکست بخورد، مقدار اول باقی می‌ماند ولی Handler خطا برمی‌گرداند.
- برای همین نوع تغییر چندکلیدی، Settings Runtime از قبل `set_many` با یک Commit و انتشار رویداد هماهنگ دارد.

**اثر**
- کاربر درخواست تغییر Budget را ناموفق می‌بیند اما بخشی از تنظیمات اعمال شده است؛ مقدار ذخیره‌شده می‌تواند ترکیبی از Budget جدید و قدیمی باشد.

**اصلاح و پذیرش**
- هر دو مقدار پس از clamp/normalize در یک BTreeMap ساخته و با یک `set_many` Commit شوند.
- تست با Repository که Commit را Fail می‌کند: هر دو مقدار و Revision باید بدون تغییر بمانند؛ تست موفق نیز باید هر دو مقدار را با یک Revision منتشر کند.

### BUG-084 — vision.allow_window از الگوی Read-Modify-Write غیراتمیک استفاده می‌کند و Ruleهای هم‌زمان را گم می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از Handler**

**مکان‌ها**
- `rust/kira_host/src/device.rs:982-1008` — Handler مربوط به `vision.allow_window`
- `rust/kira_host/src/settings_runtime.rs:864-893` — Read و Write مستقل Settings

**Root Cause**
- Handler ابتدا Allowlist فعلی را با `get` می‌خواند، سپس Rule جدید را در حافظه اضافه می‌کند و در پایان با `set` ذخیره می‌کند.
- دو درخواست هم‌زمان می‌توانند هر دو مقدار قدیمی را بخوانند؛ سپس هر کدام نسخهٔ جداگانه را ذخیره می‌کند و Commit آخر، Rule درخواست دیگر را overwrite می‌کند.
- قفل داخلی Settings فقط هر Read یا Write را جداگانه Serialize می‌کند و کل چرخهٔ Read-Modify-Write را اتمیک نمی‌کند.

**اثر**
- افزودن هم‌زمان چند استثنای Privacy می‌تواند باعث حذف بی‌صدای Ruleهای قبلی از Allowlist شود.

**اصلاح و پذیرش**
- عملیات Add Rule باید داخل یک Mutation اتمیک در Settings Runtime اجرا شود؛ بررسی Duplicate و Append باید در همان writer transaction باشند.
- تست دو درخواست هم‌زمان با Barrier: هر دو Rule باید پس از پایان درخواست‌ها در Allowlist باقی بمانند و هیچ‌کدام روی دیگری overwrite نشود.

### BUG-088 — دانلود مدل ASR فقط Idle Read Timeout دارد؛ Total Deadline ندارد و Cancel حین Read تا ۱۸۰ ثانیه معطل می‌ماند
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از حلقهٔ دانلود**

**مکان‌ها**
- `rust/kira_host/src/model_install.rs:33-45` — Read Timeout قابل تنظیم تا ۱۸۰ ثانیه
- `rust/kira_host/src/model_install.rs:93-158` — `download` و حلقهٔ blocking Read
- `rust/kira_host/src/model_install.rs:162-173` — دانلود چند فایل پشت سر هم بدون Deadline کلی نصب

**Root Cause**
- Cancel فقط پیش از هر `reader.read` بررسی می‌شود؛ اگر Thread در Read blocking باشد، Cancel تا بازگشت Read دیده نمی‌شود.
- `timeout_read` مهلت idle هر Read است و Total Deadline برای هر فایل یا کل نصب تعریف نشده است.
- سرور Slow-Drip می‌تواند قبل از هر Idle Timeout داده بفرستد و دانلود را بسیار طولانی یا عملاً نامحدود نگه دارد؛ در بدترین تنظیم، Cancel حین Read تا ۱۸۰ ثانیه تأخیر دارد.

**اثر**
- لغو نصب مدل ممکن است چند دقیقه طول بکشد و Worker/اتصال/فایل موقت را نگه دارد؛ دانلود از سرور کند می‌تواند ظرفیت نصب و تجربهٔ Voice را مختل کند.

**اصلاح و پذیرش**
- برای هر فایل و کل نصب Deadline monotonic مستقل از Idle Timeout تعریف شود؛ Readها chunked و قابل‌قطع باشند.
- Cancel باید با مکانیزم Abort اتصال، نه فقط Flag قبل از Read، به Reader درحال‌انتظار برسد.
- تست Slow-Drip با دادهٔ دوره‌ای زیر Idle Timeout: نصب باید در Total Deadline متوقف شود؛ تست Cancel در حین Read باید در Grace کوتاه خاتمه یابد و فایل `.part` پاک شود.

### BUG-090 — شکست emotion.activate_character بعد از character.set_active، UI و تنظیم ذخیره‌شده را از هم جدا می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: بالا از ترتیب دو Command**

**مکان‌ها**
- `ui/packages/settings/src/domain-panels.tsx:179-190` — Handler تغییر شخصیت فعال
- `rust/kira_host/src/identity.rs:390-399` — `character.set_active` فقط Preference را ذخیره می‌کند.
- `rust/kira_host/src/emotion.rs:137-143` — `emotion.activate_character` می‌تواند خطای Runtime/Repository برگرداند.

**Root Cause**
- UI ابتدا `character.set_active` را Commit می‌کند و سپس `emotion.activate_character` را در یک IPC مستقل اجرا می‌کند.
- Callback مربوط به `onCharacterChange` فقط پس از موفقیت هر دو فراخوانی اجرا می‌شود.
- اگر فراخوانی دوم شکست بخورد، Preference جدید روی Disk ذخیره شده ولی UI/App Shell همچنان Character قبلی را فعال نگه می‌دارد و پیام خطا نشان می‌دهد.

**اثر**
- وضعیت فعلی برنامه با Active Character ذخیره‌شده ناسازگار می‌شود؛ پس از Restart ممکن است Character جدید فعال شود، درحالی‌که کاربر پیش‌تر تغییر را ناموفق دیده است.

**اصلاح و پذیرش**
- تغییر Active Character و آماده‌سازی Emotion باید از یک Command/Workflow با نتیجهٔ روشن و سیاست rollback یا commit قطعی انجام شود.
- اگر Preference عمداً مستقل است، UI باید پس از موفقیت آن فوراً state فعال را به‌روزرسانی کند و شکست Emotion را به‌عنوان خطای ثانویه گزارش کند؛ نباید کل تغییر را ناموفق جلوه دهد.
- تست با EmotionHandle که `advance` آن Fail می‌کند: state UI و persisted active_id باید طبق قرارداد واحد و بدون اختلاف باقی بمانند.

### BUG-091 — News Settings Panel پاسخ دیررس Character قبلی را بدون Guard روی Character جدید اعمال می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از Effect/Loader**

**مکان‌ها**
- `ui/packages/settings/src/domain-panels.tsx:925-945` — `load` و Effect مربوط به News panel
- `ui/packages/settings/src/domain-panels.tsx:834-854` — `SkillsPanel.load`؛ درخواست‌های `skills.is_enabled` برای Character قدیمی می‌توانند بعد از تغییر Character، `enabled` state جدید را overwrite کنند.
- `ui/packages/settings/src/domain-panels.tsx:1440-1460` — `BrainPanel.load` نیز پس از `brain.status` بدون Guard روی `snapshot` می‌نویسد؛ پاسخ دیررس می‌تواند وضعیت Brain شخصیت قبلی را در پنل شخصیت جدید نشان دهد.

**Root Cause**
- `load`، `currentCharacter` را در closure نگه می‌دارد و پس از `await client.call("news.list", ...)` مستقیماً `setPosts` می‌کند.
- Effect هنگام تغییر Character، متغیر `active` را در cleanup false می‌کند؛ اما این Flag فقط در `catch` بررسی می‌شود و جلوی `setPosts` داخل خود Loader را نمی‌گیرد.
- اگر پاسخ News شخصیت A بعد از پاسخ شخصیت B برسد، داده‌های A در پنل B نمایش داده می‌شود.

**اثر**
- خبرهای Characterها در Settings جابه‌جا نمایش داده می‌شوند و کاربر ممکن است تصور کند Feed شخصیت فعلی از منابع/تنظیمات شخصیت دیگری آمده است.

**اصلاح و پذیرش**
- Loader باید generation یا AbortSignal مربوط به Character داشته باشد و پیش از هر State Update، شناسهٔ Character فعال را بررسی کند.
- تست دو درخواست کنترل‌شده برای A و B با پاسخ معکوس: پس از تغییر به B فقط Feed شخصیت B باید باقی بماند؛ خطا و busy/status نیز نباید از درخواست stale تغییر کند.

### BUG-092 — Refresh خبرهای Chat بین دو await از Character Ref متغیر دوباره‌خوانی می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از Handler UI**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:1428-1442` — `refreshJournal`
- `ui/src/chat/ChatWorkspace.jsx:608-680` — مسیر تغییر Character و بارگذاری Workspace

**Root Cause**
- درخواست اول `news.refresh` با مقدار `activeCharacterRef.current` در لحظهٔ شروع اجرا می‌شود.
- پس از `await`، درخواست دوم `news.list` دوباره Ref را می‌خواند؛ اگر کاربر در این فاصله Character را عوض کرده باشد، Refresh برای A انجام می‌شود ولی Feed مربوط به B خوانده و در UI ثبت می‌شود.
- `newsBusy` نیز تا پایان درخواست A فعال می‌ماند و Refresh برای B را در همین بازه مسدود می‌کند؛ پیام موفقیت/خطا هم بدون Guard به پنل Character جدید می‌رسد.

**اثر**
- خبرهای Characterها ممکن است با وضعیت Refresh اشتباه در UI نمایش داده شوند؛ کاربر می‌تواند تصور کند Feed شخصیت فعلی تازه شده درحالی‌که فقط Feed شخصیت قبلی Refresh شده است.

**اصلاح و پذیرش**
- در شروع عملیات، `characterId` و generation ثابت ثبت شود؛ تمام IPCها از همان شناسه استفاده کنند.
- پس از هر await، فقط اگر Character/generation هنوز فعال است، news/status/error/busy state به‌روزرسانی شود؛ تغییر Character باید درخواست قبلی را بی‌اثر کند.
- تست با Refresh کنترل‌شدهٔ A و تغییر سریع به B: هیچ نتیجه یا status متعلق به A نباید در B نمایش داده شود و B نباید تا پایان A در حالت Busy قفل بماند.

### BUG-094 — Provider SSE Cancellation تا پایان Blocking Read اثر نمی‌کند
**شدت: Major | اولویت: P1 | وضعیت: ARCHIVED — completion recorded; see note above | اطمینان: قطعی از حلقهٔ Stream**

**مکان‌ها**
- `rust/kira_providers/src/common.rs:212-232` — `for_each_line`
- `rust/kira_providers/src/openai.rs:135-148`، `anthropic.rs:118-137`، `gemini.rs:128-147`، `ollama.rs:81-96` — فراخوانی Stream Reader با `BufReader::lines()`
- `rust/kira_chat/src/gateway.rs:282-316` — Gateway تا برگشت Provider منتظر می‌ماند.

**Root Cause**
- `for_each_line` ابتدا `reader.lines()` را برای دریافت خط بعدی اجرا می‌کند و فقط پس از برگشت Read، Flag لغو را بررسی می‌کند.
- اگر Provider پس از ارسال آخرین Chunk اتصال را باز نگه دارد و داده/خط جدیدی نفرستد، Thread در Read blocking می‌ماند؛ `cancel` نمی‌تواند آن Read را بیدار کند.
- Read Timeout در Provider برابر Timeout درخواست است و در مسیر Chat می‌تواند تا ۱۲۰ ثانیه باشد؛ بنابراین Cancel کاربر تا رسیدن داده یا Timeout اثر نمی‌کند.

**اثر**
- Stop/Cancel چت ممکن است تا حدود دو دقیقه معطل بماند؛ Worker و Session در حالت Running باقی می‌مانند و درخواست‌های بعدی همان Session صف می‌شوند.

**اصلاح و پذیرش**
- Stream transport باید Read قابل‌قطع داشته باشد؛ Cancellation باید اتصال/Reader را Abort کند، نه اینکه فقط بین خطوط بررسی شود.
- از Deadline monotonic مشترک برای کل درخواست استفاده شود و پس از Cancel، terminal event در Grace کوتاه منتشر شود.
- تست Provider محلی که یک Chunk می‌فرستد و سپس اتصال را باز و ساکت نگه می‌دارد: با Cancel، Stream در مهلت کوتاه خاتمه یابد، هیچ Worker/Request زنده نماند و Stop UI سریع تأیید شود.


## Intentionally retained in active Bugsbunny

BUG-044 remains in progress. BUG-085 is partial; BUG-087 has a remaining DNS deadline gap; BUG-086 and BUG-089 have conflicting completion records and therefore remain active pending reconciliation. Other TODO entries remain active.
