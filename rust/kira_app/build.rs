use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let root = manifest
        .parent()
        .and_then(|path| path.parent())
        .unwrap_or_else(|| panic!("kira-app must remain under the rust workspace"));
    let script = root.join("kira").join("settings_schema_codegen.py");
    let schema = root.join("kira").join("settings_schema.py");
    let catalog = root.join("kira").join("settings_catalog.py");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default())
        .join("settings_schema_v11.json");

    println!("cargo:rerun-if-changed={}", script.display());
    println!("cargo:rerun-if-changed={}", schema.display());
    println!("cargo:rerun-if-changed={}", catalog.display());

    let mut failures = Vec::new();
    for (program, prefix_args) in [
        ("python", Vec::<&str>::new()),
        ("python3", Vec::<&str>::new()),
        ("py", vec!["-3"]),
    ] {
        let result = Command::new(program)
            .args(prefix_args)
            .arg(&script)
            .arg("--output")
            .arg(&output)
            .current_dir(root)
            .status();
        match result {
            Ok(status) if status.success() => return,
            Ok(status) => failures.push(format!("{program} exited with {status}")),
            Err(error) => failures.push(format!("{program} unavailable: {error}")),
        }
    }

    panic!(
        "unable to generate the canonical Kira Settings schema; install Python 3 and ensure the repository root is importable: {}",
        failures.join("; ")
    );
}
