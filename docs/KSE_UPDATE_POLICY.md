# KSE-08.2 — Update Classes, Dependency Policy & Planning

**Status:** Source/contract implementation complete; owner verification and KSE-08.3 execution integration pending.  
**Planner:** \`kira/kse/update_planner.py\`  
**Wire schema:** \`kira/kse/schemas/v1/update_plan.schema.json\`  
**Regression tests:** \`tests/kse/test_update_planner.py\`

## Safety boundary

KSE-08.2 is a read-only planning layer. It does not resolve versions, contact package/model registries, download files, invoke pip/Cargo, modify PATH, install packages, run migrations, activate releases or perform rollback. Those actions are outside this task and require the later KSE-08.3/KSE-06 execution gates and owner approvals.

Every plan carries the exact current and target revision, typed artifact list, current/target version, source, expected SHA-256, affected repository-relative files, declared migrations, per-artifact changelog, disk requirement, safety margin, available capacity, rollback route, required approvals, blocked reasons, risk summary and a canonical SHA-256 plan digest.

## Update classes and approval policy

| Class | Scope | Default policy |
|---|---|---|
| Application release | Kira source/runtime bundle | Requires KSE-08.1 verified signed provenance, exact target hash and owner approval |
| Python dependency | One explicitly declared dependency group | Exact target hash, dependency allowlist and owner approval |
| Model download | One explicitly approved model artifact | Exact target hash, model allowlist and owner approval |
| System component | OS, Python runtime, Rust toolchain, GPU/graphics driver, security software, PowerShell and global PATH | Blocked; no silent or in-place update |

An external account or permission change adds a separate \`EXTERNAL_ACCOUNT_OR_PERMISSION_CHANGE\` approval requirement. A plan containing any blocked artifact is \`BLOCKED\`, regardless of other approvals.

## Dependency inventory

The inventory loader reads the repository's Core, system-optional, audio, OCR, Persian voice, Kitten voice and development requirement files. It records normalized package name, original requirement/range, environment marker, feature group and source file. It does not resolve or install packages.

License and security fields default to \`UNVERIFIED\` and \`NOT_ASSESSED\`. No license or vulnerability status is inferred from package names or requirement files. A separate trusted metadata/advisory source must provide verified values before those risks can be cleared. Repeated package declarations across independent feature groups remain visible; conflicting constraints fail inventory loading.

VCS, URL, editable and local-path requirements are rejected as inventory entries until their provenance can be represented explicitly. The existing Windows/Python lock generator remains the source of hash-locked resolver output; this planner does not regenerate or modify those locks.

## Disk, migration and rollback

Required disk capacity is the sum of declared artifact sizes plus the explicit safety margin. Insufficient capacity blocks the plan. Missing per-artifact changelog, unverified license/security metadata and declared migrations remain visible as risk flags; migrations are listed explicitly and are never executed here.

The caller must provide a concrete rollback route grounded in KSE-06's immutable release/rollback mechanism. A prose route is recorded, not executed or independently proven by this planner. The plan's disk figures and artifact sizes must be collected from trusted preflight/metadata adapters before any later execution.

## Trust and integration requirements

The \`provenance_verified\` and \`allowlisted\` fields are trusted caller assertions, not cryptographic checks performed by this module. Application callers must obtain provenance from the KSE-08.1 supervisor verification result. Dependency/model callers must obtain allowlist decisions and target digests from owner-controlled policy/registry sources. User-supplied or model-generated booleans must never be treated as authorization.

The planner is exported from \`kira.kse\` but is not registered as an install/update tool. KSE-08.3 must separately implement trusted metadata adapters, owner approval capture, offline handling, bounded download, hash/signature re-verification, staging through KSE-06, audit and interruption-safe rollback before updates can run.

## Verification limits

Regression tests are authored in \`tests/kse/test_update_planner.py\`; they were not executed by the implementation agent. No Python imports, type checks, build, package resolver, network metadata lookup, license audit, CVE scan, disk preflight, Windows runtime, download, installation or activation was run. License/security status remains explicitly unknown until trusted sources are integrated.
