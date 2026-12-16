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

این بخش وضعیت تغییرات بعد از ثبت یافته‌های بالا را نشان می‌دهد. IMPLEMENTED به معنی تأیید نهایی نیست؛ تا اجرای تست‌های مرتبط و Build، مورد بسته‌شده محسوب نمی‌شود.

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
- در پیاده‌سازی فعلی `RuntimeDiagnosticsAdapter::execute` پارامتر Cancellation با نام `_cancel` عمداً نادیده گرفته می‌شود؛ به‌ویژه `kira.diagnostics.health` و خواندن فایل‌های تشخیصی پس از Cancel هم می‌توانند ادامه پیدا کنند.
- آخرین Windows CI در commit زمان ثبت این تسک، در تست قدیمی `a_user_added_local_route_serves_the_turn_through_the_openai_driver` از `bootstrap.rs` شکست خورده و با `0xc0000005 (STATUS_ACCESS_VIOLATION)` خاتمه یافته است؛ پیش از نسبت‌دادن آن به این تغییرات، علت مستقل آن بررسی شود.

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

**پیشرفت پیاده‌سازی — 2026-12-17**
- `ObservationPlan` اکنون در `ToolContext::new` فقط یک‌بار ساخته می‌شود؛ Intentهای فارسی/انگلیسی با مرزبندی واژه و نشانه‌گذاری نرمال‌شده به منابع محدود نگاشت می‌شوند. Chat عادی، Capabilityهای Diagnostics را باز نمی‌کند.
- `RuntimeDiagnosticsTools::open` فقط Capabilityهای انتخاب‌شده را در اختیار همان مسیر Authorizer/ExecutionBroker می‌گذارد؛ Preflight و Tool Call بعدی نتیجهٔ همسان را از Cache همان Turn می‌گیرند.
- خروجی به Evidence Batch نسخه‌دار با Envelopeهای `source/observed_at/status/payload/error/coverage` تبدیل شده است. وضعیت‌های available، partial، unavailable، permission_denied، cancelled، timed_out و failed تفکیک می‌شوند.
- `RuntimeDiagnosticsAdapter` دیگر Cancellation را نادیده نمی‌گیرد؛ `DiagnosticsHandle::check_health_cancellable` بین Probeها و حین انتظار، لغو را می‌بیند و Worker فعال را به‌زور یا با ایجاد Worker موازی جایگزین نمی‌کند.
- `startup-error.log` ثابت Tauri از طریق Handle محافظت‌شدهٔ `data_dir::open_diagnostics_file` به Host متصل شده؛ هیچ مسیر دلخواهی از مدل پذیرفته نمی‌شود. خواندن به ۱۶ KiB محدود و پیش از Context با Redactor مشترک Capability پاک‌سازی می‌شود.
- تست‌های Regression برای Intent عمومی/False Positive، فارسی/انگلیسی، Envelopeهای جزئی/ناموجود/لغوشده/Timeout، Cache، Startup Log، Redaction و سقف اندازه اضافه شده‌اند.
- **باز مانده:** اجرای `cargo fmt`، تست‌های Rust و Integration ویندوز، اندازه‌گیری سربار Preflight، Root-Cause تست قدیمی `0xc0000005` و تست عملی روی نصب Windows. این محیط Checkout قابل Build ندارد و طبق `AGENTS.md` اجرای GitHub Actions تا پایان تسک‌های ترکر ممنوع است؛ بنابراین هیچ تستی سبز اعلام نشده است.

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

### BUG-053 — تنظیم Failover در Settings به Route Planner وصل نشده است
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی**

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

### BUG-057 — Race در Barge-in می‌تواند Audio قدیمی را پس از تغییر Turn Epoch پخش کند
**شدت: Critical | اولویت: P0 | وضعیت: TODO | اطمینان: قطعی از مسیر داده**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: بالا**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: بالا**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: بالا**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از Wiring فعلی**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: بالا**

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
**شدت: Critical | اولویت: P0 | وضعیت: TODO | اطمینان: قطعی**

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
**شدت: Critical | اولویت: P0 | وضعیت: TODO | اطمینان: قطعی از مسیرهای فعلی**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از منطق Broker**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از الگوریتم**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از ترتیب هم‌زمانی**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از مسیر خطا**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از تراکنش چندمرحله‌ای**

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
**شدت: Critical | اولویت: P0 | وضعیت: TODO | اطمینان: قطعی از ترتیب اجرا**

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
**شدت: Critical | اولویت: P0 | وضعیت: TODO | اطمینان: بالا از Wiring فعلی**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از قرارداد IPC**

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

### BUG-077 — News Fetch فقط Read Timeout دارد و پاسخ قطره‌ای می‌تواند Refresh را برای مدت نامحدود نگه دارد
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از semantics timeout**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از مسیر موفق Capture**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از شرط‌های Handler**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از نبود Guard پس از await**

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
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از مسیر state update پس از await**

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

### BUG-083 — vision.set_budget دو تنظیم مرتبط را در دو Commit مستقل ذخیره می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از Handler**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از Handler**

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

### BUG-085 — Web Fetch پس از Deadline، Reader Thread را واقعاً متوقف نمی‌کند و Slow-Drip می‌تواند Threadها را انباشته کند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: بالا از مالکیت Reader و timeout semantics**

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

### BUG-088 — دانلود مدل ASR فقط Idle Read Timeout دارد؛ Total Deadline ندارد و Cancel حین Read تا ۱۸۰ ثانیه معطل می‌ماند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از حلقهٔ دانلود**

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

### BUG-090 — شکست emotion.activate_character بعد از character.set_active، UI و تنظیم ذخیره‌شده را از هم جدا می‌کند
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: بالا از ترتیب دو Command**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از Effect/Loader**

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
**شدت: Moderate | اولویت: P2 | وضعیت: TODO | اطمینان: قطعی از Handler UI**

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

### BUG-094 — Provider SSE Cancellation تا پایان Blocking Read اثر نمی‌کند
**شدت: Major | اولویت: P1 | وضعیت: TODO | اطمینان: قطعی از حلقهٔ Stream**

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
