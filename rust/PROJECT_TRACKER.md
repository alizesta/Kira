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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@Hana)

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

**Every agent working on a Memory Task MUST first read this Memory Agent Brief and `rust/MEMORY_ARCHITECTURE.md`.**

### Memory Agent Brief (facts about the current Python memory module)

**Verification note:** this brief comes from reading `persona_memory.py`, `evidence_memory.py`, `evidence_memory_index.py`, `evidence_memory_retrieval.py`, `evidence_memory_storage.py`, `kira/memory.py`, and the architecture/ownership docs on `new-main`. NOT yet read: `evidence_memory_repository.py`, `evidence_memory_models.py`, `evidence_memory_embeddings.py`, `kira/voice_memory.py`, `kira/style_probe.py`, the `kira/services` Memory service and its Core interface, and the consumers listed below. Read them before changing any signature or porting their behavior.

**1. Scope boundary**
- IN: `kira/persona_memory.py`, `kira/evidence_memory.py`, `evidence_memory_index.py`, `evidence_memory_models.py`, `evidence_memory_repository.py`, `evidence_memory_retrieval.py`, `evidence_memory_storage.py`, the application Memory service in `kira/services`.
- OUT: `kira/memory.py` is only a compatibility shim over `kira/chat/persistence.py` (chat history; `ChatPersistence` is its sole owner). Rust never opens the chat database. Also OUT: emotion/mood state, `style_probe.classify`, embedding-provider network calls and usage telemetry (`evidence_memory_embeddings.py`, `usage_hook`), the LLM memory-writer call and `WRITER_PROMPT`, `budget_for` (route-dependent prompt budget), UI.

**2. Consumers (public contract must not change)**
- Chat observe hook (calls `persona_memory.observe(role, content)` for every saved message), system-prompt builder (`personality.build_system_prompt` appends `build_block(...)`), Initiative (memory candidate selection), RuntimeSettings (`evidence_memory.configure(settings)`), memory window UI (`list_items`, `update_item`, `delete_item`, `add_note`, `forget_conversation`, `forget_all`), optional Memory Writer (`writer_cursor`, `set_writer_cursor`, `ingest_model_facts`), character switching (`set_active_character` / `character_scope`), history backfill.

**3. Current legacy storage (read-only sources for migration)**
- Persona JSON: Kira `DATA_DIR/kira_persona_memory.json`; others `DATA_DIR/kira_persona_memory_<id>.json`. Sections: `voice`, `facts`, `moments`, `summaries`, `habits{hours[24],messages,chars,first_seen,days}`, `summarized`.
- Voice samples: Kira inside the persona JSON; others `DATA_DIR/characters/<id>/voice_memory.json`.
- Evidence SQLite: Kira `DATA_DIR/kira_evidence.sqlite3`; others `DATA_DIR/characters/<id>/kira_evidence.sqlite3`. Tables: `facts`, `evidence`, `vectors`, `quarantine`, `meta` (keys include `backfilled`, `seen_upto`, `writer_upto`), `embedding_indexes`.
- Persona item id = `sha1(kind|text)[:8]`; evidence fact id = `sha1(subject|predicate|norm(value))[:12]`; the memory window shows evidence-only items as `"ev:" + id`. Legacy-imported rows have `legacy=1`, `source_kind="legacy"`. Migration must map these ids (`origin_key`) so existing UI ids/links stay resolvable.

**4. Constants to preserve (parity)**
- Persona: MAX_VOICE 30, MAX_FACTS 40, MAX_MOMENTS 30, MAX_SUMMARIES 12, VOICE_SHOWN 5, FACTS_SHOWN 14, MOMENTS_SHOWN 8, SUMMARIES_SHOWN 3, DIGEST_LINES 8, BLOCK_BUDGET 4200, SUMMARY_CHUNK 30, SUMMARY_KEEP 40, HABIT_MIN_MESSAGES 15, TTL event 45 d / promise 30 d / joke 120 d. Notes are capped to 15 inside the 40-fact limit.
- Evidence: BM25 k1 1.4, b 0.75, MIN_BM25_RATIO 0.35, RRF_K 60, EMBED_MIN_COS 0.45 (also floor = best − 0.15), DEFAULT_TOP_K 6 (`memory_top_k` setting), PINNED_MAX 3, uncertain weight 0.7, MAX_ROWS 5000, BACKFILL_MESSAGES 3000, EVENT_TTL event 45 d / promise 30 d, DEFAULT_BUDGET 4200, "earlier value" window 14 d.
- Single-valued predicates: name, age, job, place, nick, pref_len. Pinned: name, nick, pref_len. Categories: permanent | temporary | event | unverified. Statuses: active | superseded | uncertain | retracted. Summary labels supplied by the caller come from the mood service state names (down, stressed, frustrated, excited, praise, flirt).
- Settings: `evidence_memory` ("auto" default / "off"), `memory_top_k`, embedding backend config (default off: no embedding request is ever made unless the user enables it).

**5. Behaviors that are easy to get wrong**
- Quote rule: a fact is stored only if its quote is a literal substring of the source message after Persian-aware normalization; otherwise it goes to quarantine. Assistant words are never facts about the user. Questions (including fullwidth `？` and Persian `؟`, and unmarked questions) are never facts.
- Hedged statements are stored `uncertain` and never replace a certain single-valued fact; explicit corrections ("no, my name is…") are decisive; like/dislike about the same thing replace each other; superseded rows are kept, not erased.
- Non-Kira characters get different headers and NO older-chat digest (legacy chat rows carry no character id; never attribute them to another character). Kira keeps the digest.
- `build_block` evidence layer returns `None` = "unusable, use the persona list" vs `""` = "nothing relevant". In the single Rust store this distinction must be redefined explicitly (no silent loss of memory); document the chosen semantics in `PARITY_MATRIX.md`.
- `forget_conversation` clears voice samples and summaries only (facts, moments, habits stay). `forget_all` clears everything and must not be re-imported by backfill (history watermark).
- `observe` must never raise into chat. Joke detection needs the previous assistant reply per character (`_last_reply`, reset on character switch).
- Summaries are extractive (no model call); `maintain` folds aged-out messages once `SUMMARY_CHUNK` have aged out beyond the window plus `SUMMARY_KEEP`; if the chat store was replaced (summarized > rows) counters reset.
- Habits are reported only after 15 messages and always marked "observed", never as something the user said.
- `query_from_context` joins a short turn (< 25 chars) to the previous user turn only for anaphoric follow-ups; small talk is never joined.

**6. Known defects of the Python module (fix them, do NOT port them)**
- Retrieval scans all live facts per message and rebuilds BM25 statistics each query; cosine is computed in Python over every candidate.
- Two stores (JSON + SQLite) kept in sync by manual compensating rollback (not transactional).
- The JSON file is fully read, parsed and rewritten on nearly every operation; `_save` swallows write errors (silent memory loss).
- IDs derive from text (editing text changes the id).
- Hard storage caps silently discard older persona items.
- Process-global lock and chat-thread execution of retrieval; circular persona↔evidence dependency guarded only by lock-order comments.

**7. Parity rule**
- Port behavior, not defects. Frozen fixtures are generated from the Python implementations BEFORE any Python code is deleted. Every intentional deviation is listed in `PARITY_MATRIX.md`. Retrieval fixtures cover Persian, English, mixed text, synonyms, small talk, uncertain/superseded facts, and expiry.

**8. Hard design rules (from MEMORY_ARCHITECTURE.md)**
- Store: `{DATA_DIR}/memory_v2/<character_id>/memory.sqlite3`, WAL, one writer + read-only readers, `character_id` verified on open, `CharacterId` required by every API, all mutations transactional and idempotent by message id.
- Failure: no Python reimplementation or silent fallback; a failing/slow read yields no memory block for that turn with a recorded diagnostic; management operations raise explicit errors; legacy files are never modified by migration.
- Boundary: Python passes `style_ok` flags, per-message state labels, integer budgets, vectors, and chat-history batches; Rust does no network I/O and never logs memory text above debug.
- Dependencies allowed: `rusqlite` (bundled, backup), `regex`, `serde`, `serde_json`, `pyo3` (same version as the emotional engine). Anything else must be recorded in the task first.

### Memory Task 1 — Core Store, Identity, Schema & Recovery
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING
**Progress:** Workspace crate, validated character/fact IDs, explicit errors, versioned schema, per-character WAL store, read-only readers, transactional CRUD/idempotency, integrity checks, damaged-file preservation, and verified rotating backup/restore are implemented and source-reviewed. Owner-run unit coverage is present for idempotency/rollback, stable fact IDs, character isolation, and corrupt-store recovery; tests were not run. Memory Task 2 has now finalized the recorded `regex` dependency; `rust/Cargo.lock` regeneration is pending before owner build verification. Owner performs all build/runtime verification.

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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@ChatGPT)
**Progress:** Rust text normalization/tokenization, extraction, transactional/idempotent message observation, quote/provenance validation, supersession/correction/uncertainty policy, habits, voice/joke handling, model-fact validation, and frozen Python parity fixtures are implemented and source-reviewed. `regex = 1.11` is recorded in `memory_engine/Cargo.toml`; no legacy Python implementation was removed. `rust/Cargo.lock` still needs regeneration before a `--locked` owner build; Cargo is unavailable in this execution environment, so lockfile generation and all tests/builds remain owner-pending.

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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@Hana)
**Progress:** Schema v2 migration, transactional postings/statistics, candidate-only BM25, hybrid RRF retrieval, quantized vector storage/batching, contract invalidation, and the 1k/10k/100k benchmark harness are implemented. Static code review fixed the missing SQLite OptionalExtension import, enabled full-corpus semantic search below the flat-index cap without duplicating pinned identity facts, fixed NULL handling when indexing facts without evidence, hardened vector metadata/scale validation, removed stale pending-vector entries during rebuild, corrected duplicate fresh-schema index creation, made v1 migration plus index rebuild atomic, initialized retrieval counters during migration, added schema/counter integrity checks on open, and stabilized lexical query-term iteration so BM25 accumulation is deterministic. No tests/builds were run.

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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER FIXTURE CAPTURE & TESTING PENDING (@ChatGPT)

**Progress:** Prompt/lifecycle source review and targeted fixes are complete: query recall no longer falls back to unrelated corpus facts; Ren/Mika annotations use user-relative wording; moments include date/status annotations; expired moments remain visible in archive listings. Added regression tests for relevance, character wording, and archive visibility. Owner must capture/compare frozen fixed-store Python prompt fixtures and run the Rust build/tests; none were run here.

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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@Hana)

**Implementation**
- Added `rust/memory_engine/src/python.rs` with the `kira_memory_engine.MemoryEngine` PyO3 class, validated per-character database ownership, GIL release, bounded read workers, explicit validation/storage/timeout exceptions, and typed APIs for observation, retrieval, prompt building, lifecycle, writer cursors, history backfill, vectors, health, statistics, and legacy import.
- Added the Maturin package metadata and wired the existing Windows Rust build script and updater to build/install both native wheels. The updater now fails instead of silently falling back to Python memory.
- Rewired the existing `MemoryService` contract and the prompt, runtime-settings, memory-window, reflection, and model-writer paths to the shared native service. `memory_top_k`, embedding configuration, usage hooks, and per-character cursors are mapped; the model writer remains gated by `brain_memory_writer`.
- Added read-only, repeatable migration for all three characters, including persona facts/moments, summaries, habits, voice samples, evidence facts/quotes, supersession links, quarantine rows, and legacy cursors. Legacy list IDs are retained through origin-key aliases; migration is marked complete only after native category/evidence counts verify. No legacy source is modified.
- Added background initialization/live observation, 500-row character-scoped history backfill with original timestamps and Rust watermarks, the Python embedding-provider vector worker, verified shutdown checkpoints, and the optional isolated fixture parity harness `scripts/memory_shadow_parity.py`.
- Static review made quarantine imports replay-safe, prevents stale summary cursors from deleting imported summaries, rejects incomplete/rejected migration batches before writing the completion marker, preserves naive-UTC chat timestamps during local habit backfill, and retries backfill requests that arrive while a worker is active.
- Runtime settings initialize the memory dependency in order and pass the usage-ledger callback to embedding requests. Forget-all reads a strict per-character chat watermark; Rust rejects stale queued observations transactionally and advances backfill watermarks monotonically, preventing deleted history from repopulating memory.

**Owner verification**
- No Cargo build, Python import, tests, migration against real user data, benchmark, or GitHub Actions run. Those remain owner-run acceptance gates.

**Acceptance criteria**
- After running the updater, the app uses the native memory engine with no manual steps.
- Migration is repeatable, verified by per-category counts and evidence checks, and leaves legacy files untouched (rollback via the existing rollback path).
- A failing or slow memory read degrades to no memory block for that turn with a recorded diagnostic and never blocks or breaks chat.
- Management operations (edit, delete, forget, migrate) raise explicit errors.

### Memory Task 6 — Python Boundary Cleanup
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@ChatGPT)

**Progress:** Removed the duplicate Python persona/evidence memory implementations and their module-owned character-scope ContextVar plumbing. Production long-term memory now uses only the Rust-backed MemoryServiceAdapter; the Python embedding module is provider-only and no longer imports the retired evidence domain models. Removed the obsolete evidence_memory setting and its silent legacy gate; the model writer remains controlled by brain_memory_writer. Updated the memory dialog's failure wording and rewrote the memory architecture note. Replaced tests that exercised deleted Python implementations with Python/Rust boundary regressions and updated brain writer/reflection tests to use the native service adapter. memory_migration.py remains as a read-only one-time importer for legacy JSON/SQLite data. Reviewed voice_memory.py: it manages TTS/ASR model resources only and is unrelated to long-term memory, so it remains unchanged. Tests were not run; owner-run verification remains.

**Scope**
- Remove kira/persona_memory.py, kira/evidence_memory.py, kira/evidence_memory_index.py, kira/evidence_memory_models.py, kira/evidence_memory_repository.py, kira/evidence_memory_retrieval.py, kira/evidence_memory_storage.py, and the character-scope ContextVar plumbing they own; review kira/voice_memory.py.
- Keep only: the application MemoryService adapter, embedding-provider calls (evidence_memory_embeddings.py or its renamed provider-only successor), the LLM memory-writer prompt/call, and UI/lifecycle glue.
- Update imports and tests; remove obsolete adapters and dead settings paths.

**Acceptance criteria**
- Python contains no duplicate authoritative implementation or silent fallback for memory responsibilities owned by Rust.
- No production module imports a removed memory module.
- Only the adapters listed in Scope remain.
### Memory Task 7 — Integration & Acceptance
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@ChatGPT)
**Progress:** Reviewed production ModuleManager registration/order, per-character startup/migration, native error behavior and Windows updater triggers. Added a PyO3 checkpoint/backup API and MemoryServiceAdapter shutdown handling that blocks new workers, drains active workers with a 15-second deadline, checkpoints each opened character store and releases handles on disposal; added source regression coverage. Updated Rust architecture/bridge/parity docs and both master ownership documents with the production boundary and owner acceptance checklist. Static review found and fixed a duplicate PyO3 `checkpoint_and_backup` method that would prevent the memory extension from compiling, removed the retired `PersonaMemoryService` alias (required by the boundary regression), made corrupt archive-count and history-watermark metadata fail explicitly instead of silently defaulting, added regression tests for the forget-all watermark guard and retrieval-counter consistency, stabilized lexical term iteration for deterministic BM25 scores, and made vector counters strict with derived-row consistency checks on database open. Memory Task 2 source implementation is complete; `rust/Cargo.lock` still needs regeneration for `regex`/`rusqlite` and the workspace memory crate. No tests, builds, migration, crash-recovery checks or benchmarks were run; all runtime acceptance remains owner-managed.

**Scope**
- Integrate Memory Tasks 1–6 into the production path; update `rust/ARCHITECTURE.md`, `rust/PYTHON_BRIDGE.md`, `PARITY_MATRIX.md` (memory rows), `docs/ARCHITECTURE_MASTER.md` and `docs/MODULE_OWNERSHIP.md` (Memory owner).
- Review startup/shutdown integration (checkpoint and backup on stop through the module lifecycle), error propagation, character isolation, and Windows packaging.
- Prepare the owner acceptance checklist: parity fixtures, isolation suite, crash-injection/recovery, migration on real data, and the 1k / 10k / 100k benchmark against the architecture targets.

**Acceptance criteria**
- Rust is the single source of truth for long-term memory storage, extraction, evidence validation, retrieval, prompt block construction, lifecycle, and recovery.
- Implementation review is complete and the owner can perform final local build, tests, benchmarks, and Windows runtime acceptance.
