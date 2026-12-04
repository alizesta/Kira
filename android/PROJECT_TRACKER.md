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
- `[x] SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING` (implementation/evidence exists; does not imply tests or device acceptance)
- `[!] BLOCKED — <exact blocker and safe next action>`

A test authored is not a test run. A build without device installation is not device acceptance. A server source tree is not a deployed server. A working Core chat endpoint is not full Harness integration.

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

## 8. Ordered implementation plan

### Phase 0 — Baseline, audit and branch setup (AND-000–AND-006)

- [ ] **AND-000 — Record Android branch baseline.** Capture this branch HEAD, base SHA, legacy Android branch HEAD and source file hashes. No source changes.
- [ ] **AND-001 — Audit legacy Android app.** Inventory modules, app entry, composition root, UI/navigation, chat, providers, local store, Core client, Shenava, voice, floating assistant, tests and build setup.
- [ ] **AND-002 — Audit Core backend and deployment gap.** Verify endpoints, auth/session rotation, DB migrations, chat implementation, credential encryption, rate limiting, CORS/network exposure, health and operational secrets.
- [ ] **AND-003 — Audit shared contracts and parity.** Compare OpenAPI with actual server/client behavior; identify missing fields, errors, streaming, idempotency, pagination and versioning.
- [ ] **AND-004 — Map reusable code to current architecture.** Mark each legacy file KEEP / ADAPT / REWRITE / DROP with evidence; do not copy unreviewed code.
- [ ] **AND-005 — Define first-slice acceptance and device matrix.** Select minimum supported Android version/API, emulator/device coverage, chat/route/voice acceptance and local build command.
- [ ] **AND-006 — Confirm dependency and license inventory.** Record Kotlin/AGP/Compose/NDK/SDK/ABI versions and native model/runtime licenses before adding/upgrading dependencies.

### Phase 1 — Android foundation and first usable APK (AND-007–AND-015)

- [ ] **AND-007 — Establish single Android composition root.** Wire repositories, use cases, stores and gateways once; no service construction inside Compose.
- [ ] **AND-008 — Port native app shell and navigation.** Bring across only the necessary Compose screens, theme and navigation from legacy branch.
- [ ] **AND-009 — Implement character identity/profile selection.** Kira/Ren/Mika IDs, profile data, boundaries and per-character settings are explicit and isolated.
- [ ] **AND-010 — Implement local conversation persistence.** Use the existing SQLite/Room approach after audit; include schema versioning and migrations.
- [ ] **AND-011 — Implement provider-neutral ModelGateway contract.** One request/result/stream/cancellation contract for Core and device routes.
- [ ] **AND-012 — Port provider/model routing.** Reuse verified Android provider adapters and discovery; support enabled/disabled routes, priorities, model compatibility and bounded failover.
- [ ] **AND-013 — Implement first chat vertical slice.** Compose → ChatInteractor → context/profile → gateway → persisted response; ordinary text works end-to-end.
- [ ] **AND-014 — Add local error, timeout and cancellation UX.** Distinguish offline, unauthorized, rate-limited, provider failure, timeout and uncertain send.
- [ ] **AND-015 — Build and install first debug APK.** Record Gradle command, build output, artifact identity and emulator/device launch result. Do not invoke GitHub Actions.

### Phase 2 — Character, context and memory parity (AND-016–AND-022)

- [ ] **AND-016 — Centralize Android context assembly.** One context builder with explicit character, conversation, session and device scope.
- [ ] **AND-017 — Add bounded conversation history/context.** Pagination, truncation, token/size budget and deterministic ordering.
- [ ] **AND-018 — Add local short-term memory.** Session-scoped context with TTL and deletion/clear semantics.
- [ ] **AND-019 — Add character-isolated local long-term memory.** Local records include account and character IDs; no cross-character reads.
- [ ] **AND-020 — Add Core memory adapter.** Revision-aware fetch/update and conflict behavior; local cache is not a second canonical owner.
- [ ] **AND-021 — Add profile/version reconciliation.** Apply account profile revisions without overwriting newer device-only preferences.
- [ ] **AND-022 — Add hostile character-isolation tests.** Cross-character conversation, profile, memory, cache, route and session access must fail closed.

### Phase 3 — Voice and Persian speech (AND-023–AND-030)

- [ ] **AND-023 — Audit and port Shenava assets/runtime.** Verify model files, license, ABI, size, quantization, memory and offline behavior.
- [ ] **AND-024 — Implement Android audio capture adapter.** Runtime permission, AudioRecord lifecycle, audio focus, interruption and explicit stop.
- [ ] **AND-025 — Integrate offline Persian ASR.** Shenava on-device transcription with bounded CPU/RAM, cancellation and clear model-unavailable behavior.
- [ ] **AND-026 — Implement speech input UX.** Visible recording state, partial/final transcript, edit-before-send and permission-denied state.
- [ ] **AND-027 — Implement TTS/playback adapter.** Device output selection, audio focus, interruption and cleanup; keep audio hardware outside chat orchestration.
- [ ] **AND-028 — Add voice response policy.** Character voice preferences and user settings; no forced auto-play without explicit preference.
- [ ] **AND-029 — Add voice lifecycle/failure tests.** Permission revoke, call interruption, app background, route change, stop/restart and process death.
- [ ] **AND-030 — Verify Persian quality on real device.** Record test corpus, WER/known failure classes, latency and RAM; owner acceptance required.

### Phase 4 — Kira Core connected mode (AND-031–AND-040)

- [ ] **AND-031 — Harden Core client transport.** TLS, timeouts, bounded bodies, safe errors, redirect policy and typed API failures.
- [ ] **AND-032 — Implement secure account/session lifecycle.** Register/login/refresh/logout, rotation, revocation, Keystore storage and process restart.
- [ ] **AND-033 — Connect account and device registration.** Stable Account ID, device capabilities and account-scoped authorization.
- [ ] **AND-034 — Connect shared character profiles and settings.** Revision-aware read/write; device-only settings stay local.
- [ ] **AND-035 — Connect conversations and history.** Pagination, character filter, cursor semantics and cache invalidation.
- [ ] **AND-036 — Connect shared Core chat.** Use existing chat endpoint as transitional path; label its behavior and limitations. Do not call it Harness-complete.
- [ ] **AND-037 — Connect Cloud Route settings and credentials.** Explicit credential entry/transfer; secrets never returned by read APIs.
- [ ] **AND-038 — Connect shared memory.** Character-scoped memory revisions and conflict resolution.
- [ ] **AND-039 — Implement explicit Connected/Device mode selection.** Show mode, current route, sync state and fallback reason. No silent privacy/cost changes.
- [ ] **AND-040 — Verify account isolation and server failure behavior.** Expired/revoked tokens, cross-account IDs, unavailable Core, duplicate requests and DB conflicts.

### Phase 5 — Offline mode, sync and recovery (AND-041–AND-048)

- [ ] **AND-041 — Define device-mode capability matrix.** Specify exactly which chat, provider, memory, voice, skills and device actions work without Core.
- [ ] **AND-042 — Implement explicit offline routing.** Use only device-configured routes; do not leak secrets or local endpoint addresses into shared settings.
- [ ] **AND-043 — Implement outbox/idempotent message reconciliation.** Stable request IDs; uncertain send outcomes reconcile before retry.
- [ ] **AND-044 — Implement conflict-aware sync.** Revision-based merge for settings/profile/memory; transcript ordering and duplicate prevention.
- [ ] **AND-045 — Implement safe local cache lifecycle.** TTL, size caps, account switching, logout, clear data and encryption boundaries.
- [ ] **AND-046 — Handle process death and reboot.** Restore safe UI state and durable work without replaying side effects or recording sessions.
- [ ] **AND-047 — Add backup/export/import policy.** Explicit user consent, versioned export, integrity checks and non-destructive import preview.
- [ ] **AND-048 — Verify PC/Core unavailable scenarios.** App remains useful in supported device mode; report unavailable shared features honestly.

### Phase 6 — Skills, capabilities and Harness connection (AND-049–AND-057)

- [ ] **AND-049 — Define Android capability descriptor contract.** Stable IDs, input/output schema, permission requirements, side-effect class, limits and platform support.
- [ ] **AND-050 — Implement one Android capability registry/dispatcher.** Every model/UI initiated device action passes validation and policy; registry does not grant permission.
- [ ] **AND-051 — Add shared Skills catalogue client.** Installable Skills shared by Kira/Ren/Mika with per-character enablement; skill text remains untrusted.
- [ ] **AND-052 — Implement safe mobile Skills subset.** Read-only and low-risk device capabilities first; unsupported desktop capabilities clearly unavailable.
- [ ] **AND-053 — Define Harness API compatibility adapter.** Map Run/session/character/invocation/events and errors to Android contracts; no new orchestration loop.
- [ ] **AND-054 — Connect Android chat to canonical Harness endpoint.** Use one route per turn; preserve message identity, cancellation, streaming and policy results.
- [ ] **AND-055 — Connect approval UI to canonical policy decisions.** Display exact action, arguments, scope, risk and expiry; UI cannot change ALLOW/DENY.
- [ ] **AND-056 — Add Run progress/cancel event adapter.** Ordered events, bounded stream, reconnect cursor and one terminal result.
- [ ] **AND-057 — Prove no duplicate brain or execution.** Connected mode uses Core/Harness orchestration; device mode uses bounded application flow. No request is processed by both.

### Phase 7 — Native Android capabilities (AND-058–AND-066)

- [ ] **AND-058 — Add notification capability (opt-in).** Permission, privacy filters, notification listener only if strictly needed, and no action execution from untrusted content.
- [ ] **AND-059 — Add MediaProjection screen context.** User-approved session, foreground service, visible indicator, redaction and stop/revoke handling.
- [ ] **AND-060 — Add Android file/document capability.** Storage Access Framework, narrow URI grants, MIME/size validation and safe parsing.
- [ ] **AND-061 — Add background task adapter.** WorkManager for deferrable work; no autonomous infinite loop; quiet hours and owner consent.
- [ ] **AND-062 — Add foreground service only where justified.** Correct service type, notification, start/stop contract and Android-version restrictions.
- [ ] **AND-063 — Add floating assistant integration.** Overlay permission only if required; accessible, battery-aware and fully disableable.
- [ ] **AND-064 — Add camera capability (optional).** Explicit permission/session, preview, no background capture and bounded retention.
- [ ] **AND-065 — Add network/connectivity capability.** User-visible connection state and safe remote PC discovery; no unauthenticated LAN control.
- [ ] **AND-066 — Run platform privacy/security review.** Verify permission minimization, exported components, deep links, backup rules, cleartext, logs and data retention.

### Phase 8 — Rust domain-engine integration (AND-067–AND-073)

- [ ] **AND-067 — Audit Rust crate portability.** Identify Android-compatible dependencies, filesystem assumptions, FFI surface and licensing.
- [ ] **AND-068 — Establish Android NDK build matrix.** Build only required ABI(s) first (arm64-v8a); pin NDK/toolchain and reproducible flags.
- [ ] **AND-069 — Define narrow JNI/UniFFI boundary.** Typed requests/results, versioning, thread ownership, error mapping and cancellation; no Harness state machine binding.
- [ ] **AND-070 — Integrate Rust Memory engine.** Preserve Rust as canonical memory domain owner; Kotlin adapter only.
- [ ] **AND-071 — Integrate Rust Emotion engine.** Preserve character isolation and typed state; no Kotlin duplicate emotion authority.
- [ ] **AND-072 — Integrate Rust Voice runtime only if compatible.** Keep Android audio device lifecycle native; no duplicate PCM/hardware ownership.
- [ ] **AND-073 — Verify native crash/resource behavior.** ABI loading, lifecycle, memory pressure, threading, cancellation and graceful fallback.

### Phase 9 — Quality, release and maintenance (AND-074–AND-084)

- [ ] **AND-074 — Add unit/contract test coverage.** Domain/application, repositories, API contracts, route selection and character isolation.
- [ ] **AND-075 — Add local integration tests.** Fake Core/provider endpoints, SQLite migrations, session rotation and offline reconciliation.
- [ ] **AND-076 — Add Android lifecycle tests.** Rotation, process death, background/foreground, permission revoke and service teardown.
- [ ] **AND-077 — Add security/adversarial tests.** Prompt injection via skills/notifications/files, credential leakage, path/URI abuse and approval replay.
- [ ] **AND-078 — Add performance budgets.** Cold start, chat first-token/response latency, Shenava latency, memory, battery and APK size.
- [ ] **AND-079 — Add accessibility and UX acceptance.** TalkBack, touch targets, font scaling, Persian RTL, keyboard, error and empty states.
- [ ] **AND-080 — Add release signing and secret hygiene.** No signing keys in repo; document local signing and artifact provenance.
- [ ] **AND-081 — Define staged rollout and rollback.** Version compatibility, API minimums, migration rollback and safe disable switches.
- [ ] **AND-082 — Verify production Core readiness.** PostgreSQL, HTTPS, secrets, backups, monitoring, abuse/rate limits, migrations and incident recovery.
- [ ] **AND-083 — Complete feature parity matrix.** Record Android status against Windows for chat, characters, routes, memory, voice, skills, tools, screen context and settings.
- [ ] **AND-084 — Owner acceptance and Android architecture freeze.** Confirm first release criteria, privacy, device behavior, rollback and no duplicate orchestration.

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

Every claim/completion must record:

**Agent/status/exact paths; current owner and overlap; implementation and public contract; data migration/compatibility; failure behavior and rollback; tests authored; tests actually run; Android emulator/device acceptance; owner acceptance; next AND ID.**

Do not claim completion based on file creation or a test file alone. Static source review, Kotlin compile, unit tests, APK build, install, emulator runtime, real-device hardware, production backend and owner acceptance are separate evidence classes.

## 11. Definition of Android complete

Android is complete when it provides the accepted native experience for Kira/Ren/Mika, uses the canonical shared product contracts and Harness when connected, remains predictably useful in its explicitly limited device mode, protects account/character/device boundaries, uses Android-native permissions and lifecycle correctly, and does not introduce a competing Harness, policy engine, model loop or semantic-memory/emotion owner. All migrations are reversible, user data is preserved, release evidence is reproducible, and the owner has accepted the target device behavior.

**Initial disposition:** This tracker is newly created. No Android implementation task is marked complete by virtue of legacy branch code alone. AND-000 is the next task. No build, test, CI workflow, APK install or device acceptance is claimed by this document.
