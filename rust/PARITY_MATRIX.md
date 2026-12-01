# Rust emotion migration — source and acceptance matrix

**Production branch:** new-main  
**Status basis:** static source review only. The repository owner runs all tests and Windows acceptance; this file does not claim runtime verification.

| Capability | Production owner | Source status | Owner verification still required |
|---|---|---|---|
| Per-character emotional state and deterministic transitions | Rust aggregate | Implemented in the native character runtime | Native build/import; event and transition parity |
| User-state, feedback and reply classification | Rust classifier | Native facade is wired to the production mood path | Full vocabulary, invalid-input and confidence-boundary parity |
| Behavior decisions and initiative policy | Rust behavior module | Production decision adapter delegates to Rust | Decision parity, sensitive-context and deterministic tie-break cases |
| Relationship, energy, decay and emotion continuity | Rust aggregate | Native state and time progression are persisted | Timing/decay boundaries and restart continuity |
| Emotional memory, learning, self-model and reflection policy | Rust aggregate | Character-scoped facade and evidence validation are wired | Retention, provenance, confidence, deduplication and recovery |
| Emotion tag parsing and semantic normalization | Rust bridge/domain API | Python extracts transport wrappers; Rust parses supported emotion metadata and validates values | Supported syntax, malformed/partial tags and output compatibility |
| Emotion library/config validation and resolution | Rust library API | Python supplies source assets/config; Rust validates and resolves runtime policy | Kira/Ren/Mika profile parity and malformed-config rejection |
| Emotional prompt-state composition | Rust prompt builder | Production prompt path calls native builder | Prompt projection parity for chat/strict modes |
| Snapshot save/restore, recovery and rollback | Rust persistence | Native per-character sidecar operations and recovery markers are wired | Crash injection, corrupted primary fallback, rollback and restart |
| Character isolation | Rust CharacterId + per-character aggregate/store | Character IDs are carried through the native boundary and sidecar paths | Concurrent Kira/Ren/Mika isolation under Windows |
| Python application and presentation adapters | Python | Qt/UI, LLM/audio/provider calls, raw tool-result collection and avatar rendering remain application-owned | Confirm no retired Python emotion authority or silent fallback remains |

## Source review findings

- Production reads and canonical mutations are routed through the native Rust aggregate after first-access migration.
- Rust errors propagate after authority activation; the retired Python emotion engine is not a production fallback.
- The Python adapter supplies character identity, timestamps, legacy file paths and transport/application inputs. It does not own deterministic emotional decisions or interpret persisted emotional snapshots.
- Canonical state-changing events, emotional-memory writes and Self-Model evidence mutations are persisted at their mutation boundary; semantic snapshots persist time-driven progression before returning.
- Startup checks interrupted-authority markers and restores the newest valid acknowledged Rust generation before exposing the character.
- Shutdown is not the sole durability boundary because state changes are persisted as they occur. Normal application shutdown still needs its usual resource cleanup.
- The old shadow/diagnostic descriptions in earlier bridge documentation were historical and have been replaced by the current production ownership contract.

## Owner-run acceptance gates

| Gate | Required result | Status |
|---|---|---|
| Windows Rust release build | Successful build with the supported MSVC toolchain | OWNER TEST PENDING |
| PyO3 extension | Import and native API smoke test in Kira's target venv | OWNER TEST PENDING |
| Rust workspace | Format, check, Clippy and Rust tests pass | OWNER TEST PENDING |
| Python integration | Relevant emotion integration and persistence suites pass | OWNER TEST PENDING |
| Character isolation | Concurrent Kira/Ren/Mika operations show no cross-character state or file leakage | OWNER TEST PENDING |
| Persistence/restart | Save, close, relaunch and recover the last acknowledged generation | OWNER TEST PENDING |
| Fault recovery | Invalid/corrupt primary and interrupted marker recover safely without partial state | OWNER TEST PENDING |
| Rollback | Restore one character's checkpoint without affecting the other two | OWNER TEST PENDING |
| Application acceptance | Kira launches, chats, produces expected emotional prompt/avatar projections and relaunches successfully | OWNER TEST PENDING |

Do not change an owner-test status based on authored code, static inspection or the existence of test cases. The owner records the actual command/result after running it.


## Memory Engine — Python Parity and Intentional Deviations

Frozen reference cases live in `rust/memory_engine/fixtures/memory_task2_parity.json`. They were generated from the existing Python normalization, extraction, habit, and evidence-ingestion behavior before any Python implementation was removed. Task 2 does not remove Python code; the fixtures are the reference contract for the Rust port.

| Area | Python behavior | Rust behavior |
|---|---|---|
| Persian normalization and lexical features | Arabic/Persian letter and digit normalization, diacritic removal, stop words, character trigrams, synonym expansion, BM25 | Preserved; local date/hour are passed by Python so host timezone and DST remain authoritative |
| Deterministic facts/preferences | Ordered regex extraction, question filtering, uncertainty and correction flags | Ported in `extract.rs`; source quote remains attached to every extracted fact |
| Moments and language rules | Event/promise detection, explicit “X means Y” rules, TTLs | Ported; event 45 days, promise 30 days, joke 120 days |
| Joke observation | User laughter is associated with the previous assistant line if that line passes voice-sample admission | Ported with per-character `last_reply` metadata; character activation calls `reset_last_reply` |
| Voice sample admission | 12–240 characters, bad-content exclusions, plus `style_probe.classify` | Content checks are Rust-owned; style classification remains Python and is passed as a boolean |
| Fact identity | SHA-1-derived content ID | Stable character-scoped `FactId`; deterministic content identity is retained in `origin_key` |
| Assistant-origin claims about the user | Python currently stores these as `unverified` | **Intentional safety correction:** reject and quarantine them; assistant words cannot become user facts |
| Model fact expiry date | Python uses host-local `time.mktime` | **Intentional determinism correction:** parse ISO dates as UTC midnight, avoiding host/DST-dependent expiry |
| History retention | Python repository prunes old superseded/retracted rows above 5,000 and persona lists cap facts/moments | **Intentional data-retention correction:** no automatic fact/moment pruning or 40/30-item storage caps; preserve history. Voice samples remain capped at 30 and habit day keys at 400 |
| Evidence quotes | Normalize whitespace and require a literal normalized substring of the cited source | Preserved; a one-character laughter signal is accepted only when the quote equals the entire source message |

Rust unit coverage now reads the frozen fixture's actual `text` and `extraction` schema and exercises transactional observation replay, habit counters and habit-line rendering, uncertainty/correction and like/dislike supersession, assistant-origin isolation, and model-fact quote validation. These are authored tests only; owner execution remains pending. The additional rejection of assistant-origin claims is an intentional safety deviation and is asserted separately from the Python fixture's invalid-quote rejection.


| Retrieval / ranking | Python BM25 rebuilds statistics and scans live facts per query | Rust reads only matching inverted-index postings, uses persisted document/term statistics, applies the 0.35 relative threshold and a documented 2,000-posting per-feature cap |
| Vector storage / fusion | Python stores provider vectors and scans candidates for cosine similarity | Rust stores quantized vectors under a model/dimension/index-version contract, searches an in-memory flat index up to its cap or lexical/recent candidates above it, then applies RRF (k=60) |
| Expiry / pinned / prior value | Python excludes expired rows, suppresses uncertain single-valued facts when a certain value exists, pins identity and annotates recent earlier values | Rust applies the same default recall rules; archived and expired facts are not returned |
| Arbitrary text ranking | Python `rank_texts` uses BM25 over caller-supplied texts | Rust `index::rank_texts` uses the parity-preserving Persian lexical primitives |
| Synthetic performance harness | No built-in 1k/10k/100k harness | Owner-runnable `memory_retrieval_bench` reports p50/p95; no benchmark result is claimed here |

The model writer prompt and LLM call remain Python-owned. Rust accepts the resulting JSON batch, validates every citation against the supplied source events, applies supersession/uncertainty/correction policy, and commits facts, evidence, quarantine records, and the batch idempotency marker atomically.



## Memory Task 4 — Prompt and Lifecycle Source Review

| Capability | Rust owner | Source status | Owner verification still required |
|---|---|---|---|
| Prompt memory block | `memory_engine::prompt` | Character-specific headers; fact/moment/summary/digest/voice/habit/interest sections; query relevance; complete-line budget fitting | Frozen fixed-store Python output fixtures, exact section ordering and budget-boundary parity |
| Older-topic digest and follow-up query | `memory_engine::prompt` | User-only Kira digest, excerpt-around-match compaction, short anaphoric join with small-talk gate | Persian/English/mixed follow-up and excerpt parity |
| Extractive summaries | `memory_engine::prompt` + `lifecycle` | User-message extraction, caller-supplied state labels, deterministic cursor and source-id persistence | Summary selection, state-count and chat-replacement parity |
| Summary consolidation | `memory_engine::lifecycle` | Old summaries merge without losing source message IDs | Repeated consolidation and restart/idempotency checks |
| TTL and archive lifecycle | `memory_engine::lifecycle` | Expired and long-superseded facts move to archive; explicit restore; no automatic deletion | TTL boundary, archive index removal/restore and retention statistics |
| Memory-window operations | `memory_engine::lifecycle` + `store` | List/edit/delete/note/forget APIs; stable fact ID; edit clears stale evidence and refreshes index in one transaction; forget-all advances watermark | Owner CRUD, evidence and cross-character isolation checks |

Intentional Task 4 safety/retention decisions:
- No fixed storage caps: display limits are applied only while building the prompt; stored facts and moments are not silently discarded.
- Editing a fact invalidates its old evidence rows atomically rather than preserving citations that may no longer support the edited text.
- Legacy chat rows without character identity are included in the older-topic digest only for Kira; they are never attributed to Ren or Mika.
- Archive is reversible and does not delete data. No archive-size pruning policy is enabled.

- Prompt date labels and summary-written dates currently use UTC conversion for deterministic Rust rendering. The legacy Python code uses host-local time; this is a documented deviation until the Python bridge supplies an explicit local-calendar projection.
- Query recall never falls back to ranking the entire fact corpus when the retrieval engine returns no non-pinned match; this prevents unrelated memories from entering the prompt.
- Ren and Mika prompt annotations use user-relative wording rather than Kira-specific third-person pronouns. Moment entries receive the same date, uncertainty, change and expiry annotations as ordinary facts.
- Expired moment/event rows remain visible when the memory window explicitly requests archived items; active-window listing continues to omit expired moments until the archive sweep runs.
- Frozen fixed-store Python prompt fixtures are not yet present. The current Rust regression tests are implementation checks, not a substitute for Python/Rust output parity.


## Memory Task 7 — Production Integration and Owner Acceptance

| Integration surface | Source review result | Owner acceptance still required |
|---|---|---|
| Production registration | `memory` is a required ModuleManager service, registered by `feature_modules.py` and injected through Bootstrap; it is created before consumers and stopped after them in reverse creation order | Windows startup with the native wheel; verify required-module failure behavior |
| Startup and migration | Per-character native engines open on demand; store identity/integrity checks and repeatable read-only legacy migration run before the engine is cached | Migrate a copy of real Kira/Ren/Mika legacy files twice; verify counts and unchanged source files |
| Graceful shutdown | MemoryServiceAdapter blocks new worker scheduling, drains active workers with a 15-second deadline, then invokes PyO3 `checkpoint_and_backup()` for every opened character; Rust truncates WAL and writes a verified rotating backup | Graceful exit/relaunch for all characters; inspect backup generations and verify recovery after interrupted writes |
| Failure propagation | Prompt reads degrade to an empty block with a diagnostic; management errors and shutdown checkpoint failures remain explicit; no Python long-term-memory fallback | Inject native open/read/write/backup failures and verify chat continuity plus management error visibility |
| Windows packaging | The updater treats every `rust/` change and the memory adapter/migration/provider files as Rust rebuild triggers; the build script installs and import-checks both independent native wheels | Run the updater on a supported Windows installation and verify both native imports and smoke API |
| Character isolation | Engine instances are keyed by validated `kira`, `ren`, and `mika` IDs and Rust stores enforce database identity | Run simultaneous observe/retrieve/edit/forget/restart isolation scenarios across all three characters |

### Required owner-run acceptance record

- [ ] Windows release build and import of `kira_memory_engine.MemoryEngine` and `kira_emotional_engine`.
- [ ] Frozen Persian/English/mixed normalization, extraction, ingestion, retrieval and fixed-store prompt-block parity; document each intentional deviation.
- [ ] Concurrent Kira/Ren/Mika isolation for reads, writes, vectors, prompt construction, management, migration and restart.
- [ ] Crash injection during transactional writes, damaged-primary preservation, verified backup restore and shutdown checkpoint recovery.
- [ ] Repeatable migration against copies of real legacy JSON/SQLite data, with per-category/evidence/quarantine count verification and source-file hashes unchanged.
- [ ] 1k/10k/100k synthetic retrieval benchmark with measured p50/p95 compared to the architecture targets.

No item above is marked as passed by source inspection. Build, test, migration, crash-recovery, Windows runtime and benchmark execution are owner-managed.
