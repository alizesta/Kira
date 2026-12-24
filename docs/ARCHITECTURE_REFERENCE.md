# Kira Architecture Reference

This is the canonical description of the production architecture and ownership boundaries. Historical audits are evidence only; they do not describe current status.

## 1. Production structure

React/TypeScript UI → Tauri 2 desktop host → Rust Host → Rust Application Runtime → domain services and adapters.

- **UI:** presentation, navigation, localization and feature clients.
- **Tauri host:** window lifecycle, WebView2, native integration and packaging.
- **Rust Host:** production composition root, IPC dispatch, concrete OS/storage/provider/device adapters and event delivery.
- **Application Runtime:** use cases, lifecycle coordination, typed ports, Settings and domain orchestration.
- **Domain crates:** Chat, Providers, Voice, Memory, internal Emotion, Vision, Capability Execution and read-only Self-Inspection.

The production desktop package is `ui/src-tauri/Cargo.toml`; the UI workspace is `ui/`. The versioned UI/Core schema is `kira/ui_bridge/ui-bridge-v1.schema.json`; generated TypeScript is `ui/src/bridge/contracts.ts`. Qt/WebShell and the former Python application runtime are not production entry points.

## 2. Request and lifecycle boundaries

React feature client → typed bridge → Tauri command → Host dispatcher → Application use case/domain port → owning adapter or store → typed response.

- Application Runtime owns lifecycle. Domain crates must not create parallel runtimes, schedulers or stores.
- Host owns concrete platform and persistence adapters. UI must use the versioned bridge, not Rust internals.
- Each domain owns its state and persistence contract. Chat, Memory, Emotion and Settings are separate ownership boundaries.
- Composition is explicit and dependencies flow inward. Domain/Application code must not depend on React, Tauri, Win32 APIs or concrete database/provider implementations.
- Source code or a test definition is not proof of runtime acceptance; verification belongs in the active tracker.

## 3. Rust crate ownership

The Cargo layer map is enforced by `scripts/dependency_rules.json`. This table describes production responsibility, not permission to add parallel infrastructure.

| Layer / crate | Owns | Must not own |
|---|---|---|
| Kernel — `kira-core` | Stable identity, typed contracts, policy/version primitives and shared clock/boundary abstractions | UI, OS APIs, concrete persistence or provider SDKs |
| Kernel — `kira-ipc` | Canonical IPC schema, validation, dispatch metadata and safe envelopes | Tauri window lifecycle or domain use-case policy |
| Domain — `kira-chat` | Context assembly, route policy, provider-neutral gateway/queue contracts and tool orchestration | Provider wire formats, UI state or concrete stores |
| Domain — `kira-memory-engine` | Kira-scoped Memory state, retrieval rules and typed Memory operations | Concrete Host storage adapters |
| Domain — `kira-emotional-engine` | Kira-scoped internal Emotion state, aggregate validation and persistence contract | SQLite connections, schema and backup mechanics |
| Domain — `kira-capability`, `kira-vision` | Capability authorization/execution policy and consent/frame-gating policy | Direct OS input/capture implementation |
| Application — `kira-app` | Use cases, Settings/credential policy, service lifecycle and typed ports | Concrete OS, provider or audio-device adapters |
| Adapters — `kira-providers` | Provider-specific request/response and streaming wire translation | Route selection, retries and application authorization |
| Adapters — `kira-voice-runtime`, `kira-voice-live-bridge` | Audio/device/DSP mechanics and Live transport mechanics | User consent or application lifecycle ownership |
| Adapters — `kira-desktop` | OS desktop backend behind typed capabilities | Approval policy or direct model authorization |
| Composition — `kira-host` | One production composition root, concrete adapters, IPC registration and event delivery | A second Runtime, scheduler, store registry or event authority |

`kira_app::RuntimeBuilder` validates and manages service lifecycle; `kira_host::bootstrap::Host` wires concrete implementations and registers IPC. These are distinct responsibilities, not competing application entry points.

## 4. Product boundaries

- Kira is the only active product identity. Legacy Ren/Mika conversations and Memory data are preserved, but no profile selector, activation or character-scoped UI is exposed.
- Kira is not a coding agent. Kode/Kira Code, IDE/workspace, writable project registry and source-writing tools are retired. Self-inspection is limited to bounded read-only access to Kira's own source and runtime diagnostics.
- No living or animated character, Live2D/VRM, 2D/3D model, dance, motion, emote, mood card or visual Emotion controller belongs to the product. Floating aura/orb/light presentation is also out of scope.
- A static Kira portrait may appear in the Chat identity card; it is not a character runtime and must not animate.
- Emotion is internal cognitive state. It may inform response context but must not drive a visual character.
- Gemini Live is a real-time voice session, not Live2D. Voice and Eye/Vision remain separate consent-governed capabilities.

## 5. Cross-domain invariants

1. One owner for composition, lifecycle, command registry and event authority.
2. Persistent state remains with its owning domain; do not merge unrelated stores into a mutable global store.
3. IPC is versioned, validated and transport-independent. Commands, events, cancellation and errors use canonical typed contracts.
4. Provider execution is bounded and cancellable. Retry only transient/idempotent operations; preserve request identity and terminal-state guarantees.
5. Secrets and privileged OS actions stay behind Rust-owned adapters and explicit authorization.
6. Windows-only behavior must be verified on Windows. Source inspection and Linux tests do not establish Windows acceptance.
7. Performance optimization is measurement-led; do not add complexity without a demonstrated bottleneck.

## 6. Screenshot and Eye Vision boundary

One-shot desktop screenshots and continuous Eye Vision are separate capabilities. An explicit request to take/show a screenshot authorizes one temporary Snapshot; it does not enable Eye Mode, start Gemini Live or activate the microphone.

- Snapshot capture uses the Host capture worker's foreground-window identity, allowlist/blocklist and sensitive-window privacy policy.
- The temporary Snapshot grant is revoked after capture.
- Successful screenshots are delivered as scoped, ephemeral image attachments to the active Kira Conversation.
- Continuous Eye requires its own opt-in setting and explicit consent, available Capture and a ready Gemini Live route.
- Frames flow through the existing Host VisionLiveController/VisionService/FrameGate; no second capture runtime or background recorder is allowed.
- Chat image tools may reuse a fresh accepted frame only within the same Conversation. Provider routing must check actual Vision capability; a text-only route must never receive image bytes.

## 7. Desktop and diagnostics wiring

Mutating mouse/keyboard actions share one `kira_desktop::lease::InputLease`. The lease does not queue stale input: a competing action is refused. Live tool calls are scoped to their session and cancelled when that session ends or the model cancels. Standing Access can persist an Owner grant across restarts for ordinary permitted input; the Kill Switch revokes it. Destructive or externally consequential actions still require separate approval. Screen privacy rules have one Host-owned reader.

The UI reports visible error alerts through the versioned `console.report` command. The Help panel's Errors view reads the Host console; it is not a second log store. Diagnostics tools share one guidance source.

## 8. Self-inspection boundary

Kira may search/read its own source checkout and inspect its runtime logs through bounded diagnostics tools. The path is read-only and must reject arbitrary paths, traversal, external symlinks and oversized reads. It cannot edit source, access arbitrary user projects, execute Shell, compile or run tests.

## 9. Maintained references

- [Chat lifecycle and image/tool contracts](CHAT_ARCHITECTURE_REFERENCE.md)
- [Runtime capabilities](RUNTIME_REFERENCE.md)
- [Kira Intelligence](CHARACTER_INTELLIGENCE_REFERENCE.md)
- [Settings and Secrets](SETTINGS_SECRETS_ARCHITECTURE.md)
- [UI architecture and performance](UI_REFERENCE.md)
- [Platform and migration history](PLATFORM_MIGRATION_HISTORY.md)
- [Engineering verification history](ENGINEERING_VERIFICATION_HISTORY.md)
- [Operations guide](OPERATIONS_GUIDE.md)
- [Rust workspace](../rust/README.md)

## 10. خلاصهٔ فارسی

مسیر Production کیرا شامل React/TypeScript، میزبان Tauri 2، Rust Host، Application Runtime و Crateهای دامنه است. UI فقط از Bridge نسخه‌دار استفاده می‌کند. Host مالک Adapterهای سیستم‌عامل و ذخیره‌سازی است و هر دامنه مالک State خودش باقی می‌ماند. Kira فقط یک هویت فعال دارد؛ Kode، Workspace کدنویسی، شخصیت متحرک و نور/Orb شناور جزو محصول نیستند. Emotion و Memory داخلی باقی می‌مانند و Self-Inspection فقط‌خواندنی است. Screenshot یک‌باره و Eye پیوسته دو مسیر مستقل‌اند؛ تصویر فقط به Conversation جاری و Provider دارای Vision می‌رسد.
