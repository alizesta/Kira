//! `web.fetch`: the one capability through which the model may open a web page (feature
//! `capability`). Authorization (taint, intent) stays with the capability `Authorizer`; this adapter
//! adds URL provenance, the outbound secret check and the SSRF-safe `SafeFetcher`. The page text is
//! external content: the capability is declared `external`, so its result taints the turn.
use crate::fetch::{FetchLimits, HttpTransport, SafeFetcher};
use crate::privacy::KnownSecrets;
use crate::provenance::UrlProvenance;
use crate::resolver::HostResolver;
use kira_capability::authorize::Args;
use kira_capability::broker::{Adapter, AdapterError};
use kira_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, CatalogueError, Permission};
use kira_core::kernel::MonotonicClock;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub const BACKEND: &str = "web";
pub const FETCH_ID: &str = "web.fetch";
const MAX_TEXT_CHARS: usize = 20_000;

pub fn register(catalogue: &mut Catalogue) -> Result<(), CatalogueError> {
    let mut cap = Capability::new(FETCH_ID, Permission::Read, BACKEND);
    cap.domain = "research".into();
    cap.external = true;
    cap.args = vec![ArgSpec::new("url", ArgType::Str, true)];
    cap.timeout = std::time::Duration::from_secs(45);
    cap.max_output = MAX_TEXT_CHARS;
    catalogue.register(cap)
}

pub struct WebFetchAdapter {
    transport: Arc<dyn HttpTransport>,
    resolver: Arc<dyn HostResolver>,
    clock: Arc<dyn MonotonicClock>,
    limits: FetchLimits,
    secrets: KnownSecrets,
    provenance: Mutex<UrlProvenance>,
}

impl WebFetchAdapter {
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        resolver: Arc<dyn HostResolver>,
        clock: Arc<dyn MonotonicClock>,
        secrets: KnownSecrets,
    ) -> Self {
        Self {
            transport,
            resolver,
            clock,
            limits: FetchLimits::default(),
            secrets,
            provenance: Mutex::new(UrlProvenance::default()),
        }
    }

    /// Start of a user turn: only addresses the user wrote in this message may be opened.
    pub fn begin_turn(&self, user_text: &str) {
        if let Ok(mut p) = self.provenance.lock() {
            *p = UrlProvenance::from_user_text(user_text);
        }
    }

    /// Addresses that came from this research session's own search results.
    pub fn note_known<I, S>(&self, urls: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if let Ok(mut p) = self.provenance.lock() {
            p.add_known(urls);
        }
    }
}

impl Adapter for WebFetchAdapter {
    fn execute(&self, capability: &str, args: &Args, cancel: &AtomicBool) -> Result<String, AdapterError> {
        if capability != FETCH_ID {
            return Err(AdapterError::Unavailable);
        }
        let raw = args
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AdapterError::Failed("missing url".into()))?;
        let allowed = {
            let p = self.provenance.lock().map_err(|_| AdapterError::Unavailable)?;
            p.authorize(raw, &self.secrets)
                .map_err(|e| AdapterError::Failed(e.user_message()))?
        };
        let fetcher = SafeFetcher {
            transport: self.transport.as_ref(),
            resolver: self.resolver.as_ref(),
            clock: self.clock.as_ref(),
            proxy_enabled: false,
        };
        let page = fetcher
            .fetch(allowed.as_str(), &self.limits, cancel)
            .map_err(|e| AdapterError::Failed(e.user_message()))?;
        let text: String = String::from_utf8_lossy(&page.body)
            .chars()
            .take(MAX_TEXT_CHARS)
            .collect();
        Ok(format!(
            "[source {} status {}{}]\n{}",
            page.final_url,
            page.status,
            if page.truncated { " truncated" } else { "" },
            text
        ))
    }
}
