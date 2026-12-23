//! Runtime service and handle that own the one profile store inside the app Runtime.

#[allow(unused_imports)]
use super::*;

pub struct CharacterProfileRuntimeService<R, C> {
    repository: Option<R>,
    cleaner: Option<C>,
    default_kira: CharacterProfile,
    seed_profiles: Vec<CharacterProfile>,
    requested_active: Option<String>,
    shared: Arc<Mutex<Option<CharacterProfileStore<R, C>>>>,
}

pub struct CharacterProfileHandle<R, C> {
    shared: Arc<Mutex<Option<CharacterProfileStore<R, C>>>>,
}

impl<R, C> Clone for CharacterProfileHandle<R, C> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<R, C> CharacterProfileHandle<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn with<T>(
        &self,
        operation: impl FnOnce(&mut CharacterProfileStore<R, C>) -> Result<T, ProfileError>,
    ) -> Result<T, ProfileError> {
        let mut guard = self.shared.lock().map_err(|_| ProfileError::LockPoisoned)?;
        let store = guard.as_mut().ok_or(ProfileError::NotReady)?;
        operation(store)
    }
}

impl<R, C> CharacterProfileRuntimeService<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn new(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        requested_active: Option<String>,
    ) -> Self {
        Self::new_with_builtins(
            repository,
            cleaner,
            default_kira,
            Vec::new(),
            requested_active,
        )
    }

    pub fn new_with_builtins(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        default_builtins: Vec<CharacterProfile>,
        requested_active: Option<String>,
    ) -> Self {
        Self::new_with_seed_profiles(
            repository,
            cleaner,
            default_kira,
            default_builtins,
            requested_active,
        )
    }

    pub fn new_with_seed_profiles(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        seed_profiles: Vec<CharacterProfile>,
        requested_active: Option<String>,
    ) -> Self {
        Self {
            repository: Some(repository),
            cleaner: Some(cleaner),
            default_kira,
            seed_profiles,
            requested_active,
            shared: Arc::new(Mutex::new(None)),
        }
    }

    pub fn handle(&self) -> CharacterProfileHandle<R, C> {
        CharacterProfileHandle {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<R, C> crate::Service for CharacterProfileRuntimeService<R, C>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    fn name(&self) -> &'static str {
        "character_profiles"
    }

    fn recover(&mut self) -> Result<(), String> {
        if self
            .shared
            .lock()
            .map_err(|_| "character profile lock is poisoned".to_owned())?
            .is_some()
        {
            return Ok(());
        }
        let repository = self
            .repository
            .take()
            .ok_or_else(|| "character profile repository is unavailable".to_owned())?;
        let cleaner = self
            .cleaner
            .take()
            .ok_or_else(|| "character profile cleaner is unavailable".to_owned())?;
        let store = CharacterProfileStore::open_with_seed_profiles(
            repository,
            cleaner,
            self.default_kira.clone(),
            self.seed_profiles.clone(),
            self.requested_active.as_deref(),
        )
        .map_err(|error| error.to_string())?;
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| "character profile lock is poisoned".to_owned())?;
        *guard = Some(store);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.shared
            .lock()
            .map_err(|_| "character profile lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "character profile recovery did not initialize its owner".to_owned())
    }

    fn stop(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            let _ = guard.take();
        }
    }
}
