plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "ai.kira.mobile"
    compileSdk = 37
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "ai.kira.mobile"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildFeatures {
        compose = true
    }

    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("generated/jniLibs/rust"))

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}


val rustWorkspaceDir = rootProject.projectDir.parentFile.resolve("rust")
val rustJniLibsDir = layout.buildDirectory.dir("generated/jniLibs/rust")

val buildRustAndroid by tasks.registering(Exec::class) {
    group = "build"
    description = "Build Kira's portable Rust domain engines for Android arm64-v8a."
    inputs.files(fileTree(rustWorkspaceDir) {
        include("**/*.rs", "**/Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
    })
    outputs.dir(rustJniLibsDir)
    workingDir(rustWorkspaceDir)
    doFirst {
        val localPropertiesFile = rootProject.file("local.properties")
        val localProperties = java.util.Properties()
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
        val cargoNdkVersion = java.io.ByteArrayOutputStream()
        project.exec {
            workingDir(rustWorkspaceDir)
            commandLine("cargo", "ndk", "--version")
            standardOutput = cargoNdkVersion
        }
        if (!cargoNdkVersion.toString().contains("4.1.2")) {
            throw GradleException("Install the pinned cargo-ndk 4.1.2 tool with: cargo install cargo-ndk --version 4.1.2 --locked")
        }
        environment("ANDROID_NDK_HOME", pinnedNdk.absolutePath)
        environment("ANDROID_NDK_ROOT", pinnedNdk.absolutePath)
        rustJniLibsDir.get().asFile.mkdirs()
    }
    commandLine(
        "cargo", "ndk",
        "-t", "arm64-v8a",
        "--platform", "26",
        "-o", rustJniLibsDir.get().asFile.absolutePath,
        "build",
        "--manifest-path", rustWorkspaceDir.resolve("Cargo.toml").absolutePath,
        "--package", "kira-android-native",
        "--release",
        "--locked"
    )
}

tasks.named("preBuild").configure {
    dependsOn(buildRustAndroid)
}

dependencies {
    implementation(project(":core:designsystem"))
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    implementation("com.github.k2-fsa.sherpa-onnx:sherpa-onnx:v2.0.3")

    val composeBom = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
