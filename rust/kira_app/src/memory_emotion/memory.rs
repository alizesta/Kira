//! Single character-scoped MemoryStore handle, CRUD, retrieval and service composition.
#[allow(unused_imports)]
use super::*;

pub(super) struct MemoryState {
    pub(super) stores: HashMap<CharacterId, Arc<MemoryStore>>,
    pub(super) phase: DomainPhase,
    pub(super) active_calls: usize,
    pub(super) last_error: Option<String>,
}

#[derive(Clone)]
pub struct MemoryHandle {
    pub(super) state: Arc<Mutex<MemoryState>>,
    pub(super) drained: Arc<Condvar>,
    pub(super) queue: Arc<MemoryWorkerQueue>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) embeddings: HashMap<CharacterId, Arc<MemoryEmbeddingBinding>>,
}

pub(super) struct MemoryStoreLease {
    pub(super) state: Arc<Mutex<MemoryState>>,
    pub(super) drained: Arc<Condvar>,
    pub(super) store: Arc<MemoryStore>,
}

impl Deref for MemoryStoreLease {
    type Target = MemoryStore;

    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl Drop for MemoryStoreLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            if state.active_calls > 0 {
                state.active_calls -= 1;
            }
            if state.active_calls == 0 {
                self.drained.notify_all();
            }
        } else {
            // Poisoning already makes shutdown/reporting fail closed; still wake any waiter.
            self.drained.notify_all();
        }
    }
}

impl MemoryHandle {
    /// Clone the one character-owned store handle, then release the registry lock before I/O.
    /// MemoryStore owns its own SQLite writer/read pools, so unrelated characters do not serialize
    /// behind a global application mutex.
    pub(super) fn store_for(
        &self,
        character_id: &CharacterId,
    ) -> Result<MemoryStoreLease, MemoryEmotionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if state.phase != DomainPhase::Ready {
            return Err(MemoryEmotionError::NotReady);
        }
        let store = state
            .stores
            .get(character_id)
            .cloned()
            .ok_or(MemoryEmotionError::UnknownCharacter)?;
        state.active_calls = state
            .active_calls
            .checked_add(1)
            .ok_or(MemoryEmotionError::LockPoisoned)?;
        Ok(MemoryStoreLease {
            state: Arc::clone(&self.state),
            drained: Arc::clone(&self.drained),
            store,
        })
    }

    pub(super) fn timestamp(&self) -> Result<i64, MemoryEmotionError> {
        let now = self.clock.unix_seconds();
        if now < 0 {
            return Err(MemoryEmotionError::Persistence(
                "the injected clock returned a negative Unix timestamp".to_owned(),
            ));
        }
        Ok(now)
    }
}

impl MemoryHandle {
    /// Build a bounded memory context from this character's own persistent store. Older chat
    /// history is supplied by the Chat owner; it is never imported or copied here implicitly.
    pub fn build_context(
        &self,
        character_id: &CharacterId,
        older: &[OlderMessage],
        include_voice_samples: bool,
        query: Option<&str>,
        budget: usize,
    ) -> Result<String, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        prompt::build_block(
            &store,
            character_id,
            older,
            include_voice_samples,
            now,
            query,
            budget.min(prompt::DEFAULT_BLOCK_BUDGET),
        )
        .map_err(Into::into)
    }

    /// Candidate-only lexical retrieval. Embedding providers remain an explicit external port;
    /// absent vector input never blocks or changes the lexical result.
    pub fn retrieve(
        &self,
        character_id: &CharacterId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<kira_memory_engine::retrieve::RetrievedFact>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        store
            .retrieve(
                character_id,
                query,
                limit.clamp(1, 32),
                now,
                DEFAULT_TERM_DF_CAP,
            )
            .map_err(Into::into)
    }

    /// Bounded hybrid retrieval. An absent, failed, malformed or expired query embedding always
    /// falls back to the existing lexical ranking and never blocks on a provider beyond its parent deadline.
    pub fn retrieve_with_embedding(
        &self,
        character_id: &CharacterId,
        query: &str,
        limit: usize,
        deadline: &Deadline,
    ) -> Result<Vec<kira_memory_engine::retrieve::RetrievedFact>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let limit = limit.clamp(1, 100);

        let Some(binding) = self.embeddings.get(character_id) else {
            return store
                .retrieve_hybrid(
                    character_id,
                    query,
                    None,
                    None,
                    1,
                    limit,
                    now,
                    DEFAULT_TERM_DF_CAP,
                    4096,
                )
                .map_err(Into::into);
        };

        let query_text = query.to_owned();
        let vector = if deadline.expired(binding.monotonic_clock.as_ref()) {
            None
        } else {
            match binding.embed_bounded(
                std::slice::from_ref(&query_text),
                EmbeddingPurpose::Query,
                deadline,
            ) {
                Ok(Some(vectors)) => vectors.into_iter().next(),
                Ok(None) | Err(_) => None,
            }
        };

        let (query_vector, model_tag, index_version, flat_index_cap) = match vector {
            Some(vector) => (
                Some(vector),
                Some(binding.contract.model_tag.as_str()),
                binding.contract.index_version,
                binding.contract.flat_index_cap,
            ),
            None => (None, None, 1, 4096),
        };
        store
            .retrieve_hybrid(
                character_id,
                query,
                query_vector.as_deref(),
                model_tag,
                index_version,
                limit,
                now,
                DEFAULT_TERM_DF_CAP,
                flat_index_cap,
            )
            .map_err(Into::into)
    }

    /// Index a bounded batch of pending facts via the explicit provider port. Provider failures,
    /// malformed vectors and expired deadlines leave the queue untouched for a later retry.
    pub(super) fn schedule_vector_index_after_write(
        &self,
        character_id: &CharacterId,
    ) -> Result<(), MemoryEmotionError> {
        if self.embeddings.contains_key(character_id) {
            match self.queue.request_vector_index(character_id.clone()) {
                Ok(()) => {}
                Err(MemoryEmotionError::NotReady) if self.queue.is_stopping() => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Schedule one coalesced character-scoped vector-index drain in the Runtime-owned worker.
    /// No provider is called on the Chat thread. New requests during a drain produce one follow-up
    /// turn rather than one worker per request.
    pub fn request_vector_index(
        &self,
        character_id: &CharacterId,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        self.queue.request_vector_index(character_id.clone())
    }

    pub fn process_vector_batch(
        &self,
        character_id: &CharacterId,
        deadline: &Deadline,
    ) -> Result<usize, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let Some(binding) = self.embeddings.get(character_id) else {
            return Ok(0);
        };
        if deadline.expired(binding.monotonic_clock.as_ref()) {
            return Ok(0);
        }
        let batch = store
            .pending_vector_batch(character_id, binding.contract.batch_size)
            .map_err(MemoryEmotionError::from)?;
        if batch.is_empty() {
            return Ok(0);
        }
        let texts = batch
            .iter()
            .map(|item| item.text.clone())
            .collect::<Vec<_>>();
        let vectors = match binding.embed_bounded(&texts, EmbeddingPurpose::Index, deadline) {
            Ok(Some(vectors)) => vectors,
            Ok(None) | Err(_) => return Ok(0),
        };

        let now = self.timestamp()?;
        let mut saved = 0;
        for (item, vector) in batch.iter().zip(vectors.iter()) {
            let fact_id = FactId::parse(character_id, item.fact_id.clone())
                .map_err(MemoryEmotionError::from)?;
            store
                .save_vector(
                    character_id,
                    &fact_id,
                    &binding.contract.model_tag,
                    binding.contract.index_version,
                    vector,
                    now,
                )
                .map_err(MemoryEmotionError::from)?;
            saved += 1;
        }
        Ok(saved)
    }

    /// Diagnostic count of persisted vectors for this character's active embedding contract.
    pub fn vector_count(&self, character_id: &CharacterId) -> Result<usize, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let value = store
            .get_meta(character_id, "vector_count")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned());
        value.parse::<usize>().map_err(|_| {
            MemoryEmotionError::Persistence("the stored Memory vector count is invalid".to_owned())
        })
    }

    pub fn stats(&self, character_id: &CharacterId) -> Result<MemoryStats, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::stats(&store, character_id).map_err(Into::into)
    }

    pub fn archive_expired(
        &self,
        character_id: &CharacterId,
    ) -> Result<SweepReport, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::archive_expired(&store, character_id, now).map_err(Into::into)
    }

    /// Return the same bounded Memory window used by the legacy UI's memory list.
    pub fn list_items(
        &self,
        character_id: &CharacterId,
        include_archived: bool,
        limit: usize,
    ) -> Result<Vec<MemoryItem>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::list_items(
            &store,
            character_id,
            include_archived,
            limit.clamp(1, 512),
            now,
        )
        .map_err(Into::into)
    }

    pub fn add_note(
        &self,
        character_id: &CharacterId,
        text: &str,
        quote: Option<&str>,
    ) -> Result<FactRecord, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let note = lifecycle::add_note(&store, character_id, text, quote, now)
            .map_err(MemoryEmotionError::from)?;
        self.schedule_vector_index_after_write(character_id)?;
        Ok(note)
    }

    pub fn update_item(
        &self,
        character_id: &CharacterId,
        item_id: &str,
        text: &str,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let updated = lifecycle::update_item(&store, character_id, item_id, text, now)
            .map_err(MemoryEmotionError::from)?;
        if updated {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(updated)
    }

    pub fn delete_item(
        &self,
        character_id: &CharacterId,
        item_id: &str,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::delete_item(&store, character_id, item_id).map_err(Into::into)
    }

    /// Chat messages were deleted (Edit/Regenerate). Drops the facts learned only from them and
    /// their evidence/processed markers. Queued observations are drained first so a message that
    /// was still waiting in the queue cannot re-create memory after the invalidation.
    pub fn invalidate_messages(
        &self,
        character_id: &CharacterId,
        message_ids: &[String],
    ) -> Result<usize, MemoryEmotionError> {
        // Do not invalidate while an older queued observation may still be running.
        // A timeout or unavailable worker must fail closed so stale work cannot repopulate Memory.
        let _diagnostics = self.flush_observations()?;
        let store = self.store_for(character_id)?;
        store
            .invalidate_message_sources(character_id, message_ids)
            .map_err(Into::into)
    }

    /// User-triggered forget-all is atomic and sets the chat-history watermark before backfill.
    pub fn forget_all(
        &self,
        character_id: &CharacterId,
        history_watermark: &str,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::forget_all(&store, character_id, history_watermark).map_err(Into::into)
    }

    /// Forget the current conversation's voice samples and summaries, not durable facts/habits.
    pub fn forget_conversation(
        &self,
        character_id: &CharacterId,
    ) -> Result<usize, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::forget_conversation(&store, character_id).map_err(Into::into)
    }

    pub fn needs_summary(
        &self,
        character_id: &CharacterId,
        total_messages: usize,
        chat_window: usize,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::needs_summary(&store, character_id, total_messages, chat_window)
            .map_err(Into::into)
    }

    /// Summarize only the rows supplied by the Chat owner; this service never owns Chat history.
    pub fn maintain(
        &self,
        character_id: &CharacterId,
        rows: &[HistoryMessage],
        chat_window: usize,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let changed = lifecycle::maintain(&store, character_id, rows, chat_window, now)
            .map_err(MemoryEmotionError::from)?;
        if changed {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(changed)
    }

    pub fn summary_cursor(&self, character_id: &CharacterId) -> Result<u64, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::summary_cursor(&store, character_id).map_err(Into::into)
    }

    pub fn add_summary_chunk(
        &self,
        character_id: &CharacterId,
        chunk: &[HistoryMessage],
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::add_summary_chunk(&store, character_id, chunk, now).map_err(Into::into)
    }

    pub fn initiative_candidates(
        &self,
        character_id: &CharacterId,
    ) -> Result<Vec<kira_core::MemoryCandidate>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::initiative_candidates(&store, character_id, now).map_err(Into::into)
    }

    /// Import model-proposed facts through the Memory engine's validated, idempotent transaction.
    pub fn ingest_model_facts(
        &self,
        character_id: &CharacterId,
        batch_id: &str,
        raw_json: &str,
        sources: &[ModelSource],
    ) -> Result<Option<ModelIngestReport>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let result =
            ingest::ingest_model_facts(&store, character_id, batch_id, raw_json, sources, now)
                .map_err(MemoryEmotionError::from)?;
        if result.is_some() {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(result)
    }
}

impl MemoryHandle {
    pub fn current_value(
        &self,
        character_id: &CharacterId,
        subject: &str,
        predicate: &str,
    ) -> Result<Option<String>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        store
            .current_value(character_id, subject, predicate, now)
            .map_err(Into::into)
    }

    pub fn is_ready(&self) -> Result<bool, MemoryEmotionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.phase == DomainPhase::Ready)
    }

    pub fn last_error(&self) -> Result<Option<String>, MemoryEmotionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.last_error.clone())
    }
}

pub struct MemoryService {
    pub(super) handle: MemoryHandle,
    pub(super) data_directory: PathBuf,
    pub(super) profiles: Vec<CharacterProfile>,
    pub(super) vector_worker: Option<JoinHandle<()>>,
    pub(super) worker_done: Option<Receiver<()>>,
    pub(super) crash_evidence: Option<CrashEvidenceHandle>,
}

impl MemoryService {
    pub(super) fn new(
        data_directory: PathBuf,
        profiles: Vec<CharacterProfile>,
        clock: Arc<dyn Clock>,
        embeddings: HashMap<CharacterId, MemoryEmbeddingBinding>,
    ) -> Self {
        Self {
            handle: MemoryHandle {
                state: Arc::new(Mutex::new(MemoryState {
                    stores: HashMap::new(),
                    phase: DomainPhase::Built,
                    active_calls: 0,
                    last_error: None,
                })),
                drained: Arc::new(Condvar::new()),
                queue: Arc::new(MemoryWorkerQueue::default()),
                clock,
                embeddings: embeddings
                    .into_iter()
                    .map(|(character, binding)| (character, Arc::new(binding)))
                    .collect(),
            },
            data_directory,
            profiles,
            vector_worker: None,
            worker_done: None,
            crash_evidence: None,
        }
    }

    pub fn handle(&self) -> MemoryHandle {
        self.handle.clone()
    }
}
