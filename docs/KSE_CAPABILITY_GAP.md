# KSE-14.1 — Capability Request & Gap Analysis

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/capability_gap.py`  
**Wire contract:** `$defs.CapabilitySpec`, `$defs.CapabilityMatch`, `$defs.CapabilityGapReport`

## Capability specification

A capability request records:
- the user-visible outcome and trigger;
- required operations and input/output shapes;
- permission requirements and data scope;
- external services and dependencies;
- threat considerations and acceptance criteria.

The specification may be incomplete. Missing operations or acceptance criteria produce `NEEDS_CLARIFICATION`; they are not silently invented.

## Existing-tool reuse analysis

The analyzer reads the current `ToolRegistry.all()` inventory and copies only metadata: tool name, description, categories, parameter names, access level, permission level and backend. It does not inspect handler internals, call handlers, or execute tools.

A deterministic lexical matcher compares required operations, inputs and outputs against the registered tool metadata. It returns up to ten candidates, exact matched/unmatched operation labels, matched inputs/outputs, tool categories, parameter names, access/permission levels, backend and a bounded score. The result is a triage aid, not semantic proof:
- `REUSE_CANDIDATE`: every requested operation has a strong metadata match; inspect the actual tool contract before reuse.
- `PARTIAL_REUSE`: some operations match; unmatched operations remain explicit.
- `POTENTIAL_GAP`: no strong match was found. This never proves absence; dynamic integrations or semantic equivalents may not be represented in the current inventory.
- `NEEDS_CLARIFICATION`: the specification lacks required operations or acceptance criteria.

The report always says `availability_status: NOT_IMPLEMENTED`. A lexical match does not mean the requested behavior works, is enabled, or is safe to call.

## Owner gates

The report emits explicit `approval_items` for every requested permission, data scope, external service and dependency. `approval_required` is true whenever this list is non-empty. The analyzer never grants permissions, installs dependencies, creates external accounts, stores credentials, or writes code.

Secret-like values in specification text and tool metadata are redacted. Tool count, candidate count, field lengths and list sizes are bounded. Duplicate tool names and oversized inventories fail closed.

## Verification boundary

Regression-test source is in `tests/kse/test_capability_gap.py`. It covers reuse, partial matches, potential gaps vs proven absence, incomplete specifications, owner approval items, duplicate/oversized inventories, secret redaction and deterministic ordering. Tests, builds, live tool execution and GitHub Actions were not run by the implementation agent. No capability is declared implemented by this task.
