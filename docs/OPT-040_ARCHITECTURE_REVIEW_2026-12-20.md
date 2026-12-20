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

### M1 — Memory domain still owns concrete SQLite persistence mechanics
**Severity: Medium · Follow-up task: OPT-083 (Memory); OPT-082 (Emotion) completed**

The Emotion side of this finding is now closed: `kira-emotional-engine` no longer declares `kira-sqlite` or `rusqlite`; checkpoint persistence is exposed through the engine-owned port and implemented by the existing Host adapter. Cross-platform Emotion Persistence runs `50583914833` and `50584060631` passed on Linux and Windows, including lockfile reproducibility, Host adapter, durable recovery, legacy sidecar migration/restart and chat-turn persistence. Memory remains a concrete SQLite implementation inside `kira-memory-engine`: `MemoryStore` owns `Mutex<Connection>`, a pooled read-connection collection, writer transaction state and vector-index state across its `store/` modules. `kira-app::MemoryService::recover` still calls `MemoryStore::open` directly. Removing the Cargo edges without relocating these mechanics and injecting a typed domain-owned port would either break behavior or merely hide the dependency.

**Required closure:** OPT-082 is complete. OPT-083 must move Memory persistence behind a domain-owned port and a single SQLite adapter at the existing Host composition boundary. Preserve schema v3, per-character isolation, reader pooling, writer transaction boundaries, pending-forget precedence, corruption preservation, vector-index consistency and backup/restore. Do not add a new crate, second store or parallel persistence abstraction.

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

Repository-recorded evidence has materially advanced since the initial review: Emotion Persistence runs `50583914833` and `50584060631` passed Linux and Windows; IPC Dispatch Verification `50583914844` passed Linux and Windows, including Tauri Host dispatch pool, Event Viewer, compaction/checkpoint and generated UI bridge checks; Secret Lifecycle `50583141207`, Voice Live Transport `50583141217` and Gemini Provider Reliability `50583034528` passed their focused workflows. These are CI results, not tests executed by this review. Windows installed-app acceptance remains open. Windows Installer `50584779301` reached Bootstrap isolation with desktop/Host build, Host IPC and all Self-Observation filters green. The four measured p50/p95/p99 groups were guidance ordinary `7.4/7.4/8.1 µs`, guidance diagnostic `318.7/343.8/376.3 µs`, intent ordinary `7.2/7.3/12.1 µs`, and intent diagnostic `317.6/342.4/369.8 µs`. Bootstrap isolation now has one remaining failure: `turn_attachments_survive_a_restart` crashes with `0xc0000005` even in isolation; the other 18 tests pass individually. No WER dump was produced. No green Windows Installer or installed-app acceptance is claimed.

## Closure order

1. OPT-082 (Emotion → SQLite) is complete. OPT-083 (Memory → SQLite) remains blocked until Host Bootstrap/Shutdown validation stabilizes. The App → Voice adapter edge still requires an owner-approved typed port and parity tests; historical OPT-023 has no active tracker entry.
2. Reassess M4 encapsulation without breaking integration tests.
3. Keep OPT-077 inactive unless the owner explicitly reactivates it; if reactivated, split only the composition function, not the Runtime/event/store ownership model.
4. Record target-Windows build, lifecycle, credential, desktop and performance evidence. A Linux pass or source inspection is not Windows acceptance.
5. Obtain owner acceptance and a separate final independent sign-off.

**Final decision:** OPT-040 remains open and uncertified. The architecture is directionally sound, but it is not 10/10 and should not be described as such.

## Evidence addendum — 2026-12-20

This addendum updates execution evidence only; it is **not** a new independent certification and does not change the original evidence-capped score of **6.7/10**.

- **Emotion persistence boundary:** OPT-082 is closed. `kira-emotional-engine` no longer depends on SQLite infrastructure; Host owns the adapter. Runs `50583914833` and `50584060631` passed on both Linux and Windows.
- **Memory persistence boundary:** still open under OPT-083. `kira-memory-engine` directly depends on `kira-sqlite` and `rusqlite`; the concrete `MemoryStore` remains in the domain crate, and App opens it directly. The required Host adapter/factory refactor has not been implemented.
- **IPC/compaction:** run `50583914844` passed Linux and Windows, including the Tauri Host dispatch pool and compaction/checkpoint checks. BUG-096 therefore has only installed Windows `/compact` UI/checkpoint acceptance left.
- **Voice/secrets/provider:** focused workflows `50583141217`, `50583141207` and `50583034528` passed. Their installed Windows consent, credential migration/restore and latency acceptance remain in Local Tester.
- **Bootstrap/Shutdown:** Windows Installer run `50584779301` includes corrected exact test filters and the zero-test guard. Desktop/Host build and tests, AIWU/Host IPC and all four Self-Observation filters passed; each filter executed exactly one test. Measured p50/p95/p99: guidance ordinary `7.4/7.4/8.1 µs`, guidance diagnostic `318.7/343.8/376.3 µs`, intent ordinary `7.2/7.3/12.1 µs`, intent diagnostic `317.6/342.4/369.8 µs`. Bootstrap isolation still fails only on `turn_attachments_survive_a_restart` with `0xc0000005`, even when run alone; the other 18 tests pass individually. No WER dump was produced, though the diagnostic artifact was uploaded. This prevents a green Windows build/release gate and blocks OPT-083 Host composition work.
- **Architecture conclusion:** the Emotion → SQLite edge is removed, but Memory → SQLite and App → Voice runtime edges remain. The Host composition root is still a hotspot, intentionally not split under deferred OPT-077. The architecture remains **NOT CERTIFIED**; do not describe it as 10/10 until OPT-083, the App/Voice boundary decision, Windows lifecycle acceptance and a separate final sign-off are complete.