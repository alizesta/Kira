# Building Kira Android

## Toolchain

- JDK 17
- Android SDK Platform 37
- Android Gradle Plugin 9.5.0
- Gradle Wrapper 9.9.3
- Kotlin Compose plugin 2.4.21
- Jetpack Compose BOM 2026.09.00
- Minimum Android API: 26
- Target Android API: 36

## Build

From this directory:

```bash
./gradlew --no-daemon :app:assembleDebug
```

On Windows:

```powershell
.\gradlew.bat --no-daemon :app:assembleDebug
```

The debug APK is written to `app/build/outputs/apk/debug/app-debug.apk`.

The wrapper distribution checksum is pinned in `gradle/wrapper/gradle-wrapper.properties`. The bootstrap wrapper JAR/scripts are carried forward from the audited legacy project; after the first successful Gradle invocation, regenerate them with Gradle 9.9.3 and commit the regenerated wrapper artifacts.

Do not commit `local.properties`, signing keys, API credentials or generated build output. The current app contains the native shell and composition root; persistence, character profiles, provider routing and chat are added by their ordered implementation tasks.

A successful build does not establish emulator/device acceptance. Record Gradle sync, Kotlin compilation, APK build, install/launch and real-device checks separately at the Phase 1 exit gate.
