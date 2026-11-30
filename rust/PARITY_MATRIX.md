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
