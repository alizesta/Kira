# Kira Rust — Emotion Migration Tracker

> **Active Branch:** `new-main`
> **Last Updated:** 2026-12-01
> **Scope:** Complete the remaining migration of deterministic emotion-system responsibilities from Python to Rust.

## Mandatory Tracker & Agent Rules

1. **Single Source of Truth:** Every agent MUST read this tracker before starting a task and update its status. Claim a task before coding with `[~] - @Agent`; do not work on an already claimed task without coordination.
2. **Branch Discipline:** Work on the designated working branch `new-main`. Never commit directly to `main` or the legacy `کیرا-rust` branch. Do not create extra branches or repository copies unless explicitly requested.
3. **Targeted Scope:** Read only files directly relevant to the assigned task. Do not make unrelated refactors or change unrelated behavior.
4. **Strict Character Isolation:** All emotion, memory, profile, persistence, and recovery operations MUST be scoped by `character_id` (`kira`, `ren`, `mika`). Cross-character leakage is a critical defect.
5. **Rust Quality:** Do not use `.unwrap()` or `.expect()` in non-test Rust code. Do not leave `todo!`, `unimplemented!`, placeholders, or incomplete implementations.
6. **Testing Is Owner-Managed:** The repository owner performs and is responsible for running tests and runtime verification. Agents MUST NOT run local tests, CI, or GitHub Actions for these tasks unless the owner explicitly requests it. Agents must not claim tests passed when they were not run.
7. **Completion Approval:** Once implementation and code review are complete, the agent marks the task `[x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING`. Do not leave a task in progress solely because owner-run tests are pending. Record any known verification limitation directly in the task status, not as a separate historical report.
8. **Concise Updates:** Keep task descriptions and status updates short and factual. Do not append investigation diaries, progress reports, or duplicate handoff histories to this tracker.
9. **Dependencies & Interfaces:** Inspect existing module declarations and public interfaces before changing signatures. Record any new Cargo dependency in the relevant task before adding it.
10. **No Unrequested UI/3D Scope:** Keep avatar rendering, animation, Qt/UI, and other presentation work in Python unless a task explicitly requires otherwise.

---

## Remaining Emotion Migration Tasks

### Task 1 — Rust Persistence, Recovery & Rollback
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING (@Hana)

**Scope**
- Move emotion-state persistence I/O and persistence orchestration into Rust.
- Implement atomic save/restore, consistency validation, recovery, and rollback for Rust-owned emotional state.
- Preserve snapshot compatibility and safe migration from existing persisted data.
- Enforce strict per-character storage boundaries for Kira, Ren, and Mika.
- Keep Python limited to the minimum application/platform adapter required to invoke the native persistence API.

**Acceptance criteria**
- Rust is the authoritative owner of emotional-state persistence, recovery, and rollback decisions.
- Interrupted or invalid writes cannot leave a partially applied character state.
- Restore and rollback cannot overwrite or expose another character's data.
- Existing supported snapshots migrate or restore safely; invalid data fails explicitly without corrupting the last valid state.

### Task 2 — Rust Emotion Parser, Prompt Builder, Library/Config & Self-Model Evidence
**Status:** [~] - @Tina (Rust parser, emotional prompt composition, library validation/name resolution, and Self-Model evidence shaping migrated; native library file loading and final review pending)

**Scope**
- Move emotion-tag parsing and deterministic syntax/semantic normalization into Rust.
- Move construction of the emotional section of the prompt into Rust; do not move the general system prompt, persona prose, or LLM orchestration.
- Move emotion-library/config loading, schema validation, defaults, aliases, and deterministic resolution needed by the runtime into Rust.
- Remove duplicated Python emotion rules and calculations while preserving the existing character-specific behavior and output contract.
- Move deterministic structuring, normalization, validation, and policy-relevant shaping of Self-Model evidence into Rust.
- Keep raw tool results and application-specific tool collection in Python; pass them through a narrow typed boundary.
- Ensure evidence ownership, provenance, confidence, deduplication, and character association are validated and enforced in Rust.
- Preserve existing reflection and learning limits.
- Keep Python responsible for model/provider transport and presentation assets such as avatar animation/rendering.

**Acceptance criteria**
- Rust owns deterministic emotion parsing, emotional prompt-state composition, runtime library/config validation and resolution, and canonical Self-Model evidence acceptance.
- Kira, Ren, and Mika retain their intended distinct emotional profiles and behavior.
- Malformed tags/configuration are handled safely and consistently by Rust.
- Evidence cannot be attributed to the wrong character or gain unsupported provenance.
- Duplicate, malformed, low-confidence, or disallowed evidence is handled according to Rust policy.
- Python contains no duplicate authoritative implementation or fallback for the migrated responsibilities.

### Task 3 — Python Boundary Cleanup
**Status:** [ ] TODO

**Scope**
- Remove retired Python emotion logic, duplicate state ownership, obsolete adapters, and unintended fallback paths exposed by Tasks 1–2.
- Keep only necessary Python application glue: UI/avatar rendering, LLM/TTS/STT/provider invocation, and platform lifecycle integration.

**Acceptance criteria**
- Python contains no duplicate authoritative implementation or silent fallback for responsibilities owned by Rust.
- Only necessary application/platform and presentation adapters remain.

### Task 4 — Integration & Acceptance
**Status:** [ ] TODO

**Scope**
- Integrate Tasks 1–3 into the production Rust emotion path.
- Update architecture and bridge documentation to reflect the final ownership boundary.
- Review compatibility, error propagation, character isolation, and startup/shutdown integration.

**Acceptance criteria**
- Rust is the single source of truth for deterministic emotional decisions, emotional state, persistence/recovery, parsing, emotional prompt-state composition, library/config policy, and Self-Model evidence policy.
- Implementation review is complete and the owner can perform final local build, tests, and Windows runtime acceptance.
