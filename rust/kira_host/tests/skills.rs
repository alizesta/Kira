use kira_app::skills::SharedSkillService;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::schema::Registry;
use serde_json::{json, Value};
use std::sync::Arc;

fn call(d: &Dispatcher, cmd: &str, payload: Value) -> Value {
    let v = json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload});
    d.dispatch_value(&v.to_string())
}

#[test]
fn list_enable_scope_and_uninstall_keep_settings_clean() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("manifest.json"),
        r#"{"id":"tidy","name":"Tidy","version":"1","description":"d"}"#,
    )
    .unwrap();
    std::fs::write(src.join("SKILL.md"), "be tidy").unwrap();
    let skills = Arc::new(SharedSkillService::new(dir.path().join("skills")).unwrap());
    skills.install(&src).unwrap();
    let mut d = Dispatcher::new(Registry::load().unwrap());
    kira_host::skills::register(&mut d, skills, dir.path().to_path_buf()).unwrap();

    let l = call(&d, "skills.list", json!({}));
    assert_eq!(l["payload"]["skills"][0]["skill_id"], "tidy");
    assert_eq!(l["payload"]["skills"][0]["enabled"], false);
    let e = call(
        &d,
        "skills.set_enabled",
        json!({"skill_id":"tidy","enabled":true,"character_id":"kira"}),
    );
    assert_eq!(e["ok"], true, "{e}");
    let on = call(
        &d,
        "skills.is_enabled",
        json!({"skill_id":"tidy","character_id":"kira"}),
    );
    assert_eq!(on["payload"]["enabled"], true);
    let other = call(
        &d,
        "skills.is_enabled",
        json!({"skill_id":"tidy","character_id":"mia"}),
    );
    assert_eq!(other["payload"]["enabled"], false);
    let missing = call(
        &d,
        "skills.set_enabled",
        json!({"skill_id":"nope","enabled":true}),
    );
    assert_eq!(missing["ok"], false);
    let u = call(&d, "skills.uninstall", json!({"skill_id":"tidy"}));
    assert_eq!(u["payload"]["removed"], true);
    let gone = call(
        &d,
        "skills.is_enabled",
        json!({"skill_id":"tidy","character_id":"kira"}),
    );
    assert_eq!(gone["payload"]["enabled"], false);
}
