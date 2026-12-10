//! Kode task runner for the Host (KRP-025): one Harness `Engine` run per task, the model reached through
//! the same gateway + route policy as chat, tools executed only through the capability Authorizer and the
//! one ExecutionBroker. The caller supplies the owner's approval decision; nothing elevated runs without it.
use crate::chat::Planner;
use kira_capability::authorize::{AuthContext, Authorizer};
use kira_capability::broker::ExecutionBroker;
use kira_capability::catalogue::Catalogue;
use kira_chat::context::Message as ChatMessage;
use kira_chat::gateway::{ModelGateway, ModelRequest, Outcome};
use kira_harness_core::engine::{Engine, Limits, Message, Ports, RunRequest};
use kira_harness_core::store::RunStore;
use kira_harness_core::Status;
use kira_kode::agent::{CapabilityActions, TextModel};
use kira_kode::capabilities::{register, KodeAdapter, BACKEND};
use kira_kode::workspace::Workspace;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SYSTEM: &str = "You are Kode, a careful software engineer working inside one workspace. \
To act, reply with ONE block: <kira_tool>{\"tool\":\"NAME\",\"args\":{...}}</kira_tool>. \
Tools: kode.read{path}, kode.write{path,content}, kode.replace{path,old,new}, kode.run{command} \
(python -m unittest|pytest|compileall|py_compile ..., cargo check|test|clippy|fmt). \
Read before you change. After a tool result, continue or give your final answer in plain text.";

pub struct KodeTask {
    pub run_id: String,
    pub character: String,
    pub session: String,
    pub workspace: PathBuf,
    pub task: String,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KodeOutcome {
    Completed(String),
    Declined,
    Cancelled,
    Failed(String),
}

pub struct KodeService {
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    store: RunStore,
}

impl KodeService {
    pub fn open(
        data_dir: &Path,
        gateway: Arc<ModelGateway>,
        planner: Arc<Planner>,
    ) -> Result<Self, String> {
        let store = RunStore::open(&data_dir.join("kode_runs.sqlite3")).map_err(|e| format!("{e:?}"))?;
        Ok(Self { gateway, planner, store })
    }

    /// Runs one task to a terminal state. `approve(summary)` is asked for every elevated action.
    pub fn run(&self, t: &KodeTask, approve: &mut dyn FnMut(&str) -> bool) -> KodeOutcome {
        let workspace = match Workspace::open(&t.workspace) {
            Ok(w) => w,
            Err(_) => return KodeOutcome::Failed("workspace is not usable".into()),
        };
        let mut cat = Catalogue::new();
        if register(&mut cat).is_err() {
            return KodeOutcome::Failed("capabilities could not be registered".into());
        }
        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        broker.register(BACKEND, Arc::new(KodeAdapter::new(workspace)));
        let authorizer = Authorizer::new(cat, 1);
        let gateway = Arc::clone(&self.gateway);
        let planner = Arc::clone(&self.planner);
        let character = t.character.clone();
        let cancel = Arc::clone(&t.cancel);
        let mut model = TextModel::new(move |messages: &[Message]| {
            let plan = planner(&character);
            if plan.is_empty() {
                return Err("no model route is available".to_owned());
            }
            let mut system = SYSTEM.to_owned();
            let mut chat = Vec::new();
            for m in messages {
                if m.role == "system" {
                    system.push_str("\n\n");
                    system.push_str(&m.content);
                } else {
                    chat.push(ChatMessage {
                        role: if m.role == "assistant" { "assistant" } else { "user" }.into(),
                        content: m.content.clone(),
                        images: vec![],
                    });
                }
            }
            let request = ModelRequest {
                system_prompt: system,
                messages: chat,
                repeatable: false,
                timeout: Duration::from_secs(120),
            };
            match gateway.run(&plan, &request, &cancel, &mut |_| {}).0 {
                Outcome::Completed { text, .. } => Ok(text),
                _ => Err("the model did not answer".to_owned()),
            }
        });
        let mut actions = CapabilityActions {
            authorizer: &authorizer,
            broker: &broker,
            context: AuthContext {
                character_id: t.character.clone(),
                session_id: t.session.clone(),
                run_id: t.run_id.clone(),
                workspace: Some(t.workspace.to_string_lossy().into_owned()),
                user_text: t.task.clone(),
            },
            cancel: Arc::clone(&t.cancel),
        };
        let base = Instant::now();
        let mut n = 0u32;
        let mut engine = Engine {
            store: &self.store,
            policy_version: "kode1".into(),
            now_unix: Box::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0)
            }),
            mono: Box::new(move || base + base.elapsed()),
            nonce: Box::new(move || {
                n += 1;
                format!("{}-{n}", std::process::id())
            }),
        };
        let req = RunRequest {
            run_id: t.run_id.clone(),
            character: t.character.clone(),
            text: t.task.clone(),
            policy_version: "kode1".into(),
            session: t.session.clone(),
            conversation: String::new(),
            profile: "kode".into(),
            allowed: Some(vec!["kode.read".into(), "kode.write".into(), "kode.replace".into(), "kode.run".into()]),
            triage: false,
            escalate_on: vec![],
        };
        let limits = Limits { max_turns: 12, max_active: Duration::from_secs(600) };
        let cancel_flag = &*t.cancel;
        let mut st = match engine.submit(
            &req,
            limits,
            &mut Ports { model: &mut model, actions: &mut actions, cancel: cancel_flag },
        ) {
            Ok(s) => s,
            Err(e) => return KodeOutcome::Failed(format!("{e:?}")),
        };
        loop {
            match st.status {
                Status::Paused => {
                    let summary = st.pending.as_ref().map(|p| p.summary.clone()).unwrap_or_default();
                    let yes = !cancel_flag.load(Ordering::Acquire) && approve(&summary);
                    if let Err(e) = engine.resume(
                        &mut st,
                        yes,
                        false,
                        &mut Ports { model: &mut model, actions: &mut actions, cancel: cancel_flag },
                    ) {
                        return KodeOutcome::Failed(format!("{e:?}"));
                    }
                    if !yes && st.status == Status::Paused {
                        return KodeOutcome::Declined;
                    }
                }
                Status::Completed => return KodeOutcome::Completed(st.output),
                Status::Cancelled => return KodeOutcome::Cancelled,
                other => return KodeOutcome::Failed(format!("{other:?}: {}", st.error)),
            }
        }
    }
}
