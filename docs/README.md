# Kira Documentation

This directory is the documentation hub. The active project plan remains in the root `PROJECT_TRACKER.md`; agent operating rules remain in `AGENT.md` / `AGENT_FA.md`. Bug tracking remains in the root Bugsbunny files. These operational files are intentionally separate from reference documentation.

## Start here

- [User and Operations Guide](OPERATIONS_GUIDE.md) — installation, launch, settings, dependencies, performance, logging and Windows operations.
- [Architecture Reference](ARCHITECTURE_REFERENCE.md) — as-built architecture, target architecture and platform boundaries.
- [Platform Architecture Reference](PLATFORM_ARCHITECTURE_REFERENCE.md) — system boundaries, ownership, lifecycle and platform decisions.
- [Optimization Evidence Archive](OPTIMIZATION_EVIDENCE_ARCHIVE.md) — dated optimization reviews, baselines, blockers, traces and SLO evidence.
- [Engineering Audit and Regression History](ENGINEERING_AUDIT_HISTORY.md) — dependency audits, regression baselines, QA reports and implementation handoffs.
- [KSE Engineering Reference](KSE_ENGINEERING_REFERENCE.md) — Kira Self-Evolving Engine architecture, contracts, safety and lifecycle.
- [KSE Operations: Acceptance and Planning](KSE_OPERATIONS_ACCEPTANCE.md)
- [KSE Operations: Diagnostics and Maintenance](KSE_OPERATIONS_DIAGNOSTICS.md)
- [KSE Operations: Repair, Release and Security](KSE_OPERATIONS_REPAIR_RELEASE.md)
- [Runtime Reference](RUNTIME_REFERENCE.md) — voice, audio, emotion, vision, tools and system access.
- [Chat Architecture Reference](CHAT_ARCHITECTURE_REFERENCE.md) — chat lifecycle, events, persistence, retrieval, attachments and transfer.
- [Rust workspace overview](../rust/README.md) — Rust crates and bridge documentation.
- [Current architecture entry point](../ARCHITECTURE.md) — short repository-level architecture overview.

## Maintained standalone references

- [Character and Intelligence Reference](CHARACTER_INTELLIGENCE_REFERENCE.md) — character identity, profiles, model/provider configuration, decisions, initiative and evidence memory.

These documents cover distinct subjects and remain separate:

- [API Manager](API_MANAGER.md)
- [Provider and Model Setup](ADD_PROVIDER_AND_MODEL.md)
- [Character Model](CHARACTER.md), [Character Decision Engine](CHARACTER_DECISION_ENGINE.md), [Character Profiles](CHARACTER_PROFILES.md)
- [Brain](BRAIN.md), [Initiative Engine](INITIATIVE_ENGINE.md), [Evidence Memory](MEMORY_EVIDENCE.md)
- [Desktop Interaction](DESKTOP.md), [File Agent](FILE_AGENT.md), [MCP Agents](MCP_AGENTS.md)
- [Route Manager](ROUTE_MANAGER_GUIDE.md), [Web Research](WEB_RESEARCH.md)
- [UI Inventory](UI_INVENTORY.md), [UI Visual Specification](UI_VISUAL_SPEC.md), [UI Performance Protocol](UI_PERFORMANCE_PROTOCOL.md)
- [Shared Skills](SHARED_SKILLS.md), [Version Metadata](VERSION_METADATA.md), [Provider Compatibility](PROVIDER_COMPATIBILITY_MATRIX.md)

## Historical records

Dated audits, acceptance reports, tracker archives, implementation handoffs and migration evidence are historical snapshots. They are not current implementation guarantees. Use the active root tracker for current work and the consolidated references above for maintained technical guidance.

## Documentation rules

1. Update the relevant consolidated reference instead of creating another narrow document for an existing topic.
2. Keep one authoritative explanation per contract; link to it rather than copying it into multiple documents.
3. Keep dated audit evidence as history, clearly labeled with its date and status.
4. Do not claim a feature is implemented without source-code or test evidence.
5. Keep `AGENT.md`, `PROJECT_TRACKER.md` and Bugsbunny files outside documentation consolidation.
6. For meaningful English/Persian content, maintain the paired language sections in the same consolidated reference.
