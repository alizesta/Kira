//! Typed capabilities. Every OS mutation is `Elevated` and requires explicit owner approval;
//! the model cannot approve itself.
use crate::controller::{Controller, DesktopError};
use crate::raw::RawInput;
use kira_capability::authorize::Args;
use kira_capability::broker::{Adapter, AdapterError};
use kira_capability::catalogue::{
    ArgSpec, ArgType, Capability, Catalogue, CatalogueError, Permission,
};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub const BACKEND: &str = "desktop";

fn cap(id: &str, p: Permission, args: Vec<ArgSpec>, kw: &[&str]) -> Capability {
    let mut c = Capability::new(id, p, BACKEND);
    c.domain = "desktop".into();
    c.args = args;
    c.external = p == Permission::Read; // on-screen text is somebody else's content
    c.intent_keywords = kw.iter().map(|s| (*s).to_owned()).collect();
    c
}

pub fn register(cat: &mut Catalogue) -> Result<(), CatalogueError> {
    let s = |n: &str, req: bool| {
        let mut a = ArgSpec::new(n, ArgType::Str, req);
        a.max_len = if n == "text" { 500 } else { 200 };
        a
    };
    let i = |n: &str| ArgSpec::new(n, ArgType::Int, false);
    let ri = |n: &str| ArgSpec::new(n, ArgType::Int, true);
    cat.register(cap(
        "desktop.snapshot",
        Permission::Read,
        vec![i("expected_hwnd"), i("expected_pid")],
        &[],
    ))?;
    cat.register(cap(
        "desktop.click",
        Permission::Elevated,
        vec![
            s("name", true),
            s("role", false),
            i("ordinal"),
            i("x"),
            i("y"),
        ],
        &[],
    ))?;
    cat.register(cap(
        "desktop.key",
        Permission::Elevated,
        vec![s("key", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.drag",
        Permission::Elevated,
        vec![s("from", true), s("to", true)],
        &[],
    ))?;
    let mut direction = s("direction", true);
    direction.allowed = vec!["up".into(), "down".into()];
    cat.register(cap(
        "desktop.scroll",
        Permission::Elevated,
        vec![direction, i("amount")],
        &[],
    ))?;
    // One public launcher replaces the old fixed allowlist and the separate
    // discover/launch model tools. Discovery remains internal and read-only; this
    // single externally visible operation is approval-gated before any OS action.
    cat.register(cap(
        "desktop.open_app",
        Permission::Elevated,
        vec![s("app", true)],
        &[],
    ))?;
    cat.register(cap("desktop.processes", Permission::Read, vec![], &[]))?;
    cat.register(cap("desktop.windows", Permission::Read, vec![], &[]))?;
    cat.register(cap(
        "desktop.activate_window",
        Permission::Elevated,
        vec![s("target_id", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.close_window",
        Permission::Elevated,
        vec![s("target_id", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.close_process",
        Permission::Elevated,
        vec![s("target_id", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.type",
        Permission::Elevated,
        vec![
            s("name", true),
            s("role", false),
            i("ordinal"),
            s("text", true),
        ],
        &[],
    ))?;
    // Absolute-coordinate screen control (see `raw`): every action is Elevated and owner-approved.
    cat.register(cap("desktop.screen", Permission::Read, vec![], &[]))?;
    cat.register(cap("desktop.scan", Permission::Read, vec![], &[]))?;
    cat.register(cap(
        "desktop.mouse_move",
        Permission::Elevated,
        vec![ri("x"), ri("y"), i("duration_ms")],
        &[],
    ))?;
    let mut button = s("button", false);
    button.allowed = vec!["left".into(), "right".into(), "middle".into()];
    cat.register(cap(
        "desktop.mouse_click",
        Permission::Elevated,
        vec![ri("x"), ri("y"), button, i("count")],
        &[],
    ))?;
    cat.register(cap(
        "desktop.mouse_drag",
        Permission::Elevated,
        vec![ri("from_x"), ri("from_y"), ri("to_x"), ri("to_y")],
        &[],
    ))?;
    cat.register(cap(
        "desktop.mouse_path",
        Permission::Elevated,
        vec![s("path", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.key_combo",
        Permission::Elevated,
        vec![s("keys", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.type_text",
        Permission::Elevated,
        vec![s("text", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.open_and_type",
        Permission::Elevated,
        vec![s("app", true), s("text", true)],
        &[],
    ))
}

pub struct DesktopAdapter {
    ctl: Arc<Controller>,
    raw: Option<Arc<RawInput>>,
}

impl DesktopAdapter {
    pub fn new(ctl: Arc<Controller>) -> Self {
        Self { ctl, raw: None }
    }

    /// Enables the absolute-coordinate screen tools; without it they report `Unavailable`.
    pub fn with_raw(mut self, raw: Arc<RawInput>) -> Self {
        self.raw = Some(raw);
        self
    }

    fn raw(&self) -> Result<&RawInput, AdapterError> {
        self.raw.as_deref().ok_or(AdapterError::Unavailable)
    }
}

fn int(args: &Args, k: &str) -> Result<i64, AdapterError> {
    args.get(k)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AdapterError::Failed(format!("missing or invalid {k}")))
}

fn arg<'a>(args: &'a Args, k: &str) -> Option<&'a str> {
    args.get(k).and_then(|v| v.as_str())
}

fn ordinal(args: &Args) -> Result<Option<usize>, AdapterError> {
    let Some(v) = args.get("ordinal") else {
        return Ok(None);
    };
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
        .map(Some)
        .ok_or_else(|| AdapterError::Failed("ordinal must be a positive integer".into()))
}

fn point(args: &Args) -> Result<Option<(i64, i64)>, AdapterError> {
    match (args.get("x"), args.get("y")) {
        (None, None) => Ok(None),
        (Some(x), Some(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(x), Some(y)) => Ok(Some((x, y))),
            _ => Err(AdapterError::Failed(DesktopError::RawCoordinates.message())),
        },
        _ => Err(AdapterError::Failed(DesktopError::RawCoordinates.message())),
    }
}

impl Adapter for DesktopAdapter {
    fn execute(
        &self,
        capability: &str,
        args: &Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        let need =
            |k: &str| arg(args, k).ok_or_else(|| AdapterError::Failed(format!("missing {k}")));
        let r = match capability {
            "desktop.snapshot" => {
                let hwnd = args.get("expected_hwnd").and_then(|v| v.as_u64());
                let pid = args
                    .get("expected_pid")
                    .and_then(|v| v.as_u64())
                    .and_then(|v| u32::try_from(v).ok());
                match (args.get("expected_hwnd"), args.get("expected_pid"), hwnd, pid) {
                    (None, None, _, _) => self.ctl.snapshot().map_err(|error| AdapterError::Failed(error.message())),
                    (Some(_), Some(_), Some(hwnd), Some(pid)) if hwnd > 0 && pid > 0 =>
                        self.ctl.snapshot_expected(Some((hwnd, pid))).map_err(|error| AdapterError::Failed(error.message())),
                    _ => return Err(AdapterError::Failed("expected_hwnd and expected_pid must be supplied together as positive integers".into())),
                }
            }
            "desktop.click" => self
                .ctl
                .click_target(
                    need("name")?,
                    arg(args, "role"),
                    ordinal(args)?,
                    point(args)?,
                    cancel,
                )
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.type" => self
                .ctl
                .type_target(
                    need("name")?,
                    arg(args, "role"),
                    ordinal(args)?,
                    need("text")?,
                    cancel,
                )
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.scroll" => {
                let amount = match args.get("amount") {
                    None => 3,
                    Some(v) => v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| AdapterError::Failed(DesktopError::BadScroll.message()))?,
                };
                self.ctl
                    .scroll(need("direction")?, amount, cancel)
                    .map_err(|error| AdapterError::Failed(error.message()))
            }
            "desktop.open_app" => self
                .ctl
                .open_app(need("app")?, cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.open_and_type" => {
                let (app, text) = (need("app")?, need("text")?);
                let raw = self.raw()?;
                self.ctl
                    .open_app(app, cancel)
                    .map_err(|error| AdapterError::Failed(error.message()))?;
                let result = self
                    .ctl
                    .wait_for_app_foreground(app, std::time::Duration::from_secs(8), cancel)
                    .and_then(|()| raw.type_text(text, cancel))
                    .map_err(|error| {
                        AdapterError::Failed(format!("{app} was opened, but: {}", error.message()))
                    });
                self.ctl.invalidate_observation();
                result
            }
            "desktop.processes" => self
                .ctl
                .processes(cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.windows" => self
                .ctl
                .windows(cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.activate_window" => self
                .ctl
                .activate_window(need("target_id")?, cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.close_window" => self
                .ctl
                .close_window(need("target_id")?, cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.close_process" => self
                .ctl
                .close_process(need("target_id")?, cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.key" => self
                .ctl
                .press_key(need("key")?, cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.drag" => self
                .ctl
                .drag(need("from")?, need("to")?, cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.screen" => self
                .raw()?
                .screen()
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.scan" => self
                .ctl
                .scan(cancel)
                .map_err(|error| AdapterError::Failed(error.message())),
            "desktop.mouse_move" => {
                let duration_ms = args
                    .get("duration_ms")
                    .map(|value| {
                        value.as_i64().ok_or_else(|| {
                            AdapterError::Failed(
                                "duration_ms must be an integer between 60 and 2000".into(),
                            )
                        })
                    })
                    .transpose()?;
                let result = self
                    .raw()?
                    .move_pointer(int(args, "x")?, int(args, "y")?, duration_ms, cancel)
                    .map_err(|error| AdapterError::Failed(error.message()));
                if result.is_ok() {
                    self.ctl.invalidate_observation();
                }
                result
            }
            "desktop.mouse_click" => {
                let count = match args.get("count") {
                    None => 1,
                    Some(v) => v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| AdapterError::Failed("count must be 1 to 3".into()))?,
                };
                let result = self
                    .raw()?
                    .click_at(
                        int(args, "x")?,
                        int(args, "y")?,
                        arg(args, "button").unwrap_or("left"),
                        count,
                        cancel,
                    )
                    .map_err(|error| AdapterError::Failed(error.message()));
                if result.is_ok() {
                    self.ctl.invalidate_observation();
                }
                result
            }
            "desktop.mouse_drag" => {
                let result = self
                    .raw()?
                    .drag_between(
                        (int(args, "from_x")?, int(args, "from_y")?),
                        (int(args, "to_x")?, int(args, "to_y")?),
                        cancel,
                    )
                    .map_err(|error| AdapterError::Failed(error.message()));
                if result.is_ok() {
                    self.ctl.invalidate_observation();
                }
                result
            }
            "desktop.mouse_path" => {
                let result = self
                    .raw()?
                    .draw_path(need("path")?, cancel)
                    .map_err(|error| AdapterError::Failed(error.message()));
                if result.is_ok() {
                    self.ctl.invalidate_observation();
                }
                result
            }
            "desktop.key_combo" => {
                let result = self
                    .raw()?
                    .key_combo(need("keys")?, cancel)
                    .map_err(|error| AdapterError::Failed(error.message()));
                if result.is_ok() {
                    self.ctl.invalidate_observation();
                }
                result
            }
            "desktop.type_text" => {
                let result = self
                    .raw()?
                    .type_text(need("text")?, cancel)
                    .map_err(|error| AdapterError::Failed(error.message()));
                if result.is_ok() {
                    self.ctl.invalidate_observation();
                }
                result
            }
            _ => return Err(AdapterError::Unavailable),
        };
        r
    }
}
