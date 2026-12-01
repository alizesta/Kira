> **Status:** Memory Finalization Tasks 1–4 and Structure Tasks 1–3 have source implementations recorded as complete in the tracker. Memory Finalization Task 5 remains owner acceptance on real data; Task 6 is blocked until that acceptance passes and the owner approves. `rust/Cargo.lock` has been generated, but workspace builds, extension imports, tests, real-data migration, crash recovery and 1k/10k/100k benchmarks remain owner verification gates. No runtime or benchmark result is claimed.
> **Replaces:** `kira/persona_memory.py` and `kira/evidence_memory*.py` (the whole Memory module, not individual files).
> **Not in scope:** chat history (`kira/chat/persistence.py`, `kira/memory.py` is only its compatibility shim), emotion engine, avatar/UI, provider transport.

## 1. Goals

1. One authoritative owner of long-term memory per character, written in Rust.
2. Retrieval cost depends on the number of *matching* facts, not on the total size of memory (memory grows for years).
3. Every memory mutation is one transaction; no dual-write between a JSON file and a database.
4. Strict character isolation that is enforced by types and by the store itself, not by convention.
5. Python keeps only what needs Python: LLM calls, embedding-provider calls, UI, application lifecycle.

## 2. Ownership boundary

| Responsibility | Owner after migration |
|---|---|
| Fact/moment/summary/voice-sample/habit storage, schema, recovery, backup | Rust |
| Text normalization (Persian-aware), tokenization, synonyms, small-talk gate | Rust |
| Deterministic extraction (facts, preferences, moments, language rules, habits, jokes) | Rust |
| Evidence validation (quote must be a literal substring), supersession, uncertainty, TTL, quarantine | Rust |
| Validation/ingestion of LLM-written facts (JSON from the writer) | Rust |
| Inverted index, BM25, vector storage and similarity, fusion, pinned set | Rust |
| Memory block for the system prompt (relevance, budget, headers, digest) | Rust |
| Extractive summaries, consolidation, tiering, retention | Rust |
| LLM memory-writer prompt and the LLM call | Python |
| Embedding generation (provider/Ollama/API calls, cooldowns, usage telemetry) | Python (vectors are passed to Rust) |
| Style classification of a reply (`style_probe`) | Python (result passed as a flag) |
| Chat history rows (source for backfill) | Python (`ChatPersistence`), passed in batches |
| Prompt budget per route (`budget_for`) | Python (passes an integer budget) |
| Memory window UI, settings page | Python |

Rust never opens the chat database and never performs network I/O.

## 3. Crate layout

New workspace crate `kira-memory-engine` (lib `kira_memory_engine`, PyO3 extension, separate wheel from the emotional engine).

```
rust/memory_engine/src/
  lib.rs            public API + module declarations
  ids.rs            CharacterId (validated newtype), FactId (stable, text-independent)
  error.rs          MemoryError enum (explicit, serializable to Python exceptions)
  store/            sqlite connection pool, schema + migrations, transactions, backup, recovery
  text/             normalization, tokens, trigram features, synonyms, small-talk gate
  extract/          facts, preferences, moments, language rules, habits, jokes, voice-sample admission
  ingest/           supersession, uncertainty, corrections, categories/TTL, evidence validation, quarantine, model-fact validation
  index/            inverted index (postings), BM25, rank_texts
  vectors/          vector storage, index contract, quantized flat index, candidate-restricted similarity
  retrieve/         query planning, fusion (RRF), pinned set, time/supersession filters
  prompt.rs         memory block builder, budget fitting, digest, interest line, follow-up query
  lifecycle.rs      TTL sweep, tiers (active/archive), summaries, consolidation, retention
  migrate/          read-only import of legacy JSON + SQLite, verification
  python.rs         PyO3 boundary (feature `python-extension`)
```

## 4. Storage design

One SQLite database per character (WAL mode, `synchronous=NORMAL`, foreign keys on):

`{DATA_DIR}/memory_v2/<character_id>/memory.sqlite3` — the same layout for kira, ren and mika (no special-cased legacy path).

- `meta(key, value)`: `schema_version`, `character_id` (verified on every open; a mismatch refuses to open), `history_watermark`, `writer_cursor`, `migrated_from`, corpus statistics (`doc_count`, `total_doc_len`).
- `facts`: `id` (stable, generated, independent of text), `character_id` (CHECK), `subject`, `predicate`, `value`, `text`, `category` (permanent|temporary|event|unverified), `status` (active|superseded|uncertain|retracted), `tier` (active|archive), `source_kind`, `valid_from`, `valid_to`, `supersedes`, `legacy`, `origin_key` (legacy id / content hash, for idempotent import), `created_at`, `updated_at`.
  Moments (event/promise/joke) are facts with those predicates; the editable "memory window" list is a view over `facts` plus `summaries`.
- `evidence(fact_id, message_id, speaker, quote, created_at)`: UNIQUE(fact_id, quote); a quote is stored only after the substring check.
- `summaries(id, text, ts, count, source_ids)`, `voice_samples(id, text, ts)`, `habits` (hour buckets, message/char counters, first_seen, distinct days).
- `processed_messages(message_id)`: makes observation and backfill idempotent (replays never duplicate facts).
- `quarantine(reason, payload, created_at)`: rejected facts, kept for inspection.
- Derived (rebuildable, never authoritative): `postings(term, fact_id, tf)`, `doc_stats(fact_id, len)`, `term_stats(term, df)`, `vectors(fact_id, model_tag, dim, blob)`, `embedding_indexes(model_tag, version, dims, ...)`, `pending_vectors`.

Writes use one writer connection per character behind a mutex; readers use separate read-only WAL connections, so a long write never blocks a read and there is no process-global lock.

## 5. Write path

`observe_message(character, message_id, role, text, now, flags)` runs as a single transaction:
extract → validate evidence → supersede/replace → update facts, habits, joke moment → update postings and corpus statistics → enqueue vector work → mark message processed. Failure rolls the whole transaction back and returns an explicit error; nothing is half-applied.

## 6. Retrieval design

1. Normalize the query; apply the small-talk gate.
2. Expand with synonyms; build features (words + trigrams) exactly as the Python implementation did (parity fixtures).
3. Read postings only for the query features (default per-term document-frequency cap: 2,000; features above the cap are skipped to bound very-common trigram expansion).
4. BM25 over the candidate set using stored `doc_stats`/`term_stats` and O(1) corpus counters (no full-corpus scan, no per-query statistics rebuild).
5. Apply the relative-score threshold, the `valid_to` filter, the superseded/uncertain rules, and the uncertain weight.
6. If a query vector is supplied and an index with a matching contract exists: cosine over the candidate set plus a bounded recent set, and a flat scan over a quantized in-process index when the character has at most the configured cap of vectors. Fuse with reciprocal-rank fusion.
7. Add the pinned identity set (name, nickname, answer-length preference) and the compact likes/dislikes line.

Vector generation stays in Python; Rust stores, validates dimension/model contracts, invalidates only the derived index when the contract changes, and searches.

## 7. Prompt block

`prompt.rs` builds the memory section of the system prompt (facts, moments, summaries, older-topic digest, voice samples, habits and compact interests) under an integer character budget, with per-character headers and complete-line fitting. It applies query relevance, date/status annotations, a bounded excerpt around digest matches, and short anaphoric follow-up composition. The general system prompt, persona prose and LLM orchestration stay in Python. Fixed-store Python parity fixtures and owner verification remain acceptance gates.

## 8. Lifecycle and growth

- `lifecycle.rs` implements extractive summaries, message-cursor maintenance, source-id-preserving consolidation, TTL/age archive sweeps, archive restore, memory-window list/edit/delete, notes, forget operations, and retention statistics.
- Storage caps no longer exist; former caps (40 facts, 30 moments, 12 summaries) become *prompt-display budgets* only.
- Expired events/promises and long-superseded facts move to `tier=archive`: removed from the postings index and from default recall, still listable and restorable. Nothing is automatically deleted; archive actions are counted in `stats()`.
- Old summaries are merged with their source ids preserved.
- `forget_all` clears all memory-owned rows in one transaction, advances both the history watermark and writer cursor, compacts the SQLite file, and removes recovery snapshots so forgotten messages or backups cannot restore the old memory. `forget_conversation` clears summaries and voice samples only.

## 9. Failure and isolation model

- `CharacterId` is a validated newtype required by every API; an API without it does not compile. The database also verifies its own `character_id` on open and via CHECK constraints.
- Corrupt database: `integrity_check` on open, damaged file preserved under a distinct name, restore from the latest verified online backup (SQLite backup API, rotating, taken at checkpoints and shutdown). Derived tables are rebuilt by `rebuild_index`.
- Every read accepts a time budget. If it is exceeded or the store is unavailable, the call returns a typed degraded/error result; the chat path then continues with no memory block for that turn and records a diagnostic counter. Python contains no reimplementation or fallback of memory logic.
- Management operations (edit, delete, forget, migrate) raise explicit errors to the caller.
- Rust performs no network I/O and does not log memory text above debug level.

## 10. Python boundary (typed, narrow)

Open/close per character; `observe_message`; `retrieve`; `build_block`; `list_items/update_item/delete_item/add_note`; `forget_conversation/forget_all`; `maintain/needs_summary`; `ingest_model_facts`; `next_vector_batch/save_vectors`; `ingest_history_batch` + watermark/writer cursor; `stats/health/rebuild_index`. Native calls release the GIL. The application-level `MemoryService` stays the only Python consumer-facing contract (Initiative, ContextBuilder, RuntimeSettings, memory window, system-prompt builder); its public signatures do not change.

## 11. Migration

Read-only import from `kira_persona_memory*.json`, `characters/<id>/voice_memory.json`, `kira_evidence.sqlite3` and `characters/<id>/kira_evidence.sqlite3`, per character. Writes are idempotent at the record level (facts by `origin_key`, evidence by fact/quote, summaries and voice samples by ID); the migration marker is written only after category and identity verification. An interrupted import can be retried without duplicating already-written records. The importer rejects malformed or oversized bundles instead of silently truncating them (100,000 facts/summaries/voice/quarantine records, 100,000 evidence rows per fact, 1,000,000 evidence rows total). Duplicate legacy quotes are normalized to the Rust evidence uniqueness constraint. Legacy files are never modified or deleted by the engine; the existing `rollback.bat` path plus the untouched legacy files provide rollback. The owner can run `scripts/audit_native_memory_migration.py` with a copied data directory; the harness migrates disposable copies per character, compares category identities/counts, and checks that original and copied legacy files remain byte-for-byte unchanged.

## 12. Targets and verification

Targets (to be measured by the owner; no result is claimed here): retrieval p95 ≤ 25 ms at 100 000 facts excluding embedding-provider time; observation write ≤ 10 ms per message; retrieval cost independent of archived/unrelated facts; zero cross-character reads in the isolation suite.
Evidence: frozen parity fixtures generated from the Python implementations (normalization, extraction, BM25 on a fixed corpus, memory-block output), property tests for supersession/TTL/isolation, crash-injection tests for transactions and recovery, and a synthetic Persian benchmark at 1k/10k/100k facts. Tests are run by the repository owner.

## 13. Dependencies (recorded per tracker rule 9)

`rusqlite` (features `bundled`, `backup`), `regex`, `serde`, `serde_json`, `pyo3` (already used by the emotional engine). No other crates. IDs, time and errors use `std` only.


## 12. Python bridge and first-open migration (Memory Task 5)

The application now uses `kira_memory_engine` through the singleton `kira.services.memory_service.MemoryService`. The bridge binds one `CharacterId` per engine instance, releases the GIL for native operations, applies a 250 ms budget to chat-path reads, and maps validation, storage and timeout failures to Python exceptions. The prompt path degrades to an empty memory block on a failed/slow read and logs the diagnostic; management methods do not swallow errors.

Legacy import is read-only and repeatable. It imports Kira/Ren/Mika persona facts and moments, summaries, habits, voice samples, evidence facts and quotes, quarantine records, and the old history/writer cursors. Legacy IDs are retained as `origin_key` aliases so existing memory-window edit/delete IDs continue to work. Old supersession references are remapped to native fact IDs after the first import pass. Fact origins, summary IDs and voice IDs are verified through uncapped identity queries rather than display-list limits. Malformed or oversized SQLite sources are rejected by count preflight before their rows are loaded. Malformed persona collections, conflicting summary IDs, malformed source references and invalid habit data fail closed before any native import writes; Rust independently validates the complete habit object (counter bounds, 24-hour shape, real calendar dates, duplicate days and timestamps) before importing other records. Missing legacy habits remain absent. Conflicting evidence facts sharing one persona ID and duplicate persona records with conflicting content are rejected rather than silently merged. Supersession links and legacy aliases are validated before import; malformed JSON or malformed IDs fail closed instead of being silently dropped. All valid legacy voice samples are imported (rather than silently limiting the import to the last 30), and both optional `first_seen` and `first_seen_date` habit fields are preserved. Record writes are replay-safe, including quarantine deduplication and evidence quote uniqueness after persona/evidence fact merging. A pre-existing native fact that reuses a legacy origin key with different source content is rejected rather than silently accepted. The native migration marker is committed only after per-category counts and identities, including evidence and quarantine, are verified. Derived vectors are regenerated through the existing Python embedding provider; source JSON and SQLite files are never modified.

Chat-history backfill is a background, per-character worker. Python supplies ordered rows in batches of at most 500 with original local date/hour/timestamp and the style-probe result. Rust records processed message IDs and advances the watermark only after a batch succeeds. Runtime settings map `memory_top_k`, embedding backend/model/provider, and usage reporting into the native service; model-writer enablement remains controlled by `brain_memory_writer`. The optional writer still runs as a Python LLM call; Rust validates the returned facts, quote provenance, idempotency, and writer cursor.

The updater builds and installs both Rust wheels. If either native extension fails to build or import, update exits with an error and does not silently revert memory authority to Python. Owner-run build, fixture, migration-on-real-data, and Windows runtime acceptance remain pending.
