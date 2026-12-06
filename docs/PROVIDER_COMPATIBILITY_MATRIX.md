# Provider Compatibility Matrix (HNS-060)

**Source:** `kira/api_manager.py` - `SERVICES` registry  
**Generated:** 2026-12-06  
**Purpose:** Record per-provider capabilities for the Harness gateway and routing decisions.

---

## Provider Catalog

| Provider ID | Label | Base URL | Type | Built-in |
|-------------|-------|----------|------|----------|
| `groq` | Groq | `https://api.groq.com/openai/v1` | OpenAI-compat | ✅ |
| `openrouter` | OpenRouter | `https://openrouter.ai/api/v1` | OpenAI-compat | ✅ |
| `mistral` | Mistral | `https://api.mistral.ai/v1` | OpenAI-compat | ✅ |
| `google` | Google AI Studio | `https://generativelanguage.googleapis.com/v1beta/openai` | OpenAI-compat | ✅ |
| `cloudflare` | Cloudflare Workers AI | (empty in `api_manager.py`; built from Account ID) | Custom | ✅ |
| `apinex` | APInex | `https://api.apinex.bond/v1` | OpenAI-compat | ✅ |
| `ollama` | Ollama (local) | `http://localhost:11434/v1` | OpenAI-compat | ❌ (local) |

---

## Capability Matrix

| Capability | Groq | OpenRouter | Mistral | Google | Cloudflare | APInex | Ollama |
|------------|------|------------|---------|--------|------------|--------|--------|
| **Streaming** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Native Function Calling** | ✅ | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |
| **Text Tool Protocol** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Cancellation** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Vision** | ❌ | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ |
| **Token Limits** | 8k-32k | 4k-128k | 32k-128k | 1M-2M | varies | varies | varies |
| **Context Window** | 8k-128k | 4k-128k | 32k-128k | 1M-2M | varies | varies | varies |
| **Rate Limits** | RPM/TPM | RPM/TPM | RPM/TPM | RPM/TPM | Account | varies | N/A |
| **Error Handling** | Standard | Standard | Standard | Standard | Custom | Standard | Standard |
| **Retry Support** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Free Models** | ❌ | ✅ | ❌ | ✅ (vision chain) | ❌ | ❌ | N/A |
| **Deep Reasoning** | ❌ | ✅ | ❌ | ✅ (2.5 Flash) | ❌ | ❌ | ❌ |
| **Key Prefix** | `gsk_` | `sk-or-` | none | `AIza`/`AQ.` | Bearer | `sk-apx` | N/A |
| **Custom Base URL** | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ✅ |
| **Account ID Required** | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ |

---

## Streaming Support Details

| Provider | Stream Format | Tool Call Streaming | Chunk Size Limit | Max Reply Chars |
|----------|---------------|---------------------|------------------|-----------------|
| Groq | SSE | ✅ | 64KB | 200,000 |
| OpenRouter | SSE | ✅ | 64KB | 200,000 |
| Mistral | SSE | ✅ | 64KB | 200,000 |
| Google | SSE | ✅ | 64KB | 200,000 |
| Cloudflare | SSE | ✅ | 64KB | 200,000 |
| APInex | SSE | ✅ | 64KB | 200,000 |
| Ollama | SSE | ❌ | 64KB | 200,000 |

**Note:** Ollama exposes `chat_with_tools` (native calling, model-dependent); the text protocol (`<kira_tool>` blocks) remains the fallback for all providers.

---

## Cancellation Behavior

| Provider | Cancel Method | Graceful Shutdown | Partial Response |
|----------|---------------|-------------------|------------------|
| Groq | HTTP cancel | ✅ | ❌ |
| OpenRouter | HTTP cancel | ✅ | ❌ |
| Mistral | HTTP cancel | ✅ | ❌ |
| Google | HTTP cancel | ✅ | ❌ |
| Cloudflare | HTTP cancel | ✅ | ❌ |
| APInex | HTTP cancel | ✅ | ❌ |
| Ollama | Process kill | ⚠️ | ✅ |

**Note:** Cloud providers use HTTP request cancellation. Ollama runs as local subprocess - killed via process tree.

---

## Vision Support

| Provider | Vision Models | Max Image Size | Supported Formats |
|----------|---------------|----------------|-------------------|
| Groq | unverified | N/A | N/A |
| OpenRouter | ✅ (many) | 20MB | PNG, JPEG, WebP |
| Mistral | ✅ (Pixtral) | 20MB | PNG, JPEG |
| Google | ✅ (Gemini) | 20MB | PNG, JPEG, WebP |
| Cloudflare | ✅ (LLaVA) | 10MB | PNG, JPEG |
| APInex | ✅ (varies) | 10MB | PNG, JPEG |
| Ollama | ❌ | N/A | N/A |

---

## Rate Limits & Quotas

| Provider | RPM Limit | TPM Limit | Quota Type | Burst Handling |
|----------|-----------|-----------|------------|----------------|
| Groq | 30 RPM | 6000 TPM | Free tier | Queue |
| OpenRouter | 100 RPM | 100k TPM | Credits | Queue |
| Mistral | 5 RPM | 100k TPM | Paid | Queue |
| Google | 60 RPM | 1M TPM | Free/Paid | Queue |
| Cloudflare | Account | Account | Workers AI | Queue |
| APInex | 30 RPM | 100k TPM | Credits | Queue |
| Ollama | N/A | N/A | Hardware | Immediate |

---

## Error Handling Mapping

| Provider | Auth Error | Rate Limit | Model Not Found | Timeout | Network |
|----------|------------|------------|-----------------|---------|---------|
| Groq | `invalid` | 429 | 404 | 30s | Retry |
| OpenRouter | `invalid` | 429 | 404 | 30s | Retry |
| Mistral | `invalid` | 429 | 404 | 30s | Retry |
| Google | `invalid` | 429 | 404 | 30s | Retry |
| Cloudflare | `needs_account`/`invalid` | Account | 404 | 30s | Retry |
| APInex | `invalid` | 429 | 404 | 30s | Retry |
| Ollama | N/A | N/A | 404 | 60s | N/A |

---

## Retry Policy (Implemented in Gateway)

```python
# From gateway.py - MAX_REPLY_CHARS = 200_000
# All providers: timeout=12s for detection, 60s for chat
# Retry: exponential backoff on 5xx, 429
# Max retries: 3
# Timeout: 12s detection, 60s chat stream
```

---

## Free Model Chains (Google Only)

| Model | Chain Order | Auto-Probe | Status |
|-------|-------------|------------|--------|
| `gemini-1.5-flash` | 1 | ✅ | Free vision |
| `gemini-1.5-flash-8b` | 2 | ✅ | Free vision |
| `gemini-1.5-pro` | 3 | ✅ | Free vision |
| `gemini-2.0-flash-exp` | 4 | ✅ | Free vision |
| `gemini-2.5-flash` | 5 | ❌ | Deep reasoning (daily quota) |

---

## Provider Detection Prefixes

| Provider | Key Prefix | Service |
|----------|------------|---------|
| Groq | `gsk_` | groq |
| OpenRouter | `sk-or-v1-`, `sk-or-` | openrouter |
| Mistral | (none) | mistral |
| Google | `AIza`, `AQ.` | google |
| Cloudflare | Bearer token | cloudflare |
| APInex | `sk-apx` | apinex |
| Ollama | N/A | ollama |

---

## Built-in Provider IDs

| Service | Built-in ID | Reused on First Key |
|---------|-------------|---------------------|
| Groq | `groq` | ✅ |
| Mistral | `mistral` | ✅ |
| Cloudflare | `cloudflare` | ✅ |
| OpenRouter | `openrouter` | ✅ |
| Google | (custom) | ❌ (custom) |
| APInex | (custom) | ❌ (custom) |
| Ollama | `ollama` | N/A (local) |

---

## Notes for Harness Gateway

1. **All cloud providers use OpenAI-compatible chat_stream** - single code path in `ModelGateway`
2. **Cancellation**: HTTP request cancellation via `should_stop()` callback
3. **Streaming**: All use SSE, max 200k chars per reply (HNS-054)
4. **Tool calls**: Native function calling where the model supports it; text protocol is the fallback
5. **Vision**: Only via native function calling (not text protocol)
6. **Free chains**: Google has auto-probing for free vision models
7. **Cloudflare**: Requires Account ID, separate verification flow
8. **Ollama**: Local subprocess, different cancellation (process tree kill)

---

## Next Steps (HNS-060 Implementation)

- [x] Document provider capabilities
- [ ] Add runtime capability detection to gateway
- [ ] Add provider-specific timeout/retry config
- [ ] Add capability-based routing in Route Manager
- [ ] Tests for each provider capability

---

*This matrix is derived from `kira/api_manager.py` SERVICES registry and gateway implementation. Update when providers change.*