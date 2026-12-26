//! SEC-006 / SEC-007: secret canaries must not reach IPC responses, export or files on disk.
use aone_host::settings::{register, HostSettingsAuthorizer};
use aone_host::settings_runtime::SettingsRuntimeService;
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::schema::Registry;
use serde_json::{json, Value};
use std::path::Path;

const CANARIES: [&str; 3] = [
    "sk-canary-plain-0001",
    "canary-\u{6a9}\u{644}\u{6cc}\u{62f}-\u{1f511}",
    "sk-\u{200b}canary\u{200b}-split",
];

fn assert_clean(what: &str, text: &str) {
    assert!(!text.contains("canary"), "secret canary leaked via {what}");
}

fn assert_files_clean(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_files_clean(&path);
        } else {
            let bytes = std::fs::read(&path).unwrap();
            assert_clean("a file on disk", &String::from_utf8_lossy(&bytes));
        }
    }
}

#[test]
fn canaries_never_reach_responses_export_or_disk() {
    let dir = tempfile::tempdir().unwrap();
    let svc = SettingsRuntimeService::new(
        dir.path().join("settings.json"),
        HostSettingsAuthorizer::default(),
    );
    let handle = svc.handle();
    let mut rt = aone_app::RuntimeBuilder::new()
        .register(svc)
        .build()
        .unwrap();
    rt.start().unwrap();
    let mut d = Dispatcher::new(Registry::load().unwrap());
    register(&mut d, handle, std::sync::Arc::new(|| Some("ren".to_owned()))).unwrap();
    let call = |command: &str, payload: Value| {
        let request = json!({"protocol_version":1,"request_id":"q","command":command,"payload":payload});
        d.dispatch_value(&request.to_string()).to_string()
    };

    for canary in CANARIES {
        for (command, payload) in [
            ("settings.set_secret", json!({"secret_key": "tavily_api_key", "value": canary})),
            ("settings.set", json!({"key": "tavily_api_key", "value": canary})),
            ("settings.set", json!({"key": "ui_font_scale", "value": {"nested": {"api_key": canary}}})),
            ("settings.set_secret", json!({"secret_key": "tavily_api_key", "value": [canary]})),
            ("settings.set_secret", json!({"secret_key": canary, "value": "x"})),
        ] {
            assert_clean(command, &call(command, payload));
        }
    }
    assert_clean("settings.catalog", &call("settings.catalog", json!({})));
    assert_clean("settings.export", &call("settings.export", json!({})));
    assert_clean("settings.search", &call("settings.search", json!({"query": "key"})));
    assert_clean("settings.get", &call("settings.get", json!({"keys": ["tavily_api_key"]})));
    assert_files_clean(dir.path());
}

#[test]
fn the_schema_exposes_no_secret_read_command() {
    let registry = Registry::load().unwrap();
    let sensitive: Vec<String> = registry
        .command_names()
        .map(|name| name.to_string())
        .filter(|name| {
            ["secret", "credential", "vault", "password", "api_key"]
                .iter()
                .any(|word| name.contains(word))
        })
        .collect();
    assert_eq!(sensitive, ["settings.set_secret"]);
}
