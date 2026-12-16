# Kira Architecture

**Current architecture:** [Architecture Reference](docs/ARCHITECTURE_REFERENCE.md)  
**Active task status:** [PROJECT_TRACKER.md](PROJECT_TRACKER.md)  
**Engineering evidence:** [Verification History](docs/ENGINEERING_VERIFICATION_HISTORY.md)

Production desktop flow: React/TypeScript in ui/ → Tauri 2 in ui/src-tauri/ → Rust Host in rust/kira_host/ → Application Runtime in rust/kira_app/ → domain crates.

The versioned UI/Core contract is kira/ui_bridge/ui-bridge-v1.schema.json; generated TypeScript is ui/src/bridge/contracts.ts. Host owns concrete OS and persistence adapters. Application/domain crates own typed use cases, ports and domain state. The UI communicates only through the generated bridge.

Use the linked references for current boundaries. Dated audits and migration records are historical evidence, not live status. A source change or test definition does not by itself prove runtime acceptance.