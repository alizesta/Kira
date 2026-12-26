use aone_desktop::backend::*;
use aone_desktop::controller::*;
use aone_desktop::fake::FakeBackend;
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
    let mut cat = aone_capability::catalogue::Catalogue::new();
    aone_desktop::capabilities::register(&mut cat).unwrap();
    assert_eq!(cat.get("desktop.click").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
    assert_eq!(cat.len(), 21);
    assert_eq!(cat.get("desktop.key").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
    assert_eq!(cat.get("desktop.open_and_type").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
    assert_eq!(cat.get("desktop.drag").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
    assert_eq!(cat.get("desktop.scroll").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
    assert_eq!(cat.get("desktop.type").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
    assert_eq!(cat.get("desktop.activate_window").unwrap().permission, aone_capability::catalogue::Permission::Elevated);
}

#[test]
fn discovered_apps_are_bounded_opaque_generation_scoped_and_launchable() {
    use aone_desktop::backend::AppLaunchTarget;
    use aone_capability::catalogue::Permission;

    let (fb, c, kill) = setup(vec![]);
    fb.state().discovered_apps = vec![
        AppLaunchTarget { display_name: "Steam".into(), locator: "trusted-shortcut-1".into() },
        AppLaunchTarget { display_name: "Steam".into(), locator: "duplicate".into() },
        AppLaunchTarget { display_name: "Paint".into(), locator: "trusted-shortcut-2".into() },
    ];
    let first = c.discover_apps(None, &nc()).unwrap();
    assert!(first.contains("|Steam"));
    assert!(first.contains("|Paint"));
    assert_eq!(first.lines().filter(|line| line.ends_with("|Steam")).count(), 2, "same-name shortcuts remain visible so the model can ask which one");
    assert!(!first.contains("trusted-shortcut"));
    let steam_id = first.lines().find(|line| line.ends_with("|Steam")).unwrap()
        .split('|').next().unwrap().to_owned();
    assert!(steam_id.starts_with("app#"));

    let mut cat = aone_capability::catalogue::Catalogue::new();
    aone_desktop::capabilities::register(&mut cat).unwrap();
    // The model sees one launcher (OPT-071); discovery and launch stay internal controller steps.
    assert!(cat.get("desktop.discover_apps").is_none());
    assert!(cat.get("desktop.launch_discovered_app").is_none());
    assert_eq!(cat.get("desktop.open_app").unwrap().permission, Permission::Elevated);

    c.launch_discovered_app(&steam_id, "Steam", &nc()).unwrap();
    assert_eq!(fb.state().launched_apps, vec!["Steam".to_owned()]);

    // A second discovery invalidates all target IDs from the first result.
    let second = c.discover_apps(Some("Steam"), &nc()).unwrap();
    assert!(!second.contains("|Paint"), "query filters unrelated applications before the result cap");
    assert_eq!(second.lines().filter(|line| line.ends_with("|Steam")).count(), 2);
    assert_ne!(first.lines().nth(1), second.lines().nth(1), "target ids change with every discovery");
    assert_eq!(c.launch_discovered_app(&steam_id, "Steam", &nc()), Err(DesktopError::NotFound));

    let current_id = second.lines().find(|line| line.ends_with("|Steam")).unwrap()
        .split('|').next().unwrap().to_owned();
    assert_eq!(c.launch_discovered_app(&current_id, "Not Steam", &nc()), Err(DesktopError::NotFound));
    assert_eq!(fb.state().launched_apps.len(), 1, "mismatched approval identity must not launch");
    kill.trip();
    assert_eq!(c.launch_discovered_app(&current_id, "Steam", &nc()), Err(DesktopError::Interrupted));
    assert_eq!(fb.state().launched_apps.len(), 1);
}

#[test]
fn key_allowlist_focus_and_kill() {
    let (fb, c, k) = setup(vec![el("a", "button", "OK")]);
    assert_eq!(c.press_key("enter", &nc()), Err(DesktopError::NoSnapshot));
    c.snapshot().unwrap();
    assert_eq!(c.press_key("ctrl+c", &nc()), Err(DesktopError::BadKey));
    assert_eq!(c.press_key("f4", &nc()), Err(DesktopError::BadKey));
    c.press_key("Enter", &nc()).unwrap();
    assert_eq!(fb.state().keys, vec!["enter".to_string()]);
    c.snapshot().unwrap(); // successful input invalidates the prior UIA observation
    fb.state().window = Some(WindowId { handle: 2, pid: 7, title: "Other".into() });
    assert!(matches!(c.press_key("tab", &nc()), Err(DesktopError::Stale(_))));
    fb.state().window = Some(WindowId { handle: 1, pid: 7, title: "App".into() });
    k.trip();
    assert_eq!(c.press_key("tab", &nc()), Err(DesktopError::Interrupted));
    assert_eq!(fb.state().keys.len(), 1);
}

#[test]
fn drag_resolves_both_ends_and_refuses_stale_secure_or_killed() {
    let mut b = el("b", "button", "Target");
    b.rect = Rect { left: 100, top: 100, right: 120, bottom: 120 };
    let mut pw = el("p", "edit", "Pass");
    pw.secure = true;
    let (fb, c, k) = setup(vec![el("a", "button", "Src"), b.clone(), pw]);
    c.snapshot().unwrap();
    c.drag("Src", "Target", &nc()).unwrap();
    assert_eq!(fb.state().drags, vec![((20, 15), (110, 110))]);
    c.snapshot().unwrap(); // a successful drag invalidates the previous UIA observation
    assert_eq!(c.drag("Src", "Pass", &nc()), Err(DesktopError::NotFound));
    assert_eq!(c.drag("Src", "Nope", &nc()), Err(DesktopError::NotFound));
    fb.state().elements.retain(|e| e.id != "b");
    assert!(matches!(c.drag("Src", "Target", &nc()), Err(DesktopError::Stale(_))));
    fb.state().elements.push(b);
    c.snapshot().unwrap();
    k.trip();
    assert_eq!(c.drag("Src", "Target", &nc()), Err(DesktopError::Interrupted));
    assert_eq!(fb.state().drags.len(), 1);
}

#[test]
fn user_takeover_stops_every_kind_of_input_and_releases() {
    let (fb, c, _) = setup(vec![el("a", "button", "OK"), el("b", "edit", "Name")]);
    c.snapshot().unwrap();
    fb.state().user_took_control = true;
    assert_eq!(c.click("OK", None, &nc()), Err(DesktopError::UserTookControl));
    assert_eq!(c.type_into("Name", None, "x", &nc()), Err(DesktopError::UserTookControl));
    assert_eq!(c.press_key("enter", &nc()), Err(DesktopError::UserTookControl));
    assert_eq!(c.drag("OK", "Name", &nc()), Err(DesktopError::UserTookControl));
    let s = fb.state();
    assert!(s.clicks.is_empty() && s.typed.is_empty() && s.keys.is_empty() && s.drags.is_empty());
    assert_eq!(s.releases, 4, "every refused input releases held keys and buttons");
}

#[test]
fn takeover_between_the_click_and_the_keystrokes_stops_typing() {
    let (fb, c, _) = setup(vec![el("b", "edit", "Name")]);
    c.snapshot().unwrap();
    fb.state().takeover_after_click = true;
    assert_eq!(c.type_into("Name", None, "secret", &nc()), Err(DesktopError::UserTookControl));
    let s = fb.state();
    assert_eq!(s.clicks.len(), 1, "the focusing click happened");
    assert!(s.typed.is_empty(), "no text may be typed after the user took control");
    assert!(s.releases >= 1);
}

#[test]
fn a_failing_takeover_probe_fails_closed_and_clearing_it_resumes() {
    let (fb, c, _) = setup(vec![el("a", "button", "OK")]);
    c.snapshot().unwrap();
    fb.state().probe_fails = true;
    assert_eq!(c.click("OK", None, &nc()), Err(DesktopError::UserTookControl));
    assert!(fb.state().clicks.is_empty());
    fb.state().probe_fails = false;
    c.click("OK", None, &nc()).unwrap();
    assert_eq!(fb.state().clicks.len(), 1);
    assert!(DesktopError::UserTookControl.message().contains("user took control"));
}

#[test]
fn scroll_and_open_app_are_bounded_allowlisted_and_guarded() {
    let (fb, c, k) = setup(vec![]);
    // No snapshot is needed; direction sets the sign and the pointer is not moved.
    assert_eq!(c.scroll("down", 3, &nc()).unwrap(), "scrolled down 3; observe the result before the next action");
    assert_eq!(c.scroll("up", 1, &nc()).unwrap(), "scrolled up 1; observe the result before the next action");
    assert_eq!(fb.state().scrolls, vec![3, -1]);
    assert!(fb.state().clicks.is_empty());
    for (dir, n) in [("left", 1), ("down", 0), ("down", 11)] {
        assert_eq!(c.scroll(dir, n, &nc()), Err(DesktopError::BadScroll), "{dir} {n}");
    }
    assert_eq!(fb.state().scrolls.len(), 2, "refused scrolls reach no backend");
    // Only the fixed list opens; anything else is refused before the backend.
    assert_eq!(c.open_app("Notepad", &nc()).unwrap(), "opened notepad using the legacy launcher");
    assert_eq!(c.open_app("notepad.exe", &nc()).unwrap(), "opened notepad using the legacy launcher");
    assert_eq!(c.open_app("mspaint", &nc()).unwrap(), "opened paint using the legacy launcher");
    assert_eq!(c.open_app("calc.exe", &nc()).unwrap(), "opened calculator using the legacy launcher");
    for bad in ["cmd", "powershell", "..\\evil", ""] {
        assert_eq!(c.open_app(bad, &nc()), Err(DesktopError::AppNotAllowed), "{bad}");
    }
    assert_eq!(
        fb.state().opened,
        vec![
            "notepad".to_owned(),
            "notepad".to_owned(),
            "paint".to_owned(),
            "calculator".to_owned()
        ]
    );
    // Kill switch, cancel and takeover stop scrolling like every other input.
    k.trip();
    assert_eq!(c.scroll("down", 1, &nc()), Err(DesktopError::Interrupted));
    assert_eq!(c.open_app("notepad", &nc()), Err(DesktopError::Interrupted));
    k.reset();
    fb.state().user_took_control = true;
    assert_eq!(c.scroll("down", 1, &nc()), Err(DesktopError::UserTookControl));
    assert_eq!(fb.state().scrolls.len(), 2);
}

#[test]
fn process_and_window_capabilities_have_read_and_approval_boundaries() {
    use aone_capability::catalogue::{Catalogue, Permission};
    let mut cat = Catalogue::new();
    aone_desktop::capabilities::register(&mut cat).unwrap();

    for id in ["desktop.processes", "desktop.windows"] {
        assert_eq!(cat.get(id).unwrap().permission, Permission::Read);
    }
    let activate = cat.get("desktop.activate_window").unwrap();
    assert_eq!(activate.permission, Permission::Elevated);
    assert!(activate.args.iter().any(|arg| arg.name == "target_id" && arg.required));
    for id in ["desktop.close_window", "desktop.close_process"] {
        let capability = cat.get(id).unwrap();
        assert_eq!(capability.permission, Permission::Elevated);
        assert!(capability.args.iter().any(|arg| arg.name == "target_id" && arg.required));
    }
}

#[test]
fn process_and_window_targets_are_bounded_generation_scoped_and_verified() {
    let (fb, c, _) = setup(vec![]);
    {
        let mut state = fb.state();
        state.processes = vec![
            ProcessInfo { pid: 71, name: "wallpaper32.exe".into(), started_at: 7001 },
            ProcessInfo { pid: 72, name: "browser.exe".into(), started_at: 7002 },
        ];
        state.windows = vec![
            WindowInfo {
                handle: 0x101,
                pid: 71,
                started_at: 7001,
                title: "Wallpaper".into(),
                visible: true,
            },
            WindowInfo {
                handle: 0x102,
                pid: 72,
                started_at: 7002,
                title: "Browser".into(),
                visible: false,
            },
        ];
    }

    let process_rows = c.processes(&nc()).unwrap();
    let first_process = process_rows.lines().nth(1).unwrap().split('|').next().unwrap().to_owned();
    assert!(first_process.starts_with("process#"));

    let window_rows = c.windows(&nc()).unwrap();
    let first_window = window_rows.lines().nth(1).unwrap().split('|').next().unwrap().to_owned();
    assert!(first_window.starts_with("window#"));
    assert!(window_rows.contains("Wallpaper"));

    c.activate_window(&first_window, &nc()).unwrap();
    assert_eq!(fb.state().activated_windows, vec!["257:71".to_owned()]);

    c.close_window(&first_window, &nc()).unwrap();
    assert_eq!(fb.state().closed_windows, vec!["257:71".to_owned()]);
    assert_eq!(c.close_window(&first_window, &nc()), Err(DesktopError::NotFound));

    // A second observation changes the generation. A token from the previous list cannot
    // resolve to a different row even when the same index is reused.
    let process_rows = c.processes(&nc()).unwrap();
    let current_process = process_rows.lines().nth(1).unwrap().split('|').next().unwrap().to_owned();
    assert_ne!(first_process, current_process);
    assert_eq!(c.close_process(&first_process, &nc()), Err(DesktopError::NotFound));

    c.close_process(&current_process, &nc()).unwrap();
    assert_eq!(fb.state().closed_processes, vec![71]);
    assert_eq!(c.close_process(&current_process, &nc()), Err(DesktopError::NotFound));
}

#[test]
fn graceful_close_failure_and_cancellation_never_report_success() {
    let (fb, c, _) = setup(vec![]);
    {
        let mut state = fb.state();
        state.windows.push(WindowInfo {
            handle: 0x201,
            pid: 88,
            started_at: 8801,
            title: "Unsaved document".into(),
            visible: true,
        });
        state.processes.push(ProcessInfo {
            pid: 88,
            name: "editor.exe".into(),
            started_at: 8801,
        });
        state.fail_close = true;
    }
    let window_rows = c.windows(&nc()).unwrap();
    let window_target = window_rows.lines().nth(1).unwrap().split('|').next().unwrap().to_owned();
    assert!(matches!(
        c.close_window(&window_target, &nc()),
        Err(DesktopError::Backend(_))
    ));
    assert!(fb.state().closed_windows.is_empty());

    let process_rows = c.processes(&nc()).unwrap();
    let process_target = process_rows.lines().nth(1).unwrap().split('|').next().unwrap().to_owned();
    assert!(matches!(
        c.close_process(&process_target, &nc()),
        Err(DesktopError::Backend(_))
    ));
    assert!(fb.state().closed_processes.is_empty());

    fb.state().fail_close = false;
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        c.close_process(&process_target, &cancelled),
        Err(DesktopError::Interrupted)
    );
    assert!(fb.state().closed_processes.is_empty());
}

#[test]
fn scroll_and_open_app_capabilities_are_registered_as_control_with_closed_arguments() {
    use aone_capability::catalogue::{Catalogue, Permission};
    let mut cat = Catalogue::new();
    aone_desktop::capabilities::register(&mut cat).unwrap();
    let scroll = cat.get("desktop.scroll").expect("scroll registered");
    let open = cat.get("desktop.open_app").expect("open_app registered");
    assert!(scroll.permission == Permission::Elevated && open.permission == Permission::Elevated);
    let allowed = |c: &aone_capability::catalogue::Capability, name: &str| {
        c.args.iter().find(|a| a.name == name).map(|a| a.allowed.clone()).unwrap_or_default()
    };
    assert_eq!(allowed(scroll, "direction"), vec!["up".to_owned(), "down".to_owned()]);
    assert!(allowed(open, "app").is_empty(), "open_app takes a display name, not a fixed list");
}
