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

## 8. Quality remediation plan — active tasks

The previous implementation plan AND-000–AND-040 is preserved verbatim in [the dated task archive](../docs/ANDROID_IMPLEMENTATION_TASKS_ARCHIVE_2026-12-07.md). Those entries describe the implementation history and must not be interpreted as verified release acceptance. The active queue below replaces that plan and focuses on the concrete maintainability, concurrency, recovery, integration and verification gaps found in the source audit.

**Execution rule:** work in dependency order. Do not start broad refactors before establishing a reproducible build/test baseline. Preserve the native modular-monolith architecture and the single Harness/Core orchestration authority. Do not create a second Android Harness, duplicate Rust domain ownership, or use GitHub Actions unless the owner explicitly authorizes it.

**Current handoff:** AND-041 and AND-008 are complete with hosted build and API 36 emulator evidence. AND-042 is in progress: adding the cross-platform Rust + Android verification entry point and running the Rust workspace checks/tests.

## 8.1 Open carry-over tasks from the archived implementation plan

The following original tasks were not complete at the time of archival. Their original IDs are retained and they are restored here in original phase/dependency order. A task may have partial implementation; the status remains blocked until its stated acceptance evidence exists. These carry-overs are part of the active queue and must not be silently treated as completed.

### Phase 1 — Native foundation

- [x] **AND-008 — Complete first debug APK and runtime baseline. IMPLEMENTATION COMPLETE — PHASE GATE PENDING.** A debug APK was built with both `arm64-v8a` and `x86_64` Rust JNI libraries, installed on an API 36 x86_64 emulator and launched successfully in GitHub Actions run `47804345205` (#1762, commit `97fa231f41ba525955969a594e838c993c569732`). The emulator API exceeds the API 26 minimum. Artifact `Kira-Android-debug-APK` (ID `16050979593`) contains the verified output; owner physical-device acceptance remains separate.

### Phase 3 — Persian voice and audio

- [!] **AND-016 — Establish voice quality and resource baseline. BLOCKED — AND-050 / owner-device verification required.** Run `VOICE_QUALITY_BASELINE.md` on a supported physical Android device; attach the Persian corpus results and measured WER, latency, RAM/CPU/thermal behavior, TTS language availability, interruption handling and missing-model/offline behavior. Source-level smoke checks do not satisfy this task.

### Phase 4 — Core connected mode

- [!] **AND-019 — Complete shared Core history pagination. BLOCKED — server contract and implementation required.** Android currently handles the server's fixed limits (200 conversations / 5,000 messages) honestly and does not fabricate cursors, but true cursor pagination is still absent server-side despite the OpenAPI declaration. Implement and test a stable, signed/opaque cursor contract with deterministic ordering and scope validation in Core/OpenAPI, then integrate it in Android and verify multi-page history, empty pages, invalid/expired cursors, account/character isolation and concurrent updates. Coordinate this work with AND-048; do not mark complete based on the bounded fixed-limit fallback.

### Phase 6 — Skills and canonical Harness integration

- [!] **AND-029 — Integrate the canonical Harness API. BLOCKED — AND-047 / canonical server contract required.** The Android client still uses transitional `/v1/chat/messages`; the versioned Run, Invocation, event stream/reconnect cursor, cancellation and approval contracts must be published and implemented by the Core/Harness owner before Android integration. Keep Android blocked rather than inventing endpoints or duplicating orchestration. Complete only after contract tests prove the canonical lifecycle end-to-end.

### Phase 7 — Native Android capabilities and PC pairing

- [!] **AND-031 — Complete authenticated desktop pairing and connectivity. PARTIALLY IMPLEMENTED / BLOCKED — desktop pairing service required.** Preserve the already implemented opt-in, read-only notification adapter and local PC discovery. Complete the missing authenticated pairing flow only after the desktop side provides discovery plus an authenticated HTTPS pairing/session contract. Verify explicit consent, identity binding, replay protection, TLS, expiry/revocation, reconnect and permission/lifecycle behavior. Do not rewrite the completed notification/discovery work.

**Carry-over count:** 5 historical tasks; 1 complete (AND-008), 4 remain open (AND-016, AND-019, AND-029, AND-031). AND-041–AND-051 are the new quality-remediation tasks.

### Phase A — Establish a trustworthy verification baseline (AND-041–AND-042)

- [x] **AND-041 — Reconcile and prove the Android build toolchain. IMPLEMENTATION COMPLETE — PHASE GATE PENDING.** Reconciled AGP 9.4.0 + Gradle 9.8.1 + Kotlin Compose 2.5.0; removed unused JitPack; retained and documented NDK 29.0.14206865 because the current `preBuild` compiles Rust JNI; pinned Rust 1.100.1 and cargo-ndk 4.1.2; updated wrapper/distribution checksums and build instructions. **Verified evidence:** GitHub Actions full workflow run `47804345205` (#1762), commit `97fa231f41ba525955969a594e838c993c569732`, Ubuntu/JDK 17. Command: `./gradlew --no-daemon --stacktrace --refresh-dependencies -Pkira.android.includeX86_64=true :app:testDebugUnitTest :app:assembleDebug`. Kotlin/JVM result: 131 tests passed, 0 failures, 0 errors, 0 skipped. The locked Rust JNI build and debug APK assembly passed for `arm64-v8a` and `x86_64`; API 36 x86_64 emulator install and launch passed. Artifact `Kira-Android-debug-APK` (ID `16050979593`) contains the universal debug APK; APK SHA-256 `e4de00fd234bb5c5659181d820fc4b6ae22bdeba152a1aab750d1bca2872ffa7`. Independent `readelf -lW` inspection confirmed all 18 packaged native libraries have 16 KB (`0x4000`) LOAD alignment. This proves the pinned build on the hosted Linux runner; a separate developer-machine build and owner physical-device acceptance are not claimed.
- [~] **AND-042 — Establish an executable automated test gate. IN PROGRESS — @Hana.** Android JVM coverage currently passes (131/131) and the debug APK builds/runs on API 36 x86_64; remaining work is to run the Android Rust dependency-closure host tests, NDK-backed Android target checks, add the cross-platform verification script and make CI invoke that same entry point. Run the existing Android JVM/JUnit suite and relevant Rust tests/checks with the pinned toolchain; repair test compilation, fixtures and environment failures. Add a repeatable local verification entry point that runs Kotlin compile/tests, Android debug assembly and Rust checks without GitHub Actions. Record which tests genuinely ran and their results; distinguish unavailable device/backend checks from passing tests.

### Phase B — Reduce structural complexity without changing product behavior (AND-043–AND-044)

- [ ] **AND-043 — Decompose the oversized Compose application root.** Refactor `ui/KiraApplicationRoot.kt` (currently approximately 128 KB) into cohesive screen/composable files and lifecycle-aware presentation state holders/ViewModels. Keep composables focused on rendering and intent dispatch; move business orchestration, persistence, networking and permission decisions out of UI. Preserve navigation, Persian RTL, accessibility semantics, character isolation and all existing user-visible behavior. Add focused UI/state tests where practical; avoid a visual redesign.
- [ ] **AND-044 — Reduce the dependency composition root to bounded factories.** Refactor `application/KiraContainer.kt` (currently approximately 26 KB) into a small, readable process composition root plus cohesive factories for local data, remote/Core, chat, voice, capabilities and native engines. Retain one application-level owner and explicit construction order. Avoid introducing a DI framework or Gradle modules without a demonstrated need. Add composition/registry tests and prove that every implemented capability has exactly one guarded handler.

### Phase C — Correct chat concurrency and durable recovery (AND-045–AND-046)

- [ ] **AND-045 — Scope chat serialization to the correct execution key.** Audit the process-wide `Mutex` in `ChatInteractor`. Replace global serialization with per-conversation (or otherwise contractually correct) coordination so independent conversations and Kira/Ren/Mika sessions can progress concurrently while duplicate sends within one conversation remain ordered and safe. Define behavior for same-conversation overlapping sends, cancellation, character switching and process recreation. Add deterministic coroutine tests proving both isolation and ordering.
- [ ] **AND-046 — Complete the durable Outbox failure/recovery audit.** Trace every Outbox state transition through timeout, cancellation, process death, offline recovery, retry and uncertain server acceptance in both Device and Connected modes. Prove idempotency end-to-end, including server-side behavior where Connected mode is involved; never blindly replay an uncertain non-idempotent request. Fix invalid transitions, stuck records, duplicate delivery or lost user-visible outcomes found by tests. Add crash/restart and retry tests, and document manual reconciliation behavior when the server cannot confirm an outcome.

### Phase D — Close canonical Core/Harness and server gaps (AND-047–AND-048)

- [ ] **AND-047 — Define and integrate the canonical Harness API contract.** Replace the transitional direct-router `/v1/chat/messages` dependency only after the desktop/Core owner publishes a versioned contract for Runs, Invocations, ordered events/reconnect cursors, cancellation and approvals. Align Android DTOs and transport with the canonical contract; prove one execution authority per turn and no duplicate local/Core side effects. If the server contract is not yet available, keep this task explicitly blocked and document the exact owner-side dependency—do not invent endpoints or emulate Harness orchestration in Kotlin.
- [ ] **AND-048 — Bring Kira Core to an operationally testable state.** Resolve the blockers recorded in `CORE_OPERATIONAL_READINESS.md` and `CORE_BACKEND_AUDIT.md`: versioned database migrations instead of schema creation-only startup, tested backup/restore, rate limiting, atomic refresh-token rotation, server-side chat idempotency, production secret management/rotation, structured logs/metrics/alerts, TLS deployment and readiness checks. Add integration tests against a disposable PostgreSQL-backed service. No production-ready claim until a staging deployment and operational evidence exist.

### Phase E — Verify native integration and Android runtime behavior (AND-049–AND-050)

- [ ] **AND-049 — Prove Rust/JNI build, ABI and lifecycle integration.** Run Cargo metadata/check/tests for the Android target, build the pinned NDK arm64 library, package it in the APK and load it on a supported device/emulator. Verify ABI version negotiation, request correlation, cancellation, stale handles, per-character storage isolation, symlink/path defenses, native panic/error mapping and resource cleanup. Resolve toolchain/license/alignment issues found; retain Rust ownership of shared Memory/Emotion/Voice engines and keep Android audio-device ownership in Kotlin.
- [ ] **AND-050 — Complete real-device voice, permission and capability acceptance.** Execute the documented Shenava WER/latency/resource protocol and TTS/audio interruption tests on the owner-selected device. Exercise microphone, notification, overlay, camera, MediaProjection and foreground-service permission denial/revocation, lifecycle interruption and cleanup. Validate screen-frame privacy/redaction and explicit user confirmation. Record device/API/build/model, raw measurements and limitations; no source-integrated feature is considered device-verified without this evidence.

### Phase F — Release-quality and owner acceptance (AND-051)

- [ ] **AND-051 — Execute the complete Android security, accessibility, performance and release gate.** Run the checks in `QUALITY_AND_ACCESSIBILITY_BUDGETS.md`, `SECURITY_PRIVACY_REVIEW.md` and `RELEASE_AND_ROLLBACK.md`: account/character/device isolation, secret/log/manifest/backup review, migrations and data-erasure recovery, TalkBack, contrast, 200% font scaling, Persian RTL/English LTR, touch targets, cold/warm launch, history latency, PSS, battery, APK size, crash/ANR and release signing/provenance. Install, upgrade and rollback the actual release APK on the declared device matrix. Attach reproducible evidence and obtain explicit owner acceptance; keep every unmeasured budget marked pending.

**Active remediation task IDs:** 11 (AND-041–AND-051); 1 complete (AND-041), 10 not yet complete.
**Prior implementation history:** 41 task IDs (AND-000–AND-040), preserved in the dated archive.  
**Open carry-over count:** 4 (AND-016, AND-019, AND-029, AND-031).
**Current verified release state:** debug APK build, 131 JVM tests and API 36 emulator smoke test are verified; full release is not established until Rust workspace tests, owner physical-device/voice checks, remaining carry-overs, backend readiness and AND-042 onward are evidenced.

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

**Tracker transition (2026-12-07; updated after CI run #1762):** The original AND-000–AND-040 implementation plan is archived in `../docs/ANDROID_IMPLEMENTATION_TASKS_ARCHIVE_2026-12-07.md`. The active queue is AND-041–AND-051. AND-008 and AND-041 now have successful build and API 36 emulator evidence; the complete Android release is not accepted. Rust workspace checks/tests, owner physical-device and voice checks, remaining Core/pairing carry-overs, security/accessibility/performance release gates and owner acceptance remain separate work.
