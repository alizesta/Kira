# Android release, provenance and rollback procedure (AND-039)

Status: implementation baseline prepared; release/device verification remains a phase gate. This document does not certify an APK as built or signed.

## Version and compatibility

- Set -Pkira.versionCode=N to a positive integer strictly greater than every previously published build.
- Set -Pkira.versionName=X.Y.Z using semantic-version form. Defaults exist only for development builds.
- Record the source commit and release version together. Never reuse a published version code.
- The app targets Android API 36 (minimum API 26); the Rust JNI contract is version 1 and the local database is schema version 8. Downgrades are deliberately rejected. Do not install an older APK over a database already migrated by a newer build unless compatibility has been explicitly proven.
- Treat migrations as forward-only, additive/expand-contract changes. Validate upgrades from every supported schema before rollout. A failed migration is a stop-release event; ship a forward fix rather than deleting or resetting user data.
- The JSON portability archive is not a complete device backup: it carries supported conversations/messages and long-term memory, not provider credentials, Core tokens, preferences, device identity or native Rust databases. Tell users this before relying on it for recovery.

## Signing and secret hygiene

Release signing reads only these environment variables:

- KIRA_ANDROID_KEYSTORE_PATH
- KIRA_ANDROID_KEYSTORE_PASSWORD
- KIRA_ANDROID_KEY_ALIAS
- KIRA_ANDROID_KEY_PASSWORD

The Gradle release pre-build gate fails if any value is missing, the keystore does not exist, or its canonical path is inside the repository. Use an absolute keystore path outside the checkout. Never place signing material in source control, local.properties, Gradle properties, command-line arguments, build logs or release metadata. Store the keystore in a protected location with an offline backup and controlled access. Keep the same signing identity for all updates. If Play App Signing is used, distinguish the upload key from the Play-held app-signing key and record both certificate fingerprints.

## Reproducible build inputs

The project pins Gradle 9.9.3 and its distribution SHA-256, Android Gradle Plugin 9.5.0, Kotlin Compose plugin 2.5.0, Android NDK 29.0.14206865, cargo-ndk 4.1.2, Rust 1.100.1, the Android ABI/API floor and the Rust lockfile. Build from a clean checkout at the recorded commit with the pinned JDK 17 and SDK Platform 37. Do not update toolchain versions as part of an emergency release.

The Gradle wrapper JAR/scripts were carried forward from the legacy project. Before the first production release, regenerate them with the pinned Gradle distribution and verify the wrapper artifacts against the official distribution. The wrapper distribution checksum alone does not attest the wrapper JAR.

## Build and provenance

On Windows PowerShell, set the four signing environment variables in the shell's secure environment, then run:

    .\gradlew.bat --no-daemon -Pkira.versionCode=2 -Pkira.versionName=0.2.0 -Pkira.feature.screenContext=true -Pkira.feature.notificationBridge=true :app:assembleReleaseWithProvenance

On macOS/Linux, use ./gradlew with the same Gradle properties.

The task produces:

- Signed APK: app/build/outputs/apk/release/app-release.apk
- Provenance: app/build/outputs/release/release-provenance.properties

The provenance record contains the full source commit, version, APK SHA-256, Gradle/AGP/Kotlin/NDK versions, Cargo.lock and wrapper-properties hashes, and feature-switch values. Also record the signing certificate fingerprint using Android SDK apksigner verify --verbose --print-certs; independently verify the APK digest with Get-FileHash -Algorithm SHA256 on Windows or sha256sum elsewhere. Archive the APK, provenance file, signer fingerprint, dependency reports and release notes together. Do not edit the APK after signing.

## Emergency feature disable switches

Build-time flags are available for the two opt-in sensitive adapters:

- -Pkira.feature.screenContext=false disables screen-context UI and rejects new capture sessions; the service also refuses a start request.
- -Pkira.feature.notificationBridge=false disables notification content processing and hides its settings.

Both default to true to preserve current behavior; the user's separate runtime consent and Android system permission are still required. A disabled flag must not be treated as a substitute for revoking Android-managed permissions. There is no remote kill switch: an already-installed build cannot be remotely changed by these Gradle flags. An emergency disable requires a newly signed, higher-versionCode release.

## Staged rollout and stop criteria

1. Internal install/upgrade on the supported API/device matrix.
2. Closed test cohort; verify install, launch, login, local data migration, provider call, voice and opt-in permission flows.
3. Roll out progressively (for example 5%, 20%, 50%, then 100%), holding at each stage long enough to inspect crash/ANR, launch, authentication, provider and migration signals.
4. Pause immediately for data loss, migration failure, unexpected permission use, signing/update failure, native crash, material crash/ANR regression or credential exposure. Record build/version, affected cohort, timestamps and evidence.

## Rollback and recovery

- First pause/stop the staged rollout and preserve logs, APK, provenance and database/migration evidence.
- If the database schema is unchanged and the previous code is compatible, rebuild the last known-good source with a new, higher versionCode and the same signing identity; do not publish a lower versionCode as an update.
- If the installed database has advanced beyond the previous app's supported schema, do not downgrade the app against that database. The app rejects database downgrade intentionally. Prefer a forward-fix release. Do not clear app data or uninstall as a rollback workaround.
- Before a planned upgrade, users may export the supported content archive, understanding its limited scope above. A full Android app-data backup/restore workflow is not currently provided.
- Record whether rollback was a code rollback, a feature-disable rebuild or a forward fix. Never claim rollback safety without testing the exact old/new APK and database pair.

## Release evidence record

For each release, retain: source commit; clean-tree status; toolchain versions; Gradle/Rust dependency reports; wrapper verification; versionCode/versionName; feature flags; APK SHA-256; signer certificate SHA-256; migration fixture results; install/upgrade/rollback device matrix; crash/ANR and permission checks; rollout stage and owner acceptance.

No GitHub Actions are required or authorized by this task.
