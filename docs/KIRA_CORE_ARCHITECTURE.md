# Kira Core Architecture

**Branch:** `new-main`  
**Architecture:** Rust-first modular monolith  
**Status:** Current implementation and target ownership are explicitly distinguished below.

## 1. Architecture principles

Kira is a modular companion application, not a collection of independently deployed services. Its architecture should keep the runtime cohesive while making domain modules independently understandable, replaceable and extensible.

- Rust is the destination for the authoritative core runtime and deterministic, stateful domain engines.
- Python remains an application and integration layer where its ecosystem is useful.
- Each domain owns its rules, state and persistence contract.
- Modules communicate through explicit contracts; notifications are not substitutes for request/response APIs.
- Optional providers and capabilities must not be required for the core application to start.
- A module must not reach into another module's private state or storage.
- The system should remain a single deployable application unless a measured operational need justifies process separation.

## 2. Architecture overview

Kira is organized into seven cooperating areas:

1. Core Kernel
2. Runtime and Orchestration
3. Internal Modules
4. Intelligence and Decision Services
5. External Integration
6. Persistence and State Infrastructure
7. Interface and Platform Adapters

The target dependency direction is:

```text
                 Interface / Platform Adapters
                    Python UI and OS boundary
                               |
                    Application composition
                               |
             Runtime and Orchestration (Rust target)
                               |
                         Core Kernel
                               |
          +--------------------+--------------------+
          |                    |                    |
    Internal Modules    Intelligence Services   Integration
          |                    |                    |
          +------------- Domain Contracts ---------+
                               |
                 Persistence and State Infrastructure
```

This is a logical architecture, not a claim that every box is already implemented in Rust.

## 3. Core Kernel

### Current implementation

The Rust workspace contains three crates:

- `rust/kira-core` — shared, domain-neutral primitives: validated `CharacterId`, core errors, timestamp validation, policy versioning, cross-domain contracts, telemetry, and optional SQLite primitives.
- `rust/emotional_engine` — the Rust-owned emotion and self-awareness domain.
- `rust/memory_engine` — the Rust-owned long-term memory domain.

The current `kira-core` crate is a shared foundation. It is not yet a complete application Kernel: it does not currently own the full application lifecycle, module registry, dependency graph, scheduler or application orchestrator.

The Python application composition root is `kira/ui/bootstrap.py`. Application feature registrations and dependencies are declared in `kira/app/feature_modules.py`, using the existing DependencyContainer, ModuleManager and EventBus infrastructure.

### Target responsibility

The Rust Core Kernel should progressively become the owner of:

- Application identity and runtime-scoped identifiers.
- Core lifecycle and controlled startup/shutdown.
- Stable module and capability contracts.
- Configuration values required by the runtime.
- Shared errors, time, identity and cross-domain types.
- Core telemetry interfaces that do not influence application decisions.

The Kernel must remain domain-neutral. Emotion, Memory, Chat, Voice and Vision policies do not belong inside it.

## 4. Runtime and Orchestration

### Current implementation

Application startup, dependency composition, feature registration and most application-level orchestration are Python-owned. The production Qt composition root is `kira/ui/bootstrap.py`; feature factories and dependency declarations are in `kira/app/feature_modules.py`.

The Python EventBus is a notification mechanism. Direct operations that need a result use explicit service contracts. The existing ModuleManager manages application feature modules; it is not the future Rust runtime.

### Target responsibility

The Rust runtime is the intended owner of shared execution mechanics:

- Runtime lifecycle and shutdown coordination.
- Bounded task execution, cancellation and timeout propagation.
- Scheduling of internal background work.
- Runtime-level event delivery and backpressure.
- Coordination of module activation and deactivation.
- Request orchestration across domain contracts.

Domain policy remains in its owning module. The runtime coordinates work; it does not decide how Emotion, Memory or Personality should behave.

Migration should preserve the existing Python application contracts until their Rust replacements are available and integrated.

## 5. Internal Modules

Internal modules own Kira's product capabilities. They are logical domains, not necessarily separate processes or independent Cargo crates.

| Module | Current owner and boundary | Intended responsibility |
|---|---|---|
| Chat | Python: `kira/chat`, `kira/domain`, `kira/app` | Conversation requests, response lifecycle, chat history integration and session-facing contracts |
| Memory | Rust: `rust/memory_engine`; Python service adapter | Long-term facts, evidence, retrieval, indexing, summaries, retention and per-character storage |
| Emotion and Self-Awareness | Rust: `rust/emotional_engine`; Python adapter | Character-scoped emotional state, relationships, self-model, emotional memories, learning and projections |
| Personality and Character Profiles | Python character/profile services and data | Character identity, profile configuration, behavioral style and presentation preferences |
| Voice | Python voice application and audio adapters | Microphone, speech recognition, playback, TTS and voice-provider lifecycle |
| Vision | Python vision/perception services and platform adapters | Capture policy, desktop/image input, OCR and vision-provider integration |
| Agents and Tools | Python Agent, Tool and Skills systems | Task execution, tool selection, permissions, Skills and external actions |
| Learning | Currently distributed across domain-owned implementations | Evidence-backed updates owned by the relevant domain; no unrestricted self-modification |

Emotion's internal emotional-memory records are distinct from the long-term Memory engine. The two domains exchange versioned cross-domain contracts rather than sharing private storage.

## 6. Intelligence and Decision Services

### Current implementation

LLM routing, provider calls, prompt construction, response composition and most application-level decision flows are Python-owned. Chat, Initiative, Brain and Reflection services are registered through the existing application composition system.

### Target responsibility

Keep model intelligence separate from the Core Kernel:

- Context assembly gathers approved inputs from Chat, Memory, Emotion and Character services.
- Inference gateways expose provider-neutral model request contracts.
- Policy services enforce application and tool-use constraints.
- Response composition combines model output with domain-owned context and character behavior.
- Orchestration coordinates the stages without taking ownership of their domain rules.

Gemini, OpenAI, local models and other inference backends are providers. No model vendor is part of Kira's Core identity.

## 7. External Integration

### Current implementation

External model providers, TTS/STT engines, OCR, search, tools and platform integrations are connected through Python services and adapters. Their activation and configuration remain application-owned.

### Target responsibility

External integrations should implement narrow, versioned capability contracts. Each integration declares its supported operations, configuration requirements, streaming behavior and failure semantics.

Provider selection, credentials, network access and provider-specific SDK behavior remain outside the Core Kernel. A provider failure should be isolated to the capability that depends on it whenever possible.

## 8. Persistence and State Infrastructure

State ownership is divided by domain:

| State | Authoritative owner |
|---|---|
| Emotion, relationship, self-model and emotional learning state | Rust Emotion engine, scoped by `CharacterId` |
| Long-term facts, evidence, summaries, vectors and memory lifecycle | Rust Memory engine, scoped by character |
| Durable chat conversations and message history | Python Chat persistence/repository boundary |
| Character profiles and application preferences | Python character/profile and settings services |
| UI, worker and active presentation state | Python UI/application adapters |
| Shared identity, contract versions and common persistence primitives | Rust `kira-core` |

Rust Memory receives bounded chat-history batches from the Python application; it does not own or directly open the Chat database. Provider and embedding calls remain outside the Rust Memory engine. Rust Emotion and Rust Memory share common primitives through `kira-core`, but retain separate domain stores and policies.

No module may directly mutate another domain's database or private state. Cross-domain updates use explicit contracts and preserve character scope.

## 9. Interface and Platform Adapters

Python remains the owner of the Windows desktop application and presentation boundary:

- PySide6 UI, windows, widgets and character/avatar rendering.
- Windows device, audio and desktop-capture integration.
- UI worker and signal adaptation.
- Python ecosystem integrations and provider SDKs.
- Application-facing adapters for Rust engines.

The UI must call application contracts rather than reaching into Rust domain internals. Rust must not depend on Qt, widgets or Windows presentation code.

## 10. Rust and Python Boundary

Rust owns shared runtime primitives as they migrate, plus the deterministic Emotion and long-term Memory engines already present in the workspace.

Python owns the current desktop composition, UI, platform integration, LLM/provider calls, audio/TTS, vision capture, Chat persistence and application adapters.

The boundary uses narrow typed APIs, validated identifiers, explicit timestamps and versioned cross-domain DTOs. PyO3 is an implementation bridge, not the architecture itself. High-frequency calls should avoid unnecessary serialization and repeated crossings between languages.

## 11. Dependency and ownership rules

- The Core Kernel must not depend on feature-domain implementations.
- Domain modules depend on public contracts, not another domain's private implementation.
- Providers and plugins depend on capability contracts, not on Core internals.
- UI and platform adapters depend on application-facing contracts.
- Chat history remains distinct from long-term Memory.
- Emotion-owned emotional memories remain distinct from long-term Memory.
- Event buses carry notifications; explicit APIs carry request/response operations.
- A feature may be optional without making its owning domain's state ambiguous.
- There must be one authoritative owner for each piece of durable state.

## 12. Target architecture decision

Kira's target is a Rust-first modular monolith. The existing Python application is not to be rewritten wholesale. Rust Core development should extend the current shared foundation and gradually assume runtime responsibilities while preserving established application and domain contracts.

The first Rust Core milestone is not to move every feature into Rust. It is to establish a domain-neutral Kernel and runtime boundary that can host the existing Rust Emotion and Memory engines and progressively connect the Python-owned application modules without coupling the Kernel to their implementations.
