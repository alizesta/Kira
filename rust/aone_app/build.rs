fn main() {
    // The canonical settings schema is a committed artifact (formerly generated from Python).
    println!("cargo:rerun-if-changed=settings_schema_v12.json");
}
