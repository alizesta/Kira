[فارسی](README.fa.md) · [Documentation index](docs/README.md)

# Project Kira

Kira is a standalone Windows 11 desktop assistant built with React/TypeScript, Tauri 2 and a Rust Host/Application Runtime. The product has one identity: Kira. It provides chat, model routing, memory, voice, desktop interaction, vision, MCP tools and read-only self-inspection of its own source and runtime diagnostics.

Kira is not an avatar platform or a coding environment. Ren and Mika, character switching, 2D/3D character models, dance/emote presentation, the Kira Code workspace, project workspaces and the code-writing agent have been retired. Ren and Mika are excluded from the active profile registry; their separate conversation and memory data directories are preserved and are not exposed as selectable identities.

## Install and launch

1. Run install.bat and select the permanent data directory.
2. The installer builds the Rust desktop application and Web UI. Optional local Piper voice assets are installed separately.
3. Start with start_kira.bat (or the supported VBS launcher).
4. Update with update_kira.bat. Updates require the new-main branch and preserve the selected data directory.

Do not move databases or credential files while Kira is running. An installer or update completing is not proof that owner-machine runtime acceptance passed.

## Architecture

React/TypeScript → Tauri 2 → Rust Host → Rust Application Runtime → domain services and adapters.

- The Host owns concrete OS, process, network and persistence adapters.
- Application/domain crates own typed use cases, contracts and domain state.
- The UI communicates through the versioned schema at kira/ui_bridge/ui-bridge-v1.schema.json and generated TypeScript contracts.
- Chat, Memory, internal Emotion, Settings and provider routing keep separate state ownership.
- Self-inspection is bounded and read-only: Kira can search/read its own source checkout and inspect runtime diagnostics. It cannot edit source, execute Shell, compile or run tests.

See [Architecture Reference](docs/ARCHITECTURE_REFERENCE.md) and [Rust workspace](rust/README.md).

## Models and routes

Local and cloud routes are selected through explicit policy. Local-only is the safe default; cloud use requires the configured permission. A provider record is not automatically an executable route: a compatible driver must be registered. Credentials are stored through the protected Settings flow and are not part of ordinary settings export.

See [Provider and Route Manager](docs/ROUTE_MANAGER_GUIDE.md), [Kira Intelligence](docs/CHARACTER_INTELLIGENCE_REFERENCE.md) and [Settings and Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md).

## Main capabilities

- **Kira Chat:** one product identity, scoped conversations and provider routing.
- **Memory and internal Emotion:** domain-owned persistence and Kira-scoped cognitive state; no avatar mood or emotion animation.
- **Voice:** local speech components when installed; Gemini Live is a separate cloud-connected session.
- **Desktop and Vision:** consent-aware desktop interaction, one-shot screenshots and opt-in continuous Eye streaming. Mutating actions use the shared Capability Authorizer and per-action approval path.
- **MCP:** configured stdio or Streamable HTTP servers; tool calls pass through the shared Capability Broker and owner-approval path.
- **Self-inspection:** read-only source search/read plus runtime logs and diagnostics. No IDE, project workspace, source editing, shell or build/test execution.

Vision has two distinct paths: a user-requested one-shot desktop snapshot and an opt-in continuous Eye stream routed through the Host-owned VisionLiveController into the active Gemini Live session. An explicit screenshot request captures once even when Eye is off; it does not enable Eye, start Live or activate the microphone. The snapshot is delivered as an ephemeral image in Chat, while foreground-window identity, allowlist/blocklist and sensitive-window privacy checks remain enforced. Continuous Eye requires its own explicit consent, enabled Eye setting, available capture and ready Gemini Live route; it is not a background recorder and is dormant by default. See [One-shot Desktop Screenshot Delivery](docs/DESKTOP_SCREENSHOT_FLOW.md) for the capture/consent lifecycle, image event contract, UI behavior and regression evidence. Owner-machine Windows acceptance remains a separate gate.

See [Runtime Reference](docs/RUNTIME_REFERENCE.md) and [MCP Server Integration](docs/MCP_AGENTS.md).

## Language and voice behavior

UI language, response language, speech-recognition language and TTS voice are independent. Changing the UI language does not automatically change the spoken voice or conversation language.

See [Operations Guide](docs/OPERATIONS_GUIDE.md) and [Kira Intelligence Reference](docs/CHARACTER_INTELLIGENCE_REFERENCE.md).

## Development checks

The current UI scripts are defined in ui/package.json. From ui/ run npm test, npm run contracts:check, npm run typecheck and npm run build.

Rust format/check/test/Clippy commands are documented in [rust/README.md](rust/README.md). Windows-only installer, Credential Manager, audio-device, capture, WebView and migration checks must run on the supported Windows environment. A test definition or source review is not a test pass.

The root [PROJECT_TRACKER.md](PROJECT_TRACKER.md) is the only active task-status source.
