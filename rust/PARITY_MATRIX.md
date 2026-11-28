# Python → Rust parity matrix

Baseline inspected on branch `کیرا-rust`. Python remains authoritative until every required row has fixtures and parity tests.

| Capability | Existing Python owner | Rust status | Required parity evidence |
|---|---|---|---|
| Emotion vocabulary and bounds | `kira/emotion/runtime.py` | Initial list present | all supported tags, unknown-tag rejection |
| User signal effects (16 signals) | `EmotionalRuntime.USER_EFFECTS` | Initial mapping exists but incomplete vs Python side effects | exact per-signal emotion, behavior, suppression and energy snapshots |
| Reply emotion carry-over | `REPLY_BEHAVIORS` + runtime reply method | Partial mapping | ordered multi-tag fixtures and exact intensity scaling |
| Emotion decay | runtime constants and `_decay` | half-life primitive present | baseline floors, threshold, elapsed and backwards-time fixtures |
| Behavior decay | runtime constants and `_decay` | half-life primitive present | behavior baseline and decay fixtures |
| Energy | runtime constants | recovery/cost primitive present | start, per-user cost, per-reply cost, cap and elapsed fixtures |
| Relationship drift | `character/relationship.py` | Initial rules ported; integrated into per-character engine | interaction and absence timeline fixtures |
| Emotional memories | runtime memory methods | Contract only | create, reinforce, recall, expiry, cap and serialization fixtures |
| Personality trait learning | `character/traits.py`, `character/learning.py` | Not implemented | direct feedback, threshold, cooldown and ±0.12 clamp fixtures |
| Away-time behavior | `mood.py` and runtime | Not implemented | 6-hour, long-away and very-long-away fixtures |
| Per-character isolation | `mood.py` active-character cache | Registry contract added | interleaved Kira/Ren/Mika events and persistence namespaces |
| Prompt/avatar projections | `mood.py` | Python adapter not started | byte/semantic-compatible output snapshots |
| Rule reflection | `brain.py` | Evidence-bounded data contract only | false tool claim, hidden failure, contradiction, TTL and rate-limit fixtures |
| Model reflection | `brain.py` | Remains Python-owned | opt-in, budget, cancellation and no-loop tests |
| Shared evidence memory | `evidence_memory*.py` | Explicitly out of scope | no duplicate database or cross-character emotional-memory leakage |

A row marked “contract” is not a completed implementation. Do not enable production Rust authority based on the presence of these types alone.
