# Capability Catalogue, Authorization and Execution Broker Preflight — KRP-019

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-019 implementation is not started. KRP-005 and KRP-011–014 Runtime/domain foundations remain prerequisites.
**Execution:** Source inspection only; no code, policy, permission, dependency or lockfile changes; no tools were executed and no tests/Cargo commands/Actions were run.

## 1. Current central authority

Python ToolRegistry is currently the single entry point for tool execution. ToolRegistry.execute resolves the declared tool, normalizes/validates arguments, asks its one AccessManager for policy/permission/confirmation/explicit-intent decisions, calls the handler and records the result. It also clips/redacts outputs. The registry declares capability metadata including permission level, domain, backend, input/output ceilings, timeout and scope.

AccessManager in kira/tools/sysaccess.py owns permission policy, session-scoped intent/taint state, one-shot Rust Grants, backend selection and the in-memory execution journal. Its policy levels are READ, CONTROL, FILE, ELEVATED and PROTECTED. It fails closed for unknown levels, requires explicit user intent for selected operations, requires confirmation for elevated/protected operations and taints future CONTROL/FILE actions after untrusted external content is read.

PathPolicy in kira/tools/access.py resolves paths (including links/junctions and Windows Known Folders) before checking allowed roots, blocked system roots and sensitive directories/names. Rust kira_harness_core::path_policy mirrors the core sensitive-name/path decisions, but the Python wrapper still owns Windows path resolution and settings-derived allowed roots.

## 2. Harness policy layers

Existing Harness code adds Run-scoped enforcement around the ToolRegistry:
- Dispatcher enforces run capability allowlists, scope checks, excluded categories, no-blind-repeat and verified results. It delegates the final permission decision and tool execution to the existing ToolRegistry/AccessManager.
- policy_engine combines DENY, REQUIRE_APPROVAL and ALLOW with fail-closed precedence; policy check exceptions deny.
- scope.py checks character/session/workspace/revision/filesystem/process/network/resource limits and denies every mismatch.
- provenance.py records external source evidence against Run/invocation; taint is carried across resumed work.
- isolation.py maps capabilities to required worker tiers; unknown capabilities require the strictest tier.
- broker.py is an already-authorized bounded process runner. It does not decide permissions and uses the existing run_bounded_process path, scrubbed environment, time/output limits and stop callback.
- worker_protocol.py defines the process-worker message boundary.

These are layered controls, not permission systems to duplicate. KRP-019 must consolidate them into one Rust-owned policy/capability decision path while retaining specialized OS/path/process adapters behind explicit ports.

## 3. Existing trusted Supervisor boundary

rust/kse-supervisor remains a separate trusted activation/recovery boundary. Its source includes audit, path policy and Windows sandbox/audit modules. The Supervisor is not a general tool registry and must not be bypassed by the Runtime. Runtime admission, user approval and capability policy remain distinct from Supervisor process activation/trust checks.

## 4. Target Rust ACI model

Rust Runtime owns one canonical capability catalogue and one authorization pipeline. Tauri commands can request named use cases only; they cannot invoke arbitrary shell, filesystem, network, provider, process, clipboard, device or secret-store operations.

Each capability declaration needs typed metadata:
- stable capability ID and version;
- domain/category and backend adapter ID;
- typed input/output schema and strict validation;
- permission/risk class and whether explicit user intent is required;
- character/session/workspace/revision/resource scope requirements;
- provenance/taint requirements and trusted/untrusted input labels;
- approval policy, one-shot grant binding, expiry and policy version;
- worker isolation tier, timeout/deadline, CPU/memory/output/observation limits;
- idempotency/replay semantics and result verifier;
- audit/redaction rules and bounded output policy.

Authorization order must be deterministic and fail closed: parse/validate → resolve capability → validate explicit identity and scope → evaluate provenance/taint → evaluate risk/intent/approval → validate worker isolation and budgets → reserve idempotency/lease → execute through the one broker → verify result → persist audit/outcome. An adapter failure or policy exception is a denial, not an implicit allow.

## 5. Single execution broker

One Rust-owned ExecutionBroker coordinates already-authorized execution. It does not become a second permission engine or shell runner. It dispatches only through registered typed backend adapters and enforces the final execution envelope: cancellation, deadlines, process isolation, environment scrubbing, resource/output bounds, result collection, redaction and audit.

Windows-specific filesystem, UI Automation, COM/Core Audio, SendInput, WinRT and fixed PowerShell operations remain narrow Tauri/native adapters or isolated worker adapters. No arbitrary PowerShell command string or unrestricted shell API is exposed to React. A capability must declare the exact adapter/backend it may use; backend fallback is explicit and the actual backend is recorded.

## 6. Migration boundaries

- KRP-011 provides shared IDs, clock/deadlines, errors and event metadata.
- KRP-012 defines domain ports and separates policy from concrete OS/database/network adapters.
- KRP-013 constructs the single Runtime and injects one capability catalogue, policy engine, broker, event publisher and audit sink.
- KRP-014 moves Run lifecycle and dispatcher invocation into Rust so approvals/cancellation/taint bind to the same Run.
- KRP-017 supplies validated character/session/workspace identity; active UI tab is never authorization context.
- KRP-019 ports ToolRegistry declarations and AccessManager decisions into Rust. Keep Python compatibility adapters only for unmigrated slices; do not allow them and Rust to independently authorize the same production operation.
- Keep Rust PathPolicy as the canonical pure policy; keep Windows canonicalization/Known Folder resolution in a narrow OS adapter. Remove duplicate Python policy only after parity tests pass.
- Keep KSE Supervisor separate and require its trust/activation checks for process operations.

## 7. Required security tests

- every capability defaults to deny unless explicitly registered and authorized;
- malformed/unknown capability IDs, unknown permission levels, invalid arguments and policy exceptions fail closed;
- character/session/workspace/revision/network/resource mismatch denies without revealing foreign data;
- tainted external content forces the required approval for CONTROL/FILE actions and taint survives Run resume;
- explicit-intent gate is tied to the current user request, not stale UI state or model-generated text;
- grants are one-shot, expiring, bound to exact arguments/capability/policy version/Run and invalidated on change;
- no blind repeat after a failed/uncertain side effect; idempotency is reserved before execution and result reconciliation is explicit;
- secret environment variables are scrubbed; credentials never appear in tool output, logs, errors or React events;
- filesystem symlink/junction traversal, UNC/device paths, sensitive names/directories, Windows roots and allowed-folder boundaries;
- process isolation tier absence blocks high-risk execution; time/CPU/memory/output/observation ceilings are enforced;
- cancellation propagates to process trees and workers; shutdown does not orphan children or report unverified success;
- backend fallback is explicit, bounded and audited; no arbitrary shell or PowerShell escape;
- tool result verifiers fail closed and the audit journal records allow/deny/approval/failure without raw secrets;
- concurrency tests prove one capability catalogue, one policy authority, one broker and one active idempotency/lease owner.

## 8. Verification boundary

Reviewed: ToolRegistry, AccessManager, PathPolicy, Harness Dispatcher, policy_engine, scope, provenance, isolation, ExecutionBroker, worker protocol, Rust Harness path_policy and KSE Supervisor entry point.

No tool execution, security test, Windows path test, sandbox test, process-tree test or Tauri boundary test was run. This preflight does not certify the current implementation secure in the owner's Windows environment. KRP-019 implementation remains ordered after KRP-011–017 and gated by KRP-005.

**No source code or permission policy was modified.**