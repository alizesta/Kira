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

این گزارش بر اساس سورس شاخه new-main در Commit مشخص‌شده تهیه شده است. تست‌های Rust، تست‌های UI، Build ویندوز، اجرای واقعی MCP و آزمون DPAPI در این محیط اجرا نشده‌اند. بنابراین هیچ‌یک از موارد به‌عنوان «رفع‌شده» یا «تأییدشده با تست Runtime» علامت نخورده است. پیش از هر تغییر کد، باید HEAD شاخه دوباره بررسی شود تا اصلاحات جدیدی که بعد از Commit مبنا وارد شده‌اند ناخواسته دوباره گزارش یا بازنویسی نشوند.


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
