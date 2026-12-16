use kira_desktop::backend::*;
use kira_desktop::controller::*;
use kira_desktop::fake::FakeBackend;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn el(id: &str, role: &str, name: &str) -> Element {
    Element { id: id.into(), role: role.into(), name: name.into(), rect: Rect { left: 10, top: 10, right: 30, bottom: 20 }, enabled: true, secure: false }
}
fn setup(els: Vec<Element>) -> (FakeBackend, Controller, KillSwitch) {
    let fb = FakeBackend::default();
    {
        let mut s = fb.state();
        s.window = Some(WindowId { handle: 1, pid: 7, title: "App".into() });
        s.elements = els;
    }
    let k = KillSwitch::default();
    (fb.clone(), Controller::new(Arc::new(fb), k.clone()), k)
}
fn nc() -> AtomicBool { AtomicBool::new(false) }

#[test]
fn clicks_unique_target_center() {
    let (fb, c, _) = setup(vec![el("a", "button", "OK")]);
    c.snapshot().unwrap();
    c.click("OK", None, &nc()).unwrap();
    assert_eq!(fb.state().clicks, vec![(20, 15)]);
}
#[test]
fn ambiguous_and_missing_fail_closed() {
    let (fb, c, _) = setup(vec![el("a", "button", "OK"), el("b", "button", "OK")]);
    assert_eq!(c.click("OK", None, &nc()), Err(DesktopError::NoSnapshot));
    c.snapshot().unwrap();
    assert_eq!(c.click("OK", None, &nc()), Err(DesktopError::Ambiguous(2)));
    assert_eq!(c.click("No", None, &nc()), Err(DesktopError::NotFound));
    assert!(fb.state().clicks.is_empty());
}
#[test]
fn secure_controls_are_hidden_and_refused() {
    let mut p = el("p", "edit", "Password");
    p.secure = true;
    let (fb, c, _) = setup(vec![p, el("a", "edit", "User")]);
    assert!(!c.snapshot().unwrap().contains("Password"));
    // control turns secure after the snapshot
    fb.state().elements = vec![{ let mut e = el("a", "edit", "User"); e.secure = true; e }];
    assert_eq!(c.type_into("User", None, "x", &nc()), Err(DesktopError::Secure));
    assert!(fb.state().typed.is_empty());
}
#[test]
fn stale_element_focus_and_process_refused() {
    let (fb, c, _) = setup(vec![el("a", "button", "OK")]);
    c.snapshot().unwrap();
    fb.state().elements[0].rect.left = 11;
    assert!(matches!(c.click("OK", None, &nc()), Err(DesktopError::Stale(_))));
    fb.state().elements[0].rect.left = 10;
    fb.state().window.as_mut().unwrap().pid = 8;
    assert!(matches!(c.click("OK", None, &nc()), Err(DesktopError::Stale(_))));
    fb.state().window.as_mut().unwrap().pid = 7;
    fb.state().elements.clear();
    assert!(matches!(c.click("OK", None, &nc()), Err(DesktopError::Stale(_))));
    assert!(fb.state().clicks.is_empty());
}
#[test]
fn kill_switch_and_cancel_block_input_and_release() {
    let (fb, c, k) = setup(vec![el("a", "button", "OK")]);
    c.snapshot().unwrap();
    k.trip();
    assert_eq!(c.click("OK", None, &nc()), Err(DesktopError::Interrupted));
    k.reset();
    let cancel = AtomicBool::new(true);
    assert_eq!(c.click("OK", None, &cancel), Err(DesktopError::Interrupted));
    assert!(fb.state().releases >= 1 && fb.state().clicks.is_empty());
}
#[test]
fn input_failure_releases_and_disabled_refused() {
    let (fb, c, _) = setup(vec![el("a", "button", "OK")]);
    c.snapshot().unwrap();
    fb.state().fail_input = true;
    assert!(matches!(c.click("OK", None, &nc()), Err(DesktopError::Backend(_))));
    assert_eq!(fb.state().releases, 1);
    fb.state().fail_input = false;
    fb.state().elements[0].enabled = false;
    assert_eq!(c.click("OK", None, &nc()), Err(DesktopError::Disabled));
}
#[test]
fn type_bounds_and_flow() {
    let (fb, c, _) = setup(vec![el("a", "edit", "Name")]);
    c.snapshot().unwrap();
    assert_eq!(c.type_into("Name", None, &"x".repeat(501), &nc()), Err(DesktopError::TooLong));
    c.type_into("Name", Some("edit"), "hi", &nc()).unwrap();
    assert_eq!(fb.state().typed, vec!["hi".to_string()]);
}
#[test]
fn capabilities_register_with_approval_levels() {
    let mut cat = kira_capability::catalogue::Catalogue::new();
    kira_desktop::capabilities::register(&mut cat).unwrap();
    assert_eq!(cat.get("desktop.click").unwrap().permission, kira_capability::catalogue::Permission::Control);
    assert_eq!(cat.len(), 3);
}
