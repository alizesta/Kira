# معماری هارنس یکپارچهٔ کیرا

**وضعیت:** معماری هدف برای پیاده‌سازی؛ این سند ادعا نمی‌کند که هارنس نهایی همین حالا در کد پیاده شده است.  
**مخزن:** `alizesta/Kira` · **شاخهٔ مبنا:** `new-main`  
**سابقهٔ اجرای Harness:** [آرشیو ترکر Harness](HARNESS_IMPLEMENTATION_TRACKER_ARCHIVE_2026-12-08.md)  
**معماری هدف فعلی محصول:** [هستهٔ Rust، رابط Web یکپارچه و Tauri](PLATFORM_REBUILD_ARCHITECTURE.md)  
**ترکر قبلی KSE:** [آرشیو کامل نسخهٔ ۴ دسامبر ۲۰۲۶](KSE_TRACKER_ARCHIVE_2026-12-04.md)

## ۱. تصمیم معماری

کیرا باید **یک هارنس، یک حلقهٔ اجرای اصلی، یک درگاه ابزار، یک مرجع تصمیم مجوزدهی، یک مالک وضعیت اجرای کار و یک چرخهٔ اجرای/بازیابی واحد** داشته باشد.

قرار نیست LangGraph، OpenAI Agents SDK، PydanticAI یا فریم‌ورک دیگری کنار سیستم فعلی نصب کنیم. این کار یک Runtime دوم، مدل وضعیت دوم، مسیر ابزار دوم و منبع حقیقت دیگری ایجاد می‌کند. در عوض بهترین الگوهای معماری هارنس‌های بالغ را می‌گیریم و در همان Modular Monolith فعلی کیرا پیاده می‌کنیم؛ با حفظ Model Router، ابزارها، موتورهای Rust، رابط ویندوز، مدل‌های محلی و قابلیت‌های اختصاصی کیرا.

هارنس، صفحهٔ کنترل قابل‌اعتماد اطراف مدل است: چرخهٔ اجرای عامل، ساخت Context، فراخوانی مدل، ارسال ابزار، تأیید کاربر، Trace، وضعیت پایدار Run، لغو و بازیابی را مدیریت می‌کند. محیط اجرای محاسباتی وظیفهٔ جداگانه‌ای است: فقط عملیات محدود و مجاز را در محیط کنترل‌شده اجرا می‌کند و نتیجهٔ ساخت‌یافته برمی‌گرداند. این جداسازی به معنی ساخت سرویس ابری یا برنامهٔ دوم نیست؛ فقط مرز اعتماد و مسئولیت را مشخص می‌کند. مستندات جدید OpenAI نیز Harness را Control Plane و Sandbox را Compute Plane می‌دانند و RunState را از وضعیت Session و Workspace جدا می‌کنند.

### قواعد تغییرناپذیر

۱. فقط یک `HarnessRuntime` اجازه دارد یک درخواست کاربر را از شروع تا نتیجهٔ نهایی پیش ببرد.

۲. چت، کدنویسی، وب‌ریسرچ، بینایی، Game Mode و KSE عامل‌های مستقل با حلقهٔ جداگانه نیستند؛ همگی Run Profile یا Capability داخل همان هارنس‌اند.

۳. انتقال مسئولیت بین نقش‌ها (Handoff) فقط نقش فعال در همان Run را تغییر می‌دهد؛ Run، صف تأیید، وضعیت Task یا حلقهٔ مدل دوم ساخته نمی‌شود.

۴. هر عملی که مدل پیشنهاد می‌دهد باید از همان ACI، همان ToolRegistry و همان مسیر قطعی Policy عبور کند.

۵. پس از تأیید کاربر یا وقفه، همان Run با همان وضعیت ادامه پیدا می‌کند؛ عملیات از ابتدا به‌عنوان Task جدید شروع نمی‌شود. این الگوی Pause/Resume همان Run در طراحی هارنس‌های جدید نیز استفاده شده است.

۶. فقط `HybridRouter` مالک انتخاب Provider، Retry/Failover و سیاست ارتباط با مدل است؛ هارنس فقط از آن استفاده می‌کند و Router دوم نمی‌سازد.

۷. فقط `ToolRegistry` فهرست رسمی Capabilityهای قابل اجراست. پروتکل متنی، Function Calling بومی، MCP، Plugin و فرمان‌های UI صرفاً Adapter به همین فهرست‌اند.

۸. فقط یک RunStore مرجع وضعیت پایدار اجرای کارهاست. تاریخچهٔ چت، حافظهٔ بلندمدت و وضعیت احساسی داده‌های دامنه‌ای متفاوت‌اند و در همان RunStore ادغام نمی‌شوند.

۹. فقط یک Recovery Supervisor مستقل Rust مسئول بازیابی‌ای است که باید از خرابی یا تسلط بر فرایند Python جان سالم به در ببرد. این Supervisor عامل، Scheduler یا Planner دوم نیست.

۱۰. عامل‌های تو‌در‌تو، حلقه‌های اجرای مخفی، نویسنده‌های هم‌زمان کد، Schedulerهای تکراری، Loggerهای تکراری، Tool Registry دوم، Policy Engine دوم، Provider Gateway دوم و RunStoreهای جداگانه برای هر قابلیت ممنوع‌اند.

## ۲. تکلیف اجزای فعلی کیرا

| جزء موجود | تصمیم | مسئولیت مقصد |
|---|---|---|
| `bootstrap.py`، `feature_modules.py`، `ModuleManager` و `DependencyContainer` | **حفظ** | تنها Composition Root، تزریق وابستگی و چرخهٔ عمر سرویس‌ها. هارنس دوم ساخته نمی‌شود. |
| `ChatApplicationService` | **حفظ و محدودسازی** | Adapter برنامهٔ چت: دریافت درخواست UI، اتصال Session/Conversation، ثبت Transcript و انتشار رویدادهای UI. حلقهٔ مستقل مدل/ابزار نخواهد داشت. |
| `ChatCoordinator`، `SessionManager` و `ResponseHandler` | **حفظ و اتصال** | صف FIFO، هویت Session و نرمال‌سازی رویداد Provider؛ همگی زیر چرخهٔ Run واحد. |
| `ContextBuilder` | **حفظ و توسعه** | تنها مالک ساخت Context برای شخصیت، تاریخچه، حافظه، Skill، ابزار، بینایی و بودجهٔ مدل. |
| `HybridRouter`، `RoutePolicyEngine`، `ProviderRegistry` و `ProviderRuntimeState` | **حفظ** | تنها Model/Provider Gateway. |
| `ToolRegistry` | **حفظ و ارتقا** | تنها Registry و نقطهٔ Dispatch ابزارها. |
| حلقهٔ `ToolAgent.run()` | **ادغام** | چرخهٔ مدل/ابزار آن به Harness منتقل می‌شود؛ رفتارهای لازم، State نشست و قالب نتایج حفظ می‌شوند، اما مالکیت حلقهٔ دوم حذف می‌شود. |
| `tools/protocol.py` | **حفظ به‌عنوان Adapter** | تبدیل پروتکل متنی به ACI؛ بدون Dispatch یا مجوزدهی مستقل. |
| Native Function Calling | **حفظ به‌عنوان Adapter** | تبدیل Tool Call بومی Provider به همان ACI. |
| `tools/planner.py` و `tools/tasks.py` | **ادغام** | Planner بخشی از RunPlan و TaskStore Adapter به RunStore می‌شود. |
| `AccessManager` در `tools/sysaccess.py` | **حفظ با انتقال مرجع مجوز** | Taint، Grant، محدودیت Resource و رفتار تأیید حفظ می‌شود؛ تصمیم نهایی فقط با Capability Policy Engine است. |
| `auto_agent.py` و `auto_agent_process.py` (Kode) | **حفظ قابلیت اجرا، ادغام حلقه** | کپی پروژه، ابزار فایل، Diff، Patch و Subprocess محدود حفظ می‌شود؛ Model Loop مستقل حذف و به Harness منتقل می‌شود. |
| `CodingAgentApplicationService`، `chat_code.py` و `code_agent.py` | **حفظ به‌عنوان Adapter** | رابط UI و تحویل درخواست کدنویسی را حفظ می‌کنند؛ هر Run کدنویسی با Harness اجرا می‌شود. |
| `kira/kse/*` | **حفظ قابلیت‌های دامنه، ادغام چرخهٔ اجرا** | Introspection، Health، Diagnose، Review، Repair، Update و Acceptance به پروفایل KSE در هارنس تبدیل می‌شوند. |
| `workflow_lifecycle.py`، `maintenance_orchestrator.py` و `maintenance_coordination.py` | **ادغام مالکیت** | Audit، Approval، Lease، Budget و Recovery حفظ می‌شوند؛ مالک Run/Checkpoint با هارنس و RunStore واحد خواهد بود. |
| `rust/memory_engine` | **حفظ** | تنها مرجع حافظهٔ معنایی بلندمدت؛ Python فقط Adapter برنامه است. |
| `rust/emotional_engine` | **حفظ** | تنها مرجع وضعیت احساسی، رابطه و Learning شخصیت؛ Mood Service و Avatar مصرف‌کننده‌اند. |
| `ChatPersistence` و مخزن SQLite چت | **حفظ** | تنها مرجع Transcript و Conversation. جایگزین RunStore نیست. |
| `kira/skills` | **حفظ و اتصال** | تنها کتابخانهٔ مشترک Skill با Enablement جداگانه برای هر شخصیت؛ Skill مجوز ابزار ایجاد نمی‌کند. |
| `kira/mcp` و Pluginها | **Adapter** | Discovery و Configuration به Descriptor معتبر تبدیل می‌شوند؛ اجرا فقط از ToolRegistry/ACI و Policy واحد عبور می‌کند. |
| Vision، Perception و `VisionApplicationService` | **حفظ با مرزبندی روشن** | Capture، تشخیص تغییر و Inference مسئولیت‌های دامنه‌ای مستقل‌اند؛ هارنس یک Observation محدود و زمان‌دار دریافت می‌کند. |
| Voice، Game Mode، WebIntel، News، Avatar و UI | **حفظ** | قابلیت‌ها و اتصال‌های فعلی باقی می‌مانند؛ هارنس فقط چرخهٔ کار را هماهنگ می‌کند. |
| `RuntimeLogWriter` و `request_trace` | **یکپارچه‌سازی مشاهده‌پذیری** | Logger موجود حفظ می‌شود و یک Trace Context همهٔ Run، Model Call، Tool، Approval و Recovery را به هم مرتبط می‌کند. |

شباهت نام دو فایل دلیل کافی برای حذف یکی نیست. هر فایل فقط پس از بررسی همهٔ Call Siteها، API عمومی، داده‌های ذخیره‌شده و سازگاری و پس از اثبات Parity بازنشسته می‌شود.

## ۳. معماری مقصد

```mermaid
flowchart TB
  UI[رابط Qt و Adapterهای Voice/Desktop] --> APP[سرویس‌های فعلی برنامه]
  APP --> HR[HarnessRuntime واحد]
  HR --> SM[RunStateMachine واحد]
  HR --> CTX[ContextBuilder واحد]
  CTX --> PROF[شخصیت و Session]
  CTX --> MEM[Adapter حافظهٔ Rust]
  CTX --> SK[Skills مشترک]
  CTX --> OBS[Perception با برچسب تازگی]
  HR --> MR[HybridRouter فعلی]
  MR --> PR[Providerها]
  HR --> ACI[ACI و ToolRegistry واحد]
  ACI --> POL[Capability Policy Engine واحد]
  POL -->|رد| HR
  POL -->|نیازمند تأیید| OWNER[تأیید مالک]
  OWNER -->|ادامهٔ همان Run| HR
  POL -->|مجاز| EXEC[Adapter اجرای Capability]
  EXEC --> DOMAIN[سرویس‌های دامنه‌ای کیرا]
  EXEC --> WORKER[Worker ایزولهٔ موردنیاز]
  WORKER --> SUP[Recovery Supervisor مستقل Rust]
  HR --> STORE[RunStore واحد]
  SUP --> STORE
  HR --> TRACE[Logger فعلی و Audit محافظت‌شده]
```

مسیر عادی هارنس داخل همان Modular Monolith برنامه اجرا می‌شود. فقط Worker ایزوله و Recovery Supervisor از مرز Process عبور می‌کنند. برای هر Tool Call یک Process جدید نمی‌سازیم. عملیات امن مرتبط می‌توانند در یک Job گروه‌بندی شوند، اما تک‌تک Invocationها همچنان Policy و Audit خود را دارند.

## ۳.۱ ساختار واقعی پکیج هارنس

ساختار زیر **چیدمان منطقی مقصد** برای تنها مالک Python در هارنس است. همهٔ این فایل‌ها هنوز وجود ندارند؛ هرکدام فقط هنگام شروع تسک HNS مربوط ساخته می‌شود. از قبل فایل خالی و اسکلت نمایشی تولید نمی‌کنیم.

```text
kira/harness/
  __init__.py
  api.py                    # تنها رابط submit/status/cancel/approve/resume
  runtime.py                # تنها حلقهٔ سطح‌بالای Run/Model/Action
  contracts/
    identity.py              # شناسه‌های مستقل و نوع‌دار
    run.py                   # Run، ورودی/خروجی، وضعیت و خطا
    capability.py            # قرارداد Capability و Invocation
    policy.py                # PolicyDecision و ApprovalTicket
    events.py                # رویداد نسخه‌دار Run
    budgets.py               # محدودیت منابع Run/Turn/Invocation
  lifecycle/
    state_machine.py         # تنها مرجع انتقال وضعیت Run
    admission.py             # اعتبارسنجی و پذیرش درخواست
    cancellation.py          # مهلت و لغو یکپارچه
  profiles/
    base.py                  # فقط تنظیمات پروفایل، نه حلقهٔ Agent
    chat.py
    coding.py
    research.py
    desktop.py
    voice.py
    kse.py
  adapters/
    context.py               # اتصال به ContextBuilder فعلی
    model.py                 # اتصال به HybridRouter فعلی
    tools.py                 # اتصال به ToolRegistry فعلی
    chat.py                  # ChatApplicationService و Transcript
    memory.py                # MemoryServiceAdapter
    emotion.py               # MoodStateService
    voice.py                 # VoiceApplicationService و Rust Voice
    vision.py                # VisionApplicationService و DesktopContext
    research.py              # WebIntel/WebSearch
    kse.py                   # سرویس‌های KSE و درخواست به Supervisor
    ui.py                    # نمایش رویداد و Approval در Qt
  aci/
    descriptors.py           # فرادادهٔ تایپ‌شدهٔ Capability
    decoders.py              # فقط یکسان‌سازی پروتکل Native/Text
    dispatcher.py            # تنها مسیر Dispatch ابزار
    results.py               # نتیجهٔ یکپارچهٔ Capability
  policy/
    engine.py                # تنها مرجع ALLOW/DENY/REQUIRE_APPROVAL
    approvals.py             # چرخهٔ تأیید یک‌بارمصرف و تغییرناپذیر
    provenance.py             # برچسب اعتماد و انتقال Taint
  planning/
    models.py                # RunPlan و Step
    adapter.py               # استفاده از منطق Planner فعلی
  persistence/
    protocol.py              # قرارداد یگانهٔ RunStore
    sqlite_store.py          # تنها ذخیره‌ساز وضعیت Run/Task/Checkpoint
    migrations/              # مهاجرت نسخه‌دار و مسیر Rollback
  execution/
    broker.py                # تنها مرز اجرای مجاز
    worker_protocol.py       # IPC محدود و احراز هویت‌شده
    workspace.py             # Adapter به Workspace فعلی
```

### مرز مالکیت و قواعد اتصال

- `HarnessRuntime` یک سرویس واحد برنامه است که چند Run مستقل و ایزوله را مدیریت می‌کند؛ منظور این نیست که همهٔ چت‌ها و شخصیت‌ها باید پشت یک صف جهانی سری شوند. Sessionهای مستقل Kira/Ren/Mika می‌توانند هم‌زمان پیش بروند؛ نوشتن روی یک Repository/Workspace با Lease و قفل تک‌نویسنده کنترل می‌شود.
- `ContextBuilder` در `kira/chat/context_builder.py` تنها سازندهٔ Context باقی می‌ماند. `adapters/context.py` فقط پل اتصال است، نه Prompt Builder یا Memory Retriever دوم.
- `adapters/model.py` از `HybridRouter` در `kira/hybrid_ai.py` استفاده می‌کند و اجازهٔ پیاده‌سازی Route Selection، Failover یا Health/Cooldown دوم ندارد.
- `adapters/tools.py` و `aci/dispatcher.py` از `kira/tools/registry.py` به‌عنوان تنها Registry و مرجع فراخوانی استفاده می‌کنند. MCP، Plugin، Function Calling بومی و پروتکل متنی `kira_tool` همگی Adapter همین مسیرند.
- Transcript در `kira/chat/persistence.py`، حافظهٔ معنایی در Rust `memory_engine`، Emotion/Relationship/Learning در Rust `emotional_engine` و تنظیمات در Store فعلی خودشان می‌مانند. RunStore فقط وضعیت اجرای کار را نگه می‌دارد.
- `kira/app/module_manager.py`، `DependencyContainer` و `kira/ui/bootstrap.py` همچنان مالک Composition و Startup/Shutdown سرویس‌های برنامه‌اند؛ این‌ها Agent Scheduler دوم نیستند و نباید در ابتدای کار جایگزین شوند.
- Coding از `auto_agent_process.py`، `auto_agent_workspace.py` و سرویس‌های Patch/Validation فعلی استفاده می‌کند. حلقهٔ مستقل مدل/Run مهاجرت می‌کند؛ قابلیت اجرای محدود و شواهد مفید آن حفظ می‌شود.
- Rust مالک دامنه‌های Memory، Emotion و Voice بلادرنگ، Primitiveهای مشترک و `rust/kse-supervisor` مورداعتماد باقی می‌ماند. **نباید** `rust/harness-runtime`، Scheduler دوم Rust یا Application Lifecycle موازی بسازیم.
- Supervisor تنها Process بازیابی مورداعتماد است. Worker موردنیاز، Adapter اجرای محدود است؛ نه Agent و نه مرجع Orchestration دیگر.

### قراردادهای مرزی

رابط عمومی فقط یک RunInput تغییرناپذیر می‌پذیرد. شناسه‌های `run_id`، `turn_id`، `invocation_id`، `character_id`، `session_id`، `conversation_id`، `profile_id`، `workspace_id` و `correlation_id` مستقل و نوع‌دارند. هر پیشنهاد ابزار یک InvocationRequest می‌شود و یک Policy دقیقاً همان Digest را مجاز، رد یا متوقف می‌کند. هر Side Effect باید Idempotency Key و شواهد پایدار Intent/Result داشته باشد؛ نتیجهٔ نامعلوم قبل از Retry بررسی می‌شود. پروفایل‌ها فقط دسترسی را محدودتر می‌کنند؛ اجازهٔ ساخت Run تو‌در‌تو یا اعطای Permission ندارند.

## ۴. چرخهٔ واحد اجرای کار (Run Lifecycle)

همهٔ کارهای کاربر، از پاسخ چت تا کدنویسی، تحقیق وب، Eye Mode، کنترل کامپیوتر و نگهداری KSE، وارد همین چرخه می‌شوند:

`CREATED → ADMITTED → CONTEXT_READY → MODEL_TURN → ACTION_PENDING → POLICY_CHECK → APPROVAL_REQUIRED / PAUSED → ACTION_RUNNING → ACTION_RESULT → MODEL_TURN → FINALIZING → COMPLETED`

وضعیت‌های نهایی دیگر: `FAILED`، `CANCELLED`، `EXPIRED`، `SAFE_STOP` و `RECOVERY_REQUIRED`.

قواعد:

- هر Intent سطح بالا یک `run_id` دارد؛ هر نوبت مدل `turn_id` و هر فراخوانی ابزار `invocation_id` جداگانه دارد.
- `character_id`، `session_id`، `conversation_id`، `profile_id`، `workspace_id` و `correlation_id` هویت‌های مستقل‌اند.
- Handoff فقط پروفایل فعال را تغییر می‌دهد و Run، Checkpoint، بودجه، Approval، Trace و Cancellation همان می‌مانند.
- تأیید به Hash همان Invocation، Scope، Run، نسخهٔ Policy و زمان انقضا مقید است.
- نتیجهٔ مبهم یک Side Effect نباید کورکورانه Retry شود؛ ابتدا باید وضعیت آن Reconcile شود.
- لغو Run به Stream مدل، Tool، Process Tree و Workerهای تحت مالکیت آن منتقل می‌شود.
- خروجی می‌تواند به‌صورت Stream نمایش داده شود، اما ثبت Transcript و وضعیت نهایی همچنان در مالک فعلی Chat Persistence انجام می‌شود.
- RunState، وضعیت Worker Session و Snapshot فایل‌های Workspace سه نوع وضعیت متفاوت‌اند.

مدل می‌تواند پیشنهاد بدهد، اما اجازه ندارد RunState، Approval، Budget یا Grant را مستقیم تغییر دهد.

## ۵. مالکیت قطعی هر مسئولیت

| مسئولیت | تنها مالک | کد فعلی مورد استفاده |
|---|---|---|
| چرخهٔ اجرا و حلقهٔ سطح بالا | `HarnessRuntime` و `RunStateMachine` | مسئولیت‌های تکراری Chat، ToolAgent، TaskPlan و KSE به این مالک منتقل می‌شوند. |
| وضعیت و Checkpoint اجرای کار | `RunStore` | TaskStore و State اجرایی KSE مهاجرت می‌کنند؛ Transcript/Memories/Emotion در مالک دامنهٔ خود می‌مانند. |
| ساخت Context | `ContextBuilder` | `kira/chat/context_builder.py` |
| Provider Gateway | `HybridRouter` | RoutePolicy، ProviderRegistry و ProviderRuntimeState |
| Registry و Dispatch ابزارها | `ToolRegistry` از مسیر ACI | Tool، Param، ToolResult و اعتبارسنجی فعلی |
| مجوز و تأیید | `CapabilityPolicyEngine` | سیاست AccessManager و Verifierهای مستقل KSE یک مرجع نهایی خواهند داشت. |
| اجرا و Workspace | `ExecutionBroker` | قابلیت‌های Kode و Worker فعلی با Supervisor Rust |
| اعتماد، Deployment و Recovery | `rust/kse-supervisor` | مؤلفه‌های فعلی Windows deployment، IPC، Path Policy و Recovery |
| Log و Trace | `RuntimeLogWriter` و Trace Context واحد | توسعهٔ `request_trace` و اتصال Audit محافظت‌شده |
| حافظهٔ بلندمدت | `rust/memory_engine` | MemoryServiceAdapter |
| احساسات شخصیت | `rust/emotional_engine` | MoodServiceAdapter و Avatar Projection |
| Transcript چت | `ChatPersistence` | Repository و Facade فعلی |
| Skills | `kira/skills` | کتابخانهٔ مشترک و تنظیمات فعال‌سازی شخصیت |
| رابط و چرخهٔ Device | Composition Root و Controllerهای Qt | UI فقط Intent می‌فرستد، وضعیت نمایش می‌دهد و Approval دریافت می‌کند. |

این Storeها داده‌های تکراری نیستند: Run State، تاریخچهٔ پیام، حافظهٔ معنایی و حالت احساسی چهار دامنهٔ متفاوت‌اند. ادغام بی‌دلیل آن‌ها کیفیت معماری را پایین می‌آورد.

## ۶. پروفایل‌ها به‌جای ایجنت‌های موازی

- **Chat:** پاسخ مکالمه‌ای، Persona، History و Actionهای مجاز.
- **PC/Action:** قابلیت‌های ToolRegistry و محدودیت‌های Policy.
- **Coding:** Repository Map، Workspace، Patch، Validation و Git.
- **Research:** WebIntel، Search و شواهد منابع.
- **Perception:** وضعیت فعلی Desktop/Game با کنترل تازگی و حریم خصوصی.
- **Voice:** ورودی و خروجی گفتار و لغو چرخهٔ مکالمه.
- **KSE:** Introspection، Health، Self-Review، Repair، Update و Maintenance.

پروفایل فقط تنظیمات، مجموعهٔ Capabilityهای مجاز، منابع Context، Budget و قرارداد خروجی است؛ ایجنت، Process، Scheduler، Policy یا RunStore جدید نیست. نقش متخصص در همان Run فعال می‌شود. Nested Agent Loop و اجرای موازی چند نویسنده پیش‌فرض نیست.

## ۷. Policy، مجوز و ایمنی ابزار

هر Capability باید شناسهٔ پایدار، نسخهٔ Schema، ورودی/خروجی معتبر، Scope شخصیت و Session، سطح Side Effect، محدودیت فایل/شبکه/منابع، Timeout، Cancellation، سقف خروجی، Idempotency و نوع Audit داشته باشد.

یک Policy Engine قطعی فقط یکی از سه نتیجه را می‌دهد: `ALLOW`، `DENY` یا `REQUIRE_APPROVAL`. رد بر مجوز مقدم است. نبود Policy، Capability ناشناخته، آرگومان خراب، Path نامعتبر، Scope منقضی یا شکست ثبت Audit برای اقدام حساس باید به رد منتهی شود.

دادهٔ مدل، Skill، فایل مخزن، متن صفحهٔ وب، Metadata مربوط به MCP و خروجی ابزار، ورودی غیرقابل‌اعتماد است و هرگز مجاز نیست Policy یا Permission را عوض کند.

## ۸. Persistence، Memory و Audit

### RunStore

تنها مالک ذخیرهٔ Run، Plan/Step، Checkpoint، Approval Reference، Budget، Lease، Idempotency، Worker Reference و Artifactهای وابسته به Run. باید Transaction، Migration، Recovery و قفل تک‌نویسنده داشته باشد. داده‌های TaskStore و وضعیت اجرایی Workflowهای KSE به آن منتقل می‌شوند. تا وقتی SQLite موجود برای این نیازها کافی است، Database جدید اضافه نمی‌شود.

### Storeهای دامنه‌ای موجود حفظ می‌شوند

- ChatPersistence: فقط Conversation و Transcript.
- Rust Memory Engine: حافظهٔ بلندمدت معنایی و Evidence هر شخصیت.
- Rust Emotional Engine: Emotion، Relationship، Learning و Emotional Memory هر شخصیت.
- Settings Store: تنظیمات کاربر و شخصیت.
- Workspace: محتوای فایل‌ها و Artifactهای کار کدنویسی.

### Audit و Observability

Trace Context واحد است. Logger ساخت‌یافتهٔ فعلی همچنان منبع Log عملیاتی می‌ماند. Audit پایدار فقط Decisionهای امنیتی، Approval، Intent/Outcome اقدامات جانبی، Patch/Deployment/Recovery و Checkpointهای حساس را نگه می‌دارد. کل برنامه Event-Sourced نمی‌شود.

اگر Audit یک اقدام حساس قابل ثبت نباشد، همان اقدام متوقف می‌شود؛ مکالمهٔ عادی نباید بی‌دلیل متوقف شود.

## ۹. مرز اجرای کد و بازیابی

- بازرسی Read-only مخزن محدود و مقید به Revision مشخص است.
- ابزارهای دامنه‌ای کم‌خطر هم از ACI و Policy مرکزی عبور می‌کنند.
- اجرای کد، Shell و تغییر فایل در Worktree موقت و Worker محدود انجام می‌شود.
- CPU، RAM، زمان، دیسک، خروجی و Process Tree سقف دارند.
- شبکه به‌صورت پیش‌فرض بسته است و فقط مقصد/پروتکل مجاز باز می‌شود.
- Secret داخل Prompt، Command Line، فایل Workspace یا Log عادی قرار نمی‌گیرد.
- اگر Isolation لازم روی Windows در دسترس نباشد، اجرا Block می‌شود و به سطح ضعیف‌تر پنهانی تنزل نمی‌کند.
- Recovery Supervisor مستقل Rust Manifest و وضعیت Activation را بررسی می‌کند و Rollback انجام می‌دهد؛ مدل، Tool Loop یا Planner در آن قرار نمی‌گیرد.
- نسخهٔ فعال Immutable است و نسخهٔ جدید پس از Health Gate پذیرفته می‌شود. بازیابی نباید دادهٔ کاربر را بازنویسی کند.

## ۱۰. چیزهایی که عمداً اضافه نمی‌کنیم

| گزینه | تصمیم |
|---|---|
| LangGraph | به‌عنوان Orchestration دوم اضافه نمی‌شود؛ فقط در صورتی قابل بررسی است که بتواند کامل جایگزین حلقهٔ فعلی شود و Store/Policy/Router/Tool دوم نسازد. |
| OpenAI Agents SDK | الگوهای Harness، Approval و Sandbox مرجع طراحی‌اند، نه وابستگی اجرایی؛ کیرا به مدل‌های محلی، Providerهای متعدد و Windows integration فعلی متکی است. |
| PydanticAI و فریم‌ورک‌های مشابه | Runtime دوم ممنوع؛ استفاده از مدل‌های Typed به‌تنهایی مجاز است، مشروط بر اینکه Loop دوم نسازند. |
| Redis/Kafka/RabbitMQ/Vector DB/Kubernetes/Microservices | فعلاً خارج از محدوده و فاقد توجیه عملی برای برنامهٔ دسکتاپ تک‌کاربره. |
| چند ایجنت خودمختار و Nested Loop | پیش‌فرض نیست؛ Handoff نقش در همان Run کافی است. |
| Scheduler/Logger/Provider Gateway/Tool Registry/Database دوم | ممنوع، مگر مالک فعلی رسماً جایگزین شود و این جایگزینی با اندازه‌گیری و Rollback ثابت شود. |

مستندات رسمی OpenAI جداسازی Harness از Compute و Resume کردن Run پس از Approval را به‌عنوان الگو شرح می‌دهند. ما این الگوها را بدون وابستگی به زیرساخت میزبانی‌شدهٔ آن‌ها در معماری داخلی کیرا پیاده می‌کنیم.【turn762400search0】

## ۱۱. ترتیب مهاجرت

۱. تثبیت Snapshot مخزن و ثبت مسیرهای همهٔ Model Loopها، Tool Callها، Approvalها، Taskها و Recoveryها.  
۲. تعریف Contract و مالکیت پیش از جابه‌جایی کد.  
۳. پیاده‌سازی Run Model، State Machine و RunStore پشت Adapterها بدون تغییر رفتار ظاهری.  
۴. تبدیل ChatApplicationService به ورودی/نمایش‌دهندهٔ Run واحد؛ Transcript همچنان در ChatPersistence می‌ماند.  
۵. انتقال حلقهٔ مدل/ابزار ToolAgent به Harness و حفظ ToolRegistry و قابلیت فعلی ابزارها.  
۶. تبدیل Planner/TaskStore به RunPlan/RunStore و مهاجرت امن Taskهای ذخیره‌شده.  
۷. انتقال حلقهٔ مدل Kode به Harness؛ Workspace، اجرای Process و Patch حفظ می‌شوند.  
۸. ادغام Workflow، Approval، Budget و Checkpoint در KSE با Run Lifecycle/Store واحد.  
۹. انتقال تمام مسیرهای Text، Native، MCP، Plugin و Command به ToolRegistry/ACI و Policy مرکزی.  
۱۰. اتصال Memory، Emotion، Voice، Vision، Game Mode، Research، Skills و UI از طریق Adapterهای Typed.  
۱۱. Shadow Mode فقط برای مقایسه استفاده می‌شود و حق اجرای Side Effect دوباره را ندارد.  
۱۲. پس از اثبات Parity تنها یک مسیر اجرای Production فعال می‌ماند؛ Loopها و Writerهای قدیمی بعد از مهاجرت Call Site و داده بازنشسته می‌شوند.

در مرحلهٔ طراحی هیچ قابلیت کاربر حذف نمی‌شود. حلقهٔ قدیمی فقط وقتی کنار می‌رود که مسیر جایگزین تمام رفتارهای قبلی را پوشش دهد.

## ۱۲. معیار پذیرش معماری

- Call Graph نشان دهد فقط یک حلقهٔ سطح‌بالای Model/Tool وجود دارد.
- فقط یک Model Gateway، Tool Registry، Policy Authority، RunStore و Execution Broker فعال باشد.
- جداسازی Kira/Ren/Mika در Run، Memory، Emotion، Approval، Context، Tool و Workspace حفظ شود.
- مدل‌های محلی و ابری از HybridRouter فعلی پشتیبانی شوند.
- Text، Native Function Calling، MCP، Plugin و Built-in Tool همگی به یک ACI برسند.
- یک عملیات تأییدشده بتواند Run را Pause کند، پس از Restart ادامه دهد، دقیقاً یک‌بار اجرا شود و یک نتیجهٔ Audit داشته باشد.
- Failure، Timeout، Cancellation و Crash باعث تکرار ناخواستهٔ Side Effect نشوند.
- Kode بتواند یک Patch را از همان Harness آماده و Validate کند.
- KSE بتواند از طریق همان Run بازرسی، تشخیص، Patch، Approval، Deployment و Rollback را انجام دهد.
- مالکیت Transcript، Memory و Emotion تغییر نکند.
- تست‌های Windows مربوط به Sandbox، IPC، Supervisor، Update و Power-loss روی سیستم هدف پاس شوند.
- وابستگی، Framework، Database یا Process جدید فقط با شواهد و تصمیم جایگزینی مجاز باشد.

## منابع معماری

- [OpenAI — Sandbox Agents: جداسازی Harness و Compute و انواع State](https://developers.openai.com/api/docs/guides/agents/sandboxes)
- [OpenAI — Agents API Architecture](https://developers.openai.com/api/docs/guides/agents-api/architecture)
- [OpenAI — تکامل جدید Agents SDK، ۱۵ آوریل ۲۰۲۶](https://openai.com/index/the-next-evolution-of-the-agents-sdk/)
- [OpenAI Agents SDK — Human-in-the-loop و ادامهٔ همان Run](https://openai.github.io/openai-agents-js/guides/human-in-the-loop/)
- [OpenAI Agents SDK — Handoff در همان Run سطح بالا](https://openai.github.io/openai-agents-python/sandbox/guide/)
- [LangGraph — مرجع Orchestration پایدار و Stateful](https://docs.langchain.com/oss/python/langgraph/overview)
- [OpenHands — Software Agent SDK](https://github.com/OpenHands/software-agent-sdk)

## ۱۴. الزامات کیفیت هارنس و جارویس (2026-12-04)

موارد الزامی (HNS-172 تا 183): اول ارزیابی با کارهای واقعی و ردگیری؛ اول یک مسیر کامل باریک و بعد گسترش؛ بودجهٔ تأخیر و مسیر سریع؛ تأیید نتیجه بعد از هر اقدام؛ فشرده‌سازی کانتکست و prompt caching؛ توقف سراسری؛ دسترسی گسترده ولی سطح‌بندی‌شده به PC؛ خودشناسی؛ خودآپدیت فقط از گیت‌هاب و تنظیم مغز با ارزیابی و تأیید مالک؛ کارهای پس‌زمینه و پیش‌دستانه داخل همان Run. سیاست، دکمهٔ توقف و supervisor توسط خود کیرا قابل تغییر نیستند.
