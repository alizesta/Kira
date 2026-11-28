# Python → Rust parity matrix

Baseline inspected on branch `کیرا-rust`. Python remains authoritative until every required row has fixtures and parity tests.

| Capability | Existing Python owner | Rust status | Required parity evidence |
|---|---|---|---|
| Emotion vocabulary and bounds | `kira/emotion/runtime.py` | Initial list present | all supported tags, unknown-tag rejection |
| User signal effects (16 signals) | `EmotionalRuntime.on_user_message` / `on_model_signals` | All 16 signal tables ported; batched messages charge once and count once; model-inferred signals use the default 0.6 weight, skip signals already classified for the current message, ignore unknown tags, add no energy/message charge or text memory, and record a bounded `model_user_signal` event. Rust behavior increments now match Python's 3-decimal rounding while suppression keeps direct-clamp semantics. | Execute the complete 16-signal combination matrix and model-signal tests; verify exact timestamp/rounding and event behavior |
| Reply emotion carry-over | `EmotionalRuntime.on_reply` | All 20 behavior mappings and 0.88/0.58/0.40 weights ported; representative Rust parity tests added | Run mapping matrix; add full 20-tag matrix and configured energy/memory cases |
| Emotion decay | `_advance` + `_decay` | Configurable emotion half-life (default 22 minutes) and 0.8 threshold ported | exact rounding, baseline floor, elapsed, zero/backwards-time and configured half-life fixtures |
| Behavior decay | `_advance` + `_decay` | Configurable behavior half-life (default 55 minutes) and four personality baselines ported | exact Python rounding and all baseline/threshold fixtures |
| Energy | `emotional_runtime` config | Configurable recovery, per-user-message cost and per-reply cost; defaults preserve 0.0032 / 0.7 / 0.35 | start, configured values, multi-signal one-charge behavior, cap and elapsed fixtures |
| Relationship drift | `character/relationship.py` | All 14 interaction/reply/feedback delta values are configurable through `relationship_deltas_json`, with Python defaults, partial-override merge, unknown-key ignore and finite-value validation. Message, model-signal, explicit relationship-signal, reply and feedback paths all use the same per-engine policy. Tension recovery/day remains separately configurable via `relationship_tension_recovery_per_day` and is now applied automatically by `advance(now)` using the same elapsed interval as emotion/behavior decay. | Execute user/model/reply/feedback delta, partial-override, restore and once-per-interval recovery fixtures. Rust source tests cover each path but local Cargo execution remains blocked |
| Emotional memories | runtime memory methods | Contract only | create, reinforce, recall, expiry, cap and serialization fixtures |
| Personality trait learning | `character/traits.py`, `character/learning.py` | Not implemented | direct feedback, threshold, cooldown and ±0.12 clamp fixtures |
| Away-time behavior | `EmotionalRuntime.on_user_message` | 45-minute bored impulse, 6-hour reunion impulse (affectionate/lonely/clingy), and 24-hour nostalgic impulse implemented with configurable thresholds; user/reunion event history capped at 1..80, snapshot exposes latest 12 | Execute exact-boundary parity fixtures, verify event timestamps/details and restart continuity; generic trigger-event reaction rules remain pending |
| Per-character isolation | `mood.py` active-character cache | Registry contract added | interleaved Kira/Ren/Mika events and persistence namespaces |
| Prompt/avatar projections | `mood.py` | Python adapter not started | byte/semantic-compatible output snapshots |
| Rule reflection | `brain.py` | Evidence-bounded data contract only | false tool claim, hidden failure, contradiction, TTL and rate-limit fixtures |
| Model reflection | `brain.py` | Remains Python-owned | opt-in, budget, cancellation and no-loop tests |
| Shared evidence memory | `evidence_memory*.py` | Explicitly out of scope | no duplicate database or cross-character emotional-memory leakage |

A row marked “contract” is not a completed implementation. Do not enable production Rust authority based on the presence of these types alone.
