use kira_dev_checks::{check_cargo, check_ui};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn rules() -> Value {
    json!({
        "cargo": {
            "layers": {"kernel": ["core"], "domain": ["chat"], "application": ["app"], "adapter": ["prov"], "composition": ["host"]},
            "allowed_dependency_layers": {
                "kernel": ["kernel"], "domain": ["kernel", "domain"],
                "application": ["kernel", "domain", "application"],
                "adapter": ["kernel", "domain", "adapter"],
                "composition": ["kernel", "domain", "application", "adapter", "composition"]
            },
            "forbidden_external_by_layer": {"kernel": ["rusqlite"], "domain": ["rusqlite"], "application": ["rusqlite"]},
            "edge_exceptions": [], "external_exceptions": []
        },
        "ui": {
            "roots": ["ui/src", "ui/packages"], "ignore_dirs": ["node_modules"],
            "extensions": [".js", ".jsx", ".ts", ".tsx"], "test_file_pattern": "\\.test\\.[jt]sx?$",
            "native_specifier_patterns": ["^@tauri-apps/", "^node:"], "native_token_patterns": ["__TAURI__"],
            "native_allowed_path_prefixes": ["ui/src/platform/", "ui/src/bridge/tauri-ipc.js"],
            "path_import_rules": [
                {"name": "tauri-ipc-only-via-call", "target": "ui/src/bridge/tauri-ipc.js", "allowed_importers": ["ui/src/bridge/call.js"]},
                {"name": "packages-never-import-app", "importer_prefix": "ui/packages/", "forbidden_target_prefix": "ui/src/"}
            ],
            "native_exceptions": [], "cycle_exceptions": []
        }
    })
}

fn pkg(name: &str, deps: &[&str], dev: &[&str]) -> Value {
    let deps: Vec<Value> = deps.iter().map(|d| json!({"name": d, "kind": if dev.contains(d) { json!("dev") } else { Value::Null }})).collect();
    json!({"name": name, "manifest_path": format!("/w/{name}/Cargo.toml"), "dependencies": deps})
}

fn cargo(packages: Vec<Value>, rules: &Value) -> Vec<String> {
    check_cargo(&json!({"packages": packages}), rules)
}

fn base() -> Vec<Value> {
    vec![pkg("core", &[], &[]), pkg("chat", &["core"], &[]), pkg("app", &["chat"], &[]), pkg("prov", &["chat"], &[]), pkg("host", &["app", "prov"], &[])]
}

#[test]
fn clean_graph_passes() {
    assert!(cargo(base(), &rules()).is_empty());
}

#[test]
fn inward_violation_fails() {
    let errs = cargo(vec![pkg("core", &["chat"], &[]), pkg("chat", &[], &[]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[])], &rules());
    assert!(errs.iter().any(|e| e.contains("forbidden edge: core (kernel) -> chat")));
}

#[test]
fn domain_must_not_depend_on_adapter_or_host() {
    let errs = cargo(vec![pkg("core", &[], &[]), pkg("chat", &["prov", "host"], &[]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[])], &rules());
    assert_eq!(errs.iter().filter(|e| e.contains("forbidden edge")).count(), 2);
}

#[test]
fn cycle_fails() {
    let mut r = rules();
    r["cargo"]["layers"]["domain"] = json!(["chat", "chat2"]);
    let errs = cargo(vec![pkg("core", &[], &[]), pkg("chat", &["chat2"], &[]), pkg("chat2", &["chat"], &[]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[])], &r);
    assert!(errs.iter().any(|e| e.starts_with("dependency cycle")));
}

#[test]
fn forbidden_external_and_dev_exemption() {
    let errs = cargo(vec![pkg("core", &["rusqlite"], &[]), pkg("chat", &["rusqlite"], &["rusqlite"]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[])], &rules());
    let ext: Vec<_> = errs.iter().filter(|e| e.contains("forbidden external")).collect();
    assert_eq!(ext, vec!["forbidden external dependency: core (kernel) -> rusqlite"]);
}

#[test]
fn unowned_and_duplicate_crates_fail() {
    let errs = cargo(vec![pkg("core", &[], &[]), pkg("core", &[], &[]), pkg("chat", &[], &[]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[]), pkg("rogue", &[], &[])], &rules());
    assert!(errs.iter().any(|e| e.contains("duplicate ownership: package name 'core'")));
    assert!(errs.iter().any(|e| e.contains("unowned crate: 'rogue'")));
}

#[test]
fn exception_must_match_and_have_reason() {
    let mut r = rules();
    r["cargo"]["external_exceptions"] = json!([{"crate": "core", "dependency": "rusqlite", "reason": "legacy", "task": "OPT-007"}]);
    let with = vec![pkg("core", &["rusqlite"], &[]), pkg("chat", &[], &[]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[])];
    assert!(cargo(with.clone(), &r).is_empty());
    let without = vec![pkg("core", &[], &[]), pkg("chat", &[], &[]), pkg("app", &[], &[]), pkg("prov", &[], &[]), pkg("host", &[], &[])];
    assert!(cargo(without, &r).iter().any(|e| e.contains("stale exception")));
    r["cargo"]["external_exceptions"][0].as_object_mut().map(|o| o.remove("reason"));
    assert!(cargo(with, &r).iter().any(|e| e.contains("without reason/task")));
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn make(files: &[(&str, &str)], pkgs: &[(&str, Value)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("kira_dev_checks_{}_{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&root);
    let put = |rel: &str, text: &str| {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap_or(Path::new("."))).expect("mkdir");
        std::fs::write(p, text).expect("write");
    };
    for (rel, text) in files { put(rel, text); }
    for (rel, data) in pkgs { put(rel, &data.to_string()); }
    root
}

fn ui(files: &[(&str, &str)], pkgs: &[(&str, Value)]) -> Vec<String> {
    let root = make(files, pkgs);
    let out = check_ui(&root, &rules()).expect("ui check runs");
    let _ = std::fs::remove_dir_all(root);
    out
}

#[test]
fn clean_ui_passes() {
    assert!(ui(&[
        ("ui/src/pages/A.jsx", "import { call } from \"../bridge/call.js\";\n"),
        ("ui/src/bridge/call.js", "export * from \"./tauri-ipc.js\";\n"),
        ("ui/src/bridge/tauri-ipc.js", "import { invoke } from \"@tauri-apps/api/core\";\n"),
    ], &[]).is_empty());
}

#[test]
fn native_import_outside_adapter_fails() {
    let errs = ui(&[
        ("ui/src/pages/A.jsx", "import { invoke } from \"@tauri-apps/api/core\";\nconst w = window.__TAURI__;\n"),
        ("ui/src/bridge/call.js", ""),
    ], &[]);
    assert_eq!(errs.iter().filter(|e| e.contains("unsupported platform import")).count(), 2);
}

#[test]
fn tauri_ipc_direct_import_and_package_to_app_fail() {
    let errs = ui(&[
        ("ui/src/pages/A.jsx", "import x from \"../bridge/tauri-ipc.js\";\n"),
        ("ui/src/bridge/call.js", ""), ("ui/src/bridge/tauri-ipc.js", ""),
        ("ui/src/shared.js", "export const a = 1;\n"),
        ("ui/packages/p/src/i.js", "import { a } from \"../../../src/shared.js\";\n"),
    ], &[]);
    assert!(errs.iter().any(|e| e.starts_with("tauri-ipc-only-via-call")));
    assert!(errs.iter().any(|e| e.starts_with("packages-never-import-app")));
}

#[test]
fn runtime_cycle_fails_but_type_only_import_is_ignored() {
    let errs = ui(&[("ui/src/a.js", "import { b } from \"./b.js\";\n"), ("ui/src/b.js", "import { a } from \"./a.js\";\n")], &[]);
    assert!(errs.iter().any(|e| e.starts_with("import cycle")));
    assert!(ui(&[("ui/src/a.ts", "import { b } from \"./b\";\n"), ("ui/src/b.ts", "import type { A } from \"./a\";\n")], &[]).is_empty());
}

#[test]
fn dynamic_import_is_seen_and_package_cycle_fails() {
    let errs = ui(
        &[("ui/src/a.js", "const m = import(\"./b.js\");\n"), ("ui/src/b.js", "const n = import(\"./a.js\");\n")],
        &[("ui/packages/x/package.json", json!({"name": "@k/x", "dependencies": {"@k/y": "1"}})),
          ("ui/packages/y/package.json", json!({"name": "@k/y", "dependencies": {"@k/x": "1"}}))],
    );
    assert!(errs.iter().any(|e| e.starts_with("import cycle")));
    assert!(errs.iter().any(|e| e.starts_with("package cycle")));
}

#[test]
fn bare_workspace_import_must_be_declared_by_owning_package() {
    let files = [("ui/src/app.js", "import { value } from \"@workspace/feature\";\n"), ("ui/packages/feature/src/index.js", "export const value = 1;\n")];
    let feature = ("ui/packages/feature/package.json", json!({"name": "@workspace/feature"}));
    let errs = ui(&files, &[("ui/package.json", json!({"name": "@workspace/app", "dependencies": {}})), feature.clone()]);
    assert!(errs.iter().any(|e| e.contains("undeclared workspace dependency") && e.contains("@workspace/feature")));
    let ok = ui(&files, &[("ui/package.json", json!({"name": "@workspace/app", "dependencies": {"@workspace/feature": "workspace:*"}})), feature]);
    assert!(ok.is_empty());
}

#[test]
fn test_file_can_use_dev_dependency_and_is_exempt_from_native_rule() {
    let ok = ui(
        &[("ui/src/app.test.js", "import { value } from \"@workspace/feature\";\nimport fs from \"node:fs\";\n")],
        &[("ui/package.json", json!({"name": "@workspace/app", "devDependencies": {"@workspace/feature": "workspace:*"}})),
          ("ui/packages/feature/package.json", json!({"name": "@workspace/feature"}))],
    );
    assert!(ok.is_empty());
}

#[test]
fn forbidden_concrete_source_use_fails_and_requires_narrow_exception() {
    let root = make(
        &[
            ("core/src/ok.rs", "pub fn neutral() {}\n"),
            ("core/src/fs.rs", "pub fn read() { let _ = std::fs::read(\"x\"); }\n"),
            ("chat/src/thread.rs", "// std::fs in a comment is ignored\npub fn spawn() { let _ = std::thread::spawn(|| {}); }\n"),
        ],
        &[],
    );
    let path = |p: &str| root.join(p).to_string_lossy().into_owned();
    let mut r = rules();
    r["cargo"]["source_rules"] = json!({
        "roots": ["src"], "extensions": [".rs"],
        "forbidden_by_layer": {
            "kernel": ["std::fs", "std::thread"],
            "domain": ["std::fs", "std::thread"]
        },
        "exceptions": []
    });
    let packages = vec![
        json!({"name": "core", "manifest_path": path("core/Cargo.toml"), "dependencies": []}),
        json!({"name": "chat", "manifest_path": path("chat/Cargo.toml"), "dependencies": []}),
        json!({"name": "app", "manifest_path": path("app/Cargo.toml"), "dependencies": []}),
        json!({"name": "prov", "manifest_path": path("prov/Cargo.toml"), "dependencies": []}),
        json!({"name": "host", "manifest_path": path("host/Cargo.toml"), "dependencies": []}),
    ];
    let errs = cargo(packages.clone(), &r);
    assert!(errs.iter().any(|e| e.contains("core (kernel) src/fs.rs:1 uses 'std::fs'")));
    assert!(errs.iter().any(|e| e.contains("chat (domain) src/thread.rs:2 uses 'std::thread'")));
    assert_eq!(errs.iter().filter(|e| e.contains("forbidden source")).count(), 2);

    r["cargo"]["source_rules"]["exceptions"] = json!([
        {"crate": "core", "file": "src/fs.rs", "pattern": "std::fs", "reason": "legacy", "task": "BUG-029"},
        {"crate": "chat", "file_prefix": "src/", "pattern": "std::thread", "reason": "legacy", "task": "BUG-029"}
    ]);
    let ok = cargo(packages.clone(), &r);
    assert!(ok.is_empty(), "narrow exceptions cover the two exact uses: {ok:?}");

    r["cargo"]["source_rules"]["exceptions"] = json!([
        {"crate": "core", "file": "src/ok.rs", "pattern": "std::fs", "reason": "unused", "task": "BUG-029"}
    ]);
    let stale = cargo(packages, &r);
    assert!(stale.iter().any(|e| e.contains("stale source exception")));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn actual_repository_passes() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let rules: Value = serde_json::from_str(&std::fs::read_to_string(repo.join("scripts/dependency_rules.json")).expect("rules")).expect("json");
    assert!(check_ui(&repo, &rules).expect("runs").is_empty());
}
