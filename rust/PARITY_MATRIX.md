# Python → Rust parity matrix

Baseline inspected on branch `کیرا-rust`. Python remains authoritative until every required row has fixtures and parity tests.

| Capability | Existing Python owner | Rust status | Required parity evidence |
|---|---|---|---|
| Emotion vocabulary and bounds | `kira/emotion/runtime.py` | Initial list present | all supported tags, unknown-tag rejection |
| User signal effects (16 signals) | `EmotionalRuntime.on_user_message` | Ported explicit emotion, behavior, suppression and 0.7 energy-cost effects; away/memory/event lifecycle still pending | all 16 table-driven snapshots, relationship count semantics and configured-cost cases |
| Reply emotion carry-over | `EmotionalRuntime.on_reply` | Ported all 20 legacy behavior mappings and weights 0.88/0.58/0.40 | ordered valid-tag filtering, full mapping matrix, configured energy cost and emotional-memory cases |
| Emotion decay | `_advance` + `_decay` | Half-life and 0.8 threshold ported; behavior baselines now enforced | exact rounding, baseline floor, elapsed, zero/backwards-time and configured half-life fixtures |
| Behavior decay | `_advance` + `_decay` | 55-minute half-life and four personality baselines ported | exact Python rounding and all baseline/threshold fixtures |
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
