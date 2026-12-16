# Consolidated Kira Self-Evolving Engine (KSE) Reference

> Consolidated technical source set. Original sections are retained under their source headings to preserve contracts, constraints, and historical decisions. Where documents conflict, the latest implementation and active root tracker take precedence; this reference does not claim unimplemented capabilities are available.


---

# Source: `docs/KSE_ENGINEERING_REFERENCE.md`

# Kira Self-Evolving Engine (KSE)

**Status:** KSE is a capability profile inside the unified Kira Harness; this document specifies its domain responsibilities, not a separate agent loop or orchestration platform.  
**Canonical architecture:** [Current architecture](ARCHITECTURE_REFERENCE.md) · [Platform boundaries](PLATFORM_ARCHITECTURE_REFERENCE.md)  
**Active task tracker:** [`../PROJECT_TRACKER.md`](../PROJECT_TRACKER.md) — one ordered Harness plan.  
**Related references:** [UI architecture](UI_REFERENCE.md) · [Voice architecture](../rust/VOICE_ARCHITECTURE_REFERENCE.md). Current implementation status belongs only in the active root tracker.

**Integration rule:** the Harness exclusively owns Run lifecycle, model/tool loop, context, authorization, approvals, task/checkpoint state and orchestration. KSE reuses those owners for self-introspection, health, diagnosis, coding, repair, update, evaluation and recovery. The independent Rust Recovery Supervisor remains the only separate trusted recovery process. Any older wording below that suggests a KSE-owned run loop, scheduler, task store or approval workflow is subordinate to the Harness architecture.

## 1. Objective

KSE is the controlled self-maintenance and self-evolution subsystem for Kira. It will let Kira inspect its own installation, diagnose faults, prepare code changes, repair supported defects, update approved components, optimize measurable behavior, and recover from failed deployments.

KSE is an engineering capability, not a claim that a language model can autonomously improve its own underlying intelligence or rewrite model weights. Model quality remains bounded by the selected model, available compute, data, and evaluation quality.

## 2. Required capabilities

- **Self-introspection:** inventory source modules, entry points, runtime services, dependencies, configuration schemas and ownership boundaries.
- **Self-monitoring:** collect structured health signals, logs, resource metrics, component readiness and crash/restart history.
- **Self-diagnosis:** connect symptoms to evidence and produce reproducible fault reports with confidence and uncertainty.
- **Self-editing:** read her own code and deliver every change as an owner-approved commit to `alizesta/Kira` `new-main`; never edit local source or the live installation.
- **Self-repair:** apply allowlisted repairs, validate them, deploy transactionally and roll back on failure.
- **Self-update:** verify signed release metadata, pinned dependencies and compatibility before updating; retain a known-good version.
- **Self-reconstruction:** restore missing or corrupted managed files from a verified release or backup; never reconstruct secrets or user data from guesses.
- **Self-improvement:** optimize only measured bottlenecks and retain before/after benchmarks and regression evidence.
- **Autonomous orchestration:** schedule bounded maintenance cycles, persist progress and resume interrupted work without duplicating side effects.

## 3. Safety and ownership model

KSE must not have unrestricted authority over the host. Its permissions are capability-based, least-privilege and auditable.

1. The owner remains the final authority for destructive actions, new external permissions, credential access, network exposure, data deletion, system-wide installation, and changes to safety policy.
2. A small Recovery Supervisor must run independently of the editable Kira application process. It owns health checks, deployment activation, rollback and recovery; the self-editing agent cannot replace or disable it.
3. All source changes are delivered through GitHub commits. A disposable worktree may prepare or validate them. The installation changes only by updating from GitHub.
4. Every change has a plan, file allowlist, patch, provenance, validation report and rollback point.
5. No secrets, tokens, private conversation data or personal files are sent to a model unless the owner explicitly authorizes that data flow.
6. Shell access is an allowlisted tool with timeouts, working-directory restrictions, environment filtering and command audit logs. No arbitrary elevated shell.
7. Network updates use trusted origins, signature/hash verification, pinned versions and explicit compatibility checks.
8. The agent cannot modify owner authorization, audit retention, recovery assets or the immutable supervisor policy.
9. On uncertainty, repeated failure, data migration, or a low-confidence diagnosis, stop and request owner approval rather than guessing.
10. No self-replication, persistence outside the installation, privilege escalation, disabling security controls, or concealment of activity.

## 4. Deployment lifecycle

`OBSERVE → DIAGNOSE → PLAN → REVIEW (full diff) → VALIDATE → COMMIT TO GITHUB → UPDATE → HEALTH-CHECK → KEEP | REVERT`

Validation before commit is static until isolated execution (KSE-04) exists.

Any failed gate leads to `ROLLBACK → REPORT`. A deployment is not successful merely because files were written or a process started. The previous known-good version remains available until post-activation health checks pass.

## 4A. GitHub self-connection and self-knowledge

- **Single delivery path:** Python ACI tools → policy → owner approval bound to the exact diff → atomic commit (no force push, no new branches, `[skip ci]`).
- **Credential:** fine-grained token for this repository only; never visible to the model, logs or child processes.
- **Concurrency:** every commit is based on a known head; a moved head means re-read, re-plan, re-approve.
- **Protected set:** CI, authorization, secrets, self-edit guard and startup guard cannot be changed by Kira.
- **Self-knowledge:** a module/symbol index tied to a revision (KSE-02); Kira states whether the installed revision matches `new-main`.
- **Recovery:** a minimal startup guard (KSE-04A) restores the last known-good revision; git revert fixes the repository. The full supervisor (KSE-04) extends the same contract.
- **Phases and exit gates:** defined in the tracker.

## 4B. Self-review and self-extension

- **Proactive review (KSE-13):** budgeted idle-time review with evidence-backed findings; fixes start approval-gated and only allowlisted low-risk classes can earn unapproved commits.
- **Capability acquisition (KSE-14):** missing ability → honest statement → owner request → plan → approved commit → update → verification. New dependencies, credentials and paid services stay owner-gated.

## 5. Agent ownership

The tracker assigns a single primary agent role to each task: Architecture, Runtime/Observability, Security/Sandbox, Coding Agent, Validation, Recovery/Deployment, Repair, Update/Dependencies, Optimization, and Orchestration. Agents must claim tasks, avoid overlapping file ownership, record dependencies, and hand off concrete artifacts rather than status-only notes.


## 6A. Reference architecture and cross-cutting control plane

KSE adopts patterns, not whole products. OpenHands informs separation of agent runtime from scheduling/workspace lifecycle; SWE-agent/SWE-ReX informs separation of reasoning from isolated execution and a constrained ACI; Aider informs evidence-backed repository maps and Git-aware changes; AutoMaxFix/RepairAgent inform reproducible fault-to-patch-to-validation workflows. These projects are references, not proof their security controls are suitable for Kira or Windows. Detailed adopt/adapt/reject decisions belong in docs/PLATFORM_ARCHITECTURE_REFERENCE.md.

### Logical architecture and ownership

- **Application integration (existing Kira/Python):** user requests, existing settings/storage/logging, model/provider adapters and character-aware services.
- **Intelligence plane (Python):** repository intelligence, agent loop, context assembly, change planning, diagnostic interpretation, repair planning, evaluation and maintenance orchestration. It has no direct privileged host authority.
- **Control plane (Python contracts + deterministic policy):** ACI registry, approval workflow, capability grants, budgets, task state and policy decisions. Model reasoning cannot modify policy or mint grants.
- **Execution/recovery plane (Rust trusted core where justified):** independent Recovery Supervisor, authenticated local IPC, capability enforcement, sandbox process lifecycle, deployment activation and rollback primitives. Supervisor is outside the editable application trust domain.
- **Isolated execution environments:** per-task disposable worktrees/staging roots and threat-tiered Windows worker/VM profiles. Tools are reachable only through ACI and policy-approved capabilities.
- **Durable evidence plane:** event journal, audit trail, repository index metadata, repair knowledge, validation/replay artifacts and deployment journal. Reuse existing persistence where suitable; isolate KSE operational metadata from character memory and user content.

The model is an untrusted planner, not an authority. The policy evaluator is a small deterministic Python module; the Rust supervisor independently verifies the integrity, audience, expiry, scope and limits of the bounded capability grant at the OS/process boundary. ACI is the only route to tools; the supervisor is the final process/deployment enforcement and recovery boundary. This avoids duplicating two full policy engines.

### Agent-Computer Interface (ACI)

Every tool has a versioned schema: tool ID/version, input/output schema, required capability, resource scope, side-effect class, timeout, output limit, idempotency behavior and audit classification. Each invocation validates schema and canonicalized paths/arguments, obtains a current policy decision and unexpired grant, enforces working-directory/file/process/network/resource budgets, supports cancellation and bounded output, returns typed success/failure/partial/timeout/denied results with correlation IDs, and emits a redacted audit event.

No raw shell, arbitrary filesystem access or implicit credential inheritance is exposed to the model. Compound tools declare their complete side-effect envelope. Retries are allowed only for explicitly idempotent operations or with a durable idempotency key.

### Event journal and consistency

A versioned envelope is used only for durable KSE workflow/audit events (approvals, policy decisions, privileged tool invocations, deployment phases and recovery outcomes), not every UI, voice or application event. It contains event ID, aggregate ID, per-aggregate sequence where ordering matters, event/schema version, producer, timestamp, correlation/causation IDs, sensitivity label and payload reference. Existing structured logs remain the diagnostic log; transient metrics use a bounded in-process dispatcher. Events are append-only and redacted; define retention, access and export rules.

Keep authoritative state in its owning service. Use one transaction when state and audit record share the KSE store; use a transactional outbox only when an atomic cross-store handoff is genuinely required. Consumers are idempotent and detect duplicates/gaps. Replay is deterministic and side-effect-free by default. Persist the authorization/approval and action intent before a protected side effect; persist its outcome or recovery state immediately afterward. If outcome persistence fails after execution, mark the operation as uncertain and require supervisor reconciliation before retry. Telemetry loss may degrade observability but must not block normal conversation; a privileged action fails closed if its pre-action authorization/audit evidence cannot be committed.

### Deterministic Policy Engine and approvals

Policy evaluation is separate from LLM output and returns exactly one of DENY, ALLOW or REQUIRE_APPROVAL, with policy version, matched rule IDs, scope, limits, expiry and decision ID. Deny takes precedence. Missing policy, unknown action, malformed arguments, expired grant or policy-engine failure means deny. Grants bind actor/agent, action, resource, path/destination, limits, purpose and expiry. Approvals are one-time or explicitly bounded, tied to a plan/patch hash and invalidated when the plan changes. The model cannot approve its own action or expand a grant.

### Repair Knowledge Base

Store repair knowledge as versioned records, not free-form model memory. Each record contains fault signature, affected component/version/platform, diagnostic evidence, confidence/calibration, preconditions, permitted action, patch hash, validation/replay evidence, rollback outcome, provenance, approval state and expiry. Lifecycle: CANDIDATE → EVIDENCE_BACKED → OWNER_APPROVED/ALLOWLISTED → DEPRECATED/REVOKED. One successful repair is insufficient for promotion. Repeated failures, regressions, changed environment or revoked provenance disable the rule. Unknown faults remain report-only.

### Windows sandbox and network/secret boundary

Select isolation by risk, not convenience:
- For low-risk bounded tools, use a dedicated non-admin worker, restricted token, ACL-protected staging root, Job Objects for CPU/memory/process/time limits, strict handle inheritance, environment scrubbing and network denied by default.
- Prefer AppContainer for untrusted processes when the workload is compatible and the capability profile is verified.
- High-risk code/dependency execution requires disposable Windows Sandbox/Hyper-V or equivalent stronger boundary. A restricted token or Job Object alone is not a complete security sandbox.
- Never fall back silently to weaker isolation. If the required profile is unavailable, block the operation or request owner approval for a documented lower-risk alternative.

Network egress is deny-by-default. A broker enforces destination, port and protocol allowlists, TLS validation, redirect policy and DNS/IP resolution checks; no arbitrary proxy or ambient system credentials. A separate secret broker may issue short-lived, audience/resource-scoped leases after owner authorization. Secret values never enter model prompts, command lines, event payloads, patch context or ordinary logs; redact at source and sink.

### Transactional deployment, crash recovery and evaluation

Keep immutable versioned application directories and user data on separate managed paths. Before activation, verify candidate hash/signature, free space, compatibility, backup and rollback target; persist a deployment journal with monotonic phases. Use a Windows-appropriate atomic activation pointer/switch and explicit durable flush ordering. On boot/restart, the independent supervisor reconciles incomplete journal states and either completes a provably safe transition or restores the known-good version. Commit only after bounded post-activation health checks; rollback never rewrites user data. Power-loss behavior must be failure-injection tested on the target filesystem.

Before autonomy increases, maintain a golden incident corpus with expected diagnosis/action, deterministic replay adapters, adversarial prompt-injection samples, malformed tool outputs, fault-injection scenarios and regression metrics. Run new diagnosis/repair policies in shadow/report-only mode first. Track precision, recall where labels exist, false repair rate, rollback rate, recurrence and time-to-detect/recover. Autonomy is granted per capability and repair class only after owner review of evidence.

### Autonomy levels and safe degradation

Default to Tier 0/1 (observe/recommend). Tier 2 allows owner-approved staging in isolation. Tier 3 permits only individually allowlisted reversible low-risk repairs. Tier 4 permits deployment automation only after Windows acceptance of supervisor, sandbox, transactional activation and rollback. Promotion is explicit and reversible per capability; no global switch bypasses policy. If the event store, policy engine, supervisor or required sandbox is unavailable, fail closed for writes/deployment and preserve safe read-only diagnostics.

## 5A. Optimized deployment shape — modular monolith with isolated trust boundaries

**Decision:** Keep KSE operationally small. Do not turn every logical component into a service or process. Separate components by code ownership and trust boundary; introduce a process boundary only where it provides real isolation or independent recovery.

### Runtime topology
- **Existing Kira Python application:** host the intelligence plane, repository indexer, planner, repair workflow, orchestrator, deterministic policy evaluator and ACI dispatcher as modular packages in the existing application process. Keep these modules independently testable and typed; do not create a second Kira application or duplicate provider/settings/logging stacks.
- **One independent Rust Recovery Supervisor:** a small separately launched process with a deliberately narrow API. It owns worker creation/termination, final capability enforcement, deployment activation and rollback. It does not host LLM logic, scheduling, repository analysis or application policy.
- **On-demand isolated worker:** start a bounded worker only for an approved execution job; reuse it for a small batch of commands within the same job when isolation semantics permit, then terminate it. Never keep a general-purpose privileged worker alive.
- **No mandatory distributed control plane:** no Kubernetes, message broker, service mesh, Redis, Kafka or always-on scheduler is required for the initial Windows desktop deployment.

### Persistence and event strategy
- Preserve existing Kira stores and their ownership boundaries. Do not put KSE operational state into character memory, chat history or evidence/fact stores.
- KSE-00 must inspect actual transaction, backup, concurrency and migration behavior before selecting storage. Prefer one isolated KSE operational SQLite database if the current storage layer cannot safely host KSE tables; do not create one database per subsystem.
- Do **not** event-source the whole application. Keep normal application state in its owning services. Persist only durable KSE workflow checkpoints, approvals, policy decisions, security-relevant tool invocations, deployment phases and recovery outcomes.
- Use an in-process bounded event dispatcher for transient telemetry. Send only events requiring durability/audit to the KSE journal. Existing structured logs remain the diagnostic log; correlate them with trace/run IDs instead of creating a parallel log platform.
- A transactional outbox is required only when a state mutation and durable event must be atomic. Otherwise use a single transaction in the KSE store. Do not add an outbox abstraction to unrelated Kira subsystems.

### Boundary and performance rules
- ACI is a typed in-process facade for Python tools, not an RPC server. Only calls crossing into the isolated worker or Rust supervisor cross a process boundary.
- Batch related filesystem/process operations into a job to reduce IPC overhead while preserving per-action authorization, limits and audit records.
- Keep supervisor IPC narrow, local and authenticated. Prefer an OS-protected Windows named pipe after KSE-00 confirms packaging and ACL feasibility; do not introduce multiple IPC mechanisms for the same boundary.
- Start with one active write/repair/deployment task per repository. Permit bounded parallel read-only analysis only when it cannot observe inconsistent staged state.
- Indexes, embeddings and derived repository maps are rebuildable caches, not authoritative state. Store source revision/hash and invalidate on mismatch; avoid a separate vector database unless measured retrieval quality/scale proves it necessary.
- Use one shared correlation/trace context across Python, worker and Rust. Keep metrics in memory or existing telemetry unless retention is explicitly required.

### Complexity budgets and non-goals
- Initial topology target: existing Kira process + one independent Rust supervisor + zero or one on-demand worker per active execution job.
- No mandatory external database, broker, vector database, container runtime or cloud control plane.
- No duplicate scheduler, settings system, logging system, model gateway, permission engine or repository index.
- No full event sourcing, CQRS split, microservices, plugin marketplace or multi-agent concurrency in the first implementation.
- Add a new process, store, dependency or service only with a recorded bottleneck/security requirement, measured benefit, operational owner, Windows packaging plan and rollback path.

This topology is the default optimization target, not a reason to weaken isolation. The supervisor and worker boundaries remain mandatory even when the rest of KSE is in-process.

## 6. Language and runtime allocation

The approved baseline is **hybrid Python + Rust**, not a wholesale rewrite.

- **Python** owns application intelligence and orchestration: model/provider integration, reasoning and planning, coding-agent workflows, repository intelligence, diagnostics interpretation, repair planning, scheduling, checkpoints and approval workflows. It integrates with existing Kira application services.
- **Rust** owns narrowly scoped, security-sensitive runtime primitives: the independent Recovery Supervisor, sandboxed process execution, capability enforcement, bounded OS/process controls, and integrity-sensitive activation/rollback primitives where isolation or memory safety provides a concrete benefit.
- **Existing UI and Voice stacks** retain their current languages, frameworks and contracts. They are not migration targets for KSE.
- **Shared services** such as indexing, repair, updates and optimization default to Python orchestration. Rust is used only when measured performance, process isolation or OS-control requirements justify it.
- **Persistence** reuses the current storage layer where suitable. SQLite is a candidate for KSE operational metadata only (task state, checkpoints, index metadata and audit references); it must not replace character memory, conversation history or user data. KSE-00/KSE-01 must inspect existing storage before adding it.
- **Cross-language contracts** are typed, explicit, versioned and JSON-compatible. Prefer existing PyO3 integration for justified in-process calls; use authenticated local IPC for the independent supervisor. Avoid duplicate bridges.
- **Windows** is the primary owner-acceptance platform. Platform-specific code stays behind narrow adapters; Linux/container checks do not prove Windows behavior.
- **Model providers** remain replaceable and provider-agnostic.

KSE-00 must verify this allocation against the actual repository, dependencies, PyO3/IPC facilities and storage layer. KSE-01 formalizes the contracts. Any exception requires concrete evidence and an explicit owner decision. Agents must not initiate a broad language migration or add a new database/framework/IPC stack based only on preference.

## 6. Definition of done

KSE is complete only when:
- each capability has an implemented, documented interface and explicit permission boundary;
- changes are staged, reproducible, auditable and reversible;
- failure injection proves recovery and rollback paths;
- tests cover positive, negative, timeout, interruption and corrupted-state cases;
- owner-run Windows acceptance confirms real process, filesystem, update and recovery behavior;
- no unverified performance or reliability claims are made.

## 7. Explicit non-goals

- Unsupervised modification of model weights or claims of recursive intelligence improvement.
- Unrestricted control of Windows, administrator privileges or external accounts.
- Automatic deletion of user data, credentials, backups or audit records.
- Replacing the existing Python/Rust/UI/Voice architecture with a parallel application.
- Treating authored tests, static inspection or a successful patch write as proof of runtime success.


---

# Source: `docs/KSE_ENGINEERING_REFERENCE.md`

# موتور خودتکاملی کیرا (KSE)

**وضعیت:** KSE یک پروفایل قابلیت در هارنس یکپارچهٔ کیراست؛ این سند مسئولیت‌های دامنهٔ KSE را تعریف می‌کند، نه یک حلقهٔ مستقل ایجنت یا سامانهٔ ارکستریشن جداگانه.  
**معماری مرجع:** [معماری هارنس کیرا](ARCHITECTURE_REFERENCE.md) · [نسخهٔ فارسی](ARCHITECTURE_REFERENCE.md)  
**ترکر فعال:** [`../PROJECT_TRACKER.md`](../PROJECT_TRACKER.md) — تنها برنامهٔ اجرایی فعال هارنس.  
**مراجع مرتبط:** [معماری صوت](../rust/VOICE_ARCHITECTURE_REFERENCE.md) · [معماری UI](UI_REFERENCE.md). وضعیت اجرای فعلی فقط در ترکر فعال ثبت می‌شود.

**قاعدهٔ یکپارچه‌سازی:** مالکیت چرخهٔ اجرا، حلقهٔ مدل و ابزار، ساخت Context، مجوزدهی، تأیید کاربر، وضعیت Task/Checkpoint و Orchestration فقط با Harness است. KSE این مالکیت‌ها را برای خودشناسی فنی، سلامت، تشخیص، کدنویسی، تعمیر، به‌روزرسانی، ارزیابی و بازیابی استفاده می‌کند. تنها پردازش مستقلِ موردنیاز، Recovery Supervisor قابل‌اعتماد Rust است. هر بخش قدیمی این سند که یک Run Loop، Scheduler، Task Store یا Approval Flow مستقل برای KSE تعریف کند، تابع معماری Harness است.

## ۱. هدف

KSE زیرسامانهٔ نگهداری و تکامل کنترل‌شدهٔ خود کیرا است. این زیرسامانه باید بتواند نصب کیرا را بررسی کند، خرابی‌ها را تشخیص دهد، تغییرات کد را آماده کند، ایرادهای مجاز را تعمیر کند، اجزای تأییدشده را به‌روزرسانی کند، عملکرد قابل‌اندازه‌گیری را بهینه کند و پس از استقرار ناموفق بازیابی شود.

KSE به معنی توانایی نامحدود مدل زبانی برای ارتقای هوش پایه یا بازنویسی وزن‌های مدل نیست. کیفیت مدل همچنان به مدل انتخاب‌شده، توان محاسباتی، داده و کیفیت ارزیابی وابسته است.

## ۲. قابلیت‌های موردنیاز

- **خودشناسی فنی:** فهرست‌برداری از ماژول‌ها، نقاط ورود، سرویس‌ها، وابستگی‌ها، طرح تنظیمات و مرزهای مالکیت.
- **خودنظارتی:** جمع‌آوری سلامت سرویس‌ها، لاگ ساخت‌یافته، منابع سیستم، آمادگی اجزا و تاریخچهٔ Crash/Restart.
- **خودتشخیصی:** اتصال نشانه‌ها به شواهد و تولید گزارش خطای قابل‌بازتولید همراه با میزان اطمینان و عدم‌قطعیت.
- **خودویرایشی:** خواندن کد خود و تحویل هر تغییر به‌صورت کامیت تأییدشده روی `alizesta/Kira` شاخهٔ `new-main`؛ هرگز ویرایش کد محلی یا نصب در حال اجرا.
- **خودترمیمی:** اجرای تعمیرهای مجاز، اعتبارسنجی، استقرار تراکنشی و Rollback در شکست.
- **خودبه‌روزرسانی:** بررسی امضای انتشار، نسخه‌های قفل‌شده و سازگاری پیش از به‌روزرسانی؛ حفظ نسخهٔ سالم قبلی.
- **بازسازی:** بازیابی فایل‌های مدیریت‌شدهٔ مفقود یا خراب از نسخهٔ معتبر یا Backup؛ هرگز حدس‌زدن Secret یا دادهٔ کاربر.
- **خودبهبوددهی:** بهینه‌سازی فقط گلوگاه‌های اندازه‌گیری‌شده همراه با Benchmark قبل و بعد و شواهد عدم رگرسیون.
- **هماهنگ‌سازی خودمختار:** اجرای چرخه‌های نگهداری محدود، ذخیرهٔ پیشرفت و ادامهٔ امن کارهای قطع‌شده بدون تکرار اثرات جانبی.

## ۳. مدل امنیت و مالکیت

KSE نباید اختیار نامحدود روی سیستم‌عامل داشته باشد. دسترسی‌ها باید مبتنی بر Capability، حداقل‌اختیار و قابل‌ممیزی باشند.

۱. مالک مرجع نهایی اقدامات مخرب، مجوزهای خارجی جدید، دسترسی به اعتبارنامه‌ها، حذف داده، نصب سراسری، تغییرات شبکه و تغییر سیاست امنیتی است.  
۲. یک Recovery Supervisor کوچک باید مستقل از فرایند قابل‌ویرایش Kira اجرا شود و مالک سلامت، فعال‌سازی نسخه، Rollback و بازیابی باشد. عامل خودویرایشگر حق جایگزینی یا غیرفعال‌کردن آن را ندارد.  
۳. تمام تغییرات کد فقط از راه کامیت GitHub تحویل می‌شوند. Worktree موقت فقط برای آماده‌سازی یا اعتبارسنجی است. نصب فقط با به‌روزرسانی از GitHub تغییر می‌کند.
۴. هر تغییر باید Plan، فهرست فایل‌های مجاز، Patch، منشأ، گزارش اعتبارسنجی و نقطهٔ بازگشت داشته باشد.  
۵. هیچ Secret، Token، مکالمهٔ خصوصی یا فایل شخصی بدون مجوز صریح مالک به مدل ارسال نمی‌شود.  
۶. دسترسی Shell باید ابزار Allowlist‌شده با Timeout، محدودیت پوشهٔ کاری، پالایش Environment و گزارش ممیزی فرمان باشد؛ Shell مدیریتی نامحدود ممنوع است.  
۷. به‌روزرسانی شبکه‌ای باید از مبدأ معتبر، با بررسی امضا/Hash، نسخهٔ Pin‌شده و کنترل سازگاری دریافت شود.  
۸. عامل اجازهٔ تغییر مجوز مالک، نگه‌داری ممیزی، دارایی‌های بازیابی یا سیاست Supervisor مستقل را ندارد.  
۹. در تشخیص کم‌اطمینان، شکست تکراری، Migration داده یا ابهام، کار متوقف و تأیید مالک درخواست می‌شود.  
۱۰. خودتکثیری، ماندگاری خارج از نصب، ارتقای سطح دسترسی، خاموش‌کردن کنترل‌های امنیتی و پنهان‌سازی فعالیت ممنوع است.

## ۴. چرخهٔ استقرار

`OBSERVE → DIAGNOSE → PLAN → REVIEW (diff کامل) → VALIDATE → COMMIT TO GITHUB → UPDATE → HEALTH-CHECK → KEEP | REVERT`

تا پیش از اجرای ایزوله (KSE-04)، اعتبارسنجی پیش از کامیت فقط ایستا است.

شکست هر Gate باید به `ROLLBACK → REPORT` منجر شود. صرف نوشتن فایل یا بالا آمدن فرایند به معنی موفقیت نیست. نسخهٔ سالم قبلی تا عبور از Health Check پس از فعال‌سازی حفظ می‌شود.

## ۴-الف. اتصال به GitHub و خودشناسی

- **تنها مسیر تحویل:** ابزار ACI ← Policy ← تأیید مالک روی همان diff ← کامیت اتمیک (بدون force push، بدون شاخهٔ جدید، با `[skip ci]`).
- **اعتبارنامه:** توکن محدود به همین مخزن؛ هرگز در دسترس مدل، لاگ یا پردازش فرزند نیست.
- **هم‌زمانی:** هر کامیت بر یک head مشخص است؛ اگر head جابه‌جا شد: خواندن، برنامه‌ریزی و تأیید دوباره.
- **مجموعهٔ محافظت‌شده:** کیرا نمی‌تواند CI، مجوزها، Secretها، محافظ خودویرایشی و محافظ راه‌اندازی را تغییر دهد.
- **خودشناسی:** نمایهٔ ماژول و Symbol وابسته به Revision ‏(KSE-02)؛ کیرا اعلام می‌کند نسخهٔ نصب‌شده با `new-main` یکی است یا نه.
- **بازیابی:** محافظ راه‌اندازی کوچک (KSE-04A) آخرین نسخهٔ سالم را برمی‌گرداند و git revert مخزن را اصلاح می‌کند. Supervisor کامل (KSE-04) همین قرارداد را گسترش می‌دهد.
- **فازها و شرط عبور:** در ترکر تعریف شده‌اند.

## ۴-ب. خودبازبینی و خودتوسعه

- **بازبینی پیشگیرانه (KSE-13):** مرور بودجه‌دار کد در وقت بیکاری با یافته‌های همراه مدرک؛ فیکس‌ها ابتدا با تأیید مالک‌اند و فقط دسته‌های کم‌خطرِ مجاز می‌توانند حق کامیت بدون تأیید به‌دست آورند.
- **کسب توانایی (KSE-14):** نبود توانایی ← اعلام صادقانه ← درخواست مالک ← طرح ← کامیت تأییدشده ← به‌روزرسانی ← راستی‌آزمایی. وابستگی جدید، اعتبارنامه و سرویس پولی همیشه با تأیید مالک است.

## ۵. مالکیت ایجنت‌ها

ترکر برای هر تسک یک نقش اصلی تعیین می‌کند: معماری، Runtime و پایش، امنیت و Sandbox، عامل کدنویسی، اعتبارسنجی، بازیابی و استقرار، تعمیر، به‌روزرسانی و وابستگی‌ها، بهینه‌سازی و هماهنگ‌سازی. هر ایجنت باید تسک را Claim کند، از تداخل مالکیت فایل‌ها جلوگیری کند، وابستگی‌ها را ثبت کند و خروجی فنی واقعی تحویل دهد.


## ۶-الف. معماری مرجع و صفحهٔ کنترل مشترک

KSE باید الگوهای موفق را اقتباس کند، نه اینکه یک محصول کامل را کپی کند. OpenHands الگوی جداسازی Runtime ایجنت از زمان‌بندی و چرخهٔ عمر Workspace را ارائه می‌دهد؛ SWE-agent/SWE-ReX جداسازی استدلال از اجرای ایزوله و ACI محدود را نشان می‌دهد؛ Aider برای نقشهٔ مبتنی بر شواهد مخزن و تغییرات Gitمحور مرجع است؛ AutoMaxFix/RepairAgent الگوی تشخیص قابل‌بازتولید، Patch محدود و اعتبارسنجی هدفمند را ارائه می‌کنند. این پروژه‌ها مرجع طراحی‌اند، نه اثبات امنیت مناسب برای Kira یا Windows. تصمیم‌های دقیق adopt/adapt/reject در docs/PLATFORM_ARCHITECTURE_REFERENCE.md ثبت می‌شوند.

### معماری منطقی و مالکیت اجزا

- **یکپارچه‌سازی برنامه (Kira/Python فعلی):** درخواست‌های کاربر، تنظیمات و ذخیره‌سازی فعلی، Logging موجود، Adapterهای مدل و سرویس‌های برنامه با آگاهی از Character.
- **صفحهٔ هوشمندی (Python):** شناخت مخزن، حلقهٔ ایجنت، آماده‌سازی Context، برنامه‌ریزی تغییر، تفسیر Diagnostics، برنامه‌ریزی تعمیر، ارزیابی و هماهنگ‌سازی نگهداری. این لایه اختیار مستقیم و ممتاز روی میزبان ندارد.
- **صفحهٔ کنترل (قراردادهای Python + Policy قطعی):** Registry ابزارهای ACI، گردش‌کار تأیید، Capability Grant، Budget، وضعیت Task و تصمیم سیاست. استدلال مدل حق تغییر Policy یا ساخت Grant ندارد.
- **صفحهٔ اجرا و بازیابی (هستهٔ مورداعتماد Rust در صورت توجیه):** Recovery Supervisor مستقل، IPC محلی احراز هویت‌شده، اعمال Capability، چرخهٔ عمر Process ایزوله، فعال‌سازی و Rollback. Supervisor خارج از محدودهٔ اعتماد برنامهٔ قابل‌ویرایش است.
- **محیط‌های اجرای ایزوله:** Worktree موقت برای هر Task و پروفایل‌های Windows متناسب با سطح تهدید. ابزارها فقط از مسیر ACI و Capability تأییدشده قابل‌دسترسی‌اند.
- **صفحهٔ شواهد پایدار:** Event Journal، Audit، Metadata ایندکس مخزن، سوابق Repair، آثار Validation/Replay و Deployment Journal. از Persistence فعلی در صورت تناسب استفاده شود و Metadata عملیاتی KSE از حافظهٔ کاراکتر و محتوای کاربر جدا بماند.

مدل یک برنامه‌ریز غیرقابل‌اعتماد است، نه مرجع اختیار. ارزیاب Policy یک ماژول کوچک و قطعی Python است؛ Rust Supervisor یکپارچگی، مخاطب، انقضا، محدوده و سقف Grant محدود را در مرز OS/Process مستقلاً بررسی می‌کند. ACI تنها مسیر ابزارهاست و Supervisor مرز نهایی اجرای Process و استقرار/بازیابی است؛ بنابراین دو Policy Engine کامل و تکراری ساخته نمی‌شود.

### رابط استاندارد ایجنت و کامپیوتر (ACI)

هر ابزار باید Schema نسخه‌دار داشته باشد: شناسه و نسخهٔ ابزار، Schema ورودی/خروجی، Capability لازم، محدودهٔ منبع، نوع اثر جانبی، Timeout، سقف خروجی، رفتار Idempotency و طبقه‌بندی ممیزی. هر فراخوانی باید Schema و مسیر/آرگومان Canonical‌شده را اعتبارسنجی کند، تصمیم Policy معتبر و Grant منقضی‌نشده بگیرد، محدودهٔ پوشهٔ کاری/فایل/Process/شبکه/منابع را اعمال کند، Deadline و لغو و خروجی محدود داشته باشد، نتیجهٔ Typed شامل موفق/ناموفق/ناقص/Timeout/Denied همراه Correlation ID برگرداند و Audit/Event پالایش‌شده تولید کند.

Shell خام، دسترسی دلخواه به فایل‌سیستم و ارث‌بری ضمنی Credential در اختیار مدل قرار نمی‌گیرد. ابزار مرکب باید تمام اثرات جانبی خود را اعلام کند. Retry فقط برای عملیات Idempotent یا با کلید Idempotency پایدار مجاز است.

### Event Journal و سازگاری تراکنشی

Envelope نسخه‌دار فقط برای رویدادهای پایدار گردش‌کار/ممیزی KSE استفاده می‌شود (Approval، Policy Decision، فراخوانی ابزار ممتاز، فاز Deployment و نتیجهٔ Recovery)، نه برای تمام رویدادهای UI، Voice یا برنامه. Envelope شامل Event ID، Aggregate ID، Sequence در موارد نیازمند ترتیب، نوع/نسخهٔ Schema، Producer، Timestamp، Correlation/Causation ID، برچسب حساسیت و ارجاع Payload است. Log ساختاریافتهٔ فعلی مرجع Diagnostics می‌ماند؛ Metric موقت از Dispatcher محدود درون‌فرایندی عبور می‌کند. رویدادها Append-only و Redacted هستند.

State مرجع در Service مالک خود باقی می‌ماند. اگر State و Audit در یک Store مربوط به KSE هستند، یک Transaction کافی است؛ Outbox فقط برای تحویل اتمیک بین Storeهای جدا لازم می‌شود. Consumerها Idempotent هستند و Duplicate/Gap را تشخیص می‌دهند. Replay پیش‌فرض بدون Side Effect است. تصمیم مجوز/تأیید و Intent عملیات حساس باید پیش از Side Effect به‌صورت پایدار ثبت شود؛ نتیجه یا وضعیت Recovery بلافاصله پس از آن ثبت می‌شود. اگر ثبت نتیجه بعد از اجرا شکست خورد، عملیات نامطمئن علامت‌گذاری و پیش از Retry توسط Supervisor تطبیق داده می‌شود. از دست‌رفتن Telemetry نباید مکالمهٔ عادی را متوقف کند؛ Action ممتاز در صورت عدم ثبت امن مجوز/ممیزی پیش از اجرا Fail-Closed می‌شود.

### Policy Engine قطعی و تأییدها

ارزیابی Policy مستقل از خروجی LLM است و دقیقاً یکی از DENY، ALLOW یا REQUIRE_APPROVAL را همراه نسخهٔ Policy، شناسهٔ Ruleها، Scope، Limit، Expiry و Decision ID برمی‌گرداند. Deny اولویت دارد. نبود Policy، Action ناشناخته، آرگومان خراب، Grant منقضی یا خرابی Policy Engine به معنی Deny است. Grant به Actor/Agent، Action، Resource، Path/Destination، Limit، Purpose و Expiry متصل است. تأییدها یک‌بارمصرف یا محدودند و به Hash همان Plan/Patch متصل می‌شوند؛ با تغییر Plan باطل می‌شوند. مدل نمی‌تواند Action خودش را تأیید یا Grant را گسترش دهد.

### پایگاه دانش تعمیر

دانش تعمیر به شکل Record نسخه‌دار ذخیره می‌شود، نه حافظهٔ متنی آزاد مدل. هر Record شامل Fault Signature، Component/Version/Platform، شواهد تشخیص، Confidence و Calibration، Preconditions، Action مجاز، Patch Hash، شواهد Validation/Replay، نتیجهٔ Rollback، منشأ، وضعیت تأیید و Expiry است. چرخهٔ عمر: CANDIDATE → EVIDENCE_BACKED → OWNER_APPROVED/ALLOWLISTED → DEPRECATED/REVOKED. یک تعمیر موفق برای ارتقای Rule کافی نیست. شکست تکراری، Regression، تغییر محیط یا لغو منشأ باید Rule را غیرفعال کند. خطاهای ناشناخته فقط گزارش می‌شوند.

### Sandbox ویندوز و مرز شبکه/Secret

ایزوله‌سازی بر اساس ریسک انتخاب می‌شود:
- برای ابزار محدود کم‌ریسک، Worker غیرمدیر اختصاصی، Restricted Token، ریشهٔ Stage با ACL مجزا، Job Object برای محدودیت CPU/Memory/Process/Time، کنترل Handleهای ارث‌رسیده، پاک‌سازی Environment و Network Deny-by-default استفاده شود.
- برای Process غیرقابل‌اعتماد، در صورت سازگاری Workload و تأیید Capability Profile، AppContainer ترجیح دارد.
- اجرای کد یا Dependency پرریسک به Windows Sandbox/Hyper-V موقت یا مرز قوی‌تر معادل نیاز دارد. Restricted Token یا Job Object به‌تنهایی Sandbox امنیتی کامل نیست.
- هرگز به Isolation ضعیف‌تر به‌صورت خاموش Fallback نکنید. اگر پروفایل لازم موجود نیست، عملیات را مسدود یا برای جایگزین کم‌ریسکِ مستند تأیید مالک را درخواست کنید.

خروجی شبکه به‌صورت پیش‌فرض مسدود است. Broker باید Allowlist مقصد، Port و Protocol، اعتبارسنجی TLS، سیاست Redirect و کنترل DNS/IP را اعمال کند؛ Proxy دلخواه یا Credential محیطی مجاز نیست. Secret Broker جداگانه فقط پس از تأیید مالک Lease کوتاه‌عمر و محدود به Audience/Resource صادر می‌کند. Secret نباید وارد Prompt، Command Line، Event Payload، Patch Context یا Log عادی شود؛ پالایش در مبدأ و مقصد انجام شود.

### Deployment تراکنشی، بازیابی Crash و ارزیابی

دایرکتوری‌های نسخهٔ برنامه Immutable و از مسیر دادهٔ کاربر جدا باشند. پیش از Activation، Hash/Signature نسخه، فضای دیسک، سازگاری، Backup و مقصد Rollback بررسی شود؛ Deployment Journal با فازهای ترتیبی و پایدار ثبت شود. از Atomic Activation Pointer/Switch سازگار با Windows و ترتیب Flush پایدار استفاده شود. Supervisor مستقل هنگام Boot/Restart وضعیت‌های ناقص Journal را تطبیق دهد و فقط انتقال اثبات‌شدهٔ امن را کامل کند؛ در غیر این صورت به نسخهٔ سالم برگردد. Commit فقط پس از Health Check محدود انجام شود؛ Rollback هرگز دادهٔ کاربر را بازنویسی نمی‌کند. رفتار قطع برق باید روی فایل‌سیستم هدف با Fault Injection بررسی شود.

پیش از افزایش Autonomy، مجموعهٔ Golden Incident با تشخیص/عمل مورد انتظار، Adapterهای Replay قطعی، نمونه‌های Prompt Injection، خروجی خراب ابزار، سناریوهای Fault Injection و معیارهای Regression نگه‌داری شود. سیاست تشخیص/تعمیر جدید ابتدا در Shadow/Report-only اجرا شود. Precision، Recall در صورت وجود Label، نرخ False Repair، Rollback، تکرار خطا و زمان تشخیص/بازیابی اندازه‌گیری شوند. Autonomy برای هر Capability و کلاس تعمیر جداگانه و پس از بررسی شواهد توسط مالک فعال می‌شود.

### سطوح خودمختاری و افت امن سرویس

حالت پیش‌فرض Tier 0/1 (مشاهده/پیشنهاد) است. Tier 2 امکان Stage ایزوله با تأیید مالک را می‌دهد. Tier 3 فقط تعمیرهای کم‌ریسک، برگشت‌پذیر و Allowlist‌شده را مجاز می‌کند. Tier 4 فقط پس از پذیرش Windows برای Supervisor، Sandbox، Activation تراکنشی و Rollback اجازهٔ اتوماسیون Deployment می‌دهد. ارتقا برای هر Capability جدا، صریح و برگشت‌پذیر است؛ کلید عمومی‌ای که Policy را دور بزند وجود ندارد. اگر Event Store، Policy Engine، Supervisor یا Sandbox لازم در دسترس نباشد، Write/Deployment متوقف و Diagnostics فقط‌خواندنیِ امن حفظ می‌شود.

## ۵-الف. شکل بهینهٔ استقرار — Modular Monolith با مرزهای اعتماد ایزوله

**تصمیم معماری:** KSE باید از نظر عملیاتی کوچک بماند. هر جزء منطقی را به Service یا Process جدا تبدیل نکنید. اجزا را با مرز کد و مرز اعتماد تفکیک کنید؛ فقط وقتی Process جدا بسازید که واقعاً ایزوله‌سازی یا بازیابی مستقل ایجاد کند.

### توپولوژی Runtime
- **برنامهٔ Python فعلی Kira:** صفحهٔ هوشمندی، Repository Indexer، Planner، گردش‌کار Repair، Orchestrator، ارزیاب قطعی Policy و ACI Dispatcher به‌صورت Packageهای ماژولار در Process فعلی اجرا شوند. ماژول‌ها Typed و مستقل از نظر تست‌پذیری باشند؛ برنامهٔ دوم Kira یا نسخهٔ تکراری Provider/Settings/Logging نسازید.
- **یک Rust Recovery Supervisor مستقل:** یک Process جدا با API بسیار محدود. ساخت/توقف Worker، اعمال نهایی Capability، فعال‌سازی Deployment و Rollback را بر عهده دارد. منطق LLM، زمان‌بندی، تحلیل مخزن یا Policy سطح برنامه در آن قرار نمی‌گیرد.
- **Worker ایزولهٔ درخواستی:** فقط برای Job تأییدشده و محدود اجرا شود؛ در صورت حفظ مرز ایزوله‌سازی چند فرمان مرتبط همان Job را Batch کند و سپس خاتمه یابد. Worker ممتاز و عمومی دائمی نسازید.
- **بدون Control Plane توزیع‌شدهٔ اجباری:** برای نسخهٔ دسکتاپ Windows در فاز اول نیازی به Kubernetes، Message Broker، Service Mesh، Redis، Kafka یا Scheduler دائمی نیست.

### راهبرد Persistence و Event
- Storeهای فعلی Kira و مرز مالکیتشان حفظ شوند. وضعیت عملیاتی KSE وارد حافظهٔ کاراکتر، تاریخچهٔ چت یا Store حقایق/شواهد نشود.
- KSE-00 باید Transaction، Backup، هم‌زمانی و Migration واقعی را بررسی کند. اگر Storage فعلی نتواند جدول‌های KSE را ایمن میزبانی کند، یک SQLite مستقل برای Metadata عملیاتی KSE ترجیح دارد؛ برای هر Subsystem دیتابیس جدا نسازید.
- کل برنامه را Event-Sourced نکنید. State عادی در Service مالک خودش باقی بماند. فقط Checkpoint گردش‌کار KSE، Approval، Policy Decision، فراخوانی ابزار حساس، فازهای Deployment و نتیجهٔ Recovery پایدار ثبت شوند.
- برای Telemetry موقت از Dispatcher محدود درون‌فرایندی استفاده کنید. فقط رویدادهای نیازمند ماندگاری/ممیزی وارد Journal شوند. Logهای ساختاریافتهٔ فعلی، Log تشخیصی اصلی باقی بمانند؛ به‌جای ساخت پلتفرم Logging موازی، آن‌ها را با Trace/Run ID مرتبط کنید.
- Transactional Outbox فقط وقتی لازم است که تغییر State و رویداد پایدار باید اتمیک باشند. در غیر این صورت یک Transaction در Store مربوط به KSE کافی است. Outbox را به Subsystemهای نامرتبط Kira تحمیل نکنید.

### قواعد مرز و کارایی
- ACI یک Facade درون‌فرایندی Typed برای ابزارهای Python است، نه RPC Server. فقط تماس با Worker ایزوله یا Rust Supervisor از مرز Process عبور می‌کند.
- عملیات مرتبط فایل/Process را در قالب یک Job دسته‌بندی کنید تا IPC کمتر شود؛ اما مجوز، محدودیت و Audit هر Action حفظ شود.
- IPC مربوط به Supervisor محدود، محلی و احراز هویت‌شده باشد. پس از تأیید امکان ACL و Packaging در KSE-00، Windows Named Pipe محافظت‌شده با ACL گزینهٔ ترجیحی است؛ برای یک مرز، چند روش IPC نسازید.
- در شروع فقط یک Task نویسنده برای هر Repository مجاز باشد. تحلیل Read-only موازی فقط وقتی مجاز است که State نیمه‌کارهٔ Stage را نبیند.
- Index، Embedding و Repository Map دادهٔ مشتق‌شده و قابل‌بازسازی‌اند، نه مرجع حقیقت. Revision/Hash منبع ثبت و در صورت عدم تطابق Invalidate شود؛ Vector DB جدا فقط با اثبات نیاز مقیاس/کیفیت اضافه شود.
- Trace Context مشترک بین Python، Worker و Rust استفاده شود. Metricها در حافظه یا Telemetry فعلی بمانند مگر اینکه نیاز ماندگاری مشخصی وجود داشته باشد.

### بودجهٔ پیچیدگی و موارد خارج از دامنه
- هدف توپولوژی اولیه: Process فعلی Kira + یک Rust Supervisor مستقل + صفر یا یک Worker درخواستی برای هر Job اجرایی فعال.
- هیچ Database، Broker، Vector DB، Container Runtime یا Cloud Control Plane خارجی اجباری نیست.
- Scheduler، Settings، Logging، Model Gateway، Permission Engine یا Repository Index تکراری ممنوع است.
- در پیاده‌سازی اول Microservice، CQRS/Event Sourcing کامل، بازارچهٔ Plugin یا هم‌زمانی چند Agent هدف نیست.
- هر Process، Store، Dependency یا Service جدید باید نیاز امنیتی/گلوگاه مستند، سود اندازه‌گیری‌شده، مالک عملیاتی، برنامهٔ Packaging ویندوز و مسیر Rollback داشته باشد.

این توپولوژی هدف بهینه‌سازی است، نه مجوز تضعیف ایزوله‌سازی. مرز Supervisor و Worker حتی وقتی بقیهٔ KSE درون‌فرایندی است حفظ می‌شود.

## ۶. تقسیم مسئولیت زبان‌ها و Runtime

خط‌مشی معماری تأییدشده، **معماری ترکیبی Python + Rust** است؛ نه بازنویسی کامل پروژه.

- **Python** مالک هوشمندی سطح برنامه و هماهنگ‌سازی است: اتصال مدل‌ها و Providerها، استدلال و برنامه‌ریزی، گردش‌کار Coding Agent، شناخت مخزن، تفسیر Diagnostics، برنامه‌ریزی تعمیر، زمان‌بندی، Checkpoint و تأیید مالک. Python باید سرویس‌های فعلی Kira را یکپارچه کند.
- **Rust** مالک Primitiveهای محدود و حساس به امنیت Runtime است: Recovery Supervisor مستقل، اجرای ایزولهٔ Process، اعمال Capabilityها، کنترل محدود OS/Process و Primitiveهای حساس به صحت برای فعال‌سازی نسخه و Rollback؛ فقط جایی که ایزوله‌سازی یا Memory Safety مزیت واقعی دارد.
- **UI و Voice فعلی** زبان، Framework و قراردادهای موجود خود را حفظ می‌کنند و هدف مهاجرت KSE نیستند.
- **سرویس‌های مشترک** مانند Indexing، Repair، Update و Optimization به‌صورت پیش‌فرض با هماهنگ‌سازی Python اجرا می‌شوند. Rust فقط با شواهد اندازه‌گیری‌شدهٔ کارایی، نیاز به ایزوله‌سازی یا کنترل OS وارد می‌شود.
- **ذخیره‌سازی** ابتدا از لایهٔ فعلی پروژه استفاده می‌کند. SQLite فقط گزینه‌ای برای Metadata عملیاتی KSE است (وضعیت Task، Checkpoint، Metadata ایندکس و ارجاع ممیزی)؛ جایگزین حافظهٔ کاراکترها، تاریخچهٔ مکالمات یا داده‌های کاربر نیست. KSE-00/KSE-01 باید پیش از افزودن آن، ذخیره‌سازی فعلی را بررسی کنند.
- **قرارداد بین زبان‌ها** باید صریح، Typed، نسخه‌دار و سازگار با JSON باشد. برای فراخوانی درون‌فرایندیِ موجه، PyO3 موجود ترجیح دارد؛ برای Supervisor مستقل از Local IPC احراز هویت‌شده استفاده شود. از ساخت Bridge تکراری پرهیز شود.
- **Windows** پلتفرم اصلی پذیرش توسط مالک است. کد وابسته به سیستم‌عامل پشت Adapter محدود قرار می‌گیرد؛ موفقیت تست Linux/Container اثبات رفتار صحیح Windows نیست.
- **Providerهای مدل** باید قابل‌تعویض و مستقل از فروشنده باقی بمانند.

KSE-00 باید این تقسیم مسئولیت را با ساختار واقعی مخزن، وابستگی‌ها، امکانات PyO3/IPC و لایهٔ ذخیره‌سازی تطبیق دهد. KSE-01 قراردادهای نهایی را تثبیت می‌کند. هر استثنا به شواهد فنی و تصمیم صریح مالک نیاز دارد. ایجنت‌ها نباید صرفاً بر اساس سلیقه، مهاجرت گستردهٔ زبان یا افزودن Database/Framework/IPC جدید را آغاز کنند.

## ۶. تعریف تکمیل

KSE فقط زمانی تکمیل است که:
- هر قابلیت Interface پیاده‌سازی‌شده، مستند و مرز مجوز مشخص داشته باشد؛
- تغییرات Stage‌شده، قابل‌بازتولید، قابل‌ممیزی و برگشت‌پذیر باشند؛
- تزریق خرابی مسیرهای بازیابی و Rollback را اثبات کند؛
- تست‌ها حالت موفق، ناموفق، Timeout، قطع‌شدن و وضعیت خراب را پوشش دهند؛
- پذیرش نهایی Windows توسط مالک، رفتار واقعی فرایند، فایل‌سیستم، Update و Recovery را تأیید کند؛
- هیچ ادعای عملکرد یا پایداری بدون اندازه‌گیری مطرح نشود.

## ۷. موارد خارج از محدوده

- تغییر خودمختار وزن‌های مدل یا ادعای ارتقای بازگشتی هوش.
- کنترل نامحدود Windows، دسترسی Administrator یا حساب‌های خارجی.
- حذف خودکار دادهٔ کاربر، اعتبارنامه‌ها، Backup یا سوابق ممیزی.
- جایگزینی معماری فعلی Python/Rust/UI/Voice با برنامه‌ای موازی.
- تلقی تست نوشته‌شده، بررسی ایستا یا ثبت موفق Patch به‌عنوان اثبات موفقیت Runtime.


---

# Source: `docs/PLATFORM_ARCHITECTURE_REFERENCE.md`

# KSE Reference Architecture & Design Decisions

**Status:** Historical KSE design reference; implementation is not implied. Its run/orchestration ownership is superseded by the unified Harness.  
**Reviewed:** 2026-12-04  
**Target branch:** new-main  
**Canonical architecture:** [Kira Harness](ARCHITECTURE_REFERENCE.md) · [Persian](ARCHITECTURE_REFERENCE.md)  
**KSE domain scope:** [KSE capability specification](KSE_ENGINEERING_REFERENCE.md) · [Persian](KSE_ENGINEERING_REFERENCE.md)  
**Active execution plan:** [Unified Harness tracker](../PROJECT_TRACKER.md); old KSE task IDs are archived.

## 1. Executive decision

**Harness ownership override:** this reference retains its security, ACI, isolation, recovery and evidence requirements, but it no longer defines a separate KSE runner, approval lifecycle, scheduler, task store or model/tool loop. Those responsibilities belong to the single Kira Harness. KSE is a profile and capability set executed by that Harness.

No single reviewed project provides the complete KSE capability set. KSE should combine proven architectural patterns while preserving Kira's existing Python application and narrow Rust recovery boundary.

The central design rule is separation of **reasoning, authorization, execution and recovery**:
- Python agent workflows reason, inspect, plan and coordinate.
- A deterministic policy layer decides whether a requested action is allowed.
- A constrained Agent-Computer Interface (ACI) is the only route from agent to tools.
- Isolated workers execute bounded operations.
- An independent Recovery Supervisor validates and activates releases and owns rollback.
- A durable event/audit plane connects evidence across the lifecycle.

The model is never a security principal and cannot authorize its own actions.

**Delivery decision (2026-12-04):** self-changes reach the installation only as owner-approved commits to `new-main` followed by an update; a minimal startup guard (KSE-04A) precedes the full supervisor. This overrides local staging/activation wording below.

## 2. Reference project comparison

| Project | Relevant architecture | Adopt | Adapt / reject |
|---|---|---|---|
| [OpenHands Software Agent SDK](https://github.com/OpenHands/software-agent-sdk) and [OpenHands Automation](https://github.com/OpenHands/automation) | Agent SDK/runtime separated from automation, scheduling, run history and workspace lifecycle; API/event-oriented integration. | Separate agent runtime from maintenance scheduler and workspace lifecycle; explicit run records and operator control. | Adapt its service split to Kira's existing process model; do not introduce a second application platform or Kubernetes requirement. |
| [SWE-agent](https://github.com/SWE-agent/SWE-agent) and [SWE-ReX](https://github.com/SWE-agent/swe-rex) | Agent loop separated from execution backend; structured ACI commands; local/remote isolated execution environments. | ACI abstraction, bounded tool schemas, separation of reasoning from process execution, replaceable execution backend. | Reuse existing Kira tools and Python/Rust boundary; Windows-specific isolation must be designed and verified independently. |
| [Aider](https://github.com/Aider-AI/aider) | Repository map of symbols/references, context selection, Git-aware edits and iterative lint/test workflow. | Symbol-aware repository intelligence, evidence-linked context, narrow diff and Git provenance. | Do not copy its agent UX or make unrestricted shell/Git access part of KSE. |
| [AutoMaxFix](https://github.com/Noumenon-ai/AutoMaxFix) | Fault detection/reproduction, one scoped patch, approval, targeted/regression validation and reporting. | Conservative repair lifecycle, reproducible diagnosis, explicit approval and validation evidence. | Treat project maturity and security claims cautiously; KSE needs independent policy, sandbox and rollback guarantees. |
| [RepairAgent](https://github.com/sola-st/RepairAgent) | Research-oriented fault localization, patch generation and test/iterate loop. | Evidence-driven localization and patch/validation iteration. | Its benchmark/language scope is not a whole-application reliability architecture; do not equate benchmark success with production safety. |

These are architectural pattern references, not security certifications. Re-check upstream project state, license and dependency implications before adopting code or packages. No code or dependency is approved merely by appearing in this comparison.

## 3. Adopt / adapt / reject decisions

### Adopt
1. Separate agent reasoning from the execution/workspace lifecycle.
2. Expose tools through a typed ACI instead of raw shell or broad filesystem APIs.
3. Build repository context from symbols, imports, dependency edges and revision-pinned evidence.
4. Require a reproducible fault record, scoped patch, approval policy, targeted validation and explicit outcome.
5. Persist task/run state and support pause, cancellation, safe resume and operator inspection.
6. Keep execution backends replaceable so local Windows isolation can evolve without rewriting agent logic.

### Adapt
1. Use OpenHands-like control-plane separation without requiring a distributed deployment or Kubernetes.
2. Use SWE-ReX-like executor separation with Windows threat-tiered isolation and an independent Rust supervisor.
3. Use Aider-like repository maps but index only approved tracked source/metadata; exclude secrets, user data and generated/private content.
4. Use repair records as structured operational knowledge, not unconstrained model memory. Promotion requires repeated evidence and owner approval.
5. Use event-driven observability with an append-only journal and transactional outbox semantics, while keeping the main conversation path responsive during telemetry degradation.

### Reject
1. Direct, unrestricted host shell or administrator execution by an agent.
2. A model-generated approval, capability grant or policy modification.
3. Live in-place editing of the running installation.
4. Silent fallback to weaker isolation when the selected Windows sandbox is unavailable.
5. Automatic repair-rule promotion based on one successful patch.
6. Autonomous network access, ambient credential inheritance, secret exposure in prompts/logs, or unreviewed external side effects.
7. Treating static inspection, generated tests or a successful file write as proof of deployment health.

## 4. Target architecture and trust boundaries

```mermaid
flowchart TB
    U[Owner / Kira Runtime] --> APP[Existing Kira Application Integration]
    APP --> INT[Python Intelligence Plane]
    INT --> PLAN[Repository Intelligence / Planner / Repair / Orchestrator]
    PLAN --> POLICY[Deterministic Policy Engine]
    POLICY -->|ALLOW or approved grant| ACI[Versioned Agent-Computer Interface]
    POLICY -->|DENY / APPROVAL| OWNER[Owner Approval Boundary]
    OWNER --> POLICY
    ACI --> WORKER[Threat-tiered Isolated Worker]
    WORKER --> STAGE[Disposable Worktree / Staging]
    STAGE --> VALIDATE[Validation and Replay]
    VALIDATE --> SUP[Independent Rust Recovery Supervisor]
    SUP --> DEPLOY[Immutable Versioned Deployment]
    SUP --> ROLLBACK[Known-good Recovery Target]
    PLAN --> EVENTS[Durable Event Journal / Audit / Repair Knowledge]
    POLICY --> EVENTS
    ACI --> EVENTS
    WORKER --> EVENTS
    VALIDATE --> EVENTS
    SUP --> EVENTS
```

Trust domains:
- **Untrusted inputs:** user requests, model output, repository files, logs, issue text, downloaded artifacts and tool output.
- **Application domain:** existing Kira services and Python intelligence; no implicit privileged authority.
- **Policy/control domain:** deterministic authorization, approval records, capability grants and budgets.
- **Execution domain:** disposable worker, worktree and staging root with bounded resources.
- **Recovery domain:** independent supervisor, immutable policy and recovery assets.
- **Evidence domain:** append-only events, audit metadata, validation reports and repair records; sensitive payloads are minimized and redacted.

## 5. Mandatory contracts

| Contract | Minimum fields / semantics | Fail-closed condition |
|---|---|---|
| ACI Tool Descriptor | ID/version, input/output schema, capability, resource scope, side-effect class, timeout, output cap, idempotency, audit class. | Unknown tool/version, invalid schema or undeclared side effect. |
| ACI Invocation | Invocation ID, actor, arguments, canonical paths, capability grant, policy decision, deadline, idempotency key, correlation/causation IDs. | Expired/missing grant, invalid path, policy failure, exceeded budget. |
| Policy Decision | DENY / ALLOW / REQUIRE_APPROVAL, rule IDs, policy version, scope, limits, expiry, decision ID and rationale code. | Missing policy, unknown action, malformed request or engine failure means DENY. |
| Event Envelope | Event ID, aggregate ID/sequence, type/schema version, producer, timestamp, correlation/causation IDs, sensitivity label and payload reference. | Invalid schema or inability to durably record a required security/deployment event blocks the protected action. |
| Repair Record | Fault signature, component/version/platform, evidence, confidence, preconditions, action, patch hash, validation and rollback evidence, provenance, approval and expiry. | Unknown or out-of-scope fault is report-only. |
| Sandbox Execution | Profile, worker identity, staging root, allowed paths/capabilities, resource limits, network policy, timeout, result and audit IDs. | Required isolation profile unavailable or policy cannot be enforced. |
| Secret Lease | Secret reference (never value in event), audience/resource, permitted operation, expiry, owner approval and revocation ID. | No ambient credentials; absent/expired/revoked lease denies access. |
| Deployment Journal | Candidate/previous version, manifest hash/signature, phase, snapshot, activation pointer, health result, rollback target and supervisor reconciliation. | Unknown/interrupted state is reconciled to known-good; never assume success. |
| Evaluation Result | Scenario ID, environment/version, expected/observed result, replay mode, metrics, artifact references and approval tier. | Missing evidence cannot promote autonomy. |

All contracts are typed, versioned and JSON-compatible at process boundaries. Schema evolution must define compatibility, migration, unknown-field handling and downgrade behavior. Correlation IDs must survive every boundary.

## 6. Windows execution profile

Isolation is risk-tiered:
- **Tier A — Read-only inspection:** no write capability; bounded file allowlist and output limits.
- **Tier B — Low-risk bounded tools:** dedicated non-admin worker, restricted token, ACL-protected staging, Job Objects, strict handle inheritance, scrubbed environment and network disabled by default.
- **Tier C — Untrusted code/dependency execution:** AppContainer if workload-compatible and validated; otherwise disposable Windows Sandbox/Hyper-V or equivalent VM boundary.
- **Unavailable profile:** block the operation. Any weaker alternative requires an explicit owner decision and documented risk acceptance.

A restricted token, ACL or Job Object alone is not represented as a complete sandbox. Validate filesystem reparse points/symlinks after canonicalization, prevent path escape and TOCTOU races, constrain inherited handles, and fence stale workers. Windows behavior requires owner acceptance on the target Windows installation.

## 7. Event durability, replay and idempotency

Use an append-only journal with per-aggregate ordering, deduplication and explicit retention/redaction. State and event consistency requires a transactional outbox or a design with equivalent crash guarantees. Consumers must be idempotent and detect sequence gaps. Replay defaults to side-effect-free simulation; replay must not send messages, update packages, mutate the live repository or deploy. Persist authorization and action intent before protected side effects, then persist the outcome. If outcome persistence fails, mark the operation uncertain and require supervisor reconciliation before retry.

If telemetry is unavailable, the core conversation may continue with a degraded-health marker. Any write, repair, permission change or deployment that requires an audit record must stop when durable audit cannot be guaranteed. A bounded queue and backpressure policy prevent memory growth.

## 8. Network and secret broker

- Egress is disabled unless a capability explicitly allows a destination, port and protocol.
- Validate TLS and redirects; resolve and validate destination addresses at connection time to reduce DNS rebinding/SSRF risk.
- No arbitrary proxy, ambient credentials, credential-store enumeration or secrets in command-line arguments.
- Secret access uses short-lived, resource-scoped leases and a broker; the worker receives only the minimum value needed for one operation.
- Redaction happens before data enters model context and again before logs/events/export. Secret values are never used as correlation metadata.

## 9. Deployment and recovery invariants

1. Candidate code is prepared in a disposable staging area; the active version is immutable.
2. Verify signed release metadata, artifact hashes, compatibility and disk/rollback prerequisites.
3. Write a durable deployment journal before each irreversible phase.
4. Keep user data outside version directories; migrations are separately versioned and owner-approved where destructive.
5. Activate using a Windows-appropriate atomic pointer/switch and explicit flush ordering.
6. The independent supervisor reconciles interrupted states after process crash or reboot.
7. Commit only after bounded health checks; otherwise restore known-good.
8. Rollback never overwrites user data, secrets, character memory or audit evidence.
9. Repeated recovery failure enters safe mode and requests owner intervention.

Power-loss safety is a target property, not an assumption: validate with failure injection on the actual target filesystem.

## 10. Evaluation and autonomy policy

Maintain a versioned golden corpus of incidents, expected diagnoses/actions, adversarial repository/log instructions, malformed model/tool outputs, path attacks, dependency tampering and interrupted deployments. Replay deterministically with side effects disabled. Evaluate false repair rate, recurrence, rollback rate, diagnosis quality, time-to-detect/recover and regressions.

| Tier | Capability | Gate |
|---|---|---|
| 0 Observe | Read-only inventory, metrics, diagnostics | Safe read-only policy and redaction |
| 1 Recommend | Evidence-backed plan only | Evidence and uncertainty visible |
| 2 Owner-approved staging | Scoped edits/commands in isolation | Approval bound to plan/patch hash |
| 3 Approved low-risk repair | Individually allowlisted reversible repair | Repeated replay evidence, strict budgets, circuit breaker, post-check |
| 4 Deployment automation | Activation and rollback automation | Windows supervisor/sandbox/deployment acceptance; high-impact actions remain owner-gated |

Promotion is per capability and repair class, explicit, reversible and audited. Default posture is Tier 0/1.

## 11. Task ownership map

| Task | Architecture responsibility |
|---|---|
| KSE-00 | Verify repository facts, current storage/runtime, threat model and real integration points. |
| KSE-00.5 | Complete reference review, diagrams, decisions and architecture gaps; no production implementation. |
| KSE-01 | Freeze versioned contracts, event/policy semantics, capability model and schema evolution. |
| KSE-02 | Evidence-backed repository map and revision-pinned symbol/dependency index. |
| KSE-03 | Health probes, structured diagnostics, event producers and end-to-end correlation. |
| KSE-04 | Independent supervisor, policy enforcement boundary, ACI executor, Windows isolation and secret/network controls. |
| KSE-05 | Python coding agent, plan/patch workflow and ACI-only tool integration. |
| KSE-06 | Replay/validation pipeline, durable deployment journal, activation, rollback and power-loss tests. |
| KSE-07 | Repair Knowledge Base, evidence thresholds, allowlisted handlers and circuit breakers. |
| KSE-08 | Signed updates, dependency provenance, egress policy and secret-broker integration. |
| KSE-09 | Golden corpus, benchmark baselines, shadow evaluation and measured optimization. |
| KSE-10 | Durable event-driven orchestration, idempotency, single-writer fencing and resume. |
| KSE-11 | Windows acceptance, adversarial/fault-injection drills and per-capability autonomy sign-off. |

## 12. Open decisions that must be resolved from repository evidence

KSE-00/KSE-00.5/KSE-01 must record, not guess:
- Existing persistence technology and whether it can support event journaling/outbox safely.
- Existing PyO3 and local IPC facilities and whether they can serve the supervisor boundary.
- Windows packaging/installer/update entry points and whether immutable version directories are feasible.
- AppContainer compatibility for actual Kira tools; availability and operational cost of Windows Sandbox/Hyper-V.
- Required network destinations for model providers and update channels.
- Secret storage available on target systems and the safest broker integration.
- Retention, encryption and privacy constraints for diagnostics and repair evidence.

No new database, message broker, framework, sandbox package or IPC stack is approved by this document. Any such choice requires repository evidence, dependency/license review, threat analysis and owner approval.

## 13. Optimization decisions and complexity budget

The reference architecture is intentionally optimized for a single-user Windows desktop application, not a cloud fleet. The first implementation is a **modular monolith with isolated execution/recovery boundaries**.

| Area | Optimized decision | Reason / guardrail |
|---|---|---|
| Python runtime | Keep intelligence, planning, deterministic policy evaluation, ACI dispatch and orchestration in the existing Kira process as modules. | Avoid a second application, duplicated startup and cross-process overhead. Preserve module contracts and independent testability. |
| Rust runtime | One minimal independent Recovery Supervisor. | Security/recovery boundary must survive failure or compromise of editable Python runtime. Do not duplicate orchestration or LLM policy. |
| Worker lifecycle | On-demand isolated worker per approved job; batch related commands inside that job where safe. | Avoid one process per tool call while retaining disposable isolation and bounded resources. |
| ACI | Typed in-process Python facade; process crossing only for worker/supervisor. | Minimize IPC latency and schema duplication; keep authorization and audit on every action. |
| Persistence | Preserve existing stores. Add at most one isolated KSE operational store if repository audit proves current stores cannot meet isolation/transaction/backup needs. | Avoid both contaminating character memory and creating a database per subsystem. No assumption that SQLite is automatically correct. |
| Events | Durable KSE lifecycle/security journal only; bounded in-process transient dispatcher. | No full application event sourcing or mandatory message broker. Existing structured logs remain diagnostic logs. |
| Outbox | Use only for a proven atomic handoff between separately owned stores. | A single transaction is simpler when state and audit share one KSE store. |
| Repository intelligence | Revision-pinned, incremental, rebuildable symbol/dependency index; no vector database initially. | Deterministic symbol search first; add embeddings only if measured recall/latency needs justify it. |
| Concurrency | One active writer per repository; bounded parallel read-only analysis. | Avoid merge races, stale snapshots and duplicate external side effects. |
| Scheduling | Reuse existing Kira lifecycle/background facilities; no separate always-on scheduler in the initial desktop version. | Lower idle cost and fewer recovery states. |
| Observability | Correlation IDs in existing logs; bounded metrics in process. | Avoid a parallel logging/telemetry stack. |

### Explicit complexity ceilings

Initial topology is the existing Kira process + one independent Rust supervisor + zero or one on-demand worker per active execution job. No mandatory Kafka/RabbitMQ/Redis, Kubernetes, service mesh, vector database, cloud control plane, microservices, CQRS split or plugin marketplace.

Do not introduce an additional process, database, broker, dependency or daemon unless the design record states: (1) measured bottleneck or concrete security boundary, (2) expected benefit, (3) operational/upgrade owner, (4) Windows packaging and permission model, (5) failure and rollback behavior, and (6) owner approval.

Security boundaries are not optimization targets: the independent supervisor and isolated worker cannot be collapsed into the editable Python process merely to reduce complexity.




## 14. Repository-grounded component ownership

The KSE-00 baseline identifies the following existing integration points. This is a source-inspection map, not proof of runtime behavior on Windows.

| Existing owner | KSE integration | Constraint |
|---|---|---|
| `kira/main.py`, `kira/ui/bootstrap.py`, `kira/app/module_manager.py` | Lifecycle integration | KSE modules start/stop through existing application lifecycle; no second Kira app |
| `kira/config.py`, `settings_store.py`, `secret_store.py` (DPAPI) | Configuration and secret references | Never copy secret values into model context or KSE event payloads |
| `runtime_logging.py`, `kira_log_reader.py`, `dependency_health.py` | Diagnostics and health evidence | Reuse structured logs; add correlation metadata rather than a parallel log system |
| `kira/tools/registry.py`, `sysaccess.py`, `access.py` | Existing tool and access boundary | Adapt to typed ACI; verify all external content is marked untrusted |
| `tools/selfdiag.py`, `kira_log_reader.py` | Self-introspection | Read-only, bounded, revision-bound index |
| `kira/tools/selfgithub.py` | GitHub self-edit | Fixed repo/branch, exact diff approval, stale-head rejection |
| `update_kira.bat`, `rollback.bat`, PowerShell scripts | Update and recovery | Preserve current owner-driven update path until supervisor tasks prove safe replacement |
| Character-scoped memory/emotion services | Character data | KSE operational state must not be stored in character memory; preserve character_id isolation |

No target file should be edited solely from this table: the implementation task must re-fetch the current branch and verify the live symbol/file owner before changing it.

## 15. Detailed ACI request and result contract

A request is bound to a registered tool and an explicit scope. The minimum conceptual envelope is:

```text
ToolRequest {
  schema_version, request_id, tool_id, tool_version,
  actor_id, arguments, resource_scope,
  capability_ref, policy_decision_id,
  deadline, idempotency_key,
  correlation_id, causation_id
}
ToolResult {
  schema_version, request_id, status, error_code,
  safe_message, output_ref, evidence_refs,
  started_at, completed_at, correlation_id
}
```

Tool descriptors additionally declare input/output schema references, side-effect class, timeout ceiling, output ceiling, resource budget, cancellation semantics, idempotency class, audit class and sensitivity. Do not serialize secret values in either envelope. Stable result statuses are `SUCCEEDED`, `PARTIAL`, `DENIED`, `INVALID_REQUEST`, `TIMED_OUT`, `CANCELLED`, `CONFLICT`, `UNAVAILABLE`, `FAILED`, and `UNKNOWN_OUTCOME`.

Invocation order is fixed: validate schema → canonicalize resource → evaluate current policy → obtain exact-scope approval if required → issue bounded grant → execute → redact/limit result → persist required audit outcome. A changed plan or patch hash invalidates its approval. Retries require idempotency or a durable idempotency key.

## 16. Durable event, repair and deployment data

Event envelope minimum: `event_id, aggregate_type, aggregate_id, sequence, event_type, schema_version, producer, occurred_at, correlation_id, causation_id, sensitivity, payload_ref, idempotency_key`.

Only approvals, policy decisions, privileged tool intent/outcome, KSE workflow checkpoints, deployment phases and recovery outcomes are durable by default. Existing logs remain diagnostic. If an action's pre-action authorization/audit cannot be persisted, the protected action is denied. If its post-action outcome cannot be persisted, record `UNKNOWN_OUTCOME` when storage recovers and reconcile with the supervisor before retry.

Repair records are versioned and include fault signature, component/source revision/platform, evidence references, reproduction, confidence and calibration basis, preconditions, permitted action, patch hash, validation and regression references, rollback result, provenance, approval state and expiry. Lifecycle is `CANDIDATE → EVIDENCE_BACKED → OWNER_APPROVED/ALLOWLISTED → DEPRECATED/REVOKED`. One successful fix never grants autonomous authority.

Deployment journal phases are monotonic and persisted before transitions: `PREPARED → VERIFIED → SNAPSHOTTED → ACTIVATION_PENDING → ACTIVE_CANDIDATE → HEALTHY`; failure/uncertainty enters `ROLLBACK_PENDING → KNOWN_GOOD_ACTIVE → REPORTED`. Keep user data outside immutable version directories. The supervisor reconciles interrupted transitions after reboot; ambiguous state never counts as healthy.

## 17. Reference review outcomes and source notes

Review date: 2026-12-04. The review distinguishes architectural patterns from security evidence.

| Reference | Review finding | KSE decision |
|---|---|---|
| OpenHands SDK and its design/architecture docs | Typed composable agent/tool/workspace packages; application and agent server boundaries; optional local versus remote workspace modes | Adapt composability and separation; no mandatory Agent Server or distributed stack for a single-user desktop |
| SWE-agent / SWE-ReX | Agent reasoning can be separated from a replaceable execution interface and shell-session infrastructure | Adapt ACI/executor boundary; Windows isolation and security guarantees must be independently validated |
| Aider | Repository maps improve context selection; Git integration supports inspectable and reversible changes | Adopt revision-pinned symbol/dependency map and exact Git diff workflow; keep owner approval mandatory |
| AutoMaxFix | One ticket at a time, constrained patch contract, originating-signal verification and explicit report/rollback | Adapt conservative repair lifecycle; do not claim a test passed when owner verification was not run |
| RepairAgent | Research pattern for evidence-guided fault localization and patch iteration | Adapt only as workflow inspiration; research results do not certify production safety |

Primary review URLs:
- https://github.com/OpenHands/software-agent-sdk
- https://github.com/OpenHands/docs/blob/main/sdk/arch/design.mdx
- https://github.com/SWE-agent/SWE-agent
- https://github.com/SWE-agent/SWE-ReX
- https://github.com/Aider-AI/aider
- https://github.com/Noumenon-ai/AutoMaxFix
- https://github.com/sola-st/RepairAgent

## 18. Explicit non-goals and complexity ceilings

Initial topology: existing Kira Python process + one independent Rust Recovery Supervisor + zero or one on-demand worker per active execution job.

Not required for the first Windows desktop implementation:
- microservices, Kubernetes, service mesh or cloud control plane;
- mandatory Redis, Kafka, RabbitMQ or other message broker;
- full application event sourcing or CQRS;
- a vector database or embedding service before measured retrieval need;
- a second scheduler, provider gateway, settings system, permission engine or logging platform;
- one database per KSE subsystem or a permanent privileged worker.

Use existing persistence where its isolation, transactions, migration and backup semantics are adequate. If they are not, evaluate at most one dedicated KSE operational store; do not assume SQLite or a transactional outbox before inspecting the actual guarantees. A transactional outbox is justified only for an atomic cross-store handoff.

Any new process, store, dependency, daemon or external service requires a decision record containing measured need/security boundary, expected benefit, license and version, Windows packaging/permissions, failure/rollback plan and owner approval. Never reduce the supervisor or worker isolation boundary merely to optimize IPC.

## 19. Owner decisions and validation limits

Unresolved and intentionally not guessed:
1. Target Windows edition and availability of Windows Sandbox/Hyper-V.
2. Actual AppContainer compatibility of Kira's intended worker workload.
3. Transaction, backup, migration and ACL guarantees of the existing stores.
4. Feasibility and ACL configuration of a local authenticated named pipe for supervisor IPC.
5. Approved cloud-model data classes and permitted diagnostic/code excerpts.
6. Exact provider/update egress allowlist and secret-lease requirements.
7. Health-check thresholds and recovery time budgets on the owner's machine.
8. Whether any Tier 3 repair autonomy is ever enabled; default is disabled.

No Windows ACL, sandbox escape resistance, named-pipe security, power-loss safety, supervisor startup or deployment behavior is claimed as tested. These require owner-run Windows verification and adversarial/fault-injection acceptance.


---

# Source: `docs/KSE_CONTRACTS.md`

# KSE-01 — Architecture Contracts & Capability Model

**Status:** Contract v1 draft complete — static review only; owner verification pending  
**Branch:** `new-main`  
**Depends on:** KSE-00, KSE-00.5  
**Architecture source:** [KSE Reference Architecture](PLATFORM_ARCHITECTURE_REFERENCE.md)  
**Schema bundle:** [`kira/kse/schemas/v1/`](../kira/kse/schemas/v1/)

## 1. Scope and implementation boundary

This task formalizes the contracts required by the next KSE implementation tasks. It does not wire them into the live tool registry, start a supervisor, add a database, or change runtime permissions. JSON Schema Draft 2020-12 is the initial language-neutral wire/data contract. Schemas use only repository files and do not add runtime dependencies.

The existing tool registry remains the legacy execution surface until a later task implements an explicit adapter. Do not silently reinterpret existing `READ/ACTION/SENSITIVE` levels as KSE capabilities.

## 2. Schema package

| File | Contract definitions |
|---|---|
| `common.schema.json` | Identifiers, timestamps, evidence references, resource scopes and resource limits |
| `security.schema.json` | CapabilityGrant, PolicyDecision, ApprovalRecord, ToolRequest, ToolResult, SecretLease and SandboxExecution |
| `workflow.schema.json` | LifecycleState, HealthSnapshot, DiagnosticFinding, ChangePlan, PatchManifest, ValidationReport, DeploymentRecord and RollbackRecord |
| `evidence.schema.json` | EventEnvelope, RepairRecord and EvaluationResult |

All documents declare JSON Schema Draft 2020-12 and a stable v1 identifier. Breaking changes require a new schema major version and explicit migration. Additive optional fields may be introduced in a compatible v1 minor release; do not change the meaning or type of an existing field.

### Serialization rules

- UTF-8 JSON; no NaN or Infinity; timestamps are RFC 3339 date-time strings with an explicit timezone.
- Identifiers are opaque, non-secret, bounded strings. Do not encode tokens or user data in identifiers.
- Hashes use lowercase/uppercase hexadecimal SHA-256 strings; canonicalization algorithm must be fixed by the producer before hashing.
- Paths and destinations are canonicalized by the owning adapter; a schema-valid path is not an authorization decision.
- Unknown fields are rejected at security-sensitive boundaries (`additionalProperties: false`); a reader must never interpret an unknown capability as permission.
- Secret values are never schema fields. `SecretLease` contains a reference and scope only.
- Large or sensitive payloads are stored out-of-line and referenced through `EvidenceRef`; ordinary events carry metadata, not raw logs or secrets.

## 3. Lifecycle state machine

The common task lifecycle is:

`OBSERVED → DIAGNOSED → PLANNED → STAGED → AWAITING_APPROVAL → VALIDATING → READY → ACTIVATING → HEALTHY`

Terminal/exception transitions:
- Any state before activation may become `FAILED` or `CANCELLED` in the workflow record.
- `ACTIVATING` may transition to `ROLLED_BACK` after a failed health gate.
- `HEALTHY` is only reached from an independently observed health result, not from a successful write or process spawn.
- A transition must record actor, previous state, next state, timestamp, source revision, correlation ID and evidence reference.
- Illegal transitions are rejected. State changes use compare-and-swap/revision checks so stale workers cannot advance a newer task.

Deployment has its own monotonic journal phases in `DeploymentRecord`: `PREPARED → VERIFIED → SNAPSHOTTED → ACTIVATION_PENDING → ACTIVE_CANDIDATE → HEALTHY`; failure uses `ROLLBACK_PENDING → KNOWN_GOOD_ACTIVE → REPORTED`. A crash leaves a recoverable pending phase, never an implicit success.

## 4. Capability model

Capabilities are explicit enum values:
- `repository.read`
- `repository.stage_write`
- `process.execute_bounded`
- `tests.invoke` (owner-gated under current execution rules)
- `package.metadata.read`
- `update.download_approved`
- `deployment.activate`
- `recovery.execute`
- `network.egress`
- `secret.lease`

Each grant binds subject, capability, action, resource scope, limits, purpose, issue/expiry time, policy version, correlation ID and (when applicable) approval and exact plan hash.

No `allow_all`, wildcard capability, implicit admin mode or ambient credential is defined. A missing limit is not infinite permission; the policy must apply a safe configured ceiling. A grant is non-transferable and expires. The Rust Supervisor later validates grant integrity/signature, issuer, subject, operation, resource, expiry and bounds before process/deployment effects.

### Deterministic policy outcomes

Exactly one outcome:
- `DENY`
- `ALLOW`
- `REQUIRE_APPROVAL`

Deny precedence is absolute. Unknown actions, invalid schemas, expired grants, stale revisions, policy exceptions, missing audit persistence and unavailable enforcement all resolve to deny for protected operations. Policy decisions are immutable records, including policy version, matched rules, resource scope, reason code, expiry and correlation ID.

### Approval binding

An approval binds to:
- one actor;
- one decision and one canonical plan/patch SHA-256;
- explicit resource scope and approved action set;
- issue and expiry times;
- one-time consumption by default.

Changing the base revision, patch bytes, file list, arguments, destination, permissions, dependency set or requested capability invalidates approval. The model is never an approver and cannot mint or broaden a grant.

## 5. ACI request/result contract

`ToolRequest` is the normalized invocation envelope. The tool registry descriptor (documented in the reference architecture) additionally defines schema refs, side-effect class, deadline ceiling, output ceiling, resource budget, idempotency and audit class.

Execution sequence:

```mermaid
sequenceDiagram
  participant M as Model planner
  participant P as Deterministic policy
  participant O as Owner
  participant A as ACI adapter
  participant S as Supervisor / worker
  participant J as Durable audit
  M->>A: ToolRequest (untrusted intent)
  A->>P: Canonical request + current revision
  P-->>A: DENY / ALLOW / REQUIRE_APPROVAL
  alt Approval required
    A->>O: Exact scope + plan hash
    O-->>A: Approval or denial
    A->>P: Re-evaluate approved request
  end
  P-->>A: Decision + bounded grant
  A->>J: Persist authorization and intent
  J-->>A: Durable receipt
  A->>S: Execute bounded operation
  S-->>A: Typed result
  A->>J: Persist outcome / unknown outcome
  A-->>M: ToolResult (redacted, bounded)
```

Rules:
- Schema validation and path/argument canonicalization precede policy evaluation.
- Authorization and action intent are durably recorded before privileged side effects.
- Tool results are bounded, redacted and carry stable error codes and evidence references.
- Retries are permitted only for declared idempotent operations or with a durable idempotency key.
- If the outcome cannot be recorded, report `UNKNOWN_OUTCOME`; do not blindly retry.

## 6. Stable error taxonomy

| Error code | Meaning | Retry policy |
|---|---|---|
| `INVALID_SCHEMA` | Request or result violates its declared schema | Never retry unchanged |
| `UNKNOWN_TOOL` | Tool ID/version is not registered | Never retry |
| `POLICY_DENIED` | Policy denied the action | No retry without changed authorization context |
| `APPROVAL_REQUIRED` | Owner decision is required | Wait for owner; no side effect |
| `APPROVAL_STALE` | Plan/patch hash or base revision changed | Re-plan and re-approve |
| `GRANT_EXPIRED` | Grant is absent, expired or revoked | Re-evaluate; no automatic refresh |
| `RESOURCE_OUT_OF_SCOPE` | Path/destination/process exceeds scope | Never broaden scope automatically |
| `DEADLINE_EXCEEDED` | Operation exceeded deadline | Reconcile before retry if side effects may have started |
| `CANCELLED` | Cancellation accepted | Confirm process termination before resubmission |
| `REVISION_CONFLICT` | Repository head or file blob changed | Re-read, re-plan and re-approve |
| `AUDIT_UNAVAILABLE` | Required pre-action audit could not persist | Protected operation denied |
| `UNKNOWN_OUTCOME` | Side effect may have occurred but result is not durable | Supervisor reconciliation required |
| `SANDBOX_UNAVAILABLE` | Required isolation profile unavailable | Block; no silent downgrade |
| `SECRET_LEASE_INVALID` | Lease missing, expired, revoked or wrong audience | Deny; request owner authorization |
| `INTERNAL_FAILURE` | Unexpected adapter/runtime failure | Fail closed; preserve diagnostic evidence |

User-facing messages may be localized; error codes remain stable and language-neutral.

## 7. Event journal and transaction semantics

`EventEnvelope` has a unique event ID, aggregate ID and sequence, event/schema version, producer, timestamp, correlation/causation IDs, sensitivity and optional payload reference.

Durability classes:
- **Must persist:** approval, policy decision, privileged action intent/outcome, KSE task checkpoint needed for safe resume, deployment transition and recovery outcome.
- **Transient:** progress ticks, debug traces, high-frequency metrics and UI/voice events. These remain in bounded in-process telemetry or existing logs.

Consistency:
1. If KSE state and its required event share one transactional store, write both in the same transaction.
2. Use a transactional outbox only when an atomic state/event handoff crosses independently owned stores.
3. Consumers deduplicate by event ID and enforce per-aggregate sequence.
4. Replay is side-effect-free by default; command execution requires a new policy decision and approval.
5. If the journal is unavailable before a privileged action, deny it. If it fails after an action, record uncertainty and reconcile before retry.

No persistence technology is selected in this task. KSE-00 did not establish the current stores' full transaction, backup, migration or ACL guarantees.

## 8. Repair, sandbox, secret and evaluation records

- `RepairRecord` lifecycle: `CANDIDATE → EVIDENCE_BACKED → OWNER_APPROVED/ALLOWLISTED → DEPRECATED/REVOKED`. Evidence includes source revision, platform, fault signature, reproduction, preconditions, patch hash, validation, regression and rollback result. One successful repair is insufficient for promotion.
- `SandboxExecution` is an execution request, not proof of isolation. The supervisor must resolve profile to verified Windows controls; a missing profile blocks execution. Restricted token/Job Object alone is not labeled a complete sandbox.
- `SecretLease` carries secret reference, audience, scope, permitted operation and expiry only. Secret values never enter schema payloads, prompts, command lines or ordinary logs.
- `EvaluationResult` ties a scenario to corpus version, source revision, expected/observed outcome, evidence, metrics and a conservative autonomy gate. No evidence means no promotion.

## 9. Python/Rust ownership

| Contract family | Authoritative owner | Cross-boundary rule |
|---|---|---|
| Health, diagnostic, plan, patch, validation | Python KSE workflow | In-process typed data; no IPC |
| ACI descriptor/request/result | Python ACI registry/dispatcher | In-process except explicit worker call |
| Policy decision, approval, capability grant | Python deterministic policy; owner approves | Supervisor verifies grant integrity and scope, not LLM intent |
| Event envelope and repair knowledge | Python KSE persistence adapter | Supervisor emits bounded outcome metadata |
| Sandbox execution | Rust Supervisor | Authenticated local IPC; strict schema and limits |
| Secret lease | Existing DPAPI-backed store + narrow broker | Secret reference crosses; secret value only at authorized sink |
| Deployment/rollback | Rust Supervisor | Durable journal phases and idempotent reconciliation |
| Evaluation result | Python evaluation workflow | Evidence references, no privileged action |

No new process, framework, dependency or database is introduced by the contract definitions.

## 10. Compatibility and migration plan

- Existing `kira/tools/registry.py` levels (`READ/ACTION/SENSITIVE`) and `ToolResult` are not silently redefined. A future adapter maps legacy tools to explicit ACI descriptors one at a time.
- Existing `sysaccess` confirmation and audit behavior remains active until the new policy adapter has equivalent or stronger owner acceptance. No parallel permission engine is activated in this task.
- Existing structured logging remains the diagnostic log. KSE adds correlation IDs at integration points; it does not duplicate logs.
- Existing settings and DPAPI secret store remain authoritative. Contract v1 stores secret references only.
- Existing Python/Rust workspace and PyO3 crates remain unchanged. Rust Supervisor IPC contract is specified but not implemented here.
- Unknown schema major versions are rejected. A reader may accept compatible minor additions only where the schema explicitly permits them.
- Migrations must be forward-only or provide an explicit rollback plan; never mutate user/character data as part of a KSE contract migration.

## 11. Implementation handoff and verification

Next implementation work should:
1. Add schema-loading/validation adapter using existing dependencies or a standard-library implementation only if appropriate; any validator dependency requires separate review.
2. Implement immutable Python contract types/adapters without changing the legacy tool registry behavior.
3. Add schema conformance, malformed input, unknown field, expired grant, stale approval, duplicate event, sequence gap and idempotency fixtures.
4. Keep supervisor IPC and enforcement in the later supervisor task; do not simulate it in Python.
5. Add contract version and migration compatibility checks to the owner-run validation set.

Static review only. No tests, builds, CI, Windows execution, IPC, sandbox, database transaction or deployment checks were run.


## 10. Repair and update sequences

Repair remains approval-gated until the later repair/autonomy tasks. A repair record is evidence, not executable authority.

```mermaid
sequenceDiagram
  participant D as Diagnostics
  participant P as Repair planner
  participant G as Policy engine
  participant O as Owner
  participant A as ACI
  participant W as Isolated worker
  participant J as KSE journal
  D->>P: Finding + revision-bound evidence
  P->>P: Match candidate repair; check preconditions
  P->>G: Proposed action + exact patch plan hash
  G-->>P: DENY / REQUIRE_APPROVAL
  P->>O: Full diff, scope, evidence and rollback impact
  O-->>G: Approval bound to plan hash
  G->>G: Re-evaluate grant, expiry and resource limits
  G-->>A: Bounded capability grant
  A->>J: Persist decision and action intent
  J-->>A: Durable receipt
  A->>W: Execute staged repair under selected profile
  W-->>A: Patch/evidence result
  A->>J: Persist outcome and repair record
  A-->>D: Validation evidence; no implicit promotion
```

```mermaid
sequenceDiagram
  participant U as Update planner
  participant R as Repository source
  participant G as Policy engine
  participant O as Owner
  participant A as ACI
  participant S as Rust Supervisor
  participant J as Deployment journal
  U->>R: Read current revision and signed/hashed manifest
  R-->>U: Candidate metadata + immutable revision
  U->>G: Update plan, destination and requested capabilities
  G-->>U: DENY / REQUIRE_APPROVAL
  U->>O: Exact revision, diff, dependencies and impact
  O-->>G: Approval bound to manifest hash
  G->>G: Re-evaluate current head, scope, expiry and policy
  G-->>A: Bounded deployment grant
  A->>J: Persist intent and previous known-good revision
  J-->>A: Durable receipt
  A->>S: Stage, verify, snapshot and request activation
  S->>J: Record monotonic deployment phases
  S->>S: Health gate and recovery reconciliation
  S-->>A: HEALTHY or ROLLED_BACK with evidence
  A->>J: Persist final outcome
```

## 11. Module ownership and compatibility

| Contract / responsibility | Current or planned owner | Compatibility boundary |
|---|---|---|
| Legacy tool descriptors and invocation | `kira/tools/registry.py` | Keep existing `READ/ACTION/SENSITIVE` behavior unchanged; a future ACI adapter maps only explicitly reviewed tools |
| GitHub self-edit delivery | `kira/tools/selfgithub.py` | Existing fixed repository/branch and exact-file SHA preconditions remain; KSE policy must not bypass owner confirmation |
| KSE planning and diagnostics | `kira/kse/` (new, Python) | Typed in-process objects; no new process or IPC |
| KSE policy and approval records | KSE Python policy layer (future implementation) | Must not infer KSE grants from legacy tool access levels |
| Existing application settings | Existing settings service and current persisted format | No migration or rewrite in KSE-01; KSE configuration is additive and separately versioned when introduced |
| Structured diagnostics | Existing structured logging/diagnostic services | Reuse current logs as evidence references; do not duplicate log storage or copy secret-bearing message bodies |
| Worker isolation and deployment | Rust Recovery Supervisor (future task) | Only versioned, bounded IPC contracts cross the process boundary |
| Secret access | Existing DPAPI-backed secret store plus a narrow broker (future task) | Only opaque references and lease metadata cross contract boundaries; secret values remain at authorized sinks |

### Compatibility and migration rules

- KSE-01 introduces definitions only. It does not rewrite current settings, logs, tool descriptors, GitHub integration, user data or Rust IPC.
- Existing tool levels are not aliases for capabilities. A later adapter must use an explicit reviewed mapping and preserve confirmation behavior.
- Existing settings remain readable and writable by their current owners. KSE-specific settings, if later needed, use a separate versioned namespace and an additive migration with backup/rollback; no migration is performed here.
- Existing logs remain the diagnostic source. KSE stores only lifecycle checkpoints, approvals, privileged-action audit, deployment and recovery transitions; evidence references point back to logs.
- Python TypedDict declarations in `kira/kse/models.py` are static typing aids only. The JSON Schemas remain canonical. Neither typed annotations nor successful schema loading authorize an operation or replace instance validation.
- The schema loader uses only the Python standard library. A Draft 2020-12 validator may be integrated later only after dependency/license/version review and an explicit task decision.
- v1 readers reject unknown security-sensitive fields. Additive optional fields require an explicit v1 compatibility review; breaking semantic or type changes require a new major schema directory and migration path.


## Change planning (KSE-05.1)

The Python planner consumes a complete, revision-bound KSE-02 `IndexSnapshot`. A `SelfChangePlan` contains the base revision, snapshot ID, expected behavior, non-goals, compatibility risks, acceptance checks, rollback impact, dependencies, exact path operations, implementation steps, evidence references and mandatory owner approvals. Evidence references bind a tracked file SHA-256 to the exact source revision and optionally to an indexed symbol and line.

The plan's SHA-256 is calculated over canonical JSON. Revalidation checks the current revision, snapshot identity, file hashes, symbol references, path operations, capability list and approval gates. Missing or incomplete evidence blocks plan creation. Plans never authorize writes or execution; staging, patch generation and GitHub delivery are later tasks.


---

# Source: `docs/KSE_RECOVERY_SECURITY.md`

# KSE-04 — Recovery Supervisor Security Boundary

## Status

KSE-04 now has source implementations for the Windows SCM service, protected audit and trust-anchor storage, an untrusted staging area, immutable version materialization, active-pointer reconciliation, an AppContainer/Job Object worker backend, authenticated health/rollback operations, an administrator-only activation path, and a Kira startup/health gate. The service remains fail-closed for arbitrary process execution and direct file restore. This is not a verified production boundary: no Windows build, service installation, PowerShell execution or end-to-end Windows runtime test has been performed.

## Process and transport

The CLI provides `serve-stdio`, `serve-named-pipe`, `serve-named-pipe-with-protected-audit`, `service-run`, `client-health`, `client-activate <bundle-id>`, `client-rollback` and `client-report-healthy <bundle-id> <source-commit>`. The SCM service opens the protected audit/deployment state and validates the installer-provisioned Versions and Staging roots before reporting RUNNING. Its authenticated health response includes the active immutable version identity and path, or `null` when no version is active.

The service exposes `health`, `deployment.rollback` and `deployment.report-health` to the configured interactive-user SID. Candidate activation is available only through `deployment.activate` when the connected process token has enabled membership in the built-in Administrators SID; the server checks the actual named-pipe client PID and token, not a caller-supplied elevation flag. The CLI `client-activate` therefore requires an elevated PowerShell session. `process.execute`, `recovery.restore`, network egress and secret leasing remain denied.

The named-pipe transport retains its explicit client access mask, rejects remote clients, pins the service PID from SCM, verifies the exact `TokenUser` SID and checks Administrators membership separately for owner activation. IPC v1 remains bounded, challenge-response authenticated, direction-separated HMAC-SHA-256 and monotonic-sequence protected. No per-launch secret is placed in argv, environment variables or logs. The service uses a fresh authenticated pipe session for each client connection.

## Capability policy

- `health`: authenticated read-only service status and active-version metadata.
- `deployment.rollback`: restores the journaled last-known-good immutable version; if no baseline exists, clears the unbootstrapped pointer and falls back to the guarded compatibility worktree.
- `deployment.report-health`: accepted only when bundle ID and source commit match the current active pointer and the protected manifest verifies again.
- `deployment.activate`: administrator-token only; reads from the fixed untrusted Staging root, verifies the Ed25519 envelope against the owner-pinned trust policy and sequence/version floor, materializes an immutable version with signed provenance sidecars, journals the candidate and switches the pointer.
- `process.execute`, `recovery.restore`, network egress and secret leases: denied.
- Unknown operations: denied.

The AppContainer worker backend is implemented as a Windows API but is not connected to `process.execute`. It creates a unique AppContainer with no network capabilities, uses an explicit inherited-handle list, places the worker in a kill-on-close Job Object with one-process, CPU, memory and wall-time ceilings, and caps output, workspace bytes and file count. The package SID can write only inside its unique workspace; its DACL excludes `WRITE_DAC`, `WRITE_OWNER`, `WRITE_EA` and `WRITE_ATTRIBUTES`. This is a bounded low-risk worker profile, not a disposable VM or Tier-C isolation. The execution operation stays disabled until the owner verifies the backend on supported Windows versions and an authorized execution broker is wired in.

## Staging and path policy

The installer provisions `Recovery\Staging` as explicitly untrusted input: the interactive Kira account may create and modify staging files, while the service receives read-only access. AppContainer identities receive traverse-only access and cannot list or read staging. Activation accepts only a bundle ID, derives the staging directory name as `bundle-<SHA256(bundle_id)>`, opens the fixed `manifest.json` beneath that directory and never accepts an arbitrary filesystem path from IPC.

Relative paths reject absolute paths, drive prefixes, backslashes, NUL/control characters, traversal components, Windows-reserved device names, trailing dots/spaces and Win32-forbidden characters. The verifier caps manifest size, file count and total bundle size, rejects duplicate paths and reparse/hard-link inputs, and hashes each file. Materialization reads and hashes each source through the same open file handle used for copying; a changed file or digest mismatch fails closed.

## Recovery manifests

Manifest schema v1 records a bundle ID, full Git commit identifier, creation timestamp and relative file paths with lengths and SHA-256 digests. The fixed `recovery-manifest.sha256` file is read-only to the service and interactive user. The legacy `recovery-manifest.sha256` filename is retained, but its bytes are now the SHA-256 of the owner-provisioned `recovery-trust-policy.json`, not a per-release manifest digest. Its exact DACL is `D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;SERVICE_SID)(A;;GA;;;SY)`: Administrators can perform an explicit owner-approved rotation, while the service can only read it. The policy lists Ed25519 public keys, allowed stable/preview/recovery channels, minimum sequence and minimum release-version floors, supervisor minimum version and revoked key IDs. The policy itself is safe-handle opened, size-bounded and checked against its exact DACL. The loader accepts exactly 64 ASCII hexadecimal characters with no trailing newline/data, rejects reparse points, directories and hard links, and requires the configured service SID to be enabled in the current process token.

The combined Windows verifier loads this digest itself and returns an opaque `ProtectedVerifiedRecoveryBundle` proof. The service never accepts a digest supplied by model/IPC input. The trusted installer provisions the initial digest. Later owner rotations use `scripts/rotate_kse_trust_anchor.ps1 -ExpectedCurrentSha256 <old> -NewRecoveryTrustPolicySha256 <new> -NewRecoveryTrustPolicyPath <policy.json>` from an elevated session; the script validates and hashes the new policy, stops the service, replaces the policy bytes and digest together, restarts the service and checks health, restoring the old policy and digest if restart/health verification fails. The owner must advance the appropriate channel sequence/version floor before signing a newer release to prevent acceptance of older still-signed sequences.alth fails.

## Durable deployment journal and startup reconciliation

The service opens fixed, installer-provisioned `deployment-journal.ksej` and `active-version.txt` files under the protected Audit root. The journal is append-only, bounded, monotonically sequenced and hash-chained; each transition is synced before returning. Reopen validates the phase graph and refuses truncated, reordered or tampered records.

`WindowsDeploymentStore` materializes a verified bundle into `%ProgramData%\KiraKSE\Versions\bundle-<SHA256(bundle_id)>`. It writes the verified manifest, a supervisor-owned manifest.sha256 digest record, the detached signature envelope, the exact owner-pinned trust-policy snapshot and each manifest-listed payload file, hashes copied bytes, then applies protected DACLs to every file and directory. Rollback re-verifies new signed releases using the immutable signature and exact trust-policy snapshot stored with each version, so historical authenticity remains verifiable after current policy rotation. Releases installed before signed sidecars existed retain compatibility through their protected per-version manifest digest. SYSTEM/Administrators retain full access; the service and interactive Kira account receive read/execute only; Owner Rights is limited to `READ_CONTROL`. The service cannot edit an activated version. The parent Versions root permits the service to create new version directories but not rewrite or delete finalized version contents; immutable-version pruning remains an administrator operation. Startup rechecks the exact DACL tree and the active manifest identity before the SCM service reports RUNNING.

An elevated owner activation runs `client-activate <bundle-id>`. The service resolves the fixed staging path, loads the current trust anchor and policy, verifies the signed envelope, channel, sequence, platform/architecture and manifest/file digests, copies the signed metadata and payload into a new immutable version, appends `PREPARED → VERIFIED → SNAPSHOTTED → ACTIVATION_PENDING → ACTIVE_CANDIDATE` and syncs the active pointer. Existing version directories are never overwritten. Activation is denied unless the client process token has enabled Administrators membership.

The startup guard obtains active version metadata only through the authenticated service health response. It independently derives the expected version directory from the bundle ID, checks the reported path, rejects reparse-point roots/entrypoints and launches `kira\main.py` from the immutable version directory while using the configured Python interpreter. The Kira startup health signal must match the active source commit and process PID. The launcher waits through the configured crash window before sending `client-report-healthy`; the service then verifies that the report matches the current active pointer and re-verifies the immutable signed provenance (or the legacy per-version manifest digest for releases predating signatures) before journaling `HEALTHY`.

If Kira fails before that health commit, the launcher requests `client-rollback`. The service verifies the last durable known-good immutable version and restores the active pointer. If the first activation has no baseline, the journal marks the candidate abandoned, clears the pointer and returns to the guarded compatibility worktree. On service restart, interrupted activation is reconciled the same way. A corrupt journal, invalid DACL tree, missing known-good version or pointer mismatch blocks service readiness.

## Crash-loop and deployment state

The startup guard keeps the existing KSE-04A crash-loop policy. It launches an active immutable bundle only when the supervisor reports a verified active pointer; otherwise it uses the guarded compatibility worktree. It records the active bundle ID and launch revision in pending state, waits for the full crash window before marking a candidate `HEALTHY`, and asks the service to roll back on startup failure. A failed rollback or inconsistent recovery state writes `BLOCKED.json` and requires owner intervention. A post-crash-window runtime failure is logged but does not automatically roll back an already committed HEALTHY version.

## Required Windows installation plan

1. Build the Windows target and run `scripts/install_kse_supervisor.ps1 -SupervisorExePath <absolute-exe> -RecoveryTrustPolicySha256 <64-hex-owner-approved-policy-digest> -RecoveryTrustPolicyPath <owner-provisioned-policy.json>` from an elevated PowerShell session. The installer refuses an existing service or state directory; it creates the service SID, provisions Audit, Staging, Workers and Versions roots, pre-creates protected journals/pointer files and sets the exact DACLs.
2. Stage a signed recovery release under `%ProgramData%\KiraKSE\Recovery\Staging\bundle-<SHA256(bundle_id)>`, with `manifest.json`, `manifest.signature.json` and the manifest-listed files. The detached signature must match the current owner-pinned trust policy and bind the exact manifest bytes.
3. Rotate the trust policy and its pinned digest only through the elevated compare-and-swap rotation script. Do not rotate while an owner-approved activation is being validated.
4. From an elevated PowerShell session, run `kse-supervisor.exe client-activate <bundle-id>`. The service independently verifies the client token's Administrators membership; a normal Kira process cannot activate a release.
5. `scripts/startup_guard.ps1` obtains the active immutable path from authenticated health, launches Kira from that version and reports HEALTHY only after the startup signal and crash window. A failure before HEALTHY invokes service rollback; an unbootstrapped first activation falls back to the compatibility worktree.
6. The Kira UI does not elevate. The installer, trust-anchor rotation and activation are explicit owner-run elevated operations. `scripts/uninstall_kse_supervisor.ps1` removes SCM registration but deliberately preserves protected recovery assets.
7. The AppContainer worker API remains disconnected from `process.execute`; no model-generated process execution is enabled. A disposable VM/Tier-C profile is not implemented.

## Verification still required

Sixty-seven Rust test cases are currently authored across the supervisor crate, including protected storage DACLs, immutable version policy, deployment transitions, first-install fallback, admin-gated IPC and protocol/recovery behavior. None were executed. No Cargo check/build, Clippy, GitHub Actions, PowerShell parse/execution, Windows service installation, SCM lifecycle, named-pipe admin-token check, AppContainer execution, Job Object limit, version activation, Kira health-gate or rollback simulation has been run. KSE-04 source implementation is substantially complete, but acceptance still requires Windows build/runtime verification and owner-run installation/activation/recovery testing.

## Decision audit journal primitive

The Rust crate now includes a bounded append-only journal format (record schema 1.1). Each length-prefixed record is monotonically sequenced and contains the previous record's SHA-256 plus its own SHA-256 over the fixed record body. Reopening validates the full chain and rejects truncated, reordered or content-modified records rather than skipping them. This unkeyed hash chain detects accidental corruption and isolated modification; it is not an authenticity mechanism against an attacker able to rewrite the whole journal and recompute hashes. Appends call `sync_data` before returning success. Records contain only request/correlation IDs, operation, outcome and timestamp; request payloads and secret values are not persisted.

The protocol service now exposes `serve_stdio_with_audit_journal`, which accepts this journal and appends each decision before sending the corresponding authenticated response. If append or `sync_data` fails, the session ends without acknowledging that request. The ordinary `serve_stdio` entrypoint remains a compatibility path that returns the audit event in the response but does not persist it.

The journal API accepts an already-open file handle. On Windows, `windows_audit::open_protected_audit_journal(root, service_sid)` opens the fixed `supervisor-audit.ksej` file under an installer-provisioned directory using `OPEN_EXISTING`, verifies its exact pre-provisioned DACL through the opened file handle (without WRITE_DAC), and returns an `AuditJournal` after validating the existing record chain. Before touching the journal, the helper opens the directory itself with `FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT` and without `FILE_SHARE_DELETE`, rejects a reparse point/non-directory, and reads its DACL from that handle. It keeps this directory handle open until the fixed journal file has been opened and secured, preventing a rename/replacement between ACL validation and file open. The DACL must match the exact protected non-inheriting policy `D:P(A;;RC;;;OW)(A;;0x001200A1;;;SERVICE_SID)(A;;GA;;;SY)`: the service SID receives only traversal, listing, attribute-read, `READ_CONTROL` and `SYNCHRONIZE`; it receives no file-creation, delete, `WRITE_DAC` or `WRITE_OWNER` right on the directory. The trusted installer pre-creates the fixed journal file and assigns it its separate service write/audit DACL. A missing journal therefore prevents service startup instead of being silently recreated. Any additional or inherited ACE, missing owner-rights restriction, unprotected DACL or unexpected access mask fails startup closed. The installer must still secure every ancestor against untrusted rename/replacement and provision the root with that exact DACL; this helper does not create or repair the directory. The supplied SID must be a true `S-1-5-80-…` service SID and must be an enabled member of the current process token; the helper checks membership with `OpenProcessToken`/`CheckTokenMembership` before trusting the provisioned DACL. The file receives the service SID's explicit `0x0012019B` data/metadata + `READ_CONTROL` + `SYNCHRONIZE` mask and SYSTEM full access. The service deliberately has no `WRITE_DAC`; the installer is responsible for provisioning the exact DACL. An `OW` Owner Rights ACE grants only `READ_CONTROL`, removing the owner's implicit `WRITE_DAC` ability. The helper uses `OPEN_EXISTING`, `FILE_FLAG_OPEN_REPARSE_POINT` and `FILE_FLAG_WRITE_THROUGH`; it rejects reparse points, directories and files with multiple hard links. The file handle is opened with `FILE_SHARE_READ` only, preventing a second writer and delete/rename while it remains open. The helper never repairs or changes the audit file DACL at runtime; any mismatch fails service startup. `serve_named_pipe_with_protected_audit` is the convenience API that opens this journal and routes pipe responses through append-before-ack. The CLI now exposes `serve-named-pipe-with-protected-audit <name> <client-pid> <client-sid> <audit-root> <service-sid>` to call that path. It validates the service SID against the current process token and opens/validates the protected journal before accepting the named-pipe client; any failure stops startup. The older `serve-named-pipe` compatibility mode remains available but does not persist audit records. The production SCM service is installed through `scripts/install_kse_supervisor.ps1` and runs the `service-run` entrypoint under its dedicated virtual service identity. The standalone protected-audit CLI mode remains a compatibility path; it is not the production service host. No Windows ACL, token-membership, SCM, file-sharing or service lifecycle checks have been executed. Audit rotation/compaction and owner-run Windows service/launcher verification remain pending. Arbitrary process execution, direct restore, network egress and secret leasing remain disabled; candidate activation is restricted to an elevated Administrators token and rollback/health reports are authenticated service operations.

## IPC read behavior

The framed reader retries an interrupted first-byte read and distinguishes a clean end-of-stream from a truncated frame prefix. The remaining prefix bytes and payload are still read exactly; incomplete frames fail closed. Authenticated requests remain bounded by the 1 MiB frame ceiling.


## Windows API dependency

The Windows-only named-pipe, protected-audit, service, deployment and AppContainer modules use the workspace-locked Microsoft `windows-sys` crate at version 0.61.2, limited to Foundation, Security, Security/Authorization/Cryptography/Isolation, Storage/FileSystem, System/IO, System/JobObjects, System/Pipes, System/Services and System/Threading bindings. `System/IO` supplies `OVERLAPPED`, `GetOverlappedResultEx` and cancellation APIs; `System/Threading` supplies event creation and process-token lookup for verifying both the connected client SID and the supervisor service SID. The package was already present in `rust/Cargo.lock`; the change adds it as a target-specific direct dependency but does not introduce a new resolved package. Its license is MIT OR Apache-2.0. The service installer and trust-anchor rotation are source scripts only and have not been executed. Owner activation requires an elevated Administrators token; the Kira UI itself never elevates.


The client permission mask is derived from the pipe data/metadata read and write rights plus `READ_CONTROL` and `SYNCHRONIZE`. It intentionally omits the `FILE_APPEND_DATA` bit (0x4), which aliases `FILE_CREATE_PIPE_INSTANCE` for named-pipe objects. Do not replace this explicit mask with SDDL `GW` or `GENERIC_WRITE` without re-evaluating the pipe-specific access mapping. The `OW` ACE applies to the security descriptor's object owner; service identity and object ownership must be established by the trusted installer/launcher.

## Transactional deployment and pointer durability (KSE-06.2)

The pre-deployment gates, free-space budget, PREPARED-before-copy journal ordering, immutable snapshot materialization, health-gated commit and first-install rollback behavior are documented in [KSE-06.2 Deployment & Rollback](KSE_OPERATIONS_ACCEPTANCE.md).

The fixed active-version pointer now uses two 320-byte checksummed slots (640 bytes total). The service reads the pointer through the protected deployment-state opener, which enforces the v2 maximum size. Updates write and sync the inactive slot before replacing the older generation; the previous valid slot remains available if a write is torn. Legacy two-line pointers are accepted for migration. If neither slot validates, the pointer is treated as untrusted and the durable deployment journal controls startup reconciliation.

Before materialization, the supervisor also requires a manifest-listed `validation-report.json` bound to the exact source commit. The report must be OWNER_LOCAL/PASS and contain evidence-backed PASS results for all seven required KSE-06.1 baseline checks. The report file is re-hashed from a safe handle against its signed-manifest entry; missing, stale or incomplete evidence blocks activation. See [KSE-06.2 Deployment & Rollback](KSE_OPERATIONS_ACCEPTANCE.md).

The SHA-256 slot checksum is corruption detection, not a trust anchor. New deployment authenticity derives from the owner-pinned trust-policy digest, Ed25519 release signature, protected supervisor state, immutable payload hashes and exact Windows DACL validation. Pre-signature versions remain verifiable through their protected per-version manifest digest. See [KSE-06.2 Deployment & Rollback](KSE_OPERATIONS_ACCEPTANCE.md) for owner verification steps and the unrun Windows acceptance matrix.


## Signed release trust policy (KSE-08.1)

The protected `recovery-manifest.sha256` filename is retained for compatibility, but its value now pins the SHA-256 of the fixed `recovery-trust-policy.json` file. The policy contains Ed25519 public keys, per-key channel permissions, stable/preview/recovery minimum sequence and minimum release-version floors, a minimum supervisor version and a revocation list. The service reads it from the fixed protected audit directory through a safe file handle and checks its exact DACL and bounded size.

Every newly staged recovery candidate must contain `manifest.json` and detached `manifest.signature.json`. The signature binds the exact manifest digest, trust-policy digest, release channel/version/sequence, bundle ID, source commit, platform/architecture, supervisor compatibility interval and validity interval. Verification is performed before immutable materialization. Unsigned staging bundles are rejected.

The immutable version retains the signature and the exact trust-policy snapshot alongside `manifest.json` and `manifest.sha256`. New signed versions are reverified from this snapshot for rollback; versions installed before signed provenance existed retain compatibility through their per-version supervisor-owned manifest digest. A partial sidecar pair is rejected.

Installer provisioning now requires `-RecoveryTrustPolicySha256` and `-RecoveryTrustPolicyPath` (the former legacy parameter name remains an alias). Owner rotation uses `scripts/rotate_kse_trust_anchor.ps1` to validate and replace the policy bytes and pinned digest together, restart the service, verify its protected health profile and attempt restoration of the old pair on failure. The release authority must advance the channel's owner-pinned sequence/version floor for a new release before signing it; otherwise the previous floor remains the downgrade boundary.

The ordinary ZIP release inventory remains an allowlist/integrity manifest and is not automatically a signed KSE recovery artifact. No release private key is stored in this repository, and the external offline signer/release-pipeline integration remains a separate owner-controlled operation. See [KSE Trusted Releases](KSE_OPERATIONS_REPAIR_RELEASE.md) for the precise signed payload contract.


---

# Source: `docs/KSE_EXTENSION_DESIGN.md`

# KSE-14.2 — Controlled Extension Design & Supply-Chain Review

**Status:** Design complete for the extension-acquisition workflow; owner review required before any feature implementation.  
**Branch:** `new-main`  
**Scope:** Define the reusable design and approval path that turns a KSE-14.1 capability-gap report into a safe, reviewable extension proposal. This is a workflow design, not a claim that any new user-facing capability has been implemented.

## 1. Decision

Keep capability acquisition inside the existing Kira Python process as a modular KSE workflow. Reuse the current capability specification/analyzer, tool registry, KSE contracts, change planner, staged-patch service and owner-approved GitHub commit path. Do not add a service, daemon, database, broker, scheduler, IPC channel, Rust component or external platform for this workflow.

The extension pipeline is:

`REQUEST → SPECIFY → INVENTORY → GAP REVIEW → DESIGN → SUPPLY-CHAIN / THREAT REVIEW → OWNER APPROVAL → STAGED IMPLEMENTATION → VALIDATION → OWNER-APPROVED COMMIT`

A model may prepare the request and design, but it cannot approve the extension, grant permissions, add dependencies or commit its own change.

## 2. Existing interfaces to reuse

| Concern | Existing source | Use and boundary |
|---|---|---|
| Request contract | `CapabilitySpec` in `kira/kse/capability_gap.py`; KSE v1 workflow schema | Preserve the bounded inputs, outputs, operations, data scope, permissions, external services, dependencies, threats and acceptance criteria. |
| Existing capability inventory | `ToolRegistry.all()` via `CapabilityGapAnalyzer` | Read registered tool metadata only. Never invoke candidate handlers during gap analysis. |
| Gap report | `CapabilityGapReport` | Treat lexical matches as triage evidence, not proof that a tool is semantically equivalent or safe. |
| Change design | KSE-05.1 `SelfChangePlanner` | Bind proposed file operations and acceptance checks to the exact indexed revision and evidence. |
| Staging and diff | KSE-05.2 `StagedPatchService` | Use the supervisor-provisioned disposable worktree; do not modify the live source tree. |
| Workflow/audit | KSE-05.3 lifecycle and audit contracts | Persist explicit state transitions and redacted audit metadata through the existing owner. Do not create a second journal. |
| Commit delivery | KSE-12 GitHub self-maintenance | Use the fixed repository/branch and exact-diff owner approval. No alternate branch, local source write or force-push. |
| Policy and recovery | KSE-01 contracts; KSE-04 independent supervisor | Reuse capability grants, deterministic policy, bounded worker and recovery boundary. This design does not bypass their availability or acceptance gates. |

Do not infer authorization from a schema-valid request, a positive lexical match, or an earlier approval. Approvals bind to the exact design/plan/diff digest and become stale when the base revision, paths, permissions, dependency set or patch changes.

## 3. Gap decision rules

- **NEEDS_CLARIFICATION:** stop. Return the missing operations, inputs/outputs or acceptance criteria. Do not invent a feature scope.
- **REUSE_CANDIDATE:** inspect the actual matched tool contract, handler and permission boundary. Prefer reuse; do not build a duplicate from the lexical score alone.
- **PARTIAL_REUSE:** map every requested operation to an existing tool or an explicitly missing operation. Consider composition only when the combined side effects and permissions are fully declared.
- **POTENTIAL_GAP:** this is not proof of absence. Confirm that the inventory is complete for the relevant runtime, inspect the likely semantic equivalents, and get an explicit owner request before designing a new module.

An incomplete, stale or unavailable inventory cannot justify a new capability. Preserve the analyzer's `NOT_IMPLEMENTED` status until a capability has actually been implemented and verified.

## 4. Required extension design record

Every future extension proposal must contain all of the following before implementation:

1. **Identity and provenance:** request ID, gap-report ID, source revision, author/agent, date and correlation ID.
2. **User outcome:** one measurable outcome, trigger, explicit non-goals and acceptance criteria.
3. **Reuse analysis:** candidate tools, their exact contracts, operation coverage, rejected alternatives and reason a new module is necessary.
4. **Module boundary:** Python/Rust owner, intended package/module, public typed interface, caller, lifecycle owner and dependencies on existing KSE contracts.
5. **Data boundary:** exact data classes read/written, retention, privacy classification and character isolation. User conversations, memory, settings, identity/personality, credentials and provider secrets are excluded by default.
6. **Capability request:** exact action, subject, resource scope, limits, duration, purpose and whether owner approval is required. No wildcards or ambient permissions.
7. **External-service request:** provider, hostname/API, protocol, data sent/received, authentication method, secret reference, redirect policy, rate/usage limits and failure behavior. Omit the entire section when no external service is needed.
8. **Supply-chain record:** each direct and transitive dependency, exact version, source/index, SPDX license, maintenance status, known vulnerability review, platform wheels/native components, integrity hashes and lock-file impact.
9. **Threat assessment:** untrusted inputs, prompt/repository injection, path and link attacks, data/secret exposure, privilege boundaries, dependency compromise, network abuse, denial of service and rollback failure.
10. **Failure and recovery:** timeouts, offline behavior, partial writes, cancellation, stale revisions, migration recovery, health gate and known-good fallback.
11. **Windows packaging:** CPython target, architecture, wheel/native requirements, exact release-allowlist additions, installer behavior and owner-only runtime checks.
12. **Validation plan:** contract/schema, unit, integration, adversarial, package-build and owner-Windows checks with expected evidence.
13. **Approval list:** every new permission, account, dependency, data scope, network route, migration and destructive effect that requires an explicit owner decision.

A missing field is a blocker, not an invitation for the model to guess.

## 5. Permission and data policy

**This design requests no new permission.** The workflow is read-only while it specifies and assesses a request. It must not enumerate secret stores, read private conversation content, copy user data into a prompt, execute tools, install packages, create accounts, access a new network destination, elevate privileges or change system policy.

If a future extension requires a permission, it must request the narrowest capability for one action and resource, with a bounded lifetime and resource limits. A denied or unanswered request remains denied. The extension cannot expand its own grant or reuse a grant issued for another plan.

Operations involving user-authored files, conversation history, memory, character identity/personality/preferences, secrets, migrations or deletion require separate, explicit owner approval. Character-scoped data must carry and enforce `character_id` for `kira`, `ren` and `mika`; no shared mutable character state is permitted.

## 6. Dependency, license and provenance review

**No new runtime or development dependency is proposed by this design.** No package was installed, vendored or copied, and no upstream implementation is adopted. Architecture references in the KSE reference document remain pattern references only.

Repository facts relevant to a future proposal:

- The repository's `LICENSE` declares original Kira materials proprietary and all rights reserved; third-party components remain subject to their own notices and licenses.
- Core runtime dependencies are declared in `requirements.txt`; optional feature groups use separate `requirements-*.txt` files.
- `constraints.txt` records supported direct compatibility pins. The documented resolver generates platform/Python-specific transitive locks with hashes for Windows x86-64 and CPython 3.11/3.12.
- A future dependency must be justified against the standard library and already-installed packages first. Its direct and transitive versions, source, license, vulnerability status, maintenance, Windows wheel/native-code impact and hashes must be reviewed. Lock inputs must be changed through the existing lock-generation workflow, never by hand-editing generated locks.
- Unknown, incompatible or unacceptable licensing, unverifiable artifacts, an unpinned VCS/source dependency, unresolved vulnerability or unavailable supported Windows wheel blocks approval.

No candidate-specific third-party license conclusion is claimed because no concrete package is requested or proposed.

## 7. Windows packaging and deployment findings

The release builder uses an **exact-file allowlist**, not an automatic package-directory inclusion rule. The current `scripts/release-allowlist.json` contains no `kira/kse/` entries. Therefore the KSE source package and its schema files are not currently selected by that release allowlist. This is a concrete packaging blocker for shipping a runtime extension that imports them.

Before any KSE feature is included in a Windows release, its required runtime Python files and schema resources must be explicitly added to the allowlist and validated through the existing release-manifest/build path. Add only the required files; do not allowlist the entire repository or tests/docs as runtime payload. The installer must keep user data outside immutable application versions.

Target compatibility remains Windows 11 x86-64 with CPython 3.11 and 3.12. A Python-only extension should remain in-process and add no native binary. If a native component is genuinely required, that is a separate architecture and supply-chain decision with both target wheels/build paths, signatures/hashes, packaging, uninstall and rollback reviewed first.

No release allowlist or installer change is made in KSE-14.2; those changes belong to the concrete, approved delivery task.

## 8. Persistence, migration and rollback

Default: no new persistent state and no schema migration. Use the existing workflow/audit contracts for proposal lifecycle; do not create a second task database or event store.

If an approved extension later needs durable state, its plan must define schema version, owner, migration preconditions, backup evidence, forward migration, compatibility window, recovery from partial migration and tested rollback. User data and character memories are never part of an application-binary rollback. Deployment must use the KSE-04/06 supervisor path and keep the previous known-good version until the health gate passes. If the required supervisor/transactional deployment capability is unavailable, the extension cannot be activated.

## 9. Threat and failure assessment

| Threat / failure | Required control | Fail-closed result |
|---|---|---|
| Prompt injection in user text, repository files or tool metadata | Treat all content as untrusted data; owner-controlled scope and policy | No permission or plan changes |
| False gap from lexical matching | Inspect actual contracts; require complete inventory and owner request | Reuse, clarify or report; no duplicate implementation |
| Dependency confusion / compromised package | Exact source/version, hashes, transitive lock, license and provenance review | Reject dependency and preserve current environment |
| Secret or private-data exposure | No secret values in schemas, prompts, diffs, events or logs; explicit data scope | Block the proposal |
| Path traversal / link substitution | Exact path allowlist and supervisor-provisioned staging; canonicalization at owning adapter | Reject plan or staging |
| Stale branch or changed source | Revision-bound plan and compare-before-commit | Re-read and re-approve; never overwrite another writer |
| Missing Windows package file or incompatible wheel | Exact release allowlist and target-specific build verification | Do not release or activate |
| Partial migration or failed update | Verified backup, durable deployment journal, health-gated activation and known-good rollback | Restore application version; preserve user data; request owner intervention if state is uncertain |

## 10. Delivery sequence and gates

1. Receive an explicit owner request and create a complete KSE-14.1 `CapabilitySpec`.
2. Run read-only inventory/gap analysis and inspect matched tool contracts.
3. Produce the complete design record in this document's required format, including permissions, data, supply chain, packaging, threats, tests and rollback.
4. Obtain owner approval of the design and each requested permission/dependency before code is written.
5. KSE-14.3 may then prepare a revision-pinned plan and exact staged diff through KSE-05; validate the diff and show it to the owner.
6. Deliver only through the existing KSE-12 exact-diff approval and fast-forward-only commit path to `new-main`.
7. Update the installed copy through the owner-controlled update flow; require supervisor health/rollback evidence before declaring success.

Any change to scope, dependency set, permission, data scope, base revision or patch digest invalidates the relevant approval.

## 11. Current decision record

| Item | Decision |
|---|---|
| Extension designed | Controlled capability-acquisition workflow around existing KSE-14.1/05/12 contracts |
| New user-facing capability | None selected; no concrete gap/request was supplied for this design task |
| Runtime language/process | Existing Python process; no new process or Rust code |
| New dependencies / licenses | None; no license or installation action required |
| New permissions / external accounts / network routes | None requested |
| Persistence / migration | None |
| Windows release | Blocked for KSE runtime until exact KSE files and schemas are explicitly allowlisted and release-verified |
| Implementation | Not started; requires a concrete owner-requested capability and approval of its design |
| Verification | Source/metadata review only; no tests, package build, Windows runtime or deployment tests run |

This design is intentionally conservative: it makes the extension pathway actionable without inventing a feature, granting authority or adding supply-chain risk. KSE-14.3 remains the delivery task after an owner-approved capability request exists.


---

# Source: `docs/KSE_VALIDATION_PIPELINE.md`

# KSE-06.1 — Validation Tiers & Machine-Readable Reports

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/validation.py`  
**Wire contract:** `kira/kse/schemas/v1/workflow.schema.json` → `$defs.ValidationReport`  
**Typed contract:** `kira/kse/models.py`

## Execution boundary

The validation registry is declarative. It records exact proposed commands and accepts owner-/supervisor-supplied results; it does not spawn processes, import the project under test, invoke tests, install packages, or contact the network. A later execution adapter must require an explicit `process.execute_bounded` / `tests.invoke` capability and policy approval. Owner-only hardware checks are manual and have no command string.

Command text is a reproducibility label, not permission to execute. The report stores short summaries and evidence references, not raw stdout/stderr, prompts, credentials, or environment dumps. Raw output belongs in separately bounded, access-controlled evidence storage and should be referenced by digest.

## Validation tiers

| Tier | Baseline check | Proposed command / evidence |
|---|---|---|
| STATIC | `static.diff_check` | `git diff --check` |
| IMPORT_SYNTAX | `python.compileall` | `python -m compileall -q kira` |
| FOCUSED_TESTS | `kse.focused_tests` | `python -m unittest discover -s tests/kse -p "test_*.py"` |
| REGRESSION_TESTS | `python.full_tests` | `python -m unittest discover -s tests -p "test_*.py"` |
| PACKAGE_BUILD | `python.dependency_consistency` | `python -m pip check` |
| PACKAGE_BUILD | `rust.workspace_check` | `cargo check --manifest-path rust/Cargo.toml` |
| OWNER_HARDWARE | `windows.owner_smoke` | Owner-run Windows startup, hardware, voice and data-preservation evidence; no executable command |

The registry may be extended with task-specific checks, but check IDs must remain unique and stable. A command is never inferred from an arbitrary model-provided string. New command definitions require code review and an explicit policy/execution adapter.

## Result semantics and promotion

Each expected check is always emitted in the report. If no result is supplied, its status is `NOT_RUN`; absence of output can never become `PASS`.

- `PASS`: the check completed successfully and has at least one evidence reference.
- `FAIL`: the check completed and failed. Any failure makes the report fail.
- `BLOCKED`: execution could not proceed due to a prerequisite, permission, environment or toolchain barrier.
- `NOT_RUN`: no execution result was supplied.
- `INCONCLUSIVE`: execution produced no defensible pass/fail conclusion.
- `WAIVED`: an optional check was explicitly waived with a reason. Mandatory checks cannot be waived.

Every check carries its tier, mandatory flag, owner-only flag, exact command label (when applicable), bounded detail, evidence references, optional exit code and duration, and optional start/end timestamps. A waiver reason is serialized only for `WAIVED`.

Overall report aggregation is deterministic:
1. Any `FAIL` → `FAIL`.
2. Any mandatory `BLOCKED` → `BLOCKED`.
3. Any mandatory `NOT_RUN` → `NOT_RUN`.
4. Any mandatory `INCONCLUSIVE` → `INCONCLUSIVE`.
5. Otherwise → `PASS`.

A mandatory `WAIVED` result is rejected when building the report. Optional blocked/not-run/inconclusive results remain visible without silently changing their status; optional failures still fail the report. Promotion is allowed only when the overall report is `PASS`. The current default registry marks all baseline checks mandatory, including the owner-only Windows check; a release can therefore not be promoted until the owner supplies its evidence or an explicitly optional policy is defined for that release.

## Compatibility

The schema extension is additive: new check metadata fields are optional for older v1 report readers, and `WAIVED` is an additional per-check enum value. Existing overall report statuses and required top-level fields are unchanged. Readers that enforce enums must be updated before they consume reports containing `WAIVED`. Security-sensitive readers must reject unknown tier values and must not treat absent `mandatory` metadata as permission to promote; the producer-side registry always emits it.

## Verification boundary

Regression-test source is in `tests/kse/test_validation.py`. It covers tier coverage, implicit `NOT_RUN`, evidence-required passes, optional waiver, mandatory-waiver rejection, mandatory blocking, failure aggregation, unknown IDs, duplicate definitions and schema metadata. Tests, builds, command execution and GitHub Actions were not run by the implementation agent, in accordance with the tracker owner-verification policy.

## Deployment evidence handoff (KSE-06.2)

A candidate bundle must include `validation-report.json` as a manifest-listed payload file. The report bytes are re-read through a safe file handle and checked against the exact manifest length and SHA-256 before the supervisor considers activation. The report is therefore bound to the owner-trusted candidate manifest; a separately supplied or model-asserted status is not accepted.

For deployment, the report must:
- use schema `1.0`, mode `OWNER_LOCAL`, and aggregate status `PASS`;
- set `source_revision` to the exact 40- or 64-character candidate source commit;
- include all seven default baseline checks (`static.diff_check`, `python.compileall`, `kse.focused_tests`, `python.full_tests`, `python.dependency_consistency`, `rust.workspace_check`, `windows.owner_smoke`) as mandatory and `PASS`;
- attach at least one well-formed evidence reference to every passing check; the Windows hardware check must be `owner_only=true` and tier `OWNER_HARDWARE`.

A missing report, stale source revision, failed/incomplete mandatory check, missing evidence, non-owner-local mode, or incompatible schema blocks activation before immutable materialization begins. The owner creates and includes this report only after carrying out the required local verification; the KSE validation registry itself does not execute commands.


---

# Source: `docs/KSE_WORKFLOW_LIFECYCLE.md`

> 2026-12-08: the `WorkflowLifecycle` state machine below was retired (HNS-168). Pause/cancel/recovery are the orchestrator's; staged-patch cleanup, owner diff handoff and the orphan sweep are in `kira/harness/kse_cleanup.py`. `AuditJournal` is unchanged.

# KSE-05.3 — Audit, Lifecycle & Safe Cancellation

## Scope and trust boundary

\`AuditJournal\` and \`WorkflowLifecycle\` provide an append-only, per-workflow JSONL journal and a resumable state machine. They are metadata/audit services only. They do not execute tools, apply patches, activate a local installation, or create a GitHub commit. Final delivery remains the responsibility of KSE-12.

Each event records the provider/model labels, prompt and template versions, pinned source revision, correlation/workflow IDs, patch SHA-256 values, and tool-call identifiers/statuses. Tool arguments and results are never stored: the journal records canonical SHA-256 digests only. Details are bounded and secret-redacted. Each record contains a sequence number, previous-record hash, and its own SHA-256 hash; verification fails closed on truncation, reordering, tampering, or a broken chain.

The journal is created with restrictive file permissions where supported and refuses symbolic-link paths. A single lifecycle writer per workflow is required; the in-process lock does not claim cross-process serialization. The hash chain detects accidental or unauthorized edits but is not a hardware-backed signature or a defense against an attacker who can rewrite the entire journal and recompute every hash.

## Lifecycle

Allowed states are \`CREATED\`, \`RUNNING\`, \`PAUSED\`, \`CANCEL_REQUESTED\`, \`CANCELLED\`, \`COMPLETED\`, and \`FAILED\`. Invalid transitions are rejected without appending an event. Tool-call recording and new patch attachment are permitted only while running. Pause stops further recorded work; resume returns a paused workflow to running.

Cancellation first records \`CANCEL_REQUESTED\`, then removes only the identified staged-patch artifact under the caller-provisioned Git worktree. Cleanup verifies the worktree marker, patch ID/manifest identity, path components, absence of links/junctions, expected artifact layout, and resource bounds. Audit history is retained. If cleanup is blocked, the workflow remains \`CANCEL_REQUESTED\` so an owner or supervisor can retry; it is never reported as cancelled prematurely.

On restart, an interrupted \`RUNNING\` workflow is recovered as \`PAUSED\`. An unhanded-off staged patch is cleaned before recovery completes; if cleanup is blocked, the pause is recorded with an explicit cleanup-blocked event. An interrupted cancellation retries cleanup and reaches \`CANCELLED\` only after successful cleanup. An owner-handoff patch is retained for review rather than silently deleted.

## Owner diff handoff and delivery

\`attach_patch()\` verifies the KSE-05.2 artifact and records its digest. \`owner_diff_handoff()\` returns the complete unified-diff export path and manifest path, and records that owner approval is required. Handoff does not approve or activate anything. The full diff remains available for inspection/export before any activation decision.

KSE-05.3 intentionally does not implement a local install or activation operation. KSE-12 must perform final delivery as a GitHub commit after the owner-controlled review and required validation gates.

## Example

\`\`\`python
journal = AuditJournal(audit_path, workflow_id=workflow_id)
workflow = WorkflowLifecycle(
    journal=journal,
    source_revision=base_revision,
    correlation_id=correlation_id,
    staging_worktree=supervisor_worktree,
    provider=provider_name,
    model=model_name,
    prompt_version=prompt_version,
    template_version=template_version,
)
workflow.start()
workflow.record_tool_call(
    tool_id="repository.read",
    status="SUCCEEDED",
    arguments={"path": "kira/module.py"},
    result={"content": source_text},
)
workflow.attach_patch(staged_artifact)
handoff = workflow.owner_diff_handoff(staged_artifact)
# Present handoff["diff_path"] and handoff["manifest_path"] for owner review.
# Only KSE-12 handles GitHub delivery; this lifecycle does not activate the patch.
\`\`\`

Tests are authored in \`tests/kse/test_workflow_lifecycle.py\` and are not run by this task unless the owner explicitly authorizes execution.
