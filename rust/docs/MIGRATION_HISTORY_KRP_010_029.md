# Rust Migration History — KRP-010 to KRP-029

This is a compact historical map of the Rust migration workstreams. It replaces the three large task-range archives and the older handoff log. It is not an active task tracker.

**Current architecture:** [repository architecture](../../docs/ARCHITECTURE_REFERENCE.md) · [Rust architecture](../ARCHITECTURE.md)  
**Current task status:** [root PROJECT_TRACKER.md](../../PROJECT_TRACKER.md)

## 1. Migration scope

The migration program moved application ownership toward a single Rust Host and Application Runtime, typed domain ports, one versioned UI/Core bridge and domain-owned persistence. The intended production path is React/TypeScript → Tauri 2 → Rust Host → Application Runtime → domain crates.

The migration is divided into three technical groups:

| Range | Main area | Workstreams |
|---|---|---|
| KRP-010–016 | Core, contracts and runtime foundations | Workspace/dependency audit; shared kernel contracts; Application/domain boundaries; composition root and lifecycle; Harness consolidation; durable run state |
| KRP-017–024 | Character and product domains | Identity/session authority; Chat/context/provider routing; Capability/ACI broker; Settings/Secrets; Memory/Emotion Runtime; Voice Runtime; Vision/capture; Research |
| KRP-025–029 | Execution and assurance | Kode execution; Diagnostics/health/supervision; Python application authority and Brain/Reflection; domain parity; reliability/performance |

## 2. Cross-cutting decisions

- **One Runtime authority:** startup, service construction, request lifecycle and shutdown are composed once. Domain crates do not create parallel runtimes or schedulers.
- **Ports inward, adapters outward:** Application defines typed contracts; Host owns concrete filesystem, database, process, device, provider and OS adapters.
- **Identity is explicit:** character, session, conversation, run and resource scope are validated at every cross-domain boundary. Kira, Ren and Mika state must remain isolated.
- **One state owner per domain:** Chat, Memory, Emotion, Settings, Research and provider routing keep separate durable contracts. Read models/projections do not become duplicate writers.
- **Typed capability execution:** tools use a central catalogue, capability policy, bounded execution and owner approval for elevated/protected actions. No model-controlled raw shell or implicit credential inheritance.
- **Lifecycle is deterministic:** cancellation, deadlines, finalization, panic containment, worker cleanup, event ordering and persistence recovery are explicit states.
- **Versioned UI/Core contract:** commands, events, errors and payload limits come from the canonical schema and generated TypeScript.
- **Evidence is scoped:** authored tests, source inspection, executed Rust/UI tests, Windows acceptance and owner waivers are separate evidence classes.

## 3. Domain migration map

### Core and Harness
KRP-010–016 examined the Rust workspace graph, kernel identity/time/error/event contracts, Application/Domain boundaries, composition root, single Harness execution authority and durable RunStore behavior. The intended outcome is a thin Host composition boundary and transport-neutral application contracts.

### Identity, Chat and capabilities
KRP-017 established character/session/conversation authority and cross-character isolation. KRP-018 mapped Chat request ownership, context assembly and provider routing. KRP-019 consolidated capability catalogue, authorization, approval and execution broker semantics. These contracts must preserve request identity, bounded payloads, typed terminal outcomes and cancellation.

### Settings, Memory and Emotion
KRP-020 defined Settings/Secrets ownership and migration constraints; the maintained contract is [Settings and Secrets Architecture](../../docs/SETTINGS_SECRETS_ARCHITECTURE.md). KRP-021 integrated Memory and Emotion under one Runtime lifecycle, preserving their distinct stores and per-character scope. Persistence migration must preserve existing user data and fail closed on corrupt or ambiguous state.

### Voice, Vision and Research
KRP-022 covers Voice Runtime, device ownership, ASR/TTS/live transport boundaries and shutdown. KRP-023 covers Vision/Eye capture, privacy, capture budgets and Game Mode policy. KRP-024 covers Research sessions, repository ports, persistence and provider/network boundaries. Hardware-dependent voice/capture checks require the actual supported Windows environment.

### Execution, diagnostics and parity
KRP-025 covers Kode workspace/process execution and approval. KRP-026 separates application diagnostics, maintenance workflow and the trusted recovery boundary. KRP-027 moves Brain/Reflection policy and state behind typed Runtime ownership. KRP-028 records cross-domain Host/IPC parity and character isolation. KRP-029 covers reliability, resource instrumentation and performance acceptance.

## 4. Earlier KR handoff archive

The former handoff log records earlier foundation work before the KRP task sequence, including:

- Strict character identity/profile contracts and cross-process isolation.
- Memory lifecycle, expiry/retention, recall metadata, tokenizer parity and snapshot/restore behavior.
- Emotion transition and timestamp validation, self-model and behavior-policy contracts.
- Python/Rust shadow comparison, rollout flags, failure handling and rollback scaffolding.

These older KR-01–KR-10 handoffs are superseded planning history. They are retained here only as context for why later KRP tasks introduced stricter contracts and acceptance gates. Do not reopen an old handoff as a new task without checking the active tracker and current source.

## 5. Acceptance checklist

For any migration slice, verify:

1. One authoritative owner and explicit inward-facing contract.
2. No forbidden dependency from Application/domain code to UI, Tauri, Win32 or concrete adapters.
3. Character/session/run isolation and compatibility behavior.
4. Normal, failure, cancellation, restart and recovery paths.
5. Bounded storage, migration, backup and rollback behavior.
6. Rust format/check/test/Clippy and relevant UI contract/typecheck/build gates.
7. Windows-specific build, device, installer, credential and persistence acceptance where applicable.
8. Exact commit, environment, commands and results recorded in the root tracker.

## 6. Status warning

The source archives contain plans, implementation handoffs, authored tests, partial test runs and owner-only gates from different dates. They sometimes record work as source-complete while explicitly leaving tests unexecuted. This document intentionally does not copy those historical status labels. Current implementation and test status must be taken from the root tracker and fresh evidence.

## 7. خلاصهٔ فارسی

این سند تاریخچهٔ مهاجرت Rust از KRP-010 تا KRP-029 را در یک مرجع نگه می‌دارد: پایه و قراردادهای Kernel، مرز Runtime و Host، هویت و Chat، Capability Broker، Settings/Secrets، Memory/Emotion، Voice، Vision، Research، اجرای Kode، Diagnostics و آزمون‌های Parity. این تاریخچه ترکر فعال نیست. هر مورد باید با سورس فعلی، تست اجراشده و در صورت نیاز پذیرش واقعی Windows دوباره ارزیابی شود.