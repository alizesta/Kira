# Kira Architecture

**Status:** current production architecture  
**Detailed contracts:** [Architecture Reference](docs/ARCHITECTURE_REFERENCE.md)  
**Active work:** [PROJECT_TRACKER.md](PROJECT_TRACKER.md)  
**Verification evidence:** [Engineering Verification History](docs/ENGINEERING_VERIFICATION_HISTORY.md)

## 1. Production architecture

Kira is a Rust-owned modular desktop application with a React/TypeScript presentation layer.

```text
React / TypeScript UI
        │ versioned UI/Core bridge
        ▼
Tauri 2 desktop host
        ▼
Rust Host — production composition root
        ▼
Rust Application Runtime
        ▼
Domain services and typed ports
        ▼
Host-owned platform, storage and provider adapters
```

Production entry points:
- UI workspace: `ui/`
- Tauri desktop package: `ui/src-tauri/`
- Rust workspace: `rust/Cargo.toml`
- Rust composition root: `rust/kira_host/`
- Application Runtime: `rust/kira_app/`

The versioned bridge schema is `kira/ui_bridge/ui-bridge-v1.schema.json`; its generated TypeScript contract is `ui/src/bridge/contracts.ts`. All UI/Core communication uses this contract.

## 2. Ownership and dependency rules

**UI**
Owns presentation, navigation, localization, user interaction, transcript rendering and view-local state. It does not own domain policy, durable application state, provider execution, secrets, privileged OS access or database operations.

**Tauri**
Owns desktop window lifecycle, WebView integration, native application integration and packaging. Commands remain thin transport adapters.

**Rust Host**
Is the single production composition root. It constructs and wires concrete platform, persistence, provider, audio, capture and process adapters; registers IPC; validates transport scope; and delivers application events.

**Application Runtime**
Owns application lifecycle, use cases, orchestration, Settings policy and typed ports. It composes domain services and controls their startup, shutdown and dependency lifecycle.

**Domain crates**
Own their domain behavior, state, invariants and transport-independent contracts. They do not depend on React, Tauri, Win32 APIs or concrete Host adapters.

Dependencies point inward through typed contracts. Concrete infrastructure is injected at the Host composition boundary. Each runtime, scheduler, store, registry and event authority has one owner.

## 3. Rust workspace responsibilities

| Crate / layer | Responsibility |
|---|---|
| `kira-core` | Stable identity, shared typed contracts, policy/version primitives and boundary abstractions |
| `kira-ipc` | Canonical IPC schema, validation, dispatch metadata and safe envelopes |
| `kira-chat` | Provider-neutral context, route/gateway contracts, bounded session queueing, cancellation and tool orchestration |
| `kira-memory-engine` | Kira-scoped Memory state, retrieval and typed Memory operations |
| `kira_emotional_engine` | Internal Emotion state, validation and persistence contract |
| `kira_vision` / `kira_capability` | Vision consent/frame policy and capability authorization/execution contracts |
| `kira_app` | Use cases, Settings, lifecycle coordination and typed ports |
| `kira_providers` | Provider protocol translation, streaming and provider-specific integrations |
| `kira_voice_runtime` / `kira_voice_live_bridge` | Audio/device/DSP runtime and real-time provider transport |
| `kira_desktop` | Desktop backend behind typed capabilities and shared input lease |
| `kira_host` | Production composition, concrete adapters, IPC registration and event delivery |

The enforced dependency map is `scripts/dependency_rules.json`. `RuntimeBuilder` manages application service lifecycle; Host bootstrap wires concrete implementations and registers transport entry points.

## 4. Chat request lifecycle

The canonical request path is:

```text
UI submit
  → typed IPC envelope and scope validation
  → request registration
  → bounded FIFO admission for the owning session
  → provider-neutral context assembly
  → single policy-ordered Provider Gateway
  → optional brokered tool execution
  → persistence and finalization
  → exactly one terminal request event
```

Each request has a unique identity and explicit session/conversation scope. Each session has an independent bounded queue; saturation produces a typed admission result and does not block unrelated sessions. Cancellation applies only to its owning request.

The Chat domain owns context assembly, route policy and gateway contracts. The Gateway coordinates provider execution, capability/modality checks, cooldown, bounded retry, cancellation and alternate-route failover. Provider adapters translate provider-specific protocols; they do not own application authorization or route policy.

Tool calls are requests, not permissions. Validated tool operations pass through the shared Capability Broker, authorization and approval path. Tool results are bounded and treated as untrusted context. Side-effecting operations are never replayed ambiguously.

A request has one terminal transition. Success, failure, timeout and cancellation converge on that transition; late chunks and results cannot revive a finalized request or update another conversation.

## 5. Memory, Emotion and context

Memory and Emotion are separate internal domains, not Chat transcript storage.

- Memory owns Kira-scoped durable facts and retrieval behavior. Existing Memory operations are reused; a second Memory store or parallel memory pipeline is not introduced.
- Emotion owns validated internal state and its persistence contract. It may inform response context and continuity.
- Chat context assembly selects bounded, relevant Memory evidence and the supported internal Emotion projection for the current request.
- Conversation history, Memory and Emotion retain separate ownership and persistence boundaries.

Context construction is provider-neutral and budgeted. Optional context segments have deterministic limits and drop order. Tool descriptions and guidance remain concise because they consume request tokens and latency.

## 6. Providers, Voice and Vision

**Providers:** One Gateway owns route execution policy and runtime coordination. Provider adapters own wire formats and streaming translation. A route must satisfy workload, network policy and actual modality capability. Image payloads are sent only to a route that supports Vision.

**Voice:** The Voice runtime owns audio lifecycle and local audio processing. The Live bridge owns real-time transport mechanics. Audio devices have exclusive ownership; callbacks and real-time threads do not perform blocking network, filesystem or model work. Every session has bounded buffers, explicit status and cancellation.

**Vision:** One-shot Screenshot and continuous Eye are separate consent-governed capabilities. One-shot capture produces an ephemeral frame scoped to the active Conversation. Continuous Eye uses the existing Host Vision controller, Application Voice session, VisionService and FrameGate. It starts only after the required setting, explicit consent, capture availability and a ready supported Live route. It is not a second capture runtime or persistent frame recorder.

Fresh accepted frames and previous screenshots may be reused only within their permitted Conversation scope. Privacy denial invalidates cached frames. The Provider Gateway checks actual Vision capability before transmitting image bytes.

## 7. Desktop capabilities and Computer Use

Desktop observation and input are exposed as typed capabilities. The shared authorization path, approval flow, cancellation and `InputLease` govern mutating input across Chat and Live.

Live may use permitted observation/action tools directly. When a goal requires the bounded Computer Use loop, it delegates the goal to `desktop_task`. The task loop observes the screen, selects a safe and concise sequence, performs one action at a time and verifies the resulting screen before continuing. Ambiguous or consequential actions require clarification or approval rather than guessing.

Standing Access is an explicit Owner grant for ordinary permitted input. The Kill Switch revokes it. Destructive or externally consequential actions retain separate approval requirements.

## 8. Settings, secrets and persistence

Settings and Secrets are Rust-owned domains.

- Application owns schemas, validation, revisions, migration policy, authorization ports and typed operations.
- Host owns filesystem and platform credential-vault adapters.
- One Runtime constructs the Settings owner and injects its repository, vault, authorizer and event sink.
- Consumers receive narrow read-only Settings interfaces.
- Provider endpoint metadata belongs to the route registry; credentials belong to the platform vault.

Published Settings snapshots are immutable. Readers hold locks briefly and do validation or I/O after releasing them. A serialized writer validates and commits changes atomically, publishes the new snapshot and then emits the ordered event. Secrets are request-scoped, redacted and zeroized; they are not returned to the WebView, logged or serialized into ordinary Settings exports.

Host owns durable Chat history and storage adapters. Domain contracts remain independent of SQLite details. Conversation and message identity, ordered updates, bounded reads and recovery behavior must be preserved.

## 9. Diagnostics and self-inspection

Diagnostics use the existing Host console and shared guidance sources. Runtime observations must be bounded, attributable to a request/session and safe to expose.

Self-inspection is read-only and limited to bounded search/read access to Kira's own source checkout and runtime diagnostics. It rejects arbitrary paths, traversal, external symlinks and oversized reads. It does not provide source mutation or general shell execution.

Source presence, a test definition or static inspection is not proof that a feature is registered, reachable or accepted in the packaged application.

## 10. Performance and reliability invariants

These invariants apply to every implementation change:

1. Preserve the single ownership boundaries for Runtime, composition, schedulers, stores, registries and event delivery.
2. Keep UI, audio callbacks and latency-sensitive paths non-blocking. Move I/O and expensive work to existing bounded background execution paths.
3. Keep queues, buffers, caches, retries and concurrency bounded; define cancellation, timeout, backpressure and shutdown behavior.
4. Never hold shared locks across I/O, provider calls, callbacks or other unbounded work.
5. Avoid duplicate context construction, redundant serialization/copying, excessive polling, uncontrolled task spawning and unnecessary model calls.
6. Keep Fast Path and unrelated sessions independent from expensive planning, Memory retrieval or tool execution when those operations are not needed.
7. Reuse existing services and infrastructure. Add a new worker, queue, cache, dependency or abstraction only when architecture requires it and its cost/benefit is demonstrated.
8. Measure performance-sensitive changes against a relevant baseline. Treat a regression in responsiveness, throughput or resource use as a correctness defect.
9. Preserve cancellation and exactly-once terminal behavior through errors, retries, provider failover and shutdown.
10. Functional tests do not replace architectural review, performance evidence or required Windows acceptance.

## 11. Maintained detailed references

- [Detailed architecture and crate ownership](docs/ARCHITECTURE_REFERENCE.md)
- [Chat pipeline and contracts](docs/CHAT_ARCHITECTURE_REFERENCE.md)
- [Runtime, Voice, Vision and Desktop](docs/RUNTIME_REFERENCE.md)
- [UI architecture and performance](docs/UI_REFERENCE.md)
- [Settings and Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md)
- [Kira intelligence and context](docs/CHARACTER_INTELLIGENCE_REFERENCE.md)
- [Rust workspace](rust/README.md)
- [Active task status](PROJECT_TRACKER.md)
- [Owner-run Windows acceptance](LOCAL_TESTER.md)
- [Engineering verification evidence](docs/ENGINEERING_VERIFICATION_HISTORY.md)

Detailed contracts may evolve in their maintained references. This file defines the current system shape, ownership boundaries and cross-cutting invariants; implementation and acceptance status are recorded in the active tracker.
