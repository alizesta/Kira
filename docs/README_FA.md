# مستندات Kira

`PROJECT_TRACKER.md` تنها صف کارهای فعال است. `Bugsbunny.md` دفتر باگ‌های حل‌نشده و `LOCAL_TESTER.md` فقط چک‌لیست پذیرش Windows توسط مالک است.

## از اینجا شروع کنید

- [مرجع معماری](ARCHITECTURE_REFERENCE.md) — لایه‌های Production، مالکیت سرویس‌ها و قواعد اتصال.
- [معماری Chat](CHAT_ARCHITECTURE_REFERENCE.md) — چرخهٔ درخواست، Streaming، Scope گفتگو، ابزارهای تصویر و رویداد نهایی.
- [مرجع Runtime](RUNTIME_REFERENCE.md) — Voice/Gemini Live، Emotion داخلی، Vision/Eye، Desktop و Diagnostics.
- [مرجع UI](UI_REFERENCE.md) — Workspace رابط، Navigation، تعامل Chat و قواعد طراحی/دسترس‌پذیری.
- [هوشمندی Kira](CHARACTER_INTELLIGENCE_REFERENCE.md) — هویت واحد Kira، Memory، Emotion داخلی و Self-Inspection فقط‌خواندنی.
- [راهنمای عملیات](OPERATIONS_GUIDE.md) — نصب، تنظیمات و راهبری Windows.
- [Settings و Secrets](SETTINGS_SECRETS_ARCHITECTURE.md) — مالکیت تنظیمات، Credential و Migration.
- [Provider و Route Manager](ROUTE_MANAGER_GUIDE.md) — کاتالوگ Provider، قابلیت مدل و انتخاب Route.
- [یکپارچه‌سازی MCP](MCP_AGENTS.md) — پیکربندی ابزارهای خارجی و قواعد ایمنی.
- [Shared Skills](SHARED_SKILLS.md) — مهارت‌های ابزار قابل استفادهٔ مجدد.
- [تاریخچهٔ مهاجرت پلتفرم](PLATFORM_MIGRATION_HISTORY.md) — تصمیم‌های تاریخی مهاجرت.
- [تاریخچهٔ راستی‌آزمایی مهندسی](ENGINEERING_VERIFICATION_HISTORY.md) — شواهد تست‌های تاریخ‌دار.
- [فضای کاری Rust](../rust/README.md) — Crateها و فرمان‌های بررسی.
- [معماری عصبی](KIRA_NEURAL_ARCHITECTURE.html) — نمای تعاملی اتصال بخش‌های شناختی و Runtime کیرا.

## قواعد نگه‌داری مستندات

۱. پیش از ساخت فایل جدید، مرجع معتبر موجود را به‌روزرسانی کنید.  
۲. برای هر قرارداد فقط یک توضیح مرجع نگه دارید و به‌جای کپی‌کردن، لینک بدهید.  
۳. گزارش تاریخی را فقط وقتی نگه دارید که برای تصمیم یا شواهد هنوز لازم باشد؛ تاریخچه وضعیت زنده نیست.  
۴. تست اجرا‌نشده را موفق اعلام نکنید.  
۵. قابلیت‌های بازنشسته مانند رابط چندشخصیتی، Kode/Kira Code، Workspace کدنویسی، شخصیت متحرک، اجرای انیمیشن/رقص/ایموت و نور/Orb شناور را به‌عنوان قابلیت فعلی مستند نکنید.  
۶. کار باز در Tracker، باگ حل‌نشده در Bugsbunny و تست مالک در Local Tester ثبت می‌شود.
