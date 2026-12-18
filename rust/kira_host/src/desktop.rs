//! Desktop control tools (OPT-052) on the one Authorizer + ExecutionBroker, plus the `desktop.kill`
//! IPC command. Mutating capabilities are `Control`, so the owner's approval is required; the model
//! cannot approve itself. Without a backend (non-Windows) no tools are offered.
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
    let base = format!("Desktop control {id} (acts need owner approval)");
    let hint = match id {
        "desktop.click" => {
            ". Target an element from desktop_snapshot by name, optionally role and 1-based ordinal; \
             never click by raw coordinates (x,y are only checked against the named target)"
        }
        "desktop.type" => {
            ". Target an element from desktop_snapshot by name, optionally role and 1-based ordinal"
        }
        "desktop.scroll" => ". direction up or down, amount 1-10 notches (default 3); needs no snapshot",
        "desktop.open_app" => ". Opens only a fixed list: notepad, calculator, explorer, paint, downloads, documents",
        _ => "",
    };
    base + hint
}

impl ToolFactory for DesktopTools {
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
    fn no_backend_means_no_tools() {
        let t = DesktopTools::new(None, KillSwitch::default());
        assert!(t.open(ctx(), Arc::new(|_| true)).is_none());
    }

    #[test]
    fn backend_exposes_typed_tools_and_other_characters_get_none() {
        let t = DesktopTools::new(Some(Arc::new(FakeBackend::default())), KillSwitch::default());
        let port = t.open(ctx(), Arc::new(|_| false)).expect("tools");
        let names: Vec<String> = port.specs().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["desktop_click", "desktop_drag", "desktop_key", "desktop_open_app", "desktop_scroll", "desktop_snapshot", "desktop_type"]);
        let mut other = ctx();
        other.character = "ren".into();
        assert!(t.open(other, Arc::new(|_| true)).is_none());
    }

    #[test]
    fn click_description_forbids_raw_coordinates() {
        assert!(describe("desktop.click").contains("never click by raw coordinates"));
        assert!(describe("desktop.type").contains("ordinal"));
    }
}
