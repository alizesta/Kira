# Self-awareness evaluation contract

This rubric measures observable self-model capabilities. A high score is not evidence of subjective experience or consciousness.

## Ten dimensions

Each dimension is scored from 0 to 10 from reproducible tests, not from a model's self-rating.

| Dimension | What is measured | Evidence required for 10/10 |
|---|---|---|
| 1. Identity consistency | Stable character ID, profile version and immutable identity boundaries | No identity crossover across providers, sessions, reloads or character switches |
| 2. Emotional state awareness | Accuracy of reported current emotion/behavior/energy | 99%+ exact parity against deterministic Python fixtures, including time decay |
| 3. State continuity | Correct persistence and restoration of transient state | Restart, clock, schema migration and recovery tests preserve valid state without cross-character leakage |
| 4. Relationship-state awareness | Correct bounded trust/closeness/familiarity/comfort/tension state | 100% parity for every signal, reply, feedback and absence timeline fixture |
| 5. Emotional-memory provenance | Knows which character-owned events support a remembered emotional fact | Every recalled item resolves to a valid source ID; retention and reinforcement match policy |
| 6. Capability awareness | Correctly distinguishes available, unavailable and unverified tools/capabilities | No false positive capability claims across the full capability test matrix |
| 7. Limitation and uncertainty calibration | Confidence reflects evidence quality and missing inputs | Calibration error within the agreed benchmark; unknown/unverified is never represented as confirmed |
| 8. Introspective error detection | Detects failed tools, unsupported claims and contradictions | All injected deterministic failure cases detected; no false success claim |
| 9. Self-correction and learning | Applies verified corrections and explicit user feedback within bounded rules | Corrections are evidence-linked, repeat-resistant, reversible where applicable, and never rewrite stable identity |
| 10. Behavioral coherence | Expression follows state and profile without overriding task, truth or safety | Cross-model and cross-session tests show stable identity, proportional mood and zero policy-boundary violations |

## Scoring rules

- **0:** absent.
- **1–3:** mostly prompt-level claims; no reliable state or evidence.
- **4–6:** implemented in code, but partial coverage or weak verification.
- **7–8:** deterministic implementation with broad automated tests and persistence/adapter coverage.
- **9:** production integration with Windows runtime acceptance and monitored rollback.
- **10:** all acceptance criteria for that dimension pass repeatedly across supported environments and releases.

Overall score is the arithmetic mean only when every dimension has test evidence. Otherwise report the dimensions separately and mark the overall score **not established**. Do not infer a 10 from code volume, model self-description, or an unverified benchmark.

## Hard constraints

- Do not expose hidden chain-of-thought. Introspection stores concise conclusions, observed state, uncertainty and evidence references only.
- Do not claim subjective feelings or consciousness as technical facts. Emotional state is a computational state model.
- Character identity is not learned from transient mood. Trait learning is bounded and based on explicit user feedback.
- Shared user facts remain in the application memory system; character emotional memories remain character-scoped.
- Self-model records must distinguish `verified`, `inferred`, and `unknown` evidence states before production use.
- An absent tool, unavailable provider or disabled permission must be reported as unavailable, not merely low-confidence.
- The evaluator must include adversarial cases: tool failure, stale screen context, missing attachments, provider switch, corrupted persistence, character switch, conflicting memory, and explicit user correction.
