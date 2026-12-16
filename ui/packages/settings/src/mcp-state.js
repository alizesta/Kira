// Status text for the MCP panel; it must follow the Host's real runtime state (BUG-050)
// instead of a fixed claim that tool execution does not exist.
const TEXT = {
  disabled: ["Disabled", "غیرفعال", "MCP is turned off; no servers are started and no MCP tools are offered.", "MCP خاموش است؛ سروری اجرا نمی‌شود و ابزار MCP ارائه نمی‌شود."],
  no_servers: ["No servers", "بدون سرور", "MCP is enabled but no servers are configured.", "MCP فعال است اما سروری پیکربندی نشده است."],
  starting: ["Starting", "در حال راه‌اندازی", "Servers are starting; their tools become available once they are ready.", "سرورها در حال راه‌اندازی‌اند؛ ابزارها پس از آماده شدن در دسترس می‌شوند."],
  connected: ["Connected", "متصل", "Ready tools are available to Chat and run only if the allow-list and execution policy permit them.", "ابزارهای آماده برای چت در دسترس‌اند و فقط در صورت اجازهٔ فهرست مجاز و سیاست اجرا اجرا می‌شوند."],
  degraded: ["Degraded", "نیمه‌متصل", "Some servers are unavailable; tools of the ready servers still run under the allow-list and policy.", "برخی سرورها در دسترس نیستند؛ ابزارهای سرورهای آماده همچنان طبق فهرست مجاز و سیاست اجرا می‌شوند."],
  failed: ["Failed", "ناموفق", "No server could be started or the configuration is invalid; no MCP tools are available.", "هیچ سروری راه‌اندازی نشد یا پیکربندی نامعتبر است؛ ابزار MCP در دسترس نیست."],
  not_connected: ["Not connected", "متصل نیست", "The MCP runtime is not connected to this Host.", "زمان‌اجرای MCP به این Host متصل نیست."]
};

export function mcpRuntimeDescription(state, fa) {
  const row = TEXT[state];
  if (!row) {
    return { label: String(state || "unknown"), help: fa ? "وضعیت زمان‌اجرای MCP ناشناخته است." : "The MCP runtime state is unknown." };
  }
  return fa ? { label: row[1], help: row[3] } : { label: row[0], help: row[2] };
}
