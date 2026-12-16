# Platform and Migration History

This file condenses the former change-history and Rust/platform migration records. It is historical evidence, not a live implementation map. For current ownership use [Architecture Reference](ARCHITECTURE_REFERENCE.md), [Rust workspace](../rust/README.md) and the root [PROJECT_TRACKER.md](../PROJECT_TRACKER.md).

## 1. Platform transition

The recorded migration moved Kira away from the earlier Python/Qt/WebShell composition toward one production desktop path:

React/TypeScript UI → Tauri 2 → Rust Host → Rust Application Runtime → domain crates.

The Rust Host owns native OS, filesystem, process, provider transport and concrete persistence adapters. Application/domain crates expose typed ports and own domain behavior. The UI communicates through the versioned schema at kira/ui_bridge/ui-bridge-v1.schema.json and generated TypeScript contracts.

Historical Qt/Python retirement inventories (KRP-060/062) describe the transition and its source-audit findings. They must not be used as proof that every optional Python helper, test fixture or packaging dependency is absent today. Verify the current tree and build path.

## 2. Rust migration workstreams

The migration records were organized around these areas:

- **Core and runtime foundations (KRP-010–016):** shared contracts, Host/Application separation, lifecycle ownership, event and IPC boundaries.
- **Character, Memory, Voice, Vision and Research (KRP-017–024):** character scope, memory/emotion ownership, audio/device boundaries, perception/capture and repository-backed research.
- **Execution, diagnostics and acceptance (KRP-025–029):** tool execution, diagnostics, failure containment, persistence and platform acceptance.

Detailed task-level migration records remain in [KRP-010–016](../rust/docs/MIGRATION_KRP_010_016.md), [KRP-017–024](../rust/docs/MIGRATION_KRP_017_024.md) and [KRP-025–029](../rust/docs/MIGRATION_KRP_025_029.md).

## 3. Key ownership decisions

- Application defines domain ports; Host implements concrete Windows, filesystem, database, process and provider adapters.
- One Runtime owns application lifecycle and service composition.
- Chat, Memory, Emotion, Settings, Research and provider routing keep distinct state ownership and persistence contracts.
- Voice uses an application-owned transport/device contract; concrete Gemini Live and device adapters belong at the Host/platform boundary.
- MCP configuration parsing and tool protocol are transport-neutral; stdio process creation, environment filtering and file access belong to Host.
- UI command/event contracts are versioned and generated; UI code must not call Rust internals directly.
- A source-level API catalog or migration plan does not prove that the workspace compiles or that Windows runtime acceptance passed.

## 4. Recorded migration and hardening outcomes

The archived reviews record:
- Rust emotion state migration and a backward-timestamp failure investigation, followed by a timestamp-normalization correction. Re-check the current implementation before treating the historical defect as open.
- Per-crate public API and state-ownership inventories, with follow-up work for duplicate state, cross-character isolation and compatibility boundaries.
- Tauri capability/CSP hardening and native command authorization work, with Windows invoke-level and packaged-app acceptance tracked separately.
- Extraction of platform-specific persistence, process and transport adapters from Application into Host.
- A headless Host entry point intended to exercise the same Runtime composition without a WebView.
- Legacy Python/Qt retirement and the move to a single Tauri desktop package.

These are dated records; the current code and active tracker decide whether any item remains open.

## 5. Settings and Secrets

The dedicated [Settings and Secrets Architecture](SETTINGS_SECRETS_ARCHITECTURE.md) is the maintained contract. In brief: Settings and secret policy are Rust-owned; Host owns JSON/Windows Credential Manager/legacy DPAPI adapters; RouteRegistry owns provider metadata; secrets use stable provider targets and short-lived zeroizing leases; settings reads use immutable snapshots and one serialized writer. Migration from legacy DPAPI data must be verified before the old value is retired.

## 6. Change-history scope

The previous change archive included T0–T5 integration history, File Agent and Desktop Interaction work, KRP-005 pointer follow-up, KRP-027 model-backed Brain reflection, Tauri window-command policy, Python service migration and Qt retirement inventories. These records are summarized here to avoid maintaining a second implementation tracker. Consult the corresponding source history only when investigating a specific regression or compatibility question.

## 7. Verification boundary

The historical files mix source inspection, authored tests, executed test results and owner-only acceptance. They are not equivalent. In particular:
- Source inspection establishes what was present in the inspected commit, not runtime correctness.
- Linux test results do not prove Windows behavior.
- Tauri packaging, Credential Manager, real device/audio, migration/restore and installer acceptance require their actual target environment.
- Do not carry old blocker labels forward without re-checking the current branch.
- Do not claim a migration complete solely because compatibility code or a task document exists.

## 8. Persian summary

این سند تاریخچهٔ مهاجرت پلتفرم و Rust را خلاصه می‌کند. مسیر Production ثبت‌شده React/TypeScript، Tauri 2، Rust Host و Application Runtime است. جزئیات تسک‌های KRP در سه سند مهاجرت Rust باقی مانده‌اند. وضعیت واقعی هر قابلیت باید از کد فعلی، ترکر فعال و تست اجراشده استخراج شود؛ گزارش‌های قدیمی صرفاً شواهد تاریخ‌دار هستند.