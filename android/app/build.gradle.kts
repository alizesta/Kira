import java.io.File
import java.net.URL
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val kiraVersionCodeInput = providers.gradleProperty("kira.versionCode").orNull
val kiraVersionNameInput = providers.gradleProperty("kira.versionName").orNull
val kiraVersionCode = if (kiraVersionCodeInput == null) 1 else kiraVersionCodeInput.toIntOrNull()
    ?: throw GradleException("kira.versionCode must be a positive integer.")
val kiraVersionName = kiraVersionNameInput ?: "0.1.0"
if (!Regex("""^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$""").matches(kiraVersionName)) {
    throw GradleException("kira.versionName must use semantic version form, for example 1.2.3.")
}
if (kiraVersionCode <= 0) throw GradleException("kira.versionCode must be positive.")

val screenContextEnabled = providers.gradleProperty("kira.feature.screenContext")
    .orElse("true").get().toBooleanStrictOrNull()
    ?: throw GradleException("kira.feature.screenContext must be true or false.")
val notificationBridgeEnabled = providers.gradleProperty("kira.feature.notificationBridge")
    .orElse("true").get().toBooleanStrictOrNull()
    ?: throw GradleException("kira.feature.notificationBridge must be true or false.")

val includeX86_64ForCi = providers.gradleProperty("kira.android.includeX86_64")
    .orElse("false").get().toBooleanStrictOrNull()
    ?: throw GradleException("kira.android.includeX86_64 must be true or false.")
val rustAndroidAbis = if (includeX86_64ForCi) listOf("arm64-v8a", "x86_64") else listOf("arm64-v8a")

val releaseKeystorePath = providers.environmentVariable("KIRA_ANDROID_KEYSTORE_PATH").orNull
val releaseStorePassword = providers.environmentVariable("KIRA_ANDROID_KEYSTORE_PASSWORD").orNull
val releaseKeyAlias = providers.environmentVariable("KIRA_ANDROID_KEY_ALIAS").orNull
val releaseKeyPassword = providers.environmentVariable("KIRA_ANDROID_KEY_PASSWORD").orNull

android {
    namespace = "ai.kira.mobile"
    compileSdk = 36
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "ai.kira.mobile"
        minSdk = 26
        targetSdk = 36
        versionCode = kiraVersionCode
        versionName = kiraVersionName
        buildConfigField("boolean", "KIRA_ENABLE_SCREEN_CONTEXT", screenContextEnabled.toString())
        buildConfigField("boolean", "KIRA_ENABLE_NOTIFICATION_BRIDGE", notificationBridgeEnabled.toString())
        ndk {
            abiFilters += rustAndroidAbis
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    signingConfigs {
        create("release") {
            storeFile = file(releaseKeystorePath ?: "missing-release-signing-key.jks")
            storePassword = releaseStorePassword.orEmpty()
            keyAlias = releaseKeyAlias.orEmpty()
            keyPassword = releaseKeyPassword.orEmpty()
        }
    }

    buildTypes {
        getByName("release") {
            signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.get().asFile.resolve("generated/jniLibs/rust"))

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}


val rustWorkspaceDir = rootProject.projectDir.parentFile.resolve("rust")
val rustJniLibsDir = layout.buildDirectory.dir("generated/jniLibs/rust")

val buildRustAndroid by tasks.registering(Exec::class) {
    group = "build"
    description = "Build Kira's portable Rust domain engines for Android ABIs: ${rustAndroidAbis.joinToString()}."
    inputs.files(fileTree(rustWorkspaceDir) {
        include("**/*.rs", "**/Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
    })
    outputs.dir(rustJniLibsDir)
    workingDir(rustWorkspaceDir)
    doFirst {
        val localPropertiesFile = rootProject.file("local.properties")
        val localProperties = Properties()
        if (localPropertiesFile.isFile) {
            localPropertiesFile.inputStream().use { localProperties.load(it) }
        }
        val sdkRoot = System.getenv("ANDROID_SDK_ROOT")
            ?: System.getenv("ANDROID_HOME")
            ?: localProperties.getProperty("sdk.dir")
            ?: throw GradleException("Set ANDROID_SDK_ROOT or sdk.dir in android/local.properties.")
        val pinnedNdk = project.file("$sdkRoot/ndk/29.0.14206865")
        if (!pinnedNdk.isDirectory) {
            throw GradleException("Android NDK 29.0.14206865 is required at $pinnedNdk.")
        }
        val cargoNdkProcess = ProcessBuilder("cargo", "ndk", "--version")
            .directory(rustWorkspaceDir)
            .redirectErrorStream(true)
            .start()
        val cargoNdkVersion = cargoNdkProcess.inputStream.bufferedReader().use { it.readText() }
        if (cargoNdkProcess.waitFor() != 0 || !cargoNdkVersion.contains("4.1.2")) {
            throw GradleException("Install the pinned cargo-ndk 4.1.2 tool with: cargo install cargo-ndk --version 4.1.2 --locked")
        }
        environment("ANDROID_NDK_HOME", pinnedNdk.absolutePath)
        environment("ANDROID_NDK_ROOT", pinnedNdk.absolutePath)
        rustJniLibsDir.get().asFile.mkdirs()
    }
    val targetArguments = rustAndroidAbis.flatMap { abi -> listOf("-t", abi) }
    commandLine(
        listOf("cargo", "ndk") + targetArguments + listOf(
            "--platform", "26",
            "-o", rustJniLibsDir.get().asFile.absolutePath,
            "build",
            "--manifest-path", rustWorkspaceDir.resolve("Cargo.toml").absolutePath,
            "--package", "kira-android-native",
            "--release",
            "--locked"
        )
    )
}

tasks.named("preBuild").configure {
    dependsOn(buildRustAndroid)
}

val sherpaOnnxAarFile = layout.buildDirectory.file("generated/dependencies/sherpa-onnx-2.0.3.aar")
val downloadSherpaOnnxAar by tasks.registering {
    group = "dependencies"
    description = "Downloads and verifies the pinned sherpa-onnx Android AAR from its official release."
    outputs.file(sherpaOnnxAarFile)
    doLast {
        val target = sherpaOnnxAarFile.get().asFile
        val expectedSize = 52_411_426L
        val expectedSha256 = "4c766e2e74c9d33d595338c21fe3b305c73ba45d47e96a235675c33142a2ec50"

        fun digest(file: File): String {
            val md = MessageDigest.getInstance("SHA-256")
            file.inputStream().use { input ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    md.update(buffer, 0, count)
                }
            }
            return md.digest().joinToString("") { byte -> "%02x".format(byte.toInt() and 0xff) }
        }

        if (target.isFile && target.length() == expectedSize && digest(target) == expectedSha256) {
            return@doLast
        }

        target.parentFile.mkdirs()
        val temporary = File(target.parentFile, target.name + ".download")
        temporary.delete()
        val url = URL(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-2.0.3.aar"
        )
        try {
            val connection = url.openConnection()
            connection.connectTimeout = 15_000
            connection.readTimeout = 60_000
            connection.setRequestProperty("User-Agent", "Kira-Android-Build/1")
            connection.getInputStream().use { input ->
                temporary.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    var total = 0L
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        total += count
                        if (total > expectedSize) {
                            throw GradleException("Downloaded sherpa-onnx AAR exceeds its pinned size.")
                        }
                        output.write(buffer, 0, count)
                    }
                    if (total != expectedSize) {
                        throw GradleException("Downloaded sherpa-onnx AAR has an unexpected size.")
                    }
                }
            }
            val actualSha256 = digest(temporary)
            if (actualSha256 != expectedSha256) {
                throw GradleException("Downloaded sherpa-onnx AAR failed its pinned SHA-256 check.")
            }
            try {
                Files.move(
                    temporary.toPath(),
                    target.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(
                    temporary.toPath(),
                    target.toPath(),
                    StandardCopyOption.REPLACE_EXISTING
                )
            }
        } finally {
            temporary.delete()
        }
    }
}

val verifyReleaseSigning by tasks.registering {
    group = "verification"
    description = "Fail closed unless release signing material is supplied from outside the repository."
    doLast {
        val missing = listOf(
            "KIRA_ANDROID_KEYSTORE_PATH" to releaseKeystorePath,
            "KIRA_ANDROID_KEYSTORE_PASSWORD" to releaseStorePassword,
            "KIRA_ANDROID_KEY_ALIAS" to releaseKeyAlias,
            "KIRA_ANDROID_KEY_PASSWORD" to releaseKeyPassword
        ).filter { it.second.isNullOrBlank() }.map { it.first }
        if (missing.isNotEmpty()) {
            throw GradleException("Release signing is not configured. Missing environment variables: " + missing.joinToString() + ".")
        }
        val keyFile = file(requireNotNull(releaseKeystorePath)).canonicalFile
        if (!keyFile.isFile) throw GradleException("Configured release keystore file does not exist.")
        val repositoryRoot = rootProject.projectDir.parentFile.canonicalFile.toPath()
        if (keyFile.toPath().startsWith(repositoryRoot)) {
            throw GradleException("Release keystore must be stored outside the repository.")
        }
    }
}

val verifyReleaseVersion by tasks.registering {
    group = "verification"
    description = "Require explicit release version values rather than development defaults."
    doLast {
        if (kiraVersionCodeInput.isNullOrBlank() || kiraVersionNameInput.isNullOrBlank()) {
            throw GradleException("Release builds require explicit -Pkira.versionCode and -Pkira.versionName values.")
        }
    }
}

tasks.matching { it.name == "preReleaseBuild" }.configureEach {
    dependsOn(verifyReleaseSigning, verifyReleaseVersion)
}

val writeReleaseProvenance by tasks.registering {
    group = "distribution"
    description = "Builds a SHA-256 provenance record for the signed release APK."
    dependsOn("assembleRelease")
    doLast {
        val apk = layout.buildDirectory.file("outputs/apk/release/app-release.apk").get().asFile
        if (!apk.isFile) throw GradleException("Signed release APK is missing.")
        val repositoryRoot = rootProject.projectDir.parentFile
        fun gitOutput(vararg arguments: String): String {
            val process = ProcessBuilder("git", *arguments)
                .directory(repositoryRoot)
                .redirectErrorStream(true)
                .start()
            val output = process.inputStream.bufferedReader().use { it.readText().trim() }
            if (process.waitFor() != 0) throw GradleException("Cannot inspect the source Git checkout.")
            return output
        }
        val gitCommit = gitOutput("rev-parse", "HEAD")
        if (gitOutput("status", "--porcelain").isNotBlank()) {
            throw GradleException("Release provenance requires a clean Git working tree.")
        }
        val sourceCommit = providers.environmentVariable("KIRA_SOURCE_COMMIT").orNull ?: gitCommit
        if (sourceCommit != gitCommit) {
            throw GradleException("KIRA_SOURCE_COMMIT does not match the checked-out Git commit.")
        }
        if (!Regex("^[0-9a-fA-F]{40}$").matches(sourceCommit)) {
            throw GradleException("KIRA_SOURCE_COMMIT must be a full 40-character Git commit SHA.")
        }
        val digest = MessageDigest.getInstance("SHA-256")
        apk.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                digest.update(buffer, 0, count)
            }
        }
        fun sha256(file: File): String =
            MessageDigest.getInstance("SHA-256").digest(file.readBytes())
                .joinToString("") { byte -> "%02x".format(byte.toInt() and 0xff) }

        val wrapperProperties = rootProject.projectDir.resolve("gradle/wrapper/gradle-wrapper.properties")
        val cargoLock = repositoryRoot.resolve("rust/Cargo.lock")
        val output = layout.buildDirectory.file("outputs/release/release-provenance.properties").get().asFile
        output.parentFile.mkdirs()
        output.writeText(
            listOf(
                "source_commit=$sourceCommit",
                "version_code=$kiraVersionCode",
                "version_name=$kiraVersionName",
                "artifact=" + apk.name,
                "artifact_sha256=" + digest.digest().joinToString("") { byte -> "%02x".format(byte.toInt() and 0xff) },
                "gradle_version=" + gradle.gradleVersion,
                "android_gradle_plugin=9.5.0",
                "kotlin_compose_plugin=2.5.0",
                "android_ndk=29.0.14206865",
                "rust_cargo_lock_sha256=" + (if (cargoLock.isFile) sha256(cargoLock) else "missing"),
                "gradle_wrapper_properties_sha256=" + (if (wrapperProperties.isFile) sha256(wrapperProperties) else "missing"),
                "screen_context_enabled=$screenContextEnabled",
                "notification_bridge_enabled=$notificationBridgeEnabled"
            ).joinToString("\n", postfix = "\n")
        )
    }
}

tasks.register("assembleReleaseWithProvenance") {
    group = "distribution"
    description = "Assembles the signed APK and its release provenance record."
    dependsOn(writeReleaseProvenance)
}

dependencies {
    implementation(project(":core:designsystem"))
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    implementation(files(sherpaOnnxAarFile).builtBy(downloadSherpaOnnxAar))

    val composeBom = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
