# Android Rust build baseline (AND-034)

## Pinned build matrix

| Component | Pinned value |
|---|---|
| Rust toolchain | 1.100.1 (\`rust/rust-toolchain.toml\`) |
| Android NDK | 29.0.14206865 (\`android/app/build.gradle.kts\`) |
| cargo-ndk | 4.1.2 (Gradle preflight rejects other versions) |
| Production/local Rust target | \`aarch64-linux-android\` |
| Production/local Android ABI | \`arm64-v8a\` |
| Optional CI emulator Rust target | \`x86_64-linux-android\` |
| Optional CI emulator ABI | \`x86_64\` |
| NDK API floor | 26 (matches Android \`minSdk\`) |
| Native artifact | \`libkira_android_native.so\` |

NDK r29 is used because it supports the current Android toolchain and emits 16 KB-aligned ELF segments by default. Local/production builds remain arm64-only. CI may set \`-Pkira.android.includeX86_64=true\` to produce an additional x86_64 library for an Android x86_64 emulator smoke test; this does not change the default shipping ABI.

## Android aggregation crate

\`kira_android_native\` is the only Rust package wired into the Android Gradle build. It aggregates:

- \`kira-core\` with its SQLite feature
- \`kira-emotional-engine\`
- \`kira-memory-engine\`
- \`kira-voice-text\`
- \`kira-voice-asr-protocol\`

The wrapper has no Python runtime dependency. PyO3 is optional in the emotion, memory and voice-text crates; all Python adapter modules and PyO3 attributes are gated behind \`python-extension\`. Android builds use the default feature set and do not compile/link Python.

The native library exports a stable ABI-version symbol, the AND-035 JNI session lifecycle and the AND-036 Memory/Emotion/Voice operations. The Kotlin facade checks ABI version, calls JNI only on \`Dispatchers.IO\`, and exposes typed version-1 request/response DTOs. Rust owns opaque character-scoped handles, bounds request JSON to 128 KiB and emotion events to 64 KiB, serializes each session's operations, supports session cancellation between operations and deterministic handle destruction, maps stable error codes, and catches panics at JNI boundaries. \`JNIEnv\` and local references are never retained or passed between threads. Memory uses the existing per-character SQLite store under the app-private files directory; notes are explicit user-authored writes with request-key idempotency, and retrieval is bounded to six results. Emotion events are validated against the session character, applied to a cloned registry and committed with the existing aggregate checkpoint before in-memory state is replaced. Voice prosody is bounded to two emotion labels; TTS normalization is text-only; PCM validation accepts only the Shenava sample-rate/size/finite-value contract. Android Kotlin remains the microphone capture and TTS playback owner; Rust does not open audio devices or spawn desktop hosts.

## Portability and dependency boundary

- The Android closure uses pure Rust domain logic, Serde/JSON, regex/text normalization and bundled SQLite through \`rusqlite\`/\`libsqlite3-sys\`.
- SQLite is built from bundled C sources with the pinned NDK toolchain; no system SQLite library or desktop installation is assumed.
- The Kotlin facade derives the storage root from canonical Android app-private \`Context.filesDir\` and passes that path through JNI. Rust must not reuse Windows drive paths, user profile directories, environment-variable discovery or desktop application-data paths.
- The shared SQLite helpers use ordinary file handles, transactions, integrity checks and online backup APIs. Runtime validation on Android storage, WAL and backup behavior remains an acceptance gate.
- \`kira_voice_runtime\` (CPAL device ownership), live-audio bridge (CPAL/Tokio/WebSocket), desktop ASR/TTS host executables and \`kse-supervisor\` are intentionally excluded. Android Kotlin owns microphone/speaker lifecycle and the existing Android Shenava integration; a desktop process supervisor is not an Android capability.
- \`kira_voice_text\` and \`kira_voice_asr_protocol\` are included because they have no desktop device/process ownership. The Android bridge uses pure TTS text/prosody helpers and validates bounded 16 kHz PCM buffers. \`AndroidTextToSpeechPlayer\` normalizes text through Rust on an IO dispatcher before Android system playback; the Rust library does not open audio devices, run the desktop ASR host or spawn a host process.
- First-party crates declare \`LicenseRef-Proprietary\`. The Android aggregation crate directly uses JNI 0.21.1 and serde_json 1.0.154, both already present in the workspace lockfile; no new transitive package was introduced for the bridge. The resolved transitive license inventory still needs a release-time \`cargo-deny\`/metadata audit; no license approval is inferred from a Cargo manifest alone.
- NDK r29 produces 16 KB-aligned native libraries by default. The existing Sherpa ONNX AAR also contributes prebuilt native libraries and must be independently checked for 16 KB ELF alignment before release.

## Build invocation

Install the pinned tools once:

\`\`\`powershell
rustup toolchain install 1.100.1 --component rustfmt --component clippy --target aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
\`\`\`

Then build from Android Studio/Gradle or from the repository root:

\`\`\`powershell
cd android
.\\gradlew.bat :app:preBuild
\`\`\`

The Gradle task resolves the SDK from \`ANDROID_SDK_ROOT\`, \`ANDROID_HOME\` or \`android/local.properties\`, verifies the exact NDK/cargo-ndk versions and runs a locked release build for the configured ABIs. By default, only \`arm64-v8a\` is packaged. CI adds \`x86_64-linux-android\` and passes \`-Pkira.android.includeX86_64=true\` to build both \`arm64-v8a\` and \`x86_64\` so the APK can be installed and launched on the x86_64 emulator.

Equivalent direct command from \`rust/\` for the default production/local ABI:

\`\`\`powershell
cargo ndk -t arm64-v8a --platform 26 -o ../android/app/build/generated/jniLibs/rust build --manifest-path Cargo.toml --package kira-android-native --release --locked
\`\`\`

## Verification boundary

GitHub Actions builds the pinned native library, runs Android unit tests, packages the debug APK and launches it on an API 36 x86_64 emulator. This CI smoke test does not replace physical-device acceptance, Persian voice quality/resource baselines, device permission flows or production Core/desktop pairing validation. ELF alignment, cargo-deny license scan and owner-device tests remain release gates.
