//! Character → Session → Conversation authority (KRP-017). The Runtime is the only place a session is
//! bound to a character and a conversation. Identity always comes from the explicit scope of a request;
//! the focused/active session is presentation only and is never an input to authorization.

use crate::character_profiles::{
    CharacterProfileHandle, CharacterProfileRepository, ProfileDataCleaner, ProfileError,
};
use kira_core::boundary::IntoEnvelope;
use kira_core::kernel::{ConversationId, RequestId, SessionId};
use kira_core::CharacterId;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionContext {
    pub character: CharacterId,
    pub session: SessionId,
    pub conversation: Option<ConversationId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IdentityError {
    /// Unknown OR belonging to someone else: deliberately indistinguishable so nothing leaks.
    NotFound,
    UnknownCharacter,
    SessionExists,
    CharacterBusy,
    ConversationTaken,
    RuntimeUnavailable,
}

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotFound => "not found",
            Self::UnknownCharacter => "unknown character",
            Self::SessionExists => "session already exists",
            Self::CharacterBusy => "character already has a live session",
            Self::ConversationTaken => "conversation is already bound",
            Self::RuntimeUnavailable => "session authority is not ready",
        })
    }
}

impl std::error::Error for IdentityError {}

impl IntoEnvelope for IdentityError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "identity.not_found",
            Self::UnknownCharacter => "identity.unknown_character",
            Self::RuntimeUnavailable => "app.not_ready",
            _ => "identity.conflict",
        }
    }
    fn safe_message(&self) -> &'static str {
        match self {
            Self::NotFound => "The requested item was not found.",
            Self::UnknownCharacter => "The character is not available.",
            Self::RuntimeUnavailable => "Session authority is not ready yet.",
            _ => "The request conflicts with the current state.",
        }
    }
}

struct Live {
    ctx: SessionContext,
    requests: HashSet<RequestId>,
}

#[derive(Default)]
pub struct SessionManager {
    characters: HashSet<CharacterId>,
    sessions: HashMap<SessionId, Live>,
    by_character: HashMap<CharacterId, SessionId>,
    conversations: HashMap<ConversationId, CharacterId>,
    focused: Option<SessionId>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_character(&mut self, id: CharacterId) {
        self.characters.insert(id);
    }

    /// A profile cannot be unregistered while it still owns a live session.
    pub fn unregister_character(&mut self, id: &CharacterId) -> Result<(), IdentityError> {
        if self.by_character.contains_key(id) {
            return Err(IdentityError::CharacterBusy);
        }
        self.characters.remove(id);
        Ok(())
    }

    /// One live session per character; the binding is fixed for the session's life.
    pub fn open(
        &mut self,
        character: &CharacterId,
        session: SessionId,
    ) -> Result<SessionContext, IdentityError> {
        if !self.characters.contains(character) {
            return Err(IdentityError::UnknownCharacter);
        }
        if self.sessions.contains_key(&session) {
            return Err(IdentityError::SessionExists);
        }
        if self.by_character.contains_key(character) {
            return Err(IdentityError::CharacterBusy);
        }
        let ctx = SessionContext {
            character: character.clone(),
            session: session.clone(),
            conversation: None,
        };
        self.by_character.insert(character.clone(), session.clone());
        self.sessions.insert(
            session,
            Live {
                ctx: ctx.clone(),
                requests: HashSet::new(),
            },
        );
        Ok(ctx)
    }

    /// Binds a durable conversation to the session. A conversation belongs to exactly one character.
    pub fn bind_conversation(
        &mut self,
        scope: &SessionContext,
        conversation: ConversationId,
    ) -> Result<SessionContext, IdentityError> {
        self.authorize(scope)?;
        match self.conversations.get(&conversation) {
            Some(owner) if *owner != scope.character => return Err(IdentityError::NotFound),
            Some(_)
                if self
                    .holder_of(&conversation)
                    .is_some_and(|s| *s != scope.session) =>
            {
                return Err(IdentityError::ConversationTaken)
            }
            _ => {}
        }
        self.conversations
            .insert(conversation.clone(), scope.character.clone());
        let live = self
            .sessions
            .get_mut(&scope.session)
            .ok_or(IdentityError::NotFound)?;
        live.ctx.conversation = Some(conversation);
        Ok(live.ctx.clone())
    }

    fn holder_of(&self, conversation: &ConversationId) -> Option<&SessionId> {
        self.sessions
            .iter()
            .find(|(_, l)| l.ctx.conversation.as_ref() == Some(conversation))
            .map(|(id, _)| id)
    }

    /// Every field of the caller's scope must match the Runtime's record exactly.
    pub fn authorize(&self, scope: &SessionContext) -> Result<&SessionContext, IdentityError> {
        let live = self
            .sessions
            .get(&scope.session)
            .ok_or(IdentityError::NotFound)?;
        if live.ctx.character != scope.character {
            return Err(IdentityError::NotFound);
        }
        if scope.conversation.is_some() && scope.conversation != live.ctx.conversation {
            return Err(IdentityError::NotFound);
        }
        Ok(&live.ctx)
    }

    /// Whether a conversation may be read or mutated on behalf of this scope.
    pub fn owns_conversation(
        &self,
        scope: &SessionContext,
        conversation: &ConversationId,
    ) -> Result<(), IdentityError> {
        self.authorize(scope)?;
        match self.conversations.get(conversation) {
            Some(owner) if *owner == scope.character => Ok(()),
            _ => Err(IdentityError::NotFound),
        }
    }

    pub fn track_request(
        &mut self,
        scope: &SessionContext,
        request: RequestId,
    ) -> Result<(), IdentityError> {
        self.authorize(scope)?;
        self.sessions
            .get_mut(&scope.session)
            .ok_or(IdentityError::NotFound)?
            .requests
            .insert(request);
        Ok(())
    }

    /// Remove a request from its session once its terminal outcome is committed.
    /// Returns false when it was already detached; an unknown/wrong-owner session still fails closed.
    pub fn untrack_request(
        &mut self,
        scope: &SessionContext,
        request: &RequestId,
    ) -> Result<bool, IdentityError> {
        self.authorize(scope)?;
        Ok(self.sessions
            .get_mut(&scope.session)
            .ok_or(IdentityError::NotFound)?
            .requests
            .remove(request))
    }

    /// Presentation focus only. It changes nothing about any in-flight request and grants nothing.
    pub fn focus(&mut self, session: &SessionId) -> Result<(), IdentityError> {
        if !self.sessions.contains_key(session) {
            return Err(IdentityError::NotFound);
        }
        self.focused = Some(session.clone());
        Ok(())
    }

    pub fn focused(&self) -> Option<&SessionId> {
        self.focused.as_ref()
    }

    /// Closes one session and returns only ITS requests so the caller cancels exactly those.
    pub fn close(&mut self, scope: &SessionContext) -> Result<Vec<RequestId>, IdentityError> {
        self.authorize(scope)?;
        let live = self
            .sessions
            .remove(&scope.session)
            .ok_or(IdentityError::NotFound)?;
        self.by_character.remove(&live.ctx.character);
        if self.focused.as_ref() == Some(&scope.session) {
            self.focused = None;
        }
        Ok(live.requests.into_iter().collect())
    }

    /// Live sessions in a stable order (by session id).
    pub fn list(&self) -> Vec<SessionContext> {
        let mut v: Vec<SessionContext> = self.sessions.values().map(|l| l.ctx.clone()).collect();
        v.sort_by(|a, b| a.session.as_str().cmp(b.session.as_str()));
        v
    }

    /// The character that owns a tracked request, if any.
    pub fn request_owner(&self, request: &RequestId) -> Option<&SessionContext> {
        self.sessions.values().find(|l| l.requests.contains(request)).map(|l| &l.ctx)
    }

    /// Requests tracked for one session (live or not yet pruned).
    pub fn session_requests(&self, session: &SessionId) -> Vec<RequestId> {
        self.sessions
            .get(session)
            .map(|l| l.requests.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Drains all outstanding requests during Runtime shutdown.
    pub fn drain_all_requests(&mut self) -> Vec<RequestId> {
        let mut requests = Vec::new();
        for live in self.sessions.values_mut() {
            requests.extend(live.requests.drain());
        }
        self.sessions.clear();
        self.by_character.clear();
        self.conversations.clear();
        self.focused = None;
        requests
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CharacterSessionError {
    Profile(ProfileError),
    Identity(IdentityError),
}

impl std::fmt::Display for CharacterSessionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Profile(error) => std::fmt::Display::fmt(error, formatter),
            Self::Identity(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for CharacterSessionError {}

impl IntoEnvelope for CharacterSessionError {
    fn code(&self) -> &'static str {
        match self {
            Self::Profile(error) => error.code(),
            Self::Identity(error) => error.code(),
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::Profile(error) => error.safe_message(),
            Self::Identity(error) => error.safe_message(),
        }
    }
}

/// Keeps profile CRUD and the Runtime's registered-character set in sync for application use cases.
pub struct CharacterSessionCoordinator<R, C> {
    profiles: CharacterProfileHandle<R, C>,
    sessions: SessionHandle,
}

impl<R, C> CharacterSessionCoordinator<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn new(profiles: CharacterProfileHandle<R, C>, sessions: SessionHandle) -> Self {
        Self { profiles, sessions }
    }

    pub fn create_profile(
        &self,
        name: &str,
        description: &str,
    ) -> Result<crate::character_profiles::CharacterProfile, CharacterSessionError> {
        let profile = self.profiles
            .with(|store| store.create(name, description))
            .map_err(CharacterSessionError::Profile)?;
        let character = profile.character_id().map_err(CharacterSessionError::Profile)?;
        if let Err(error) = self.sessions.register_character(character) {
            let _ = self.profiles.with(|store| store.delete(&profile.id).map(|_| ()));
            return Err(CharacterSessionError::Identity(error));
        }
        Ok(profile)
    }

    pub fn delete_profile(
        &self,
        profile_id: &str,
    ) -> Result<crate::character_profiles::ProfileDeleteResult, CharacterSessionError> {
        let existing = self.profiles
            .with(|store| Ok(store.get(profile_id)))
            .map_err(CharacterSessionError::Profile)?;
        let Some(profile) = existing else {
            return self.profiles
                .with(|store| store.delete(profile_id))
                .map_err(CharacterSessionError::Profile);
        };
        let character = profile.character_id().map_err(CharacterSessionError::Profile)?;
        self.sessions.unregister_character(&character)
            .map_err(CharacterSessionError::Identity)?;
        match self.profiles.with(|store| store.delete(profile_id)) {
            Ok(result) => Ok(result),
            Err(error) => {
                let _ = self.sessions.register_character(character);
                Err(CharacterSessionError::Profile(error))
            }
        }
    }
}

/// Runtime-owned session authority initialized from the recovered profile registry.
pub trait SessionRequestCanceller: Send + Sync {
    /// Cancels exactly the supplied requests; implementations must not broaden the scope.
    fn cancel_requests(&self, requests: &[RequestId]);
}

pub struct SessionRuntimeService<R, C> {
    profiles: CharacterProfileHandle<R, C>,
    canceller: Arc<dyn SessionRequestCanceller>,
    shared: Arc<Mutex<Option<SessionManager>>>,
}

#[derive(Clone)]
pub struct SessionHandle {
    shared: Arc<Mutex<Option<SessionManager>>>,
}

impl SessionHandle {
    pub fn with<T>(
        &self,
        operation: impl FnOnce(&mut SessionManager) -> Result<T, IdentityError>,
    ) -> Result<T, IdentityError> {
        let mut guard = self.shared.lock().map_err(|_| IdentityError::RuntimeUnavailable)?;
        let manager = guard.as_mut().ok_or(IdentityError::RuntimeUnavailable)?;
        operation(manager)
    }

    pub fn open(
        &self,
        character: &CharacterId,
        session: SessionId,
    ) -> Result<SessionContext, IdentityError> {
        self.with(|manager| manager.open(character, session))
    }

    pub fn bind_conversation(
        &self,
        scope: &SessionContext,
        conversation: ConversationId,
    ) -> Result<SessionContext, IdentityError> {
        self.with(|manager| manager.bind_conversation(scope, conversation))
    }

    pub fn authorize(&self, scope: &SessionContext) -> Result<SessionContext, IdentityError> {
        self.with(|manager| manager.authorize(scope).map(|context| context.clone()))
    }

    pub fn owns_conversation(
        &self,
        scope: &SessionContext,
        conversation: &ConversationId,
    ) -> Result<(), IdentityError> {
        self.with(|manager| manager.owns_conversation(scope, conversation))
    }

    pub fn track_request(
        &self,
        scope: &SessionContext,
        request: RequestId,
    ) -> Result<(), IdentityError> {
        self.with(|manager| manager.track_request(scope, request))
    }

    pub fn untrack_request(
        &self,
        scope: &SessionContext,
        request: &RequestId,
    ) -> Result<bool, IdentityError> {
        self.with(|manager| manager.untrack_request(scope, request))
    }

    pub fn focus(&self, session: &SessionId) -> Result<(), IdentityError> {
        self.with(|manager| manager.focus(session))
    }

    pub fn focused(&self) -> Result<Option<SessionId>, IdentityError> {
        self.with(|manager| Ok(manager.focused().cloned()))
    }

    pub fn close(&self, scope: &SessionContext) -> Result<Vec<RequestId>, IdentityError> {
        self.with(|manager| manager.close(scope))
    }

    pub fn register_character(&self, character: CharacterId) -> Result<(), IdentityError> {
        self.with(|manager| {
            manager.register_character(character);
            Ok(())
        })
    }

    pub fn unregister_character(&self, character: &CharacterId) -> Result<(), IdentityError> {
        self.with(|manager| manager.unregister_character(character))
    }
}

impl<R, C> SessionRuntimeService<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn new(
        profiles: CharacterProfileHandle<R, C>,
        canceller: Arc<dyn SessionRequestCanceller>,
    ) -> Self {
        Self {
            profiles,
            canceller,
            shared: Arc::new(Mutex::new(None)),
        }
    }

    pub fn handle(&self) -> SessionHandle {
        SessionHandle { shared: Arc::clone(&self.shared) }
    }
}

impl<R, C> crate::Service for SessionRuntimeService<R, C>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    fn name(&self) -> &'static str {
        "sessions"
    }

    fn depends_on(&self) -> &'static [&'static str] {
        &["character_profiles"]
    }

    fn recover(&mut self) -> Result<(), String> {
        if self.shared.lock().map_err(|_| "session lock is poisoned".to_owned())?.is_some() {
            return Ok(());
        }
        let characters = self.profiles.with(|profiles| {
            profiles.list().into_iter()
                .map(|profile| profile.character_id())
                .collect::<Result<Vec<_>, _>>()
        }).map_err(|error| error.to_string())?;
        let mut manager = SessionManager::new();
        for character in characters {
            manager.register_character(character);
        }
        let mut guard = self.shared.lock().map_err(|_| "session lock is poisoned".to_owned())?;
        *guard = Some(manager);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.shared.lock().map_err(|_| "session lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "session recovery did not initialize its authority".to_owned())
    }

    fn stop(&mut self) {
        let requests = {
            let mut guard = self.shared.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let requests = guard.as_mut()
                .map(|manager| manager.drain_all_requests())
                .unwrap_or_default();
            let _ = guard.take();
            requests
        };
        self.canceller.cancel_requests(&requests);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> CharacterId {
        CharacterId::new(s).unwrap()
    }
    fn sid(s: &str) -> SessionId {
        SessionId::new(s).unwrap()
    }
    fn cid(s: &str) -> ConversationId {
        ConversationId::new(s).unwrap()
    }

    fn mgr() -> SessionManager {
        let mut m = SessionManager::new();
        for c in ["kira", "ren", "mika"] {
            m.register_character(ch(c));
        }
        m
    }

    #[derive(Default)]
    struct TestCanceller(Mutex<Vec<RequestId>>);

    impl SessionRequestCanceller for TestCanceller {
        fn cancel_requests(&self, requests: &[RequestId]) {
            if let Ok(mut cancelled) = self.0.lock() {
                cancelled.extend_from_slice(requests);
            }
        }
    }

    #[test]
    fn completed_requests_are_removed_from_session_ownership() {
        let mut manager = mgr();
        let scope = manager.open(&ch("kira"), sid("s1")).unwrap();
        let request = RequestId::new("req-1").unwrap();
        manager.track_request(&scope, request.clone()).unwrap();
        assert_eq!(manager.session_requests(&scope.session), vec![request.clone()]);
        assert_eq!(manager.untrack_request(&scope, &request), Ok(true));
        assert_eq!(manager.untrack_request(&scope, &request), Ok(false));
        assert!(manager.session_requests(&scope.session).is_empty());
        assert_eq!(manager.request_owner(&request), None);
    }

    #[test]
    fn request_untracking_rejects_a_different_character_scope() {
        let mut manager = mgr();
        let scope = manager.open(&ch("kira"), sid("s1")).unwrap();
        let wrong = SessionContext {
            character: ch("ren"),
            session: scope.session.clone(),
            conversation: None,
        };
        let request = RequestId::new("req-1").unwrap();
        manager.track_request(&scope, request.clone()).unwrap();
        assert_eq!(manager.untrack_request(&wrong, &request), Err(IdentityError::NotFound));
        assert_eq!(manager.session_requests(&scope.session), vec![request]);
    }

    #[test]
    fn profile_coordinator_prevents_deleting_a_character_with_a_live_session() {
        use crate::character_profiles::{
            CharacterProfile, CharacterProfileRuntimeService, FileSystemProfileDataCleaner,
            JsonFileCharacterProfileRepository,
        };
        use std::collections::BTreeMap;

        let directory = std::env::temp_dir().join(format!(
            "kira-profile-session-coordinator-{}",
            std::process::id()
        ));
        let profile_service = CharacterProfileRuntimeService::new(
            JsonFileCharacterProfileRepository::new(directory.join("characters").join("profiles.json")),
            FileSystemProfileDataCleaner::new(&directory),
            CharacterProfile {
                id: "kira".into(),
                name: "Kira".into(),
                description: "Built-in".into(),
                notes: String::new(),
                system_prompt: "Kira core".into(),
                traits: BTreeMap::new(),
                extra: BTreeMap::new(),
                built_in: true,
            },
            None,
        );
        let profile_handle = profile_service.handle();
        let canceller = Arc::new(TestCanceller::default());
        let session_service = SessionRuntimeService::new(profile_handle.clone(), canceller.clone());
        let session_handle = session_service.handle();
        let coordinator = CharacterSessionCoordinator::new(profile_handle, session_handle.clone());
        let mut runtime = crate::RuntimeBuilder::new()
            .register(session_service)
            .register(profile_service)
            .build()
            .expect("runtime composition");
        runtime.start().expect("profile and session recovery");

        let profile = coordinator.create_profile("Ren", "Custom").expect("create");
        let character = profile.character_id().expect("character id");
        let scope = session_handle.open(&character, sid("s-ren")).expect("open session");
        assert_eq!(
            coordinator.delete_profile(&profile.id),
            Err(CharacterSessionError::Identity(IdentityError::CharacterBusy))
        );
        session_handle.close(&scope).expect("close session");
        let deleted = coordinator.delete_profile(&profile.id).expect("delete");
        assert!(deleted.deleted);
        assert_eq!(
            session_handle.open(&character, sid("s-ren-2")),
            Err(IdentityError::UnknownCharacter)
        );
        assert_eq!(
            coordinator.delete_profile("kira"),
            Err(CharacterSessionError::Profile(ProfileError::CannotDeleteBuiltIn))
        );
        assert!(session_handle.open(&ch("kira"), sid("s-kira-after")).is_ok());
        runtime.shutdown();
        std::fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn runtime_session_authority_is_recovered_from_registered_profiles() {
        use crate::character_profiles::{
            CharacterProfile, CharacterProfileRuntimeService, FileSystemProfileDataCleaner,
            JsonFileCharacterProfileRepository,
        };
        use std::collections::BTreeMap;

        let directory = std::env::temp_dir().join(format!(
            "kira-session-runtime-{}",
            std::process::id()
        ));
        let profile_service = CharacterProfileRuntimeService::new(
            JsonFileCharacterProfileRepository::new(directory.join("characters").join("profiles.json")),
            FileSystemProfileDataCleaner::new(&directory),
            CharacterProfile {
                id: "kira".into(),
                name: "Kira".into(),
                description: "Built-in".into(),
                notes: String::new(),
                system_prompt: "Kira core".into(),
                traits: BTreeMap::new(),
                extra: BTreeMap::new(),
                built_in: true,
            },
            None,
        );
        let profile_handle = profile_service.handle();
        let canceller = Arc::new(TestCanceller::default());
        let session_service = SessionRuntimeService::new(profile_handle, canceller.clone());
        let session_handle = session_service.handle();
        let mut runtime = crate::RuntimeBuilder::new()
            .register(session_service)
            .register(profile_service)
            .build()
            .expect("runtime composition");
        runtime.start().expect("profile then session recovery");
        let scope = session_handle.open(&ch("kira"), sid("s-kira")).expect("registered profile");
        assert_eq!(scope.character, ch("kira"));
        let request = RequestId::new("req-kira").unwrap();
        session_handle.track_request(&scope, request.clone()).expect("track request");
        assert_eq!(
            session_handle.open(&ch("unknown"), sid("s-unknown")),
            Err(IdentityError::UnknownCharacter)
        );
        runtime.shutdown();
        assert_eq!(
            canceller.0.lock().expect("cancelled requests").as_slice(),
            [request]
        );
        assert_eq!(
            session_handle.open(&ch("kira"), sid("after-stop")),
            Err(IdentityError::RuntimeUnavailable)
        );
        std::fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn unregister_refuses_live_characters_and_allows_closed_characters() {
        let mut manager = mgr();
        let scope = manager.open(&ch("kira"), sid("s-kira")).unwrap();
        assert_eq!(manager.unregister_character(&ch("kira")), Err(IdentityError::CharacterBusy));
        manager.close(&scope).unwrap();
        assert_eq!(manager.unregister_character(&ch("kira")), Ok(()));
        assert_eq!(manager.open(&ch("kira"), sid("s-new")), Err(IdentityError::UnknownCharacter));
    }

    #[test]
    fn a_session_binds_one_character_for_life_and_each_character_has_one_session() {
        let mut m = mgr();
        let k = m.open(&ch("kira"), sid("s-kira")).unwrap();
        assert_eq!(
            m.open(&ch("kira"), sid("s-kira-2")),
            Err(IdentityError::CharacterBusy)
        );
        assert_eq!(
            m.open(&ch("ren"), sid("s-kira")),
            Err(IdentityError::SessionExists)
        );
        assert_eq!(
            m.open(&ch("ghost"), sid("s-x")),
            Err(IdentityError::UnknownCharacter)
        );
        let forged = SessionContext {
            character: ch("ren"),
            ..k.clone()
        };
        assert_eq!(m.authorize(&forged), Err(IdentityError::NotFound));
        assert!(m.authorize(&k).is_ok());
    }

    #[test]
    fn a_conversation_of_another_character_is_invisible_and_cannot_be_attached() {
        let mut m = mgr();
        let k = m.open(&ch("kira"), sid("s-k")).unwrap();
        let r = m.open(&ch("ren"), sid("s-r")).unwrap();
        m.bind_conversation(&k, cid("conv-1")).unwrap();
        assert_eq!(
            m.bind_conversation(&r, cid("conv-1")),
            Err(IdentityError::NotFound)
        );
        assert_eq!(
            m.owns_conversation(&r, &cid("conv-1")),
            Err(IdentityError::NotFound)
        );
        assert_eq!(
            m.owns_conversation(&r, &cid("never-existed")),
            Err(IdentityError::NotFound)
        );
        assert_eq!(m.owns_conversation(&k, &cid("conv-1")), Ok(()));
        assert_eq!(
            IdentityError::NotFound.to_envelope(None).code,
            "identity.not_found"
        );
    }

    #[test]
    fn a_stale_conversation_in_the_scope_is_refused() {
        let mut m = mgr();
        let k = m.open(&ch("kira"), sid("s-k")).unwrap();
        let bound = m.bind_conversation(&k, cid("conv-1")).unwrap();
        let wrong = SessionContext {
            conversation: Some(cid("conv-2")),
            ..bound.clone()
        };
        assert_eq!(m.authorize(&wrong), Err(IdentityError::NotFound));
        assert!(m.authorize(&bound).is_ok());
    }

    #[test]
    fn focus_is_presentation_only_and_never_redirects_identity() {
        let mut m = mgr();
        let k = m.open(&ch("kira"), sid("s-k")).unwrap();
        let r = m.open(&ch("ren"), sid("s-r")).unwrap();
        m.track_request(&k, RequestId::new("req-k").unwrap())
            .unwrap();
        m.focus(&r.session).unwrap();
        assert_eq!(m.focused(), Some(&r.session));
        assert!(
            m.authorize(&k).is_ok(),
            "kira's scope still resolves while ren is focused"
        );
        assert_eq!(
            m.track_request(&r, RequestId::new("req-r").unwrap()),
            Ok(())
        );
        assert_eq!(m.focus(&sid("nope")), Err(IdentityError::NotFound));
    }

    #[test]
    fn closing_a_session_returns_only_its_own_requests() {
        let mut m = mgr();
        let k = m.open(&ch("kira"), sid("s-k")).unwrap();
        let r = m.open(&ch("ren"), sid("s-r")).unwrap();
        m.track_request(&k, RequestId::new("req-k").unwrap())
            .unwrap();
        m.track_request(&r, RequestId::new("req-r").unwrap())
            .unwrap();
        m.focus(&k.session).unwrap();
        assert_eq!(m.close(&k).unwrap(), [RequestId::new("req-k").unwrap()]);
        assert_eq!(m.focused(), None);
        assert!(m.authorize(&r).is_ok());
        assert_eq!(m.close(&k), Err(IdentityError::NotFound));
        assert!(
            m.open(&ch("kira"), sid("s-k2")).is_ok(),
            "the character can open a fresh session"
        );
    }

    #[test]
    fn a_conversation_can_be_reopened_after_its_session_closes() {
        let mut m = mgr();
        let k = m.open(&ch("kira"), sid("s-k")).unwrap();
        m.bind_conversation(&k, cid("conv-1")).unwrap();
        m.close(&k).unwrap();
        let k2 = m.open(&ch("kira"), sid("s-k2")).unwrap();
        assert!(
            m.bind_conversation(&k2, cid("conv-1")).is_ok(),
            "reopening a conversation after close is allowed"
        );
    }
}
