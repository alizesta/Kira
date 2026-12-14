//! `session.*`, `character.*` and `chat.cancel_request` handlers.
use kira_app::cancel::RequestRegistry;
use kira_app::character_profiles::{
    CharacterProfile, CharacterProfileHandle, CharacterProfilePatch, CharacterProfileRepository,
    ProfileDataCleaner, ProfileError,
};
use kira_app::session::{
    CharacterSessionCoordinator, CharacterSessionError, IdentityError, SessionContext,
    SessionHandle, SessionRequestCanceller,
};
use kira_core::kernel::{ConversationId, RequestId, SessionId};
use kira_core::CharacterId;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn bad(msg: &str) -> IpcError {
    IpcError::new("invalid_argument", msg, true)
}

/// Unknown and foreign are deliberately indistinguishable.
fn identity(e: IdentityError) -> IpcError {
    match e {
        IdentityError::NotFound | IdentityError::UnknownCharacter => {
            IpcError::new("invalid_argument", "Unknown session or character", true)
        }
        IdentityError::SessionExists | IdentityError::CharacterBusy => IpcError::new(
            "invalid_argument",
            "This character already has a live session",
            true,
        ),
        IdentityError::ConversationTaken => IpcError::new(
            "invalid_argument",
            "This conversation is already open in another session",
            true,
        ),
        IdentityError::RuntimeUnavailable => {
            IpcError::new("feature_unavailable", "The runtime is not ready", true)
        }
    }
}

fn profile(e: ProfileError) -> IpcError {
    match e {
        ProfileError::UnknownProfile => bad("Unknown character"),
        ProfileError::NotReady | ProfileError::LockPoisoned => {
            IpcError::new("feature_unavailable", "The runtime is not ready", true)
        }
        _ => IpcError::new("internal_error", "Internal error", true),
    }
}

fn s<'a>(r: &'a CommandRequest, key: &str) -> Result<&'a str, IpcError> {
    r.payload
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing field"))
}

fn character(r: &CommandRequest) -> Result<CharacterId, IpcError> {
    CharacterId::new(s(r, "character_id")?.to_string()).map_err(|_| bad("Invalid character"))
}

fn ctx_json(c: &SessionContext) -> Value {
    json!({"session_id": c.session.as_str(), "character_id": c.character.as_str(),
           "conversation_id": c.conversation.as_ref().map(|x| x.as_str())})
}

fn profile_json(p: &CharacterProfile, active: bool) -> Value {
    json!({"id": p.id, "name": p.name, "description": p.description, "notes": p.notes,
           "system_prompt": p.system_prompt, "traits": p.traits, "built_in": p.built_in, "active": active})
}

pub struct Ids(AtomicU64);

impl Ids {
    pub fn new() -> Self {
        Self(AtomicU64::new(0))
    }
    fn next(&self) -> String {
        format!("sess-{}", self.0.fetch_add(1, Ordering::SeqCst) + 1)
    }
}

impl Default for Ids {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) struct RequestRegistryCanceller(pub(crate) Arc<RequestRegistry>);

impl SessionRequestCanceller for RequestRegistryCanceller {
    fn cancel_requests(&self, requests: &[RequestId]) {
        for request in requests {
            let _ = self.0.cancel(request);
        }
    }
}

pub fn register<R, C>(
    d: &mut Dispatcher,
    profiles: CharacterProfileHandle<R, C>,
    sessions: SessionHandle,
    requests: Arc<RequestRegistry>,
) -> Result<(), String>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    register_with_stop_hook(d, profiles, sessions, requests, None)
}

/// Extra work for `coding.stop`: cancel Kode runs of the session; returns how many were running.
pub type StopHook = Arc<dyn Fn(&str) -> usize + Send + Sync>;

pub fn register_with_stop_hook<R, C>(
    d: &mut Dispatcher,
    profiles: CharacterProfileHandle<R, C>,
    sessions: SessionHandle,
    requests: Arc<RequestRegistry>,
    stop_hook: Option<StopHook>,
) -> Result<(), String>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    let ids = Arc::new(Ids::new());

    let (sh, ids2) = (sessions.clone(), ids.clone());
    d.register(
        "session.create",
        Box::new(move |r| {
            let ch = character(r)?;
            let id = SessionId::new(ids2.next())
                .map_err(|_| IpcError::new("internal_error", "Internal error", true))?;
            let ctx = sh.open(&ch, id).map_err(identity)?;
            Ok(ctx_json(&ctx))
        }),
    )?;

    let sh = sessions.clone();
    d.register("session.list", Box::new(move |_| {
        let (list, focused) = (
            sh.with(|m| Ok(m.list())).map_err(identity)?,
            sh.focused().map_err(identity)?,
        );
        Ok(json!({"sessions": list.iter().map(ctx_json).collect::<Vec<_>>(), "focused": focused.map(|f| f.as_str().to_string())}))
    }))?;

    let sh = sessions.clone();
    d.register(
        "session.activate",
        Box::new(move |r| {
            let scope = SessionContext {
                character: character(r)?,
                session: SessionId::new(s(r, "session_id")?.to_string())
                    .map_err(|_| bad("Invalid session"))?,
                conversation: None,
            };
            sh.authorize(&scope).map_err(identity)?;
            let ctx = match r.payload.get("conversation_id").and_then(Value::as_str) {
                Some(c) => sh
                    .bind_conversation(
                        &scope,
                        ConversationId::new(c.to_string())
                            .map_err(|_| bad("Invalid conversation"))?,
                    )
                    .map_err(identity)?,
                None => scope.clone(),
            };
            sh.focus(&scope.session).map_err(identity)?;
            let ctx = sh
                .authorize(&SessionContext {
                    conversation: None,
                    ..ctx
                })
                .map_err(identity)?;
            Ok(ctx_json(&ctx))
        }),
    )?;

    let (sh, reg) = (sessions.clone(), requests.clone());
    d.register(
        "session.close",
        Box::new(move |r| {
            let scope = SessionContext {
                character: character(r)?,
                session: SessionId::new(s(r, "session_id")?.to_string())
                    .map_err(|_| bad("Invalid session"))?,
                conversation: None,
            };
            let cancelled = sh.close(&scope).map_err(identity)?;
            // exactly this session's requests, nobody else's
            for id in &cancelled {
                let _ = reg.cancel(id);
            }
            Ok(json!({"closed": true, "cancelled_requests": cancelled.len()}))
        }),
    )?;

    let (pr, sh) = (profiles.clone(), sessions.clone());
    d.register("character.list", Box::new(move |_| {
        let _ = &sh;
        let (list, active) = pr.with(|st| Ok((st.list(), st.active_id().to_string()))).map_err(profile)?;
        Ok(json!({"characters": list.iter().map(|c| profile_json(c, c.id == active)).collect::<Vec<_>>()}))
    }))?;

    let pr = profiles.clone();
    d.register(
        "character.get",
        Box::new(move |r| {
            let id = s(r, "character_id")?.to_string();
            let (found, active) = pr
                .with(|st| Ok((st.get(&id), st.active_id().to_string())))
                .map_err(profile)?;
            let c = found.ok_or_else(|| bad("Unknown character"))?;
            Ok(profile_json(&c, c.id == active))
        }),
    )?;

    let coordinator = Arc::new(CharacterSessionCoordinator::new(
        profiles.clone(),
        sessions.clone(),
    ));
    let pr2 = profiles.clone();
    d.register(
        "character.create",
        Box::new(move |r| {
            let name = s(r, "name")?.to_string();
            let desc = r
                .payload
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let prompt = r
                .payload
                .get("prompt")
                .and_then(Value::as_str)
                .map(String::from);
            let created = coordinator
                .create_profile(&name, &desc)
                .map_err(|error| match error {
                    CharacterSessionError::Profile(error) => profile(error),
                    CharacterSessionError::Identity(error) => identity(error),
                })?;
            let created = match prompt {
                Some(value) => pr2
                    .with(|st| {
                        st.update(
                            &created.id,
                            CharacterProfilePatch {
                                system_prompt: Some(value),
                                ..Default::default()
                            },
                        )
                    })
                    .map_err(profile)?,
                None => created,
            };
            Ok(profile_json(&created, false))
        }),
    )?;
    let pr2 = profiles.clone();
    d.register(
        "character.update",
        Box::new(move |r| {
            let id = s(r, "character_id")?.to_string();
            let get = |k: &str| r.payload.get(k).and_then(Value::as_str).map(String::from);
            let patch = CharacterProfilePatch {
                name: get("name"),
                description: get("description"),
                system_prompt: get("prompt"),
                ..Default::default()
            };
            let (c, active) = pr2
                .with(|st| Ok((st.update(&id, patch)?, st.active_id().to_string())))
                .map_err(profile)?;
            Ok(profile_json(&c, c.id == active))
        }),
    )?;
    let pr2 = profiles.clone();
    d.register(
        "emotion.set_traits",
        Box::new(move |r| {
            let id = s(r, "character_id")?.to_string();
            let raw = r
                .payload
                .get("traits")
                .and_then(Value::as_object)
                .ok_or_else(|| bad("traits must be an object"))?;
            let mut traits = std::collections::BTreeMap::new();
            for (k, v) in raw {
                let n = v
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| bad("trait values must be finite numbers"))?;
                traits.insert(k.clone(), n);
            }
            let patch = CharacterProfilePatch {
                traits: Some(traits),
                ..Default::default()
            };
            let (c, active) = pr2
                .with(|st| Ok((st.update(&id, patch)?, st.active_id().to_string())))
                .map_err(profile)?;
            Ok(profile_json(&c, c.id == active))
        }),
    )?;
    let coordinator = Arc::new(CharacterSessionCoordinator::new(
        profiles.clone(),
        sessions.clone(),
    ));
    d.register(
        "character.delete",
        Box::new(move |r| {
            let id = s(r, "character_id")?.to_string();
            let res = coordinator
                .delete_profile(&id)
                .map_err(|error| match error {
                    CharacterSessionError::Profile(error) => profile(error),
                    CharacterSessionError::Identity(error) => identity(error),
                })?;
            Ok(json!({"deleted": res.deleted, "active_id": res.active_id, "cleanup_pending": res.cleanup_pending}))
        }),
    )?;

    // Presentation preference only: it grants nothing and cancels nothing.
    let pr = profiles;
    d.register(
        "character.set_active",
        Box::new(move |r| {
            let id = s(r, "character_id")?.to_string();
            let c = pr.with(|st| st.set_active(&id)).map_err(profile)?;
            Ok(profile_json(&c, true))
        }),
    )?;

    let (sh, reg) = (sessions, requests);
    let (sh2, reg2) = (sh.clone(), reg.clone());
    // Kode runs live inside chat turns, so stopping Kode means cancelling this session's requests.
    d.register(
        "coding.stop",
        Box::new(move |r| {
            let character = CharacterId::new(s(r, "character_id")?.to_string())
                .map_err(|_| bad("Invalid character"))?;
            let session = SessionId::new(s(r, "session_id")?.to_string())
                .map_err(|_| bad("Invalid session"))?;
            let scope = SessionContext {
                character,
                session: session.clone(),
                conversation: None,
            };
            sh2.authorize(&scope)
                .map_err(|_| bad("Unknown session or character"))?;
            let ids = sh2
                .with(|m| Ok(m.session_requests(&session)))
                .map_err(identity)?;
            let stopped = ids
                .iter()
                .filter(|id| reg2.cancel(id).unwrap_or(false))
                .count()
                + stop_hook.as_ref().map_or(0, |h| h(session.as_str()));
            // the UI reads a boolean `result` (legacy contract); `stopped` keeps the count
            Ok(json!({"stopped": stopped, "result": stopped > 0}))
        }),
    )?;
    let (sh3, reg3) = (sh.clone(), reg.clone());
    d.register(
        "chat.activity_snapshot",
        Box::new(move |_| {
            let active = sh3
                .with(|m| {
                    let mut out = Vec::new();
                    for ctx in m.list() {
                        for id in m.session_requests(&ctx.session) {
                            if reg3.is_live(&id) {
                                out.push(json!({
                                    "character_id": ctx.character.as_str(),
                                    "session_id": ctx.session.as_str(),
                                    "request_id": id.as_str(),
                                }));
                            }
                        }
                    }
                    Ok(out)
                })
                .map_err(identity)?;
            Ok(json!({"active": active}))
        }),
    )?;
    d.register(
        "chat.cancel_request",
        Box::new(move |r| {
            let rid = RequestId::new(s(r, "request_id")?.to_string())
                .map_err(|_| bad("Invalid request"))?;
            // Cancellation needs explicit character scope and ownership of that request.
            let caller = r
                .character_id
                .as_deref()
                .ok_or_else(|| bad("character_id is required"))?;
            let owner = sh
                .with(|m| {
                    Ok(m.request_owner(&rid)
                        .map(|c| c.character.as_str().to_string()))
                })
                .map_err(identity)?;
            if owner.as_deref() != Some(caller) {
                return Err(bad("Unknown request"));
            }
            let was_live = reg.cancel(&rid).map_err(|_| bad("Unknown request"))?;
            Ok(json!({"request_id": rid.as_str(), "cancel_requested": was_live}))
        }),
    )?;
    Ok(())
}
