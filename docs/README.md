# Kira Documentation

The root tracker is the only active task queue. `Bugsbunny.md` is the active defect ledger; `LOCAL_TESTER.md` is only the owner-run Windows acceptance checklist.

## Start here

- [Architecture Reference](ARCHITECTURE_REFERENCE.md) — production layers, ownership and cross-domain invariants.
- [Chat Architecture](CHAT_ARCHITECTURE_REFERENCE.md) — request lifecycle, streaming, conversation scope, image tools and terminal events.
- [Runtime Reference](RUNTIME_REFERENCE.md) — Voice/Gemini Live, internal Emotion, Vision/Eye, Desktop capabilities and diagnostics.
- [UI Reference](UI_REFERENCE.md) — React workspace, navigation, Chat interaction and design/accessibility rules.
- [Kira Intelligence](CHARACTER_INTELLIGENCE_REFERENCE.md) — single-identity Kira, Memory, internal Emotion and read-only self-inspection.
- [Operations Guide](OPERATIONS_GUIDE.md) — installation, configuration and Windows operations.
- [Settings and Secrets](SETTINGS_SECRETS_ARCHITECTURE.md) — settings ownership, credential handling and migrations.
- [Provider and Route Manager](ROUTE_MANAGER_GUIDE.md) — provider catalogue, capability and route selection.
- [MCP Server Integration](MCP_AGENTS.md) — external tool server configuration and safety.
- [Shared Skills](SHARED_SKILLS.md) — supported reusable tool skills.
- [Platform Migration History](PLATFORM_MIGRATION_HISTORY.md) — historical migration decisions.
- [Engineering Verification History](ENGINEERING_VERIFICATION_HISTORY.md) — dated verification evidence.
- [Rust workspace](../rust/README.md) — crates, commands and Rust checks.
- [Neural Architecture](KIRA_NEURAL_ARCHITECTURE.html) — interactive overview of Kira's cognitive/runtime wiring.

## Documentation rules

1. Update the existing authoritative reference before creating another document for the same subject.
2. Keep one canonical explanation per contract; link instead of duplicating.
3. Keep historical reports only when they explain a decision or contain evidence still needed. Historical files are not live status.
4. Never claim a test passed unless it actually ran on the stated commit and platform.
5. Do not document retired product paths as current capabilities: multi-character UI, Kode/Kira Code, writable coding workspaces, animated characters, avatar performance or floating aura/orb effects.
6. Use `PROJECT_TRACKER.md` for open work, `Bugsbunny.md` for unresolved defects and `LOCAL_TESTER.md` for owner-run Windows acceptance.
