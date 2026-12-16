# Platform Decisions and Ownership

This reference keeps the small set of platform decisions that affect system boundaries. It is not a second as-built architecture, a live task tracker, or a historical UI inventory. For current implementation, use [Architecture Reference](ARCHITECTURE_REFERENCE.md) and inspect source.

## Production ownership

- **Tauri desktop host:** window lifecycle, WebView2, native OS integration and packaging.
- **Rust Host:** composition root, IPC dispatch, concrete OS/storage adapters and event delivery.
- **Application Runtime:** use cases, lifecycle and injected application services.
- **Domain crates:** own domain rules and domain state; they do not create parallel application runtimes or schedulers.
- **React UI:** presentation and feature clients; all Core communication uses the generated, versioned bridge contract.

The canonical UI/Core schema is `kira/ui_bridge/ui-bridge-v1.schema.json`. Generated TypeScript is `ui/src/bridge/contracts.ts`. The schema and source implementation outrank copied contract prose.

## Decision register

The following decisions were recorded in the 2026-12-14 architecture review. Their status is a dated snapshot, not a claim about today's code.

| ID | Decision | Required invariant |
|---|---|---|
| ADR-001 | One data-root resolver | Never silently switch to another data directory when the selected root is unavailable. Surface the active root and require an explicit user choice to change it. |
| ADR-002 | OS credential storage | Provider secrets belong in the OS credential store, not WebView state, settings exports or logs. Migration must distinguish missing, unreadable and provider-rejected credentials. |
| ADR-003 | Typed mood contract | Core owns mood state and publishes a fixed versioned DTO; UI must not infer intensity or guess object shapes. |
| ADR-004 | Chat workspace separation | Split by responsibility only when profiling identifies a real bottleneck; preserve buffered streaming and request/session identity. |
| ADR-005 | Research and KSE scope | KSE is in product scope. Research and KSE must have explicit lifecycle, registration and ownership; neither may introduce a parallel application runtime. |

## Cross-domain rules

1. Composition and lifecycle have one owner. Feature modules receive dependencies through explicit construction; they do not reach into UI globals or construct hidden service graphs.
2. Persistence remains with the domain that owns the data. Chat transcripts, Memory, Emotion and Settings are separate contracts; do not merge them into a generic mutable store.
3. IPC is versioned, validated and transport-independent. Commands, events, cancellation and errors use the canonical schema and typed Rust contracts.
4. Provider execution is bounded and cancellable. Retry only transient/idempotent operations; preserve request identity and terminal-state guarantees.
5. Secrets and privileged OS actions stay behind Rust-owned adapters and explicit authorization. Never pass credential material through WebView or model-visible logs.
6. A feature is not accepted because its design exists. Separate source implementation, automated test execution, Windows-specific validation and owner-machine acceptance.

## Verification notes

The 2026-12-14 review recorded Windows-only validation gaps for data-root security and the recovery supervisor, plus pending credential migration, typed mood IPC and Chat workspace profiling. These are not assumed to remain open or complete. Check the active root `PROJECT_TRACKER.md`, current code and actual test results.

## References

- [Current as-built architecture](ARCHITECTURE_REFERENCE.md)
- [Chat lifecycle and persistence](CHAT_ARCHITECTURE_REFERENCE.md)
- [KSE architecture and safety](KSE_ENGINEERING_REFERENCE.md)
- [Runtime capabilities](RUNTIME_REFERENCE.md)
- [Rust bridge and workspace contracts](../rust/README.md)
- [Operations and owner acceptance](OPERATIONS_GUIDE.md)
