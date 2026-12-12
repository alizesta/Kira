//! Kode agent loop on the ONE Harness engine (KRP-025). No second loop: `Engine::submit` owns turns,
//! budgets, approval tickets, cancellation and durable transitions. This module only supplies the two
//! ports: a text-protocol `ModelPort` and an `ActionPort` over the capability Authorizer + Broker.
use kira_capability::authorize::{Args, AuthContext, Authorizer, Decision};
use kira_capability::broker::{ExecutionBroker, Status};
use kira_harness_core::engine::{ActionOutcome, ActionPort, Call, Message, ModelPort, ModelReply};
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const OPEN: &str = "<kira_tool>";
const CLOSE: &str = "</kira_tool>";

/// Extract `<kira_tool>{"tool":..,"args":{..}}</kira_tool>` calls from model text. Returns the text
/// with the call blocks removed and the calls found; malformed blocks are reported, never run.
pub fn parse_text_calls(text: &str) -> (String, Vec<Call>, Vec<String>) {
    let (mut plain, mut calls, mut errors) = (String::new(), Vec::new(), Vec::new());
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        plain.push_str(&rest[..start]);
        let after = &rest[start + OPEN.len()..];
        let Some(end) = after.find(CLOSE) else {
            errors.push("unterminated tool block".into());
            rest = "";
            break;
        };
        match serde_json::from_str::<Value>(&after[..end]) {
            Ok(v) => match (v.get("tool").and_then(Value::as_str), v.get("args")) {
                (Some(tool), Some(args)) if args.is_object() => calls.push(Call {
                    tool: tool.to_owned(),
                    args: args.to_string(),
                }),
                _ => errors.push("tool block needs a tool name and an args object".into()),
            },
            Err(_) => errors.push("tool block is not valid JSON".into()),
        }
        rest = &after[end + CLOSE.len()..];
    }
    plain.push_str(rest);
    (plain.trim().to_owned(), calls, errors)
}

/// Model port over any text completer (the Host passes a closure over the ModelGateway).
pub struct TextModel<F: FnMut(&[Message]) -> Result<String, String>> {
    complete: F,
}

impl<F: FnMut(&[Message]) -> Result<String, String>> TextModel<F> {
    pub fn new(complete: F) -> Self {
        Self { complete }
    }
}

impl<F: FnMut(&[Message]) -> Result<String, String>> ModelPort for TextModel<F> {
    fn turn(&mut self, messages: &[Message]) -> Result<ModelReply, String> {
        let raw = (self.complete)(messages)?;
        let (text, calls, errors) = parse_text_calls(&raw);
        Ok(ModelReply {
            text,
            calls,
            errors,
            native: false,
        })
    }
}

/// Action port: every call is authorized by the one `Authorizer` and run by the one `ExecutionBroker`.
pub struct CapabilityActions<'a> {
    pub authorizer: &'a Authorizer,
    pub broker: &'a ExecutionBroker,
    pub context: AuthContext,
    pub cancel: Arc<AtomicBool>,
}

impl ActionPort for CapabilityActions<'_> {
    fn execute(&mut self, call: &Call, confirmed: bool) -> ActionOutcome {
        let args: Args = match serde_json::from_str::<Value>(&call.args) {
            Ok(Value::Object(m)) => m,
            _ => {
                return ActionOutcome::Done {
                    ok: false,
                    status: "bad_args".into(),
                    text: "arguments must be a JSON object".into(),
                }
            }
        };
        let mut decision = self.authorizer.authorize(&self.context, &call.tool, &args);
        if let Decision::RequireApproval { digest, .. } = &decision {
            if !confirmed {
                return ActionOutcome::NeedsConfirm {
                    summary: format!("{} {}", call.tool, redact_summary(&args)),
                };
            }
            // the engine verified the owner's ticket; bind the grant to exactly this digest
            self.authorizer.grant(&self.context.session_id, digest);
            decision = self.authorizer.authorize(&self.context, &call.tool, &args);
        }
        match decision {
            Decision::Allow(auth) => {
                let r = self.broker.execute(&auth, &self.cancel);
                self.authorizer.record_result(&auth, r.status == Status::Ok);
                ActionOutcome::Done {
                    ok: r.status == Status::Ok,
                    status: format!("{:?}", r.status).to_lowercase(),
                    text: r.text,
                }
            }
            Decision::RequireApproval { .. } => ActionOutcome::NeedsConfirm {
                summary: call.tool.clone(),
            },
            Decision::Deny(d) => ActionOutcome::Done {
                ok: false,
                status: "denied".into(),
                text: format!("{d:?}"),
            },
        }
    }

    fn capability(&self, tool: &str) -> String {
        match self.authorizer.catalogue().get(tool) {
            Some(c) => format!("{}:v{}:p{}", c.id, c.version, c.permission as u8),
            None => format!("unknown:{tool}"),
        }
    }
}

/// Approval summary: argument names and short values only; file contents never appear.
fn redact_summary(args: &Args) -> String {
    let mut parts: Vec<String> = args
        .iter()
        .map(|(k, v)| match (k.as_str(), v.as_str()) {
            ("content" | "old" | "new", Some(s)) => format!("{k}=<{} bytes>", s.len()),
            (_, Some(s)) => format!("{k}={}", s.chars().take(80).collect::<String>()),
            _ => format!("{k}=…"),
        })
        .collect();
    parts.sort();
    parts.join(" ")
}

/// Binds an elevated approval to the workspace state the owner was shown: `kode.run` is refused if
/// any file changed between the approval request and its confirmed execution.
pub struct FingerprintBound<A: ActionPort> {
    inner: A,
    workspace: crate::workspace::Workspace,
    approved: std::collections::HashMap<(String, String), String>,
}

const BOUND_TOOLS: [&str; 1] = ["kode.run"];

impl<A: ActionPort> FingerprintBound<A> {
    pub fn new(inner: A, workspace: crate::workspace::Workspace) -> Self {
        Self {
            inner,
            workspace,
            approved: std::collections::HashMap::new(),
        }
    }

    fn current(&self) -> Result<String, String> {
        self.workspace
            .snapshot()
            .map(|s| crate::workspace::fingerprint(&s))
            .map_err(|e| format!("{e:?}"))
    }
}

impl<A: ActionPort> ActionPort for FingerprintBound<A> {
    fn execute(&mut self, call: &Call, confirmed: bool) -> ActionOutcome {
        if !BOUND_TOOLS.contains(&call.tool.as_str()) {
            return self.inner.execute(call, confirmed);
        }
        let key = (call.tool.clone(), call.args.clone());
        let fp = match self.current() {
            Ok(fp) => fp,
            Err(e) => {
                return ActionOutcome::Done {
                    ok: false,
                    status: "denied".into(),
                    text: format!("workspace fingerprint unavailable: {e}"),
                }
            }
        };
        if confirmed {
            if self.approved.remove(&key).as_deref() != Some(fp.as_str()) {
                return ActionOutcome::Done {
                    ok: false,
                    status: "denied".into(),
                    text: "workspace changed since approval; the command was not run".into(),
                };
            }
        }
        let out = self.inner.execute(call, confirmed);
        if let ActionOutcome::NeedsConfirm { .. } = out {
            self.approved.insert(key, fp);
        }
        out
    }

    fn capability(&self, tool: &str) -> String {
        self.inner.capability(tool)
    }
}
