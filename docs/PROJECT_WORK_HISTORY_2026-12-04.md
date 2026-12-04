# Kira Work History and Verification Ledger — 2026-12-04

**Branch:** `new-main`  
**Purpose:** Preserve the previous Kira work plans and their recorded completion/verification states while the unified Harness tracker becomes the only active implementation plan.

> This is an index and status interpretation document. The dated archives below are the original evidence snapshots and must not be rewritten to make old work appear to be Harness work. An archived task marked complete is not automatically a Windows/runtime/test pass.

## 1. Active plan

- [Unified Harness Implementation Tracker](../rust/PROJECT_TRACKER.md) — the only active implementation tracker. New work uses HNS IDs only.
- [Kira Harness Architecture — English](KIRA_HARNESS_ARCHITECTURE.md) · [Persian](KIRA_HARNESS_ARCHITECTURE_FA.md) — the one target architecture.
- [Architecture Master](ARCHITECTURE_MASTER.md) and [Module Ownership](MODULE_OWNERSHIP.md) — current source-derived ownership baseline, subordinate to the Harness target where execution ownership is concerned.

## 2. Preserved historical task archives

| Historical workstream | Original archive | Status recorded in the archive snapshot | What remains unproven |
|---|---|---|---|
| Self-Evolving Engine (KSE) | [KSE tracker archive, 2026-12-04](KSE_TRACKER_ARCHIVE_2026-12-04.md) | The archive retains the complete prior tracker, parent epics, all 27 decomposed subtasks, implementation notes, verification caveats and active claims. Its task status markers include 36 `[x]` entries and 2 `[~]` entries in that snapshot. KSE-14.3 was recorded as in progress under @Claude2; some parent epics were already decomposed into subtasks. | Many `[x]` entries mean source/contract/documentation work complete with owner verification pending. Tests often were authored but not executed; Windows sandbox, supervisor, updater, power-loss, GitHub token scope and runtime acceptance were not established by that archive. |
| Desktop UI and Voice Settings UI | [UI tracker archive, 2026-12-03](UI_TRACKER_ARCHIVE_2026-12-03.md) | The original UI task scopes, progress and handoffs are retained. The snapshot contains 13 `[x]` and 4 `[~]` status entries. UI Tasks 4, 5, 8 and 9 retain explicit owner runtime/visual/persistence/performance/cutover gates. | UI Task 9 did not authorize default Web cutover or legacy deletion. Windows rendering, visual parity, RTL, settings persistence and performance acceptance remain separate from code-completion markers. |
| Native Voice Runtime | [Voice runtime tracker archive, 2026-12-03](VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md) | The complete voice tracker is retained, including Tasks 0, 0B, 1, 1B, 1C, 2–8 and the optional/gated 6B transport. Source/code work was marked complete in the archive. | Owner builds, lockfile resolution, PyO3 import, Python/Rust parity, device/hardware behavior, Windows packaging and latency measurements remain pending or were explicitly waived without a PASS claim (Voice Task 8). |

The counts above describe status markers in those exact snapshots; they are not counts of independently verified production capabilities and are not recalculated as work progresses.

## 3. Supporting implementation inventories and evidence

- [UI Inventory](UI_INVENTORY.md) — source-derived page, controller and UI ownership inventory.
- [UI Visual Specification](UI_VISUAL_SPEC.md) — source-derived visual values; not a screenshot or target-machine render acceptance.
- [Voice Stack Audit](../rust/VOICE_STACK_AUDIT.md) — source-derived audio ownership and migration map.
- [Voice Engine Spike](../rust/VOICE_ENGINE_SPIKE.md) — native engine, hosting, Windows and license decisions; executable probes remain owner-gated where stated.
- [Rust Architecture](../rust/ARCHITECTURE.md), [Memory Architecture](../rust/MEMORY_ARCHITECTURE.md) and [Python Bridge](../rust/PYTHON_BRIDGE.md) — domain and cross-language ownership references.
- [KSE capability architecture](KIRA_SELF_EVOLVING_ARCHITECTURE.md) — KSE domain capabilities, now executed as one Harness profile rather than a separate agent runtime.

## 4. Rules for interpreting historical completion

1. Preserve original archive wording and statuses. Correct an old status only by adding a dated, attributable evidence record; never silently rewrite history.
2. Distinguish **authored test**, **test actually executed**, **CI job with a real runner**, **Windows owner acceptance**, **hardware measurement**, and **user-approved cutover**.
3. A source diff, test file, merged commit, empty CI job or static inspection does not prove runtime success.
4. Historical KSE/UI/Voice task IDs are read-only references. Do not reopen them for new execution; create a small HNS task that names the relevant archive evidence and remaining migration/acceptance gate.
5. The Harness migration preserves already-built UI, Voice, Emotion, Memory, provider, vision and KSE capabilities. This is a transfer of execution ownership, not a feature deletion program.
6. Retire a legacy path only after call-site and persistent-data migration, parity evidence, rollback validation and owner acceptance.

## 5. Harness migration relationship

| Existing work | Harness treatment |
|---|---|
| KSE review, repair, self-edit, deployment and update | Retain domain rules, schemas, patch/validation evidence and supervisor boundary; move lifecycle, approvals, run budgets and checkpoints under the single Harness/RunStore. |
| UI shell, controllers, Settings and visual system | Retain presentation and device lifecycle; connect to one Run event/approval surface. UI is not a second runtime or policy authority. |
| Rust Voice runtime and bridges | Retain as the single voice/audio domain runtime and hardware owner. Harness coordinates user turns and cancellation through an adapter; it does not reimplement real-time audio. |
| Rust Memory and Emotional engines | Retain as the sole authoritative engines for their respective per-character domains. They are not replaced by RunStore. |
| ChatPersistence and settings | Retain transcript and settings ownership; RunStore stores execution state, not the whole application database. |

**Archive integrity:** the three historical tracker files listed above are preserved as snapshots. The active tracker is [`rust/PROJECT_TRACKER.md`](../rust/PROJECT_TRACKER.md).
