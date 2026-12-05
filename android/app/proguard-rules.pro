# JNI entrypoints use name-based native method binding and must not be obfuscated.
-keep class ai.kira.mobile.platform.rust.RustEngineBridge { *; }
-keepclasseswithmembers,includedescriptorclasses class * {
    native <methods>;
}
