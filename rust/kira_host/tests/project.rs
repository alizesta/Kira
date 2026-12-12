use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"character_id":"kira","payload":payload}).to_string(),
    ))
    .unwrap()
}

fn start(dir: &std::path::Path) -> (Host, kira_app::Runtime) {
    Host::start(HostConfig::new(dir.to_path_buf())).unwrap()
}

#[test]
fn projects_are_registered_selected_removed_and_survive_restart() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let a = work.path().join("alpha");
    let b = work.path().join("beta");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();

    let (h, mut rt) = start(data.path());
    let empty = call(&h, "project.list", json!({}));
    assert_eq!(empty["payload"]["projects"], json!([]), "{empty}");

    let first = call(&h, "project.add", json!({"path": a.to_str().unwrap()}));
    assert_eq!(first["ok"], json!(true), "{first}");
    let id_a = first["payload"]["project"]["id"].as_str().unwrap().to_string();
    assert_eq!(first["payload"]["project"]["name"], json!("alpha"));
    assert_eq!(first["payload"]["selected_id"], json!(id_a), "first project becomes selected");

    // a path that reaches the same folder through `..` is the same project
    let alias = a.join("..").join("alpha");
    let dup = call(&h, "project.add", json!({"path": alias.to_str().unwrap()}));
    assert_eq!(dup["ok"], json!(false), "{dup}");

    let second = call(&h, "project.add", json!({"path": b.to_str().unwrap(), "name": "  Beta app  "}));
    let id_b = second["payload"]["project"]["id"].as_str().unwrap().to_string();
    assert_eq!(second["payload"]["project"]["name"], json!("Beta app"));
    assert_eq!(second["payload"]["selected_id"], json!(id_a), "adding does not steal the selection");

    let sel = call(&h, "project.select", json!({"project_id": id_b}));
    assert_eq!(sel["payload"]["selected_id"], json!(id_b), "{sel}");

    h.close();
    rt.shutdown();
    let (h, mut rt) = start(data.path());
    let list = call(&h, "project.list", json!({}));
    assert_eq!(list["payload"]["projects"].as_array().unwrap().len(), 2, "{list}");
    assert_eq!(list["payload"]["selected_id"], json!(id_b), "{list}");

    let gone = call(&h, "project.remove", json!({"project_id": id_b}));
    assert_eq!(gone["payload"]["selected_id"], Value::Null, "{gone}");
    assert!(b.is_dir(), "removing a project never touches the folder");
    assert_eq!(call(&h, "project.remove", json!({"project_id": id_b}))["ok"], json!(false));
    assert_eq!(call(&h, "project.select", json!({"project_id": "project-999"}))["ok"], json!(false));
    h.close();
    rt.shutdown();
}

#[test]
fn bad_folders_and_vanished_projects_are_refused() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let file = work.path().join("note.txt");
    std::fs::write(&file, "x").unwrap();
    let gone = work.path().join("gone");
    std::fs::create_dir_all(&gone).unwrap();

    let (h, mut rt) = start(data.path());
    for bad in [work.path().join("missing"), file, std::path::PathBuf::from("/")] {
        let r = call(&h, "project.add", json!({"path": bad.to_str().unwrap()}));
        assert_eq!(r["ok"], json!(false), "{bad:?}: {r}");
    }
    let id = call(&h, "project.add", json!({"path": gone.to_str().unwrap()}))["payload"]["project"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::remove_dir(&gone).unwrap();
    let list = call(&h, "project.list", json!({}));
    assert_eq!(list["payload"]["projects"][0]["exists"], json!(false), "{list}");
    assert_eq!(call(&h, "project.select", json!({"project_id": id}))["ok"], json!(false));
    h.close();
    rt.shutdown();
}
