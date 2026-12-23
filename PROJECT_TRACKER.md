> پیش از هر تغییر، [AGENTS.md](AGENTS.md) را بخوانید.

# Kira — Active Tracker

این فایل تنها صف کارهای فعال است. فقط کارهای واقعاً باز، در حال انجام یا تأییدنشده را نگه دارید. کارهای تکمیل‌شده، تکراری، منسوخ و Deferred را از صف حذف کنید؛ آرشیو موازی نسازید.

**آخرین بازبینی مستندات:** 2026-12-23  
**شاخه:** `new-main`  
**HEAD هنگام بازبینی:** `ece45cdb18b387454bf0fa1fac20d2e370146d6f`  
**مبنای مستندات قبلی:** `e3b6b0ace40c1ac1ac733f65eec973190c51a089`

## تغییرات کد از آخرین بازبینی مستندات

- Chat: صف پیام، توقف قابل‌اتکا، میانبرهای سراسری و نمایش پیشرفت/تأیید ابزارها اضافه یا تکمیل شده‌اند.
- چرخهٔ درخواست Chat اکنون برای پایان موفق، شکست و لغو رویداد نهایی دارد؛ UI باید فقط بر اساس رویداد نهایی وضعیت busy/activity را آزاد کند.
- مسیر Vision به Chat توسعه یافته: فریم‌های Eye با Tool قابل‌خواندن‌اند، استفادهٔ مجدد از تصویر به Conversation محدود است و ارسال تصویر به Provider بر اساس قابلیت Vision مسیر انتخاب‌شده انجام می‌شود.
- مسیرهای Capture صریح، privacy gate و جلوگیری از استفادهٔ مجدد از فریم نامعتبر تقویت شده‌اند.
- UI به چیدمان جمع‌وجورتر و پالت smoky-lilac/neon تغییر کرده است.
- این تغییرات در سورس دیده می‌شوند؛ برای HEAD فعلی نتیجهٔ کامل CI یا پذیرش نصب‌شدهٔ Windows از این بازبینی اثبات نشده است. وضعیت سبز CI را حدس نزنید.

## وضعیت‌ها

`[ ]` باز · `[~]` در حال انجام · `[a]` پیاده‌سازی/بررسی ایجنت تمام، پذیرش مالک یا مدرک نهایی باقی · `[x]` تکمیل و تست مرتبط واقعاً اجرا شده

## P0 — محصول و پایداری

- [~] **OPT-095 — یکپارچه‌سازی دامنهٔ محصول Kira.** Ren/Mika و دارایی‌های نمایشی‌شان را از محصول فعال خارج کنید؛ Kira Code/Kode، IDE، Workspace قابل‌نوشتن و اجزای غیرضروری Harness را حذف کنید؛ مدل زنده/متحرک، Live2D/VRM، مدل 2D/3D، رقص، حرکت، ایموت، Mood Card و نور/هاله/Orb شناور را حذف کنید. فقط یک هویت Kira باقی بماند. Memory و Emotion داخلی، Chat، Voice، Vision، Desktop و Self-Awareness فقط‌خواندنی حفظ شوند. داده‌ها و گفتگوهای قدیمی حذف نشوند. پرترهٔ ثابت Kira در صورت نیاز مجاز است؛ هیچ انیمیشنی مجاز نیست. وضعیت کد و importها، ثبت سرویس‌ها، UI registry و بستهٔ Windows باید بررسی شوند.
- [~] **BUG-044 — Self-Observation و چرخهٔ عمر Host/Bootstrap.** لغو، cache، worker join، shutdown و شواهد latency باید قابل‌اتکا باشند. پذیرش نهایی سخت‌افزار صوتی و اجرای نصب‌شدهٔ Windows باقی است؛ جزئیات در [Bugsbunny](Bugsbunny.md).
- [ ] **OPT-040 — بازبینی مستقل معماری.** ارزیابی مستقل ده بُعد معماری، ثبت شواهد و ریسک‌های باز؛ خودارزیابی مجری برای تأیید نهایی کافی نیست.

## P1 — Chat، Desktop و Vision

- [a] **OPT-093 — Computer-use loop.** مسیر Look → Act → Look با Gemini Computer Use؛ پذیرش واقعی Windows و صحت نتیجهٔ عمل باقی است.
- [a] **OPT-094 — یکپارچگی Desktop input و cancellation.** یک InputLease مشترک برای Chat/Live/desktop_task، لغو ابزار با نشست مالک و مالکیت واحد privacy rules؛ پذیرش concurrency/cancellation روی Windows باقی است.
- [a] **OPT-087 — اولویت ابزار ساختاریافته.** ترتیب انتخاب: ابزار deterministic، سپس UIA نام‌دار، سپس مختصات پیکسلی به‌عنوان آخرین راه؛ پذیرش عملی در Chat/Live باقی است.
- [ ] **OPT-055/056/057/061/072 — کنترل اشاره‌گر و Fast Path.** کلیک بدون جابه‌جایی Pointer در صورت امکان UIA، محافظ takeover، Fast Path دوزبانه و مسیر Pointer محدود/قابل‌لغو را به‌عنوان یک مجموعه نگه دارید؛ تست تعاملی و بنچمارک Windows باقی است.
- [ ] **OPT-062/084/066/067/073 — انتخاب فریم و Grounding دسکتاپ.** Frame selection رویدادمحور، DPI/monitor transform، اتصال مختصات به فریم/پنجرهٔ تازه و بررسی اثر پس از عمل را در یک Workstream نگه دارید؛ از ساخت Runtime یا Event Bus موازی خودداری کنید.
- [ ] **BUG-109/110/111/119 — مسیر Eye و تصویر در Chat.** مجوز Eye، ترتیب readiness، تشخیص وضعیت واقعی stream، قرارداد attachment، استفادهٔ امن از فریم قبلی در همان Conversation و مسیریابی فقط به Provider دارای Vision باید end-to-end تأیید شوند؛ جزئیات در [Bugsbunny](Bugsbunny.md).

## P1 — Providers، Memory و امنیت

- [~] **OPT-090/091/092 — Model catalogue و routing.** اتصال ProjectCatalog به Gateway، فیلتر capability/eligibility، اولویت کلید/مدل، cooldown و fallback قطعی؛ Check All باید صریح و بدون polling باشد. هیچ مدل یا Free-tier بودن را بدون شواهد زنده تأییدشده فرض نکنید.
- [ ] **OPT-068 — Keys UI و بازیابی تنظیمات Provider.** سطح مدیریت کلیدها باید ساده، امن و مبتنی بر قراردادهای typed باقی بماند؛ وضعیت ذخیره‌شده و خطاهای واقعی روی Windows تأیید شوند.
- [a] **OPT-085 — پیوستگی Memory در گفتگوهای Kira.** بازیابی Memory در Chat جدید و نشست Gemini Live جدید، correction/provenance و جداسازی Memory از transcript تأیید شود. هیچ تست یا قابلیت Ren/Mika به این دامنه برنگردد.
- [ ] **OPT-086 — سطح ریسک ابزارها و دادهٔ غیرقابل‌اعتماد.** ابزارها بر اساس read-only/reversible/irreversible طبقه‌بندی شوند؛ ورودی/خروجی خارجی tainted بماند و عملیات حساس approval صریح بخواهد.
- [a] **BUG-094 — Credential Vault و Google key slots.** مهاجرت، چند Slot، failover و Backup/Restore روی پروفایل واقعی Windows تأیید شوند.

## P2 — Voice و رفتار Chat

- [a] **OPT-059 — Gemini Live warm-start.** p50/p95 قبل و بعد روی Windows واقعی با شرایط یکسان اندازه‌گیری شود؛ consent و لغو startup نیز بررسی شوند.
- [a] **OPT-060 — کیفیت ASR فارسی/انگلیسی.** مکث، resume، نویز ثابت، early cutoff و عدم اجرای Tool توسط draft روی Windows واقعی اندازه‌گیری شوند.
- [ ] **OPT-053 — بنچمارک Fast Path.** p50/p95/p99 فرمان‌های محلی در برابر round-trip مدل، با ثبت شکست/لغو و شرایط یکسان، اندازه‌گیری شود.
- [a] **BUG-096 — پذیرش UI برای Chat compaction.** busy state، پایان موفق/شکست و ماندگاری checkpoint پس از restart روی Windows بررسی شود.
- [a] **BUG-112 — Updater graceful shutdown.** رفتار Close to Tray، انتظار خروج، رد/تأیید Force Close و لغو امن Update روی نصب واقعی Windows تأیید شود.

## قواعد بستن

- فقط پس از اجرای تست مرتبط، ثبت commit و نتیجهٔ واقعی، مورد را `[x]` کنید و از صف فعال حذف کنید.
- مواردی که فقط پذیرش Windows مالک را می‌خواهند باید در [LOCAL_TESTER.md](LOCAL_TESTER.md) چک‌لیست داشته باشند و در منبع اصلی با جملهٔ handoff مشخص شوند.
- باگ‌های محصول در [Bugsbunny.md](Bugsbunny.md) نگه‌داری می‌شوند؛ این Tracker شرح تکراری باگ‌ها را نگه نمی‌دارد.
- CI برای هر ایجنت حداکثر یک بار در روز UTC است؛ نبود نتیجه به معنی Pass نیست.
