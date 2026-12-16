# Kira Documentation

The active task queue is the root PROJECT_TRACKER.md. Agent instructions and Bugs Bunny records are intentionally separate and are not part of this documentation consolidation.

## Start here

- [Architecture Reference](ARCHITECTURE_REFERENCE.md) — production structure, platform ownership and cross-domain invariants.
- [Operations and User Guide](OPERATIONS_GUIDE.md) — installation, configuration and Windows operations.
- [Chat Architecture](CHAT_ARCHITECTURE_REFERENCE.md) — request lifecycle, streaming, persistence and attachments.
- [Runtime Reference](RUNTIME_REFERENCE.md) — voice, audio, emotion, vision and tools.
- [UI Reference](UI_REFERENCE.md) — UI structure and performance.
- [Character Intelligence](CHARACTER_INTELLIGENCE_REFERENCE.md)
- [KSE Engineering](KSE_ENGINEERING_REFERENCE.md) · [KSE Operations](KSE_OPERATIONS_REFERENCE.md)
- [Settings and Secrets](SETTINGS_SECRETS_ARCHITECTURE.md)
- [Platform Migration History](PLATFORM_MIGRATION_HISTORY.md)
- [Engineering Verification History](ENGINEERING_VERIFICATION_HISTORY.md)
- [Completed Implementation Summary](PROJECT_TRACKER_COMPLETED_2026-12-16.md)
- [Rust workspace](../rust/README.md)

## Other maintained references

- [Desktop Interaction](DESKTOP.md) · [File Agent](FILE_AGENT.md) · [MCP Agents](MCP_AGENTS.md)
- [Route Manager](ROUTE_MANAGER_GUIDE.md) · [Web Research](WEB_RESEARCH.md)
- [Shared Skills](SHARED_SKILLS.md) · [Version Metadata](VERSION_METADATA.md) · [Provider Compatibility](PROVIDER_COMPATIBILITY_MATRIX.md)

## Historical and evidence rules

The migration and verification references are dated records, not live status. Use the active root tracker and current source for present state. Distinguish source inspection, authored tests, executed tests, platform acceptance and owner waivers.

## Documentation maintenance

1. Update an existing reference before creating a new file for an already-covered topic.
2. Keep one authoritative explanation per contract; link instead of copying.
3. Keep only the history needed to explain a decision, migration or verification result.
4. Never describe a test as passed unless it actually ran.
5. Keep PROJECT_TRACKER.md, AGENT.md, AGENT_FA.md, AGENTS.md and Bugs Bunny files outside documentation consolidation.