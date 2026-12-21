# Ideas taken from NVIDIA/NOCA (Apache-2.0; ideas only, no code copied)

Comparison of 2026-12-22 (targeted reading, not exhaustive). Listed here because
`PROJECT_TRACKER.md` is over the 64 KB upload limit of the session that wrote this.
Move these into the tracker when editing it.

## OPT-073 progress
Live voice now refuses a coordinate action when the focused window (hwnd:pid) differs from the
one at the last look. Checked before approval. Still open: binding to frame_id and monitor
geometry, and a re-check at dispatch time. Not compiled or run on Windows.

## New candidate tasks (not started)
- Effect assessor: confirm "it really happened" with recorded evidence; multi-step tasks only.
- Compact step ledger for long desktop tasks.
- Tell the model when turn/time budget drops below 15%.
- Compaction also triggered by image bytes, not only tokens.
- BM25 tool discovery (relates to OPT-088).

All of these must live in the existing owners (AGENTS.md section 3: no parallel stores or runtimes).
