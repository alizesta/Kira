> **الزامی: قبل از هر کاری، فایل [AGENTS.md](AGENTS.md) را کامل بخوانید و تمام قوانین آن را رعایت کنید.**

> موارد رفع‌شده پس از تأیید واقعی از فهرست فعال حذف می‌شوند؛ برای آن‌ها فایل آرشیو یا نسخهٔ تکمیل‌شدهٔ جداگانه نسازید.

# Bugsbunny — ممیزی عمیق باگ‌ها و ریسک‌های Kira

- شاخه بررسی‌شده: `new-main`
- Commit مبنا: `2a6f8d21771f696ede2e74479d9ab8b1e52924a9`
- تاریخ مبنا: 2026-12-14
- دامنه: Rust Core، Host، Session/Identity، Settings، MCP، Memory، IPC و UI
- روش: بررسی ایستای سورس و مسیرهای فراخوانی در GitHub؛ هیچ فایلی از کد محصول تغییر نکرده و تست یا Build اجرایی انجام نشده است.
- درجه‌بندی: **Major** یعنی احتمال خرابی رفتار یا نقض جدی قرارداد/حریم خصوصی؛ **Moderate** یعنی خطای قابل‌توجه یا ریسک عملیاتی؛ **Minor** یعنی اشکال محدود یا بدهی فنی.

> این سند گزارش ممیزی است، نه اعلام رفع باگ. مواردی که در ممیزی قبلی مطرح شده و مالک پروژه اعلام کرده اصلاح شده‌اند، بدون شواهد تازه تکرار نشده‌اند.

---

## خلاصه مدیریتی

در این دور 13 مورد ثبت شد: 3 مورد Major، 6 مورد Moderate، 3 مورد Minor و 1 مورد Informational. مهم‌ترین مواردی که باید زودتر بررسی و اصلاح شوند:

1. مسیرهای واقعی ساخت و حذف Character، SessionManager را همگام نمی‌کنند.
2. عملیات Forget All از نظر تراکنش دیتابیس و حذف Backupها اتمیک نیست.
3. مقدارهای ServerConfig.env می‌توانند Secret خام را در فایل MCP نگه دارند؛ برخلاف توضیح مستندات.
4. ذخیره تنظیمات Provider و API Key یک عملیات اتمیک نیست و می‌تواند نیمه‌کاره بماند.

---

## یافته‌های تأییدشده

> فقط یافته‌های فعال، ناقص یا نیازمند تأیید در این سند نگهداری می‌شوند؛ برای موارد بسته‌شده فایل جداگانه نسازید.

### BUG-001 — مسیر CRUD کاراکترها SessionManager را به‌روزرسانی نمی‌کند
**شدت: Major | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_host/src/identity.rs:222-255`
- `rust/kira_host/src/identity.rs:302-310`
- `rust/kira_app/src/session.rs:85-95`
- `rust/kira_app/src/session.rs:330-368`

**شواهد**
- Handler مربوط به `character.create` فقط Repository پروفایل را تغییر می‌دهد؛ SessionHandle را صدا نمی‌زند و Character جدید را در SessionManager ثبت نمی‌کند.
- Handler مربوط به `character.delete` فقط `profiles.delete` را اجرا می‌کند؛ Session را نمی‌بندد، درخواست‌های آن را لغو نمی‌کند و Character را از SessionManager خارج نمی‌کند.
- در لایه App، کلاس CharacterSessionCoordinator دقیقاً برای هماهنگی این دو مالک وجود دارد و متدهای create_profile/delete_profile را پیاده‌سازی کرده است؛ اما Handlerهای Production در identity.rs مستقیماً Repository را فراخوانی می‌کنند.

**اثر قابل انتظار**
- کاراکتری که پس از Startup ساخته می‌شود ممکن است در فهرست پروفایل‌ها باشد، ولی `session.create` برای آن با UnknownCharacter شکست بخورد تا Runtime دوباره راه‌اندازی شود.
- حذف Character فعال می‌تواند پروفایل را از دیسک حذف کند، در حالی که Session و درخواست‌های زنده‌اش همچنان در حافظه باقی‌اند. این وضعیت می‌تواند Prompt خالی، داده یتیم یا رفتار ناسازگار در ادامه همان نشست ایجاد کند.
- تست‌های Coordinator به‌تنهایی این مسیر واقعی IPC را پوشش نمی‌دهند.

**اصلاح پیشنهادی**
Handlerهای Production باید از CharacterSessionCoordinator استفاده کنند؛ عملیات حذف باید در صورت وجود Session فعال fail-closed شود یا ابتدا با سیاست مشخص Session و درخواست‌های همان Character را ببندد. برای create نیز ثبت پروفایل و ثبت Session باید با جبران خطا انجام شود. تست Integration باید از Dispatcher واقعی، هر دو مسیر create/delete را پس از Startup بررسی کند.


### BUG-002 — Forget All پس از Commit دیتابیس هنوز ممکن است Backup قدیمی را باقی بگذارد
**شدت: Major | اطمینان: بالا**

**مکان**
- `rust/memory_engine/src/store/lifecycle.rs:236-318`

**شواهد**
- حذف Factها، Summaryها، Voice Sampleها، Habitها و سایر داده‌ها در Transaction انجام و در خط 293 Commit می‌شود.
- پس از Commit، پاک‌سازی Vector Index، اجرای Checkpoint، اجرای VACUUM و حذف Backupها انجام می‌شود.
- هر خطا در Checkpoint/VACUUM یا حذف فایل‌ها باعث برگشت Err می‌شود، اما Transaction قبلاً Commit شده و قابل Rollback نیست.
- Backupها فقط در انتهای این زنجیره حذف می‌شوند.

**اثر قابل انتظار**
اگر یکی از مراحل بعد از Commit شکست بخورد، عملیات از دید UI ناموفق گزارش می‌شود، اما دیتابیس اصلی قبلاً پاک شده است و ممکن است فایل Backup قدیمی همچنان حاوی حافظه حذف‌شده باشد. اگر مسیر Restore از آن Backup استفاده کند، داده‌ای که کاربر درخواست حذف کامل آن را داده دوباره قابل‌بازیابی می‌شود.

**اصلاح پیشنهادی**
Forget All باید یک Workflow قابل‌بازیابی و دارای وضعیت پایدار باشد: درخواست حذف ثبت شود، تمام Snapshotهای بازیابی قدیمی پیش از اعلام موفقیت حذف/بی‌اعتبار شوند، عملیات فایل و دیتابیس با مراحل قابل Retry اجرا شود و اگر پاک‌سازی Backup شکست خورد، سیستم اجازه Restore از Snapshot قدیمی را ندهد. تست Fault Injection برای شکست در Checkpoint، VACUUM و remove_file لازم است.


### BUG-003 — مقادیر env در MCP می‌توانند Secret خام را در فایل پیکربندی ذخیره کنند
**شدت: Major | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_app/src/mcp_config.rs:149-195`
- `rust/kira_host/src/mcp_stdio.rs:29-38`
- `rust/kira_host/src/mcp_stdio.rs:148-153`
- `rust/kira_host/src/mcp_config_store.rs:9-30`

**شواهد**
- Parser، مقادیر Object مربوط به `env` را با string_map مستقیماً به‌صورت String نگه می‌دارد.
- child_env همان مقدارها را بدون lookup یا رمزنگاری به Environment پردازش فرزند منتقل می‌کند.
- فایل MCP از مسیر داده کاربر خوانده می‌شود و به‌صورت فایل عادی روی دیسک قرار دارد.
- در مقابل، `headers_env` و `token_env` نام متغیر محیطی هستند؛ این دو رفتار با env یکسان نیستند.
- مستندات موجود، env را هم‌معنی نام متغیرهای محیطی معرفی کرده‌اند؛ این توصیف با پیاده‌سازی فعلی تطابق ندارد.

**اثر قابل انتظار**
اگر کاربر API Key یا Password را مستقیماً در مقدار env قرار دهد، Secret در فایل MCP به‌صورت متن قابل‌خواندن ذخیره می‌شود. مخفی‌بودن مقدار در Debug output جلوی ذخیره‌سازی خام روی دیسک را نمی‌گیرد.

**اصلاح پیشنهادی**
قرارداد env را صریح کنید: یا مقدارها فقط نام متغیرهای محیطی باشند و Host آن‌ها را در زمان اجرا Resolve کند، یا ورودی Secret جداگانه با Vault/DPAPI ارائه شود. برای جلوگیری از تفسیر اشتباه، parser باید مقدار Secret خام را رد کند یا فیلدهای جداگانه و مستند داشته باشد. تست باید ثابت کند هیچ مقدار محرمانه‌ای در فایل تنظیمات، Debug و Log ظاهر نمی‌شود.


### BUG-004 — ذخیره Provider و API Key یک عملیات اتمیک نیست
**شدت: Moderate | اطمینان: بالا**

**مکان**
- `ui/packages/settings/src/domain-panels.tsx:478-520`

**شواهد**
- ابتدا `providers.update_provider` اجرا و تغییرات Label/Base URL ذخیره می‌شود.
- سپس در درخواست جداگانه `settings.set_secret` کلید API ذخیره می‌شود.
- اگر مرحله دوم شکست بخورد، Catch فقط خطا را نمایش می‌دهد؛ تغییر مرحله اول Rollback نمی‌شود و پیام نیز وضعیت Partial Success را دقیق توضیح نمی‌دهد.

**اثر قابل انتظار**
کاربر ممکن است پیام خطا ببیند، در حالی که بخشی از Provider تغییر کرده است. وضعیت UI می‌تواند با داده ذخیره‌شده در Core متفاوت شود و کاربر نداند کدام بخش اعمال شده است.

**اصلاح پیشنهادی**
یک Command سمت Host برای ذخیره اتمیک Metadata و Credential ایجاد کنید؛ یا اگر تراکنش مشترک ممکن نیست، پاسخ Partial Success ساخت‌یافته برگردانید، UI را Reload کنید و دقیقاً مشخص کنید کدام مرحله موفق/ناموفق بوده است.


### BUG-005 — Fallback متغیر GEMINI_API_KEY با وضعیت Credential هم‌خوان نیست
**شدت: Moderate | اطمینان: بالا**

**مکان**
- `rust/kira_host/src/providers.rs:432-456`

**شواهد**
- GoogleKey.key ابتدا Secret Store را می‌خواند و در صورت شکست/خالی بودن به `GEMINI_API_KEY` محیط سیستم رجوع می‌کند.
- GoogleKey.unavailable دوباره فقط Secret Store را بررسی می‌کند و Fallback محیطی را در وضعیت Credential لحاظ نمی‌کند.

**اثر قابل انتظار**
ممکن است Provider با کلید محیطی کار کند، اما Diagnostics/وضعیت Credential همچنان NotConfigured یا Unreadable گزارش شود. همچنین منبع واقعی Credential از Settings مرکزی خارج می‌شود و رفتار بین سیستم‌ها متفاوت خواهد بود.

**اصلاح پیشنهادی**
یک Resolver واحد با خروجی شامل مقدار، منبع و وضعیت Credential بسازید؛ key و unavailable باید از همان نتیجه استفاده کنند. اگر Fallback محیطی قرار است حذف شود، مهاجرت و پیام سازگار برای تنظیمات قدیمی تعریف شود.


### BUG-006 — Secret رمزگشایی‌شده به Stringهای عادی کپی می‌شود
**شدت: Moderate | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_host/src/bootstrap.rs:372-384`
- `rust/kira_host/src/device.rs:430-465`

**شواهد**
- در مسیر Provider، بایت‌های Secret با `b.to_vec()` کپی و به String تبدیل می‌شوند.
- در مسیر Gemini Live نیز همین الگو برای ساخت api_key استفاده شده است.
- SecretMaterial در مرز Settings وجود دارد، اما کپی String خارج از آن عمر و پاک‌سازی تضمین‌شده‌ای ندارد.

**اثر قابل انتظار**
پس از پایان مصرف، نسخه‌های عادی Secret ممکن است تا زمان آزادسازی حافظه یا بازنویسی در Heap باقی بمانند. این موضوع به‌تنهایی اثبات نشت نیست، اما سطح مواجهه با Dump حافظه و Crash Dump را افزایش می‌دهد.

**اصلاح پیشنهادی**
Secret را تا حد امکان به شکل بایت و با نوع Zeroizing/Secret نگه دارید؛ از Clone و String conversion غیرضروری اجتناب کنید و مصرف Provider را داخل Closure محدودشده انجام دهید. تست‌های Log/Debug نیز باید عدم افشای Secret را تضمین کنند.


### BUG-007 — تشخیص configured بودن DPAPI فقط ساختار رشته را بررسی می‌کند
**شدت: Moderate | اطمینان: بالا**

**مکان**
- `rust/kira_app/src/settings.rs:633-643`
- `rust/kira_app/src/settings.rs:651-660`

**شواهد**
- `is_configured` فقط وجود Prefix برابر dpapi، Base64 معتبر و Ciphertext غیرخالی را بررسی می‌کند.
- قابلیت واقعی DPAPI برای بازکردن Ciphertext در این تابع بررسی نمی‌شود؛ Decrypt در مسیر جداگانه with_secret انجام می‌شود.

**اثر قابل انتظار**
Ciphertext خراب یا غیرقابل‌خواندن برای حساب/سیستم فعلی می‌تواند همچنان configured گزارش شود، در حالی که استفاده واقعی از آن شکست می‌خورد. این مسئله به‌خصوص در Restore تنظیمات یا انتقال فایل تنظیمات بین حساب‌های Windows مهم است.

**اصلاح پیشنهادی**
وضعیت‌ها را از هم جدا کنید: Stored، Readable و NotConfigured. برای نمایش سلامت Credential، نتیجه Decrypt واقعی یا یک Probe کنترل‌شده استفاده شود؛ بدون اینکه مقدار Secret به UI برگردد.


### BUG-008 — Backupهای Settings سیاست Retention ندارند
**شدت: Moderate | اطمینان: بالا**

**مکان**
- `rust/kira_app/src/settings.rs:420-465`

**شواهد**
- برای هر Revision قبلی یک فایل با الگوی settings.json.backup-<revision> ساخته می‌شود.
- در این مسیر سیاست نگهداری، سقف تعداد، سقف حجم یا حذف نسل‌های قدیمی دیده نمی‌شود.
- هر تغییر واقعی در تنظیمات می‌تواند یک Revision جدید و Backup تازه تولید کند.

**اثر قابل انتظار**
با استفاده طولانی‌مدت، فایل‌های Backup می‌توانند بدون حد مشخص رشد کنند و فضای دیسک را مصرف کنند. این Backupها ممکن است Ciphertext Credentialهای قدیمی را نیز نگه دارند.

**اصلاح پیشنهادی**
Retention بر اساس تعداد و مجموع حجم اضافه کنید؛ حذف باید فقط پس از اعتبارسنجی Backupهای جدیدتر و با حفظ آخرین نسخه سالم انجام شود. تست باید تعداد Backupها را پس از تعداد زیادی Commit محدود نگه دارد.


### BUG-009 — قفل Settings در طول عملیات دیسک و DPAPI نگه داشته می‌شود
**شدت: Moderate | اطمینان: بالا**

**مکان**
- `rust/kira_app/src/settings.rs:830-850`
- مسیرهای فراخوانی نمونه: `settings.rs:1153-1205` و `settings.rs:430-465`

**شواهد**
- SettingsHandle::with قفل Mutex را می‌گیرد و کل Closure را تا پایان عملیات اجرا می‌کند.
- عملیات‌هایی مانند set_secret داخل همین Closure رمزنگاری DPAPI، نوشتن و تأیید فایل و انتشار رویداد انجام می‌دهند.

**اثر قابل انتظار**
یک عملیات کند دیسک یا Vault می‌تواند تمام خواندن‌ها و نوشتن‌های دیگر Settings را پشت همان Mutex متوقف کند. این مسئله در Startup، ذخیره کلید و هم‌زمانی چند درخواست می‌تواند Latency ایجاد کند.

**اصلاح پیشنهادی**
بخش محاسبه و I/O را تا حد امکان از Critical Section خارج کنید؛ از Revision/Optimistic Commit برای جلوگیری از Lost Update استفاده کنید و فقط تغییر نهایی State را زیر قفل اعمال کنید. اگر تک‌مالک بودن عمداً انتخاب شده، آن را به صف درخواست سریال‌شده با Timeout و Metrics تبدیل کنید.


### BUG-010 — UI وضعیت MCP را به اشتباه «پیاده‌سازی نشده» معرفی می‌کند
**شدت: Minor | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_host/src/mcp.rs:50-70`
- `rust/kira_host/src/mcp_runtime.rs:521-552`
- `ui/packages/settings/src/domain-panels.tsx:1320-1340`

**شواهد**
- Host واقعاً MCP Runtime را نصب و Workerهای اتصال را اجرا می‌کند.
- فیلد available فقط وقتی true می‌شود که دست‌کم یک Server به وضعیت ready برسد.
- UI وقتی available=false است پیام «MCP runtime در Host پیاده‌سازی نشده» نشان می‌دهد.

**اثر قابل انتظار**
اگر سروری پیکربندی نشده باشد، هنوز Handshake نشده باشد یا همه سرورها Fail شده باشند، UI وضعیت را به‌اشتباه نقص پیاده‌سازی معرفی می‌کند؛ در نتیجه عیب‌یابی اشتباه می‌شود.

**اصلاح پیشنهادی**
به‌جای Boolean مبهم، وضعیت‌های disabled، no_servers، starting، connected، degraded و failed را از Host دریافت کنید و پیام مناسب هر وضعیت را نمایش دهید.


### BUG-011 — Tavily API Key در مسیر Production مصرف‌کننده مشخصی ندارد
**شدت: Minor | اطمینان: متوسط**

**مکان‌ها**
- `rust/kira_app/settings_schema_v12.json`
- `rust/kira_app/src/settings.rs`
- `rust/kira_research/src/lib.rs`
- `docs/SETTINGS_SECRETS_INVENTORY_2026-12-14.md:9,39-40`

**شواهد**
در مسیرهای Research بررسی‌شده، مصرف‌کننده Production برای tavily_api_key پیدا نشد؛ خود Inventory نیز آن را بدون Consumer گزارش کرده است.

**اثر قابل انتظار**
کاربر می‌تواند کلیدی را تنظیم کند که هیچ قابلیتی از آن استفاده نمی‌کند؛ این موضوع باعث ابهام در تنظیمات و انتظار نادرست از قابلیت Search می‌شود.

**اصلاح پیشنهادی**
یا Adapter واقعی Tavily با تست و سیاست حریم خصوصی اضافه شود، یا تنظیم/فیلد Secret تا زمان پشتیبانی حذف یا به‌عنوان غیرفعال و بدون مصرف‌کننده معرفی شود.


### BUG-012 — ورودی Secret پس از شکست ذخیره در UI باقی می‌ماند
**شدت: Minor | اطمینان: بالا**

**مکان‌ها**
- `ui/packages/settings/src/index.tsx:391-414`
- `ui/packages/settings/src/index.tsx:635-651`

**شواهد**
- مقدار Secret در State محلی React نگهداری می‌شود.
- پاک‌کردن State بعد از await انجام می‌شود.
- saveSecret در صورت خطا، خطا را دوباره Throw می‌کند؛ بنابراین خط setSecret خالی اجرا نمی‌شود و مقدار قبلی در State باقی می‌ماند.

**اثر قابل انتظار**
پس از شکست Vault یا IPC، Secret واردشده در حافظه UI باقی می‌ماند و در صورت بازماندن صفحه قابل ارسال مجدد است. نگه‌داشتن مقدار برای Retry ممکن است عمدی باشد، پس این مورد یک ایراد قطعی در عملکرد نیست؛ یک ملاحظه امنیتی/UX است.

**اصلاح پیشنهادی**
رفتار Retry را آگاهانه طراحی کنید: گزینه پاک‌کردن ورودی، پاک‌سازی هنگام ترک صفحه/بستن پنل و عدم ثبت مقدار در Log/Telemetry لازم است. اگر حفظ ورودی برای Retry انتخاب شده، این رفتار باید صریح باشد.


### BUG-013 — سند Inventory امنیتی با UI فعلی همگام نیست
**شدت: Informational | اطمینان: بالا**

**مکان**
- `docs/SETTINGS_SECRETS_INVENTORY_2026-12-14.md:20,34-44`
- `ui/packages/settings/src/index.tsx:391-414,635-651`
- `ui/packages/settings/src/domain-panels.tsx:478-520`

**شواهد**
- Inventory می‌گوید هیچ UI Source خارج از تست و Generated Contract به set_secret/secret_key/api_key ارجاع نمی‌دهد.
- UI فعلی هم Editor عمومی Secret دارد و هم API Key را از کارت Provider ذخیره می‌کند.
- Inventory همچنین env در MCP را نام متغیر محیطی معرفی می‌کند، در حالی که مقدار env در کد مستقیماً ذخیره و به Process منتقل می‌شود.

**اثر قابل انتظار**
ممیزی‌های بعدی بر اساس سند به نتیجه اشتباه می‌رسند و ممکن است قابلیت‌های واقعی یا ریسک‌های Secret را از قلم بیندازند.

**اصلاح پیشنهادی**
Inventory باید از روی سورس فعلی دوباره تولید/بازبینی شود و برای هر ادعا مسیر فایل و خط واقعی داشته باشد. بهتر است تست یا Script ساده‌ای برای کشف Drift بین Inventory و Source اضافه شود.

---

## موارد نیازمند تست اجرایی پیش از اعلام باگ قطعی

این موارد در بررسی ایستا نشانه دارند، اما بدون اجرای Windows/Runtime نباید به‌عنوان نقص قطعی گزارش شوند:

1. **هم‌زمانی Settings:** تست فشار هم‌زمان Read/Write/DPAPI لازم است تا میزان Block شدن درخواست‌ها و احتمال Timeout مشخص شود.
2. **Forget All و بازیابی:** Fault Injection در هر مرحله بعد از Commit لازم است؛ به‌خصوص Checkpoint، VACUUM و حذف Backup.
3. **چرخه عمر Character:** تست واقعی IPC باید Character را بعد از Startup بسازد، فوراً Session باز کند، سپس Character دارای Session را حذف کند و وضعیت Session/درخواست‌ها را بررسی کند.
4. **MCP Secret:** یک فایل آزمایشی با Secret ساختگی در env بسازید و محتوای فایل، Debug و محیط فرزند را بررسی کنید؛ از Secret واقعی استفاده نشود.
5. **Credential status:** Ciphertext خراب و Ciphertext متعلق به حساب Windows دیگر را تست کنید و خروجی configured را با نتیجه واقعی Decrypt مقایسه کنید.
6. **Provider partial save:** ذخیره Metadata را موفق و ذخیره Secret را عمداً Fail کنید؛ سپس وضعیت Core و UI را مقایسه کنید.

---

## ترتیب پیشنهادی رفع

1. BUG-001 — هماهنگ‌کردن Character CRUD با SessionManager.
2. BUG-002 — تضمین عدم Restore داده پس از Forget All.
3. BUG-003 — حذف امکان ذخیره Secret خام در MCP env.
4. BUG-004 — اتمیک‌کردن یا شفاف‌سازی ذخیره Provider و Credential.
5. BUG-007 — تفکیک وضعیت Stored از Readable برای DPAPI.
6. BUG-008 و BUG-009 — محدودیت Backup و کاهش زمان نگهداری Lock.
7. BUG-005 و BUG-006 — یکسان‌سازی Credential Resolver و کاهش کپی Secret.
8. BUG-010 تا BUG-013 — اصلاح وضعیت UI، تنظیم Tavily و همگام‌سازی مستندات.

## محدودیت این ممیزی

این گزارش بر اساس سورس شاخه new-main در Commit مشخص‌شده تهیه شده است. تست‌های Rust، تست‌های UI، Build ویندوز، اجرای واقعی MCP و آزمون DPAPI در این محیط اجرا نشده‌اند. بنابراین هیچ‌یک از موارد به‌عنوان «رفع‌شده» یا «تأییدشده با تست Runtime» علامت نخورده است.


---

# تکمیل ممیزی — دور دوم (یافته‌های جدید)

این بخش فقط مواردی را ثبت می‌کند که در فهرست اولیهٔ BUG-001 تا BUG-013 وجود نداشتند. مبنای بررسی همان شاخه `new-main` است. شدت و اطمینان هر مورد جداگانه ذکر شده‌اند.

## یافته‌های جدید


### BUG-014 — مخفی‌بودن `.git` در List/Snapshot با مسدودبودن دسترسی مستقیم اشتباه گرفته شده است
**شدت: Moderate | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_kode/src/workspace.rs:134-165`
- `rust/kira_kode/src/workspace.rs:280-288, 337-340`
- `rust/kira_harness_core/src/path_policy.rs:5-16`
- `rust/kira_kode/src/capabilities.rs:29-50, 106-120`

**شواهد**
- `Workspace::list` و `Workspace::snapshot` دایرکتوری `.git` را از پیمایش حذف می‌کنند.
- اما `Workspace::resolve` نام `.git` را رد نمی‌کند؛ قواعد `blocked` نیز `.git` را در فهرست دایرکتوری‌های ممنوع ندارد.
- قابلیت‌های مستقیم `kode.read`، `kode.write` و `kode.replace` همگی از `resolve` استفاده می‌کنند.

**اثر قابل انتظار**
مدل می‌تواند مسیر صریحی مثل `.git/config` یا فایل‌های داخلی مخزن را مستقیماً بخواند یا تغییر دهد، در حالی که این فایل‌ها در فهرست و Fingerprint نمایش داده نمی‌شوند. فایل پیکربندی Git ممکن است URL دارای Credential یا تنظیمات حساس داشته باشد؛ دستکاری فایل‌های داخلی نیز می‌تواند ساختار Git را خراب کند.

**اصلاح پیشنهادی**
اگر سیاست محصول این است که `.git` از Workspace خارج باشد، آن را در خود `resolve` و تمام عملیات مسیرمحور مسدود کنید؛ مخفی‌کردن در List/Snapshot کافی نیست. تست جداگانه برای مسیر مستقیم `.git/config`، `.git/hooks/*` و نام‌های مشابه اضافه شود.


### BUG-015 — بازیابی Emotion در صورت مفقودشدن فایل اصلی، Backupهای سالم را نادیده می‌گیرد
**شدت: Major | اطمینان: بالا**

**مکان‌ها**
- `rust/emotional_engine/src/journaled_store.rs:187-194`
- `rust/kira_app/src/memory_emotion.rs:737-758`

**شواهد**
- `load_checkpoint` اگر فایل اصلی دیتابیس وجود نداشته باشد، فوراً `Ok(None)` برمی‌گرداند و Backupها را بررسی نمی‌کند.
- Restore از Backup فقط در حالتی اجرا می‌شود که فایل اصلی وجود داشته ولی بازکردن یا اعتبارسنجی آن شکست بخورد.
- در Recovery، وقتی `has_database` مقدار false بدهد، مسیر اجرای جدید به Sidecar/Legacy یا ساخت حالت تازه می‌رود؛ وجود `<character>.emotion.backup.*.sqlite3` بررسی نمی‌شود.
- مسیر Memory در `rust/memory_engine/src/store/connection.rs` برای فایل اصلی مفقود، Backupها را بررسی و Restore می‌کند؛ Emotion این رفتار را ندارد.

**اثر قابل انتظار**
اگر فایل اصلی Emotion حذف یا گم شود ولی Backupهای معتبر باقی باشند، Kira می‌تواند حالت عاطفی تازه بسازد و اطلاعات قبلی را بدون تلاش برای Restore کنار بگذارد. Backup سالم عملاً در این سناریو بی‌استفاده می‌ماند.

**اصلاح پیشنهادی**
در نبود فایل اصلی نیز Backup candidates را اعتبارسنجی و جدیدترین نسخه سالم را Restore کنید. فقط وقتی هیچ Backup معتبر و منبع Legacy وجود ندارد، ساخت State تازه مجاز باشد. تست حذف فایل اصلی با باقی‌ماندن Backup ضروری است.


### BUG-016 — شکست Backup پس از Commit باعث اختلاف State حافظه و دیتابیس Emotion می‌شود
**شدت: Major | اطمینان: بالا**

**مکان‌ها**
- `rust/emotional_engine/src/journaled_store.rs:172-184`
- `rust/kira_app/src/memory_emotion.rs:190-215`
- `rust/kira_app/src/memory_emotion.rs:519-524`

**شواهد**
- `save_checkpoint` ابتدا Transaction را Commit می‌کند.
- بعد از Commit، اعتبارسنجی و در نسل اول و هر 16 نسل، ساخت Backup انجام می‌شود؛ خطای Backup به‌صورت Err برگردانده می‌شود.
- متدهای Emotion ابتدا روی Candidate کپی‌شده کار می‌کنند، سپس `persist_emotion` را اجرا می‌کنند و فقط در صورت موفقیت، Candidate را در State زنده جایگزین می‌کنند.

**اثر قابل انتظار**
اگر Commit دیتابیس موفق شود ولی ساخت Backup شکست بخورد، API خطا برمی‌گرداند و State درون‌حافظه‌ای قدیمی باقی می‌ماند؛ درحالی‌که دیتابیس نسل جدید را ذخیره کرده است. عملیات بعدی می‌تواند بر مبنای State قدیمی اجرا شود و Checkpoint جدیدتری روی دیتابیس بنویسد؛ در نتیجه Transition قبلی از دست می‌رود یا Runtime با داده‌ای متفاوت از فایل پایدار ادامه پیدا می‌کند.

**اصلاح پیشنهادی**
نتیجهٔ Persist باید بین «Commit اصلی ناموفق» و «Commit موفق، Backup ناموفق» تمایز بگذارد. پس از Commit موفق، State زنده باید همگام شود حتی اگر Backup با خطا مواجه شده باشد؛ شکست Backup به‌صورت هشدار/وضعیت بازیابی گزارش شود و Retry مستقل داشته باشد. تست Fault Injection در نقطهٔ ساخت Backup لازم است.


### BUG-017 — Decorator حافظه، تراکنش اتمیک Edit/Regenerate را دور می‌زند
**شدت: Major | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_host/src/chat.rs:107-128`
- `rust/kira_host/src/chat.rs:875-889`
- `rust/kira_host/src/memory_observer.rs:63-88`
- `rust/kira_host/src/sqlite_store.rs:697-760`

**شواهد**
- `SqliteChatStore` یک پیاده‌سازی اختصاصی `replace_turn` دارد که Rewind و درج پیام جایگزین را در یک SQLite Transaction انجام می‌دهد.
- ChatService متد `replace_turn` را از طریق `self.store` فراخوانی می‌کند.
- Store واقعی در Composition با `ObservingStore` پوشانده شده است.
- `ObservingStore` متد `replace_turn` را Override نکرده است؛ بنابراین پیاده‌سازی پیش‌فرض Trait اجرا می‌شود که ابتدا `rewind_turn` و سپس `append_turn` را به‌صورت دو عملیات جدا انجام می‌دهد.

**اثر قابل انتظار**
در Edit/Regenerate، پیام انتخاب‌شده و تمام پیام‌های بعدی می‌توانند حذف شوند؛ اگر درج پیام جایگزین بعداً شکست بخورد، Transaction اختصاصی SQLite اصلاً استفاده نشده و تاریخچهٔ قبلی برنمی‌گردد. این نقض مستقیم تضمین اتمیک‌بودن Replace است.

**اصلاح پیشنهادی**
`ObservingStore::replace_turn` باید عملیات اتمیک را به Store زیرین Delegate کند و پس از موفقیت، پیام جایگزین را برای Memory Observe کند. تست باید از Composition واقعی Host استفاده کند و عمداً درج پیام جایگزین را Fail کند؛ تاریخچه باید عیناً به حالت قبل بماند.


### BUG-018 — Edit/Regenerate تاریخچه را حذف می‌کند اما Memory را از پیام‌های حذف‌شده پاک نمی‌کند
**شدت: Major | اطمینان: بالا**

**مکان**
- `rust/kira_host/src/memory_observer.rs:63-88`
- `rust/kira_host/src/chat.rs:96-128`
- `rust/kira_host/src/chat.rs:875-889`
- `rust/memory_engine/src/ingest/observation.rs:1-80`

**شواهد**
- `ObservingStore` فقط `append` و `append_turn` را به Memory منتقل می‌کند.
- `rewind_turn` صرفاً حذف پیام‌ها را به ChatStore زیرین واگذار می‌کند و هیچ Invalidation یا حذف Memory برای Message IDهای حذف‌شده انجام نمی‌دهد.
- در Edit/Regenerate، پیام جایگزین نیز Observe می‌شود، اما Factها، Evidenceها، Momentها و عادت‌هایی که از پیام‌های قبلی استخراج شده‌اند، به همان شکل باقی می‌مانند.
- Memory برای هر پیام، نشانگر پردازش و Source Message ID ثبت می‌کند؛ با حذف پیام از Transcript این داده‌ها خودکار حذف نمی‌شوند.

**اثر قابل انتظار**
بعد از اصلاح یا Regenerate یک پیام، Kira ممکن است همچنان اطلاعاتی را به خاطر بیاورد که فقط در متن حذف‌شده وجود داشته‌اند؛ حتی ممکن است دو واقعیت متناقض از نسخهٔ قبلی و جدید باقی بماند. بنابراین Transcript و حافظهٔ بلندمدت از هم جدا می‌شوند.

**اصلاح پیشنهادی**
عملیات Rewind باید فهرست Message IDهای حذف‌شده را برگرداند و Memory را در همان Workflow باطل‌سازی/بازسازی کند. راه مطمئن‌تر برای Edit/Regenerate، علامت‌گذاری منشأ هر Fact و بازسازی محدودهٔ اثرپذیرفته از Transcript پایدار است. تست باید ثابت کند Factهای مختص پیام حذف‌شده دیگر در Recall ظاهر نمی‌شوند.


### BUG-019 — مسیر Production برای History Backfill حافظه به Host و UI متصل نشده است
**شدت: Moderate | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_host/src/memory_observer.rs:1-38`
- `rust/kira_app/src/memory_emotion.rs:1218-1258`
- `rust/kira_app/src/memory_emotion.rs:1668-1728`
- `rust/kira_host/src/memory.rs:30-100`
- `kira/ui_bridge/ui-bridge-v1.schema.json`
- `ui/src/pages/MemoriesPage.jsx`

**شواهد**
- وقتی Observation وارد صف Memory نشود، ObservingStore فقط Diagnostic ثبت می‌کند و به Chat اجازهٔ ادامه می‌دهد.
- MemoryHandle APIهای `request_history_backfill` و `backfill_history_batch` دارد و برای این سناریو طراحی شده است.
- Handlerهای Production در `rust/kira_host/src/memory.rs` فقط List/Add/Update/Delete/Forget را ثبت می‌کنند؛ فرمان Backfill وجود ندارد.
- در IPC schema و صفحهٔ Memories نیز فرمان/کنترل Backfill پیدا نشد.

**اثر قابل انتظار**
اگر صف Memory پر شود یا Worker هنگام Observe در دسترس نباشد، پیام در Transcript باقی می‌ماند اما وارد حافظه نمی‌شود. Diagnostic ثبت می‌شود، ولی در محصول فعلی مسیر قابل‌دسترسی برای خواندن صفحه‌های تاریخچه و اجرای Backfill وجود ندارد؛ بنابراین خطا قابل مشاهده است اما بازیابی عملیاتی ندارد.

**اصلاح پیشنهادی**
یک Use Case در Host اضافه کنید که با مالکیت ChatStore، صفحه‌های Transcript را بخواند، تاریخ/ساعت محلی را بسازد و به Backfill API تحویل دهد. این عملیات باید Resume-safe، مبتنی بر Watermark و در UI قابل اجرا/مشاهده باشد.


### BUG-020 — ساعت و تاریخ Habitها به UTC تبدیل می‌شوند، نه ساعت محلی میزبان
**شدت: Moderate | اطمینان: بالا**

**مکان‌ها**
- `rust/memory_engine/src/ingest.rs:13-19`
- `rust/kira_host/src/memory_observer.rs:21-60`

**شواهد**
- قرارداد `ObservationFlags` صریحاً `local_date` و `local_hour` می‌خواهد و توضیح می‌دهد که مقدار محلی برای حفظ Timezone و DST میزبان تأمین می‌شود.
- پیاده‌سازی Production در `memory_observer::flags`، ساعت را با تقسیم Unix timestamp بر 3600 و تاریخ را با محاسبهٔ روز UTC استخراج می‌کند.
- همان مقادیر UTC در فیلدهایی با نام local ذخیره می‌شوند.

**اثر قابل انتظار**
محاسبهٔ ساعت‌های پرتکرار و روزهای فعالیت کاربر با ساعت UTC انجام می‌شود، نه ساعت محل کاربر. در مناطق دارای Offset یا DST، الگوی Habit چند ساعت جابه‌جا می‌شود و نزدیک نیمه‌شب حتی تاریخ روز نیز ممکن است اشتباه ثبت شود.

**اصلاح پیشنهادی**
Timezone میزبان را در مرز Host تأمین کنید و تاریخ/ساعت محلی را با قواعد DST محاسبه کنید؛ یا اگر محصول عمداً UTC می‌خواهد، نام و قرارداد فیلدها را به UTC تغییر دهید و منطق Habit را هم بر همان مبنا تعریف کنید.


### BUG-021 — جمع‌آوری Stream Chat سقف اندازه ندارد و برای هر Chunk کل متن را دوباره می‌سازد
**شدت: Moderate | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_chat/src/queue.rs:131-184`
- `rust/kira_host/src/chat.rs:1003-1015`

**شواهد**
- `ResponseTracker` همهٔ Chunkها را در `Vec<String>` نگه می‌دارد و برای هر Chunk، `l.chunks.concat()` اجرا می‌کند.
- Host علاوه بر Chunk جدید، کل محتوای تجمعی را در هر Event با نام `content` منتشر می‌کند.
- برای مجموع بایت‌ها/کاراکترهای یک پاسخ سقف مشخصی در ResponseTracker وجود ندارد.

**اثر قابل انتظار**
برای پاسخ بلند و تعداد زیاد Chunk، هر بار کل متن قبلی دوباره Concatenate و در Event کپی می‌شود. هزینهٔ CPU و حجم IPC می‌تواند تقریباً درجه‌دو رشد کند؛ همچنین حافظهٔ نگهداری پاسخ تا رسیدن Terminal بدون سقف بالا می‌رود.

**اصلاح پیشنهادی**
یک سقف سخت برای مجموع بایت/کاراکتر پاسخ تعیین کنید؛ در مسیر Stream فقط Chunk جدید و Offset/Sequence ارسال شود و UI خودش متن را تجمیع کند. برای نگهداری نسخهٔ نهایی نیز به‌جای Vec و Concat مکرر، یک Buffer قابل رشد با سقف مشخص استفاده شود.


### BUG-022 — Event نهایی لغو TTS در صف پر، بی‌صدا Drop می‌شود
**شدت: Moderate | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_voice_runtime/src/tts.rs:312-340`
- `rust/kira_voice_runtime/src/tts.rs:390-414`
- `rust/kira_voice_runtime/src/tts.rs:463-468`

**شواهد**
- صف Eventهای TTS ظرفیت محدود دارد.
- `push_terminal_event` اگر صف پر باشد، رویداد را اضافه نمی‌کند و فقط `dropped_events` را افزایش می‌دهد.
- مسیرهای `begin_turn` و `cancel_request` برای درخواست‌های Pending، Event لغو را از همین تابع عبور می‌دهند و منتظر خالی‌شدن صف نمی‌مانند.
- API قابل مشاهدهٔ Scheduler برای وضعیت درخواست فقط `is_idle` کلی است و وضعیت Terminal هر Request ID را برنمی‌گرداند.

**اثر قابل انتظار**
در صورت پر بودن صف، درخواست حذف‌شده ممکن است هیچ Event پایانی دریافت نکند. UI یا لایهٔ بالاتر که منتظر `SynthesisCancelled` است می‌تواند Request را در وضعیت درحال‌اجرا نگه دارد، درحالی‌که Scheduler آن را از صف حذف کرده است.

**اصلاح پیشنهادی**
Terminal Eventها را از Eventهای قابل‌Drop جدا کنید یا برای آن‌ها ظرفیت رزروشده/صف تضمین‌شده داشته باشید. همچنین وضعیت نهایی قابل Query بر اساس Request ID فراهم کنید تا از دست‌رفتن Event باعث گیرکردن State رابط کاربری نشود.


### BUG-023 — پاک‌کردن کامل فهرست Cancellationهای ASR در آستانهٔ 64 مورد، لغوهای قبلی را از بین می‌برد
**شدت: Moderate | اطمینان: متوسط**

**مکان‌ها**
- `rust/kira_voice_runtime/src/asr.rs:179-185`
- `rust/kira_voice_runtime/src/asr.rs:280-290`
- `rust/kira_voice_runtime/src/asr.rs:547-564`
- `rust/kira_voice_runtime/src/asr.rs:615-632`

**شواهد**
- Cancellationها از Channel جداگانه وارد Worker می‌شوند و برای Epochهای غیرجاری در `pending_cancellations` نگهداری می‌شوند.
- در هر دو نقطهٔ Drain کردن Channel، وقتی Set به 64 عضو برسد، کل Set پاک می‌شود و فقط Cancellation جدید درج می‌شود.
- `cancel_turn` می‌تواند Epoch را به Channel بفرستد؛ Worker ممکن است هم‌زمان در حال پردازش یک Epoch دیگر باشد.

**اثر قابل انتظار**
در فشار زیاد و هنگام پردازش طولانی ASR، رسیدن Set به سقف باعث حذف Tombstoneهای Cancellation قبلی می‌شود. اگر یکی از آن Epochها هنوز در صف Jobها باشد، ممکن است پس از لغو دوباره اجرا و Transcribe شود.

**اصلاح پیشنهادی**
به‌جای پاک‌کردن کورکورانه، Cancellationها را به Jobهای واقعاً زنده محدود کنید؛ Epochهای تکمیل‌شده را با Watermark/Registry حذف کنید و وقتی سقف پر شد، به‌جای دورریختن لغوها، Backpressure یا سیاست Fail-Closed اعمال کنید. تست باید بیش از 64 Cancellation برای Epochهای صف‌شده را شبیه‌سازی کند.


### BUG-024 — Redirectهای نسبی Feed News پشتیبانی نمی‌شوند
**شدت: Minor | اطمینان: بالا**

**مکان**
- `rust/kira_news/src/fetch.rs:103-115`
- `rust/kira_news/src/fetch.rs:145-155`

**شواهد**
- `resolve_location` فقط Redirect مطلق HTTP(S) و مسیرهایی را که با `/` شروع شوند Resolve می‌کند.
- مقدارهای رایج استاندارد مانند `next.xml`، `../feed` یا `?page=2` به رشتهٔ خالی تبدیل می‌شوند.
- Fetcher در صورت دریافت رشتهٔ خالی، بلافاصله `bad_redirect` برمی‌گرداند.

**اثر قابل انتظار**
Feedهایی که از Redirect نسبی استفاده می‌کنند، با وجود مقصد معتبر و Public، دریافت نمی‌شوند؛ خطا فقط برای همان Source ثبت می‌شود و ممکن است پوشش خبر کاهش یابد.

**اصلاح پیشنهادی**
از `Url::join` برای Resolve استاندارد نسبت به URL فعلی استفاده کنید و بعد همان کنترل‌های Scheme، Port و Resolver ضد SSRF را روی مقصد جدید اجرا کنید.


### BUG-025 — Export Transcript می‌تواند پاسخ IPC بسیار بزرگ و پرمصرف تولید کند
**شدت: Moderate | اطمینان: بالا**

**مکان**
- `rust/kira_host/src/history.rs:98-116`
- `rust/kira_host/src/sqlite_store.rs:540-580`

**شواهد**
- `chat.export_transcript` تا 100,000 پیام را در یک فراخوانی از SQLite می‌خواند.
- تمام پیام‌ها ابتدا به‌صورت مجموعهٔ JSON در حافظه جمع می‌شوند، سپس یک String کامل Transcript ساخته می‌شود و در نهایت دوباره در پاسخ JSON سریال‌سازی می‌شود.
- برای حجم بایت کل خروجی سقف یا Pagination وجود ندارد؛ سقف تعداد ردیف به‌تنهایی حجم را محدود نمی‌کند.

**اثر قابل انتظار**
Conversation بسیار بزرگ یا حاوی پیام‌های طولانی می‌تواند چند نسخه از داده را هم‌زمان در حافظه بسازد و یک پاسخ IPC بسیار حجیم تولید کند؛ این امر می‌تواند UI/Host را کند یا در شرایط کمبود حافظه باعث شکست Export شود.

**اصلاح پیشنهادی**
خروجی را صفحه‌بندی یا به‌صورت Stream/فایل از سمت Host تولید کنید؛ سقف بایت کل و خطای قابل‌بازیابی تعریف شود و از نگهداری هم‌زمان Vec کامل پیام‌ها، String کامل و JSON کامل اجتناب شود.

---

## اولویت‌های تازهٔ دور دوم

1. BUG-015 و BUG-016 — جلوگیری از گم‌شدن یا ناسازگاری داده‌های Emotion هنگام Recovery/Persist.
2. BUG-017 و BUG-018 — حفظ اتمیک‌بودن Edit/Regenerate و همگام‌سازی Chat با Memory.
3. BUG-014 — یکسان‌کردن سیاست ممنوعیت `.git` در Resolve با List/Snapshot.
4. BUG-022 و BUG-023 — تضمین اجرای واقعی Cancellation در TTS/ASR.
5. BUG-019 و BUG-020 — تکمیل مسیر بازیابی Memory و ثبت زمان محلی صحیح.
6. BUG-021 و BUG-025 — محدودکردن مصرف حافظه/IPC در پاسخ‌های بزرگ.
7. BUG-024 — پشتیبانی از Redirectهای استاندارد Feed.

## وضعیت تأیید دور دوم

این 12 مورد از سورس و مسیرهای فراخوانی فعلی استخراج شده‌اند. در این دور Build، تست Rust/UI، اجرای واقعی Windows، فشار ASR/TTS یا آزمون Fault Injection انجام نشده است. موارد BUG-016، BUG-017، BUG-018، BUG-022 و BUG-023 به‌خصوص نیازمند تست اجرایی/تزریق خطا هستند تا اثر Runtime آن‌ها اندازه‌گیری شود.


---

## دور سوم — ممیزی معماری، گلوگاه‌ها و تفکیک فایل‌های بزرگ

**مبنای بررسی:** شاخه new-main، Commit e63f1b33609a86e4ed5277d3bef8c3fe494539dd، تاریخ 2026-12-14.  
**روش:** تطبیق کد، Cargo manifests، مسیرهای IPC و Composition Root با معماری مصوب؛ مطالعه مستندات رسمی Tauri، Cargo و Tokio؛ مقایسه ساختار مخازن Zed و Lapce.  
**مرز شواهد:** یافته‌های مربوط به ساختار و مسیر فراخوانی از سورس تأیید شده‌اند. اثر واقعی بر زمان پاسخ، نرخ فریم، CPU و RAM بدون پروفایل روی سیستم هدف قطعی نیست. این موارد «تسک معماری» هستند، نه ادعای وجود خرابی Runtime بازتولیدشده.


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


### BUG-027 — وابستگی KSE هنوز در Windows Host باقی مانده، برخلاف تصمیم ثبت‌شده
**شدت: Moderate | اطمینان: بالا**

**مکان**
- rust/kira_host/Cargo.toml بخش target.'cfg(windows)'.dependencies
- rust/kira_host/src/lib.rs
- rust/kira_host/src/supervisor_status.rs
- rust/Cargo.toml
- PROJECT_TRACKER.md بخش Triage و docs/ARCHITECTURE_DECISIONS_2026-12-14.md، ADR-005

**شواهد**
- Tracker فعلی می‌گوید KSE از Host و مسیر محصول خارج شده و فقط به‌صورت Prototype مستقل باقی مانده است.
- با این حال kira-host هنوز در Windows به kse-supervisor وابستگی مستقیم دارد و ماژول supervisor_status را Export/ثبت می‌کند.
- kse-supervisor از فهرست default-members حذف شده، اما این کار جلوی Build شدن یک Package را که از سوی یکی از اعضای انتخاب‌شده به‌عنوان Dependency لازم است نمی‌گیرد.
- ADR-005 نیز برای Option A حذف supervisor.status از Host و Schema را لازم می‌داند؛ این قطع اتصال در سورس فعلی کامل نشده است.

**اثر**
- KSE از نظر واقعی و در Build ویندوز هنوز از مرز Host محصول جدا نیست.
- تصمیم معماری، ادعای Tracker و رفتار Cargo سه وضعیت متفاوت نشان می‌دهند.
- Build، تست و سطح نگهداری محصول همچنان ممکن است به Prototype وابسته بماند.

**تسک اصلاح**
- تصمیم Option A را با سورس تطبیق دهید: وابستگی Windows از kira-host، ماژول/status handler و Command مربوطه را از Schema، تست‌ها و قراردادهای تولیدشده خارج کنید؛ یا اگر KSE هنوز بخشی از محصول است، ADR و Tracker را با State Machine و مسیر واقعی Start/Stop اصلاح کنید.
- فقط خارج‌کردن Package از default-members را راه‌حل کافی تلقی نکنید.

**معیار پذیرش**
- cargo tree -p kira-desktop --target x86_64-pc-windows-msvc و cargo tree -p kira-host --target x86_64-pc-windows-msvc با تصمیم نهایی سازگار باشند.
- هیچ Command یا قرارداد متروکی باقی نماند.
- KSE در صورت مستقل‌ماندن، مسیر Build و نصب مستقل و مستند داشته باشد.

**Resolution 2026-12-15 — source audit:** KSE is no longer a Host dependency: `rust/kira_host/Cargo.toml` has no `kse-supervisor` dependency, `rust/kira_host/src/lib.rs` has no `supervisor_status` module, and the canonical IPC schema has no `supervisor.status` command. The independent `kse-supervisor` workspace member remains excluded from `default-members`. A Windows `cargo tree` assertion is being added to CI; source inspection is complete, but the platform-specific tree result is still pending.


### BUG-028 — Crate مستقل Research در Build پیش‌فرض هست، اما به Product Dependency Graph متصل نیست
**شدت: Moderate | اطمینان: بالا**

**مکان**
- rust/kira_research/Cargo.toml
- rust/kira_research/src/lib.rs
- rust/kira_app/src/research.rs
- rust/kira_host/src/research_store.rs
- rust/kira_host/Cargo.toml
- rust/kira_app/Cargo.toml
- rust/Cargo.toml بخش default-members

**شواهد**
- منطق Session، Budget، Evidence و State مربوط به Research در kira_app::research قرار دارد و Repository آن در Host پیاده‌سازی شده است.
- Crate مستقل kira-research شامل Safe Fetch، URL/SSRF Policy، Resolver، Provenance و MCP است؛ اما در Dependencyهای kira-app و kira-host و مسیر محصول Tauri وارد نشده است.
- در عین حال kira-research در default-members قرار دارد؛ بنابراین بخشی از Build/Test پیش‌فرض Workspace است، بدون آن‌که مسیر اجرایی محصول از آن استفاده کند.

**اثر**
- هزینه نگهداری و Build برای کدی پرداخت می‌شود که در مسیر اصلی محصول مصرف نمی‌شود.
- مالکیت قابلیت‌های Research و Safe Network Policy مبهم است؛ اضافه‌کردن یک مسیر HTTP جدید در Host ممکن است ناخواسته از Guardهای موجود در Crate مستقل استفاده نکند.
- احتمال ایجاد دو API یا دو پیاده‌سازی موازی در آینده وجود دارد.

**تسک اصلاح**
1. مالکیت را روشن کنید: kira_app::research مالک State و قواعد Session باقی بماند؛ Safe Network/Fetch تنها در یک محل معتبر تعریف شود.
2. اگر Safe Fetch در محصول مصرف می‌شود، از طریق Port/Adapter مشخص به Host متصل شود؛ هیچ Domain دیگری نباید Repository یا Session دوم بسازد.
3. اگر فعلاً مصرف‌کننده‌ای ندارد، Crate را از default-members خارج کنید یا آن را به‌عنوان Prototype/Library مستقل با وضعیت روشن مستند کنید.
4. ADR-005 و Execution Trace مربوط به Research را با وضعیت فعلی Repository و مسیر واقعی درخواست‌ها همگام کنید.

**معیار پذیرش**
- خروجی cargo tree نشان دهد کدام بخش‌های Research واقعاً به محصول متصل‌اند.
- فقط یک مالک برای Session، Persistence و سیاست‌های مشترک وجود داشته باشد.
- تست‌های SSRF/redirect/provenance روی همان مسیری اجرا شوند که Product واقعاً استفاده می‌کند.

**Resolution 2026-12-15 — source/build scope:** `kira-research` has no dependency edge from `kira-host` or `kira-app`, and no production IPC command registers it. It remains in workspace `members` for explicit prototype/library checks, but was removed from `default-members` so the product's default build no longer compiles an unconsumed parallel Research implementation. A CI `cargo tree`/metadata assertion is being added; this does not claim the Research feature is product-integrated.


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


### BUG-030 — Tauri Host Dispatch به‌صورت Synchronous روی Main Thread اجرا می‌شود
**شدت: High | اطمینان: بالا**

**مکان**
- ui/src-tauri/src/main.rs::kira_host_dispatch
- rust/kira_host/src/bootstrap.rs::Host::handle
- rust/kira_ipc/src/dispatch.rs

**شواهد**
- kira_host_dispatch یک #[tauri::command] fn معمولی است، نه Async Command.
- این فرمان مستقیماً Host::handle(&raw_json) را صدا می‌زند؛ Dispatcher سپس Handlerهای واقعی را اجرا می‌کند.
- در Tauri v2 فرمان بدون async روی Main Thread اجرا می‌شود، مگر این‌که صریحاً رفتار Async انتخاب شده باشد.
- Host Dispatch تنها یک اعتبارسنجی سطح ورودی نیست؛ مسیر اجرای Commandهای محصول و برخی دسترسی‌های Persistence/IO از آن عبور می‌کنند.

**اثر قابل انتظار**
- هر Handler کند یا مسدودشونده می‌تواند صف فرمان‌های UI، تعامل پنجره و پیام‌های Native را متوقف کند.
- افزایش اندازه Request، کار سنگین Serialization/Database یا انتظار روی Lock ممکن است به Freeze قابل مشاهده تبدیل شود.
- این گلوگاه با افزودن Async به UI یا React حل نمی‌شود؛ مرز Native Dispatch باید درست باشد.

**تسک اصلاح**
1. Host و Request را به مالکیت Thread-safe مناسب منتقل کنید و کار سنگین را از Main Thread خارج کنید.
2. از Async Command به‌همراه Bounded Blocking Executor یا Worker Pool محدود استفاده کنید؛ صرفاً async fn کردن و اجرای مستقیم Host::handle روی Runtime Async کافی نیست.
3. Admission Limit، Timeout، Cancellation و رفتار Queue Full را تعریف کنید؛ برای جلوگیری از ساخت نامحدود Job، ظرفیت و تعداد Worker ثابت باشد.
4. پاسخ همچنان با Request ID اصلی Correlate شود و Companion Window همان محدودیت مجوز فعلی را حفظ کند.
5. Commandهای واقعاً کوتاه Native را synchronous نگه دارید؛ انتقال همه چیز به Worker بدون نیاز نیز مطلوب نیست.

**معیار پذیرش**
- تست با Handler تأخیردار نشان دهد Window/Tray و Event Loop هنگام درخواست سنگین Responsive بمانند.
- تعداد Worker و Queue محدود باشد؛ Shutdown و Cancel قابل آزمون باشند.
- ترتیب و exactly-once بودن پاسخ هر Request حفظ شود.
- قبل/بعد، p50/p95 زمان IPC و UI responsiveness ثبت شود.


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


### BUG-042 — انتقال Telemetry از Shared Kernel و شکستن Sink/Queue/Redaction
**شدت: Moderate | اطمینان: بالا**

**مکان و اندازه**
- rust/kira-core/src/telemetry.rs — **1,289 خط، حدود 48.9 KB**
- rust/kira-core/src/lib.rs

**شواهد**
- این فایل علاوه بر Event Contract، Runtime Queue، Sink Installation، JSONL File Persistence، Redaction و Metrics را در یک ماژول دارد.
- بخشی از آن جزئیات زیرساختی است و با Shared Kernel کوچک و مستقل از Infrastructure سازگار نیست.

**تسک اصلاح**
- فقط Type/Contractهای خنثی و ضروری در Core باقی بمانند.
- Runtime Collector، Redaction Policy و File Sink به Diagnostics/Infrastructure منتقل شوند.
- Writer و Queue واحد باقی بمانند؛ انتقال نباید Telemetry موازی یا از دست‌رفتن Event بسازد.

**معیار پذیرش**
- Domain Crateها برای ثبت رخداد به File/Thread/Sink Concrete وابسته نباشند.
- Queue Full، Sink Failure، Shutdown و Secret Redaction تست شوند.
- API اندازه‌گیری و Correlation ID فعلی حفظ شود.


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

1. **اولویت P0:** BUG-030 (خارج‌کردن Dispatch سنگین از Main Thread) و BUG-029 (اصلاح لایه‌بندی زیرساخت).
2. **اولویت P1:** BUG-027 و BUG-028 (تصمیم و یکسان‌سازی Dependency Graph)، سپس BUG-031 (Event Transport).
3. **اولویت P2 — تفکیک ماژول‌ها:** BUG-032 تا BUG-043؛ هر Refactor جداگانه، با تست و امکان Rollback. BUG-034 برای Chat باید با ADR-004 موجود هم‌راستا اجرا شود.
4. BUG-026 باید پیش از Refactorهای گسترده انجام شود تا نقشه مالکیت معتبر باشد.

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
| BUG-006 | کد و تست واحد اضافه شد؛ تست اجرا نشده | Provider KeySource از SecretString با پاک‌سازی حافظه استفاده می‌کند؛ کلیدهای Gemini/OpenAI/Anthropic و مسیر Gemini Live به مالک zeroizing منتقل شدند؛ Credential Config و بافرهای موقت Redaction نیز پاک‌سازی می‌شوند. Commit نهایی: 104c215 |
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
**شدت: Major | اولویت: P1 | وضعیت: IN_PROGRESS | اطمینان: بالا**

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
- گزارش تاریخی Windows CI از شکست تست `a_user_added_local_route_serves_the_turn_through_the_openai_driver` با `0xc0000005 (STATUS_ACCESS_VIOLATION)` خبر می‌دهد؛ این تست در `bootstrap.rs` روی HEAD فعلی پیدا نشد و Run/Commit مرجع شکست هنوز مشخص نیست. برای Root-Cause قطعی به SHA و لاگ Job تاریخی نیاز است.

**تسک اصلاح**
1. یک Intent Resolver قطعی و واحد بسازید که درخواست فارسی/انگلیسی را به Intentهای محدود و تایپ‌شده مانند ConsoleLogs، Telemetry، CrashEvidence، Health و CapabilityInventory نگاشت کند؛ واژه عمومی به‌تنهایی نباید همه منابع را فعال کند.
2. یک Observation Orchestrator واحد بسازید که فقط منابع لازم را از طریق همان Authorizer و ExecutionBroker فعلی اجرا کند؛ هیچ مسیر مستقیم filesystem/shell، دسترسی دلخواه به سیستم‌عامل یا دور زدن Policy اضافه نشود.
3. خروجی هر منبع را در Evidence Envelope تایپ‌شده شامل source، observed_at، status، bounded payload، error و coverage/limitations نگه دارید؛ خطای یک منبع نباید شواهد موفق سایر منابع را حذف کند.
4. Deadline، Cancellation، سقف تعداد رکورد/بایت، Redaction و رفتار SourceUnavailable/PermissionDenied را در یک محل اعمال کنید؛ Preflight و فراخوانی بعدی همان ابزار نباید باعث اجرای تکراری بی‌دلیل شوند.
5. Evidence را با مرز مشخص و قابل‌اعتماد به Chat Context متصل کنید؛ مدل باید بین «منبع بررسی شد و نتیجه خالی بود»، «منبع در دسترس نبود» و «اصلاً بررسی نشد» تفاوت بگذارد و هیچ‌گاه از شواهد ناقص نتیجه قطعی نسازد.
6. مسیر عادی Chat بدون Intent تشخیصی باید بدون Preflight و بدون سربار اضافه باقی بماند. APIهای عمومی Diagnostics/CrashEvidence و مالکیت Runtime فعلی حفظ شوند.
7. برای فارسی محاوره‌ای، غلط‌نویسی‌های رایج، انگلیسی، درخواست ترکیبی، False Positive، عدم دسترسی، خطای جزئی، Cancel، Timeout، خروجی بزرگ و جداسازی Character/Session تست رگرسیون اضافه کنید.
8. CI ویندوز را اجرا و شکست Bootstrap/Access Violation موجود را مستقل Root-Cause کنید؛ Build/Installer فقط پس از عبور تست‌های مرتبط قابل تأیید است.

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
- **باز مانده در زمان ثبت پیشرفت اولیه:** `cargo fmt`، تست‌های کامل Rust و Integration، اندازه‌گیری سربار Preflight، Root-Cause تست قدیمی `0xc0000005` و تست عملی روی نصب Windows. شواهد اجرای محدود Windows در بخش «شواهد اجرای Windows» ثبت شده است؛ تست کامل crate و معیارهای باقی‌مانده هنوز تأیید نشده‌اند.


**ممیزی مجدد مسیر زنده و شواهد CI — 2026-12-18، HEAD `b1ba2a7c95d148956bf41ab5a830d0e136c4b113`**
- مسیر واقعی Chat اکنون Model-directed است: `ChatService` ابزارهای `RuntimeDiagnosticsTools` را از Factory باز می‌کند، راهنمای Self-Observation را به System Prompt می‌افزاید و همان ToolPort را مستقیماً به `run_tool_loop` می‌دهد. `RuntimeDiagnosticsTools::open` ابزارهای Diagnostics را در هر Turn در دسترس مدل می‌گذارد؛ انتخاب منبع با مدل است و از Keyword Gate عبور نمی‌کند. تست منبعی `runtime_evidence_tools_are_exposed_and_executable_without_keyword_triggers` این قرارداد را پوشش می‌دهد.
- نکتهٔ مهم: `ChatService` در مسیر زنده `preflight_observation` را فراخوانی نمی‌کند. بااین‌حال `ToolContext::new` هنوز `ObservationPlan::resolve` را محاسبه می‌کند و پیاده‌سازی Preflight/EvidenceEnvelope قدیمی در `chat_tools.rs` باقی است؛ این مسیر در حال حاضر در Chat زنده مصرف نمی‌شود. بنابراین اندازه‌گیری «Preflight p50/p95/p99» معیار معناداری برای مسیر فعلی نیست؛ باید یا مسیر قدیمی حذف/بازتعریف شود یا معیار اندازه‌گیری به latency واقعی tool-call در Model loop تغییر کند. هیچ تغییری در این طراحی بدون آزمون و تأیید مالک اعمال نشده است.
- Run تاریخی CI اکنون مشخص است: `50335084601`، commit `a3412d098febbca0db7f87b20635e16018e66efd`. Job ویندوز ۲۲۶ تست Unit را با موفقیت گذراند؛ شکست در Integration `bootstrap` و تست `a_user_added_local_route_serves_the_turn_through_the_openai_driver` رخ داد: assertion با پیام `the custom route did not answer`. سپس process با `0xc0000005 (STATUS_ACCESS_VIOLATION)` خارج شد. خود تست در HEAD فعلی نیز وجود دارد (`rust/kira_host/tests/bootstrap.rs`، حوالی خط 629)، پس یادداشت قبلی مبنی بر نبودن آن در HEAD نادرست بود.
- لاگ موجود علت پاسخ‌ندادن Custom route را مشخص نمی‌کند و Access Violation پس از panic ثبت شده؛ از این شواهد نمی‌توان آن را علت اصلی مستقل یا مرتبط با Self-Observation دانست. Root-Cause قطعی هنوز **UNVERIFIED** است. این تست به تغییرات Provider/Route مربوط است و خارج از محدودهٔ اصلاح BUG-044 باقی می‌ماند.
- طبق `AGENTS.md`، اجرای مجدد GitHub Actions تا تکمیل همهٔ Tracker tasks ممنوع است؛ در این مرحله هیچ CI یا تست تازه‌ای اجرا نشده است.

### BUG-045 — Chat UI فایل و Capture را به‌دلیل شناسه‌ساز تعریف‌نشده رد می‌کند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:1067, 1134`

**شواهد**
- `requestSequence.current++` در مسیر ساخت شناسهٔ فایل پیوست و مسیر ساخت شناسهٔ Capture استفاده شده است.
- در کل فایل هیچ تعریف، import یا مقداردهی برای `requestSequence` وجود ندارد؛ تنها دو ارجاع همین دو محل‌اند.
- هر دو مسیر در زمان اجرا به `ReferenceError: requestSequence is not defined` می‌رسند. خطا در catch گرفته می‌شود، بنابراین فایل اضافه نمی‌شود و کاربر فقط پیام خطا می‌بیند.

**اثر**
- افزودن فایل از انتخاب‌گر، Drag & Drop یا Paste برای هر فایل متوقف می‌شود.
- افزودن تصویر با Eye Capture نیز در مرحلهٔ ثبت پیوست متوقف می‌شود.

**اصلاح و پذیرش**
- یک شناسه‌ساز واقعی و یکتا با مالکیت Component تعریف کنید (یا از `crypto.randomUUID()` با fallback امن استفاده کنید) و هر دو مسیر را به آن متصل کنید.
- تست رگرسیون برای فایل متنی، تصویر، چند فایل، Capture و عدم برخورد شناسه‌ها اضافه و اجرا شود.


### BUG-046 — تست واحد ResponseTracker مقدار ناقص Frame::Final می‌سازد
**شدت: Moderate | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از روی سورس**

**مکان**
- `rust/kira_chat/src/queue.rs:271`
- `rust/kira_chat/tests/chat.rs:540, 547, 554`

**شواهد**
- Variant از نوع struct یعنی `Frame::Final` سه فیلد اجباری `content`، `status` و `truncated` دارد.
- تست `response_tracker_emits_one_terminal_and_ignores_late_chunks` در مقدار مورد انتظار فقط دو فیلد اول را مقداردهی می‌کند و `truncated` را جا انداخته است. علاوه بر آن، دو مقدار مورد انتظار `Frame::Chunk` و یک مقدار مورد انتظار `Frame::Final` در `tests/chat.rs` نیز فیلدهای جدید اجباری `truncated` را مقداردهی نمی‌کنند؛ این‌ها خطاهای کامپایل Rust در زمان ساخت test target هستند.
- Workflow ویندوز فعلی `cargo test` را برای `kira-chat` اجرا نمی‌کند؛ وابستگی آن به‌عنوان library در تست `kira-host`، تست‌های unit خود Crate را کامپایل نمی‌کند.

**اثر**
- اجرای مستقیم `cargo test -p kira-chat` با خطای ساخت تست متوقف می‌شود و این شکست در Workflow فعلی محصول پنهان می‌ماند.

**اصلاح و پذیرش**
- فیلد `truncated: false` را به مقدار مورد انتظار اضافه کنید.
- `cargo test --manifest-path rust/Cargo.toml -p kira-chat` را اجرا کنید و پکیج را به پوشش CI مناسب اضافه کنید.


### BUG-048 — وضعیت UI نصب مدل Voice هنگام شروع و لغو با وضعیت واقعی همگام نیست
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: بالا**

**مکان‌ها**
- `ui/src/pages/VoicePage.jsx:700-732` — `startInstall` و `cancelInstall`
- `ui/src/pages/VoicePage.jsx:445-452` — پردازش رویدادهای نصب
- `rust/kira_host/src/model_install.rs:201-210` — نگاشت نتیجهٔ لغو به Event

**شواهد**
- `startInstall` ابتدا `setBusy("model")` می‌کند، اما `saveMany` داخل آن `setBusy("settings")` کرده و در `finally` مقدار Busy را خالی می‌کند. پس هنگام انتظار برای `voice.install_model`، UI دیگر Busy نیست و تا رسیدن Event شروع، کنترل‌های دیگر فعال می‌شوند.
- Host لغو موفق را با `ModelInstallFailed` و فیلد `cancelled: true` منتشر می‌کند. UI این رویداد را مانند شکست واقعی پردازش می‌کند و پیام خطا نشان می‌دهد؛ درحالی‌که لغو موفق بوده است.

**اثر**
- در فاصلهٔ ثبت درخواست نصب تا رسیدن Event، کاربر می‌تواند عملیات متداخل انجام دهد یا چند بار نصب را درخواست کند؛ Host درخواست دوم را رد می‌کند.
- لغو موفق نصب به‌صورت خطا به کاربر نمایش داده می‌شود و وضعیت عملیات از نظر معنایی غلط است.

**اصلاح و پذیرش**
- Busy نصب را مستقل از Busy ذخیره تنظیمات نگه دارید؛ پایان `saveMany` نباید Busy عملیات والد را پاک کند.
- نتیجهٔ لغو را با وضعیت مستقل Cancelled نمایش دهید و فقط خطای واقعی را در Error Region ثبت کنید.
- تست UI برای شروع نصب، دوبار کلیک، عملیات هم‌زمان و لغو موفق/ناموفق اضافه شود.


### BUG-049 — پاسخ‌های دیررس بارگذاری حافظه و صفحه‌بندی AIWU دادهٔ شخصیت قبلی را وارد نمای فعال می‌کنند
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: بالا**

**مکان‌ها**
- `ui/src/pages/MemoriesPage.jsx:42-54, 56-82` — `loadItems` و بارگذاری هم‌زمان شخصیت/حافظه در Mount
- `ui/src/pages/AIWUPage.jsx:156-170` — `loadMorePosts` بدون اعتبارسنجی Character/Offset پس از await

**شواهد و سناریوها**
- MemoriesPage هم‌زمان با دریافت Characterهای ذخیره‌شده، `loadItems` را با مقدار اولیهٔ `kira` اجرا می‌کند. اگر تنظیمات شخصیت فعال به Ren/Mika اشاره کند، درخواست دوم برای شخصیت واقعی آغاز می‌شود؛ پاسخ دیررس درخواست اولیه می‌تواند بعد از آن `setItems` کند و حافظه‌های Kira را زیر شخصیت دیگر نشان دهد.
- در AIWU، `loadMorePosts` شناسهٔ شخصیت و Offset را قبل از await می‌خواند، اما بعد از پاسخ هیچ بررسی نمی‌کند که کاربر هنوز همان شخصیت را انتخاب کرده باشد. انتخاب شخصیت در زمان بارگذاری صفحهٔ قدیمی‌تر ممکن است و پاسخ قبلی به فید جدید append می‌شود.

**اثر**
- نمایش موقت یا پایدار دادهٔ شخصیت اشتباه؛ در Memories این موضوع می‌تواند باعث شود کاربر عملیات ویرایش/حذف را روی موردی انجام دهد که از شخصیت دیگری آمده است.
- در AIWU خبرهای دو شخصیت ممکن است در یک فید ترکیب شوند.

**اصلاح و پذیرش**
- تمام readهای وابسته به Character باید پس از await شناسهٔ مقصد و generation را دوباره بررسی کنند.
- در Memories، بارگذاری اولیهٔ حافظه تا تعیین Character فعال به تعویق بیفتد یا پاسخ درخواست قبلی invalidate شود.
- تست‌های deferred-promise برای Kira→Mika در Memories و AIWU، و تعویض Character حین Load More اضافه شود؛ هیچ نتیجه‌ای از شخصیت قبلی نباید به state شخصیت جدید برسد.


### BUG-050 — راهنمای وضعیت MCP در Settings با پیاده‌سازی فعال Host تناقض دارد
**شدت: Minor | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی**

**مکان‌ها**
- `ui/packages/settings/src/domain-panels.tsx:1498-1604` — `McpStatusPanel`
- `rust/kira_host/src/bootstrap.rs:581-582` — ساخت و اتصال `McpToolFactory` به Chat
- `rust/kira_host/src/mcp_runtime.rs:698-772` — ساخت ToolPort، Authorization/Broker و اجرای ابزارهای MCP

**شواهد**
- متن ثابت UI می‌گوید: «اجرای سرورها و ابزارها هنوز در هسته فعال نیست».
- Host در Bootstrap، `McpToolFactory::new(mcp_runtime)` را به CompositeToolFactory اضافه می‌کند و آن را به Chat متصل می‌کند.
- `McpToolFactory::open` ابزارهای آماده و Allow-listed را به ToolPort تبدیل می‌کند و `execute` آن‌ها را از مسیر Authorizer و ExecutionBroker اجرا می‌کند.

**اثر**
- حتی وقتی MCP فعال و ابزارهای سرورها قابل استفاده‌اند، Settings به کاربر می‌گوید اجرای ابزار وجود ندارد؛ این پیام تشخیص وضعیت را مخدوش می‌کند و می‌تواند باعث شود کاربر قابلیت فعال را غیرفعال تصور کند.

**اصلاح و پذیرش**
- متن را به وضعیت واقعی مشروط کنید: runtime disabled/no_servers/starting/connected/degraded/failed؛ در حالت connected توضیح دهید ابزارهای آماده طبق allowlist و policy قابل اجرا هستند.
- تست نمایش برای وضعیت‌های مختلف MCP اضافه شود و متن با وضعیت واقعی Host همگام بماند.


### BUG-051 — Race در تحویل درخواست‌های صف‌شده می‌تواند نوبت چت را برای همیشه معلق کند
**شدت: Critical | اولویت: P0 | وضعیت: TODO | اطمینان: قطعی از ترتیب قفل‌ها و کد**

**مکان‌ها**
- `rust/kira_host/src/chat.rs:773-805` — ثبت در Queue و سپس درج Job در Map
- `rust/kira_host/src/chat.rs:822-834` — Worker پس از پایان کار، درخواست بعدی را از Queue می‌گیرد و از Map برمی‌دارد
- `rust/kira_chat/src/queue.rs:100-109` — `finish` درخواست بعدی را فوراً به‌عنوان Active ثبت می‌کند

**Root Cause**
1. درخواست دوم در `queues.submit` به‌عنوان `Queued` ثبت می‌شود و قفل Queue آزاد می‌شود.
2. پیش از اجرای `jobs.insert`، Worker درخواست اول ممکن است تمام شود و `queues.finish` را اجرا کند.
3. `finish` درخواست دوم را از Pending خارج و Active می‌کند؛ سپس Worker بلافاصله `jobs.remove` را صدا می‌زند.
4. چون Job هنوز در Map ثبت نشده، `remove` مقدار `None` می‌دهد و حلقه Worker پایان می‌یابد؛ اما Queue همچنان درخواست دوم را Active نگه می‌دارد.
5. پس از آن `submit`، Job را در Map درج می‌کند ولی هیچ Worker دیگری برای آن وجود ندارد. درخواست و درخواست‌های بعدی همان Session می‌توانند معلق بمانند.

**اثر**
- گیرکردن تصادفی درخواست دوم یا درخواست‌های پشت‌سرهم در یک Session؛ وابسته به زمان‌بندی و سریع تمام‌شدن درخواست قبلی.
- صف Session می‌تواند در وضعیت Active یتیم باقی بماند و درخواست‌های بعدی را نیز متوقف کند. این باگ می‌تواند به شکل پاسخ‌ندادن یا تأخیر نامنظم چت دیده شود.

**اصلاح و پذیرش**
- درج Job و ثبت Queue باید اتمیک باشد: قفل Queue را تا پایان درج Job نگه دارید و ترتیب قفل‌ها را در Submit/Worker یکسان کنید؛ یا یک طراحی single-owner برای Queue و Job Map به‌کار ببرید.
- اگر Job بعدی در Map پیدا نشد، Queue نباید Active یتیم باقی بماند؛ مسیر بازیابی/خطایابی صریح لازم است.
- تست هم‌زمانی قطعی با Barrier/Hook اضافه کنید که Worker اول دقیقاً بین `queues.submit` و `jobs.insert` اجرا شود؛ درخواست دوم باید حتماً اجرا و Terminal شود و درخواست سوم نیز از صف عبور کند.
- تست Stress چند Session و یک Session با پاسخ سریع/کند اضافه شود؛ هیچ درخواست ثبت‌شده‌ای نباید بدون Worker و Terminal event باقی بماند.


### BUG-052 — شناسهٔ مصنوعی Tool Call در Gemini/Ollama بین Roundها تکرار و ابزارهای بعدی رد می‌شوند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی**

**مکان‌ها**
- `rust/kira_providers/src/gemini.rs:145-151` — شناسه‌سازی `call_{calls.len()}`
- `rust/kira_providers/src/ollama.rs:91-99` — شناسه‌سازی `call_{calls.len()}`
- `rust/kira_providers/src/common.rs:312-330` — شناسهٔ fallback مبتنی بر index برای ToolAcc
- `rust/kira_chat/src/tools.rs:77-80, 119-128` — نگهداری Set شناسه‌ها در کل Tool Loop و رد شناسهٔ تکراری

**Root Cause**
- هر فراخوانی `stream_turn` در Gemini و Ollama، شمارندهٔ محلی `calls.len()` را از صفر شروع می‌کند؛ بنابراین اولین ابزار هر Round شناسهٔ `call_0` می‌گیرد.
- `run_tool_loop` مجموعهٔ `executed_call_ids` را بیرون حلقهٔ Round نگه می‌دارد. پس اگر مدل بعد از دریافت نتیجهٔ ابزار اول، در Round بعدی یک ابزار جدید بخواهد، شناسهٔ `call_0` تکراری شناخته می‌شود و اجرا نمی‌شود.
- همین مشکل برای ToolAcc وقتی Provider ID نفرستاده و fallback index استفاده می‌شود نیز ممکن است.

**اثر**
- Tool Loop چندمرحله‌ای در Gemini و Ollama عملاً پس از نخستین ابزار با خطای duplicate متوقف می‌شود؛ زنجیره‌هایی مثل «جست‌وجو سپس خواندن نتیجه» یا «خواندن فایل سپس بررسی فایل دیگر» ناقص می‌مانند.
- این موضوع به‌خصوص روی مسیرهای Local/Ollama باعث می‌شود ابزارهای چندمرحله‌ای Harness ناقص عمل کنند.

**اصلاح و پذیرش**
- شناسه‌های مصنوعی باید در کل نوبت یکتا باشند؛ مثلاً Round ID + Provider Index، بدون تغییر معنای IDهای واقعی Provider.
- Deduplication باید شناسهٔ واقعی Provider را حفظ کند، ولی ID مصنوعی را با Round namespace کند.
- تست دو یا چند Round برای Gemini، Ollama و fallback ToolAcc اضافه شود: هر Round یک ابزار جدید با index صفر بخواهد و هر دو باید دقیقاً یک‌بار اجرا شوند؛ تکرار واقعی ID در همان Round همچنان باید مسدود بماند.


### BUG-055 — زمان پیام‌های SQLite به‌عنوان Local Time تفسیر می‌شود، درحالی‌که UTC ذخیره شده است
**شدت: Minor | اولویت: P2 | وضعیت: TODO | اطمینان: بالا**

**مکان‌ها**
- `rust/kira_host/src/sqlite_store.rs:794-806` — ثبت `created_at` با `datetime('now')` (UTC بدون suffix منطقه زمانی)
- `ui/src/chat/ChatWorkspace.jsx:150-158` — تبدیل مستقیم با `new Date(value)`

**شواهد**
- SQLite مقدار `datetime('now')` را به شکل `YYYY-MM-DD HH:MM:SS` و بر مبنای UTC ذخیره می‌کند، اما بدون `Z` یا offset.
- JavaScript رشتهٔ Date-Time فاقد timezone را به‌عنوان زمان محلی تفسیر می‌کند؛ بنابراین timestampهای پیام با اختلاف منطقه زمانی دستگاه نمایش داده می‌شوند.

**اثر**
- ساعت پیام‌ها در Chat می‌تواند به‌اندازهٔ offset منطقه زمانی کاربر جلو/عقب باشد؛ اختلاف DST نیز ممکن است نمایش را تغییر دهد.

**اصلاح و پذیرش**
- خروجی IPC را به ISO-8601 صریح UTC مثل `2026-12-15T12:34:56Z` تبدیل کنید، یا parser مرکزی بسازید که قالب SQLite را صریحاً UTC بداند.
- تست timezone با UTC، UTC+3:30 و منطقه دارای DST اضافه شود؛ یک timestamp واحد باید در هر محیط به ساعت محلی صحیح تبدیل شود.


### BUG-056 — chat.get_messages حد بالایی برای Limit ندارد و می‌تواند SQLite را به خواندن کل Transcript وادار کند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی**

**مکان‌ها**
- `rust/kira_host/src/history.rs:119-133` — تبدیل مستقیم Limit ورودی به `usize` بدون Clamp
- `rust/kira_host/src/sqlite_store.rs:721-741` — ارسال `limit as i64` مستقیم به SQLite بدون Clamp
- مقایسه: `sqlite_store.rs:746-767` در `messages_before` حد ۲۰۰۰ را اعمال می‌کند، اما `messages` چنین محدودیتی ندارد.

**Root Cause**
- IPC مقدار مثبت `u64` را بدون سقف می‌پذیرد.
- مقدارهای بسیار بزرگ هنگام تبدیل `usize -> i64` می‌توانند wrap شده و منفی شوند؛ در SQLite، `LIMIT -1` به معنی بدون محدودیت است.
- حتی مقادیر بزرگ‌تر از حد منطقی ولی کوچک‌تر از `i64::MAX` نیز می‌توانند تعداد بسیار زیادی ردیف را یک‌جا در حافظه بارگذاری کنند.

**اثر**
- یک درخواست IPC معیوب یا دست‌کاری‌شده می‌تواند کل تاریخچهٔ یک گفتگو را یک‌جا بخواند و مصرف حافظه/زمان/IPC را به‌شدت بالا ببرد؛ برای گفتگوهای بزرگ خطر Freeze یا OOM وجود دارد.

**اصلاح و پذیرش**
- Limit را در مرز IPC و در خود Store به بازهٔ ثابت `1..=2000` Clamp کنید؛ هیچ تبدیل عددی wrapشونده‌ای نباید به SQL برسد.
- تست برای ۰، ۱، ۲۰۰، ۲۰۰۰، `u64::MAX` و مقادیر بزرگ‌تر از `i64::MAX` اضافه شود؛ تعداد خروجی هرگز نباید از سقف عبور کند.


### BUG-075 — Rename و Pin گفتگو در UI به‌خاطر مقایسهٔ Object پاسخ با Boolean همیشه شکست‌خورده اعلام می‌شوند
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از قرارداد IPC**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:1506-1544` — `updateConversationTitle` و `toggleConversationPin`
- `rust/kira_host/src/history.rs:76-101` — `chat.update_conversation`

**Root Cause**
- Host پس از ذخیرهٔ موفق عنوان یا Pin، Object به شکل `{conversation_id: ...}` برمی‌گرداند.
- هر دو Handler در UI پاسخ را با `updated !== true` مقایسه می‌کنند؛ در نتیجه پاسخ Object موفق نیز رد می‌شود.

**اثر**
- Rename و Pin در دیتابیس اعمال می‌شوند اما UI خطا نشان می‌دهد و state محلی را به‌روزرسانی نمی‌کند؛ ممکن است کاربر Retry کند و تصور کند عملیات ذخیره نشده است.

**اصلاح و پذیرش**
- UI باید قرارداد واقعی را بررسی کند: وجود `conversation_id` مطابق شناسهٔ درخواستی و در صورت نیاز فیلد موفقیت صریح.
- تست برای Rename و Pin: پاسخ Object موفق باید بدون خطا state محلی را به‌روزرسانی کند؛ پاسخ خطا نباید state را تغییر دهد.


### BUG-076 — کپی Transcript گفتگو در UI با قرارداد خروجی Host ناسازگار است
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از قرارداد IPC**

**مکان‌ها**
- `ui/src/chat/ChatWorkspace.jsx:1544-1573` — `shareConversation`
- `rust/kira_host/src/history.rs:102-125` — `chat.export_transcript`

**Root Cause**
- Host خروجی را به شکل `{conversation_id, message_count, total_messages, truncated, transcript}` برمی‌گرداند؛ متن کامل/محدودشده در فیلد `transcript` است.
- UI به‌جای مصرف `transcript`، وجود آرایهٔ `exported.messages` را الزامی می‌کند و سپس روی آن حلقه می‌زند.

**اثر**
- قابلیت «کپی متن گفتگو» همیشه خطا می‌دهد، حتی وقتی Host با موفقیت Transcript را Export کرده است.

**اصلاح و پذیرش**
- UI باید فیلد `transcript` را مستقیماً Copy کند و وضعیت `truncated` را نیز به کاربر اطلاع دهد؛ یا قرارداد IPC به‌صورت هماهنگ به آرایهٔ پیام‌ها تغییر کند.
- تست با Transcript کامل و truncated اضافه شود.


### BUG-082 — تست Character Theme به‌خاطر Regex بدون مرز عددی، Hue معتبر 155 را اشتباهاً رد می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی؛ CI failure مشاهده‌شده**

**مکان‌ها**
- `ui/test/character-theme.test.js:17-27` — تست `Ren and Mika retain distinct canonical accent palettes`
- `ui/packages/tokens/src/tokens.css` — مقدار معتبر `--kira-secondary: oklch(43% .09 155)` برای Ren

**Root Cause**
- عبارت `(?:25|55|205)` در Regex مربوط به `assert.doesNotMatch` مرز عددی ندارد؛ بنابراین مقدار Hue برابر `155` به‌خاطر زیررشتهٔ `55` Match می‌شود.
- این تست در CI روی Commit `4f664a2b01f03a5fbc2c7cb53febf1091eab3e3c` شکست خورده است؛ ۸۶ تست دیگر همان Job موفق بوده‌اند.
- در همان تست، Assertion مربوط به Accent Ren نیز دوبار تکرار شده است.

**اثر**
- UI checks با وجود Palette معتبر Ren شکست می‌خورد و Pipeline را قرمز می‌کند؛ این خطا False Positive تست است، نه اشکال در رنگ Runtime.

**اصلاح و پذیرش**
- Regex باید Hue را به‌صورت عدد کامل و با مرز مشخص بررسی کند یا مقدار معتبر مورد انتظار را دقیق Assert کند؛ Assertion تکراری حذف شود.
- تست Character Theme و کل UI test suite روی HEAD جاری سبز شوند.


### BUG-085 — Web Fetch پس از Deadline، Reader Thread را واقعاً متوقف نمی‌کند و Slow-Drip می‌تواند Threadها را انباشته کند
**شدت: Major | اولویت: P1 | وضعیت: IN_PROGRESS | اطمینان: بالا از مالکیت Reader و timeout semantics**

**مکان‌ها**
- `rust/kira_research/src/adapter_ureq.rs:64-101` — `ChannelBody::close`
- `rust/kira_research/src/adapter_ureq.rs:107-164` — Thread مستقل `response.into_reader()` و حلقهٔ blocking `read`
- `rust/kira_research/src/fetch.rs:354-400` — پایان Fetch بر اساس Total Deadline و فراخوانی `body.close()`

**Root Cause**
- `ChannelBody::close` فقط Receiver را Drop می‌کند؛ Worker مالک Response/Reader است و تنها بعد از برگشتن `read()` متوجه بسته‌شدن Channel می‌شود.
- `ureq::timeout_read` برای هر عملیات Read اعمال می‌شود، نه Deadline کلی Fetch. سرور Slow-Drip می‌تواند پیش از هر Read Timeout یک بایت بفرستد و Timeout را مرتب Reset کند.
- Fetcher پس از Deadline کلی برمی‌گردد، اما Reader Thread ممکن است در Read بعدی همچنان بلاک بماند؛ چون هیچ Cancellation/Absolute Deadline قابل‌اعمال به خود Reader وجود ندارد.

**اثر**
- درخواست‌های تحقیق لغوشده یا منقضی‌شده می‌توانند Threadهای detached و اتصال‌های شبکه را بعد از پایان Tool نگه دارند؛ تکرار درخواست به Hostهای Slow-Drip امکان انباشت Thread و مصرف منابع را می‌دهد.

**اصلاح و پذیرش**
- Lifecycle اتصال باید به BodyStream متصل باشد و `close` بتواند Read درحال‌انتظار را واقعاً Abort کند؛ صرف Drop کردن Receiver کافی نیست.
- Read Worker باید Deadline monotonic کلی را مستقل از Read Timeout رعایت کند و پس از Cancel/Deadline، اتصال و Thread را در Grace Period محدود جمع‌آوری کند.
- تست Integration با سرور واقعی Slow-Drip: Fetch در Total Deadline برگردد، Worker/Connection نیز در مهلت کوتاه و قطعی خاتمه یابد؛ تکرار چندباره نباید تعداد Threadهای زنده را افزایش دهد.


### BUG-086 — بستن MCP STDIO فقط Process اصلی را Kill می‌کند؛ Descendantهای دارای Pipe موروثی زنده می‌مانند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از مسیر Shutdown**

**مکان‌ها**
- `rust/kira_research/src/mcp/stdio.rs:58-117` — Spawn Child و Reader Threadهای stdout/stderr
- `rust/kira_research/src/mcp/stdio.rs:222-230` — `StdioClient::close`
- `rust/kira_research/src/mcp/stdio.rs:239-286` — حلقه‌های Read تا EOF

**Root Cause**
- `close()` فقط `self.child.kill()` و `wait()` را روی Process اصلی اجرا می‌کند؛ Process Tree/Job Object برای MCP Server ساخته نشده است.
- Reader Threadها روی stdout و stderr تا EOF می‌خوانند. خود کد نیز تصریح می‌کند که Grandchild ممکن است Pipeها را به ارث ببرد و Threadها را بلاک نگه دارد؛ در نتیجه Join انجام نمی‌شود و فقط JoinHandleها Drop می‌شوند.
- اگر MCP Server یک Process پس‌زمینه با handleهای موروثی ایجاد کرده باشد، Kill کردن والد نه آن Process را می‌بندد و نه EOF را تضمین می‌کند.

**اثر**
- Processهای فرزند MCP بعد از Disconnect/Shutdown می‌توانند باقی بمانند و Reader Threadهای detached نیز تا زمان بسته‌شدن Pipe زنده می‌مانند؛ تکرار اتصال/قطع می‌تواند منابع سیستم را انباشته کند.

**اصلاح و پذیرش**
- MCP child باید در Process Group/Windows Job Object با Kill-on-close اجرا شود و Shutdown تمام descendants را در Grace Deadline خاتمه دهد.
- پس از خاتمهٔ Process Tree، Readerها باید EOF بگیرند و Join شوند؛ صرف Drop کردن JoinHandle معیار پاک‌سازی نیست.
- تست Integration با MCP Server آزمایشی که Grandchild دارای stdout/stderr موروثی می‌سازد: پس از close هیچ descendant یا Reader Threadی باقی نماند.


### BUG-087 — DNS Resolution خارج از Deadline و Cancellation در SafeFetcher اجرا می‌شود
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از مسیر فراخوانی**

**مکان‌ها**
- `rust/kira_research/src/fetch.rs:277-296` — Deadline کل Fetch پیش از Resolve ساخته می‌شود، اما بعد از Resolve بررسی می‌شود.
- `rust/kira_research/src/resolver.rs:20-33, 54-89` — `SystemResolver::resolve` از `ToSocketAddrs` به‌صورت blocking استفاده می‌کند.
- `rust/kira_providers/src/common.rs:115-157` — `guarded_agent` نیز در هر ساخت Agent، برای Host غیر literal از `ToSocketAddrs` استفاده می‌کند؛ این DNS lookup هم Cancel/Deadline ندارد و پیش از شروع Stream انجام می‌شود.

**Root Cause**
- `SafeFetcher::fetch` قبل از `check_destination`، Cancel و Deadline را بررسی می‌کند؛ اما `check_destination` در همان Thread وارد `resolver.resolve` می‌شود.
- `SystemResolver` صراحتاً blocking و non-cancellable است و `ToSocketAddrs` هیچ Deadline یا Cancel Token دریافت نمی‌کند.
- تا پایان Resolve، Fetcher نمی‌تواند Deadline را دوباره بررسی کند؛ بنابراین Total Timeout چهل‌ثانیه‌ای و Cancel ممکن است عملاً نادیده گرفته شوند.

**اثر**
- DNS کند یا معیوب می‌تواند Tool/Chat را فراتر از Deadline نگه دارد؛ Cancel کاربر نیز تا بازگشت Resolver اثر نمی‌کند.
- در درخواست‌های هم‌زمان، Threadهای تحقیق می‌توانند به‌خاطر DNS معطل شوند و ظرفیت Workerها را مصرف کنند.

**اصلاح و پذیرش**
- Resolve باید از طریق Resolver قابل‌قطع/Deadline-aware یا Worker Pool محدود با مالکیت و Reaping انجام شود؛ صرف Spawn کردن Thread detached کافی نیست.
- Deadline کلی باید زمان DNS، Connect، Redirect و Body را پوشش دهد و Cancel در انتظار Resolve نیز به‌موقع به caller برگردد.
- تست Resolver مصنوعی مسدودشونده با ManualClock/Barrier: Cancel و Deadline باید در زمان محدود پاسخ دهند و Worker/Resolve باقی‌مانده بدون رشد نامحدود منابع مدیریت شود.


### BUG-089 — Voice File Transcription و Model Installation به Host Lifecycle متصل نیستند و بعد از Shutdown ادامه می‌یابند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: بالا از Wiring Handlerها**

**مکان‌ها**
- `rust/kira_host/src/device.rs:1327-1335, 1388-1422` — `InstallState` و Handlerهای نصب/لغو مدل
- `rust/kira_host/src/device.rs:1341-1384` — Worker مستقل `voice.transcribe_file`
- `rust/kira_host/src/model_install.rs:176-224` — Worker نصب مدل؛ JoinHandle در State نگهداری نمی‌شود.

**Root Cause**
- نصب مدل با Thread مستقل شروع می‌شود و تنها Cancel آن از طریق IPC فرمان `voice.cancel_model_install` است؛ هیچ Shutdown hook در Host/Runtime آن را Cancel نمی‌کند.
- File Transcription نیز Thread مستقل می‌سازد، اما نه Cancel Token دارد، نه Stop command و نه JoinHandle/registry تحت مالکیت Service.
- هر دو Worker با Cloneهای مستقل از State/Events کار می‌کنند؛ بسته‌شدن Dispatcher یا Drop شدن Host به‌تنهایی آن‌ها را متوقف نمی‌کند.

**اثر**
- بستن Kira هنگام دانلود مدل می‌تواند دانلود و نوشتن فایل‌های cache را بعد از خروج برنامه ادامه دهد.
- Transcription می‌تواند Process میزبان ASR و Reader Thread را بعد از Shutdown زنده نگه دارد؛ در نتیجه Processهای باقی‌مانده و مصرف CPU/Disk پس از بسته‌شدن برنامه محتمل است.

**اصلاح و پذیرش**
- هر دو Worker باید تحت یک VoiceTaskService/Host-owned task registry با Cancel-all و Drain محدود قرار گیرند؛ هیچ Thread detached بدون مالکیت باقی نماند.
- Shutdown باید پیش از بسته‌شدن Dispatcher، دانلود را Cancel کند، ASR child/process tree را خاتمه دهد و Readerها را در Grace Deadline جمع کند.
- برای File Transcription یک Cancel IPC صریح و تست Host shutdown اضافه شود؛ پس از Shutdown هیچ فایل/مدل جدیدی نوشته نشود و هیچ Child/Worker زنده نماند.


### BUG-093 — Settings Repository برای settings.json سقف اندازه ندارد و کل فایل را بدون Bound می‌خواند
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از مسیر Read**

**مکان‌ها**
- `rust/kira_host/src/settings_runtime.rs:167-175` — `JsonFileSettingsRepository::read_bytes`
- `rust/kira_host/src/settings_runtime.rs:369-415` — Load/Recovery مسیرهای مبتنی بر همان Read
- `rust/kira_app/src/character_profile_bootstrap.rs:76-94, 202-210` — چند Reader مستقل دیگر برای همان `settings.json`

**Root Cause**
- Repository با `fs::read` کل فایل را در حافظه می‌خواند و قبل از تخصیص حافظه، `metadata.len()` یا سقف مشخصی را بررسی نمی‌کند.
- مقدار `SETTINGS_BACKUP_MAX_BYTES` فقط در مسیر Backup اعمال می‌شود و محدودیتی برای فایل Live نیست.
- Bootstrap پروفایل نیز همان فایل را جداگانه و بدون سقف می‌خواند؛ بنابراین یک فایل خراب/بسیار بزرگ می‌تواند در چند مسیر startup دوباره تخصیص داده شود.

**اثر**
- settings.json بسیار بزرگ یا خراب می‌تواند Startup را کند کند یا مصرف حافظه را به‌شدت بالا ببرد؛ چند Reader موازی/متوالی فشار اضافی ایجاد می‌کنند.

**اصلاح و پذیرش**
- یک سقف صریح و سازگار با حداکثر دادهٔ معتبر Settings تعریف شود؛ پیش از Read با metadata و حین Read با محدودیت واقعی اعمال شود.
- تمام Readerها از یک API bounded مشترک استفاده کنند؛ فایل بزرگ باید با خطای قابل‌تشخیص fail-closed شود و هیچ Migration/Rewrite روی آن انجام نشود.
- تست فایل بزرگ‌تر از حد: حافظهٔ نامحدود تخصیص داده نشود، فایل Live حفظ شود و Startup خطای مشخص بدهد.


### BUG-094 — کلید Google/Gemini مسیر امن و قابل‌استفاده برای ورود مجدد ندارد
**شدت: Major | اولویت: P1 | وضعیت: IN PROGRESS | اطمینان: بالا از مسیرهای Production**

**مکان‌ها**
- `rust/kira_host/src/bootstrap.rs` — SecretLookup مسیر Gemini را با شناسهٔ `google` می‌خواند، اما مسیر Settings را به‌صورت `providers.{id}.api_key` می‌سازد.
- `rust/kira_host/src/provider_test.rs` — تست اتصال نیز فقط `providers.{id}.api_key` را می‌خواند.
- `rust/kira_app/settings_schema_v12.json` — فیلد حساس مستقل برای کلید Google/Gemini تعریف نشده است.
- `rust/kira_app/src/settings.rs` — `provider_api_key` برای نوشتن به وجود آبجکت `providers.{id}` وابسته است؛ شناسهٔ built-in `google` عضو رجیستری Providerهای سفارشی نیست.
- `rust/kira_app/src/credentials.rs` و `secret_migration.rs` — Target امن `kira:provider:google` موجود است، اما Settings field مستقل برای آن وجود ندارد.
- `ui/packages/settings/src/index.tsx` و `domain-panels.tsx` — فرم ورودی کلید فقط Tavily و Providerهای ثبت‌شدهٔ سفارشی را پوشش می‌دهد.
- `rust/kira_app/src/settings.rs` — Secret Backup/Restore فقط Tavily و مسیرهای `providers.*.api_key` را پیمایش می‌کند.

**Root Cause**
- Built-in Gemini از `GoogleKey` استفاده می‌کند و `ProviderSwitch` کلید Provider با شناسهٔ `google` را درخواست می‌کند.
- کد Host این شناسه را به `providers.google.api_key` تبدیل می‌کند؛ ولی `google` یک Provider سفارشی نیست و نباید به رجیستری سفارشی اضافه شود. مسیر reconcile نیز هر رکورد Settings بدون Provider متناظر در آن رجیستری را حذف می‌کند.
- پس از بازنشستگی عمدی DPAPI، مقدار قدیمی فقط برای حفظ داده باقی می‌ماند و نیازمند ورود مجدد است؛ اما UI مسیر مستقلی برای نوشتن همان Credential به Target موجود `kira:provider:google` ارائه نمی‌کند.
- بنابراین پیام «نیاز به ورود مجدد» برای Gemini می‌تواند ظاهر شود، ولی کاربر فرم قابل‌استفاده‌ای برای ثبت کلید جدید ندارد؛ مسیر فعلی Provider سفارشی نیز نمی‌تواند این شکاف را امن و پایدار حل کند.

**اثر**
- Gemini route و تولید پست‌های AIWU ممکن است به دلیل نداشتن Credential قابل‌خواندن شکست بخورند، حتی وقتی کاربر تصور می‌کند کلید قبلاً ذخیره شده است.
- اضافه‌کردن `providers.google` به‌عنوان workaround خطرناک است: آن شناسه را وارد جریان reconcile مربوط به Providerهای سفارشی می‌کند و ممکن است Credential built-in را به‌عنوان orphan حذف کند.

**اصلاح و پذیرش**
1. یک Setting حساس مستقل `google_api_key` در گروه Connections بسازید که به همان Target موجود `kira:provider:google` نگاشت شود؛ آن را به رجیستری Providerهای سفارشی اضافه نکنید.
2. Host chat lookup و `providers.test_connection` را برای `google` به این Setting نگاشت کنید؛ مسیر Providerهای سفارشی بدون تغییر باقی بماند.
3. Secret migration باید شناسهٔ Journal قدیمی `provider:google` را برای فیلد جدید هم بشناسد، مقدار قدیمی `providers.google.api_key` را حفظ کند و Tombstone حذف را حتی بدون metadata سفارشی قابل‌بازیابی کند.
4. Secret Backup/Restore و orphan reconciliation باید Credential built-in Google را با همان Target و بدون حذف اشتباهی پوشش دهند.
5. UI فارسی/انگلیسی باید ورودی Google/Gemini و تست اتصال را در Settings → Connections نمایش دهد؛ مقدار کلید نباید در Settings export، log یا WebView read snapshot ظاهر شود.
6. تست‌های Rust و UI باید ذخیره و read-back، عدم نیاز به `providers.google`، migration از DPAPI قدیمی، recovery از Tombstone، Backup/Restore، connection test، و عدم حذف Credential هنگام orphan reconciliation را پوشش دهند.
7. Windows Credential Manager همچنان تنها منبع حقیقت بماند؛ DPAPI قدیمی رمزگشایی نشود و هیچ fallback plaintext اضافه نشود.


**وضعیت پیاده‌سازی — GPT-6، ۱۴۰۵/۰۹/۲۶**
- Setting حساس مستقل `google_api_key` به Schema v12 و گروه Connections اضافه شد و به Target موجود `kira:provider:google` نگاشت شد؛ Google به فهرست Providerهای سفارشی افزوده نشد.
- مسیر SecretLookup چت و تست اتصال Provider برای شناسهٔ built-in `google` از فیلد جدید استفاده می‌کند.
- مهاجرت alias قدیمی `providers.google.api_key` و فیلد جدید را با Journal ID مشترک `provider:google` پوشش می‌دهد؛ وضعیت `needs_reentry` بدون رمزگشایی DPAPI از هر دو مسیر قابل‌خواندن است و Tombstone حذف قابل‌بازیابی باقی می‌ماند.
- Backup/Restore، جلوگیری از Duplicate Target، فهرست orphanها و reconcile برای Credential داخلی Google اصلاح شدند.
- رابط Settings ورودی امن فارسی/انگلیسی Google/Gemini و ردیف تست اتصال built-in را نشان می‌دهد. تست‌های Rust و UI برای این مسیر اضافه شده‌اند.
- مراجع تغییرکرده: `rust/kira_app/settings_schema_v12.json`, `rust/kira_app/src/credentials.rs`, `settings.rs`, `secret_migration.rs`, `rust/kira_host/src/settings_runtime.rs`, `bootstrap.rs`, `provider_test.rs`, `ui/packages/settings/src/index.tsx`, `provider-connection-test-panel.tsx`, `secret-isolation.test.js`, `docs/SETTINGS_SECRETS_ARCHITECTURE.md`.
- پاک‌سازی صریح Google نیز به‌روزرسانی شد: اگر فقط alias قدیمی `providers.google.api_key` مقدار DPAPI داشته باشد، دکمهٔ پاک‌سازی هر دو alias و فیلد جدید را زیر یک Tombstone بازنشستگی خالی می‌کند؛ تست Rust اضافه‌شده بررسی می‌کند Migration بعدی دوباره `needs_reentry` نسازد. خواندن Vault هم پیش از marker قدیمی `needs_reentry` انجام می‌شود تا Credential نوشته‌شده پیش از crash و Commit ناقص از دسترس خارج نشود.
- **راستی‌آزمایی اجرا نشده است:** طبق `AGENTS.md` اجرای Local Build/Test و اجرای GitHub Actions تا پایان Tracker ممنوع است. پذیرش Windows Credential Manager و تست اتصال واقعی همچنان باز است؛ BUG-094 تکمیل‌شده محسوب نمی‌شود.

### BUG-095 — Desktop Agent قابلیت عمومی ویندوز و نمایش Tool progress در Chat
**شدت: Major | اولویت: P1 | وضعیت: IMPLEMENTED / UNVERIFIED | اطمینان: بالا از wiring و سورس؛ اجرای Windows تأیید نشده**

**Wiring اصلی از ابتدا وصل بود؛ مشکل، فقدان capability و شکاف UI بود**
- `rust/kira_host/src/bootstrap.rs` — `WorkspaceTools`، `RuntimeDiagnosticsTools`، `DesktopTools` و `McpToolFactory` به یک `CompositeToolFactory` داده می‌شوند و همان Factory از طریق `ChatService::set_tools` به Chat متصل است.
- `rust/kira_host/src/chat.rs` — ابزارها در هر Turn باز می‌شوند؛ `ToolSpec`ها به Gemini می‌رسند و `run_tool_loop` نتیجهٔ function callها را اجرا می‌کند.
- `rust/kira_host/src/chat_tools.rs` — تمام مسیرهای built-in از همان Capability Authorizer و ExecutionBroker استفاده می‌کنند.
- `rust/kira_host/src/kode.rs` و `bootstrap.rs` — ApprovalBoard چت از قبل به `coding.approve` متصل بود؛ این مسیر قطع نبود. ایراد UI، swallow کردن خطا و نمایش‌ندادن Toolهای Chat معمولی بود.

**قابلیت‌های فعلی پس از اصلاح سورس**
- `rust/kira_desktop/src/capabilities.rs` — کاتالوگ از ۷ به ۱۲ قابلیت رسیده است: snapshot/click/key/drag/scroll/open_app/type به‌علاوهٔ `desktop.processes`، `desktop.windows`، `desktop.activate_window`، `desktop.close_window` و `desktop.close_process`.
- `rust/kira_desktop/src/controller.rs` — فهرست‌های Process و Window محدود به ۱۲۸ مورد هستند. هدف‌ها با شناسهٔ نسل‌دار برگردانده می‌شوند؛ بعد از مشاهدهٔ جدید، توکن قبلی نمی‌تواند به آیتم دیگری اشاره کند. عملیات بستن پس از موفقیت cache قبلی را باطل می‌کند.
- `rust/kira_desktop/src/backend.rs` — مدل Window به HWND، PID و creation time فرایند bind می‌شود تا reuse شدن PID/HWND باعث retarget نشود.
- `rust/kira_desktop/src/windows.rs` — Processها از Tool Help و فقط از interactive session فعلی فهرست می‌شوند؛ فقط PID، نام exe و creation time نگه داشته می‌شود، نه command line یا حافظه. Windowهای top-level با عنوان/visibility فهرست می‌شوند. قبل از Activate/Close، HWND/PID و creation time دوباره بررسی می‌شوند.
- Close از `WM_CLOSE` استفاده می‌کند، حداکثر ۵ ثانیه منتظر بسته‌شدن واقعی می‌ماند و فقط پس از تأیید ناپدیدشدن همان Window یا خروج همان Process موفقیت می‌دهد. هیچ `TerminateProcess`، `taskkill /F` یا PID دلخواهی از مدل اجرا نمی‌شود. Process بدون top-level window یا برنامه‌ای که به WM_CLOSE پاسخ ندهد، خطای قابل‌مشاهده می‌دهد؛ force-kill خودکار نداریم.
- در `rust/kira_desktop/src/capabilities.rs`، فهرست‌کردن Process/Window از نوع Read است؛ Activate از سیاست Control موجود پیروی می‌کند؛ Close Window و Close Process از نوع Elevated هستند و طبق `confirmation_reason` برای هر فراخوانی به تأیید صریح مالک نیاز دارند.
- `rust/kira_host/src/desktop.rs` ابزارهای جدید را به همان ToolFactory فعلی اضافه می‌کند؛ Runtime یا Event Bus جدیدی ساخته نشده است.

**Chat Tool progress اصلاح‌شده**
- `rust/kira_host/src/chat.rs` رویدادهای `tool_call/tool_result/tool_error/approval` را با Chat request id منتشر می‌کند.
- `ui/src/chat/tool-progress.js` و `ChatWorkspace.jsx` برای Chat عادی وضعیت ابزار را مستقل از Kode anchor نگه می‌دارند و در UI نشان می‌دهند؛ رویدادها با request id هم‌بسته می‌شوند.
- خطای `coding.approve` دیگر بی‌صدا بلعیده نمی‌شود. خطا به کاربر نشان داده می‌شود و همان Chat request از مسیر `chat.cancel_request` متوقف می‌شود.
- `ui/src/styles.css` نمایش progress را اضافه می‌کند؛ `ui/src/chat/tool-progress.test.js` تست‌های state helper را دارد.

**اثر باقیمانده / محدودیت**
- Kode همچنان فقط Child Processهایی را مدیریت می‌کند که خودش در Workspace اجرا کرده است؛ آن را با Process Manager دسکتاپ یکی نکردیم.
- Desktop Tools طبق wiring فعلی فقط برای Character `kira` و Backend ویندوز عرضه می‌شود.
- بستن Processهایی که هیچ top-level window قابل‌بستن ندارند، عمداً fail می‌شود؛ اجرای tray-only appها باید روی Windows واقعی بررسی شود. اگر برنامه به WM_CLOSE پاسخ ندهد یا Save dialog باز کند، بعد از deadline خطا می‌گیریم و Process را force-kill نمی‌کنیم.
- هنوز Build/Test واقعی Rust روی Windows و رفتار زندهٔ WM_CLOSE/WaitForSingleObject اجرا نشده است؛ بنابراین این Bug از نظر کدنویسی پیاده‌سازی شده ولی فعلاً قابل‌بستن نیست.

**پذیرش و verification باقی‌مانده**
1. اجرای `cargo test -p kira-desktop` و تست‌های مرتبط `kira-host` روی Windows؛ این تست‌ها در این مرحله اجرا نشده‌اند.
2. اجرای زندهٔ فهرست Process/Window و بررسی PID reuse، Activate، close یک Window، close یک Process، برنامهٔ بدون Window، Save prompt و timeout.
3. تأیید از UI که Chat عادی وضعیت Tool، انتظار Approval، success/error و لغو را نشان می‌دهد؛ تست‌های JS اضافه شده‌اند اما اجرا نشده‌اند.
4. تنها پس از این verification، وضعیت Bug به resolved و Tracker به completed تغییر کند.


### BUG-096 — Chat session compaction is registered outside the canonical IPC v1 contract
**Severity: Critical | Priority: P0 | Status: FIXED IN SOURCE / UNVERIFIED | Confidence: Confirmed from production startup log and current source**

**Affected paths**
- `rust/kira_host/src/chat.rs` — `ChatService::register` registers `chat.compact_session`.
- `ui/src/chat/ChatWorkspace.jsx` — `/compact` invokes `chat.compact_session` with `session_id`, `character_id` and `conversation_id`.
- `rust/kira_ipc/src/dispatch.rs` — `Dispatcher::register` rejects every handler absent from the canonical registry.
- `kira/ui_bridge/ui-bridge-v1.schema.json` — canonical command/event contract.
- `ui/src/bridge/contracts.ts` — generated TypeScript contract.

**Root cause**
The production Host registers `chat.compact_session`, but the canonical `x-kira-commands` omitted it. `Dispatcher::register` therefore returns the exact startup error `chat.compact_session is not in the v1 contract`; bootstrap fails before the desktop host can start. The same feature publishes `session_compaction_started`, `session_compacted` and `session_compaction_failed`, which were also absent from the canonical event list.

**Impact**
Kira desktop cannot start at all. This is not a user settings corruption issue and does not require deleting or resetting `settings.json`.

**Source repair**
- Added the bounded, closed payload contract for `chat.compact_session` with required `session_id`, `character_id` and `conversation_id`.
- Added the three emitted compaction events to the canonical v1 event list.
- Regenerated `ui/src/bridge/contracts.ts`.
- Added Rust schema regression coverage for command presence, event presence, valid payload, missing required scope and rejected extra fields.
- Added UI parity regression coverage for the command payload and event union.

**Acceptance**
1. `cargo test -p kira-ipc` passes, including the new contract regression.
2. `npm test -- --test-name-pattern=manual` (or the repository's equivalent focused Node test invocation) and `npm run contracts:check` pass from `ui/`.
3. Windows `cargo build -p kira-desktop -p kira-host` succeeds and Kira reaches the UI without the startup contract error.
4. A manual `/compact` request is accepted and emits the started + terminal compaction event.

**Verification:** NOT RUN. Per `AGENTS.md`, local builds/tests and GitHub Actions are prohibited until tracker completion. Windows startup and live compaction acceptance remain owner-side checks.


### BUG-097 — Runtime self-observation was still preselected by keyword matching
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


### BUG-098 — Windows Event Viewer query used an unsupported wevtutil format value
**Severity: High | Priority: P1 | Status: FIXED IN SOURCE / WINDOWS VERIFICATION PENDING | Confidence: Confirmed against Microsoft wevtutil documentation**

**Affected path**
- `rust/kira_host/src/external_diagnostics.rs`

**Root cause**
The Event Viewer reader passed `/f:RenderedText` to `wevtutil qe`. The documented `wevtutil qe /f` values are `XML` and `Text`; `RenderedText` is not a supported value for this command. As a result, a Windows Event Viewer read could fail even though the diagnostic tool was exposed correctly.

**Source repair**
- Changed the argument to `/f:Text`, which is supported by `wevtutil qe`.
- Kept the channel allowlist fixed to `Application` and `System`; no user/model-controlled command arguments were introduced.

**Verification still required**
- Run the Event Viewer tool on Windows and confirm both channels return structured results or explicit per-channel access failures.
- Confirm redaction, cancellation and bounded output on the target Windows installation.

### BUG-099 — Desktop application launcher does not discover installed apps through its model-facing tool
**Severity: Major | Priority: P1 | Status: UNIFIED TOOL + DETERMINISTIC CHAT DISPATCH IMPLEMENTED / UNVERIFIED — GPT-6, 2026-12-18 | Confidence: Confirmed from production source and owner reproduction**

**Affected paths**
- `rust/kira_desktop/src/controller.rs` — unified `Controller::open_app` performs discovery, exact/partial matching and launch; the legacy allowlist is fallback-only.
- `rust/kira_desktop/src/capabilities.rs` — the model receives one free-form `desktop.open_app(app)` capability with `Elevated` permission.
- `rust/kira_desktop/src/backend.rs` and `windows.rs` — trusted Start Menu discovery and shortcut-bound launch.
- `rust/kira_host/src/desktop.rs` — exposes one `desktop_open_app` tool and guides model use/verification.
- `rust/kira_capability/src/authorize.rs` and `rust/kira_harness_core/src/lib.rs` — ordinary Control currently does not require explicit approval when the session is untainted.

**Root cause**
The Desktop Agent had two disjoint model-facing paths: a fixed-list `desktop_open_app` and separate discovery/launch tools. The model repeatedly selected the legacy fixed-list tool and never initiated the newer discovery sequence, so it refused applications such as Steam. The tools existed in source but the model-facing contract encouraged the obsolete path.

**Impact**
Kira cannot independently use the user's installed Windows applications. A user asking for an application by its ordinary name receives an allowlist refusal instead of discovery, a scoped approval request and a verified launch attempt. The current Control policy also means ordinary desktop mutations can proceed without an explicit owner confirmation.

**Required repair**
1. Add bounded, read-only Windows application discovery from trusted OS sources. The first implementation scans user and all-users Start Menu shortcuts; extend it with validated registered-app sources so apps without shortcuts are covered. Do not expose arbitrary command lines, arguments, environment, registry data or file contents to the model.
2. Present one model-facing `desktop_open_app(app)` operation. Internally resolve the ordinary app name against bounded trusted discovery results, prefer an exact match, reject ambiguity, and revalidate the resolved target inside the Windows backend. Never pass model/user text to a shell or command line.
3. Keep discovery read-only. Treat launching an application as an externally visible OS side effect and require an explicit, per-action owner approval with a clear app identity before launch. Denial, timeout and missing approval must fail closed. Do not silently lower permission or reuse a broad session grant.
4. Wire the unified operation into the existing DesktopTools → Authorizer → ExecutionBroker → Chat tool loop. The model sees only `desktop_open_app`; discovery and target resolution stay internal. After approval and launch, verify via fresh process/window observations.
5. Add deterministic fake-backend tests for bounded results, opaque/stale IDs, ambiguity, approval/denial and launch verification; add Windows-specific tests for Start Menu and registered-app discovery, shortcut target validation, cancellation and launch. Keep the existing fixed fast-path phrases separate; do not hardcode individual applications.
6. End-to-end acceptance: with no app name or tool instruction in system prompts, a natural request to open an installed app such as Steam causes Kira to discover it, ask explicit approval naming the resolved app, launch only after approval, and verify the resulting process/window. Unknown or ambiguous apps must be reported accurately without guessing.

**Security boundary**
No arbitrary shell/PowerShell/cmd execution, no model-supplied executable path or arguments, no elevation, no automatic force-kill, and no launch before explicit approval. Preserve existing kill switch, cancellation, bounded enumeration and current-session boundaries.

**Source implementation — GPT-6, 2026-12-18**
- Added `desktop.discover_apps` with optional natural-language name query. Windows scans user and all-users Start Menu folders, bounded to 4,096 entries and depth 6; the model receives at most 128 sanitized names and generation-scoped opaque IDs. Query filtering happens before the 128-result cap, so a named app is not lost behind alphabetical truncation.
- Duplicate display names are preserved as separate targets so Kira can ask the user to disambiguate. The model never receives executable paths or shortcut locators.
- Added the model-facing discovery and launch operations, then unified them behind a single `desktop_open_app(app)` tool after reproducing the model's repeated selection of the legacy allowlist tool. The unified Controller now discovers internally, prefers exact display-name matches, rejects ambiguous matches, and invokes only the trusted backend launcher. The Windows backend re-canonicalizes the shortcut and verifies it remains inside a trusted Start Menu root before calling `ShellExecuteW`. No shell command, PowerShell, arbitrary executable path, or model-controlled arguments are used.
- Every desktop mutation is `Elevated`, including click/type/key/drag/scroll/window activation and the unified app launcher. The existing Authorizer/ExecutionBroker/Chat approval flow obtains explicit owner approval before discovery/launch; the approval summary includes the requested app name. The separate discovery/launch capabilities are no longer exposed to the model.
- Added Desktop fake-backend coverage for query filtering, duplicate names, opaque/stale IDs, mismatched names and kill-switch behavior; added Host tests for approval prompt identity, approval and denial, plus model guidance requiring discovery → disambiguation → approval → launch → fresh process/window verification.
- Changed: `rust/kira_desktop/{Cargo.toml,src/backend.rs,src/controller.rs,src/windows.rs,src/fake.rs,src/capabilities.rs,tests/desktop.rs}`, `rust/kira_host/src/desktop.rs`.
- **UNVERIFIED:** no Rust build or tests were run under the repository's GitHub-only policy; Windows-only ShellExecute/shortcut discovery and real approval UI have not been executed. Host tests now exercise the single `desktop_open_app(app)` call for approval and denial, but have not been run.
- Follow-up from Windows owner reproduction, GPT-6, 2026-12-18: the chat approval callback was reached, but Tauri rejected `plugin:dialog|confirm` because `ui/src-tauri/capabilities/main-window.json` granted `dialog:allow-open` and `dialog:allow-save` but omitted `dialog:allow-confirm`. Added only `dialog:allow-confirm` to the `main` window capability. The `companion` window permissions are unchanged; no shell/process permissions were added. Changed: `ui/src-tauri/capabilities/main-window.json`. Commit: `614cb51`. **UNVERIFIED:** no Tauri build or Windows approval/Steam launch test executed under AGENTS.md; owner must rebuild and verify that the prompt is shown, denial blocks launch, and approval proceeds to fresh process/window verification.
- Follow-up from owner reproduction, GPT-6, 2026-12-18: a second request such as “try again” could be answered by Gemini without any current-turn tool call; the model then invented an ACL explanation from prior conversation instead of retrying. The local fast-path table only covered a few fixed app names and did not resolve a retry against the immediately preceding user launch request. Added bounded single-step app-name parsing (including Persian “استیم رو باز کن” and English “open Steam”), plus history-aware retry that repeats only the immediately preceding user app-launch request. Chat filters the parsed action against the active ToolPort, so non-Kira characters cannot gain Desktop access. Desktop system guidance now requires current-turn tool evidence before claiming an attempt or attributing an ACL failure. The explicit Elevated owner-approval path remains mandatory. Changed: `rust/kira_chat/src/fastpath.rs`, `rust/kira_host/src/chat.rs`, `rust/kira_host/src/desktop.rs`. Commits: `3426cbe`, `fcaa506`, `ad370b9`, `d5e5d7d`, `f7e009e`.
- The owner also reported the approval popup looked like a warning even though approval correctly allowed Steam to open. The current DesktopTools path also offers a second, optional `STANDING_ACCESS_PROMPT` after an approved action; this is not the launch approval, but a separate request to suppress future per-action prompts for all mouse/keyboard desktop actions until Kira restarts or the kill switch is tripped. It must stay visually distinct and require its own affirmative Boolean result. Updated the native dialog adapter so ordinary per-action approval uses `kind: "info"`, while messages identifying `Standing access:` / `دسترسی دائمی:` retain `kind: "warning"`. Added native-platform tests for the normal approval's info style and the standing-access warning plus explicit denial. This does not auto-approve either prompt. Changed: `ui/src/platform/native-platform.js`, `ui/src/platform/native-platform.test.js`. Commits: `e8827cc`, `63567ad`, `60097ab`.
- **UNVERIFIED:** the new fast-path/history regressions, Tauri build and Windows runtime have not been run under AGENTS.md. Owner must confirm one prompt per attempt, denial prevents launch, approval opens Steam, and the returned message reflects only the actual tool result.

**Remaining coverage gap**
- The current discovery source is Start Menu `.lnk` only. Microsoft Store/UWP apps, portable executables, and registered applications without a Start Menu shortcut are not yet guaranteed to appear. Add and verify additional trusted registration sources before calling the “any installed app” acceptance complete.
- Windows acceptance still required: discover Steam by query on the target machine; verify the owner prompt says `Steam`; deny and confirm no launch; approve and verify Steam appears in fresh process/window observations; repeat with duplicate names and stale target IDs.

### BUG-100 — Chat UI hides safe provider diagnostics for `bad_request`
**Severity: Medium | Priority: P2 | Status: SOURCE FIX IMPLEMENTED / UNVERIFIED — GPT-6, 2026-12-18 | Confidence: Confirmed by source inspection**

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

**Verification**
- **UNVERIFIED:** no UI tests, typecheck or build were executed; `AGENTS.md` prohibits local execution and GitHub Actions before the tracker is finished. The next owner-side reproduction must capture the correlated `request_failed.detail` / request trace to identify the underlying provider rejection. This UI change improves diagnostics only; it does not claim to repair the provider request.

**Required repair and acceptance**
1. Add a clear Persian/English explanation for `bad_request`.
2. Surface only a strictly allowlisted diagnostic token of the form `HTTP <status>[, <API_STATUS>][, <REASON>]` for any request error, independent of whether its code has a friendly translation.
3. Never display raw response bodies, URLs, keys, prompts or unvalidated provider text as diagnostics.
4. Add UI unit tests proving that `HTTP 400, INVALID_ARGUMENT` is shown for `bad_request`, non-HTTP/free-text details are not leaked, and existing known error messages remain intact.
5. After the UI fix, capture the correlated `request_failed` payload / request trace from the user's next reproduction to diagnose the underlying provider rejection. Do not claim the provider request itself is fixed by this UI-only repair.


### BUG-101 — Gemini SSE stream can be accepted as a completed answer without a terminal finish reason
**Severity: Major | Priority: P1 | Status: SOURCE FIX IMPLEMENTED / UNVERIFIED — GPT-6, 2026-12-18 | Confidence: Confirmed by source path; correlation to the supplied 22:06 conversation still requires its request trace**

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
- **UNVERIFIED:** Rust tests/build and Windows runtime verification have not been executed. The available container has no Rust toolchain or repository checkout; the owner-side Windows updater is still required.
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
- **UNVERIFIED:** no Rust build/tests or Windows runtime test executed. The supplied 22:06 transcript has no request ID, so its exact provider terminal reason is not yet known.
- This is distinct from BUG-031, which concerns Tauri stream-event channel delivery/polling; do not modify the other agent's claimed BUG-031 work.


### BUG-102 — Gemini rejects Kira chat turns because function schemas contain unsupported JSON Schema keywords
**Severity: Major | Priority: P1 | Status: SCHEMA FIX EXPANDED / UNVERIFIED — GPT-6, 2026-12-18 | Confidence: High (production wiring and documented schema contract confirmed; exact request correlation remains pending)**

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
- **UNVERIFIED:** Rust tests/build and Windows runtime tests were not executed; `AGENTS.md` prohibits agent-side builds/tests and GitHub Actions until the tracker is finished. The user's exact 400 still requires request-ID correlation and owner-side runtime acceptance; schema-union handling is a source-level correction, not proof that no other invalid request field exists.

**Acceptance**
1. Gemini receives only supported `FunctionDeclaration.parameters` schema fields for all built-in and MCP tools.
2. A plain-text question succeeds with the complete Kira tool surface advertised.
3. An app-launch request reaches `desktop_open_app` and the existing owner-approval flow.
4. Kode still rejects empty and oversized tasks at execution time.
5. All seven Rust schema regression tests pass on the owner-side Windows build.

### BUG-103 — Host test fixtures were stale after the Google multi-key migration and the production News route change
**Severity: Medium | Priority: P1 | Status: SOURCE FIXES APPLIED — WINDOWS CI VERIFICATION PENDING — GPT-6, 2026-12-19 | Confidence: High**

**Affected paths**
- `rust/kira_host/src/providers.rs` — `route_limits_tests::google_key_uses_one_lookup_and_has_no_environment_fallback`.
- `rust/kira_host/tests/news.rs` — Host News integration fixtures.
- `rust/kira_host/src/bootstrap.rs` — production policy/provider selection contract (read-only for this repair).
- `.github/workflows/windows-desktop.yml` — focused News and full product Rust test gates.

**Root causes**
1. The unit test still initialized the retired `GoogleKey { secret: ... }` shape and called `lease()`, although production now stores `keys: GoogleKeysLookup` and implements `leases()`.
2. Host News integration tests mocked Ollama at `cfg.ollama_url`, but production Host planner now allowlists Google for the surface role. The fake Ollama server was never called, so the refresh waited for the bounded polling deadline and published no post.
3. The replacement fake Gemini fixture initially inherited `local_only`, correctly blocking its cloud route. The fixture now opts into `cloud_permitted` explicitly; production defaults and routing policy remain unchanged.

**Source repairs — GPT-6, 2026-12-19**
- Replaced the stale Google key unit fixture with a zero-argument `GoogleKeysLookup`, asserted `leases()` returns `NotConfigured`, and retained the exactly-once lookup assertion.
- Replaced the Ollama mock in both Host News integration tests with a local Gemini GenerateContent SSE fixture.
- Injected `MemoryCredentialVault` with a test-only Google keyset marker and key slot; no real credentials or external Google network access are used.
- Set `HostConfig.network_policy = Some("cloud_permitted")` only in that test fixture. The production route selector still fails closed by default.
- Added the missing `std::sync::Arc` import for the fixture's shared memory vault.

**Verification history**
- Windows run `50472225409` at `3c34fd1` exposed the stale `GoogleKey.secret/lease()` compile error (E0560/E0599).
- After the first fixture repair, Windows run `50474212439` progressed past Host test compilation but its old News fixture failed after 21.22s because no model-backed post was produced.
- Windows run `50474685873` uses the Gemini SSE fixture but predates the explicit `cloud_permitted` test override; it is an intermediate revision and is not final acceptance.
- Latest News fixture fix commit: `570b4079293a20a4a4ffc34af59b5d21dc3100af` (includes Arc import). Windows run `50475952273` at `10b592c` passed focused News/Host tests and the Windows Desktop step; full Rust testing then stopped on a stale generation-ID assertion in `kira_desktop/tests/desktop.rs`. That assertion was corrected in commit `e4e012d516e84269b8b63b11f499d544308d6834`; rerun `50476672090` is in progress.

**Acceptance**
1. GoogleKey test fixture now uses the production multi-key API — source change complete, CI pending.
2. `leases()` returns `NotConfigured` and the lookup counter remains exactly one — source assertion present, CI pending.
3. Focused News tests prove the production Google/Gemini route with no external calls — source fixture complete, CI pending.
4. Full `cargo test -p kira-host` and the aggregate Windows product test/install workflow pass — pending.

### BUG-104 — Controller bypasses UIA activation and focus-checked typing
**Severity: High | Priority: P1 | Status: CONFIRMED BY WINDOWS CI TEST FAILURES — GPT-6, 2026-12-19 | Confidence: Confirmed by test failures and source inspection**

**Affected paths**
- `rust/kira_desktop/src/controller.rs` — `Controller::click_target` and `Controller::type_target`.
- `rust/kira_desktop/src/backend.rs` — `DesktopBackend::activate` and `DesktopBackend::type_text_in` contracts.
- `rust/kira_desktop/src/fake.rs` — fake implementations enforcing pattern activation and foreground-window checks.
- `rust/kira_desktop/tests/activate.rs` — OPT-055 regression coverage.

**Root cause**
`click_target` revalidates the element but then calls `backend.click(x, y)` directly, bypassing the UIA `activate(window, expected)` operation. This skips Invoke/Toggle pattern activation and its final live-target verification. `type_target` also uses a raw `backend.click` followed by `backend.type_text(text)`, rather than the window-bound `type_text_in(window, text)` contract, so typing is not stopped by the backend when foreground focus changes.

**Impact**
A button/checkbox that exposes Invoke/Toggle is clicked through the pointer instead of the intended UIA pattern. A control that changed after the snapshot may still receive a pointer click. Typing may continue after focus leaves the intended window. This breaks the safeguards and behavior covered by OPT-055 and can direct input to the wrong UI context.

**Acceptance**
1. For a freshly revalidated target, call `activate(window, expected)` under the guarded input path. On `Invoked` or `Toggled`, return the corresponding result without moving the pointer. Only `NoPattern` may fall back to pointer click.
2. Treat any activation error as final; never retry an uncertain activation using a pointer click.
3. Use `type_text_in(window, text)` for window-bound typing and stop immediately when the foreground window changes. Ensure the Windows implementation enforces the same contract per character.
4. Run `cargo test --manifest-path rust/Cargo.toml --locked -p kira-desktop --test activate -- --test-threads=1`; all 8 OPT-055 regressions must pass.
5. Run the complete `cargo test --manifest-path rust/Cargo.toml --locked -p kira-desktop` and the Windows product workflow.

**Evidence**
- Windows Actions run `50419095792`, commit `b10602b`: `cargo check -p kira-desktop -p kira-host` passed; the desktop crate test run failed in `tests/activate.rs` with 5 failures and 3 passes. Failures: pattern invoke, toggle, stale-target refusal, uncertain activation non-retry, and focus-change typing.
- Current `controller.rs` source directly calls `backend.click` in `click_target` and uses `backend.type_text` in `type_target`, while `backend.rs` defines separate `activate` and `type_text_in` hooks.
- The failure is unrelated to OPT-072 pointer trajectory; no repair has been applied in this session.

### BUG-105 — Desktop launcher does not normalize executable aliases such as `mspaint`
**Severity: Medium | Priority: P2 | Status: CONFIRMED SOURCE-CONTRACT GAP — GPT-6, 2026-12-19 | Confidence: High (current launcher matching/fallback and Paint mapping inspected; the supplied chat shows the model giving the executable alias as its next instruction)**

**Affected paths**
- `rust/kira_desktop/src/controller.rs` — `Controller::open_app`, trusted display-name discovery and `OPEN_APPS` fallback.
- `rust/kira_desktop/src/windows.rs` — legacy `paint` → `mspaint.exe` mapping.
- `rust/kira_host/src/desktop.rs` — `desktop_open_app` description and Chat system guidance.

**Root cause**
- The model-facing launcher expects an installed application's ordinary display name and searches trusted discovery results using exact/substring matching against `AppLaunchTarget.display_name`.
- The legacy fallback allowlist contains `paint`, not `mspaint`; the Windows backend maps only the internal legacy token `paint` to `mspaint.exe`.
- Consequently, passing the executable alias `mspaint` is not normalized to the trusted display name/token `Paint`. If discovery exposes the app as `Paint` or `Microsoft Paint`, substring matching against `mspaint` does not resolve it, and the legacy fallback also rejects it.
- In the supplied conversation, after the first `desktop_open_app("Paint")` response returned “no trusted installed application matched that name”, Kira told the owner to retry using `mspaint`, which is an internal executable name rather than the model-facing display-name contract. The transcript ends before the retry result, so no claim is made that the second invocation actually ran.

**Impact**
A common Windows app request can fail due to a naming mismatch, and the assistant can compound the failure by coaching the owner to use an alias the public tool does not accept. It must not solve this by passing executable names or model text directly to a shell.

**Required repair**
1. Normalize a small, explicit set of safe aliases (at minimum `mspaint` → Paint, `notepad.exe` → Notepad, `calc.exe` → Calculator) to ordinary display-name queries before trusted discovery; keep the alias table separate from executable launch paths.
2. Keep the model-facing contract in ordinary app display names. Update the Host guidance so it never tells the user to retry with an internal executable name.
3. Preserve trusted discovery, ambiguity refusal, explicit Elevated owner approval, canonical shortcut validation and post-launch process/window verification. Never execute an alias as a shell command or arbitrary path.
4. Add deterministic tests for alias normalization, exact/partial display-name matching, ambiguity and unknown aliases; add Windows acceptance for Paint opened by both “Paint” and “mspaint”, with fresh process/window evidence after approval.

**Evidence**
- Current `new-main` `controller.rs`: `OPEN_APPS` contains `"paint"`; `open_app` uses lowercase exact/substring matching against discovered display names and falls back only when `OPEN_APPS` contains the entire requested token.
- Current `new-main` `windows.rs`: the fixed launcher maps `"paint"` to `"mspaint.exe"`; it does not expose `"mspaint"` as a public alias.
- Owner-provided conversation dated 2026-12-19: Kira reported no trusted installed application match for Paint, then advised retrying with `mspaint`. The final retry outcome was not included.
- **UNVERIFIED:** no Windows runtime reproduction or automated tests for the alias gap were run in this session.

### BUG-106 — UI JavaScript typecheck rejected mood keyword regex patterns
**Severity: Medium | Priority: P2 | Status: FIXED AND VERIFIED — GPT-6, 2026-12-19 | Confidence: High**

**Affected paths**
- `ui/src/chat/mood-wave.js` — `KEYWORDS` and `resolveId`.
- `ui/src/chat/mood-wave.test.js` — English/Persian fallback regressions.
- `ui/scripts/typecheck-js.mjs` — existing strict-new-error gate; unchanged.

**Root cause**
`KEYWORDS` was an unannotated array of nested arrays. Under `checkJs`, the destructured `pattern` inferred as `string | RegExp`, so `pattern.test(key)` failed typecheck.

**Repair**
- Added the explicit JSDoc type `ReadonlyArray<readonly [RegExp, string]>`. No typecheck gate was weakened and no file was added to `KNOWN_DEBT`.
- Added fallback coverage for all eight English keyword families and Persian equivalents; existing mappings remain unchanged.

**Verification**
- Initial failing run: UI Checks `50473729310` at `67a1524` reproduced the exact `TS2339` error.
- Final green run: UI Checks `50474370854` at `1685c940fcb5460b4cd48785da7de5db60736b83`.
- Bridge contract generation check passed.
- TypeScript and JavaScript typecheck passed.
- UI tests: **188 passed, 0 failed**.
- Production Vite build passed.
- Run: https://github.com/alizesta/Kira/actions/runs/50474370854

**Acceptance:** all four items met. This issue is closed.
