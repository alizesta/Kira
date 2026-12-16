# وضعیت رفع باگ‌های Bugsbunny.md — 2026-12-15

بررسی‌شده با HEAD شاخه `new-main` در زمان کار. Build/تست روی Linux (cargo) برای Crateهای تغییرکرده اجرا شد؛ Target ویندوز در سندباکس در دسترس نبود.

## اصلاح‌شده توسط این سشن (هر مورد Commit جدا + تست)

| باگ | تغییر |
|---|---|
| BUG-015 | `journaled_store.rs`: با نبود فایل اصلی Emotion از Backup معتبر Restore می‌شود. |
| BUG-016 | `journaled_store.rs`: شکست Backup/اعتبارسنجی بعد از Commit دیگر Save را ناموفق گزارش نمی‌کند. |
| BUG-017 | `memory_observer.rs`: `ObservingStore::replace_turn` به Store اتمیک Delegate می‌کند. |
| BUG-018 | `MemoryStore::invalidate_message_sources` + `MemoryHandle::invalidate_messages` + `ChatStore::rewind_message_ids`؛ Edit/Regenerate فکت‌های مختص پیام‌های حذف‌شده را پاک می‌کند. |
| BUG-021 | `Frame::Chunk` فقط `received` می‌فرستد (نه کل متن)؛ بافر پاسخ سقف 4 MiB دارد. |
| BUG-022 | TTS: Terminal Event هرگز Drop نمی‌شود؛ `submit` در صف پر Backpressure می‌دهد. |
| BUG-023 | ASR: در سقف 64 لغو فقط قدیمی‌ترین Epoch فراموش می‌شود. |
| BUG-024 | News: Redirect نسبی با `Url::join` Resolve می‌شود. |
| BUG-025 | `chat.export_transcript` سقف 8 MiB دارد و `truncated` گزارش می‌کند. |

## قبلاً/هم‌زمان در HEAD اصلاح شده (تأییدشده با کد)

BUG-001، 002 (Pending-Forget Marker)، 003 (env فقط نام متغیر)، 004، 005، 007، 008، 009 (SEC-*)، 010، 012، 014، 019 (`memory.backfill_history`)، 020 (ساعت محلی)، 030.

## باقی‌مانده

- **BUG-006 (بخشی):** `device.rs` (Gemini Live) هنوز `bytes.to_vec()` را به `String` تبدیل می‌کند. با بازنویسی در حال انجام API سکرت (`with_secret_for_provider`/`read_secret_for_provider`) هم‌پوشانی دارد؛ بعد از پایدارشدن آن انجام شود.
- **BUG-011:** کلید Tavily مصرف‌کننده ندارد (تصمیم محصول: Adapter یا حذف فیلد).
- **BUG-013 و BUG-026..043:** مستندات و Refactor معماری؛ در این دور انتخاب نشده بودند.
- **هشدار:** در لحظه بررسی، HEAD روی Linux کامپایل نمی‌شد (`device.rs`، `bootstrap.rs`، `provider_test.rs`، `settings_runtime.rs`: تغییر نوع بازگشتی API سکرت).

## به‌روزرسانی دور دوم

| باگ | وضعیت |
|---|---|
| BUG-006 | اصلاح شد: `copy_usable_secret` در `device.rs` یک کپی از بایت‌های قرضی می‌گیرد و مقدار ردشده را Zeroize می‌کند (تست دارد). |
| BUG-011 | UI فیلد Tavily را غیرفعال کرده و Inventory همین را ثبت کرده؛ حذف کامل نیاز به تصمیم محصول دارد. |
| BUG-013 | Inventory با UI فعلی همگام است (بررسی شد). |
| BUG-026 | لینک‌های خراب `../rust/PROJECT_TRACKER.md` در docs به `../PROJECT_TRACKER.md` اصلاح شد؛ بازنویسی As-Built انجام نشد. |
| BUG-027/028 | با ADR-005 (Option A) در `rust/Cargo.toml` حل‌شده؛ kira-host وابستگی KSE ندارد. |
| BUG-029 | بخشی: SQLite و `SqliteError` از `kira-core` به crate جدید `kira-sqlite` منتقل شد و قواعد dependency به‌روز شد. باقی: انتقال JSONL file sink از Telemetry، بررسی منبع (`std::fs`/Win32) در dependency checker. |
| BUG-031 | Forwarder با Condvar بیدار می‌شود؛ متریک Lag (`Host::event_lag_count` و Telemetry) اضافه شد. باقی: Channel اختصاصی Tauri برای Stream (نیازمند UI/Tauri و تست Windows). |
| BUG-045 | اصلاح شد: `ui/src/chat/local-id.js` + تست. |
| BUG-046 | اصلاح شد: تست‌های `kira-chat` کامپایل و سبز شدند (تست سقف بافر کهنه بود) و `kira-chat` به CI اضافه شد. |
| BUG-051 | اصلاح شد؛ تست قطعی با hook بعد از `queues.submit` اضافه شد (`bug_051_job_is_findable_...`). |
| BUG-032..043 | فقط بخشی از BUG-042 انجام شد: redaction تله‌متری به `telemetry/redact.rs` منتقل شد (بدون تغییر رفتار). بقیه انجام نشد. |
| BUG-048 | اصلاح شد (`1b0b5ba`): Busy درخواست نصب مستقل از Busy ذخیره تنظیمات؛ لغو موفق (`cancelled: true`) خطا نمایش داده نمی‌شود (`voice-install-events.js` + تست). |
| BUG-049 | اصلاح شد (`f699975`): `request-guard.js`؛ پاسخ دیررس Memories/AIWU پس از تعویض شخصیت رد می‌شود و Load اولیه Memories تا تعیین شخصیت فعال به تعویق می‌افتد (تست deferred-promise). |
| BUG-050 | اصلاح شد (`4a04606`): متن پنل MCP از وضعیت واقعی Runtime ساخته می‌شود (`mcp-state.js` + تست). |
| BUG-052 | اصلاح شد (`6994caf`): `synthetic_call_id()` شناسه یکتا در کل پروسه برای Gemini/Ollama/ToolAcc؛ شناسه واقعی Provider حفظ می‌شود. |
| BUG-055 | اصلاح شد (`cf64c5d`): `timestamps.js` زمان بدون Zone در SQLite را UTC تفسیر می‌کند (تست در سه TZ). |
| BUG-056 | اصلاح شد (`bc6e51e`): Limit در IPC و Store به 1..=2000 Clamp می‌شود (تست با `usize::MAX`). |
| BUG-075/076 | اصلاح شد (`b48e8ee`): Rename/Pin ack شیء Host را می‌پذیرد؛ کپی Transcript از فیلد `transcript` و گزارش `truncated` (`conversation-contract.js` + تست). |
| BUG-082 | قبلاً در HEAD اصلاح شده بود (تست `character-theme` سبز). |
| BUG-093 | اصلاح شد (`6d32961`): `read_settings_file_bounded` (سقف 8 MiB، Fail-closed) برای Repository و Bootstrap پروفایل. |
| تست قدیمی | `domain_parity.rs:410` (`5ac2274`): Event از SEC-018 به بعد `generation` دارد نه `revision`؛ تست به‌روز شد. |
| باقی‌مانده | BUG-053/054/057..059، 077..081، 083..092، 094 و ادامه (SQLite/Telemetry adapters در BUG-029، Channel اختصاصی BUG-031، Hook قطعی BUG-051، BUG-032..043) در این دور انجام نشد. |
| غیر مربوط | `collect.rs:172` E0382 اصلاح شد؛ `cargo test -p kira-news` هنوز 9 تست lib ناموفق دارد و تست `service` به‌خاطر امضای `generate` کامپایل نمی‌شود (کار سشن دیگر). |

## دور سوم (Claude 4، 2026-12-16)

| باگ | وضعیت |
|---|---|
| BUG-080/081 | اصلاح شد (`696c14a`): `message-load-guard.js` پاسخ دیررس بارگذاری اولیه و «قدیمی‌تر» را رد می‌کند (تست دارد). |
| BUG-092 | اصلاح شد (`5143ea9`): `news-refresh.js` شناسه Character ابتدای عملیات را برای هر دو IPC نگه می‌دارد. |
| BUG-091 | اصلاح شد (`984021e`): `latest-load.js` برای پنل News/Skills/Brain در Settings. |
| BUG-090 | اصلاح شد (`e2f94b7`): UI پس از Commit موفق `character.set_active` عوض می‌شود؛ خطای Emotion خطای ثانویه است. |
| BUG-083/084 | اصلاح شد (`439afc1`): `set_budget` با یک `set_many`؛ `SettingsHandle::append_unique_string` اتمیک (تست هم‌زمانی). |
| BUG-053 | اصلاح شد (`4d45113`): Planner هر نوبت `manual_route_id` و `failover_enabled` را می‌خواند (تست Plan). |
| BUG-054 | اصلاح شد (`2fd3284`): `clean_url` با `url::Url`؛ userinfo/query/fragment و HTTP غیر-loopback رد می‌شود. |
| BUG-057 | اصلاح شد (`9e6eab2`): `submit_for_epoch` و رد Bufferهای Epoch دیگر در `next_sample` (تست). |
| BUG-058 | اصلاح شد (`d3455a9`): QueueFull پایان گفتار را Defer و Retry می‌کند (تست Helperها؛ تست با Sherpa واقعی ندارد). |
| BUG-059 | اصلاح شد: Reset ورودی Resampler/Framer هنگام تغییر Epoch؛ اعتبارسنجی Epoch هر Capture Frame انجام نشد. |
| باقی‌مانده | BUG-077..079، 085..089، 094 (بررسی نشد)؛ BUG-032..043 عمداً رد شد. |
| غیر مربوط | تست `bootstrap::a_user_added_local_route_serves_the_turn_through_the_openai_driver` روی HEAD قبل از تغییرات نیز ناموفق است؛ `cargo check` تایپ UI به‌خاطر نبود `react` در Sandbox خطای TS7026 می‌دهد. |

## دور چهارم (Claude 5، 2026-12-16)

| باگ | وضعیت |
|---|---|
| BUG-077 | اصلاح شد: `fetch_conditional` بدنه را chunked می‌خواند و Deadline کل را بین Chunkها اعمال می‌کند (تست Slow-Drip). |
| BUG-078 | اصلاح شد: `finish()` رزرو و Decision را آزاد می‌کند؛ پاک‌سازی سقف 4096 فقط فریم‌های صف/در-حال-پردازش را نگه می‌دارد؛ `sent` برای Rate Limit می‌ماند (تست 6000 Capture). |
| BUG-079 | اصلاح شد: `select_devices` Session در حال Opening را هم می‌بندد (`voice_session_in_progress`؛ تست واحد، نه Integration با Worker مسدود). |
| BUG-085 | بخشی: Worker بدنه با `closed` و Deadline مطلق پس از اولین بازگشت Read متوقف می‌شود؛ Abort فوری Socket بلاک‌شده ممکن نیست (ureq) و باقی است. |
| BUG-087 | اصلاح شد برای `SafeFetcher`: `resolve_bounded` با Thread محدود (حداکثر 8) و Deadline/Cancel. DNS در `guarded_agent` (kira_providers) هنوز بدون Deadline است. |
| BUG-088 | اصلاح شد: Deadline هر فایل (2h) و کل نصب (3h)، Read با Slice 500ms و Cancel حین Read دیده می‌شود، `.part` پاک می‌شود (تست). |
| BUG-094 | اصلاح شد: `for_each_line` Read را در Thread کمکی انجام می‌دهد و Cancel فوری است؛ Thread پس از بازگشت Read می‌میرد (تست). |
| BUG-086/089 | انجام نشد: نیاز به Job Object/Process Group (Win32) و Task Registry مرتبط با Shutdown؛ Refactor بزرگ. |

| BUG-086/089/085 (دور Claude 6) | 086: kill گروه پردازش + join خوانندگان (Windows: taskkill /T، تست‌نشده). 089: `VoiceTaskRegistry` با cancel/drain در `Host::close` و فرمان `voice.cancel_file_transcription`. 085: ددلاین DNS در `guarded_agent`. |
