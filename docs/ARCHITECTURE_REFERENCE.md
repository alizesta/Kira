# Kira Architecture Reference

This is the single entry point for production architecture, platform ownership and cross-domain decisions. Historical implementation records live in the history references, not in this file.

## 1. Production structure

React/TypeScript UI → Tauri 2 desktop host → Rust Host → Rust Application Runtime → domain services and adapters.

- **UI:** presentation, navigation, localization and feature clients.
- **Tauri host:** window lifecycle, WebView2, native integration and packaging.
- **Rust Host:** production composition root, IPC dispatch, concrete OS/storage/provider/device adapters and event delivery.
- **Application Runtime:** use cases, lifecycle coordination, typed ports, Settings and domain orchestration.
- **Domain crates:** Chat, Providers, Voice, Memory, Emotion, Capability Execution and Read-only Self-Inspection.

The production desktop package is ui/src-tauri/Cargo.toml; the UI workspace is ui/. The versioned UI/Core schema is kira/ui_bridge/ui-bridge-v1.schema.json and generated TypeScript is ui/src/bridge/contracts.ts. Qt/WebShell and the former Python application runtime are not the production entry point.

## 2. Request and lifecycle boundaries

React feature client → typed bridge → Tauri command → Host dispatcher → Application use case/domain port → owning adapter or store → typed response.

- Application Runtime owns lifecycle. Domain crates must not create parallel runtimes, schedulers or stores.
- Host owns concrete platform and persistence adapters. UI must use the versioned bridge, not Rust internals.
- Each domain owns its state and persistence contract. Chat, Memory, Emotion and Settings are separate ownership boundaries.
- Composition is explicit and dependencies flow inward. Domain/Application code must not depend on React, Tauri, Win32 APIs or concrete database/provider implementations.
- Source code or a test definition is not proof of a runtime pass; verification belongs in the active tracker.

## 2.1 Rust crate ownership map

The Cargo layer map is enforced by `scripts/dependency_rules.json`. The table below describes the intended production responsibility of the main crates; it is not permission to add a parallel service or runtime.

| Layer / crate | Owns | Must not own |
|---|---|---|
| Kernel — `kira-core` | Stable identity, typed contracts, policy/version primitives and shared clock/boundary abstractions | UI, OS APIs, concrete persistence or provider SDKs |
| Kernel — `kira-ipc` | Canonical IPC schema, validation, dispatch metadata and safe envelopes | Tauri window lifecycle or domain use-case policy |
| Domain — `kira-chat` | Context assembly, route policy, provider-neutral gateway/queue contracts and tool orchestration | Provider wire formats, UI state or concrete stores |
| Domain — `kira-memory-engine` | Kira-scoped memory state, retrieval rules and typed Memory operations | Concrete SQLite store remains in the domain pending OPT-083; no unrelated persistence abstractions |
| Domain — `kira-emotional-engine` | Character-scoped emotional state, aggregate validation and the `EmotionCheckpointStore` persistence contract | SQLite connections, schema, journal and backup mechanics |
| Composition — `kira-host` (Emotion adapter) | `EmotionSqliteCheckpointStore` implements the domain port and owns SQLite schema v1, the 4096-row journal, generation/checkpoint transaction, rotating backups and verified recovery | Domain state transitions or legacy sidecar import policy |
| Domain — `kira-capability`, `kira-vision` | Capability authorization/execution policy and consent/frame-gating policy | Direct OS input/capture implementation |
| Application — `kira-app` | Use cases, Settings/credential policy, service lifecycle and typed ports | Concrete OS, provider or audio-device adapters; its current Voice runtime edge is tracked under OPT-023 |
| Adapters — `kira-providers` | Provider-specific request/response and streaming wire translation | Route selection, retries and application authorization |
| Adapters — `kira-voice-runtime`, `kira-voice-live-bridge` | Audio/device/DSP mechanics and Live transport mechanics | User consent, character policy or application lifecycle ownership |
| Adapters — `kira-desktop` | OS desktop backend behind typed capabilities | Approval policy or direct model authorization |
| Composition — `kira-host` | One production composition root, concrete adapters, IPC registration and event delivery | A second Runtime, scheduler, store registry or event authority |

The App Runtime lifecycle coordinator (`kira_app::RuntimeBuilder`) validates and manages service lifecycle; the production Host (`kira_host::bootstrap::Host`) wires concrete implementations and registers IPC. These are distinct responsibilities, not two competing application entry points. Keep one instance of each service and one Host-owned composition path.

## 3. Platform decision register

| Decision | Required invariant |
|---|---|
| One data-root resolver | Never silently switch data roots when the selected root is unavailable; show the active root and require an explicit choice to change it. |
| OS credential storage | Secrets stay out of WebView state, Settings exports and logs. Missing, unreadable, vault-unavailable and provider-rejected states remain distinct. |
| Internal Emotion contract | Core owns Kira's internal emotional state; UI does not render mood cards, character emotes or avatar animation. |
| Chat workspace separation | Split responsibilities only when profiling proves a bottleneck; preserve buffered streaming and request/session identity. |

## 4. Cross-domain invariants

1. One owner for composition, lifecycle, command registry and event authority.
2. Persistent state remains with its owning domain; do not merge unrelated stores into one mutable global store.
3. IPC is versioned, validated and transport-independent. Commands, events, cancellation and errors use canonical typed contracts.
4. Provider execution is bounded and cancellable. Retry only transient/idempotent operations; preserve request identity and terminal-state guarantees.
5. Secrets and privileged OS actions stay behind Rust-owned adapters and explicit authorization.
6. Windows-only behavior must be verified on Windows. Source inspection and Linux tests do not establish Windows acceptance.
7. Performance optimization is measurement-led; do not add complexity without a demonstrated bottleneck.

## 4.1 Desktop screenshot and Eye Vision boundary

One-shot desktop screenshots and continuous Eye Vision are separate capabilities. An explicit request to take/send/show a screenshot authorizes one temporary Snapshot; it does not enable Eye Mode, start Gemini Live or activate the microphone. Snapshot capture continues to use the Capture worker's foreground-window identity, allowlist/blocklist and sensitive-window privacy policy. The temporary `Purpose::Snapshot` grant is revoked after capture. Continuous Eye still requires its own opt-in setting and Live readiness. Successful screenshots are delivered to the active Kira Chat as scoped, ephemeral PNG attachments; binary payloads travel separately from ordinary tool text and are not persisted in the transcript. See [One-shot Desktop Screenshot Delivery](DESKTOP_SCREENSHOT_FLOW.md) for the event contract, UI behavior, limits and verification evidence.

## 4.2 Shared desktop input and diagnostics wiring

Mouse/keyboard mutations from Chat, Gemini Live and the computer-use loop share one `kira_desktop::lease::InputLease`. The lease is non-queuing: a competing action is refused so it cannot execute against a changed screen. Live tool calls are scoped to their session and cancelled when that session ends or the model cancels. Screen privacy lists have one Host-owned reader; capture paths must not read or reinterpret those lists independently. See [Wiring Rules](WIRING.md).

The UI reports visible error alerts through the versioned `console.report` command. The Help panel's Errors view reads the Host console; it is not a second log store. Diagnostics guidance is shared by the Host tools to keep model instructions consistent.

## 5. Maintained references

- [Chat lifecycle and persistence](CHAT_ARCHITECTURE_REFERENCE.md)
- [Runtime capabilities](RUNTIME_REFERENCE.md)
- [Settings and Secrets](SETTINGS_SECRETS_ARCHITECTURE.md)
- [UI architecture and performance](UI_REFERENCE.md)
- [Platform and migration history](PLATFORM_MIGRATION_HISTORY.md)
- [Engineering verification history](ENGINEERING_VERIFICATION_HISTORY.md)
- [Rust workspace](../rust/README.md)
- [Operations guide](OPERATIONS_GUIDE.md)

## 6. Persian summary

مسیر Production کیرا شامل React/TypeScript، میزبان Tauri 2، Rust Host، Application Runtime و Crateهای دامنه است. UI فقط از Bridge نسخه‌دار استفاده می‌کند. Host مالک Adapterهای سیستم‌عامل و ذخیره‌سازی است و هر دامنه مالک State خودش باقی می‌ماند. Runtime، Scheduler، Store و Event Bus موازی نسازید. قراردادها باید تایپ‌شده، محدود و قابل اعتبارسنجی باشند. هر ادعای تکمیل باید به تست اجراشده و محیط واقعی متکی باشد.

## 7. Historical status warning

Older platform reviews recorded gaps in synchronous Host dispatch, event polling, shared-core persistence utilities and Windows credential migration. Those are dated observations, not live defects. Check current source and the root tracker before reopening or closing any item.