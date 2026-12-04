# Harness source audit (HNS-001, partial) — 2026-12-05

Targeted grep/read, not a full-line review.

| Area | Current owner | Note for migration |
|---|---|---|
| Chat tool loop | `kira/tools/agent.py` `ToolAgent.run/_run_once` | Loop 1; per-session cancel, turn cache, one pending confirmation |
| Coding loop | `kira/auto_agent.py` `KodeAutonomousEngine.run` (started from `chat_code_ui.py`) | Loop 2; own steps, checkpoints, repeat detection |
| KSE lifecycle | `kira/kse/maintenance_orchestrator.py`, `workflow_lifecycle.py` | Separate state owner |
| Dispatch | `ToolRegistry.execute` called from `tools/agent.py` and `tools/autonomy.py` | Good single choke point for policy and tracing |
| Confirmation | `ToolAgent` pending slot, `confirmed=True` after `access.grant` | Replace with approval tickets |
| Stop | `ToolAgent.request_cancel` | Does not by itself cover the Kode loop (`should_stop`) |
| Composition | `kira/ui/bootstrap.py` (`LazyToolAgent`) | Register HarnessRuntime here |
| Trace | `kira/request_trace.py` (`gemini_trace.jsonl`) | Base for HNS-173 |
| Self-maintenance | `tools/selfgithub.py`, `selffix.py`, `selfdiag.py` | Reuse for HNS-179/180 |

Still open: full data-store map and threat map.
