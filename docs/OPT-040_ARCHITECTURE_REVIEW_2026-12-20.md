# OPT-040 Independent Architecture Re-review (2026-12-20)

**Reviewer:** GPT-6, fresh second-pass reviewer (separate from the 2026-12-17 Claude review). This review made no runtime/source-code changes and does not claim to be an external human certification.

**Source baseline:** `new-main` at `3e446d4de26d53b738fd6a6d7a93d3b1a721e7b7`. The subsequent OPT-040 claim commit changes only `PROJECT_TRACKER.md`; it does not change the audited runtime source.

**Verdict: NOT CERTIFIED.** The current design has a sound layered foundation, but known dependency-direction exceptions, an oversized Host composition function, and missing target-machine evidence prevent a 10/10 result. No critical or high-severity defect was confirmed in this source-only pass; medium findings remain open. Owner acceptance and a genuinely independent final sign-off are still required.

## Scope and method

Reviewed the current root architecture reference, Rust workspace membership, `scripts/dependency_rules.json`, crate manifests and roots for `kira-app`, `kira-host`, `kira-chat`, `kira-providers`, `kira-ipc`, `kira-voice-runtime`, `kira-vision`, `kira-desktop`, `kira-memory-engine`, `kira-emotional-engine`, and the production Host bootstrap path.

The review checks responsibility ownership, dependency direction, runtime/lifecycle ownership, transport boundaries, persistence and secret isolation, observability, and evidence quality. It is a static source review. No local build, test, benchmark, Windows installation, or runtime acceptance was executed in this review.

## Scorecard

| Dimension | Score / 10 | Evidence and limitation |
|---|---:|---|
| Architecture and ownership | 7 | Clear UI → Tauri → Host → App Runtime → domain/adapter structure; Chat, Providers, Voice, Vision and Desktop have recognizable owners. Host bootstrap remains a large mixed wiring function. |
| Dependency integrity | 6 | Layer rules are explicit and mechanically represented. Domain → SQLite adapter and App → Voice runtime exceptions remain active (OPT-022/023). |
| Core independence | 7 | Core contracts and IPC are transport-neutral; domain logic is Rust-owned. Memory/Emotion still link concrete SQLite implementation dependencies. |
| Web Shell quality | 8 | UI is documented as presentation-only and consumes generated versioned bridge contracts. Windows WebView visual/accessibility acceptance is not evidenced by this audit. |
| Contract integrity | 7 | Canonical IPC schema, dispatcher and generated TypeScript contracts exist. Latest IPC verification run was still in progress at review time; no fresh pass is claimed. |
| Runtime reliability | 7 | One Host-owned Runtime lifecycle, ordered recovery/start and reverse shutdown are present. Full Windows lifecycle/installed-app acceptance remains incomplete. |
| Data integrity | 7 | Domain-owned state, credential vault boundary, backup and recovery mechanisms exist. Storage implementation leakage and owner-profile acceptance remain. |
| Security and privacy | 7 | Secrets and privileged desktop operations are Rust-side and policy-gated. Windows Credential Manager and privileged desktop acceptance are not fully closed. |
| Observability and recovery | 7 | Crash evidence, diagnostics, startup health and bounded event delivery are present. End-to-end recovery evidence on the owner machine is incomplete. |
| Performance and verification | 4 | Measurement hooks exist, but no accepted Windows target-hardware baseline/SLO set supports a 10/10 claim. Mock microbenchmarks are not end-to-end evidence. |

**Mean: 6.7/10.** Scores are evidence-capped; an implemented mechanism does not receive full credit without execution evidence.

## Findings

### M1 — Domain crates own concrete SQLite persistence mechanics
**Severity: Medium · Follow-up tasks: OPT-082 (Emotion), OPT-083 (Memory)**

Both domain crates depend on `kira-sqlite` and directly declare `rusqlite`; this is not a manifest-only dependency leak. Emotion's `journaled_store.rs` owns the complete checkpoint/journal transaction, generation counter, schema contract, rotating backup, corruption preservation and restore flow. Memory's `MemoryStore` contains `Mutex<Connection>`, a pooled read-connection collection, and SQL-backed transaction/recovery operations across its `store/` modules. `kira-app::MemoryEmotionServices` directly calls `MemoryStore::open` and the Emotion `save_checkpoint` / `load_checkpoint` / `has_database` functions. Removing the Cargo edges without relocating these mechanics and injecting typed ports would either break behavior or merely hide the dependency.

**Required closure:** OPT-082 moves Emotion checkpoint persistence behind an Emotion-owned port and a Host-provided SQLite adapter; OPT-083 separately does the same for Memory's much broader store API. Preserve all existing database formats, transaction semantics, character isolation, recovery and backup behavior; no new crate or second store without owner approval. Do not duplicate stores or introduce a second persistence abstraction in parallel.

### M2 — Application layer directly depends on the Voice runtime adapter
**Severity: Medium · Historical exception tag: OPT-023 (no active tracker entry found)**

`kira-app/Cargo.toml` directly depends on `kira-voice-runtime`, while the dependency rules explicitly record this application → adapter edge as an exception. Voice service policy and lifecycle belong in App; audio engine/device mechanics belong behind a port implemented by the runtime adapter.

**Required closure:** invert the dependency through a typed App-owned port and Host-supplied adapter; preserve current voice session lifecycle, cancellation and device ownership. Remove the exception only after parity and lifecycle tests pass.

### M3 — Host bootstrap is a composition hotspot
**Severity: Medium · Related work: OPT-077 (currently deferred/inactive)**

`Host::start_with_crash_evidence_sink` constructs persistence, profiles, settings, credentials, Voice, Vision, Emotion/Memory, providers, News, Kode, tools and IPC registrations in one long function. This makes ownership changes and phase-order review harder and increases merge-conflict risk.

**Boundary:** this is not authorization to start OPT-077. The owner explicitly deferred bootstrap decomposition. Keep the existing single Host composition root and Runtime; do not split the function until the owner reactivates the deferred work. If reactivated, first extract behavior-identical named phases and prove order/failure semantics before moving code into files.

### M4 — Host module visibility is a documented test seam, not a confirmed defect
**Severity: Informational · Not scored as an architecture defect**

The broad `pub mod` surface in `kira-host/src/lib.rs` initially looked wider than the production API. Follow-up inspection of current integration tests confirms that fixtures directly import internal adapters including `startup_health`, `crash_evidence_file`, `credential_vault`, `mcp_config_store`, `chat`, `sqlite_store`, `history`, `research_store`, and `mic_test`. The crate root already documents these as workspace integration seams and directs production consumers to `bootstrap::Host`.

**Decision:** do not reduce visibility until tests are deliberately moved behind unit-test seams or a supported test-support facade. A visibility-only cleanup now would break fixtures without improving production dependency direction. M4 is therefore reclassified as an encapsulation follow-up, not a current finding.

## Confirmed strengths

- The Rust workspace has explicit kernel, domain, application, adapter and composition layers.
- `kira-host` is the production composition boundary; UI/Tauri shims forward typed IPC rather than owning domain policy.
- `kira-chat` owns provider-neutral routing, context, queue and gateway policy; `kira-providers` owns provider wire adapters.
- `kira-vision` owns consent/gating policy; `kira-desktop` owns desktop capability adapters; privileged mutation remains behind the shared authorization/execution path.
- `kira-voice-runtime` documents that consent, character policy and provider selection remain outside the audio mechanics layer.
- Research remains an opt-in prototype rather than a second production runtime.

## Evidence status

The root tracker records green UI checks (188 tests, typecheck, production build), Windows Secret Lifecycle and Gemini Provider Reliability workflows, plus unresolved Windows/owner acceptance. IPC Dispatch Verification run `50552889562` has now completed: cross-platform IPC dispatcher regressions passed; on Windows, IPC library tests, dispatch-metadata regressions, Event Viewer regression and the release build of `kira-voice-asr-host` passed, but the Tauri Host dispatch-pool test step failed before running because Cargo refused to update `ui/src-tauri/Cargo.lock` under `--locked`. This is a lockfile/reproducibility blocker, not evidence of an architecture runtime failure; it still prevents a green Windows desktop verification result. These are repository-recorded results, not tests executed by this review. The tracker also records unresolved Windows lifecycle and installed-profile checks; none are silently promoted to passes here.

## Closure order

1. Owner must explicitly authorize follow-up work for the historical OPT-022/023 dependency exceptions; neither ID currently has an active entry in the root tracker. Remove Memory/Emotion → SQLite and App → Voice adapter edges only through scoped, tested changes.
2. Reassess M4 encapsulation without breaking integration tests.
3. Keep OPT-077 inactive unless the owner explicitly reactivates it; if reactivated, split only the composition function, not the Runtime/event/store ownership model.
4. Record target-Windows build, lifecycle, credential, desktop and performance evidence. A Linux pass or source inspection is not Windows acceptance.
5. Obtain owner acceptance and a separate final independent sign-off.

**Final decision:** OPT-040 remains open and uncertified. The architecture is directionally sound, but it is not 10/10 and should not be described as such.
