# Route Manager Guide

Open it from the ☰ menu → **Route**.

## Concepts

- **API / Provider:** a connection with a key (Groq, Mistral, Google AI Studio, Cloudflare, OpenRouter, or a custom provider) or local Ollama. Add APIs with **Add API** at the top of this page; see `API_MANAGER.md`.
- **Route:** one model on one Provider. Each Route has its own settings and priority.
- **Priority is list order within an automatic tier.** Task-aware surface/deep routing may reorder Routes across tiers; their configured order is preserved within each tier. Manual use and per-role preferred routes still take precedence. If a Route fails, failover moves to the next eligible Route.

- **Grouped cloud model:** Route displays the same cloud Model ID from multiple Providers as one row. The `3x` suffix means three provider-specific Routes are enabled and eligible. These Routes remain separate internally, preserving each API key's quota, timeout, health and failover behavior. Local Ollama models are not merged with cloud models.

## Common tasks

| Goal | Action |
|---|---|
| Change order | Drag and drop a Route, or use ▲ / ▼ |
| Temporarily disable a model | Select the Route and untick **Enabled**; its settings remain |
| Choose the default model | Select the Route and choose **Default**; it moves to rank 1 |
| Use a specific model now | Select **Manual use** on the Route, or click the indicator beside the message field. Return to **Automatic** to restore auto selection |
| Check model health | **Test Connection** (may consume some API quota) |
| Compare model speed | **Benchmark this Route** or **Benchmark all enabled**; compare `first_token_ms` with the same prompt/token limit |
| Discover installed Ollama models | **Discover Ollama Models**; new routes are disabled until enabled manually |
| Disable failover | Untick **Failover**; only the manually selected Route is attempted |

## Route settings

- **Timeout:** maximum wait. Cloud: 5–60 seconds (default 18); local: 10–600 seconds (default 180).
- **Cooldown after error:** how many seconds the Route is skipped after a temporary network/timeout/5xx error (default 45; 0 means retry immediately). A 429 error uses at least 30–600 seconds according to Retry-After. Key/model errors cause a 60-second cooldown. Saving settings or making a manual selection clears cooldowns.
- **Context / Num Predict** (Ollama only): 0 means use the Provider default. Note: if two Routes use the **same model** with different Context values, Ollama reloads the model when switching between them.

## Health status

- `— Not tested`
- `● Healthy` — latest request/test succeeded.
- `◐ Temporary issue` — timeout/network/5xx.
- `✕ Unavailable` — invalid key/model or Ollama is stopped.

Health status is stored in memory only and is cleared after restart.

## Automatic task-based model tiers

When the role is **surface**, automatic routing prefers `qwen2.5:3b` first, then `gemini-flash-lite-latest`, followed by the remaining eligible local and cloud routes. When the role is **deep**, Gemini `gemini-4-hydrogen` and `gemini-3.8-flash` are preferred before other eligible Gemini routes.

Complex ToolAgent model rounds use the deep role. Vision frames and image attachments that explicitly ask to read small text/details request the heavy vision tier; frame requests with at least 120 characters of extracted OCR text do too. The heavy tier remains active through request execution and failover, preserving Hydrogen → 3.8 → other-Gemini order. Ordinary frames keep the existing vision route ordering.

This is automatic priority, not a forced provider change: disabled/unconfigured routes are skipped, the global manual route remains authoritative, while role-specific text preferences yield to the heavy Vision tier, and `local_only` always blocks cloud routes. Surface/deep screen Vision has a separate modality gate: Google routes and custom providers explicitly marked `vision_enabled` are eligible when `cloud_permitted`, even if the text-generation surface allowlist is local-only. Every failover candidate must independently support Vision. Reflection/memory role allowlists are not bypassed. A configured fast/heavy model is required for that tier to be selected; otherwise normal eligible routes remain available.

## Model indicator

Before sending, it shows the model that will be tried **first**. During generation it shows the actual model. After completion it shows the final model used (the replacement model when failover occurred). Click the indicator for details or manual selection.

## Saving

The Route tab saves automatically. An empty API-key field means **keep the previous key**.
