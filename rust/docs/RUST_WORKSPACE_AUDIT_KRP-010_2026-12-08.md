# Rust Workspace Audit — KRP-010

**Date:** 2026-12-08  
**Branch:** `new-main`  
**Inspected source HEAD:** `6cf77f1f675a7b3d09f1d93ae1f121c45e584465`  
**Scope:** source-only audit of all 13 Cargo workspace members, their manifests, exposed crate surfaces, and direct path-dependency edges.  
**Execution:** no Cargo command, build, test, Clippy, Python import, or GitHub Actions run. KRP-005 executable regression baseline remains blocked. No dependency or Rust source changes are authorized by this audit.

## Executive findings

1. The workspace contains 13 members and uses Cargo resolver 2. The inspected path-dependency graph is acyclic.
2. There is no top-level application/runtime composition crate in the workspace. `kira-core` is a shared domain-neutral foundation, not the application Kernel or composition root.
3. Emotion and Memory are separate domains and both depend on `kira-core`; neither imports the other's domain crate.
4. The voice stack is layered: pure text and ASR protocol contracts feed the voice runtime; Python bridges depend on the runtime; the isolated ASR worker depends on its protocol crate.
5. `kira_harness_core` and `kse-supervisor` are intentionally independent of the domain and voice crates. The supervisor must remain an independent trusted recovery boundary.
6. No safe crate merge or primitive extraction was proven by manifest/public-surface inspection alone. No crates or dependencies were consolidated. This is a deliberate no-op, not an assertion that all duplication has been eliminated.

## Workspace inventory

All 13 members declared in `rust/Cargo.toml` were inspected.

| Workspace member | Package | Primary public responsibility | Direct internal path dependencies |
|---|---|---|---|
| `kira-core` | `kira-core` | Character identity, shared errors/time/policy, cross-domain DTOs, optional SQLite primitives, telemetry | — |
| `emotional_engine` | `kira-emotional-engine` | Character-scoped emotional state, event processing, learning, introspection, persistence, PyO3 API | `kira-core` |
| `memory_engine` | `kira-memory-engine` | Character-scoped long-term memory, ingestion, retrieval, lifecycle, persistence, Python API | `kira-core` |
| `kira_harness_core` | `kira-harness-core` | Harness Run state transitions, path policy, optional durable store, optional PyO3 | — |
| `kira_voice_text` | `kira-voice-text` | Deterministic Persian text, prosody, sentence splitting and PCM helpers | — |
| `kira_voice_asr_protocol` | `kira-voice-asr-protocol` | Typed JSON-lines contract for isolated ASR host | — |
| `kira_voice_runtime` | `kira-voice-runtime` | Audio contracts, bounded buffers, device/runtime lifecycle, routing, VAD, TTS scheduling | `kira_voice_text`, `kira_voice_asr_protocol` |
| `kira_voice_asr_host` | `kira-voice-asr-host` | Process-isolated Sherpa ONNX ASR worker | `kira_voice_asr_protocol` |
| `kira_voice_ezafe_host` | `kira-voice-ezafe-host` | Process-isolated Persian ezafe classifier worker | — |
| `kira_voice_asr_bridge` | `kira-voice-asr-bridge` | Optional PyO3 ASR adapter | `kira_voice_runtime` |
| `kira_voice_tts_bridge` | `kira-voice-tts-bridge` | Optional PyO3 TTS/runtime adapter | `kira_voice_runtime` |
| `kira_voice_live_bridge` | `kira-voice-live-bridge` | Optional PyO3 Gemini Live audio transport adapter | `kira_voice_runtime` |
| `kse-supervisor` | `kse-supervisor` | Independent recovery, authenticated IPC, deployment and Windows service boundary | — |

The workspace has no `[package]` root or application binary target. The workspace root only declares members and resolver version.

## Direct path-dependency graph

The inspected internal graph is:

```text
kira-core
  ├── kira-emotional-engine
  └── kira-memory-engine

kira-voice-text ───────────────┐
                              ├── kira-voice-runtime
kira-voice-asr-protocol ──────┘       ├── kira-voice-asr-bridge
                                      ├── kira-voice-tts-bridge
                                      └── kira-voice-live-bridge

kira-voice-asr-protocol ─────────────── kira-voice-asr-host

kira-harness-core       (independent)
kira-voice-ezafe-host   (independent)
kse-supervisor          (independent)
```

No reverse edge from a shared crate into a domain, bridge, host, UI, or supervisor crate was found in the inspected manifests. This supports an acyclic crate graph at the direct path-dependency level. It does not replace Cargo's resolved dependency graph or a compiler check.

## Dependency and boundary observations

### Shared core and persistence

- Both domain crates enable `kira-core/sqlite` and also declare `rusqlite` directly.
- The lockfile resolves `rusqlite` to 0.32.1 and `serde` to 1.0.229 in this snapshot.
- The direct SQLite dependencies are not removed: the manifest evidence does not establish that domain-owned SQL queries, migrations, transaction boundaries, or connection ownership can be moved into `kira-core` without changing domain ownership.
- `kira-core` exposes shared identity, policy version, timestamp validation, cross-domain DTOs, telemetry and feature-gated SQLite APIs. Its own architecture notes explicitly say it is not yet the complete application Kernel.

### Voice stack

- `kira-voice-runtime` is the shared audio runtime and depends on the text and ASR protocol crates, not on the Python bridges or isolated ASR host.
- The three Python bridge crates depend on the voice runtime; PyO3 is feature-gated for the bridge crates except the existing domain extension crates where it is directly declared.
- The ASR host depends on the protocol crate, keeping its process boundary independent from the device runtime.
- The ezafe host is a separate binary with its own inference dependencies and no internal path dependency.
- The manifest graph supports the intended layering. Device ownership, thread behavior, FFI safety and actual process isolation still require executable verification.

### Harness and supervisor

- `kira_harness_core` has optional SQLite and PyO3 features but no path dependency on `kira-core`. Its current public API is standalone and owns Run status transitions and policy primitives.
- `kse-supervisor` has no internal path dependency. Its Windows-specific APIs are target-gated. Preserve this isolation; do not make recovery depend on the application runtime it must recover.
- Neither crate is merged into `kira-core`: their lifecycle/security responsibilities differ from domain-neutral shared primitives.

### Resolved external versions

The checked-in `Cargo.lock` resolves the following relevant packages in the inspected snapshot:

| Package | Locked version(s) |
|---|---|
| PyO3 | 0.30.1 |
| rusqlite | 0.32.1 |
| serde | 1.0.229 |
| Tokio | 1.54.1 |
| CPAL | 0.16.0 |
| sherpa-onnx | 2.0.3 |
| ort | 2.0.0-rc.10 |
| tokenizers | 0.21.4 |
| windows-sys | 0.45.0, 0.52.0, 0.61.2 |

Multiple locked `windows-sys` versions are present transitively. The workspace manifests do not establish that these can be unified safely; identify the dependency paths and MSRV/API constraints before attempting an upgrade or override. The lockfile is retained unchanged.

## Dependency rules for subsequent tasks

1. `kira-core` may contain only domain-neutral primitives and versioned cross-domain contracts. It must not import Emotion, Memory, Harness, Voice, Tauri, UI, provider, or supervisor implementations.
2. Emotion and Memory may depend on `kira-core`; they must not depend on one another. Cross-domain communication remains DTO/event based.
3. Voice text and protocol crates remain leaf-level contracts/helpers. The voice runtime may depend on those contracts but must not depend on Python bridge crates or process hosts.
4. Python bridge crates adapt stable runtime APIs; they must not become owners of device scheduling or duplicate runtime state.
5. Isolated worker binaries depend on their narrow protocol contracts, not on the application composition root.
6. `kse-supervisor` remains independent and fail-closed. Do not introduce a dependency on the main application/runtime.
7. Harness Run ownership remains in `kira_harness_core` during migration. Do not create a second scheduler or transition authority.
8. Add a path dependency only when the dependency direction follows ownership and does not create a reverse edge. Prefer a DTO/port at a boundary over importing another domain.
9. Do not unify external dependency versions or move SQL/FFI primitives based only on matching crate names. Require call-site, feature, platform, MSRV and ownership evidence.
10. The eventual application composition root should depend inward on domain/application ports and outward adapters; domain crates must not depend on Tauri or concrete UI/runtime adapters.

## Decisions and follow-up

| Finding | Decision |
|---|---|
| Direct path graph is acyclic | Retain current direction; verify with `cargo metadata` after baseline gates are available |
| No application composition root in workspace | Track as KRP-013; do not create it as part of this audit |
| `kira-core` is not the complete Kernel | Define the minimal shared Kernel contract separately in KRP-011 |
| Emotion and Memory both use shared core plus direct SQLite | Retain until SQL call-site and transaction ownership audit proves safe extraction |
| Multiple transitive `windows-sys` versions | Investigate only if build/size/MSRV evidence justifies it |
| No safe crate merge proven | No crate consolidation performed |

## Verification status

- [x] All 13 workspace member manifests inspected.
- [x] Workspace membership and resolver declaration inspected.
- [x] Public crate entry-point surfaces inspected.
- [x] Direct internal path-dependency edges recorded.
- [x] Relevant locked dependency versions recorded.
- [x] Dependency-direction rules and follow-up ownership recorded.
- [ ] `cargo metadata --locked --format-version 1` — not run.
- [ ] `cargo tree --workspace` — not run.
- [ ] `cargo check --workspace --locked` — not run.
- [ ] `cargo test --workspace --locked` — not run.
- [ ] `cargo clippy --workspace --all-targets --locked` — not run.

**KRP-010 source-audit deliverable is complete.** Runtime/build verification and any source/dependency consolidation remain gated by KRP-005's owner-run executable baseline. No code, manifest, lockfile, generated artifact, or runtime behavior was changed.
