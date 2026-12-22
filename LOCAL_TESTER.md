# Local Tester

> این فایل فقط چک‌لیست پذیرش Windows توسط مالک است؛ ایجنت‌ها نباید تست نصب‌شده یا تغییرات سیستم/دادهٔ مالک را اجرا کنند. صف فعلاً متوقف است و اجرای تست‌ها فقط با دستور صریح مالک انجام می‌شود.
>
> هر مورد اینجا باید پیاده‌سازی و بررسی‌های قابل‌اجرای ایجنت را پشت سر گذاشته باشد و فقط پذیرش واقعی Windows باقی مانده باشد. وضعیت رسمی هر مورد در `PROJECT_TRACKER.md` یا `Bugsbunny.md` است؛ این فایل فقط دستورالعمل اجرای تست است.
>
> **دروازهٔ فعلی:** آخرین Windows Installer run یعنی [51187629832](https://github.com/alizesta/Kira/actions/runs/51187629832) شکست خورده؛ تست `memory_emotion::tests::memory_embedding_provider_indexes_and_query_failure_falls_back_to_lexical` در `kira-app --lib` fail شده است. تا سبزشدن مجدد Full Windows Installer، هیچ موردی را اجرا نکنید.

## Bugs

### BUG-044 — پذیرش سخت‌افزار صوتی و رفتار نصب‌شده

- **پیش‌نیاز:** Full Windows Installer CI روی HEAD مربوطه باید سبز باشد.
- روی نسخهٔ نصب‌شدهٔ Kira، شروع/توقف سرویس صوتی و restart Host را با دستگاه صوتی واقعی بررسی کنید.
- ورودی و خروجی میکروفون واقعی را در چرخهٔ عادی اجرا و پس از restart بررسی کنید؛ نبود دستگاه/دسترسی باید خطای کنترل‌شده بدهد و Crash یا hang رخ ندهد.
- شواهد: نسخه/commit نصب‌شده، مدل دستگاه، مراحل اجرا و لاگ مرتبط را ثبت کنید.
- **معیار پذیرش:** بدون Access Violation یا Crash؛ سرویس پس از restart سالم بماند و مسیر صوتی واقعی کار کند.

### BUG-095 — پذیرش زندهٔ Desktop Agent و ابزارهای Chat

- **پیش‌نیاز:** latest-head Windows CI شامل Desktop و Host tests و Installer باید سبز باشد.
- از UI چت عادی، فهرست Process/Window را بخواهید؛ نمایش ابزار، انتظار Approval، نتیجه و خطا را بررسی کنید.
- برای یک برنامهٔ عادی، Approval را رد کنید و مطمئن شوید برنامه اجرا/بسته نمی‌شود؛ سپس با تأیید، launch/activate را انجام دهید و نتیجه را از مشاهدهٔ تازهٔ Process/Window تأیید کنید.
- بستن Window و Process را جداگانه آزمایش کنید؛ برنامهٔ بدون Window، tray-only، Save prompt و timeout باید بدون force-kill رفتار fail-closed داشته باشند.
- Steam را با نام طبیعی جست‌وجو/باز کنید؛ prompt باید نام Steam را نشان دهد. Deny نباید launch کند؛ Approve باید در مشاهدهٔ تازهٔ Process/Window دیده شود. Duplicate name و stale target باید رد شوند.
- درخواست محاوره‌ای فارسی برای Paint را یک‌بار اجرا کنید؛ Gemini باید نام برنامه را تشخیص دهد، Approval نمایش داده شود و Paint باز شود. Alias و عبارت طبیعی در Memory ذخیره شوند؛ تکرار همان درخواست باید بدون دور Gemini از Fast Path استفاده کند. Denial/ambiguity/failure نباید چیزی یاد بگیرد.
- UIA named click را پس از scan روی foreground window زنده آزمایش کنید؛ هدف stale/hidden/sensitive نباید کلیک شود.
- **معیار پذیرش:** تمام سناریوها با نتیجهٔ واقعی، بدون اعلام موفقیت بر اساس صرفاً ارسال input، تأیید شوند.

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

### BUG-096 — Chat session compaction UI acceptance
**وضعیت رسمی:** [a] — سورس و CI قرارداد/dispatch روی Linux و Windows سبز؛ فقط پذیرش UI روی Kira نصب‌شدهٔ Windows باقی است.
**CI:** [IPC Dispatch Verification 50583914844](https://github.com/alizesta/Kira/actions/runs/50583914844) — هر دو Job موفق؛ Windows Event Viewer، manual compaction/checkpoint، ASR host build و Tauri Host dispatch pool همگی سبز. [Emotion Persistence 50584060631](https://github.com/alizesta/Kira/actions/runs/50584060631) نیز روی هر دو سیستم‌عامل و با lockfile reproducibility موفق شد.
- [ ] پس از سبزشدن دروازهٔ سراسری BUG-107، Kira نصب‌شده را به build تأییدشده به‌روزرسانی کن و commit/version را ثبت کن.
- [ ] در یک Session معتبر `/compact` را اجرا کن؛ وضعیت busy/start باید فقط برای همان Session نمایش داده شود.
- [ ] پایان موفق و شکست باید state را ببندند و UI در حالت busy باقی نماند.
- [ ] پس از Restart، checkpoint فشرده‌شده باقی باشد و transcript اصلی ناخواسته بازنویسی نشده باشد.
**بستن:** اجرای واقعی UI و checkpoint پایدار تأیید شود؛ صرف عبور تست قرارداد کافی نیست.

### BUG-112 — Updater graceful shutdown with Close to Tray
- **پیش‌نیاز:** آخرین Windows Installer CI باید سبز باشد؛ فعلاً run [51187629832](https://github.com/alizesta/Kira/actions/runs/51187629832) به‌علت تست جداگانهٔ memory embedding قرمز است.
- Kira نصب‌شده را با `close_to_tray=false` اجرا کن؛ updater را شروع کن و تأیید کن Main و Companion بسته می‌شوند، process واقعاً exit می‌کند و update ادامه می‌یابد.
- همین سناریو را با `close_to_tray=true` تکرار کن؛ پنجره نباید فقط hide شود و updater باید بعد از exit واقعی ادامه دهد.
- سناریوی نسخهٔ قدیمی/غیرپاسخ‌گو را اجرا کن؛ با رد Force Close، Kira باید باز بماند و update لغو شود.
- جداگانه Force Close را تأیید کن؛ process tree باید قبل از ادامهٔ update خارج شود.
**بستن:** هر دو حالت Close to Tray و مسیرهای decline/approve روی Windows واقعی با ثبت نسخه و نتیجه تأیید شوند.

### OPT-093 — Computer-use agent loop (`desktop_task`)
- **پیش‌نیاز:** آخرین Windows Installer CI سبز باشد.
- در شخصیت Kira یک هدف چندمرحله‌ای مثل «Notepad را باز کن و یک جمله تایپ کن» بده؛ تأیید کن عامل یک چرخهٔ look → act → look اجرا کند و قبل/بعد عمل مشاهدهٔ تازه داشته باشد.
- Approval هر عمل لازم نمایش داده شود؛ رد Approval نباید هیچ ورودی ایجاد کند.
- وسط اجرا درخواست را لغو کن و جداگانه Kill Switch را فعال کن؛ عمل باید متوقف شود و هیچ کلید/دکمه‌ای گیر نکند.
- نتیجهٔ نهایی باید از مشاهدهٔ تازه تأیید شود؛ صرف ارسال input نباید به‌عنوان موفقیت گزارش شود.
- تأیید کن ابزار فقط برای شخصیت Kira در دسترس است. Scroll، key-hold و cursor drawing در دامنهٔ فعلی نیستند.
**بستن:** چرخه، Approval، cancellation، kill switch و post-action verification روی Windows واقعی موفق شوند.

### OPT-094 — Shared input lease and Live cancellation wiring
- **پیش‌نیاز:** آخرین Windows Installer CI سبز باشد.
- حین اجرای یک عمل Chat، تلاش هم‌زمان از Live یا `desktop_task` باید به‌صورت کنترل‌شده رد شود؛ ورودی دوم نباید queue شود یا بعداً stale اجرا شود.
- یک عمل Live را شروع کن و همان Session را لغو کن؛ tool call باید لغو شود و input lease آزاد شود.
- پس از پایان/لغو عمل اول، یک عمل تازه باید بتواند lease را بگیرد.
- با screen privacy block/allow rules بررسی کن مسیرهای capture از یک مالک/منبع واحد استفاده کنند و رفتار متناقضی نداشته باشند.
**بستن:** عدم هم‌زمانی ورودی، لغو وابسته به Session و آزادسازی lease روی Windows واقعی تأیید شوند.

## Tasks / UI acceptance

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

### OPT-085 — Conversation memory continuity (disabled)
- یک واقعیت بی‌خطر را در چت Kira بیان کنید؛ در چت متنی جدید و جلسهٔ Gemini Live جدید بررسی کنید که بازیابی شود.
- همان سناریو را برای Ren و Mika اجرا کنید؛ اطلاعات Kira نباید به شخصیت‌های دیگر نشت کند.
- یک واقعیت جدید را در Live یاد بگیرید و بررسی کنید در جلسهٔ بعدی قابل استفاده باشد.
- **بستن:** تداوم حافظه در چت و Live تأیید و جداسازی حافظهٔ هر سه شخصیت اثبات شود.

### OPT-087 — Structured-first desktop tool selection (disabled)
- در چت عادی و Gemini Live از Kira بخواهید یک برنامه را باز کند و یک shortcut را اجرا کند؛ باید از `desktop_open_app` و `desktop_key_combo` استفاده کند.
- از Kira بخواهید روی یک دکمهٔ نام‌دار کلیک کند؛ باید مسیر named UIA و `desktop_click` را انتخاب کند.
- از Kira بخواهید یک دایره رسم کند؛ استفاده از pixel path در این سناریو مجاز و مورد انتظار است.
- **بستن:** انتخاب ابزار در هر سه سناریو با مشاهدهٔ واقعی tool callها تأیید شود.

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

