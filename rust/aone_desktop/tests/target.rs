//! OPT-065: targets are resolved by description; raw coordinates never pick a target.
use aone_desktop::backend::*;
use aone_desktop::controller::*;
use aone_desktop::fake::FakeBackend;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn el(id: &str, name: &str, left: i32) -> Element {
    Element {
        id: id.into(),
        role: "button".into(),
        name: name.into(),
        rect: Rect { left, top: 10, right: left + 20, bottom: 20 },
        enabled: true,
        secure: false,
    }
}

fn setup() -> (FakeBackend, Controller) {
    let fb = FakeBackend::default();
    let mut secret = el("s", "Secret", 400);
    secret.secure = true;
    {
        let mut s = fb.state();
        s.window = Some(WindowId { handle: 1, pid: 7, title: "App".into() });
        s.elements = vec![el("a", "Open file", 10), el("b", "Open folder", 100), el("c", "جستجوي كتاب", 200), secret];
    }
    let c = Controller::new(Arc::new(fb.clone()), KillSwitch::default());
    c.snapshot().unwrap();
    (fb, c)
}

fn nc() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn ordinal_picks_and_ties_are_refused() {
    let (fb, c) = setup();
    assert_eq!(c.click("open", None, &nc()), Err(DesktopError::Ambiguous(2)));
    assert!(fb.state().clicks.is_empty());
    c.click_target("open", None, Some(2), None, &nc()).unwrap();
    assert_eq!(fb.state().clicks, vec![(110, 15)]);
}

#[test]
fn persian_variant_resolves() {
    let (fb, c) = setup();
    c.click("جستجوی کتاب", None, &nc()).unwrap();
    assert_eq!(fb.state().clicks, vec![(210, 15)]);
}

#[test]
fn secure_and_role_only_never_match() {
    let (fb, c) = setup();
    assert_eq!(c.click("secret", None, &nc()), Err(DesktopError::NotFound));
    assert_eq!(c.click("!!", Some("button"), &nc()), Err(DesktopError::NotFound));
    assert_eq!(c.type_target("secret", None, Some(1), "x", &nc()), Err(DesktopError::NotFound));
    assert!(fb.state().clicks.is_empty() && fb.state().typed.is_empty());
}

#[test]
fn point_must_be_on_the_resolved_target() {
    let (fb, c) = setup();
    assert_eq!(
        c.click_target("Open file", None, None, Some((300, 300)), &nc()),
        Err(DesktopError::RawCoordinates)
    );
    assert_eq!(
        c.click_target("Open file", None, None, Some((35, 15)), &nc()),
        Err(DesktopError::RawCoordinates)
    );
    assert!(fb.state().clicks.is_empty());
    c.click_target("Open file", None, None, Some((34, 15)), &nc()).unwrap();
    assert_eq!(fb.state().clicks, vec![(20, 15)]);
}
