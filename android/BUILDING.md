# Building Kira Android

## Toolchain

- JDK 17
- Android SDK Platform 37
- Android Build Tools 36.0.0 (AGP-managed)
- Android Gradle Plugin 9.4.0
- Gradle Wrapper 9.8.1
- Kotlin Compose plugin 2.5.0
- Jetpack Compose BOM 2026.09.00
- Android NDK 29.0.14206865
- Rust toolchain 1.100.1
- cargo-ndk 4.1.2
- Minimum Android API: 26
- Target Android API: 36
- Default native ABI: arm64-v8a

The Android app currently builds and packages `kira_android_native` as part of Gradle `preBuild`. The NDK pin is therefore an active build requirement, not an optional future dependency. It is aligned with the Rust toolchain and the 16 KB native-library alignment target. The x86_64 Rust ABI is opt-in via `-Pkira.android.includeX86_64=true`.

Install the Android SDK packages with the preview channel that publishes API 37 as `android-37.0`:

```bash
sdkmanager --channel=3 --install "platforms;android-37.0" "build-tools;36.0.0" "ndk;29.0.14206865" "platform-tools"
```

AGP 9.4 resolves `compileSdk = 37` from `platforms/android-37`. When the SDK manager installs the package as `android-37.0`, create the compatibility alias once:

Linux/macOS:
```bash
ln -s android-37.0 "$ANDROID_SDK_ROOT/platforms/android-37"
```

Windows PowerShell (uses a directory junction):
```powershell
cmd /c mklink /J "$env:ANDROID_SDK_ROOT\platforms\android-37" "$env:ANDROID_SDK_ROOT\platforms\android-37.0"
```

Install the pinned Rust tools:

```powershell
rustup toolchain install 1.100.1 --component rustfmt --component clippy --target aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
```

Set `ANDROID_SDK_ROOT` (or `ANDROID_HOME`) or configure `android/local.properties` with `sdk.dir`. Do not commit `local.properties`, signing keys, API credentials or generated build output.

## Repeatable verification gate

From this directory, the same cross-platform script is used by developers and the Android GitHub Actions workflow:

Linux/macOS:
```bash
python3 scripts/verify_android.py
```

Windows PowerShell:
```powershell
py scripts\verify_android.py
```

For an APK that also targets the x86_64 emulator:
```bash
python3 scripts/verify_android.py --include-x86_64
```

The script verifies the pinned JDK/Rust/cargo-ndk/SDK/NDK versions, runs host Rust tests for the Android dependency closure (`kira-core`, `kira-emotional-engine`, `kira-memory-engine`, `kira-voice-text`, `kira-voice-asr-protocol`, `kira-android-native`), performs NDK-backed `cargo check` for the requested Android ABI(s), then runs ` :app:testDebugUnitTest` and `:app:assembleDebug` through the pinned Gradle wrapper. It exits non-zero at the first failed command and prints the generated APK path only after verifying that the file exists and is non-empty.

The debug APK is written to `app/build/outputs/apk/debug/app-debug.apk`. Gradle `preBuild` also performs the locked Rust JNI release build and packages `libkira_android_native.so` for the selected ABI(s).

For a one-off Gradle-only APK build, the wrapper commands remain available:
```bash
./gradlew --no-daemon :app:assembleDebug
```
```powershell
.\gradlew.bat --no-daemon :app:assembleDebug
```

The Gradle distribution checksum is pinned in `gradle/wrapper/gradle-wrapper.properties` (SHA-256: `dce76f55f8e251a3a1f130eb120f30b3d271de2b76c9b0729d316b5a1b6dc01f`). The wrapper JAR is the official Gradle 9.8.1 bootstrap artifact (SHA-256: `3b8a25775a69158b5ad2b1d17a80a88dc7b40a352a73eb27d06c612a7ce68e98`); the POSIX and Windows wrapper scripts match the official Gradle 9.8.1 sources.

The automated gate runs JVM and Rust tests, Android target checks and APK packaging. It does not replace API 26/current-emulator installation, owner-device voice/permission checks or production backend acceptance.

## Release build

Production signing is intentionally separate from debug signing. Configure the four environment variables documented in [RELEASE_AND_ROLLBACK.md](RELEASE_AND_ROLLBACK.md); the release pre-build task rejects missing signing values and keystores stored inside the repository. Set a new positive version code and semantic version name with Gradle properties.

Use `assembleReleaseWithProvenance` to build the signed APK and a SHA-256 provenance record. The release variant enables R8 shrinking and retains JNI entrypoints through `app/proguard-rules.pro`. See [RELEASE_AND_ROLLBACK.md](RELEASE_AND_ROLLBACK.md) for certificate verification, staged rollout, feature-disable switches and migration-safe rollback.

No release build, signing operation, Gradle sync, dependency resolution, APK install or device acceptance is claimed by this document.
