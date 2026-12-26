// The static sherpa-onnx libraries link the static CRT (LIBCMT) while Rust uses the dynamic CRT.
// The conflict is harmless; hide linker warning LNK4098 for the host binary only.
fn main() {
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/IGNORE:4098");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
