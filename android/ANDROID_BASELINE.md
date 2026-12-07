# Android architecture and first-slice baseline

**Decision date:** 2026-12-04  
**Active implementation branch:** `feature/android-harness`  
**Desktop architecture baseline:** `new-main` commit `61b1a4205ebd03b2e003948592a4274bf82aadc2`  
**Legacy Android reference:** `feature/android-ai-assistant` commit `28bf4fa19bf45436578132acb05faa24471b2620`  
**Related audits:** [Legacy Android audit](LEGACY_AUDIT.md), [Core backend audit](CORE_BACKEND_AUDIT.md), [Core contract audit](CORE_CONTRACT_AUDIT.md)

This document freezes the Android first-slice architecture and toolchain choices. It is a design/build baseline, not evidence that Gradle has synced, the app has compiled, or a device has accepted the result.

## 1. Architecture decisions

### Product topology

Kira remains one product with two native clients:
- Windows remains the desktop client and keeps the Python Harness, Model Gateway and desktop UI ownership defined by the canonical desktop architecture.
- Android is a native Kotlin/Jetpack Compose client with Android-specific lifecycle, permission, storage, audio and UI adapters.
- Rust continues to own shared domain engines (Memory, Emotion, Voice and Supervisor) according to the desktop architecture. Android consumes them through narrow native interfaces only in the later Rust integration phase.
- Kira Core is the shared-account/API boundary. Server and OpenAPI source are integrated on the active branch, but the service is not deployed publicly and no production URL or operational evidence exists. Connected mode requires an explicitly configured live deployment; source integration is not full Harness parity.

### One orchestration authority

Android must not become a second full Harness. The client uses one bounded application flow in Device mode and the canonical Core/Harness endpoint in Connected mode. A turn is sent through exactly one mode/route. Do not duplicate the desktop model loop, ToolRegistry, approval authority, RunStore, Supervisor or semantic Memory/Emotion ownership in Kotlin.

### Native modular monolith

Keep one Android application module and one design-system module initially:
- `:app`: application composition root, domain, application use cases, local/remote data adapters, Android platform adapters and Compose UI.
- `:core:designsystem`: Material 3 theme, semantic tokens and reusable presentation components.

Do not split domain/data/feature packages into Gradle modules until build ownership, independent delivery or dependency isolation provides a measured reason.

Package boundaries inside `:app`:
- `domain/model`: immutable domain values and explicit IDs.
- `domain/repository`: platform-independent repository/gateway ports.
- `domain/policy`: pure deterministic eligibility and capability constraints.
- `application`: use cases, one context composer per execution path, turn coordination, route selection, sync and recovery policy.
- `data/local`: SQLite/Room, migrations, caches and Keystore-backed secret adapters.
- `data/remote`: Core API, provider transports and discovery.
- `platform/audio`, `platform/speech`, `platform/permissions`, `platform/background`, `platform/screen`: Android OS adapters with explicit lifecycle/permission boundaries.
- `ui`: Compose navigation, screens and presentation state.
- `app`: the only process-level dependency composition root.

Compose does not own networking, SQL, provider routing, credentials, model execution or permission policy. Android OS permission is necessary but not sufficient business authorization.

### Data and identity boundaries

All durable user/character data must carry explicit scope:
- `account_id` for shared account-owned records.
- `character_id` for Kira/Ren/Mika-specific profile, conversation and memory.
- `conversation_id` and `session_id` for transcript/context scope.
- `device_id` for local device preferences, local endpoints and permission grants.
- `run_id` only when the canonical connected Harness exposes a Run.

No selected-tab global or implicit active-character singleton may be used as the persistence/security boundary. Device-only records never silently become account-shared data.

### Operating modes

**Device mode (first vertical slice):**
- Works without the PC or deployed Core.
- Uses local persistence and device-configured cloud routes.
- The first chat slice uses only explicitly verified free provider/model routes; no hidden paid fallback.
- Local endpoints and credentials remain device-scoped.
- Device mode does not imply an offline LLM. Cloud routes still require internet; a local model runtime is a later capability.

**Connected mode (later phase):**
- Uses explicit account/session authentication and the deployed Core URL.
- Shared account/profile/history/memory and cloud routing are synchronized through the canonical API.
- Transitional Core chat must be labelled as transitional until it uses the canonical Harness lifecycle.
- No duplicate local+Core send, shadow execution or silent cost/privacy-changing fallback.

## 2. Frozen toolchain baseline

| Component | Selected baseline | Reason / constraint |
|---|---:|---|
| JDK | 17 | Required by the selected Android Gradle Plugin line |
| Android Gradle Plugin | 9.4.0 | Within Kotlin 2.5.0's fully supported AGP range and supports compile API 37 |
| Gradle Wrapper | 9.8.1 | Within Kotlin 2.5.0's fully supported Gradle range and above AGP 9.4's Gradle 9.6 minimum |
| Kotlin Compose compiler plugin | 2.5.0 | Fully supported with Gradle 8.14–9.8.1 and AGP 8.8.2–9.4.1 |
| Compose BOM | 2026.09.00 | Stable BOM snapshot; keeps Compose artifacts aligned |
| compileSdk | 37 | Supported by AGP 9.4.0 |
| targetSdk | 36 | Current app target baseline; re-evaluate against Play policy before release |
| minSdk | 26 | Android 8.0 baseline inherited from legacy app |
| Build Tools | AGP-managed 36.0.0 | AGP 9.4 default; do not add an independent pin |
| Android NDK | 29.0.14206865 | Required by the current Gradle preBuild Rust JNI task and 16 KB-alignment target; do not replace with the AGP default without revalidating native outputs |
| Rust toolchain | 1.100.1 | Pinned by rust/rust-toolchain.toml for the Android aggregation crate |
| cargo-ndk | 4.1.2 | Exact version checked by the Gradle native-build preflight |
| Primary production ABI | arm64-v8a | Initial physical-device target; x86_64 remains opt-in |
| Emulator ABI | x86_64 | Development/emulator coverage where supported by native dependencies |

The legacy build used AGP 9.3.1 / Gradle 9.7.0 / Kotlin Compose plugin 2.4.21 / compileSdk 37. The current baseline selects AGP 9.4.0, Gradle 9.8.1 and Kotlin Compose plugin 2.5.0 so both Gradle and AGP are inside Kotlin's published fully supported ranges; AGP 9.4.0 also supports compile API 37. The wrapper distribution and JAR checksums are pinned. This is a compatibility reconciliation, not evidence that the project has synced or built: the selected combination still requires the local Phase 1 build gate.

### Direct dependency and license inventory

| Dependency | Legacy pinned version | License observed / expected | Phase |
|---|---:|---|---|
| Android Gradle Plugin | 9.3.1 in legacy; baseline 9.4.0 | Apache-2.0 | Foundation |
| Gradle distribution/wrapper | 9.7.0 in legacy; baseline 9.8.1 | Apache-2.0 | Foundation |
| Kotlin Compose plugin | 2.5.0 | Apache-2.0 | Foundation |
| AndroidX Core KTX | 1.19.1 | Apache-2.0 | Foundation |
| AndroidX Activity Compose | 1.13.0 | Apache-2.0 | Foundation |
| Jetpack Compose BOM / Material 3 | 2026.09.00 | Apache-2.0 | Foundation |
| OkHttp | 4.12.0 | Apache-2.0 | Remote transport phase |
| sherpa-onnx | v2.0.3 | Apache-2.0 for runtime; each downloaded model has its own license/provenance requirement | Voice phase |
| JUnit | 4.13.2 | EPL-1.0 | Phase-end JVM tests |

License review is limited to direct dependencies and upstream project metadata. Transitive dependency licenses, actual resolved artifact versions, native AAR contents and model-specific licenses must be generated/reviewed after dependency resolution. Do not ship a model merely because the runtime is Apache-2.0.

### Repository policy

- Plugin repositories: Google, Maven Central and Gradle Plugin Portal.
- Dependency repositories: Google and Maven Central.
- Do not retain JitPack by default. Add it only if a later dependency cannot be consumed from a trusted official Maven/GitHub release artifact, with a recorded reason and checksum/provenance review.
- Pin all plugin and direct dependency versions. Do not use dynamic versions or snapshots in release builds.
- Before release, add Gradle dependency verification/checksums and a generated third-party license inventory.
- No signing keys, API keys, `local.properties`, or generated build outputs in Git.

## 3. First-slice acceptance matrix

| Dimension | Minimum acceptance |
|---|---|
| Application | Native APK installs and launches; no desktop/Python runtime dependency |
| Android versions | Emulator/API 26 compatibility check and current API 36 emulator check |
| Physical device | At least one owner-selected arm64 Android 13+ device |
| Characters | Kira, Ren and Mika selectable; profile/conversation/context isolation demonstrated |
| Chat | Ordinary Persian/English text turn through one verified free provider/model route |
| Routing | Provider/model/route visible; no paid fallback without explicit user choice |
| Persistence | Local conversation survives app restart and character switch |
| Failure behavior | Offline/Core-unavailable, unauthorized, provider error, rate limit, timeout and cancellation are distinguishable |
| Security | No credentials in logs; no broad permission request in the first slice; cleartext disabled |
| Lifecycle | No network/database work on the main thread; process recreation restores safe UI state without duplicate send |
| Build | Reproducible local debug APK command and recorded artifact identity |

The first vertical slice does **not** wait for Core deployment, full Harness, shared Skills, MediaProjection, camera, background autonomy, local LLM runtime or Rust JNI. Persian speech is a later voice phase and remains a first-release acceptance item before voice is advertised as release-ready.

### Device/ABI scope

- Minimum API: 26.
- Main emulator acceptance: API 36.
- Minimum-API compatibility: API 26 emulator or equivalent device evidence.
- Physical acceptance: one owner-selected arm64 Android 13+ device.
- Build/test ABI: x86_64 emulator when supported; production ABI initially arm64-v8a.
- Add 32-bit or additional ABIs only after checking native dependency support and actual device demand.

## 4. Build commands

From the `android/` directory:

Linux/macOS:
```bash
./gradlew --no-daemon :app:assembleDebug
```

Windows:
```powershell
.\gradlew.bat --no-daemon :app:assembleDebug
```

Expected artifact:
`app/build/outputs/apk/debug/app-debug.apk`

This command is the selected local build entry point, not a claim that it has run successfully. Phase 1 exit gate records Gradle sync, Kotlin compile, APK build, emulator install/launch and owner-device acceptance separately.

## 5. Architecture and toolchain references

- [Canonical Kira Harness architecture](../docs/KIRA_HARNESS_ARCHITECTURE_FA.md)
- [Canonical desktop implementation tracker](../rust/PROJECT_TRACKER.md)
- [Android Gradle Plugin 9.4.0 compatibility and API 37 support](https://developer.android.com/build/releases/agp-9-4-0-release-notes)
- [AGP / Gradle compatibility matrix](https://developer.android.com/build/releases/about-agp)
- [Gradle 9.8.1 release notes](https://docs.gradle.org/9.8.1/release-notes.html) — distribution SHA-256: `dce76f55f8e251a3a1f130eb120f30b3d271de2b76c9b0729d316b5a1b6dc01f`; wrapper JAR SHA-256: `3b8a25775a69158b5ad2b1d17a80a88dc7b40a352a73eb27d06c612a7ce68e98`
- [Kotlin 2.5.0 release notes](https://kotlinlang.org/docs/whatsnew25.html) · [Compose plugin 2.5.0](https://plugins.gradle.org/plugin/org.jetbrains.kotlin.plugin.compose/2.5.0)
- [Compose BOM guidance](https://developer.android.com/develop/ui/compose/bom)
- [OkHttp 4.12.0 Maven license metadata](https://central.sonatype.com/artifact/com.squareup.okhttp3/okhttp/4.12.0/bundle)
- [sherpa-onnx project license](https://github.com/k2-fsa/sherpa-onnx/blob/master/LICENSE)
- [JUnit 4 license](https://junit.org/junit4/license.html)

## 6. AND-003 disposition

**Result:** first-slice architecture, ownership boundaries, toolchain pins, direct dependency/license inventory, device/ABI matrix and local build entry point frozen.  
**Source changes:** none; this is the architecture baseline task.  
**Verification:** upstream compatibility/license metadata reviewed; no Gradle sync, build, tests, APK install or device test was run.  
**Open gate:** Phase 1 must prove the selected toolchain locally. Dependency resolution must produce the complete transitive license report before release.  
**Next task:** AND-004 — native app foundation and Compose shell.
