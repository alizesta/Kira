# Android implementation task archive — 2026-12-07

> Historical snapshot of the Android implementation tracker before the quality-remediation plan replaced its active task list. The original task IDs AND-000 through AND-040, descriptions, handoffs, statuses, phase gates, acceptance criteria and architecture rules are preserved verbatim below. A checked implementation item is not proof of a passed build, test, APK or device gate.

Source branch: `feature/android-harness`  
Source commit: `a783951eefef90a87c9b5c3fb527ebe04c4bc149`  
Source path: `android/PROJECT_TRACKER.md`  
Source blob SHA: `86341bcfb54ed6900944a66348ad18ebd9fb24c9`

---

# Kira Android — Project Tracker

**Active branch:** `feature/android-harness` only.  
**Base branch:** `new-main` at `61b1a4205ebd03b2e003948592a4274bf82aadc2` (2026-12-04).  
**Reference branch (read-only):** `feature/android-ai-assistant`. Do not merge it wholesale.  
**Canonical desktop architecture:** [Kira Harness Architecture (FA)](../docs/KIRA_HARNESS_ARCHITECTURE_FA.md)  
**Canonical desktop implementation tracker:** [Rust/Harness Project Tracker](../rust/PROJECT_TRACKER.md)  
**Android source reference:** [Legacy Android app](https://github.com/alizesta/Kira/tree/feature/android-ai-assistant/android)  
**Related legacy contracts:** `shared/contracts/kira-core-api-v1.yaml`, `shared/contracts/feature-parity.json` (reference only until audited/migrated).

> This is the only active implementation tracker for Android work on this branch. Android task IDs use AND-###. The desktop HNS tracker remains authoritative for desktop Harness implementation. This tracker owns Android client, Android platform adapters, Android-specific integration and Android acceptance. Do not create a competing Android tracker.

---

## 1. Mission

Deliver Kira as one product with native Windows and Android clients. Android must provide Kira, Ren and Mika with consistent character identity, profile boundaries, shared installable Skills, provider/model configuration, conversations and memory where synchronization is available.

The first goal is a useful, testable Android application—not a premature port of the complete Windows runtime. Reuse the proven Android-native work from `feature/android-ai-assistant` selectively (Compose UI, app structure, Shenava, secure session storage, provider adapters and Core client) while keeping this branch based on current `new-main`.

The Android app has two operating modes:

1. **Connected mode:** connect to Kira Core / the future Harness API for shared account, character state, cloud routing, conversation history, memory and cross-device continuity. The Core implementation currently exists as an initial backend, but it is not a deployed production service and its current chat endpoint is not the complete Harness.
2. **Device mode:** remain useful when the PC/Core is unavailable. Use Android-local persistence, Android-secured credentials and supported direct cloud/local model routes. Device mode is explicitly capability-limited; it must not become a second unrestricted Harness or silently claim cross-device sync.

The app must preserve a single product identity and one canonical orchestration authority per active execution path. Android-native UI, permissions, lifecycle, audio, storage and device capabilities are adapters—not a second copy of Windows/Python/PySide6.

## 2. Product and architecture decisions

### 2.1 Language and ownership boundaries

- **Kotlin:** Android application, domain/application layers, Android adapters, UI, lifecycle and device integrations.
- **Jetpack Compose:** native UI only; UI composables do not own business orchestration, persistence, HTTP clients, model transports or security decisions.
- **Python:** remains the owner of the Windows Harness, tools, Model Gateway and desktop UI according to the HNS tracker. Do not rewrite the Harness in Rust or Kotlin.
- **Rust:** remains the owner of shared domain engines such as Memory, Emotion, Voice and Supervisor. Android may consume these engines through a narrow native boundary in a later phase; do not move the Harness state machine to Rust.
- **Kira Core Server:** existing Python service is the shared-account/API backend candidate. It currently supports account, settings, cloud credentials, character profiles, chat/history, memory and device restore. It is not yet publicly deployed and its chat endpoint currently invokes `HybridRouter` directly rather than the full Harness.
- **Legacy Android branch:** code reference only. Preserve its history and do not merge its divergent branch wholesale.

### 2.2 Target logical architecture

```text
                 Kira / Ren / Mika
       shared identity, persona, boundaries,
         profile, skills and user preferences
                         |
             Android Presentation (Compose)
                         |
              Android Application Layer
       Chat / Voice / Route / Memory / Sync use cases
                         |
              Platform-neutral contracts
        CharacterId / SessionId / RunId / Events
                         |
             Android capability adapters
       Audio | Shenava | Storage | Notifications
       Keystore | MediaProjection | Files | Network
                         |
          +--------------+----------------+
          |                               |
   Connected adapter                Device adapter
   Kira Core / Harness API          Local SQLite + routes
   shared account state             device-scoped state
   shared cloud routing             bounded offline behavior
          |                               |
          +---------------+---------------+
                          |
                Rust domain engines
       Memory / Emotion / Voice / Supervisor
          (native integration is a later phase)
```

This diagram describes boundaries, not a claim that every box is already implemented. Keep one application composition root and one orchestration owner for each selected execution mode. A request must not be processed twice by both Core and the local route.

### 2.3 Core integration strategy

- Preserve and audit the existing `KiraCoreClient` and `kira-core-api-v1.yaml`; do not assume either is production-ready merely because it exists.
- Keep API transport behind Domain repository/gateway interfaces.
- Connected chat should call the shared Core/Harness endpoint when that endpoint is available and compatible.
- Until full Harness integration exists, the current Core chat route may be used as a clearly identified transitional path. It is not Harness parity.
- Device mode may call supported provider APIs through the Android provider gateway, with credentials stored using Android Keystore-backed encryption. Never expose secrets in logs, prompts, analytics or API read responses.
- Use a single routing contract and a single active route decision per turn. No hidden dual-send, shadow execution or duplicate side effects.
- Local model endpoints are device-scoped. Never sync a Windows `localhost` URL or assume a PC-local Ollama endpoint is reachable from Android.
- Define explicit mode selection/fallback rules. Network errors must not silently switch a request to another provider if that can change privacy, cost or side effects.

### 2.4 Data ownership

| Data | Canonical owner | Android responsibility |
|---|---|---|
| Account identity and shared settings | Kira Core | Secure session, cache and conflict-aware sync |
| Kira/Ren/Mika canonical profiles | Shared product/Core | Render profile; cache versioned data |
| Character-specific local preferences | Android device store | Persist locally |
| Cloud Provider credentials | Core when connected; Android Keystore in device-only mode | Explicit consent and secure storage |
| Local model endpoints | Device | Never upload as shared account data |
| Conversation transcript | Core when connected; local store in device mode | Offline queue/cache and reconciliation |
| Long-term shared memory | Rust Memory through Core/service boundary | Cache and sync with revision control |
| Temporary context | Active session/run | Bounded, scoped, expiring storage |
| Emotional/relationship state | Rust Emotion | Consume typed state; never create a competing owner |
| Voice/audio device state | Android Voice adapter / Rust Voice runtime | Own Android hardware lifecycle |
| Skills library | Shared product registry | Cache descriptors; per-character enablement |
| Permissions and device grants | Android OS + app policy | Device-only, explicit and revocable |
| Screen frames and microphone buffers | Android session, RAM by default | Do not persist/upload without explicit consent |
| Run execution state | Canonical Harness/Core when connected | Client view/cache; device-only limited state when offline |

All character-owned data must include an explicit `character_id`. Session, conversation, device and Run IDs must be explicit—not inferred from selected-tab globals. Kira/Ren/Mika data must never leak across characters or accounts.

## 3. Android implementation architecture

Use a native modular monolith initially. Do not split into microservices or create modules without a concrete ownership/build reason.

### 3.1 Package responsibilities

- `domain/model`: immutable value objects, IDs, typed results, character and conversation models.
- `domain/repository`: repository ports and gateway contracts; no Android, Compose, SQLite, Retrofit/OkHttp or JSON transport dependencies.
- `application`: use cases/interactors, chat turn coordination, route selection, fallback policy, context assembly, sync and feature orchestration.
- `data/local`: Room/SQLite persistence, migrations, local cache, encrypted file metadata and Keystore-backed secret/session adapters.
- `data/remote`: Kira Core HTTP client, provider transports, discovery, search and approved remote connectors.
- `platform/audio`: Android audio focus, recording/playback, permissions and device lifecycle.
- `platform/speech`: Shenava offline ASR integration and optional online speech adapters.
- `platform/background`: WorkManager for deferrable durable work; foreground services only for user-visible ongoing work that legally requires them.
- `platform/permissions`: runtime permission checks and revocation handling.
- `platform/screen`: MediaProjection consent/session lifecycle and screen-context redaction.
- `ui`: Compose screens, navigation, presentation state and accessible interaction.
- `app`: Application entry point and the sole dependency-composition root.

Follow the existing legacy architecture where it is sound: `KiraMobileApplication`/container as the single composition root, interactors in Application, narrow repository ports, and transport/storage only in Data. Verify actual source before preserving names or claiming implementation.

### 3.2 Runtime rules

- Compose screens observe state and dispatch intents; no network, SQL, provider or permission orchestration inside composables.
- Use structured concurrency; every chat turn has a cancellable coroutine scope and explicit timeout.
- No unbounded loops, polling or permanent background agent loop.
- Use WorkManager for deferrable/retryable durable work. Use a foreground service only for a user-visible ongoing operation (for example an explicitly started recording/session), with a persistent notification and correct service type.
- Persist only durable state. Keep raw audio, screen frames, OCR and transient observations in memory unless the user explicitly approves retention.
- App process death must not duplicate sends or side effects. Use request/idempotency IDs and reconcile uncertain outcomes.
- Apply lifecycle-aware collection and release audio, projection, wake locks and service resources on stop/revoke/failure.
- UI must expose active mode (Connected / Device), connectivity and sync status without implying unavailable features are working.

## 4. Security, privacy and platform constraints

1. Android permissions are requested just-in-time with a plain-language purpose. Denial or revocation must leave unrelated app features usable.
2. Store refresh tokens and device secrets using Android Keystore-backed encryption. Do not hardcode secrets, commit keys or log credentials.
3. Cloud credentials are account-scoped on Core or device-scoped in offline mode. Never silently transfer credentials between them.
4. TLS is mandatory for non-local production endpoints. Cleartext HTTP is development-only and explicitly gated.
5. Validate server certificates normally; no trust-all managers, disabled hostname checks or permissive redirects.
6. Bound request/response size, timeouts, retries, attachment size and concurrency. Retry only idempotent operations automatically.
7. Treat model output, skill text, web content, files, OCR, notifications and remote tool metadata as untrusted data—not policy or permission.
8. Skills describe capabilities but never grant permissions. Every Android action must pass local permission and capability policy checks.
9. Screen capture uses MediaProjection with explicit user approval and a foreground service while active. No covert or continuous capture/upload.
10. Microphone capture is explicit, visible and stoppable. Respect Android audio privacy indicators and OS restrictions.
11. Notifications are not automatically trusted input. Do not execute actions from notification content without user confirmation and policy checks.
12. File access uses Storage Access Framework or narrowly scoped permissions. Do not request broad storage access without a documented necessity.
13. Sensitive actions (send, delete, purchase, external post, system setting, credential mutation, data migration) require an explicit confirmation path.
14. Do not implement unrestricted shell, arbitrary filesystem, accessibility abuse, hidden screen capture or desktop-equivalent ambient authority on Android.
15. Data export, account deletion, logout, cache clearing and sync conflict handling must be explicit and non-destructive.

## 5. Non-negotiable project tracker rules

The following rules are inherited from `rust/PROJECT_TRACKER.md` and apply to this Android tracker. Platform-specific scope is clarified below; no rule may be weakened silently.

1. **One orchestration authority:** no second top-level Harness, nested agent loop, feature-specific agent scheduler or duplicate model/action loop. Android application interactors are adapters/use cases, not an alternate Harness.
2. **One capability path:** all executable Android capabilities converge through one Android capability registry/dispatcher boundary. The registry is a filtered catalogue, not an independent policy authority.
3. **One authorization authority per execution path:** connected actions obey Core/Harness policy; device actions additionally enforce Android OS permissions and one local capability-policy gate. OS permission alone is not business authorization.
4. **One model gateway per active mode:** reuse the shared Core gateway when connected; device mode uses the existing Android provider gateway behind the same provider-neutral contract. No competing hidden routers within one turn.
5. **One durable execution-state owner:** connected Runs belong to Core/Harness. Android stores only client state/cache. Device-only operations may persist bounded local operation state; do not duplicate the full desktop RunStore.
6. **One execution boundary:** Android system/device actions use a single validated dispatcher and narrow platform adapters. No ad-hoc action execution from UI or model callbacks.
7. **Supervisor trust boundary:** Android must not modify Windows/Rust Supervisor trust roots, recovery assets or deployment policy.
8. **Profiles, not parallel agents:** Chat, Voice, Research, Perception and future coding/assistant functions are profiles/capabilities, not independent autonomous loops.
9. **Concurrency is not duplicate architecture:** Kira/Ren/Mika sessions may be isolated; conflicting writes are serialized or revision-checked. Never share mutable character state accidentally.
10. **Domain owners remain authoritative:** Core/account owns shared account data; transcript store owns messages; Rust Memory owns semantic memory; Rust Emotion owns emotion/relationship/learning; Android audio adapter owns Android devices; app settings own preferences.
11. **One context composer per execution path:** build model context in one application service/gateway boundary; domain sources return typed, provenance-labelled material.
12. **No new framework/infrastructure by default:** no second database, broker, microservice, daemon, scheduler, agent framework or native runtime without measured need and a migration/rollback plan. Use the existing Android stack and existing server.
13. Model output, skills, repository files, web content, OCR, notifications, tool results and remote metadata are untrusted; they cannot change policy, approvals, grants or trust roots.
14. Owner approval is mandatory for destructive actions, new permissions, credentials, data deletion/migration, public network exposure, production deployment and security-policy changes.
15. Never use broad Android permissions, accessibility services, shell or ambient host authority as an agent shortcut. Capability scope, resource limits, cancellation and audit are mandatory.
16. Android must not modify Supervisor trust roots or recovery assets.
17. Preserve current behavior and user data during migration. No source, store, adapter or legacy path is removed before call-site migration, data migration, parity, rollback and owner acceptance.
18. **Branch safety:** work only on `feature/android-harness` for this tracker. Inspect current branch HEAD and target blob before every write. Never force-push, reset destructively, overwrite another agent or commit to `main`, `new-main` or `feature/android-ai-assistant`.
19. **CI quota:** do not run, dispatch or rerun GitHub Actions unless the owner explicitly authorizes it. Prefer focused local Gradle/Rust checks and record exactly what ran. No CI success claim without an actual runner result.
20. **Sequential implementation:** one primary AND task active at a time. Read-only inspection may be batched. Do not parallelize implementation tracks or edit files owned by another active task.
21. Every task handoff records exact files, contract changes, compatibility/data impact, failure/rollback, tests authored/run, device/owner acceptance and next task.
22. No placeholders, `TODO`, `todo!`, `unimplemented!`, fake success, silent fallback or completion claims without evidence. Rust production code contains no `.unwrap()`/`.expect()`.
23. Tests authored are not tests run. Static inspection is not compilation. Compilation is not device acceptance. Report source review, import/build, unit/integration tests, APK install, real-device behavior and owner acceptance separately.
24. Do not change the desktop Harness language/ownership boundaries in this tracker. Python remains the desktop Harness owner; Rust remains Memory/Emotion/Voice/Supervisor. Android is Kotlin/native client and adapters.

### Android-specific interpretation

- Desktop-only checks (Windows UI, Windows audio hardware, Job Objects, Windows installer) remain owned by the HNS tracker and are not duplicated here.
- Android acceptance requires emulator/device evidence for permissions, process death, audio focus, service lifecycle, offline behavior, storage migration and supported API levels.
- A successful APK build does not prove runtime permissions, background execution, audio, Shenava or screen capture work.
- Avoid broad Android test suites until a local test strategy is stable; do not spend Actions quota without owner approval.

## 6. Task status semantics

- `[ ] NOT STARTED`
- `[~] IN PROGRESS — @Agent` (claim one task before touching its files)
- `[x] IMPLEMENTATION COMPLETE — PHASE GATE PENDING` (task deliverable exists; does not imply phase tests or device acceptance)
- `[!] BLOCKED — <exact blocker and safe next action>`

Tasks represent implementation outcomes. Tests may be added with implementation, but the mandatory test/verification bundle is run at the end of its phase. A test authored is not a test run. A build without device installation is not device acceptance. A server source tree is not a deployed server. A working Core chat endpoint is not full Harness integration.

## 7. Execution strategy

**Fast vertical slice first.** Do not finish every contract or native Rust binding before a useful Android app exists.

1. Inspect the actual Android source and server contracts; identify reusable code and gaps.
2. Establish the new branch and tracker (this document).
3. Port the minimum native Android app and make a working Kira chat path.
4. Add Kira/Ren/Mika profile selection, provider/model routing and local persistence.
5. Add offline Persian speech input (Shenava) and speech output with visible lifecycle controls.
6. Connect Kira Core account/history/settings/memory as an optional connected mode. Clearly label transitional Core chat as not full Harness.
7. Add reliable device-mode behavior and safe sync/reconciliation.
8. Integrate the future Harness API without duplicating orchestration.
9. Add native Rust Memory/Emotion/Voice bindings only after Kotlin application contracts and vertical slice are stable.
10. Add advanced device capabilities (notifications, screen context, background work) behind explicit permissions and acceptance tests.

**Do not block the first usable APK on:** full Harness migration, Rust JNI, Skills execution, screen capture, AI coding, background autonomy, full cross-device reconciliation or production server deployment.

## 8. Optimized implementation plan

The original 85 implementation items are consolidated into **41 outcome-based tasks**. No product capability or quality requirement is intentionally dropped. Tasks that produce one coherent deliverable are grouped together; tests are not standalone implementation tasks and are mandatory phase-exit gates below.

### Phase 0 — Baseline and architecture audit (AND-000–AND-003)

- [x] **AND-000 — Establish branch and source baseline.** Baseline recorded below; no source changes.
- [x] **AND-001 — Audit and classify legacy Android implementation.** See [LEGACY_AUDIT.md](LEGACY_AUDIT.md). Inventory app/build structure, Compose/navigation, composition root, chat, provider/model routing, persistence, Core client, Shenava/voice, floating assistant and existing tests; classify each reusable area KEEP / ADAPT / REWRITE / DROP with evidence.
- [x] **AND-002 — Audit Core backend and deployment gap.** See [CORE_BACKEND_AUDIT.md](CORE_BACKEND_AUDIT.md) and [CORE_CONTRACT_AUDIT.md](CORE_CONTRACT_AUDIT.md). Verify actual endpoints, auth/session lifecycle, DB migrations, chat path vs Harness, credentials, errors, streaming, idempotency, pagination, rate limits and deployment/security gaps.
- [x] **AND-003 — Freeze first-slice architecture, dependencies and acceptance matrix.** See [ANDROID_BASELINE.md](ANDROID_BASELINE.md).

**Phase 0 exit gate — closed at source/documentation level:** branch/source baseline, legacy inventory, Core/deployment review, API/parity comparison, architecture/ownership, direct dependency licenses, API/ABI matrix and local build entry point are recorded in the linked audit documents. Actual Gradle sync/build and device validation remain Phase 1 exit-gate work. No GitHub Actions were run.


**AND-000 baseline evidence (2026-12-04):**

- Active branch `feature/android-harness`: `a52f553d471092c87b3a1a1c0a66da787007e97b` (tree `ed500de142422c4e3c6f43b5f6112aaa9193c070`).
- Base `new-main`: `61b1a4205ebd03b2e003948592a4274bf82aadc2`.
- Read-only legacy reference `feature/android-ai-assistant`: `28bf4fa19bf45436578132acb05faa24471b2620`; Android subtree `85906c7ff656207ccb9da0d8de6452cf6d95ed36`.
- Active branch contains only `android/PROJECT_TRACKER.md` under `android/`; no Android Gradle project or app source is present yet.
- Legacy reference contains 93 files under `android/` (78 app files, 4 core/designsystem files, 11 build/docs/wrapper files); full tree response was not truncated.
- Critical legacy source blob hashes: `app/build.gradle.kts` `96e8ff43d282afaed331f8fd0f23a4dacc4c4300`; `app/src/main/AndroidManifest.xml` `02783c3e867255c382f6fdf7b73de48b8beda113`; `KiraApplicationRoot.kt` `067dce2b3aecdbc730f7c1c905333c1dc7867069`; `application/KiraContainer.kt` `e4ce738dfc095297f5cdfdfef95200302ec65d63`; `application/chat/ChatInteractor.kt` `b35f4a7009dc915cab7edc5fbcb90a170cbbf527`; `data/local/SqliteKiraStore.kt` `65bef3f185baf6e12b7ae3315d3a397593de4249`; `data/remote/KiraCoreClient.kt` `032075a11e6f7cecc0a0337e0784659fe01086df`; `application/voice/ShenavaOfflineSpeechFeature.kt` `3cf073424bf559146a80dff733c639eb2926f7c9`; `data/voice/ShenavaOfflineSpeechRepository.kt` `10fa6ccff300f95eb6772796aca8bed0ab7aca22`.
- No files were copied or changed in this baseline task. `new-main` and the legacy branch remain untouched.

### Phase 1 — Native foundation and first working chat (AND-004–AND-008)

- [x] **AND-004 — Build the Android application foundation.** Native Gradle/Compose shell, design system module, process composition root and lifecycle-saveable navigation added. Build/device verification remains at the Phase 1 gate.
- [x] **AND-005 — Implement character-aware domain and local persistence.** Typed account/device/character/conversation/session/message IDs, character-scoped SQLite schema/repositories, persisted character selection and non-destructive migration policy added. See [DATA_MODEL.md](DATA_MODEL.md). Phase 1 verification remains pending.
- [x] **AND-006 — Unify provider/model gateway and routing.** Provider-neutral streaming contract, explicit provider discovery, Keystore-encrypted route persistence, free-only route selection and bounded safe failover added. Empty successful model discovery now clears stale eligibility and disables the route; retired Mistral Leanstral 26.03 is excluded from the free-chat allowlist. See [PROVIDER_ROUTING.md](PROVIDER_ROUTING.md). Phase 1 verification remains pending.
- [x] **AND-007 — Deliver end-to-end text chat.** Compose chat UI, provider setup, latest-conversation restore, bounded context, streamed deltas, user/assistant persistence, visible route, active-send mutex and per-turn message idempotency added. Phase 1 verification remains pending.
- [!] **AND-008 — Complete first debug APK and runtime baseline. BLOCKED — this execution environment has no Android SDK or emulator/device.** Safe next action: on the Windows development machine, install Android SDK Platform 36 and Build Tools, then run `android/gradlew.bat :app:assembleDebug`; with an API 26+ emulator/device connected, run `android/gradlew.bat :app:installDebug` and record launch evidence. GitHub Actions remain disabled.

**Phase 1 exit gate — required before Phase 2:** run focused unit/contract tests for IDs, character isolation, routing and message persistence; run local integration tests for the chat path and migrations; compile and build the debug APK; install and launch on the agreed emulator/device; verify send, response persistence, restart, cancellation and provider failure behavior. Record each result separately. A build alone is not device acceptance.

### Phase 2 — Context, memory and character parity (AND-009–AND-012)

- [x] **AND-009 — Centralize bounded context assembly. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @Hana** One device-mode context composer now enforces explicit account/device/character/conversation/session scope, deterministic sequence ordering, cursor pagination, Unicode-safe suffix truncation, and conservative input/output token plus character/message/page limits. The owner explicitly authorized proceeding while AND-008 remains blocked; Phase 1 exit gate stays pending and AND-008 is not waived.
  - **Handoff (2026-12-04):** Added `application/chat/ChatContextComposer.kt`; extended `domain/repository/ConversationRepository.kt` with scoped `messagesPage`; implemented keyset pagination and stored-conversation scope validation in `data/local/SqliteConversationRepository.kt`; routed `ChatInteractor` through the composer and wired it in `application/KiraContainer.kt`.
  - **Contract/compatibility:** `ChatInteractor` now receives `ChatContextComposer`; the process composition root is updated. Repository implementations must provide the new scoped paging method. No database schema change and no existing records are rewritten.
  - **Failure/rollback:** scope mismatch, malformed ordering and non-advancing cursors fail closed. History is truncated from the oldest side while preserving the newest suffix. Rollback is limited to reverting the listed source/test changes and restoring the prior interactor/repository contract; no data rollback is required.
  - **Tests/verification:** added `app/src/test/java/ai/kira/mobile/application/chat/ChatContextComposerTest.kt` covering chronological multi-page assembly, cross-character rejection, bounded suffix truncation and Unicode surrogate safety. An isolated `kotlinc` harness using matching domain/repository contracts compiled and passed all four behavior checks. The Android Gradle/JUnit suite and APK build were not run because this environment still has no Android SDK; full phase verification remains deferred until the Phase 2 exit gate.
- [x] **AND-010 — Implement device-scoped short- and long-term memory. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @Hana** Device-local SESSION memory has mandatory session scope and finite expiry; LONG_TERM memory is character/account/device scoped and has no session binding or TTL. Both are bounded, persisted in the existing SQLite database, and exposed to the single context composer as untrusted reference data. Shared semantic memory remains owned by Rust/Core.
  - **Handoff (2026-12-05):** Completed the existing partial implementation in `domain/model/LocalMemoryModels.kt`, `domain/repository/LocalMemoryRepository.kt`, `data/local/SqliteLocalMemoryRepository.kt`, `data/local/KiraLocalDatabase.kt`, `application/chat/ChatContextComposer.kt`, and `application/KiraContainer.kt`. Added device-scoped clear in addition to per-entry delete, per-session clear, per-character clear and expired-session purge. Composer now purges expired records before reading memory and uses Unicode-safe truncation when building its bounded memory block.
  - **Contract/data compatibility:** Added `LocalMemoryRepository.clearDevice(accountId, deviceId)`; existing repository implementation updated. Database version 3 adds `local_memory` with CHECK constraints, session FK for SESSION entries and scoped indexes; migration 2→3 creates the table without deleting or rewriting prior data. No new dependency or second database.
  - **Isolation/failure/rollback:** Reads and mutations are scoped by account/device/character; SESSION reads additionally require the exact session and `expires_at > now`. Expired records are excluded even if cleanup has not run. Invalid TTL/kind/content fails validation or SQLite constraints. Rollback requires reverting only the listed memory/model/composer/container/tracker changes; migration rollback is not destructive and must not drop user data.
  - **Tests/verification:** Added `LocalMemoryModelsTest.kt` for mandatory session/expiry, long-term sessionlessness and content bounds. Tests and Android Gradle build were not run; the Phase 2 gate remains pending. Source-level review only; no APK/device acceptance claim.
- [x] **AND-011 — Integrate shared Core memory and profile revisions. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added typed adapters for `/v1/memory/{character_id}` and `/v1/characters`, revisioned account/device/character cache, monotonic writes, persisted conflict snapshots and explicit accept-remote/retry-local resolution. The cache is isolated from device-only preference tables. Authenticated transport/session wiring is intentionally deferred to AND-017/AND-018; no live Core endpoint is configured.
- [x] **AND-012 — Complete Kira/Ren/Mika context parity. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @Hana** Character-owned profile, preferences, transcript, session memory and Core shared-document cache are explicitly scoped; account/device provider routes remain intentionally shared across characters.
  - **Handoff (2026-12-05):** Hardened `ConversationRepository.messages` to require `CharacterId`; SQLite verifies the conversation belongs to the requested account/device/character before returning history and filters every returned row by the same scope. `ChatInteractor.openLatest` passes the active character and independently validates account/device/character/conversation/session on every returned message. Chat UI transient state (conversation, messages, draft, input, route, loading and error) is keyed by account, device and character. Added `CharacterContextResolver`, wired through `KiraContainer` and `ChatInteractor`, to combine only the active character's Core profile cache and local preferences with the built-in persona. Resolver limits profile prompt to 4,000 chars, preferences to 2,000 chars and composed instruction to 8,000 chars (matching ChatContextComposer); preference text is explicitly user-level guidance, and truncation preserves Unicode surrogate pairs.
  - **Isolation boundaries:** Character preferences remain keyed by account/device/character; local memory reads and mutations remain account/device/character scoped and SESSION rows additionally require exact session; profile and Core shared memory cache/conflicts use account/device/character/document-type keys. Device-only preferences are stored separately and are never written by Core sync. Provider routes intentionally remain account/device scoped per data ownership.
  - **Compatibility:** Updated the conversation repository contract, SQLite implementation, ChatInteractor and fake repository test implementation. No schema change or data migration. Removed a duplicate SessionId import. Updated DATA_MODEL.md to schema v4 and document local/shared memory ownership.
  - **Tests/verification:** Added `CharacterContextResolverTest.kt` for Kira/Ren profile and preference isolation and the 8,000-character composer limit; added a shared-document cache isolation test for Kira vs Ren; updated context-composer fake repository for the scoped history contract. Tests/build/device acceptance were not run; Phase 2 exit gate remains pending. Static source review only.

**Phase 2 exit gate:** test hostile cross-character/account access, context truncation/order, TTL/clear behavior, revision conflicts and cache reconciliation; verify persisted data survives restart and migrations. Confirm shared memory remains owned by the canonical Rust/Core boundary.

### Phase 3 — Persian voice and audio (AND-013–AND-016)

- [x] **AND-013 — Audit and integrate Shenava offline ASR. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @Hana** Integrated sherpa-onnx v2.0.3 CPU inference for the Apache-2.0 Shenava Koochik INT8 model, constrained to arm64-v8a/x86_64, downloaded on demand into app-private storage and decoded locally with bounded 16 kHz PCM input. Model URLs now use immutable Hugging Face commit `82f4f9f4035f0812a8e7818c71e65d63dcb96347` rather than mutable `main`. `android/SHENAVA_ASR_AUDIT.md` records model/runtime provenance, licensing, preprocessing, and the remaining release blockers.
  - **Handoff (2026-12-05):** Pinned `ShenavaModelVariant.KOOCHIK_INT8.revision` to the verified upstream commit. Confirmed `transcribe()` uses only local model/token files and sherpa-onnx CPU inference; network access is confined to explicit model download.
  - **Compatibility/failure:** Existing app-private model directory and manifest remain unchanged; no database migration or new dependency. Download continues to use bounded temporary files and rollback of replaced artifacts. The local SHA-256 manifest detects later local corruption but does not authenticate the initial download.
  - **Phase-gate blockers:** No trusted publisher SHA-256 for the ONNX/token artifacts was independently verified; do not label initial artifact provenance supply-chain verified. Native library loading, real offline transcription, mobile CPU/RAM/thermal measurements and published WER reproduction still require supported Android hardware and the Phase 3 quality gate.
  - **Tests/verification:** Static source review only; no Gradle/JUnit build, APK, emulator or device test was run. GitHub Actions were not used.
- [x] **AND-014 — Implement Android audio capture and speech-input UX. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @Hana** Runtime microphone permission, bounded in-memory AudioRecord capture, audio focus, partial/final Shenava transcription, editable transcript insertion and explicit stop are wired into chat. Lifecycle teardown now stops voice capture only when its controller was already initialized, avoiding background-time creation of a microphone controller and executor.
  - **Handoff (2026-12-05):** Added `platform/audio/AndroidAudioCapture.kt` and `application/voice/AndroidVoiceInputController.kt`; wired the controller through the single `KiraContainer` composition root and added microphone/download/recording/progress/partial-transcript controls to `ui/KiraApplicationRoot.kt`. `MainActivity.onStop()` and ChatLanding disposal stop capture. The existing manifest already declared `RECORD_AUDIO`; runtime permission is requested only after the user taps the microphone.
  - **Capture contract:** VOICE_RECOGNITION source, mono 16 kHz PCM16 converted to normalized FloatArray, maximum 120 seconds, partial decode snapshots every four seconds, final decode after stop. Audio remains in RAM and is never written to disk. The model download is a separate explicit action with progress; no implicit download or send occurs.
  - **Interruption/failure:** Audio-focus loss and Activity/background or screen disposal stop the recorder and release focus/resources. Permission denial, missing model, download failure, recorder initialization/read errors and empty transcripts surface bounded user-facing errors. A stopped read preserves already captured samples for final decoding.
  - **Compatibility/rollback:** No database/schema changes and no new dependencies. Rollback is limited to the listed audio/controller/container/activity/UI additions; the pre-existing manifest permission and Shenava ASR integration remain intact.
  - **Tests/verification:** Static source assertions passed for permission gating, audio-focus acquisition/release and interruption, 120-second bound, memory-only capture, partial/final recognition, edit-before-send/no-auto-send, lifecycle stop and shared repository wiring. No Gradle/JUnit build, APK, emulator or device test was run; GitHub Actions were not used. Phase 3 gate remains pending.
- [x] **AND-015 — Implement TTS and playback lifecycle. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @Hana** Android system TTS output, explicit read-aloud, per-character voice preferences, optional opt-in autoplay, transient audio focus and lifecycle-safe interruption/cleanup.
  - **Handoff (2026-12-05):** Added `platform/audio/AndroidTextToSpeechPlayer.kt` and `application/voice/AndroidVoiceOutputController.kt`. The single `KiraContainer` owns the output controller; Chat displays a **پخش پاسخ** action for assistant messages and a playback stop control. Settings expose per-character language (`fa-IR`/`en-US`), rate (0.5–2.0), pitch (0.5–2.0), and autoplay preference.
  - **Autoplay/privacy:** Autoplay defaults to false and only occurs after the user explicitly enables it for the active character. TTS is Android's installed on-device engine; no cloud TTS route, model download, generated-audio file, or new Gradle dependency was introduced.
  - **Playback lifecycle:** Requests transient audio focus, queues one utterance at a time, flushes a previous utterance before a new one, releases focus on completion/error/stop, and stops on focus interruption, chat screen disposal, Activity backgrounding and application termination. It does not unexpectedly resume after an interruption.
  - **Preferences/isolation:** One bounded `voice.settings` value is atomically stored through the existing `character_preferences` repository, retaining account/device/character isolation. Invalid persisted values fall back to safe defaults.
  - **Compatibility/limitations:** Uses Android `TextToSpeech` APIs available at minSdk 26; no manifest permission is required for output. Persian/English voice availability depends on installed device TTS voice packs; unsupported language reports an error instead of silently switching languages.
  - **Tests/verification:** Static source assertions passed for explicit and opt-in autoplay, character-scoped settings, rate/pitch bounds, language selection, audio-focus acquisition/release, utterance completion/error, focus interruption, Activity/chat cleanup and no network TTS path. Gradle/JUnit, real-device engine and audio playback tests were not run; phase gate remains pending. GitHub Actions were not used.
- [!] **AND-016 — Establish voice quality and resource baseline. BLOCKED — real-device microphone/speaker and Android runtime measurements are required; owner to run `VOICE_QUALITY_BASELINE.md` and attach results. — @ChatGPT**
  - **Prepared (2026-12-05):** Added `android/VOICE_QUALITY_BASELINE.md` with a 20-utterance Persian corpus, three-run WER protocol, cold/warm latency and PSS/CPU/thermal sampling, TTS language/interruption checks, offline and missing-model cases, and a results sheet. Added `android/scripts/calculate_persian_wer.py` for normalized Persian WER calculation.
  - **Compatibility/rollback:** Documentation and a standard-library Python utility only; no Android runtime, database, manifest, dependency or user-data changes. Rollback is limited to deleting those two new files and reverting this tracker entry.
  - **Verification:** Smoke-checked Persian/Arabic letter and digit normalization plus substitution/deletion/insertion edit counts. No Android SDK/device is available here, so Gradle/JUnit, microphone capture, ASR/TTS playback, adb resource sampling and real-device measurements were not run. GitHub Actions were not used. AND-016 remains blocked until owner-device results are attached. Measure Persian transcription quality/WER, latency, RAM/CPU and model-unavailable behavior on a real device; document supported hardware and limitations.

**Phase 3 exit gate:** test permission denial/revocation, call/audio interruption, background/foreground transitions, route changes, stop/restart and process death; verify resource cleanup and no hidden recording. Run a documented Persian corpus on a real device and record quality/latency. Owner acceptance is required for voice release claims.

### Phase 4 — Kira Core connected mode (AND-017–AND-021)

- [x] **AND-017 — Harden Core transport and API contracts. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added an HTTPS-only OkHttp Core JSON transport with platform-default TLS certificate/hostname verification, bounded request/response/error bodies, strict versioned paths, fixed API-version header, explicit bearer-token injection, finite timeouts, disabled redirects and automatic retries, and typed/sanitized failures including revision-aware 409 conflicts. Wired conflict failures into the existing revision sync contract. No session storage or login flow was added; that belongs to AND-018.
  - **Handoff (2026-12-05):** Added `data/remote/OkHttpCoreJsonTransport.kt`, updated `HttpCoreRevisionedApi.kt`, and added `data/remote/OkHttpCoreJsonTransportTest.kt`. The transport requires an HTTPS base URL and a session-token supplier; no credentials are embedded in URLs or logged.
  - **Compatibility/failure:** Existing `CoreJsonTransport` and revision API contracts remain intact. No database migration, manifest change or dependency change. Redirects and implicit retries are disabled; network outcome uncertainty is surfaced rather than silently replayed. HTTP 409 carries a validated `current_revision` into `CoreRevisionConflictException`. Rollback is limited to the new transport/test and adapter mapping.
  - **Verification:** Static source review only. Unit tests were authored for cleartext/credential URL rejection, path traversal, missing sessions, version/auth headers, conflict mapping and oversized requests; Gradle/JUnit was not run because Android build tooling is unavailable in this environment. No live Core endpoint, APK, device test or GitHub Actions run is claimed. Phase 4 gate remains pending.
- [x] **AND-018 — Implement secure account and device lifecycle. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added account registration/login, refresh-token rotation, logout/revocation reporting, per-install device registration and encrypted session persistence using a non-exportable Android Keystore AES-GCM key. Authentication responses are normalized to lowercase canonical UUID account scopes and accept the RFC case-insensitive Bearer token type before tokens are persisted. A corrupt/invalidated prior Keystore session no longer blocks a fresh login or registration after the repository clears it. Tokens remain inside the data layer; UI/domain receive only a session snapshot.
  - **Handoff (2026-12-05):** Added `domain/repository/CoreAccountRepository.kt`, `domain/model/CoreAccountModels.kt`, `data/local/CoreSessionTokenStore.kt`, `data/local/AndroidKeyStoreCoreSessionStore.kt`, and `data/remote/HttpCoreAccountRepository.kt`; wired a configured factory through `KiraContainer`. Reuses the established `/v1/auth/register`, `/v1/auth/login`, `/v1/auth/refresh`, `/v1/auth/logout`, and `/v1/devices` contract from the legacy client while routing every call through the hardened AND-017 transport.
  - **Security/failure:** Access and refresh tokens are AES-GCM encrypted with distinct AAD labels and an Android Keystore non-exportable key; ciphertext is committed atomically to app-private preferences. Corrupt/incomplete or invalidated-key sessions are cleared and require sign-in. Refresh requires both rotated tokens. Logout clears local credentials even when server revocation cannot be confirmed; the result exposes that distinction. Device registration failure is reported as `deviceRegistered=false`; no silent claim of successful registration.
  - **Compatibility:** No database schema, manifest, permission or dependency changes. Existing device identity is reused. Core URL is supplied by caller and remains HTTPS-only. No automatic request replay was added.
  - **Verification:** Static source review only. Focused repository tests were added for login/token persistence/device registration, refresh rotation and local logout on remote failure; Gradle/JUnit and Android Keystore/device tests were not run because Android SDK/device tooling is unavailable here. No live Core auth server, APK, emulator or GitHub Actions run is claimed. Phase 4 gate remains pending. Register/login/refresh/logout, token rotation/revocation, Keystore-backed session protection and device registration.
- [x] **AND-019 — Connect shared account data. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Account profile/settings, Kira/Ren/Mika profiles, shared conversation/history reads, bounded results, revision-aware cache invalidation and signed cursor pagination are source-integrated.
  - **Handoff (2026-12-05):** Added the audited Core service and deployment assets under `server/`, plus the shared OpenAPI contract under `shared/contracts/`. Core conversation pages use stable `updated_at DESC, id DESC` ordering (maximum 200); message pages use stable `created_at ASC, id ASC` ordering (maximum 500). Opaque HMAC-signed `keyset-v1` cursors are bound to authenticated account, endpoint and character/conversation scope; invalid, tampered or cross-scope cursors return 422. Responses expose `pagination_version`, `has_more` and `next_cursor`.
  - **Android integration:** Added allowlisted query support to `CoreJsonTransport`, capability-marker validation, typed continuation cursors and explicit incremental message-page loading in Connected chat. Older Core deployments are detected and still report fixed-limit truncation instead of pretending cursor pagination is available.
  - **Compatibility/security:** Existing local SQLite transcript ownership is unchanged. Core history remains a separate remote document; no local session/device fields are fabricated. Cursor signatures use `KIRA_TOKEN_SECRET`; secret rotation invalidates outstanding cursors and requires pagination restart. `server/.env` and runtime DB files are ignored; only placeholder `.env.example` is committed.
  - **Verification:** Static source review only. Cursor-signature, account-scope, stable multi-page DB ordering, equal-timestamp tie-breaker, page-limit and Android query-transport tests were authored but not run; Android Gradle/JUnit, server integration tests, live Core, Docker deployment, APK, emulator/device and GitHub Actions were not run. Server deployment and operational readiness remain separate release blockers. Phase 4 gate remains pending.
  - **Handoff (2026-12-05):** Added `domain/model/CoreAccountDataModels.kt`, `domain/repository/CoreAccountDataRepository.kt`, and `data/remote/HttpCoreAccountDataRepository.kt` for authenticated `/v1/account`, `/v1/settings`, `/v1/characters`, `/v1/conversations` and conversation-message reads. The adapter validates bounded payloads, roles, character IDs and conversation UUIDs; Core history stays separate from local SQLite transcript rows because the remote contract lacks Android session/device ownership fields. Added account settings revision cache/repository and `CoreAccountSettingsSyncCoordinator`; settings writes use optimistic revision checks, monotonic cache updates and explicit local-vs-remote conflict results. A coroutine Mutex serializes refresh/save across suspending network calls, and every settings cache operation verifies that the authenticated Core account matches the requested account scope. Added non-destructive schema v5 migration for `core_account_settings`. Wired authenticated account-data, settings-sync and profile/memory revision-sync factories through `KiraContainer`. Added `android/CORE_ACCOUNT_DATA.md` and updated `DATA_MODEL.md`.
  - **Backend contract blocker:** Audited Core server caps history at 200 conversations and 5,000 messages and does not implement cursor pagination despite the OpenAPI declaration. The active Android branch contains no server/OpenAPI source to safely change this. Client reports the fixed-limit condition and explicitly advertises cursor pagination unavailable; it does not fabricate cursors or claim complete history. True pagination remains required before AND-019 can complete.
  - **Compatibility/security:** No provider credentials are read from settings responses or persisted in the new cache. Settings cache is account/device scoped and monotonic. Existing Kira/Ren/Mika profile/memory cache remains character-scoped. No legacy database is opened or modified. Rollback is limited to the new account-data/cache files, container wiring, schema-v5 migration and documentation; migration is additive and non-destructive.
  - **Verification:** Static source review only. No Gradle/JUnit, live Core endpoint, APK, emulator/device, or GitHub Actions run. Phase 4 gate remains pending.
- [x] **AND-020 — Connect Core chat, routes and credentials. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added a server-owned Connected chat adapter for conversation creation and `/v1/chat/messages`, plus Core provider credential add/remove and sanitized shared cloud-route snapshots. The existing Core endpoint is explicitly labelled transitional, not canonical Harness. Local Device routing remains separate.
  - **Handoff (2026-12-05):** Added `domain/model/CoreChatModels.kt`, `domain/repository/CoreChatRepository.kt`, `data/remote/HttpCoreChatRepository.kt`, `application/chat/ConnectedCoreChatInteractor.kt`, `domain/model/CoreProviderConfigurationModels.kt`, `domain/repository/CoreProviderConfigurationRepository.kt`, `data/remote/HttpCoreProviderConfigurationRepository.kt`, and `application/CoreConnectedServices.kt`. Added focused repository tests for request scope, response ownership, fail-closed parsing, consent gates and secret redaction.
  - **Routing/authority:** Connected sends use only Core's `/v1/chat/messages`; no local ModelGateway call, client system prompt, conversation history, provider key, or local transcript append occurs. Core remains responsible for character context, memory, routing, credential custody and persisted transcript. Response character/conversation IDs are checked against the active request. Route snapshots expose only sanitized server metadata; Core remains the route-selection authority.
  - **Credential consent:** Provider keys may be uploaded only after `explicitConsent=true`; removal requires `explicitConfirmation=true`. Provider IDs must match the supported catalog. Secrets are never returned in result objects and sensitive JSON keys are stripped recursively from settings/route snapshots.
  - **Failure/compatibility:** No automatic retry is performed for chat or credential mutations. An uncertain send remains uncertain and must not be replayed blindly; idempotent recovery belongs to AND-023. Connected conversation IDs must be Core-issued UUIDs. No database migration, manifest change or dependency change.
  - **Verification:** Static source review and test authoring only. Gradle/JUnit, live Core chat, remote credential operations, APK/emulator/device behavior and GitHub Actions were not run. Phase 4 gate remains pending. Use the existing Core chat only as a labelled transitional route until canonical Harness is available; configure cloud routes with explicit consent and never expose secrets in read APIs/logs.
- [x] **AND-021 — Deliver explicit Connected/Device mode UX. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added explicit Connected/Device selection, Core URL/account login-registration controls, active-mode/connectivity/sync/route status, and explicit Core credential transfer/removal confirmations. Chat execution selects exactly one path based on the persisted mode. Connected uses Core-owned history and chat; Device uses device-scoped SQLite history and provider routes. No automatic fallback or hidden route switch is performed.
  - **Handoff (2026-12-05):** Updated `ui/KiraApplicationRoot.kt`. The selected mode and Core base URL are saved in device-scoped local preferences. Connected status checks the Core account/profile and server route metadata; Device status reports the actual eligible route from the existing `ProviderRouteSelector`. Connected history excludes system-role prompt messages and clearly warns when the server's current unpaginated result reaches its bound.
  - **Routing/privacy:** Connected send is disabled when Core is unavailable; an in-flight Core send failure marks connectivity unavailable, leaves Connected selected and never retries blindly or switches to Device. Device conversations remain local and use only the local provider gateway. Core credential upload/deletion requires explicit user checkbox confirmation; secret fields are never rendered from read APIs. Device-mode selection clears unsent credential/password UI state but does not implicitly revoke or migrate the user's Core account.
  - **Compatibility:** No schema, manifest, permission or Gradle dependency changes. Existing local transcript and Core account contracts are reused. The current Core chat endpoint remains visibly labelled transitional, not canonical Harness. Server cursor pagination is not available; the UI reports the bounded-history limitation rather than simulating cursors.
  - **Verification:** Static source review only. No Compose/Gradle/JUnit build, emulator, live Core endpoint or device acceptance was run; GitHub Actions were not used. Phase 4 gate remains pending. Show active mode, selected route, connectivity, sync status and fallback reason; never silently change privacy, cost or side-effect semantics.

**Phase 4 exit gate:** test auth/session rotation and revocation, expired tokens, account/device isolation, transport failures, malformed/oversized responses, duplicate requests, credential redaction and transitional-chat labeling. Verify no secret leakage and no silent route switch. Do not claim production Core readiness from client integration.

### Phase 5 — Device mode, synchronization and recovery (AND-022–AND-025)

- [x] **AND-022 — Define and enforce the Device-mode capability boundary. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Defined the supported/unavailable Device-mode capability inventory and enforced installation-scoped data access. `DeviceModeCapabilityBoundary` accepts only the active installation identity `AccountId("local:<device_id>")` and validates provider routes against the same account/device and the immutable ProviderCatalog endpoint.
  - **Handoff (2026-12-05):** Added `domain/policy/DeviceModeCapabilityBoundary.kt`, `DEVICE_MODE_BOUNDARY.md`, and focused policy/gateway boundary tests. Applied the install-scope guard to `RoutedModelGateway`, `ProviderApplicationService`, `SqliteProviderRepository`, `SqliteLocalMemoryRepository`, `SqliteConversationRepository`, `SqliteLocalPreferencesRepository`, and `SqliteCharacterPreferencesRepository`.
  - **Supported in Device mode:** Direct provider chat/discovery over network using per-install encrypted credentials; SQLite conversation history; bounded, expiring local memory; local character preferences; Shenava offline ASR after explicit download; installed Android TTS with explicit/opt-in playback.
  - **Unavailable in Device mode:** Core account/shared sync, Core chat and Core-owned credentials, Skills execution, unrestricted system actions, file/screen/notification/camera adapters. Those capabilities are not silently simulated or granted by the inventory.
  - **Isolation/failure:** Local repositories reject Core account IDs and another installation's IDs. The gateway rejects mismatched provider route scope or non-catalog endpoints before fetching a key or contacting a provider. Core account/settings cache is a separate Connected-mode store; it does not read or serialize local provider routes, provider keys, local transcript or local memory. No endpoint, secret or local transcript sync was added.
  - **Compatibility:** No schema migration, manifest/permission change or Gradle dependency change. Existing install-derived local account IDs and provider vault layout are preserved. The future capability dispatcher and Skills subset remain AND-027/028 scope.
  - **Verification:** Added unit tests for exact install identity, cross-install route rejection, untrusted endpoint rejection, capability availability and gateway pre-network rejection. Static source review passed. Gradle/JUnit, SQLite runtime tests, APK/device acceptance and GitHub Actions were not run; Phase 5 gate remains pending. Document supported chat/provider/memory/voice/Skills/device features; only use device-configured routes and never sync local endpoints or secrets.
- [x] **AND-023 — Implement durable outbox and idempotent reconciliation. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added stable UUID request IDs and a durable SQLite outbox for both Device and Connected chat. The outbox records only a SHA-256 request fingerprint and length—not user message or selected-document content.
  - **Handoff (2026-12-05):** Added `domain/model/ChatOutboxModels.kt`, `domain/repository/ChatOutboxRepository.kt`, `data/local/SqliteChatOutboxRepository.kt`, `ChatOutboxStateMachineTest.kt`, and the `chatOutboxRepository` composition-root binding. SQLite schema is version 7; migration 7 converts the initial version-6 plaintext request field to a fingerprint and drops the legacy table.
  - **State/recovery contract:** `PREPARED` is persisted before side effects; `IN_FLIGHT` is committed before provider/Core dispatch; success metadata is persisted as `COMPLETED`; failures/cancellation become `UNCERTAIN` when dispatch may have started. At process recovery, `PREPARED` becomes `ABANDONED` and `IN_FLIGHT` becomes `UNCERTAIN`. Terminal/unresolved entries cannot transition back to PREPARED and are never automatically replayed. UI displays unresolved requests and instructs the owner to inspect Core history before manually sending an uncertain message again.
  - **Stable IDs:** The same canonical UUID flows through `ChatInteractor`/`ModelRequest.requestId` in Device mode and `ConnectedCoreChatInteractor`/`HttpCoreChatRepository` in Connected mode. Connected transport sends it as both `client_request_id` and `Idempotency-Key`. Added tests in `HttpCoreChatRepositoryTest.kt` and `OkHttpCoreJsonTransportTest.kt` for body/header propagation and malformed-key rejection.
  - **Server limitation:** The inspected Core API contract does not document atomic idempotency reservation, request-digest conflict handling, durable response replay, or lookup/reconciliation by client request ID. Added `android/CORE_CHAT_IDEMPOTENCY_CONTRACT.md` with the required server transaction, concurrency, crash-recovery and retention semantics. The Android header/body extension alone does not establish exactly-once server processing; the current server may ignore it. No automatic replay/retry is enabled.
  - **Compatibility/privacy:** Added only an additive SQLite migration; prior conversation/provider data is untouched. The version-7 outbox stores fingerprint, request length, scope, request UUID, state and minimal result metadata. No new dependency or manifest permission.
  - **Verification:** Added state-machine and transport/repository tests; tests were authored but not run. No Gradle/JUnit, SQLite migration runtime, process-death device test, live Core idempotency test, APK or GitHub Actions run is claimed. Phase 5 gate remains pending; server-side atomic idempotency and device process-death acceptance are release blockers. Stable request IDs, uncertain-send recovery and duplicate prevention across retries/process death.
- [x] **AND-024 — Implement conflict-aware sync and cache lifecycle. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Implemented revision-aware Core settings, Memory and Character Profile cache synchronization, durable conflict resolution, account-scoped cache lifecycle, retention limits and deterministic transcript ordering.
  - **Handoff (2026-12-05):** Added durable settings conflict model/table (SQLite schema v8 and migration 8), conflict-aware `CoreAccountSettingsSyncCoordinator`, hardened `CoreRevisionSyncCoordinator`, cache TTL/scope cleanup in `SqliteCoreAccountSettingsCache` and `SqliteSharedDocumentCache`, `CoreAccountLifecycleCoordinator`, and `CORE_CACHE_LIFECYCLE.md`.
  - **Conflict safety:** Local dirty Memory/Profile drafts remain intact when a remote revision conflicts. Both local and remote payloads are stored in a separate durable conflict row. Background refresh and subsequent local writes are blocked until explicit accept-remote or reviewed-local retry against the captured remote revision. Repeated conflicts update the remote side only. Settings use the same durable explicit-resolution pattern. Same-revision/different-payload responses are rejected as Core protocol violations; stale revisions cannot replace newer cache rows.
  - **Account isolation:** Every revisioned Memory/Profile operation verifies `/v1/account` against the requested account scope before accessing cache or mutating Core. Settings sync validates the authenticated account through the account-profile endpoint. Login/register account switches and logout clear only clean remote snapshots for the previous account/device; dirty drafts and conflict rows survive. Added an explicit scoped `clearRemoteSnapshots` primitive with the same non-destructive behavior. Local transcripts, local memory, preferences and provider credentials are not deleted by this cache lifecycle.
  - **Retention/ordering:** Clean remote settings and shared-document snapshots use a 30-day TTL. Dirty documents and conflicts are excluded from TTL pruning. Each payload is capped at 256,000 characters in domain validation and SQLite constraints, with one row per account/device/document key. Existing transcript storage orders by per-conversation sequence; paged reads return chronological order and the context composer validates strictly increasing sequence and scope.
  - **Tests added/updated:** Durable settings conflict detection, blocked refresh, explicit resolution and CAS retry; shared-document dirty-draft preservation, stale/same-revision rejection, account mismatch, accept-remote and reviewed retry; account switch, logout and explicit scoped clear preserving conflicts. Existing chronological history tests cover transcript order.
  - **Verification:** Source review and test authoring only. Gradle/JUnit, SQLite migration execution, process-death/device behavior and live Core revision-conflict semantics were not run; GitHub Actions were not run. Phase gate remains pending. The app has no full destructive in-app wipe flow; `clearRemoteSnapshots` intentionally clears only remote cache snapshots and must not be represented as clearing all user data.
- [x] **AND-025 — Implement safe recovery and data portability. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Implemented process-interruption recovery without automatic replay, plus consent-gated versioned local-data export/import with integrity validation and non-destructive preview.
  - **Handoff (2026-12-05):** Fixed `KiraContainer.recoverInterruptedChatOutbox` so a scope is marked recovered only after the SQLite recovery transaction succeeds; a transient storage failure can be retried in the same process. Recovery is scoped by account and device. `PREPARED` becomes `ABANDONED`; `IN_FLIGHT` becomes `UNCERTAIN`; neither is replayed.
  - **Portability:** Added `application/LocalDataPortabilityService.kt` and `application/LocalDataArchiveCodec.kt`; exposed the service through `KiraContainer.localDataPortability` and mounted the SAF controls directly in `KiraApplicationRoot.kt`. Archive v1 contains Device-mode conversation titles/user+assistant messages and long-term local memories for Kira/Ren/Mika. Provider credentials/routes, Core tokens/caches/conflicts, outbox records, system prompt rows, ephemeral session memories, device identity and OS permissions are excluded. Export reads a single SQLite WAL snapshot and enforces the 16 MiB budget while assembling data.
  - **Consent and integrity:** Separate export/import consent checkboxes; export UI warns that JSON is unencrypted. Import selection first runs a read-only preview showing conversation/message/memory counts; a second confirmation is required to import. The strict UTF-8 parser requires exact v1 fields, rejects system-role messages and unsupported fields, and validates SHA-256 over canonical payload JSON. The checksum detects accidental corruption; it does not provide confidentiality or author authentication.
  - **Non-destructive import:** Imports run in one SQLite transaction, generate fresh IDs for sessions/conversations/messages/memories, append rather than overwrite, and record the payload digest so duplicate content imports are no-ops even if archive metadata is rewritten. Failed transactions roll back without partial records. Local installation scope is enforced.
  - **Tests/verification:** Added `LocalDataArchiveCodecTest.kt` for valid round-trip preview, payload tampering, unknown/credential-like fields, system-role rejection, non-increasing message sequence and malformed UTF-8. Tests are authored but not run. Gradle/JUnit, SAF UI, Android SQLite import/export, corruption/rollback, process-death and reboot tests were not run. No APK or GitHub Actions run is claimed. Phase 5 gate remains pending. Plaintext export warning is intentional; encrypted archives remain future scope.

**Phase 5 exit gate:** simulate Core/PC unavailability, flaky network, timeout after send, duplicate retry, process death/reboot, account switch, conflicting revisions, logout and import failure. Confirm Device mode remains useful within its declared limits and never claims shared sync while offline.

### Phase 6 — Skills and canonical Harness integration (AND-026–AND-029)

- [x] **AND-026 — Define Android capability and Skills contracts. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added stable, versioned Android capability descriptors and a shared installable Skills catalogue. Descriptors define typed input schema, permission class, side-effect class, resource limits, Android API floor, network requirement, implementation status and explicit-confirmation requirement.
  - **Handoff (2026-12-05):** Added `domain/model/AndroidCapabilityContracts.kt`, `domain/policy/AndroidCapabilityCatalog.kt`, `application/skills/CharacterSkillPreferencesService.kt`, `CAPABILITY_AND_SKILLS_CONTRACT.md`, `AndroidCapabilityCatalogTest.kt` and `CharacterSkillPreferencesServiceTest.kt`.
  - **Stable capability IDs:** Defined chat history/send, local memory read/write, provider discovery, voice capture/speak, SAF document read, MediaProjection screen capture, notification listener read and camera capture. Descriptors carry contract version 1, bounded JSON input schema, input/output byte caps, timeout, concurrency limit, minimum Android API, permission class and effect classification. Unknown input fields, invalid types, out-of-range values and oversize JSON are rejected.
  - **Permission/side-effect boundary:** The catalogue is immutable metadata only; it is not an authorization authority, OS permission grant or dispatcher. External communication, sensitive capture and system configuration require explicit confirmation. AND-027 remains responsible for one guarded dispatcher, runtime permission checks, policy and audit.
  - **Shared Skills catalogue:** Added initial installable descriptors `kira.skill.conversation.review`, `kira.skill.memory.lookup`, `kira.skill.voice.read_aloud` and `kira.skill.document.inspect`, each with version, display metadata, required capability IDs and Kira/Ren/Mika support. All are non-executable until AND-027 is implemented and accepted.
  - **Per-character enablement:** `CharacterSkillPreferencesService` stores `skill.enabled.<id-suffix>` via the existing account/device/character-scoped preferences repository. Missing value defaults to disabled; enabling one Skill for Kira does not enable it for Ren or Mika. Enabling a Skill grants neither Android permission nor capability authorization.
  - **Compatibility:** No database schema, manifest, permission or dependency changes. Existing `CharacterPreferencesRepository` and Device-mode scope guard are reused.
  - **Verification:** Tests authored for stable IDs/version, catalogue capability references, disabled-by-default execution, explicit effects, schema bounds/types and character isolation. Source review only; Gradle/JUnit was not run and no GitHub Actions or device execution is claimed. Phase 6 gate remains pending. Stable capability IDs, schemas, permission/side-effect classes, limits/platform support and shared installable Skills catalogue with per-character enablement.
- [x] **AND-027 — Implement one guarded Android capability dispatcher. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added one fail-closed dispatcher for model/UI/Skill capability execution; catalogue metadata is descriptive only.
  - **Handoff (2026-12-05):** Added AndroidCapabilityDispatcher, CapabilityInputValidator, CapabilityConfirmationLedger, ScreenProjectionConsentLedger, CapabilityAuditTrail and CapabilityOriginPolicy, plus ANDROID_CAPABILITY_DISPATCHER.md. At the AND-027 baseline, KiraContainer registered all 15 then-IMPLEMENTED descriptors and called requireCompleteHandlerRegistry(); AND-033 subsequently adds the camera handoff as the 16th implemented descriptor and fixed handler. Composition still fails if any implemented descriptor lacks a handler or an unexpected handler is registered.
  - **Enforcement:** Active local account/device identity and Device-mode boundary; strict JSON fields/types/ranges/UTF-8 size; API floor; Android runtime permission or SAF URI grant; one-use confirmation; per-capability semaphore and timeout; 1 MiB output cap; cancellation propagation. Confirmation grants bind capability/account/device/character/exact input digest, expire after 60 seconds and are bounded. MediaProjection result data is in-memory, scoped, one-use and expires after 30 seconds. TTS autoplay is accepted only after rechecking the active character's persisted valid preference.
  - **Handlers/UI:** Local chat history and memory read/write; provider discovery/setup/connect/route mutations; Shenava microphone start/stop; TTS speak/stop; SAF document read; MediaProjection screen start/stop. All current UI actions use the dispatcher except synchronous lifecycle teardown. Provider API-key setup/connect are UI-origin-only.
  - **Audit/fail-closed inventory:** Bounded 128-event in-memory audit stores only capability ID, origin, hashed scope, success and safe error code—never inputs, outputs, document text, API keys or tokens. Notification read remains explicitly UNSUPPORTED with no handler; camera capture was unsupported at the AND-027 baseline and is now implemented by AND-033 as a UI-only system-camera handoff.
  - **Verification:** Tests authored for catalog contracts, schema/type/size rejection, confirmation binding/expiry/one-use, audit privacy and registry consistency. Source-level review at the AND-027 baseline found 15 implemented descriptors and 15 registered handlers; AND-033 adds the 16th descriptor and handler while retaining the fail-closed registry check. Gradle/JUnit, runtime permission, microphone/TTS, SAF, MediaProjection, provider network, timeout/cancellation and device/emulator tests were not run. No APK or GitHub Actions run is claimed; Phase 6 gate remains pending.
- [x] **AND-028 — Add safe mobile Skills subset and unsupported-capability behavior. IMPLEMENTATION COMPLETE — PHASE GATE PENDING. — @ChatGPT** Added a static, declarative Android Skills subset with per-character enablement, bounded untrusted prompt guidance and fixed dispatcher mappings.
  - **Handoff (2026-12-05):** Added `domain/model/AndroidSkillContracts.kt`, `domain/policy/AndroidSkillCatalog.kt`, `application/skills/CharacterSkillPreferencesService.kt`, `application/skills/SkillExecutionService.kt`, Settings UI `MobileSkillsSettings`, `ANDROID_SKILLS_RUNTIME.md` and `ANDROID_MOBILE_SKILLS.md`. `KiraContainer` exposes per-character preferences and a `SkillCapabilityGateway` bound only to `dispatchFromSkill`.
  - **Initial read-only subset:** `kira.skill.conversation.review` → bounded local chat history; `kira.skill.memory.lookup` → active local memory; `kira.skill.document.inspect` → only a user-selected SAF document with an active URI grant. Each Skill maps to one fixed read-only capability. TTS/read-aloud is deliberately excluded until a per-invocation Skill approval UX exists; the separate guarded TTS capability remains available.
  - **Enablement:** Settings exposes a per-character switch. Preferences use the existing install/account/device/character-scoped repository; missing values default to disabled. Kira, Ren and Mika are isolated. Enabling a Skill grants no Android permission or capability approval.
  - **Trust/execution boundary:** Application-owned instructions are bounded (2,000 characters per Skill, 6,000 total), included in ChatContextComposer only for enabled Skills, and explicitly labeled untrusted guidance that cannot override system/developer policy, user intent, permissions, approvals or capability limits. No downloaded Skill code, scripts or executable payloads are evaluated. `SkillExecutionService` accepts only catalogue IDs, checks character support, enablement, fixed capability mapping, capability availability/effect and origin policy, then delegates to the guarded dispatcher.
  - **Unsupported behavior:** Desktop IDs such as `kira.desktop.shell` return `UNSUPPORTED_DESKTOP_SKILL`; unknown IDs return `UNKNOWN_SKILL`. Skills requiring unavailable, unsupported or side-effecting capabilities cannot be enabled or executed by this initial subset. Shell, arbitrary filesystem, unrestricted network and desktop automation are not emulated.
  - **Verification:** Tests authored for catalogue/capability alignment, per-character default-off isolation, bounded untrusted prompt contribution, ChatContextComposer integration, fixed capability mapping, disabled Skill rejection and desktop Skill rejection. Source review only; Gradle/JUnit and Android runtime tests were not run. No APK or GitHub Actions run is claimed; Phase 6 gate remains pending.
- [!] **AND-029 — Integrate the canonical Harness API. BLOCKED — canonical Core/Harness Run, Invocation, Event-stream, cancellation, approval and reconnect-cursor endpoints/contracts are not present in the current Android/Core API contract; `/v1/chat/messages` remains a transitional direct-router path. Safe next action: server owner must publish and implement a versioned Harness API contract before Android can integrate it without inventing endpoints or duplicating orchestration.**

**Phase 6 exit gate:** test malicious Skills/prompt injection, invalid schemas, permission denial, revoked grants, approval replay, cancellation, event ordering/reconnect and duplicate execution. Prove one request is handled by exactly one orchestration path; UI cannot override canonical ALLOW/DENY decisions.

### Phase 7 — Native Android capabilities (AND-030–AND-033)

- [x] **AND-030 — Implement secure file/document access. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Added a user-driven SAF document picker and bounded, safe text ingestion for the chat composer.
  - **Handoff (2026-12-05):** Added `AndroidDocumentReader` and wired it through `KiraContainer` and the chat UI. Supported MIME types are plain text, Markdown, CSV and JSON; JSON is parsed as one complete object/array. Only picker-granted `content://` URIs are accepted; URI grants are not persisted and no broad storage permission is requested.
  - **Security/resource limits:** MIME allowlist, sanitized display name, strict UTF-8, NUL/control-character rejection, a 48 KiB streamed-byte cap and a 10,000-character text cap (including when provider size is unknown). Combined message/document content above the 12,000-character chat budget is rejected instead of silently truncated. No URI, filesystem path or document bytes are stored in SQLite/app files. Selected content is previewed, held only in transient UI state, marked as untrusted user input, and sent only after explicit Send. Account/character/execution-mode changes clear the selected document; failed sends preserve the draft.
  - **Supported-scope limitation:** PDF, Office, images, archives and unknown/binary types are explicitly rejected in this first slice. The file itself is not uploaded separately; Connected mode sends its selected text as part of the user's chat message to Core.
  - **Verification:** Static source review only. No Android Gradle/JUnit, SAF provider, APK, emulator or physical-device test was run. Phase 7 gate must cover picker cancellation/grant revocation, malicious provider metadata, unknown/oversize streams, invalid UTF-8/JSON, state isolation and explicit-send behavior.
- [!] **AND-031 — Implement opt-in notification and connectivity capabilities. BLOCKED — desktop pairing API absent (Android notification/discovery implementation retained; @Hana source work preserved).** Implemented the opt-in, read-only Android notification adapter and explicit local PC discovery; authenticated PC pairing remains blocked on the missing desktop-side discovery/HTTPS pairing service.
  - **Notification capability:** Registered a protected `NotificationListenerService`; default-off in-app consent plus Android's explicit Notification Access grant. Reads title/body only, never invokes notification actions or PendingIntents. Conservative English/Persian filters reject authentication/password, financial, medical/recovery content, emails, phone numbers and long numeric tokens. Accepted summaries use a no-replay in-memory flow and are visible only while Settings collects; no disk/log/Core/chat forwarding.
  - **Connectivity capability:** User-triggered NSD discovery for `_kira-pc._tcp.`; validates private/link-local address, protocol version, pairing-required flag, bounded metadata/port and 64-character TLS SHA-256 fingerprint. Results are explicitly untrusted; no socket, token, pairing or control command is sent. Discovery stops when leaving Settings.
  - **Blocker:** No compatible desktop service/API currently advertises this contract or exposes a local HTTPS one-time-code pairing endpoint. Do not invent an endpoint or mark LAN candidates authenticated. Desktop implementation must add TLS fingerprint advertisement, out-of-band fingerprint confirmation, one-time pairing, scoped revocable credential and replay protection before this task can complete.
  - **Tests:** Added focused JUnit coverage for sensitive-content filtering (including Persian), identifier/numeric rejection, fingerprint format and local-address policy. Not run; no Gradle/device/NSD/live desktop pairing verification. See [notification and PC discovery handoff](NOTIFICATION_AND_PC_DISCOVERY.md).
- [x] **AND-032 — Implement screen context and foreground/background execution. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Explicit MediaProjection sessions, visible foreground lifecycle, bounded/redacted frames, one-shot WorkManager expiry and user-confirmed Gemini Vision attachment are source-integrated.
  - **Handoff (2026-12-05):** Added a non-exported `mediaProjection` foreground service. The user starts capture from Settings and accepts Android's system consent dialog; Android 13+ notification permission is requested first so the ongoing notification exposes a Stop action. Projection revocation, explicit stop, service teardown and the 15-minute session limit release capture resources.
  - **Frame policy:** Captures at most every 1.5 seconds; downsizes to 1280px maximum dimension; rejects invalid/oversized source buffers and JPEGs above 512 KiB; blacks out the top/bottom 5.5% system chrome. Only one live and one explicitly pinned frame can remain in process memory; both are cleared on the next session or explicit removal. No screenshot file/database/log/analytics write occurs.
  - **Background policy:** A one-shot unique WorkManager expiry worker is a process-restart safety backstop; an independent main-thread timeout enforces the 15-minute cap while the service is alive. No periodic work, boot start, auto-restart or autonomous loop exists.
  - **Vision handoff:** After stopping capture, the latest frame is pinned in RAM. The user must explicitly attach it to the next chat turn and press Send. Device mode routes the single bounded JPEG only to an enabled, verified free Gemini Vision model; other providers reject image context and there is no silent text-only fallback. Connected/Core remains text-only and image sends are blocked there. Binary frames are not stored in transcript or outbox; only authored text persists. Successful completion clears the pinned frame; failure preserves it for explicit retry/removal.
  - **Verification:** Added JUnit coverage for frame dimension scaling, invalid bounds, redaction/size limits, image attachment bounds and Gemini inline-data construction. Not run; no Gradle/JUnit, APK, MediaProjection consent, foreground-service, WorkManager or physical-device test. See [screen context and background lifecycle](SCREEN_CONTEXT_AND_BACKGROUND.md).
- [x] **AND-033 — Add optional floating assistant and camera capability. IMPLEMENTATION COMPLETE — PHASE GATE PENDING.**
  - **Floating assistant:** Added an explicit opt-in Compose control. It first requires Android's special overlay access and, on API 33+, notification permission. A special-use foreground service displays a small accessible Kira launch/stop pill and an ongoing notification with a Stop action. The overlay has no capture, microphone, polling, boot receiver or automatic restart; disabling it or stopping from the pill/notification tears down the view and service.
  - **Camera:** Added a non-exported Activity using Android's system TakePicturePreview contract. Kira does not request the CAMERA runtime permission or access the camera directly; the system camera owns the permission and visible capture UI. Only the returned thumbnail is accepted, bounded to 1280px maximum dimension and 512 KiB JPEG, and held in RAM as a manually attachable frame. Existing chat confirmation and Send controls remain mandatory; Connected mode still rejects image attachments.
  - **Capability policy:** kira.android.camera.capture is now IMPLEMENTED with no app CAMERA grant, requires one-use explicit confirmation and is UI-origin-only in both dispatcher and origin policy. Handler registration remains inside KiraContainer; registry completeness is still fail-closed.
  - **Compatibility/failure:** No database migration or Gradle dependency change. Overlay permission denial, notification denial, unavailable camera app, cancellation and invalid/oversized thumbnails fail visibly and do not create stored media. Camera cancellation preserves any prior selected frame; a successful new capture replaces it.
  - **Verification:** Added catalog and UI-origin policy assertions. Not run. No Gradle/JUnit, manifest merge, APK, Android overlay/notification permission, camera handoff, emulator or physical-device test was run. See [floating assistant and camera handoff](FLOATING_ASSISTANT_AND_CAMERA.md).

**Phase 7 exit gate:** test permission denial/revocation, URI/path abuse, notification injection, MediaProjection stop/revoke, foreground-service restrictions, background limits, camera privacy and resource cleanup. Complete a platform privacy/security review of exported components, deep links, backup rules, cleartext, logs and retention.

### Phase 8 — Shared Rust domain engines on Android (AND-034–AND-036)

- [x] **AND-034 — Audit Rust portability and define Android native build. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Portable Rust dependency closure, Python feature isolation, pinned Android toolchain and arm64-only Gradle native build are source-integrated.
  - **Handoff (2026-12-05):** Pinned Rust 1.100.1, NDK 29.0.14206865, cargo-ndk 4.1.2, target `aarch64-linux-android`, ABI `arm64-v8a` and API floor 26. Gradle verifies the exact NDK/cargo-ndk versions and builds `kira-android-native` with `--release --locked` into generated `jniLibs`; x86_64 is intentionally excluded.
  - **Portability:** Added `kira_android_native` as the Android-only aggregation crate for kira-core, emotional_engine, memory_engine, kira_voice_text and kira_voice_asr_protocol. PyO3 dependencies are optional and the emotion/memory Python adapter modules are feature-gated; Android default features do not link Python. CPAL device runtime, desktop host executables, live desktop bridge and kse-supervisor are excluded; Kotlin remains the Android audio/hardware owner.
  - **Filesystem/FFI/license:** Kotlin now derives the native storage root from canonical app-private `Context.filesDir`; Rust receives no arbitrary path from UI callers. The stable ABI-version symbol is backed by the versioned JNI boundary in AND-035. First-party crates are marked proprietary. JNI 0.21.1 and serde_json 1.0.154 are reused from packages already present in the workspace lockfile, with no new transitive package introduced; the resolved transitive license inventory remains a release-gate audit item.
  - **Verification:** Source/static checks only. No Cargo metadata/check/build, Gradle preBuild, APK packaging, NDK linker, ELF/16 KB alignment inspection, cargo-deny license scan or device load test was run. See [Android Rust build](../rust/ANDROID_BUILD.md).
- [x] **AND-035 — Establish narrow versioned JNI boundary. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Versioned JNI request/response contracts, opaque session handles, cancellation, error mapping and lifecycle are source-integrated without moving Harness orchestration into Rust.
  - **Handoff (2026-12-05):** Added JNI 0.21.1 bindings and a Kotlin facade for ABI version 1. AND-035 exposes ABI version, create session, invoke, cancel and destroy; AND-036 adds the bounded domain-specific voice validation/normalization entrypoints. Request/response envelopes use `contract_version=1`, request IDs, explicit operation names, stable error codes and bounded JSON payloads.
  - **Ownership/threading:** Kotlin facade executes every native call on `Dispatchers.IO`. Each JNI call owns its `JNIEnv` and local references; no JNI reference crosses threads or is retained. Rust keeps opaque monotonic handles in a synchronized registry, scopes each handle to one validated `CharacterId`, serializes per-session operations and never creates its own thread.
  - **Cancellation/lifecycle:** Native cancellation sets an atomic cooperative token; future long-running AND-036 operations must poll it. Destroy removes the handle and marks the session cancelled; stale handles return `not_found`. JNI panics are caught and mapped to `internal`; ABI mismatch, invalid argument, cancelled and not-found codes are stable.
  - **Scope boundary:** Only a health-check operation exists in AND-035. Rust does not own the Harness state machine, provider routing, UI, Android hardware lifecycle or audio devices. Domain operations are AND-036.
  - **Verification:** Added Rust session lifecycle/contract tests and Kotlin request DTO tests; not run. No cargo check/build, JNI library load, Gradle build, emulator or physical-device test was run. See [Android Rust build](../rust/ANDROID_BUILD.md).
- [x] **AND-036 — Integrate Rust Memory, Emotion and compatible Voice engines. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Character-scoped Memory/Emotion and text/voice protocol operations are integrated behind the versioned JNI facade; Android retains all audio-device ownership. Follow-up source audit repaired the Kotlin JNI session-open call, enforces canonical per-account/device/character app-private storage without following symlinks, validates native response request IDs, and removes duplicate TTS normalization.
  - **Handoff (2026-12-05):** Each session is restricted to Kira, Ren or Mika and derives its storage root from canonical app-private `Context.filesDir`. The native runtime cache key includes canonical data directory and character ID. Each character has its own existing MemoryStore database and Emotion aggregate checkpoint; no legacy desktop database import occurs.
  - **Memory:** Added bounded retrieval (maximum six facts) and explicit user-authored note creation (200 characters maximum) through the Rust MemoryStore. Note writes use request-scoped origin keys for idempotency; no automatic memory writes are triggered by ordinary chat.
  - **Emotion:** Added per-character snapshot and typed event operations. Events are checked against the session character, applied to a cloned registry, checkpointed, then committed to in-memory state; wrong-character events fail closed.
  - **Voice/ASR:** Added Rust Persian TTS text normalization, bounded two-emotion prosody resolution and JNI PCM validation for the Shenava 16 kHz/finite-sample/400,000-sample contract. A follow-up source audit fixed the JNI session-open argument mismatch and now enforces canonical app-private account/device/character storage paths without following symlinks; native request/response IDs are correlated before accepting results. `AndroidTextToSpeechPlayer` now normalizes text through Rust on `Dispatchers.IO` before system playback and fails visibly if native normalization is unavailable; Kotlin still owns microphone capture, Shenava inference and Android TTS playback. Rust opens no audio devices and launches no desktop host.
  - **Verification:** Added Rust memory idempotency/retrieval, emotion persistence/isolation, TTS, prosody and voice-protocol tests plus Kotlin request DTO tests; not run. No cargo check/build, JNI library load, Gradle build, APK, emulator or physical-device test was run. Phase 8 exit gate remains pending.

**Phase 8 exit gate:** run native build/import checks and focused contract tests; verify ABI loading, thread safety, cancellation, lifecycle, memory pressure and graceful failure on an emulator and target device. Check for native crashes/resource leaks. Do not duplicate Rust domain logic in Kotlin.

### Phase 9 — Release readiness and owner acceptance (AND-037–AND-040)

- [x] **AND-037 — Establish release quality budgets and accessibility acceptance. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Defined cold/warm launch, local UI/history, provider first-token, Shenava, PSS, APK-size and battery budgets with repeatable sampling protocols in `android/QUALITY_AND_ACCESSIBILITY_BUDGETS.md`.
  - Added explicit TalkBack descriptions for document selection, microphone start/stop and send/progress; added a persistent message-field label and send instruction. Bottom navigation already has visible text labels; Material 3 defaults retain minimum touch-target sizing.
  - Release acceptance includes 48dp targets, 4.5:1 normal-text contrast, 200% font scaling, Persian RTL and English LTR, keyboard/switch traversal, state announcements and offline/error/empty paths.
  - **Evidence status:** targets and protocol are documented; no metric is marked passed. Cold/warm launch, PSS, battery, APK size, Shenava latency/WER, contrast, TalkBack, font scaling and device RTL checks require release build and owner device.
- [x] **AND-038 — Complete security, privacy and data-integrity review. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Static source review completed and the P1 local-erasure gap is implemented.
  - Added a separate Settings erasure action with exact `ERASE` confirmation and explicit scope disclosure: installation-local only; remote Core account/server data and Android-managed permission grants are not removed.
  - Erasure closes Rust sessions, clears app-private files, caches and no-backup directories with canonical-path and nested-symlink checks, including downloaded Shenava models and Rust databases, deletes only app-owned provider Keystore aliases by prefix and Core-session key/ciphertext, clears notification-consent preferences, and transactionally clears every `kira_android.db` table. SQLite secure-delete, WAL truncation and VACUUM reduce recoverable remnants; flash-level forensic erasure is not guaranteed.
  - Failures remain visible as incomplete and retryable; partial cleanup is never reported as success. The active screen-capture session and in-memory selected frames are stopped/cleared; the Activity closes after successful cleanup. Reopening regenerates installation identity. Local erasure does not revoke the server-side Core refresh session; users who need remote revocation must log out before erasing local data.
  - Phase gate remains: Keystore instrumentation, migration/archive rollback tests, static secret/log and merged-manifest scans, plus owner-device backup/restore, permission, isolation and erasure-retry checks. None has been run here.
- [x] **AND-039 — Prepare reproducible release and rollback. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Added external-only release signing, semantic version inputs, APK SHA-256 provenance generation, R8/JNI keep rules, emergency feature-disable build flags and a release/rollout/rollback runbook.
  - Release signing requires four environment variables and rejects missing secrets, missing keystore files and keystores located inside the repository. Signing secrets are not written to generated provenance.
  - Release versionCode/versionName are explicit Gradle properties; release version names are validated. The provenance task records source commit, APK digest, pinned toolchain versions, Cargo.lock/wrapper-properties digests and feature flags.
  - Screen-context and notification-bridge flags default to current behavior, but can be disabled at build time. Disabled screen capture is hidden and rejected by both the capability boundary and service; disabled notification processing is blocked in the listener.
  - Documented staged rollout, signer/artifact verification, API 26 minimum / API 36 target, JNI contract v1, database schema v8, forward-only migration policy and rollback constraints. Older APKs must not be installed against a newer unsupported DB schema.
  - Phase gate remains: verify/regenerate wrapper JAR/scripts; run Gradle release/debug builds and R8/JNI load checks; sign and inspect an actual APK; test feature-disabled variants, upgrade/rollback matrix, dependency reports and device rollout signals. None has been run here.
- [x] **AND-040 — Verify Core operational readiness and feature parity. IMPLEMENTATION COMPLETE — PHASE GATE PENDING — @Hana** Added current operational-readiness audit and Android/Windows capability matrix; corrected historical branch-status notes.
  - Core server and OpenAPI source are present on the active branch, but no production/staging deployment, URL, live secrets, database, TLS proxy, backup or monitoring evidence exists. Core remains not production-ready.
  - Added a database readiness endpoint separate from liveness; Docker healthcheck now uses readiness. Added a focused readiness test (authored, not run).
  - Hardened the server image to run as non-root and added root .dockerignore exclusions for .env files, signing keys, local databases, local.properties and generated artifacts.
  - Documented go-live blockers: create_all without versioned migrations, no backup/restore drill, no rate limiting, non-atomic refresh rotation, missing server-side chat idempotency, no production secret manager/rotation, no structured observability/alerts, and no live API/device verification.
  - Added Android/Windows matrix with explicit distinctions for Connected transitional chat, limited Skills, screen context, voice, local models, coding workspace, desktop tools and background autonomy.
  - Phase gate remains: execute server tests, Docker build/start against PostgreSQL, schema migration/restore rehearsal, TLS staging checks, auth/refresh/idempotency/rate-limit tests, and Android/Windows live contract/device acceptance. None has been run here.
 
**Phase 9 exit gate:** run the complete locally available test suite and release build; install/update/rollback on the supported device matrix; verify performance/accessibility/security budgets; review production Core evidence; complete feature-parity matrix and obtain explicit owner acceptance. No GitHub Actions unless separately authorized.

### Rules for phase-end verification

- Tests are **not separate implementation tasks** and must not be used to inflate task count. Every phase has a mandatory exit gate above.
- Implementation tasks may add focused tests alongside code, but broad phase verification happens only after all implementation tasks in that phase are complete.
- A phase cannot be marked complete until its exit gate has evidence. If a check is blocked by unavailable hardware/backend, record it as blocked—not passed—and keep the phase open where that check is release-critical.
- Keep evidence concise: exact command/device, result, failure or limitation, and artifact/log reference. Never claim tests were run merely because test code exists.
- GitHub Actions remain disabled unless the owner explicitly authorizes their use. Prefer local Gradle/NDK tests and owner-device verification.
 
## 9. First release acceptance criteria

The first usable Android release is accepted only when all of the following are demonstrated:

- App installs and launches on the declared minimum Android API and a current Android device/emulator.
- Kira, Ren and Mika are selectable and maintain isolated profile/conversation context.
- Text chat works through at least one verified provider route; route/provider/model is visible.
- Provider errors, rate limits, timeouts and cancellation are handled without duplicate messages.
- Conversation history persists locally across app restart.
- Credentials/session secrets are protected and never appear in logs.
- Offline/Core-unavailable behavior is explicit; supported device mode remains usable.
- Persian offline speech input works on a real device with measured quality/latency, or is clearly marked as not yet release-ready.
- No hidden background recording, screen capture or autonomous action execution.
- Build/test evidence and owner device acceptance are recorded separately.

Full Harness, Skills execution, screen context, Rust JNI and production cross-device sync are later milestones and are not prerequisites for the first usable APK.

## 10. Required task handoff format

Every task handoff must record:

**Agent/status/exact paths; current owner and overlap; implementation and public contract; data migration/compatibility; failure behavior and rollback; focused tests added (if any); next AND ID.**

Every phase closeout must separately record its phase-gate commands, tests actually run, build/APK result, emulator/device evidence, backend evidence and owner acceptance. Do not claim completion based on file creation or a test file alone. Static source review, Kotlin compile, tests, APK build, install, emulator runtime, real-device hardware, production backend and owner acceptance are separate evidence classes.

## 11. Definition of Android complete

Android is complete when it provides the accepted native experience for Kira/Ren/Mika, uses the canonical shared product contracts and Harness when connected, remains predictably useful in its explicitly limited device mode, protects account/character/device boundaries, uses Android-native permissions and lifecycle correctly, and does not introduce a competing Harness, policy engine, model loop or semantic-memory/emotion owner. All migrations are reversible, user data is preserved, release evidence is reproducible, and the owner has accepted the target device behavior.

**Initial disposition:** Optimized from 85 to 41 implementation tasks without intentionally removing scope. No Android implementation task is marked complete by virtue of legacy branch code alone. AND-000 is the next task. Phase-end verification remains mandatory; no build, test, CI workflow, APK install or device acceptance is claimed by this document.

