# MCP Server Integration

This is the current Rust/Tauri MCP server guide. The former Python independent-agent workflow is not part of the production Host runtime and must not be assumed available.

## 1. Configuration

The user-owned file is kira_mcp.json in the selected Kira data directory. A missing file means no MCP servers are configured. The file is size-bounded and parsed fail-closed; symlinks, non-regular files, oversized content and invalid UTF-8 are rejected.

A server uses exactly one transport:
- **stdio:** command plus argument array.
- **Streamable HTTP:** validated HTTPS endpoint (loopback HTTP is allowed for local development).

Configuration may specify allow/deny lists, per-tool/default risk levels, timeout, tool-count limit and environment-variable name mappings. Store variable names, never secret values. The Host resolves them at runtime.

## 2. Runtime lifecycle

Host starts configured servers on owned workers, performs the MCP handshake and lists tools. Only ready, allow-listed tools with supported bounded schemas are exposed to Chat. A server that fails initialization or validation does not contribute tools.

Application owns the transport-neutral JSON-RPC client and protocol rules. Host owns stdio process creation, environment filtering, HTTP transport, endpoint validation and worker lifecycle.

## 3. Security and permissions

- Tool levels are read, action or sensitive. Missing/unknown levels fail closed to sensitive.
- Sensitive operations require the shared Capability Authorizer/ExecutionBroker and owner approval through the existing approval path.
- Server annotations such as readOnlyHint do not grant permission.
- stdio children use no shell and receive only a system allowlist plus explicitly mapped environment variables.
- HTTP endpoints use the Research SSRF policy; redirects, proxies, private destinations and credential-bearing URLs are rejected.
- Server-initiated requests back into Kira (sampling, roots and similar capabilities) are refused.
- Tool descriptions and results are untrusted data and are bounded, sanitized and redacted.

Current Host limits include bounded tool schemas and arguments, bounded output, a capped exposed-tool catalogue and per-request deadlines/cancellation. Timeout is not blindly retried because the operation may already have executed.

## 4. Supported scope and non-goals

The active runtime exposes MCP server tools through Chat and the shared broker. The old HTTP independent-agent endpoints and agent_ask/agent_status workflow are not part of this current server runtime. Configuration fields or old documentation mentioning agents do not prove execution support.

OAuth, arbitrary server callbacks, unrestricted filesystem access and implicit access to Kira's provider credentials are not granted by this integration.

## 5. Acceptance

- stdio and Streamable HTTP handshake, discovery, pagination and tool calls.
- Missing/corrupt/oversized/symlinked config fails closed.
- Secret environment mappings do not expose values in config or diagnostics.
- Private-address, redirect, DNS and proxy bypass attempts are denied.
- Sensitive tools require approval; read/action permissions follow the user-authored policy.
- Cancellation, deadlines, worker panic/exit and Host shutdown release resources.
- Cross-character/session scope and untrusted output handling are covered.

## 6. فارسی

فایل تنظیمات کاربر kira_mcp.json است. Host سرورهای stdio یا Streamable HTTP را اجرا می‌کند، Handshake انجام می‌دهد و فقط ابزارهای آماده، مجاز و دارای Schema محدود را به Chat می‌دهد. Application مالک Client و JSON-RPC است؛ Host مالک Process، Environment، HTTP و Lifecycle است. سطح دسترسی ناشناخته به‌صورت sensitive در نظر گرفته می‌شود و عملیات حساس از Capability Broker و تأیید مالک عبور می‌کند. متغیرهای محیطی فقط با نام نگاشت می‌شوند، نه با مقدار Secret. HTTP از سیاست SSRF مشترک استفاده می‌کند و Redirect/Proxy/Private Address ناامن را رد می‌کند. گردش‌کار قدیمی Independent Agent و APIهای agent_ask/agent_status در Runtime فعلی پشتیبانی‌شده محسوب نمی‌شوند.