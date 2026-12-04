# Legacy Android implementation audit

**Audit date:** 2026-12-04  
**Reference branch:** `feature/android-ai-assistant`  
**Reference commit:** `28bf4fa19bf45436578132acb05faa24471b2620`  
**Android subtree:** `85906c7ff656207ccb9da0d8de6452cf6d95ed36`  
**Target branch:** `feature/android-harness`  
**Target baseline:** `new-main` / `61b1a4205ebd03b2e003948592a4274bf82aadc2`

This is a source-level reuse audit, not a claim that the legacy application builds, runs, is secure for release, or is compatible with the current desktop branch. No legacy source was copied as part of AND-001.

## 1. Inventory

The legacy `android/` subtree contains 93 files:
- 64 files under `app/src/main` (application Kotlin/resources/manifest).
- 13 JVM unit-test files under `app/src/test`.
- 4 files in `:core:designsystem` (module build file, manifest, theme and reusable components).
- 12 root build, wrapper, ignore and documentation files.

Gradle project:
- `:app` — single native application module.
- `:core:designsystem` — shared Material 3 theme/components module.
- Kotlin/Compose, Android Gradle Plugin, Gradle wrapper, JDK 17 source/target, minSdk 26, compileSdk 37 and targetSdk 36.
- Wrapper distribution: Gradle 9.7.0.
- Root plugin declarations: AGP 9.3.1 and Kotlin Compose plugin 2.4.21.
- App dependencies include AndroidX Core/Activity Compose, Compose BOM 2026.09.00, OkHttp 4.12.0, sherpa-onnx v2.0.2 and JUnit 4.13.2.
- `settings.gradle.kts` includes Google, Maven Central, Gradle Plugin Portal and JitPack repositories.

The README's stated AGP version (9.5.x) does not match the checked-in root plugin declaration (9.3.1); the checked-in build files are the source of truth pending build verification.

## 2. Reuse classification

| Area / legacy paths | Decision | Rationale and required adaptation |
|---|---|---|
| `:core:designsystem`, `DESIGN_SYSTEM.md` | **KEEP** | Native Material 3 theme, semantic palette, components and Android interaction conventions are reusable. Recheck accessibility/RTL and API compatibility during integration. |
| `KiraMobileApplication.kt`, `application/KiraContainer.kt` | **KEEP / ADAPT** | Good single process-scoped composition root and lazy dependency wiring. Adapt constructor contracts as domain IDs, mode selection and gateway ports are introduced. |
| `MainActivity.kt` | **KEEP / ADAPT** | Thin Activity with background startup and inbound overlay intents. Preserve lifecycle boundary; revalidate executor shutdown/recreation behavior. |
| `KiraApplicationRoot.kt` and screen/navigation composition | **ADAPT** | Contains broad app navigation, settings and feature wiring in a large Compose root. Retain working UI and navigation policy, but split presentation state/feature navigation where required; no business orchestration in composables. |
| Domain models and repository ports | **KEEP / ADAPT** | Existing chat/provider/voice/search/image/skill contracts are useful. Add explicit account, character, conversation, session and device identity; replace stringly-typed or incomplete contracts where needed. |
| Chat interactor/context builder | **ADAPT** | Useful isolated application layer, bounded connector rounds and context assembly. Current path is synchronous; route selection is free-model-specific; no durable request id/cancellation/streaming contract. Persona prompt currently starts with a Kira identity even for Ren/Mika. |
| Local chat/provider/assistant repositories | **KEEP / ADAPT** | Narrow adapters around the local store. Preserve repository ports and add scoped IDs/revision semantics instead of letting UI access storage directly. |
| `SqliteKiraStore.kt` | **ADAPT** | Existing SQLiteOpenHelper schema v4, migrations, character-keyed messages/memories, skill assignments, provider models and encrypted attachments are valuable. Audit transactionality, migration coverage, account/device scoping, key-loss behavior and data export before production use. |
| Android Keystore key vaults/session store | **KEEP / ADAPT** | AES-GCM with Android Keystore is the right platform boundary. Review corruption/key-invalidation handling, token lifecycle and whether failures are surfaced rather than silently treated as empty credentials. |
| Provider discovery/application service/free-route policy | **KEEP / ADAPT** | Reuse provider detection, catalog discovery, free-model filtering and priority ordering. Consolidate behind one ModelGateway contract and review provider catalog freshness/price verification. |
| `HttpChatCompletionGateway.kt` and provider transports | **ADAPT** | Existing OpenAI-compatible/Gemini adapters are a useful starting point. Move to a cancellable, bounded transport contract; preserve response caps and typed errors; review redirect, URL and retry behavior. |
| `KiraCoreClient.kt` and Core session adapter | **KEEP / ADAPT** | Existing auth/account/profile/settings/conversation/chat/memory/device/snapshot API surface is a useful client reference. Validate every route against actual server/OpenAPI behavior, refresh semantics, idempotency and credential transfer before enabling. |
| Shenava feature/repository and sherpa-onnx | **KEEP / ADAPT** | Offline Persian ASR is a high-value differentiator with explicit model variants and private model storage. Verify model provenance/checksums/license, download safety, audio permission/focus, memory and device performance. |
| Gemini Live voice feature/session | **KEEP / ADAPT** | Existing typed call state and WebSocket/audio implementation are reusable. Audit audio focus, lifecycle races, cancellation, buffer bounds and secret handling before migration. |
| Search, image generation and connector capabilities | **KEEP / ADAPT** | Existing feature boundaries and validation are useful. Keep them as later/optional verticals; enforce one guarded capability path, untrusted-input handling, request limits and explicit approvals. |
| Floating assistant overlay service | **ADAPT / DEFER** | Existing user-enabled overlay can be reused after core chat. Keep optional and separately permission-gated; verify foreground-service type/Android-version restrictions, notification behavior and teardown. |
| Existing 13 unit-test files | **KEEP / ADAPT** | Preserve as test assets and migrate with corresponding implementation. They are not evidence of passing tests until executed against the integrated branch. |
| Gradle wrapper and module structure | **KEEP / ADAPT** | Reuse wrapper/build topology as a baseline. Verify plugin/toolchain compatibility, dependency resolution and licenses before changing versions. |
| `ARCHITECTURE.md`, `README_FA.md` | **ADAPT** | Useful architecture and user-facing documentation, but they describe the legacy standalone/device-first product. Reconcile them with Connected/Device mode, canonical Harness ownership and actual build versions. |
| Legacy CI workflows and release configuration | **DEFER / REWRITE IF NEEDED** | Do not copy workflows into this branch. Actions quota is protected; later create only a minimal owner-approved pipeline after local build/release commands are stable. |
| Legacy API contracts/server code | **REFERENCE ONLY** | Do not copy blindly with the Android app. AND-002/003 must compare them against the current server and canonical shared contracts. |

**DROP:** none at this audit stage. There is insufficient evidence to discard a capability or source area safely. Unneeded legacy workflows are deferred, not imported.

## 3. Verified implementation shape

### Composition and UI
- `KiraMobileApplication` lazily owns one `KiraContainer`.
- `MainActivity` loads the container off the UI thread and forwards overlay intents.
- The root Compose app currently owns tab/settings navigation and feature screen composition.
- The design-system module provides a dark Material 3 theme and reusable buttons/cards/fields/empty states.
- Current primary UI areas include chat, characters, provider routes, memory, Skills, search, image generation, voice and assistant settings.

### Chat and providers
- `ChatInteractor` persists a user message, selects eligible free routes, builds context, executes bounded connector rounds and persists the assistant response.
- Route failover is sequential and ordered by priority.
- Provider transport is synchronous and uses `HttpURLConnection`; the application-facing contract does not currently expose coroutine cancellation or streaming.
- The context builder fetches character-specific memories/skills, but its base instruction identifies the assistant as Kira for every character. Character persona isolation therefore needs explicit correction rather than assuming the current prompt is fully character-native.

### Persistence and security
- Local persistence is a single SQLite database with schema version 4 and explicit migrations through the currently defined versions.
- Messages and memories are keyed by character ID; account/session/device identity is not consistently part of local domain contracts.
- Provider/session keys use Android Keystore-backed AES-GCM. The local provider vault currently converts decryption failures to an empty string; session decryption clears stored session values on failure. These behaviors need deliberate error semantics.
- Attachments are stored app-private and encrypted according to the architecture document.
- The manifest declares Internet, notifications, microphone, overlay and foreground-service permissions; the overlay service is marked `specialUse`. These features require just-in-time permission and target-SDK review.

### Core, voice and tests
- `KiraCoreClient` contains account, character profile, settings, provider credential, conversation/message, memory, device registration and snapshot/import operations. Presence of a client method does not prove server support or deployment readiness.
- Shenava uses sherpa-onnx with model download and on-device transcription.
- Gemini Live has a separate credential store, WebSocket session and Android audio capture/playback path.
- There are 13 JVM unit-test source files covering chat/context, provider routing, navigation, search/image, connectors and voice state/ASR behavior. No test/build was run during this audit.

## 4. Risks to carry into implementation

1. **No source in target branch:** the new branch currently has the tracker only. All app code must be ported deliberately from the legacy branch.
2. **Identity scope:** existing string character IDs are insufficient for account/session/device isolation and future multi-device synchronization.
3. **Character prompt correctness:** the shared prompt must not hard-code Kira identity for Ren/Mika.
4. **Synchronous chat/network APIs:** cancellation, lifecycle-safe work, streaming and idempotency need an explicit contract.
5. **Persistence migration:** preserve the existing SQLite data model where possible, but design a tested migration before adding account/session/device/revision columns.
6. **Credential failure semantics:** key invalidation/corruption must be surfaced safely and must not silently masquerade as an unconfigured provider/session.
7. **Core contract uncertainty:** verify actual backend support and compatibility before wiring Connected mode.
8. **Platform permissions:** overlay, microphone, notifications and foreground services must remain optional and user-visible.
9. **Toolchain documentation drift:** README and Gradle plugin declarations disagree; verify the actual build before normalizing docs or upgrading dependencies.
10. **No verification claim:** source inspection only; no Gradle sync, compilation, tests, APK build, emulator install or Actions run.

## 5. AND-001 disposition

**Result:** source inventory and reuse classification completed at documentation/source-review level.  
**Files changed on target branch:** this audit document and the Android tracker only.  
**Legacy branch:** read-only; unchanged.  
**Tests/build/device acceptance:** not run.  
**Next task:** AND-002 — audit Core backend and deployment gap.
