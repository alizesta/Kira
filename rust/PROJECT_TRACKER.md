# Kira Rust — Emotion Migration Tracker

> **Active Branch:** `new-main`
> **Last Updated:** 2026-12-01
> **Scope:** Complete the remaining migration of deterministic emotion-system responsibilities from Python to Rust.
> **Memory Scope:** Migrate the whole Memory module (`persona_memory.py`, `evidence_memory*.py`) to Rust. Target design: [`MEMORY_ARCHITECTURE.md`](MEMORY_ARCHITECTURE.md). All memory tasks are named `Memory Task N` and are independent of the emotion tasks.

## Mandatory Tracker & Agent Rules

1. **Single Source of Truth:** Every agent MUST read this tracker before starting a task and update its status. Claim a task before coding with `[~] - @Agent`; do not work on an already claimed task without coordination.
2. **Branch Discipline:** Work on the designated working branch `new-main`. Never commit directly to `main` or the legacy `کیرا-rust` branch. Do not create extra branches or repository copies unless explicitly requested.
3. **Targeted Scope:** Read only files directly relevant to the assigned task. Do not make unrelated refactors or change unrelated behavior.
4. **Strict Character Isolation:** All emotion, memory, profile, persistence, and recovery operations MUST be scoped by `character_id` (`kira`, `ren`, `mika`). Cross-character leakage is a critical defect.
5. **Rust Quality:** Do not use `.unwrap()` or `.expect()` in non-test Rust code. Do not leave `todo!`, `unimplemented!`, placeholders, or incomplete implementations.
6. **Testing Is Owner-Managed:** The repository owner performs and is responsible for running tests and runtime verification. Agents MUST NOT run local tests, CI, or GitHub Actions for these tasks unless the owner explicitly requests it. Agents must not claim tests passed when they were not run.
7. **Completion Approval:** Once implementation and code review are complete, the agent marks the task `[x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING`. Do not leave a task in progress solely because owner-run tests are pending. Record any known verification limitation directly in the task status, not as a separate historical report.
8. **Concise Updates:** Keep task descriptions and status updates short and factual. Do not append investigation diaries, progress reports, or duplicate handoff histories to this tracker.
9. **Dependencies & Interfaces:** Inspect existing module declarations and public interfaces before changing signatures. Record any new Cargo dependency in the relevant task before adding it.
10. **No Unrequested UI/3D Scope:** Keep avatar rendering, animation, Qt/UI, and other presentation work in Python unless a task explicitly requires otherwise.

---

## Remaining Emotion Migration Tasks

### Task 1 — Rust Persistence, Recovery & Rollback
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@Hana)

**Scope**
- Move emotion-state persistence I/O and persistence orchestration into Rust.
- Implement atomic save/restore, consistency validation, recovery, and rollback for Rust-owned emotional state.
- Preserve snapshot compatibility and safe migration from existing persisted data.
- Enforce strict per-character storage boundaries for Kira, Ren, and Mika.
- Keep Python limited to the minimum application/platform adapter required to invoke the native persistence API.

**Acceptance criteria**
- Rust is the authoritative owner of emotional-state persistence, recovery, and rollback decisions.
- Interrupted or invalid writes cannot leave a partially applied character state.
- Restore and rollback cannot overwrite or expose another character's data.
- Existing supported snapshots migrate or restore safely; invalid data fails explicitly without corrupting the last valid state.

### Task 2 — Rust Emotion Parser, Prompt Builder, Library/Config & Self-Model Evidence
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING

**Scope**
- Move emotion-tag parsing and deterministic syntax/semantic normalization into Rust.
- Move construction of the emotional section of the prompt into Rust; do not move the general system prompt, persona prose, or LLM orchestration.
- Move emotion-library/config loading, schema validation, defaults, aliases, and deterministic resolution needed by the runtime into Rust.
- Remove duplicated Python emotion rules and calculations while preserving the existing character-specific behavior and output contract.
- Move deterministic structuring, normalization, validation, and policy-relevant shaping of Self-Model evidence into Rust.
- Keep raw tool results and application-specific tool collection in Python; pass them through a narrow typed boundary.
- Ensure evidence ownership, provenance, confidence, deduplication, and character association are validated and enforced in Rust.
- Preserve existing reflection and learning limits.
- Keep Python responsible for model/provider transport and presentation assets such as avatar animation/rendering.

**Acceptance criteria**
- Rust owns deterministic emotion parsing, emotional prompt-state composition, runtime library/config validation and resolution, and canonical Self-Model evidence acceptance.
- Kira, Ren, and Mika retain their intended distinct emotional profiles and behavior.
- Malformed tags/configuration are handled safely and consistently by Rust.
- Evidence cannot be attributed to the wrong character or gain unsupported provenance.
- Duplicate, malformed, low-confidence, or disallowed evidence is handled according to Rust policy.
- Python contains no duplicate authoritative implementation or fallback for the migrated responsibilities.

### Task 3 — Python Boundary Cleanup
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING

**Scope**
- Remove retired Python emotion logic, duplicate state ownership, obsolete adapters, and unintended fallback paths exposed by Tasks 1–2.
- Keep only necessary Python application glue: UI/avatar rendering, LLM/TTS/STT/provider invocation, and platform lifecycle integration.

**Acceptance criteria**
- Python contains no duplicate authoritative implementation or silent fallback for responsibilities owned by Rust.
- Only necessary application/platform and presentation adapters remain.

### Task 4 — Integration & Acceptance
**Status:** [~] - @Hana

**Scope**
- Integrate Tasks 1–3 into the production Rust emotion path.
- Update architecture and bridge documentation to reflect the final ownership boundary.
- Review compatibility, error propagation, character isolation, and startup/shutdown integration.

**Acceptance criteria**
- Rust is the single source of truth for deterministic emotional decisions, emotional state, persistence/recovery, parsing, emotional prompt-state composition, library/config policy, and Self-Model evidence policy.
- Implementation review is complete and the owner can perform final local build, tests, and Windows runtime acceptance.

---

## Memory Module Migration Tasks

Order: Memory Task 1 → 2 → 3 → 4 → 5 → 6 → 7. Tasks 2 and 3 may proceed in parallel after Memory Task 1 if their claimants coordinate on the shared store API. Chat history (`kira/chat/persistence.py`, `kira/memory.py` shim), emotion state, embedding-provider calls, and the LLM memory-writer call stay in Python.

### Memory Task 1 — Core Store, Identity, Schema & Recovery
**Status:** [ ] TODO

**Scope**
- Create workspace crate `kira-memory-engine` (lib `kira_memory_engine`, `python-extension` feature like the emotional engine). New Cargo dependencies: `rusqlite` (`bundled`, `backup`), `serde`, `serde_json`, `pyo3` (same version as the emotional engine). Record any further dependency here before adding it.
- Implement `CharacterId` (validated newtype required by every API), text-independent stable `FactId`, and an explicit `MemoryError` enum.
- Implement the per-character SQLite store at `{DATA_DIR}/memory_v2/<character_id>/memory.sqlite3` (WAL, one writer connection, separate read-only connections, no process-global lock) with schema versioning/migrations and the base tables from the architecture document (facts, evidence, summaries, voice samples, habits, processed messages, quarantine, meta).
- Verify the stored `character_id` on every open; refuse mismatches.
- Implement transactional CRUD primitives, idempotency via `processed_messages`, `integrity_check` on open, damaged-file preservation, rotating verified online backups, and restore.

**Acceptance criteria**
- Every mutation is a single transaction; an interrupted or failed write leaves no partial state.
- A database can only be opened for its own character; no API exists without a `CharacterId`.
- Corrupt files are preserved (never discarded) and recovery restores the last verified backup.
- Stable IDs do not change when a fact's text is edited.
- No Python wiring in this task.

### Memory Task 2 — Text Processing, Extraction & Evidence Ingestion
**Status:** [ ] TODO

**Scope**
- Port Persian-aware normalization, tokenization (words + trigram features), stop words, synonyms, small-talk gate, `quote_in` and `needs_recall` from `evidence_memory_index.py` to Rust. New dependency: `regex`.
- Port deterministic extraction from `persona_memory.py`: facts, preferences, value cleaning/question filtering, moments (event/promise), explicit language rules, joke detection, habit observation and habit lines, voice-sample admission (the `style_probe` classification arrives as a flag from Python).
- Port ingestion policy: evidence-quote verification, single-valued supersession, uncertainty, explicit corrections, like/dislike replacement, categories/TTL, quarantine, and validation/ingestion of LLM-written facts (the LLM call and `WRITER_PROMPT` stay in Python).
- Implement transactional `observe_message` (idempotent by message id) on top of Memory Task 1.
- Generate frozen parity fixtures from the Python implementations before any Python code is removed.

**Acceptance criteria**
- Rust output matches the frozen Python fixtures for normalization, tokens, extraction, supersession/uncertainty/correction, and model-fact validation; every intentional deviation is documented in `PARITY_MATRIX.md`.
- A fact without a verifiable quote is never stored (it goes to quarantine).
- Replaying the same message creates no duplicate facts.
- Words of the assistant never become facts about the user.

### Memory Task 3 — Retrieval Index, Ranking & Vectors
**Status:** [ ] TODO

**Scope**
- Add schema migration for the derived inverted index (postings, doc/term statistics) maintained inside the same transactions as fact writes, plus `rebuild_index`.
- Implement BM25 over candidates only (no full-corpus scan or per-query statistics rebuild), query planning, relative-score threshold, per-term document-frequency cap (documented), time/supersession/uncertain rules, pinned identity set, `rank_texts` for arbitrary text lists, and the "earlier value" marker.
- Implement vector storage with the model/dimension/index-version contract (invalidate only the derived index on mismatch), quantized in-process flat index up to a configurable cap, candidate-restricted similarity above it, reciprocal-rank fusion, and the `pending_vectors` batch API. Embedding generation stays in Python.
- Add an owner-runnable synthetic Persian benchmark (1k / 10k / 100k facts).

**Acceptance criteria**
- Lexical ranking matches the frozen Python fixtures on a fixed corpus (documented deviations only).
- Retrieval cost depends on matching postings, not on total or archived facts.
- Changing the embedding model or dimension never touches facts or evidence.
- Archived and expired facts are excluded from default recall.
- Benchmark harness reports p50/p95 retrieval latency; no result is claimed by the agent.

### Memory Task 4 — Prompt Block, Lifecycle & Consolidation
**Status:** [ ] TODO

**Scope**
- Port `build_block` and its helpers to Rust: relevance-based sections (facts, moments, summaries, older-topic digest, voice samples, habits), per-character headers, complete-line budget fitting under a caller-supplied integer budget, excerpt-around-match digest, dated rendering with unsure/changed/may-be-over marks, interest line, and follow-up query composition (`query_from_context`).
- Port extractive summaries (`summarize`, `needs_summary`, `maintain`; per-message state labels are supplied by the caller) and merge consolidation that preserves source ids.
- Implement lifecycle: TTL sweep, tiers (`active` → `archive`), archive listing/restore, retention policy reported in `stats()`. Former storage caps (40 facts / 30 moments / 12 summaries) become prompt-display budgets only.
- Implement `list_items`, `update_item`, `delete_item`, `add_note`, `forget_conversation`, `forget_all` (the latter advances the history watermark so forgotten messages are not re-imported).

**Acceptance criteria**
- Memory-block output matches frozen Python fixtures for fixed stores, queries, and budgets (documented deviations only).
- No memory is silently dropped; archive/prune actions are reported in `stats()`.
- Editing an item keeps its stable ID and updates evidence and index in the same transaction.
- Character blocks never contain another character's data.

### Memory Task 5 — Python Bridge, Migration & Cutover
**Status:** [ ] TODO

**Scope**
- Implement the PyO3 boundary (typed API from the architecture document, GIL released during native calls, per-call time budget, errors mapped to explicit Python exceptions) and build/packaging through the existing wheel and updater path used by the emotional engine.
- Rewire the application `MemoryService` (the only consumer-facing contract; public signatures unchanged) to the native engine for Initiative, ContextBuilder, RuntimeSettings, the memory window, and the system-prompt builder.
- Implement read-only, idempotent, verified import of legacy data for all characters (`kira_persona_memory*.json`, `characters/<id>/voice_memory.json`, `kira_evidence.sqlite3` and per-character evidence databases); legacy files are never modified.
- Implement history backfill from chat rows supplied by Python in batches (watermark in the store), the model-writer cursor, the vector job loop that calls the existing embedding provider, and settings mapping (`evidence_memory`, `memory_top_k`, embedding configuration).
- Add the optional Python shadow/parity harness (owner-run) comparing native output with the frozen fixtures.

**Acceptance criteria**
- After running the updater, the app uses the native memory engine with no manual steps.
- Migration is repeatable, verified by per-category counts and evidence checks, and leaves legacy files untouched (rollback via the existing rollback path).
- A failing or slow memory read degrades to no memory block for that turn with a recorded diagnostic and never blocks or breaks chat.
- Management operations (edit, delete, forget, migrate) raise explicit errors.

### Memory Task 6 — Python Boundary Cleanup
**Status:** [ ] TODO

**Scope**
- Remove `kira/persona_memory.py`, `kira/evidence_memory.py`, `kira/evidence_memory_index.py`, `kira/evidence_memory_models.py`, `kira/evidence_memory_repository.py`, `kira/evidence_memory_retrieval.py`, `kira/evidence_memory_storage.py`, and the character-scope ContextVar plumbing they own; review `kira/voice_memory.py`.
- Keep only: the application `MemoryService` adapter, embedding-provider calls (`evidence_memory_embeddings.py` or its renamed provider-only successor), the LLM memory-writer prompt/call, and UI/lifecycle glue.
- Update imports and tests; remove obsolete adapters and dead settings paths.

**Acceptance criteria**
- Python contains no duplicate authoritative implementation or silent fallback for memory responsibilities owned by Rust.
- No production module imports a removed memory module.
- Only the adapters listed in Scope remain.

### Memory Task 7 — Integration & Acceptance
**Status:** [ ] TODO

**Scope**
- Integrate Memory Tasks 1–6 into the production path; update `rust/ARCHITECTURE.md`, `rust/PYTHON_BRIDGE.md`, `PARITY_MATRIX.md` (memory rows), `docs/ARCHITECTURE_MASTER.md` and `docs/MODULE_OWNERSHIP.md` (Memory owner).
- Review startup/shutdown integration (checkpoint and backup on stop through the module lifecycle), error propagation, character isolation, and Windows packaging.
- Prepare the owner acceptance checklist: parity fixtures, isolation suite, crash-injection/recovery, migration on real data, and the 1k / 10k / 100k benchmark against the architecture targets.

**Acceptance criteria**
- Rust is the single source of truth for long-term memory storage, extraction, evidence validation, retrieval, prompt block construction, lifecycle, and recovery.
- Implementation review is complete and the owner can perform final local build, tests, benchmarks, and Windows runtime acceptance.
