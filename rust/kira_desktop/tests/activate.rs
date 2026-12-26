//! OPT-055: pattern-first clicks that leave the user's pointer alone, and focus-checked typing.
use kira_desktop::backend::*;
use kira_desktop::controller::*;
use kira_desktop::fake::FakeBackend;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn el(id: &str, role: &str, name: &str) -> Element {
    Element {
        id: id.into(),
        role: role.into(),
        name: name.into(),
        rect: Rect {
            left: 10,
            top: 10,
            right: 30,
            bottom: 20,
        },
        enabled: true,
        secure: false,
    }
}
fn setup(els: Vec<Element>) -> (FakeBackend, Controller) {
    let fb = FakeBackend::default();
    {
        let mut s = fb.state();
        s.window = Some(WindowId {
            handle: 1,
            pid: 7,
            title: "App".into(),
        });
        s.elements = els;
    }
    (
        fb.clone(),
        Controller::new(Arc::new(fb), KillSwitch::default()),
    )
}
fn nc() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn invoke_presses_without_moving_the_pointer_and_says_which_path_ran() {
    let (fb, c) = setup(vec![el("a", "button", "OK")]);
    fb.state().invoke_ids.push("a".into());
    c.snapshot().unwrap();
    let out = c.click("OK", None, &nc()).unwrap();
    assert!(
        out.contains("invoke") && out.contains("observe the result before the next action"),
        "{out}"
    );
    let s = fb.state();
    assert_eq!(s.activations, vec!["a".to_owned()]);
    assert!(
        s.clicks.is_empty(),
        "the pointer path must not run when a pattern pressed the control"
    );
}

#[test]
fn toggle_pattern_is_used_for_toggles() {
    let (fb, c) = setup(vec![el("t", "checkbox", "Remember me")]);
    fb.state().toggle_ids.push("t".into());
    c.snapshot().unwrap();
    let out = c.click("Remember me", None, &nc()).unwrap();
    assert!(out.contains("toggle"), "{out}");
    assert!(fb.state().clicks.is_empty());
}

#[test]
fn a_control_without_a_pattern_is_pressed_with_the_pointer_as_before() {
    let (fb, c) = setup(vec![el("a", "button", "OK")]);
    c.snapshot().unwrap();
    let out = c.click("OK", None, &nc()).unwrap();
    assert!(
        out.contains("SendInput pointer fallback")
            && out.contains("observe the result before the next action"),
        "{out}"
    );
    let s = fb.state();
    assert_eq!(s.clicks, vec![(20, 15)]);
    assert!(s.activations.is_empty());
}

#[test]
fn a_target_that_changed_before_the_press_is_refused_and_never_clicked() {
    let (fb, c) = setup(vec![el("a", "button", "OK")]);
    fb.state().invoke_ids.push("a".into());
    c.snapshot().unwrap();
    fb.state().drift_on_activate = true;
    assert!(matches!(
        c.click("OK", None, &nc()),
        Err(DesktopError::Backend(_))
    ));
    let s = fb.state();
    assert!(s.activations.is_empty(), "nothing was pressed");
    assert!(
        s.clicks.is_empty(),
        "a refused target is not retried with the pointer"
    );
    assert!(s.releases >= 1);
}

#[test]
fn an_uncertain_pattern_press_is_never_retried_with_the_pointer() {
    let (fb, c) = setup(vec![el("a", "button", "OK")]);
    fb.state().invoke_ids.push("a".into());
    c.snapshot().unwrap();
    fb.state().fail_activate = true;
    assert!(matches!(
        c.click("OK", None, &nc()),
        Err(DesktopError::Backend(_))
    ));
    let s = fb.state();
    assert!(s.clicks.is_empty() && s.activations.is_empty());
    assert!(s.releases >= 1);
}

#[test]
fn takeover_and_cancel_stop_a_pattern_press_too() {
    let (fb, c) = setup(vec![el("a", "button", "OK")]);
    fb.state().invoke_ids.push("a".into());
    c.snapshot().unwrap();
    fb.state().user_took_control = true;
    assert_eq!(
        c.click("OK", None, &nc()),
        Err(DesktopError::UserTookControl)
    );
    fb.state().user_took_control = false;
    let cancel = AtomicBool::new(true);
    assert_eq!(c.click("OK", None, &cancel), Err(DesktopError::Interrupted));
    assert!(fb.state().activations.is_empty());
}

#[test]
fn typing_stops_the_moment_another_window_takes_focus() {
    let (fb, c) = setup(vec![el("n", "edit", "Name")]);
    c.snapshot().unwrap();
    fb.state().steal_focus_after = Some(2);
    let err = c.type_into("Name", None, "hello", &nc()).unwrap_err();
    assert!(matches!(err, DesktopError::Backend(_)), "{err:?}");
    assert_eq!(
        fb.state().typed,
        vec!["he".to_owned()],
        "nothing is typed into the window that took focus"
    );
}

#[test]
fn typing_in_a_stable_window_types_everything_once() {
    let (fb, c) = setup(vec![el("n", "edit", "Name")]);
    c.snapshot().unwrap();
    assert_eq!(
        c.type_into("Name", None, "hello", &nc()).unwrap(),
        "typed 5 chars; observe the field before the next action"
    );
    assert_eq!(fb.state().typed, vec!["hello".to_owned()]);
}

#[test]
fn a_failed_takeover_probe_stops_before_activation_and_releases_owned_input() {
    let (fb, c) = setup(vec![el("a", "button", "OK")]);
    fb.state().invoke_ids.push("a".into());
    c.snapshot().unwrap();
    fb.state().probe_fails = true;

    assert_eq!(
        c.click("OK", None, &nc()),
        Err(DesktopError::UserTookControl)
    );
    let state = fb.state();
    assert!(
        state.activations.is_empty(),
        "a failed probe must not invoke the control"
    );
    assert!(
        state.clicks.is_empty(),
        "a failed probe must not fall back to the pointer"
    );
    assert!(
        state.releases > 0,
        "Kira-owned input must be released on probe failure"
    );
}
