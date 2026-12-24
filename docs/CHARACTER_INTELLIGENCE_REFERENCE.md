# Kira Intelligence Reference

This reference describes Kira's single product identity and cognitive domains. It does not define a multi-character system.

## 1. Single identity

Kira is the only active product identity. The runtime, Settings, Chat, Memory, Emotion, Voice and tool paths must not expose character selectors, profile activation or character creation.

- Kira's identity and system guidance have one canonical assembly path.
- Legacy Ren/Mika profile definitions must not be re-seeded or activated. Their separate conversation and Memory data must not be deleted during ordinary startup or scope cleanup.
- Existing conversations and records must not be destroyed merely because their former profile is no longer exposed.
- Persona style never overrides system safety, authorization or the user's explicit request.

## 2. Instruction priority and active mode

Active mode is an explicit policy/context selection, not a free-form persona override. Higher-priority system constraints remain authoritative; user intent is followed within those boundaries. Provider changes must not silently alter Kira's identity or policy.

Keep one canonical assembly path for system instructions, active mode, conversation context and tool policy. Avoid duplicated or competing prompt builders.

## 3. Reasoning and decision flow

The Brain separates responsibilities without creating multiple independent agents:

- **Surface:** low-latency response using the current request and relevant context.
- **Deep:** bounded planning or multi-step reasoning when the task warrants it.
- **Reflection:** post-turn review and quality/continuity signals; it must be cancellable and budgeted.
- **Memory:** retrieval and evidence-backed persistence, not a second chat transcript.

Decision logic combines user intent, current context, confidence and safety policy. A model-generated plan is not authorization. Tool execution remains behind the shared Capability Authorizer and Execution Broker.

## 4. Memory and evidence

Memory is distinct from Chat history. Persist only useful information with provenance and Kira scope.

A Memory item should retain:
- Content/fact plus source evidence or origin.
- Confidence and relevant timestamps.
- Lifecycle/retention state and correction history.

Retrieval should be relevance- and scope-bounded. Do not convert uncertain inference into confirmed fact. User corrections supersede conflicting inferred facts. Keep Memory and internal Emotion stores separate.

## 5. Internal Emotion — not visual presentation

Emotion remains an internal cognitive domain. It can inform response continuity and behavior policy, but it is not a rendered character, animation, dance, emote or mood-card system.

- Keep mood, relationship, behavior disposition and conversational energy as distinct internal concepts where required.
- The owning engine validates state transitions and publishes typed internal state.
- UI must not invent missing fields or directly write emotional state.
- No Live2D/VRM rig, 2D/3D model, character-performance loop, visual Emotion controller or floating aura/orb presentation is part of the product.

## 6. Initiative and proactive behavior

Proactive follow-ups should be useful, respectful and bounded:
- Prefer a clear user goal or a concrete unresolved thread.
- Respect quiet periods, cooldowns and opt-out settings.
- Avoid repeating dismissed suggestions.
- Do not invent dates, deadlines or commitments when parsing is uncertain.
- Keep initiative separate from background surveillance or unrestricted task execution.

## 7. Providers, models and routes

Provider metadata, endpoints, model catalogues and routes have one owner: the provider/route registry. Settings must not duplicate them.

- A configured provider is not necessarily enabled; a listed model is not necessarily a valid route.
- Route priority and fallback behavior must be deterministic and observable.
- API keys are entered through the protected Settings flow. They must not be echoed, exported with ordinary settings or placed in logs.
- Chat model routes and Voice engine/provider settings are separate concerns.

See [Provider and Route Manager](ROUTE_MANAGER_GUIDE.md).

## 8. Self-inspection and tools

Kira can inspect its own source checkout through bounded `kira_source_search` and `kira_source_read` tools, and inspect runtime logs through diagnostics tools.

These tools are read-only and restricted to Kira's own source checkout. They cannot write files, access arbitrary user projects, execute shell commands, compile, run tests or start a code agent. If the source checkout or logs are unavailable, Kira must say so rather than claim to have inspected them.

All mutating desktop actions remain behind typed capabilities and the shared authorizer/broker. An explicit Owner Standing Access grant may suppress repeated prompts for ordinary permitted input; the Kill Switch revokes it, and destructive or externally consequential actions still require separate approval.

## 9. Acceptance

- Kira-only identity; no legacy profile selector or activation path.
- Memory evidence, correction, retrieval and retention tests.
- Internal Emotion persistence and restart/restore tests.
- Reflection cancellation, budget and restart behavior.
- Initiative cooldown, opt-out and duplicate-suppression tests.
- Self-inspection path traversal, file-size, line-count, cancellation and read-only boundary tests.
- Provider-switch tests that preserve Kira identity and typed errors.

Source presence alone does not establish runtime acceptance.
