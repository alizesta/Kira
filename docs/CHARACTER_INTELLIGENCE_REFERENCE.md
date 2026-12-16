# Character and Intelligence Reference

This bilingual reference combines character identity, provider configuration, Brain, Memory, initiative and decision behavior. It describes domain boundaries; current task status belongs to the root tracker.

## 1. Character identity and profiles

Kira, Ren and Mika are distinct character profiles sharing application infrastructure. They must not share mutable conversation, Memory, Emotion, session or voice-profile state.

- The character profile registry owns active-character identity.
- Settings may expose a read model/projection; it must not become a second identity writer.
- Every Chat, Memory, Emotion, Brain, Voice, Research and tool request carries and validates character scope.
- Switching character cancels or isolates in-flight character-scoped work; late results must not appear in the newly selected character's view.
- Persona content defines style and identity, but cannot override system safety, authorization or the user's explicit request.

## 2. Instruction priority and active mode

Active mode is an explicit policy/context selection, not a free-form persona override. Higher-priority system/developer constraints remain authoritative; user intent is followed within those boundaries. Character style should remain stable across providers and should not be re-injected as contradictory instructions on every layer.

Keep one canonical assembly path for system instructions, active mode, character profile, conversation context and tool policy. Avoid duplicated or competing prompt builders.

## 3. Brain and decision flow

The Brain separates responsibilities rather than creating multiple independent agents:

- **Surface:** low-latency response using the current request and relevant context.
- **Deep:** bounded planning or multi-step reasoning when the task warrants it.
- **Reflection:** post-turn review and quality/continuity signals; it must be cancellable and budgeted.
- **Memory:** retrieval and evidence-backed persistence, not a second chat transcript.

Decision logic combines user intent, character profile, current context, confidence and safety policy. A model-generated plan is not authorization. Tool execution remains behind the shared Capability Broker.

## 4. Memory and evidence

Memory is distinct from Chat history. Persist only useful, scoped information with provenance.

A memory item should retain:
- Character and subject scope.
- Content/fact plus source evidence or origin.
- Confidence and relevant timestamps.
- Lifecycle/retention state and correction history.

Retrieval should be relevance- and scope-bounded. Do not convert an uncertain inference into a confirmed fact. User corrections supersede conflicting inferred facts. Keep Memory and Emotion stores separate and preserve cross-character isolation.

## 5. Initiative and proactive behavior

Proactive follow-ups should be useful, respectful and bounded:
- Prefer a clear user goal or a concrete unresolved thread.
- Respect quiet periods, cooldowns and opt-out settings.
- Avoid repeating dismissed suggestions.
- Do not invent dates, deadlines or commitments when parsing is uncertain.
- Keep initiative separate from background surveillance or unrestricted task execution.

## 6. Providers, models and routes

Provider metadata, endpoints, model catalogs and routes have one owner: the provider/route registry. Settings must not duplicate them.

- Adding a provider requires a supported driver/compatibility contract, endpoint validation and a secure credential target.
- Adding a model to an existing provider should not create a second provider entry.
- A configured provider is not necessarily enabled; a listed model is not necessarily a valid route.
- Route priority and fallback behavior must be deterministic and observable.
- API keys are entered through the protected Settings flow. They must not be echoed, exported with ordinary settings or placed in logs.
- Chat model routes and Voice engine/provider settings are separate concerns.

See [Route Manager](ROUTE_MANAGER_GUIDE.md) and [Provider Compatibility](PROVIDER_COMPATIBILITY_MATRIX.md).

## 7. Character consistency and language

Character voice, wording, emotional continuity and visual theme are profile-driven. UI language, recognition language, synthesis language and response language are independent settings. Persian output must preserve names, technical terms, numbers and the user's requested register.

Do not flatten all characters into one generic assistant personality. Do not let a provider switch silently change the character's identity or voice.

## 8. Acceptance

- Interleaved Kira/Ren/Mika tests for Chat, Memory, Emotion, Settings, Brain, Voice and sessions.
- Provider-switch tests that preserve character identity and typed errors.
- Memory evidence, correction, retrieval and retention tests.
- Reflection cancellation, budget and restart behavior.
- Initiative cooldown, opt-out and duplicate-suppression tests.
- UI tests proving that profile projections do not write canonical identity or duplicate settings.

Source presence alone does not establish parity or runtime acceptance.

## 9. خلاصهٔ فارسی

Kira، Ren و Mika پروفایل‌های مستقل‌اند و فقط زیرساخت مشترک دارند. هویت Character در Profile Registry مالک دارد؛ Settings فقط Projection می‌دهد. Chat، Memory، Emotion، Brain، Voice و Session باید Scope شخصیت را اعتبارسنجی کنند. Brain از پاسخ سریع، برنامه‌ریزی عمیق، Reflection و Memory تشکیل می‌شود، اما این‌ها Runtime یا Agent موازی نیستند. حافظه باید منبع، اطمینان، زمان و Scope داشته باشد و از تاریخچهٔ Chat جدا بماند. Initiative باید محدود، محترمانه و قابل خاموش‌کردن باشد. Provider و Route یک مالک دارند؛ کلید API از مسیر محافظت‌شده مدیریت می‌شود و تنظیمات Voice با Route مدل Chat یکی نیست.