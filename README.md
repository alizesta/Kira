[فارسی](README.fa.md) · [Documentation index](docs/README.md)

# Project AOne

AOne is a standalone Windows desktop assistant built with React/TypeScript, Tauri 2 and a Rust Host/Application Runtime. Its active product identity is AOne only.

AOne is not a coding agent or development environment. Kode/AOne Code, IDE/workspace, writable project registry and source-writing tools are retired. Chat cannot edit source, execute Shell, compile or run tests. There is no living or animated character presentation: no Live2D/VRM, 2D/3D model, dance, motion, emote, mood card or visual Emotion controller. Floating aura/orb/light presentation is out of scope. Legacy Ren/Mika conversations and Memory data are preserved without exposing those identities in the product.

## Install and launch

1. Run `install.bat` and select the permanent data directory.
2. The installer builds the Rust desktop application and Web UI. Optional local speech assets are installed separately.
3. Start with `start_aone.bat`.
4. Update with `update_aone.bat`; updates use `new-main` and preserve the selected data directory.

Do not move databases or credential files while AOne is running. Installer/update completion alone is not proof of Windows runtime acceptance.

## Architecture

React/TypeScript → Tauri 2 → Rust Host → Rust Application Runtime → domain services and adapters.

- Host owns OS, process, network, device and persistence adapters.
- Application/domain crates own typed use cases, contracts and domain state.
- UI communicates through `aone/ui_bridge/ui-bridge-v1.schema.json` and generated TypeScript contracts.
- Chat, Memory, internal Emotion, Settings and provider routing have separate state ownership.
- Self-inspection is bounded and read-only: AOne can search/read its own source checkout and inspect runtime diagnostics, but cannot edit source, execute Shell, compile or run tests.

See [Architecture Reference](docs/ARCHITECTURE_REFERENCE.md), [Neural Architecture](docs/KIRA_NEURAL_ARCHITECTURE.html) and [Rust workspace](rust/README.md).

## Main capabilities

- **Chat and reasoning:** scoped conversations, bounded message queue, Stop, attachments, tool progress and approval feedback.
- **Model selection:** eligible Free Gemini Chat models can be selected beside the composer; model-specific Effort levels appear only when supported. Newly discovered Free models are enabled automatically; Paid preferences are not changed. Free eligibility is not a quota guarantee.
- **Memory and internal Emotion:** AOne-scoped cognitive context and persistence; no visual mood/avatar presentation.
- **Voice:** local speech components when installed; Gemini Live is a separate real-time voice session. Current Live startup prefers `gemini-4-live`, then `gemini-live-1`, then `gemini-3.8-live` when a handshake fails.
- **Vision/Eye:** one-shot screenshots and opt-in continuous Eye. Default Eye cadence is 2 seconds, capped at 30 frames/minute. Images remain Conversation-scoped and route only to models with Vision capability.
- **Desktop tools:** Live can use authorized desktop tools directly or delegate a larger task to the bounded `desktop_task` Computer Use loop. Standing Access can persist across restarts; Kill Switch revokes it and sensitive actions still require approval.
- **MCP and diagnostics:** configured external tools, structured logs and read-only self-inspection.

Voice controls are opened from Settings, not the main sidebar. Appearance Settings include a selectable font picker. A full-screen visual answer may place the Reply Island next to a referenced point; its internal marker is hidden from the user.

See [Chat Architecture](docs/CHAT_ARCHITECTURE_REFERENCE.md), [Runtime Reference](docs/RUNTIME_REFERENCE.md), [UI Reference](docs/UI_REFERENCE.md), [AOne Intelligence](docs/CHARACTER_INTELLIGENCE_REFERENCE.md), [Provider and Route Manager](docs/ROUTE_MANAGER_GUIDE.md), [Settings and Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md) and [MCP Server Integration](docs/MCP_AGENTS.md).

## Development checks

UI scripts are defined in `ui/package.json`. From `ui/` run `npm test`, `npm run contracts:check`, `npm run typecheck` and `npm run build`.

Rust format/check/test/Clippy commands are documented in [rust/README.md](rust/README.md). Small documentation/comment-only changes do not require a GitHub Actions run. Cross-module, runtime, security, concurrency, protocol, dependency, build/release and platform-integration changes require proportionate verification. Windows-only installer, Credential Manager, audio, capture and WebView2 behavior must be verified on Windows.

The root [PROJECT_TRACKER.md](PROJECT_TRACKER.md) is the only active task-status source.
