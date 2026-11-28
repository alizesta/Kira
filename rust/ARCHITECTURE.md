# Kira Rust — Architecture and Migration Contract

## Goal

Move deterministic character-state logic from Python to Rust without changing the user-visible behavior of Kira, Ren, or Mika. Python remains the application/composition layer during migration. The Rust domain core must not depend on Qt, providers, network clients, UI, or application globals.

## Verified Python source owners on the migration baseline

- `kira/emotion/runtime.py`: canonical emotional state, emotion/behavior decay, energy recovery, relationship values, emotional memories, recent events, user signals, reply carry-over, personality traits, feedback evidence, and initiative timestamps.
- `kira/mood.py`: active-character selection/context, user-state detection and delivery guidance, prompt block/avatar hint, legacy mood compatibility, and per-character runtime cache/migration.
- `kira/character/traits.py` and `kira/character/learning.py`: trait baselines, bounded learning rules, direct feedback detection, threshold and cooldown.
- `kira/character/relationship.py`: relationship drift policy.
- `kira/brain.py`: per-character bounded reflection hints, rule-based checks, optional model reflection, rate limits, and memory-writer scheduling.
- `kira/personality.py` and `kira/characters/*.py`: shared capability policy plus distinct character identity and expression profiles.
- `kira/evidence_memory*.py`: shared evidence-oriented user memory. This is not the same data domain as a character's emotional memories and must not be merged into it.

## Target Rust modules

| Module | Owns | Must not own |
|---|---|---|
| `identity` | stable character IDs, immutable profile identity, baseline trait validation | prompt construction, user facts |
| `events` | typed user/reply/feedback events and validated event metadata | language-model interpretation |
| `emotion` | deterministic emotional state transitions and decay | response wording |
| `behavior` | delivery dispositions, suppression and priority resolution | factual answer content |
| `relationship` | per-character relationship state and bounded drift | shared user memory |
| `memory` | character-owned emotional/interaction memories, retention and reinforcement | evidence facts about the user |
| `introspection` | bounded self-state assessment, uncertainty and evidence-linked reflection | claims of sentience or hidden chain-of-thought |
| `runtime` | per-character aggregate and registry; isolation boundary | UI, provider, filesystem policy |
| Python adapter | timestamp conversion, persistence adapter, prompt/avatar projections, feature flag and fallback | duplicate domain rules |

## Ownership and isolation invariants

1. Kira, Ren and Mika have separate runtime instances and separate state namespaces.
2. Shared user facts/evidence memory remain application-owned and are never copied into character-private emotional memory without an explicit policy.
3. Character profile identity and baseline traits are distinct from transient emotion and learned trait deltas.
4. Learned traits are clamped to the existing Python policy: baseline offsets in [-0.12, +0.12], direct feedback only, threshold 2, cooldown 8 hours.
5. The existing emotion and behavior half-lives remain 22 and 55 minutes; energy recovery remains 0.0032 points/second until parity evidence authorizes a change.
6. Emotional memories retain their current kinds and TTL policy (interaction 45 days, character-emotion 90 days), bounded by the current 120-memory cap.
7. Reflection output is a short, expiring, evidence-linked hint for a later turn. It is not a claim about private thought, consciousness, or a guaranteed correction.
8. Rust never invents user intent. It accepts typed signals produced by the existing Python detector until a separate classifier migration is approved.
9. Every state-changing API takes an explicit timestamp or injected clock. Tests must not depend on wall-clock sleeps.
10. No legacy Python state is deleted or rewritten during shadow mode.

## Migration sequence and release gates

1. **Foundation (this prebuild):** workspace, module contracts, character isolation, typed events, memory/reflection contracts, test strategy.
2. **Behavior inventory and fixtures:** export representative Python state/event fixtures for all 16 user signals, reply emotion mappings, feedback learning, decay, relationship drift, emotional-memory retention, and away-time behavior.
3. **Rust parity core:** implement each deterministic policy against fixtures; compare normalized snapshots with Python.
4. **Persistence compatibility:** versioned schema migration and round-trip tests; preserve the current Python files until a successful restore is demonstrated.
5. **Python bridge:** build the PyO3 wheel on supported Windows/Python versions; add a feature flag and fallback to Python on import/runtime failure.
6. **Shadow mode:** run Rust and Python on the same events, compare outputs, log bounded mismatch diagnostics, and do not let Rust affect prompts or avatar state.
7. **Character rollout:** enable Rust per character only after parity thresholds pass; keep per-character rollback.
8. **Self-model and reflection:** add evidence-backed capability/uncertainty tracking and bounded reflection after the emotional parity rollout.
9. **Default migration:** Rust becomes authoritative only after Windows packaging, persistence recovery, and regression acceptance.

## Acceptance gates

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- Python parity suite passes against frozen fixtures; no unexplained mismatch in state, timing, retention, or trait learning.
- PyO3 import and round-trip work on the target Windows build.
- Character isolation tests prove no cross-character state leakage.
- Existing Python implementation remains the fallback until the Rust path is explicitly accepted.
- Self-awareness is evaluated as observable engineering capabilities (self-state accuracy, uncertainty calibration, memory provenance, self-correction and identity consistency), not as proof of subjective consciousness.
