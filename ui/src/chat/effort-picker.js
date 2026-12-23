// Effort switch under the chat composer, backed by the live `minimal_thinking` setting.
import { normalizeSettingsSnapshot } from "../../packages/settings/src/settings-snapshot.js";

const KEY = "minimal_thinking";
const TEXT = {
  en: { label: "Effort", fast: "Fast", normal: "Normal" },
  fa: { label: "تلاش فکری", fast: "سریع", normal: "معمولی" },
};

export function installEffortPicker(call, doc = document) {
  const row = doc.createElement("label");
  row.className = "kira-effort";
  const name = doc.createElement("span");
  const select = doc.createElement("select");
  const fast = new Option("", "fast");
  const normal = new Option("", "normal");
  select.append(fast, normal);
  row.append(name, select);

  const paint = () => {
    const text = TEXT[doc.documentElement.lang === "fa" ? "fa" : "en"];
    name.textContent = text.label;
    fast.textContent = text.fast;
    normal.textContent = text.normal;
  };
  const load = async () => {
    // Keep the control usable while the core is still starting.
    try {
      const { values } = normalizeSettingsSnapshot(await call("settings.get", { keys: [KEY] }));
      select.value = values[KEY] ? "fast" : "normal";
    } catch { /* read again the next time the composer mounts */ }
  };

  select.addEventListener("change", async () => {
    try { await call("settings.set", { key: KEY, value: select.value === "fast" }); }
    catch { await load(); }
  });
  // The same setting is editable in Settings, so re-read it before the list opens.
  select.addEventListener("focus", load);

  const attach = () => {
    const composer = doc.querySelector(".kira-chat-main .kira-composer");
    if (!composer || composer.nextElementSibling === row) return;
    paint();
    composer.after(row);
    void load();
  };
  new MutationObserver(attach).observe(doc.body, { childList: true, subtree: true });
  new MutationObserver(paint).observe(doc.documentElement, { attributes: true, attributeFilter: ["lang"] });
  attach();
}
