# Character and Intelligence Reference

> Consolidated reference for character identity, profiles, active modes, provider/model configuration, decision-making, multi-stage reasoning, initiative and evidence memory. Source sections are retained for traceability.


---

# Source: `docs/ACTIVE_MODE.md`

# Instruction Priority and Active Mode

## Root cause identified in the code

1. **The system prompt was entirely persona-oriented.** Seven `CORE_*` blocks (about 7,400 characters) described identity, appearance, affection, profanity and banter, user defense, and emotions. The only explicit instruction about being useful was one bullet in `CORE_IDENTITY`. There was no priority rule stating that the user's request outranks the character voice. The docstring in `personality.py` also treated identity as the highest layer.
2. **Conflicting instructions:** `CORE_LANGUAGE` asked for short, cheerful replies with no lists, while `format_hint` in `emotion/director.py` asked for usually 2–5 sentences and for the emotion Kira actually feels, not merely the topic. Those instructions are unsuitable for multi-step game guidance or troubleshooting.
3. **Voice-style memory:** `persona_memory.build_block` fed Kira's recent replies back into the prompt with an instruction to imitate their rhythm, slang, and length. Previous jokes could therefore become the pattern for the next reply, creating a self-reinforcing loop.
4. **There was no Active Mode.** Game Mode only supplied performance notes for the local model (Context and Keep-alive); it did not change response behavior. The shared chat path did not distinguish casual conversation from a practical request.
5. The default temperature of 0.7 contributed only slightly; it was not the primary cause.

Because these four issues were in shared prompt and routing layers, they could appear with any model.

## Change (minimal intervention; persona text remains intact)

- `kira/modes.py` (new): detects each message using Persian and English patterns: **chat** (full character voice), **task** (help, errors, questions, or requested work; game-related requests are also recognized), and **strict** (instructions such as “no jokes, just answer”; remains active for subsequent messages). When classification between chat and task is uncertain, task is selected.
- `personality.build_system_prompt(..., mode=)`: places an **INSTRUCTION PRIORITY** block at the beginning of the prompt (1. the request, 2. correctness and safety, 3. personality as *how* to communicate, not *whether* to do the task). An **ACTIVE MODE** block is placed at the end, after `format_hint`, explicitly overriding it while retaining the emotion tag on the first line. `mode=None` produces the previous prompt unchanged.
- `persona_memory.build_block(voice_samples=)`: recent Kira voice samples are omitted in task and strict modes.
- `main.start_worker`: detects the mode and caps temperature at 0.4 in task and strict modes. The status bar displays the current mode.
- The Assistant tab has a **Detect message mode** setting; disabling it restores the previous behavior.


---

# Source: `docs/ADD_PROVIDER_AND_MODEL.md`

# Add a Provider and Model

## Add a model to an existing provider

For example, to add another model to Groq:

Route tab → **Add Route** → select the provider → enter the exact Model ID (for example, `openai/gpt-oss-20b`) → confirm.

The existing provider API key is reused. If the same model is already registered for that provider, Kira reports an error.

## Add a new provider

Any service compatible with OpenAI Chat Completions can be added:

Route tab → **Add New Provider** at the bottom of the page, then enter:

- **Name:** any label; it appears in the route indicator.
- **Base URL through `/v1`:** examples: `https://api.together.xyz/v1`, `https://api.deepinfra.com/v1/openai`, or `http://localhost:1234/v1` for LM Studio.
- **API Key:** required for a cloud service. Leave it empty for a local server and enable **Local server**.
- **First Model ID:** optional; models can be added later.

Select **Test Provider Connection**. Kira sends requests to `Base URL/models` and `Base URL/chat/completions`.

To remove a provider, use **Delete Provider**; its routes are removed as well. Built-in providers are disabled rather than deleted.

## Cloudflare

An **Account ID** is required in addition to the API token. A model ID may look like `@cf/meta/llama-3.1-8b-instruct`.

## Ollama

1. Run `ollama pull qwen3.5:4b` (or use `download_model.bat`).
2. Open the Route tab and select **Discover Ollama Models** to create a route for every installed model. Newly discovered routes are disabled.
3. Enable and order the routes you want. The Ollama address and default Context/Keep-alive settings are in the Assistant tab.

**Gaming note:** each enabled local model may use RAM or VRAM. Keep only the model you need enabled and use a short Keep-alive period.

## Add or replace an API key

Enter the new key in the API Key field and leave the field (Enter or Tab). The key is encrypted and saved automatically.


---

# Source: `docs/API_MANAGER.md`

# API Manager (Route Page)

Open it from the ☰ menu → **Route**. The top of the page has three sections: **Add API**, **Registered APIs**, and **API Details**. The existing Routes (models and execution priority) and local Ollama configuration remain below them.

## Add API

Enter an API key and select **Add**. Kira then:

1. Checks the key's format without a network request.
2. Sends one request to the service's official model-list endpoint. This request both validates the key and retrieves the model list; Kira does not send a duplicate validation request.
3. Registers the API only if exactly one service accepts the key. Otherwise, nothing is registered and the reason is shown: `Invalid`, `Ambiguous` (more than one service), or `Unknown` (no service accepted it).

A key is never sent to services it cannot belong to:

- `gsk_` → Groq only
- `AIza` → Google AI Studio only
- `sk-apx` → APInex only
- An unrecognized prefix → Mistral and Cloudflare only (their keys have no identifying prefix)

**Cloudflare:** If the token can read Accounts, Kira discovers the Account ID automatically. Otherwise, Kira asks for it and the Account ID field must be filled in. Account API Tokens always require an Account ID.

After registration, the service's default model is enabled if it is present in the returned catalog. For APInex, a listed free model is selected first when available. Other models appear in **API Details** and can be enabled with their checkboxes.

## Registered APIs

Columns include Provider (with the last four key characters), API Status, available models, active models, last validation, priority, and enabled state.

Actions include:

- **View Details**
- **Refresh / Rediscover Models**
- **Edit** — a replacement key is validated first; an invalid key does not replace the existing one.
- **Enable / Disable**
- **Delete**
- **Up / Down** — changes the priority of the API.

Groq, Mistral, and Cloudflare entries built into the application cannot be deleted. **Delete** clears their key and disables their routes. Added custom APIs and their routes can be removed.

A second key for the same service is registered as an additional API (for example, “Groq (2)”). The same model on multiple keys is displayed as one model in details (“also on another API”), but its routes remain separate for failover.

Up/Down changes only the order of registered APIs. It does not change the model order inside an API or the position of Ollama.

## API Details

For each model, Kira displays availability (✓ available / ✕ no longer available / Unknown), Context Window, Max Output, and Text/Vision/Tool Calling capabilities.

**If the provider does not report a value, it is shown as `Unknown` or `Not Available`; Kira does not invent numbers.** Token Usage and Remaining Quota are not available from the keys for any of the four services and are shown as `Not Available`. Rate limits are shown only when the service returns `x-ratelimit-*` headers during the latest check.

## Migration from the previous version

Keys, routes, priorities, selected models, and cooldowns remain in their existing locations; nothing needs to be entered again. Old APIs appear as **not yet validated**. Startup does not make network requests; use Refresh to validate them.

API status is stored in `api_registry` inside `settings.json`, outside the application folder, and does not contain keys. API keys continue to be encrypted with DPAPI.


---

# Source: `docs/BRAIN.md`

# Multi-stage Brain (Surface / Deep / Reflection / Memory)

Code: `kira/brain.py`. Kira has one voice (character + Active Mode + memory). This module decides only how much processing each message needs.

## Roles

- **surface:** the existing ordinary request path for casual chat and simple questions. It creates no extra request and leaves the prompt unchanged.
- **deep:** the same user request, selected for demanding messages such as multi-step plans, unfinished tasks, analysis, long messages, code, or an attachment in a task context. It can use a separate route and adds one short sentence to the prompt. Nothing is added for a local model with `num_ctx ≤ 4096` (for example, Qwen 3.5 4B).
- **reflection:** runs after the reply. Free rules detect claims of completed work without a successful tool, concealed tool errors, and incorrect names. The result is only a note for the next turn: the displayed reply is never rewritten and no new user request is sent, so no loop is created. An optional `model` mode is available.
- **memory:** writes facts in the background (off by default). Every fact must be a user quotation and is verified in code.

## Settings (`settings.json`)

| Key | Default | Meaning |
|---|---|---|
| `brain_mode` | `auto` | `surface_only` never selects Deep; `off` disables the module |
| `brain_reflection` | `rules` | `model` adds one background call after a Deep turn; `off` disables reflection |
| `brain_memory_writer` | `off` | `idle` enables the background memory writer |
| `role_routes` | all `auto` | Preferred route ID for each role |
| `role_provider_allowlist` | `surface=[ollama]`, `deep=[google]`, `reflection=[google]`, `memory=[ollama]` | Hard provider boundary; failover cannot cross a role boundary |
| `role_route_models` | `surface=[kira-qwen3.5-9b-abliterated:q4_k_m]` | Exact model allowed on the local route |

## Local/cloud routing

- Surface uses Ollama only; Deep uses Google Gemini only. Manual Route selection and failover cannot bypass these boundaries.
- Explicit requests for “uncensored/unfiltered” output, adult content, several recognized sensitive topics, and equivalent English phrases prioritize the local route. The `/local` prefix forces a message to the local route even when its text also asks for “deep analysis”.
- Image input uses the Google vision route because the installed GGUF model is text-only.
- If Gemini is unavailable, a Deep request stops with an explicit error. It is not sent to Ollama or another provider.

## Safety

- The decision is deterministic code and does not call a model.
- Background calls use a second Router with a separate lock, so they do not block the user's next message. They have time/hour limits and backoff.
- Text sent to a background model passes through `redact_secrets`; API keys never enter its prompt.
- A hint is one-time, short (220 characters), sanitized, and expires after one hour or two turns.
- State is stored in `kira_brain_state.json`, not in a provider. Provider changes do not erase it.
- Any error falls back to the previous path. **Clear chat** also removes the hint.
- `brain.budget_check` is a hook for T4 cost limits.

## Telemetry

`logs/brain_telemetry.jsonl` contains metadata only (stage, reasons, rule name), not message text.

## Decision-quality update (Task 05)

- Explicit analysis and coding requests select **Deep**, even during casual chat or when a direct answer style is active. CHAT/STRICT response style no longer disables processing depth.
- A long message alone remains **surface** during casual chat, avoiding unnecessary deep processing for storytelling or open conversation.
- Persian classification normalizes half-spaces and common Arabic/Persian letter variants before checking, using the same normalizer as Mode.
- If route inspection fails or is inconclusive, Context capacity is treated as limited and the extra Deep instruction is not injected into an unknown model.
- Reflection notes are identified as untrusted, low-priority data. Instructions inside a note cannot override the current request or higher-level policies.
- Failure of one tool is not hidden by another tool succeeding in the same turn. If the first note is a duplicate, Reflection can still record a new issue.


---

# Source: `docs/CHARACTER.md`

# Kira Character, Emotions, and Memory

## Character consistency across Providers

- The character text in `kira/personality.py` defines a tone contract: warm and teasing by default. Both excessive formality and excessive rudeness are incorrect. Profanity is rare and situational, never directed at the user, and is not used when the user is upset or the app is in Task/Strict mode.
- Three fixed voice examples are included to help Gemini, DeepSeek, Grok, and other models converge on the same style.
- A reply whose tone has drifted (rude, overly formal, or generic-assistant-like) is never used as a Kira voice sample, preventing a later model from imitating it.
- `CORE_HONESTY` requires Kira not to invent what she does not know. When uncertain, she asks a precise question or says “I don't know” in character.

### Evaluation with real models (on Windows)

```text
python -m kira.style_probe
python -m kira.style_probe <route_id>
```

Each active Route is tested independently, without failover, using six fixed messages. The report contains OK / too_rude / too_polite / stiff. These scores are heuristic flags that mean “review this reply”, not objective measurements.

## Emotions

- Kira's mood is stored in `kira_mood.json` and decays with a 15-minute half-life (after six hours away, a “missed you” reminder may appear).
- The user's state (tired, upset, encouraging, joking, apologizing, saying goodbye, jealous, etc.) is detected locally by rules and a response hint is added to the prompt. No extra model call is made.
- The avatar gives a short reaction immediately after a new user message.

## Memory and relationship

- Memories and moments (event: 45 days, promise: 30 days, shared joke: 120 days), preferences, habits, and manual notes.
- Old conversations are summarized automatically using local extraction, not model-written summaries.
- Kira knows only what is present in the memory records.
- Use Settings > General > **Kira's memory about you** to view, edit, delete, add notes, or forget everything.
- Clearing a conversation also clears its summaries.

## Limitations

- The GUI (memory controls/dialog and avatar reactions) was not run in the original development environment because PySide6 was not installed.
- Tone consistency cannot be proven without running real models; the delivered contract and evaluation tool alone are not proof.
- The complete prompt is about 10,000 characters and may be heavy for Ollama with a small Context window.
- User-state detection and memory extraction are rule-based and may be wrong.

## Persian writing quality

Before sending Persian text, Kira should review it: correct spelling and missing letters, use Persian Yeh and Kaf, apply half-spaces correctly in prefixes such as `می‌/` and `نمی‌` and in suffixes, and keep punctuation tidy. Conversational tone is retained; conversational writing is not permission to misspell words. Application names, code, links, and user quotations must not be changed arbitrarily.

## Companion profiles (Characters)

- Three built-in profiles currently exist: Kira (default), Ren, and Mika.
- Select a character from the Characters section; the choice is saved in user settings.
- Each character has an independent identity and tone. Routes, models, tools, permissions, and safety rules are shared.
- Initial SVG artwork is stored in `assets/characters/` and is independent from application executables.
- Kira remains the default and cannot be deleted. Ren and Mika can be edited or deleted; custom profiles can be created from the same section.

## Character artwork (portrait and main chat avatar)

- Each character has two images: `image` (the portrait in the Characters tab) and `avatar` (the full-body image for the main chat and floating companion).
- Switching the active character changes the main-page character and floating window. Kira retains her animated PNG; Ren and Mika use the same body physics with lower intensity.
- A character without a full-body image (for example, a custom character) displays Kira's animated avatar.
- Files: `assets/characters/ren_portrait.jpg`, `ren_full.jpg`, `mika_portrait.jpg`, and `mika_full.jpg`.
- Limitation: blinking and mouth movement (lip sync) work only for Kira because those measurements were calibrated for her face.


---

# Source: `docs/CHARACTER_DECISION_ENGINE.md`

# Kira Character and Decision Engine

This subsystem separates character behavior from the language model and Provider. The model writes the final text; the behavioral style for each turn is selected in code.

## Layers

- **Personality Core:** stable traits are defined in `kira/character/traits.py`. Traits such as playfulness, warmth, curiosity, confidence, empathy, and care form Kira's identity baseline.
- **Emotion / Energy:** emotional state and energy come from `kira/emotion/runtime.py` and the backward-compatible facade in `kira/mood.py`.
- **Mixed emotions:** emotional components are retained together. Composite labels such as `tsundere` describe a combination and do not erase the underlying emotions. Opposing pairs are removed only when they are genuinely incompatible in meaning.
- **Relationship:** trust, intimacy, familiarity, comfort, and tension are stored in bounded form. Tension decreases slowly over time; trust and intimacy do not disappear merely because time passes.
- **Memory:** conversation memory and preferences are in `kira/persona_memory.py`. Emotional memory keeps important events, strengthens repeated memories, and retrieves relevant memories based on the current message. UI polling for memory retrieval does not mutate counters.
- **Behavior & Decision:** `DecisionEngine` combines emotion, energy, relationship, memory, and stable traits to select the dominant behavior. The result is added to the system prompt for every Provider.
- **Bounded personality learning:** Kira recognizes only explicit feedback about her own style. One message cannot change personality; at least two separate feedback signals are required. Each trait can move at most 0.12 from its baseline. Accuracy corrections may increase caution; ordinary agreement or disagreement about a topic is not treated as personality feedback.
- **Initiative Engine:** proactive check-ins require explicit user opt-in. Only recent event/promise memories (up to 10 days old) are candidates; at least 45 minutes must have passed since the last message and at least 4 hours between check-ins. Local quiet hours from 22:00 to 09:00 are enforced. The app must be visible and not in a conversation, listening, or generating a reply. Check-ins are silent and do not insert synthetic user messages into history.
- **UI status:** a small emoji indicator in the chat toolbar shows emotion, behavior, and energy. Copy/edit/read operation text is removed from messages; only icons remain.

## Safety and consistency rules

1. Momentary emotion does not overwrite stable personality traits.
2. Sensitive topics override joking and flirtation.
3. Task/strict mode prioritizes a useful answer.
4. Low energy makes behavior calmer.
5. The model must not expose internal labels or invent a memory that is absent from context.
6. Trait changes are gradual, bounded, and based on direct feedback.
7. Proactive check-ins are off by default and work only after user opt-in.
8. This phase does not change avatar appearance or design.

## Current limitations

Behavioral decisions and relevant-memory selection are deterministic code, but final text generation still depends on the language model; prompt compliance is not absolutely guaranteed. Personality learning is bounded and rule-based, not model training or free-form inference from every conversation. Emotional-memory retrieval uses token overlap, recency, and importance; this layer does not yet have its own embedding/semantic search. Simulated scenario tests measure logical consistency, not human behavior or genuine emotion.


---

# Source: `docs/CHARACTER_PROFILES.md`

# Character Profiles and Application Identity

The desktop application is a character-capable AI client. Its product identity is configured independently in `kira/config.py`:

- `APP_NAME`: product, window, and tray name.
- `PROJECT_URL` and `RELEASES_URL`: official source and update destination.
- `VERSION`: displayed application version.

The active character is selected by profile ID. Kira is the built-in starter profile, not the application's identity, a Provider, or a model. Character data lives in `kira/characters/kira.py`; the generic profile registry lives in `kira/characters/registry.py`.

## UI sections

- **Chat:** current conversation and selected character.
- **Characters:** select, create, edit, and remove profiles. The built-in Kira profile cannot be deleted.
- **Voice:** shared speech input/output settings. The selected character's wake phrase follows its profile name; Kira retains legacy wake aliases. TTS voice/rate/pitch are application-wide settings, not independent per-character settings.
- **Personality:** baseline behavioral traits for the active profile.
- **Preferences:** language, appearance, desktop companion, and general behavior.
- **Route:** providers, models, priorities, failover, and local Ollama tuning.
- **Help:** current app version, release page, repository, and about information.

## Data ownership

Profile files live under the external application data directory in `characters/profiles.json`. Character-specific emotional state, relationship state, learned trait adjustments, and voice-style samples live under `characters/<profile-id>/`. Kira retains its existing legacy mood and voice-memory files so upgrades do not discard stored state.

User facts, dated events, conversation summaries, and the evidence index remain shared application memory. This allows each character to use the same user-provided facts without copying or conflating their individual speaking styles. Chat history is currently shared as well.

Desktop companion artwork and TTS voice selection remain shared UI settings; per-character avatar and voice selection are not yet implemented. The Provider/Router layer does not depend on the selected character. A profile supplies identity, description, notes, and baseline traits to the shared prompt and decision engines; it does not choose the model or Provider.

Every character receives the same shared capability contract: the same routed model, tool registry and permissions, planner, task modes, memory/context access, safety rules, reasoning quality bar, and result-verification requirements. A profile may change only conversational expression (tone, temperament, humor, warmth, assertiveness, emotional style, and relationship style). It cannot add or remove tools, change the model, bypass confirmations, or lower task quality. This is enforced by one shared ToolAgent and HybridRouter instance in the application, not only by prompt wording.

## Add another profile

Use **Characters → New character**. Enter a name, description, and character-specific notes, then use **Personality** to set baseline traits. The new profile's emotional state and voice-style samples are stored separately from Kira's.


---

# Source: `docs/INITIATIVE_ENGINE.md`

# Initiative Engine — Respectful Proactive Follow-ups

This capability allows Kira, Ren, and Mika to follow up at an appropriate time on an important topic the user previously mentioned. It is a memory-based reminder, not a claim of human awareness or emotion.

## Behavior and defaults

- **Off by default:** the user must enable **Proactive follow-up from important memories** separately for each character on the Characters page.
- **No model or Provider call:** a follow-up is built locally from a short template and a real memory quotation. It does not call an AI model or perform web search.
- **Relevant memories only:** only `event` and `promise` Moment records are candidates. Facts, jokes, summaries, empty data, and records with invalid timestamps are excluded.
- **Recency and due dates:** a memory must be no more than 10 days old. Follow-ups for “today/tonight” are deferred until the end of that day; “tomorrow/day after tomorrow” until the end of the due day; “next week” and numeric/weekday phrases in Persian or English (such as “in three days”, “in two weeks”, “next Thursday”, or “next Friday”) are deferred until the end of the due day. Short durations such as “in two hours” are also calculated with a one-hour safety margin. Day boundaries use the system's local calendar, not a fixed 24-hour duration.
- **Distant due dates:** if a due date lies beyond the 10-day recency window, the memory expires before the due date and no proactive follow-up is sent. The system must not message the user about an event that has not happened yet.
- **Spacing and limits:** at least 45 minutes must have passed since the latest user message in any character conversation; at least 4 hours must have passed since the previous proactive follow-up; and each character is limited to two follow-ups per local day.
- **Quiet hours:** local system time from 22:00 to 09:00 is a quiet period.
- **Presence requirements:** the main window must be visible and active, with the chat page in the foreground. No pending request/task, typed draft, input focus, modal dialog, microphone capture, wake mode, or audio playback may be active.
- **Silent; no synthetic user message:** a follow-up is stored only as an assistant message in the conversation. Kira does not read it aloud, and no fake user message is added to history.
- **No repeats:** a followed-up memory ID is excluded from candidates for the remainder of its retention window. Sent history is stored separately for each character; recent user activity in any character conversation recalculates the quiet period for all characters.
- **Honest persistence:** the message is first written to conversation history. Only after the durable write succeeds are the follow-up timestamp and memory ID recorded as completed.

## Architecture

- Selection and validation policy independent of the UI lives in `kira/character/initiative.py`.
- The scheduler uses the existing mood-indicator poll in `SessionController` and checks execution eligibility no more than once every 30 seconds.
- Memories are read inside `persona_memory.character_scope(character_id)`; emotional state, interaction timing, and follow-up state are maintained inside `mood.character_scope(character_id)`.
- Opt-in is stored in `character_initiative`; bounded timestamp/ID history is stored in `character_initiative_history` in application settings.
- When a profile is deleted, that character's opt-in and follow-up history are also removed. Other characters' data is left unchanged.

## Date parsing limitations

Due-date parsing supports common relative Persian/English expressions, numeric Gregorian dates (ISO and day/month/year), and numeric Solar Hijri dates (year/month/day). Solar Hijri conversion uses a one-day safety margin. An explicit but unsupported calendar format, a time without a date, an invalid date, or an ambiguous date is not converted into an immediate follow-up; the memory is excluded. Text month names and other local formats are not yet parsed exactly. Due dates more than 10 days away also expire before they become eligible.


---

# Source: `docs/MEMORY_EVIDENCE.md`

# Evidence-based Memory

Module: `kira/evidence_memory.py`. Data file: `kira_evidence.sqlite3` in Kira's external data directory, outside the application folder.

## What this layer does

The existing `persona_memory` remains unchanged (voice, moments, habits, summaries, and the memory-editing window). This layer adds a **source-backed fact index** alongside it:

- Each fact has a **quotation** from the user's own message and a **source message ID**. The quotation must be an exact substring of that message (after Persian normalization); otherwise, the fact is rejected and added to a quarantine table.
- Kira's own words never become “facts about the user”.
- **Contradictions and corrections:** a new value for name, age, job, city, nickname, or answer-length preference supersedes the previous value (the old record is not deleted). “I like X” and “I hate X” cancel each other. Phrases such as “No, my name is …” or “I said that incorrectly” are treated as definitive corrections.
- **Uncertainty:** phrases such as “maybe”, “I think”, and “I'm not sure” are stored as `uncertain`, retrieved with lower weight, and do not replace a definitive value.
- **Categories:** `permanent`; `temporary` and `event` (expire and are no longer retrieved); and `unverified`.

## Retrieval

- Only facts relevant to the **current message** are added to the prompt (plus up to three pinned items: name, nickname, answer-length preference, and one short interests line).
- Greetings, thanks, and one-word replies do not trigger a search.
- Retrieval uses BM25 (pure Python, with Persian normalization and character trigrams), optional embeddings, and RRF fusion.
- If the evidence layer is unavailable or unhealthy, the previous “latest facts” list is used. Memory is never silently discarded.
- Ren, Mika, and custom characters retain their previous dedicated memory files. Their own facts, moments, and summaries are ranked with Persian BM25 and the current topic. The SQLite evidence index belongs to Kira only; character information is not mixed.
- Old moments and summaries are also filtered by current-message topic, so an unrelated memory is not inserted merely because it is newer. With no query, the recent-list behavior is retained for compatibility.
- The budget is applied line by line; a fact or sentence is never cut in the middle.
- Memory-block budget is based on the Route: about 10% of `num_ctx` for a local model (minimum 800 characters) and 4,200 characters for cloud routes.

## Settings (`settings.json`)

| Key | Default | Meaning |
|---|---|---|
| `evidence_memory` | `auto` | `off` restores the exact previous behavior |
| `memory_top_k` | `6` | Maximum facts retrieved for one message |
| `embedding_backend` | `off` | `off` / `ollama` / `provider` |
| `embedding_model` | `""` | For example, `bge-m3` or `nomic-embed-text` for Ollama |
| `embedding_provider` | `""` | Provider ID for `provider`; independent of the chat Route |

Example for local Ollama: `"embedding_backend": "ollama", "embedding_model": "bge-m3"` (run `ollama pull bge-m3` first).

**Privacy warning:** with `provider`, fact text and the current message are sent to that Provider's service. The feature is off by default and is enabled only by an explicit setting.

## First-run behavior

A background thread reads chat history and creates source records for older facts (up to 3,000 messages, preserving original dates). Older facts without a source message are imported as `legacy` and do not claim to have evidence. If the user chooses **Forget everything**, current history is not learned again.

## Memory window

The UI appearance is unchanged. Deleting or editing a fact also deletes or replaces its evidence. Facts present only in the evidence layer (for example, after the 40-item limit is reached) appear in the same list with an `ev:` ID.

## Model-based fact writing (prepared, off by default)

`evidence_memory.ingest_model_facts(raw, events)` accepts a model JSON output and stores only facts whose quotations all appear exactly in the specified message. It is not called automatically anywhere at present, to avoid API usage. `WRITER_PROMPT` is prepared for the T2 Memory Decision role.

## Limitations

- Default extraction still uses the previous regex rules and may miss complex sentences.
- Semantic search runs in a thread. It has short timeouts (1.5 + 3 seconds) and falls back to word search for 60 seconds after an error.
- Like/dislike items in `persona_memory` may still both appear in the old layer; the evidence layer does not retrieve a superseded item.

Additional behavior:

- Topic retrieval for all characters uses shared BM25 and a Persian tokenizer; unrelated interests and habits are excluded from topic-specific prompts.
- An empty evidence index does not imply there are no memories; the editable legacy list is checked as a fallback.
- Budgeting follows importance order. A section that does not fit does not prevent later sections from being checked; a zero budget is truly zero.

## Learning terminology and semantic corrections from the user

- When a user message is recorded, only an explicit definition matching “phrase means meaning” is saved as a language rule. The evidence quotation must occur exactly in the message.
- The rule is stored in evidence memory with the `language_rule` label and `explicit_language_correction` source, and is retrieved into later model context through topic-based retrieval for questions about the same phrase.
- Ambiguous usage or merely seeing a term is not enough to infer and store a definition. This is online learning from explicit corrections, not model training or fine-tuning.


## Internal architecture and compatibility

The implementation is split into explicit, replaceable boundaries:

- `evidence_memory_models.py`: canonical `EvidenceFact`, `EvidenceQuote`, `EmbeddingIndex`, and validated `EvidenceVector` data contracts.
- `evidence_memory_storage.py`: SQLite schema, initialization/recovery, fact database connections, and atomic vector-index persistence.
- `evidence_memory_index.py`: Persian normalization, query expansion, document token caching, and pure BM25 ranking.
- `evidence_memory_embeddings.py`: the provider protocol, Ollama and configured OpenAI-compatible adapters, response validation, timeout/cooldown policy, and vector math.
- `evidence_memory_retrieval.py`: read-only retrieval, pinned-fact policy, expiry filtering, lexical/semantic ranking, and reciprocal-rank fusion.
- `evidence_memory.py`: backwards-compatible application facade, evidence ingestion, history backfill, memory editing, and prompt integration.

### Storage and index compatibility

The fact and provenance tables remain authoritative. Embedding vectors are derived data stored separately from facts. A vector write is validated and committed as one transaction; a provider error, invalid response, interrupted indexing pass, or incompatible vector dimension cannot roll back or delete a fact.

Every vector index has a key containing its backend, provider, model identifier, and index-format version (`index-v1`). The `embedding_indexes` table records the index version and vector dimension. When a dimension or index contract changes, only the affected derived vector rows are invalidated and rebuilt; facts and their evidence quotations are retained. Switching providers or model identifiers selects a separate index. Existing SQLite fact/evidence tables and their rows are preserved by additive schema initialization.

Provider adapters implement the same `EmbeddingProvider.embed(texts, config, settings, timeout)` contract. The storage layer accepts validated vectors and has no dependency on the chat provider, network client, API key, or embedding implementation. BM25 remains the deterministic retrieval path whenever an embedding adapter is disabled, unavailable, incompatible, or failing.

A backfill processes bounded batches and schedules the next pass after a successful batch until no unindexed active facts remain. Provider failure stops the current pass and activates cooldown; it does not prevent facts from being stored or lexically recalled.

### Information lifecycle

- New facts and their source quotations are inserted in one SQLite transaction.
- A correction keeps the previous fact as `superseded`; the newer active fact is retrieved instead. Expired temporary/event facts remain stored but are excluded from retrieval after `valid_to`.
- Editing an evidence-only or persona-backed item replaces the previous fact atomically and removes its derived vectors. New wording is eligible for re-indexing.
- Explicit deletion removes the fact, its quotations, and its vectors. `Forget everything` clears evidence, facts, quarantine rows, vector rows, and index metadata while preserving the chat-history watermark so forgotten history is not imported again.
- Pruning removes only eligible superseded/retracted facts and their dependent evidence/vector rows. Corrupt database files are moved aside rather than overwritten.

The regression suite covers persistence under provider failure, model/provider index identity, multi-batch backfill, retrieval, edit/delete cleanup, and the existing legacy recall paths.
