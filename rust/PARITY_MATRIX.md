# Python → Rust parity matrix

Baseline inspected on branch `کیرا-rust`. Python remains authoritative until every required row has fixtures and parity tests.

| Capability | Existing Python owner | Rust status | Required parity evidence |
|---|---|---|---|
| Emotion vocabulary and bounds | `kira/emotion/runtime.py` | Emotion allowlist and unknown-tag filtering/rejection are present at the relevant APIs | all supported tags and invalid-tag behavior; native Cargo run pending |
| User signal effects (16 signals) | `EmotionalRuntime.on_user_message` / `on_model_signals` | Frozen fixture has all 16 source maps; integration tests cover each signal plus complete batched and 0.6-weight model-signal paths. Batched messages charge/count once; model signals skip prior/duplicate tags and add no message charge. Behavior bumps use Python-compatible 3-decimal rounding; suppressions retain direct-clamp semantics. Native callers also have typed `UserSignal` entry points; Python-visible string APIs remain compatible. | Native execution of the single, batch, and model matrix; timestamp and event parity |
| Reply emotion carry-over | `EmotionalRuntime.on_reply` | Frozen fixture contains all 20 `REPLY_BEHAVIORS`; integration matrix checks all 20, reply energy, `kira_reply` event, and separate `observe_relationship_reply` call per bridge contract. Weights 0.88/0.58/0.40 remain in place. | Native 20-tag matrix run; reply memory remains Python-owned |
| Emotion decay | `_advance` + `_decay` | Configurable 22-minute half-life and visibility threshold ported; decimal formatting helper mirrors Python `round(value, 3)` cases; threshold is checked before rounding. Frozen policy fixture and boundary tests added. | Native exact-rounding, 0.8 visibility, configured half-life and backwards-time tests |
| Behavior decay | `_advance` + `_decay` | Configurable 55-minute half-life and four personality baselines; same Python rounding/visibility semantics; half-life and baseline tests authored. | Native half-life, floor and visibility-boundary tests |
| Energy | `emotional_runtime` config | Frozen defaults include 0.0032 recovery, 0.7 per user message and 0.35 per reply; batch, reply and elapsed tests authored. | Native configured/start/cap/elapsed tests |
| Relationship drift | `character/relationship.py` | All 14 deltas configurable with Python defaults and partial override; batch/model/reply/feedback paths use configured policy. Reply emotion and relationship reply remain separate calls; feedback fixture covers all six immediate emotion maps; tension recovery runs through `advance(now)`. | Native user/model/reply/feedback/restore and once-per-interval recovery matrix |
| Emotional memories | runtime memory methods | Contract only | create, reinforce, recall, expiry, cap and serialization fixtures |
| Personality trait learning | `character/traits.py`, `character/learning.py` | Not implemented | direct feedback, threshold, cooldown and ±0.12 clamp fixtures |
| Away-time behavior | `EmotionalRuntime.on_user_message` | 45-minute wait, 6-hour reunion, and 24-hour nostalgia thresholds are fixture-driven; exact-boundary tests verify bored/reunion/nostalgic outcomes. Event history cap/latest-12 projection remain implemented. | Native threshold/event timestamp tests and restart continuity |
| Configured emotion-library triggers | `EmotionalRuntime.trigger` + `emotion_library/events.json` | `RuntimeEventEffects` and public `EmotionalEngine.trigger_event(event, now, effects_json, detail)` apply validated allowlisted numeric maps. Fixture mirrors all 17 library event definitions (including empty maps); effects do not execute UI/avatar actions. | Native all-17 matrix and invalid/non-finite/unknown-key tests; verify Python shadow adapter call path |
| Per-character isolation | `mood.py` active-character cache | Registry contract added | interleaved Kira/Ren/Mika events and persistence namespaces |
| Optional Python shadow adapter | `kira/emotion/rust_shadow.py` | Explicit opt-in helper builds the full runtime policy, mirrors user/model/reply/feedback/trigger/advance calls, and compares common projections; no production wiring or persistence changes | Run adapter tests with built PyO3 module, then compare normalized Python/Rust snapshots without changing Python-visible output |
| Prompt/avatar projections | `mood.py` | Python adapter not started | byte/semantic-compatible output snapshots |
| Rule reflection | `brain.py` | Evidence-bounded data contract only | false tool claim, hidden failure, contradiction, TTL and rate-limit fixtures |
| Model reflection | `brain.py` | Remains Python-owned | opt-in, budget, cancellation and no-loop tests |
| Shared evidence memory | `evidence_memory*.py` | Explicitly out of scope | no duplicate database or cross-character emotional-memory leakage |

A row marked “contract” is not a completed implementation. Do not enable production Rust authority based on the presence of these types alone.
