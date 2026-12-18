//! Desktop control tools (OPT-052) on the one Authorizer + ExecutionBroker, plus the `desktop.kill`
//! IPC command. Routine UI input follows the existing Control policy; closing a window or process is
//! Elevated and requires explicit owner approval. Without a backend (non-Windows) no tools are offered.
use crate::chat_tools::{spec_for, wire_name, Approver, CapabilityToolPort, ToolContext, ToolFactory};
use kira_chat::tools::ToolPort;
use kira_capability::authorize::{AuthContext, Authorizer};
use kira_capability::broker::ExecutionBroker;
use kira_capability::catalogue::Catalogue;
use kira_desktop::backend::DesktopBackend;
use kira_desktop::capabilities::{register, DesktopAdapter, BACKEND};
use kira_desktop::controller::{Controller, KillSwitch};
use kira_ipc::dispatch::Dispatcher;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

pub struct DesktopTools {
    controller: Option<Arc<Controller>>,
}

impl DesktopTools {
    pub fn new(backend: Option<Arc<dyn DesktopBackend>>, kill: KillSwitch) -> Self {
        Self { controller: backend.map(|b| Arc::new(Controller::new(b, kill))) }
    }
}

/// The OS backend for this platform; `None` where desktop control does not exist.
pub fn platform_backend(kill: &KillSwitch) -> Option<Arc<dyn DesktopBackend>> {
    #[cfg(windows)]
    {
        // Ctrl+Alt+Pause toggles the kill switch; if the hotkey is taken the UI button still works.
        let _ = kira_desktop::windows::spawn_kill_hotkey(kill.clone());
        Some(Arc::new(kira_desktop::windows::WindowsBackend::new(kill.clone())))
    }
    #[cfg(not(windows))]
    {
        let _ = kill;
        None
    }
}

fn describe(id: &str) -> String {
    let base = format!("Desktop capability {id} (read-only observations are allowed; every Windows mutation requires explicit owner approval)");
    let hint = match id {
        "desktop.click" => {
            ". Target an element from desktop_snapshot by name, optionally role and 1-based ordinal; \
             never click by raw coordinates (x,y are only checked against the named target)"
        }
        "desktop.type" => {
            ". Target an element from desktop_snapshot by name, optionally role and 1-based ordinal"
        }
        "desktop.scroll" => ". direction up or down, amount 1-10 notches (default 3); needs no snapshot",
        "desktop.discover_apps" => ". Read-only, bounded discovery of installed applications from trusted Windows Start Menu shortcuts; optional query filters by the user-requested app name. Always call this before launching an application; pass the user-specified app name as query when available. It returns opaque target_id values and display names, not executable paths; duplicate display names remain separate so ambiguity can be resolved.",
        "desktop.launch_discovered_app" => ". Requires explicit owner approval for this exact application. Pass the exact app_name and target_id from the latest desktop.discover_apps result. Preserve duplicate names as ambiguous and ask the user to choose. Discover first, resolve ambiguity, request approval, launch, then verify with fresh desktop.processes/desktop.windows. Never pass executable paths or command arguments.",
        "desktop.open_app" => ". Legacy fixed fast path for notepad, calculator, explorer, paint, downloads and documents; owner approval is required.",

        "desktop.processes" => ". Lists bounded process metadata in the current interactive Windows session; no command line or memory is exposed",
        "desktop.windows" => ". Lists bounded top-level windows with opaque target IDs, process IDs, visibility and bounded titles",
        "desktop.activate_window" => ". Activates only a target_id returned by the latest desktop.windows observation",
        "desktop.close_window" => ". Requires explicit owner approval. Gracefully sends WM_CLOSE to a target_id from the latest desktop.windows observation and verifies that exact window disappears; never force-kills",
        "desktop.close_process" => ". Requires explicit owner approval. Gracefully closes a process selected by target_id from the latest desktop.processes observation; verifies actual exit and never force-kills",
        _ => "",
    };
    base + hint
}

impl ToolFactory for DesktopTools {
    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        if ctx.character != "kira" || self.controller.is_none() {
            return None;
        }
        Some(concat!(
            "For any request to open or start an installed application, do not assume a fixed allowlist. ",
            "First call desktop_discover_apps with a query derived from the requested app name when one is given; otherwise enumerate without a query. Match the intended app against returned display names. ",
            "If multiple apps plausibly match, ask the user to clarify. Then call desktop_launch_discovered_app ",
            "with the exact returned app_name and matching opaque target_id; the Host displays app_name in the approval prompt. Launching is an externally visible Windows action and ",
            "requires explicit owner approval; never claim it ran before approval. After approval, call fresh ",
            "desktop_processes and desktop_windows observations to verify the application appeared. If absent, ",
            "report the actual launch/verification failure. Never run a shell command or invent a fallback."
        ).into())
    }

    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        let controller = self.controller.as_ref()?;
        if ctx.character != "kira" {
            return None;
        }
        let mut cat = Catalogue::new();
        register(&mut cat).ok()?;
        let mut specs = Vec::new();
        let mut names = HashMap::new();
        for cap in cat.list() {
            let mut spec = spec_for(cap);
            spec.description = describe(&cap.id);
            names.insert(wire_name(&cap.id), cap.id.clone());
            specs.push(spec);
        }
        specs.sort_by(|a, b| a.name.cmp(&b.name));
        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        if !broker.register(BACKEND, Arc::new(DesktopAdapter::new(Arc::clone(controller)))) {
            return None;
        }
        Some(Box::new(CapabilityToolPort {
            authorizer: Authorizer::new(cat, 3),
            broker,
            context: AuthContext {
                character_id: ctx.character,
                session_id: ctx.session,
                run_id: ctx.run_id,
                workspace: None,
                user_text: ctx.user_text,
            },
            cancel: ctx.cancel,
            approve,
            specs,
            names,
            observation_cache: ctx.observation_cache,
        }))
    }
}

/// `desktop.kill {engaged?: bool}`: trips (default) or clears the user interrupt.
pub fn register_ipc(d: &mut Dispatcher, kill: KillSwitch) -> Result<(), String> {
    d.register(
        "desktop.kill",
        Box::new(move |r| {
            let engaged = r.payload.get("engaged").and_then(|v| v.as_bool()).unwrap_or(true);
            if engaged {
                kill.trip();
            } else {
                kill.reset();
            }
            Ok(json!({"engaged": kill.tripped()}))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_desktop::fake::FakeBackend;
    use std::sync::atomic::AtomicBool;

    fn ctx() -> ToolContext {
        ToolContext::new(
            "kira".into(),
            "s".into(),
            "r".into(),
            "click the Save button".into(),
            Arc::new(AtomicBool::new(false)),
        )
    }

    #[test]
    fn discovered_app_launch_requires_and_respects_explicit_owner_approval() {
        use kira_chat::gateway::ToolCall;
        use kira_desktop::backend::AppLaunchTarget;
        use serde_json::json;
        use std::sync::Mutex;

        let backend = FakeBackend::default();
        backend.state().discovered_apps.push(AppLaunchTarget {
            display_name: "Steam".into(),
            locator: "trusted-start-menu-shortcut".into(),
        });
        let summaries = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&summaries);
        let tools = DesktopTools::new(Some(Arc::new(backend.clone())), KillSwitch::default());
        let port = tools.open(ctx(), Arc::new(move |summary| {
            captured.lock().unwrap_or_else(|e| e.into_inner()).push(summary.to_owned());
            true
        })).expect("desktop tools");
        let cancel = AtomicBool::new(false);
        let discovery = port.execute(&ToolCall {
            id: "discover".into(),
            name: "desktop_discover_apps".into(),
            arguments: json!({"query": "Steam"}),
        }, &cancel);
        assert!(!discovery.is_error);
        let target_id = discovery.text.lines().find(|line| line.ends_with("|Steam"))
            .and_then(|line| line.split('|').next()).expect("opaque Steam target").to_owned();
        let launch = port.execute(&ToolCall {
            id: "launch".into(),
            name: "desktop_launch_discovered_app".into(),
            arguments: json!({"target_id": target_id, "app_name": "Steam"}),
        }, &cancel);
        assert!(!launch.is_error, "{}", launch.text);
        assert_eq!(backend.state().launched_apps, vec!["Steam".to_owned()]);
        assert_eq!(summaries.lock().unwrap_or_else(|e| e.into_inner()).len(), 1, "launch must request owner approval exactly once");
        assert!(summaries.lock().unwrap_or_else(|e| e.into_inner())[0].contains("app_name=Steam"), "approval must identify the app by display name");

        let denied_backend = FakeBackend::default();
        denied_backend.state().discovered_apps.push(AppLaunchTarget {
            display_name: "Steam".into(),
            locator: "trusted-start-menu-shortcut".into(),
        });
        let denied_tools = DesktopTools::new(Some(Arc::new(denied_backend.clone())), KillSwitch::default());
        let denied_port = denied_tools.open(ctx(), Arc::new(|_| false)).expect("desktop tools");
        let discovery = denied_port.execute(&ToolCall {
            id: "discover".into(),
            name: "desktop_discover_apps".into(),
            arguments: json!({"query": "Steam"}),
        }, &cancel);
        let target_id = discovery.text.lines().find(|line| line.ends_with("|Steam"))
            .and_then(|line| line.split('|').next()).expect("opaque Steam target").to_owned();
        let denied = denied_port.execute(&ToolCall {
            id: "launch".into(),
            name: "desktop_launch_discovered_app".into(),
            arguments: json!({"target_id": target_id, "app_name": "Steam"}),
        }, &cancel);
        assert!(denied.is_error);
        assert!(denied_backend.state().launched_apps.is_empty(), "denial must prevent the OS action");
    }

    #[test]
    fn no_backend_means_no_tools() {
        let t = DesktopTools::new(None, KillSwitch::default());
        assert!(t.open(ctx(), Arc::new(|_| true)).is_none());
    }

    #[test]
    fn backend_exposes_typed_tools_and_other_characters_get_none() {
        let t = DesktopTools::new(Some(Arc::new(FakeBackend::default())), KillSwitch::default());
        let port = t.open(ctx(), Arc::new(|_| false)).expect("tools");
        let names: Vec<String> = port.specs().into_iter().map(|s| s.name).collect();
        assert_eq!(names, [
            "desktop_activate_window",
            "desktop_click",
            "desktop_close_process",
            "desktop_close_window",
            "desktop_discover_apps",
            "desktop_drag",
            "desktop_key",
            "desktop_launch_discovered_app",
            "desktop_open_app",
            "desktop_processes",
            "desktop_scroll",
            "desktop_snapshot",
            "desktop_type",
            "desktop_windows",
        ]);
        let mut other = ctx();
        other.character = "ren".into();
        assert!(t.open(other, Arc::new(|_| true)).is_none());
    }

    #[test]
    fn process_and_window_tools_are_exposed_with_read_control_boundary() {
        let t = DesktopTools::new(Some(Arc::new(FakeBackend::default())), KillSwitch::default());
        let port = t.open(ctx(), Arc::new(|_| true)).expect("tools");
        let names: Vec<String> = port.specs().into_iter().map(|s| s.name).collect();
        for name in ["desktop_processes", "desktop_windows"] {
            assert!(names.iter().any(|candidate| candidate == name));
        }
        for name in ["desktop_activate_window", "desktop_close_window", "desktop_close_process"] {
            assert!(names.iter().any(|candidate| candidate == name));
        }
    }

    #[test]
    fn desktop_guidance_requires_discovery_approval_and_post_launch_verification() {
        let tools = DesktopTools::new(Some(Arc::new(FakeBackend::default())), KillSwitch::default());
        let guidance = tools.system_guidance(&ctx()).expect("desktop guidance");
        assert!(guidance.contains("desktop_discover_apps"));
        assert!(guidance.contains("desktop_launch_discovered_app"));
        assert!(guidance.contains("explicit owner approval"));
        assert!(guidance.contains("desktop_processes"));
        assert!(guidance.contains("desktop_windows"));
        assert!(describe("desktop.launch_discovered_app").contains("app_name"));
    }

    #[test]
    fn click_description_forbids_raw_coordinates() {
        assert!(describe("desktop.click").contains("never click by raw coordinates"));
        assert!(describe("desktop.type").contains("ordinal"));
    }
}
