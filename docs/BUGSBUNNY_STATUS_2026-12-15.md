# وضعیت رفع باگ‌های Bugsbunny.md — 2026-12-15

مبنا: HEAD شاخه `new-main` در زمان بررسی (`4df728c`). کار بدون Clone و بدون اجرای `cargo`/تست انجام شد (اتصال GitHub به سشن لینک نبود)؛ هیچ‌کدام از تغییرات Build یا تست نشده‌اند و باید در CI/محلی اجرا شوند.

## اصلاح‌شده در این سشن (Commit روی new-main)

| باگ | فایل | تغییر |
|---|---|---|
| BUG-017 | `rust/kira_host/src/memory_observer.rs` | `ObservingStore::replace_turn` اکنون به Store زیرین Delegate می‌کند (تراکنش اتمیک حفظ می‌شود) و پیام جایگزین را Observe می‌کند؛ تست اضافه شد. |
| BUG-015 | `rust/emotional_engine/src/journaled_store.rs` | با نبود فایل اصلی، `load_checkpoint` از جدیدترین Backup معتبر Restore می‌کند؛ `has_database` هم Backup را حساب می‌کند؛ تست اضافه شد. |
| BUG-016 | `rust/emotional_engine/src/journaled_store.rs` | شکست اعتبارسنجی/Backup بعد از Commit دیگر `Err` برنمی‌گرداند (فقط هشدار)؛ اگر Backup وجود نداشته باشد در Save بعدی دوباره تلاش می‌شود. |

## قبلاً در HEAD اصلاح شده بود (بدون تغییر از طرف من)

- BUG-001: `identity.rs` اکنون از `CharacterSessionCoordinator` برای create/delete استفاده می‌کند.
- BUG-014: `.git` در `SENSITIVE_DIRS` است و `resolve` آن را مسدود می‌کند؛ تست‌ها موجودند.

## متعلق به تسک‌های SEC-* (سشن/کار دیگر؛ دست نخورد)

BUG-004، 005، 006، 007، 008، 009 (Settings/Secret/Backup/Lock) با کمیت‌های SEC-002/005/009/016/024 هم‌پوشانی دارند. پس از اتمام SEC-*، دوباره با HEAD تطبیق داده شوند.

## باقی‌مانده (نیازمند Checkout و Build)

- BUG-002 (Forget All + Backup)، BUG-003 (MCP env Secret)، BUG-018 (پاک‌سازی Memory هنگام Rewind)
- BUG-019 (Backfill در Host/UI)، BUG-020 (ساعت محلی؛ نیازمند `Win32_System_Time` یا وابستگی زمانی)
- BUG-021 (سقف Stream)، BUG-022 (Terminal Event در TTS)، BUG-023 (Tombstone ASR)، BUG-025 (Export Transcript)
