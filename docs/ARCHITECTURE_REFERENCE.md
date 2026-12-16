# Kira Architecture Reference

This is the concise entry point for the current architecture. It records only the production boundaries and the rules needed to reason about changes. Dated design proposals and implementation histories are not repeated here.

## Current production shape

`React UI (ui/) → Tauri 2 host (ui/src-tauri/) → Rust Host (rust/kira_host/) → Application Runtime (rust/kira_app/) → domain services and adapters`

- **UI:** React/TypeScript presentation, navigation, localization and feature clients.
- **Desktop host:** Tauri window lifecycle, WebView2, native integration and packaging.
- **Rust Host:** production composition root, IPC dispatch, concrete OS/storage adapters, provider/device services and event delivery.
- **Application Runtime:** use cases, lifecycle coordination, typed ports, settings and domain orchestration.
- **Domain crates:** chat, providers, voice, memory, emotion, news, coding, research and harness capabilities.
- **Shared contracts:** `kira/ui_bridge/ui-bridge-v1.schema.json` is the versioned UI/Core command-event contract; generated TypeScript is `ui/src/bridge/contracts.ts`.

The production desktop package is `ui/src-tauri/Cargo.toml` (`kira-desktop`). The single production UI workspace is `ui/`. Qt/WebShell and the former Python application runtime are not the production entry point.

## Request and lifecycle boundaries

The normal request path is:

`React feature client → typed bridge → Tauri command → Host dispatcher → application use case/domain port → owning adapter or store → typed response`.

- The Application Runtime owns application lifecycle. Domain crates must not create another runtime, duplicate scheduler or parallel store.
- Host owns concrete platform and persistence adapters. UI must use the versioned bridge, not Rust internals.
- Each domain owns its state and persistence contract. Chat transcripts, Memory, Emotion and Settings are intentionally separate ownership boundaries.
- A source file, commit or test definition is not proof that a runtime or test passed. Verification status belongs in the active root tracker.

## Known implementation constraints

The reviewed source snapshot (2026-12-15) identified these constraints; check the active tracker and source before treating any item as still open:

- Tauri Host dispatch was synchronous and event forwarding used polling (BUG-030/031).
- Research product registration and network-policy ownership needed reconciliation (BUG-028).
- Concrete SQLite/telemetry utilities remained in the shared core crate (BUG-029/042).
- Windows credential migration and owner-machine data acceptance had separate verification gates.

These are dated observations, not a live bug list.

## Authoritative references

- [Platform and system architecture](PLATFORM_ARCHITECTURE_REFERENCE.md) — platform decisions, lifecycle and ownership.
- [Chat architecture](CHAT_ARCHITECTURE_REFERENCE.md) — request lifecycle, persistence, streaming and conversation contracts.
- [Runtime reference](RUNTIME_REFERENCE.md) — voice, emotion, vision and tool execution.
- [KSE engineering reference](KSE_ENGINEERING_REFERENCE.md) — controlled self-maintenance architecture and safety.
- [Rust workspace](../rust/README.md) — crate boundaries and Rust-specific contracts.
- [UI reference](UI_REFERENCE.md) — UI structure and performance constraints.
- [Operations guide](OPERATIONS_GUIDE.md) — installation, configuration and runtime operation.

## مرجع معماری Kira

این فایل نقطهٔ ورود فشرده به معماری فعلی است و فقط مرزهای Production و قواعد ضروری برای تغییرات را نگه می‌دارد. پیشنهادهای تاریخ‌دار و تاریخچهٔ پیاده‌سازی در اینجا تکرار نمی‌شوند.

### ساختار فعلی Production

`React UI (ui/) → Tauri 2 (ui/src-tauri/) → Rust Host (rust/kira_host/) → Application Runtime (rust/kira_app/) → سرویس‌ها و Adapterهای دامنه`

- **UI:** نمایش React/TypeScript، ناوبری، بومی‌سازی و Client قابلیت‌ها.
- **Desktop Host:** چرخهٔ پنجره، WebView2، یکپارچگی Native و بسته‌بندی.
- **Rust Host:** نقطهٔ ترکیب Production، Dispatch مربوط به IPC، Adapterهای سیستم‌عامل و ذخیره‌سازی، سرویس‌های Provider و Device و تحویل Event.
- **Application Runtime:** Use Caseها، هماهنگی Lifecycle، Portهای تایپ‌شده، تنظیمات و هماهنگی دامنه‌ها.
- **Crateهای دامنه:** Chat، Provider، Voice، Memory، Emotion، News، Coding، Research و Harness.
- **قرارداد مشترک UI/Core:** فایل `kira/ui_bridge/ui-bridge-v1.schema.json` مرجع نسخه‌دار Command/Event است و TypeScript تولیدشده در `ui/src/bridge/contracts.ts` قرار دارد.

بستهٔ Production در `ui/src-tauri/Cargo.toml` تعریف شده و UI از Workspace واحد `ui/` ساخته می‌شود. Qt/WebShell و Runtime قدیمی Python نقطهٔ ورود Production نیستند.

### مرز درخواست و چرخهٔ عمر

`React → Bridge تایپ‌شده → فرمان Tauri → Host Dispatcher → Use Case/Port دامنه → Adapter یا Store مالک → پاسخ تایپ‌شده`

- مالک Lifecycle برنامه، Application Runtime است؛ Crateهای دامنه نباید Runtime، Scheduler یا Store موازی بسازند.
- Host مالک Adapterهای Concrete سیستم‌عامل و Persistence است. UI فقط از Bridge نسخه‌دار استفاده می‌کند.
- هر دامنه مالک وضعیت و قرارداد ذخیره‌سازی خودش است؛ Chat، Memory، Emotion و Settings عمداً مرزهای جدا دارند.
- وجود کد یا تست به معنی اجرای موفق نیست؛ وضعیت تأیید فقط در ترکر فعال ثبت می‌شود.

### محدودیت‌های ثبت‌شده

بازبینی ۱۵ دسامبر ۲۰۲۶ موارد زیر را ثبت کرده بود؛ برای وضعیت فعلی باید کد و ترکر بررسی شوند:

- Dispatch همگام Host و Polling رویدادها (BUG-030/031).
- ثبت محصول Research و مالکیت سیاست شبکه (BUG-028).
- وجود بخشی از SQLite/Telemetry در Crate مشترک Core (BUG-029/042).
- مهاجرت Credential ویندوز و پذیرش داده روی دستگاه مالک.

این موارد snapshot تاریخ‌دار هستند، نه فهرست زندهٔ باگ‌ها.

### مراجع اصلی

- [معماری پلتفرم و سیستم](PLATFORM_ARCHITECTURE_REFERENCE.md)
- [معماری Chat](CHAT_ARCHITECTURE_REFERENCE.md)
- [مرجع Runtime](RUNTIME_REFERENCE.md)
- [مرجع مهندسی KSE](KSE_ENGINEERING_REFERENCE.md)
- [فضای کاری Rust](../rust/README.md)
- [مرجع UI](UI_REFERENCE.md)
- [راهنمای عملیات](OPERATIONS_GUIDE.md)
