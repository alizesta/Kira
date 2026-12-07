#!/usr/bin/env python3
"""Repeatable Kira Android + Rust verification gate (Windows, Linux and macOS)."""
from __future__ import annotations

import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Sequence

SCRIPT_PATH = Path(__file__).resolve()
ANDROID_DIR = SCRIPT_PATH.parents[1]
REPO_ROOT = ANDROID_DIR.parent
RUST_DIR = REPO_ROOT / "rust"

RUST_TOOLCHAIN = "1.100.1"
CARGO_NDK_VERSION = "4.1.2"
ANDROID_BUILD_TOOLS = "36.0.0"
ANDROID_NDK_VERSION = "29.0.14206865"
ANDROID_API_FLOOR = "26"
RUST_TEST_PACKAGES = (
    "kira-core",
    "kira-emotional-engine",
    "kira-memory-engine",
    "kira-voice-text",
    "kira-voice-asr-protocol",
    "kira-android-native",
)


def command_text(command: Sequence[str]) -> str:
    if os.name == "nt":
        return subprocess.list2cmdline(list(command))
    return shlex.join(list(command))


def run(command: Sequence[str], *, cwd: Path, env: dict[str, str]) -> None:
    print("\n==> " + command_text(command), flush=True)
    subprocess.run(list(command), cwd=str(cwd), env=env, check=True)


def capture(command: Sequence[str], *, cwd: Path, env: dict[str, str]) -> str:
    result = subprocess.run(
        list(command),
        cwd=str(cwd),
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=True,
    )
    return result.stdout.strip()


def resolve_android_sdk() -> Path:
    configured = os.environ.get("ANDROID_SDK_ROOT") or os.environ.get("ANDROID_HOME")
    if configured:
        return Path(configured).expanduser().resolve()

    properties = ANDROID_DIR / "local.properties"
    if properties.is_file():
        for raw_line in properties.read_text(encoding="utf-8-sig").splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#") or not line.startswith("sdk.dir="):
                continue
            value = line.split("=", 1)[1]
            value = value.replace("\\:", ":").replace("\\\\", "\\")
            return Path(value).expanduser().resolve()

    raise RuntimeError(
        "Android SDK not found. Set ANDROID_SDK_ROOT/ANDROID_HOME or add "
        "sdk.dir to android/local.properties."
    )


def ensure_android_37_alias(sdk_root: Path) -> Path:
    stable_path = sdk_root / "platforms" / "android-37"
    preview_path = sdk_root / "platforms" / "android-37.0"
    if not stable_path.is_dir() and preview_path.is_dir():
        stable_path.parent.mkdir(parents=True, exist_ok=True)
        try:
            if os.name == "nt":
                # A junction works on Windows without requiring Developer Mode.
                subprocess.run(
                    ["cmd.exe", "/c", "mklink", "/J", str(stable_path), str(preview_path)],
                    check=True,
                    text=True,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                )
            else:
                os.symlink(preview_path.name, stable_path, target_is_directory=True)
        except (OSError, subprocess.CalledProcessError) as error:
            if not stable_path.is_dir():
                raise RuntimeError(
                    "AGP expects platforms/android-37. The installed SDK has "
                    "android-37.0, but its android-37 alias could not be created."
                ) from error

    if not (stable_path / "android.jar").is_file():
        raise RuntimeError(
            "Android SDK Platform 37 is missing. Install "
            "'platforms;android-37.0' with sdkmanager --channel=3."
        )
    return stable_path


def validate_java(env: dict[str, str]) -> None:
    java = shutil.which("java", path=env.get("PATH"))
    java_home = env.get("JAVA_HOME")
    if java_home:
        candidate = Path(java_home) / "bin" / ("java.exe" if os.name == "nt" else "java")
        if candidate.is_file():
            java = str(candidate)
    if not java:
        raise RuntimeError("Java was not found. Install JDK 17 or newer and set JAVA_HOME.")

    version_text = capture([java, "-version"], cwd=ANDROID_DIR, env=env)
    match = re.search(r'(?:openjdk|java) version "(\d+)', version_text)
    if not match or int(match.group(1)) < 17:
        raise RuntimeError("JDK 17 or newer is required. Detected: " + version_text)
    print("Java runtime: " + version_text.splitlines()[0], flush=True)


def validate_rust_and_sdk(env: dict[str, str], sdk_root: Path, include_x86_64: bool) -> None:
    rustc = capture(["rustc", "--version"], cwd=RUST_DIR, env=env)
    if not rustc.startswith("rustc " + RUST_TOOLCHAIN):
        raise RuntimeError(
            f"Rust {RUST_TOOLCHAIN} is required by rust/rust-toolchain.toml; detected: {rustc}"
        )
    print("Rust toolchain: " + rustc, flush=True)

    cargo_ndk = capture(["cargo", "ndk", "--version"], cwd=RUST_DIR, env=env)
    if CARGO_NDK_VERSION not in cargo_ndk:
        raise RuntimeError(
            f"cargo-ndk {CARGO_NDK_VERSION} is required; detected: {cargo_ndk}"
        )
    print("cargo-ndk: " + cargo_ndk, flush=True)

    rustup = shutil.which("rustup", path=env.get("PATH"))
    if not rustup:
        raise RuntimeError("rustup was not found; install the pinned Rust toolchain.")
    installed_targets = capture(
        ["rustup", "target", "list", "--toolchain", RUST_TOOLCHAIN, "--installed"],
        cwd=RUST_DIR,
        env=env,
    ).splitlines()
    required_targets = ["aarch64-linux-android"]
    if include_x86_64:
        required_targets.append("x86_64-linux-android")
    missing = [target for target in required_targets if target not in installed_targets]
    if missing:
        raise RuntimeError("Missing Rust Android target(s): " + ", ".join(missing))

    build_tools = sdk_root / "build-tools" / ANDROID_BUILD_TOOLS
    ndk = sdk_root / "ndk" / ANDROID_NDK_VERSION
    if not build_tools.is_dir():
        raise RuntimeError(f"Android Build Tools {ANDROID_BUILD_TOOLS} are missing: {build_tools}")
    if not ndk.is_dir():
        raise RuntimeError(f"Android NDK {ANDROID_NDK_VERSION} is missing: {ndk}")
    ensure_android_37_alias(sdk_root)

    env["ANDROID_SDK_ROOT"] = str(sdk_root)
    env["ANDROID_HOME"] = str(sdk_root)
    env["ANDROID_NDK_HOME"] = str(ndk)
    env["ANDROID_NDK_ROOT"] = str(ndk)


def run_rust_verification(env: dict[str, str], include_x86_64: bool) -> None:
    test_command = [
        "cargo", "test", "--locked", "--manifest-path", "Cargo.toml",
    ]
    for package in RUST_TEST_PACKAGES:
        test_command.extend(["--package", package])
    run(test_command, cwd=RUST_DIR, env=env)

    ndk_command = ["cargo", "ndk", "-t", "arm64-v8a"]
    if include_x86_64:
        ndk_command.extend(["-t", "x86_64"])
    ndk_command.extend([
        "--platform", ANDROID_API_FLOOR,
        "check",
        "--manifest-path", "Cargo.toml",
        "--package", "kira-android-native",
        "--locked",
    ])
    run(ndk_command, cwd=RUST_DIR, env=env)


def run_gradle_verification(env: dict[str, str], include_x86_64: bool, refresh: bool) -> Path:
    wrapper = ANDROID_DIR / ("gradlew.bat" if os.name == "nt" else "gradlew")
    if not wrapper.is_file():
        raise RuntimeError(f"Gradle wrapper is missing: {wrapper}")
    if os.name != "nt":
        wrapper.chmod(wrapper.stat().st_mode | 0o111)

    if os.name == "nt":
        command = ["cmd.exe", "/c", str(wrapper)]
    else:
        command = [str(wrapper)]

    command.append("--no-daemon")
    command.append("--stacktrace")
    if refresh:
        command.append("--refresh-dependencies")
    if include_x86_64:
        command.append("-Pkira.android.includeX86_64=true")
    command.extend([":app:testDebugUnitTest", ":app:assembleDebug"])
    run(command, cwd=ANDROID_DIR, env=env)

    apk = ANDROID_DIR / "app" / "build" / "outputs" / "apk" / "debug" / "app-debug.apk"
    if not apk.is_file() or apk.stat().st_size == 0:
        raise RuntimeError(f"Gradle completed without producing a non-empty debug APK: {apk}")
    print(f"\nVerification APK: {apk} ({apk.stat().st_size:,} bytes)", flush=True)
    return apk


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Run Rust tests/Android target checks and the Android JVM test + APK build gate."
    )
    parser.add_argument(
        "--include-x86_64",
        action="store_true",
        help="Also check/package x86_64 Rust JNI for emulator use.",
    )
    parser.add_argument(
        "--refresh-dependencies",
        action="store_true",
        help="Ask Gradle to refresh remote dependencies before the build.",
    )
    args = parser.parse_args()

    env = os.environ.copy()
    try:
        validate_java(env)
        sdk_root = resolve_android_sdk()
        validate_rust_and_sdk(env, sdk_root, args.include_x86_64)
        run_rust_verification(env, args.include_x86_64)
        apk = run_gradle_verification(env, args.include_x86_64, args.refresh_dependencies)
        print("\nANDROID VERIFICATION PASSED", flush=True)
        print("APK: " + str(apk), flush=True)
        return 0
    except subprocess.CalledProcessError as error:
        print(
            f"\nANDROID VERIFICATION FAILED: command exited with code {error.returncode}",
            file=sys.stderr,
            flush=True,
        )
        return error.returncode or 1
    except (OSError, RuntimeError) as error:
        print(f"\nANDROID VERIFICATION FAILED: {error}", file=sys.stderr, flush=True)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
