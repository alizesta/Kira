# Prompt/context assembly paths (HNS-039) — 2026-12-05

Found by searching `kira/` for model calls and prompt builders. Connection tests excluded.

| Path | Prompt source | Model call | Migration (HNS-040+) |
|---|---|---|---|
| Chat | `chat/context_builder.py` (built in `chat/application_service.py`), `personality.build_system_prompt` | `ui/workers.py` | Canonical composer |
| Tool loop | Chat prompt + `ToolAgent.tools_block` | `tools/agent.py` (`chat_stream`, `chat_with_tools`) | Source of tool segment |
| Autonomy | Own prompt | `tools/autonomy.py` | Same Run, adapter |
| Harness | Chat prompt + tools block (`harness/adapters_chat.py`) | `harness/gateway.py` | Consumes composer |
| Gemini Live | `build_system_prompt` in `gemini_live.py` | Live session | Typed source; keep latency |
| Memory/brain | `brain.py` (`_ask`, news context via `news_feed.build_prompt_context`) | `router.chat` | News becomes external segment |
| Kode | `auto_agent.py`, `code_agent.py`, `chat_code.py`, `chat_code_ui.py` | `chat_stream` | Coding profile |
| Vision | `vision_provider.py` | `chat_stream` | Perception profile |
| Search helpers | `app/web_search.py` | `client.chat` | Utility calls, no Run context |
| News posts | `news_post_generator.py` | `router.chat` | Utility |
| Style probe | `style_probe.py` | `router.chat` | Diagnostic only |
