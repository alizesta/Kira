// Model and effort switches under the chat composer. The picked model is stored as catalogue
// priority 0; effort is the live `minimal_thinking` setting.
import { normalizeSettingsSnapshot } from "../../packages/settings/src/settings-snapshot.js";

const KEY = "minimal_thinking";
const TEXT = {
  en: { model: "Model", auto: "Auto", label: "Effort", fast: "Fast", normal: "Normal" },
  fa: { model: "مدل", auto: "خودکار", label: "تلاش فکری", fast: "سریع", normal: "معمولی" },
};

const isChatModel = (model) => model.tier === "free" && model.present !== false
  && model.id.startsWith("gemini-")
  && (model.api_capability?.workload ?? "chat") === "chat"
  && (!model.methods || model.methods.includes("generateContent"));

export function chatModels(view) {
  const all = (view?.projects ?? []).flatMap(({ models }) => models ?? []).filter(isChatModel);
  return {
    ids: [...new Set(all.map((model) => model.id))].sort(),
    picked: all.find((model) => model.priority === 0)?.id ?? "",
  };
}

// Mirrors the Google driver: only these models receive a thinking control, so on any other one
// (including Auto, which is Flash-Lite) the effort switch would change nothing.
export function effortApplies(id) {
  if (id === "gemini-flash-lite-latest" || id.startsWith("gemini-3.5-flash-lite")) return false;
  return /^gemini-(3\.|4)/.test(id) || (id.startsWith("gemini-2.5-flash") && !id.includes("pro"));
}

export async function pickModel(call, picked) {
  const view = await call("providers.list_models", {});
  for (const { project, models } of view?.projects ?? []) {
    for (const model of models ?? []) {
      if (model.id === picked && isChatModel(model)) {
        await call("providers.set_model_pref", { project, model: model.id, enabled: true, priority: 0 });
      } else if (model.priority === 0) {
        await call("providers.set_model_pref", { project, model: model.id, priority: null });
      }
    }
  }
}

export function installEffortPicker(call, doc = document) {
  const row = doc.createElement("div");
  row.className = "kira-effort";
  const modelName = doc.createElement("span");
  const models = doc.createElement("select");
  models.append(new Option("", ""));
  const name = doc.createElement("span");
  const select = doc.createElement("select");
  const fast = new Option("", "fast");
  const normal = new Option("", "normal");
  select.append(fast, normal);
  const group = (title, control) => {
    const label = doc.createElement("label");
    label.append(title, control);
    return label;
  };
  row.append(group(modelName, models), group(name, select));

  const sync = () => {
    select.disabled = !effortApplies(models.value);
    select.parentElement.title = !select.disabled ? ""
      : doc.documentElement.lang === "fa" ? "این مدل تنظیم تلاش فکری ندارد" : "This model has no effort control";
  };
  const paint = () => {
    const text = TEXT[doc.documentElement.lang === "fa" ? "fa" : "en"];
    modelName.textContent = text.model;
    models.options[0].textContent = text.auto;
    name.textContent = text.label;
    fast.textContent = text.fast;
    normal.textContent = text.normal;
    sync();
  };
  const loadModels = async () => {
    try {
      const { ids, picked } = chatModels(await call("providers.list_models", {}));
      const known = [...models.options].slice(1).map((option) => option.value);
      if (ids.join() !== known.join()) {
        models.length = 1;
        models.append(...ids.map((id) => new Option(id.replace("gemini-", "Gemini "), id)));
      }
      models.value = picked;
      sync();
    } catch { /* discovery may not have run yet */ }
  };
  models.addEventListener("change", async () => {
    sync();
    try { await pickModel(call, models.value); }
    catch { await loadModels(); }
  });
  models.addEventListener("focus", loadModels);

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
    void loadModels();
  };
  new MutationObserver(attach).observe(doc.body, { childList: true, subtree: true });
  new MutationObserver(paint).observe(doc.documentElement, { attributes: true, attributeFilter: ["lang"] });
  attach();
}
