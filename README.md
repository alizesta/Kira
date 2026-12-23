[فارسی](README.fa.md) · [Documentation index](docs/README.md)

# Project Kira

Kira is a standalone Windows 11 desktop assistant built with React/TypeScript, Tauri 2 and a Rust Host/Application Runtime. Its active capabilities are Chat and reasoning, provider routing, Memory, internal Emotion, Voice, Vision/Eye, authorized desktop tools, MCP and read-only self-inspection.

Kira has one active product identity. Ren/Mika profiles and selectors are retired; legacy conversations and memory data are preserved without exposing those identities in the product. Kira is not a coding agent or development environment: Kode/Kira Code, IDE/workspace, project registry and source-writing tools are retired. Chat cannot edit source, run shell commands, compile or execute tests.

Kira has no living or animated character presentation: no Live2D/VRM, 2D/3D model, dance, motion, emote, mood card or visual emotion controller. Floating aura/orb/light effects are outside the product scope. A single static Kira portrait may be used in the Chat identity card; it must not animate. Internal Memory and Emotion remain cognitive domains. Gemini Live is a real-time voice session and is not Live2D.

## Install and launch

1. Run `install.bat` and select the permanent data directory.
2. The installer builds the Rust desktop application and Web UI. Optional local Piper voice assets are installed separately.
3. Start with `start_kira.bat` (or the supported VBS launcher).
4. Update with `update_kira.bat`. Updates use the `new-main` branch and preserve the selected data directory.

Do not move databases or credential files while Kira is running. An installer/update completing is not proof of owner-machine runtime acceptance.

## Architecture

React/TypeScript → Tauri 2 → Rust Host → Rust Application Runtime → domain services and adapters.

- The Host owns concrete OS, process, network, device and persistence adapters.
- Application/domain crates own typed use cases, contracts and domain state.
- The UI communicates through the versioned schema at `kira/ui_bridge/ui-bridge-v1.schema.json` and generated TypeScript contracts.
- Chat, Memory, internal Emotion, Settings and provider routing have separate state ownership.
- Self-inspection is bounded and read-only: Kira can search/read its own source checkout and inspect runtime diagnostics. It cannot edit source, execute Shell, compile or run tests.

See [Architecture Reference](docs/ARCHITECTURE_REFERENCE.md), [Neural Architecture](docs/KIRA_NEURAL_ARCHITECTURE.html) and [Rust workspace](rust/README.md).

## Main capabilities

- **Kira Chat:** scoped conversations, bounded message queue, reliable stop and tool progress/approval visibility.
- **Memory and internal Emotion:** domain-owned persistence and Kira-scoped cognitive context; no visual mood/avatar presentation.
- **Voice:** local speech components when installed; Gemini Live is a separate cloud-connected real-time session.
- **Desktop and Vision:** consent-aware desktop interaction, one-shot screenshots and opt-in continuous Eye streaming. Mutating actions use the shared Capability Authorizer and owner approval.
- **MCP:** configured stdio or Streamable HTTP servers; tool calls pass through the shared Capability Broker and approval path.
- **Self-inspection:** read-only source search/read plus runtime logs and diagnostics. No IDE, project workspace, source editing, shell or build/test execution.

A one-shot screenshot is requested explicitly and does not enable Eye, start Gemini Live or activate the microphone. Continuous Eye requires its own consent, enabled setting, available capture and a ready Gemini Live route. Images are ephemeral and scoped to the active Conversation; image bytes are sent only to a route that supports Vision. Eye is not a background recorder.

See [Chat Architecture](docs/CHAT_ARCHITECTURE_REFERENCE.md), [Runtime Reference](docs/RUNTIME_REFERENCE.md), [Kira Intelligence](docs/CHARACTER_INTELLIGENCE_REFERENCE.md), [Provider and Route Manager](docs/ROUTE_MANAGER_GUIDE.md), [Settings and Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md) and [MCP Server Integration](docs/MCP_AGENTS.md).

## Language and voice behavior

UI language, response language, speech-recognition language and TTS voice are independent. Changing the UI language does not automatically change the spoken voice or conversation language.

See [Operations Guide](docs/OPERATIONS_GUIDE.md).

## Development checks

The current UI scripts are defined in `ui/package.json`. From `ui/` run `npm test`, `npm run contracts:check`, `npm run typecheck` and `npm run build`.

Rust format/check/test/Clippy commands are documented in [rust/README.md](rust/README.md). Windows-only installer, Credential Manager, audio-device, capture, WebView and migration checks must run on supported Windows. A test definition or source review is not a test pass.

The root [PROJECT_TRACKER.md](PROJECT_TRACKER.md) is the only active task-status source.
