# Kira Architecture

**Current architecture:** [Architecture Reference](docs/ARCHITECTURE_REFERENCE.md)  
**Platform decisions and ownership:** [Platform Architecture Reference](docs/PLATFORM_ARCHITECTURE_REFERENCE.md)  
**Self-maintenance architecture:** [KSE Engineering Reference](docs/KSE_ENGINEERING_REFERENCE.md)  
**Active implementation plan:** [PROJECT_TRACKER.md](PROJECT_TRACKER.md)

Kira's production desktop path is React/TypeScript in `ui/`, hosted by Tauri 2 in `ui/src-tauri/`, composed by the Rust Host in `rust/kira_host/`, and coordinated by the Application Runtime in `rust/kira_app/`. Domain crates own their respective behavior and state.

The versioned UI/Core contract is `kira/ui_bridge/ui-bridge-v1.schema.json`; generated TypeScript is maintained in `ui/src/bridge/contracts.ts`.

Use the linked references for current boundaries and contracts. Dated audits and migration records are historical evidence, not live status. The root tracker is the only source of active task status. A documented target, source change or test definition does not by itself prove runtime acceptance.
