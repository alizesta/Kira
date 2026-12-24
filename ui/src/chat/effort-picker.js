// Model and effort switches under the chat composer. The pick is stored as the model's catalogue
// priority: 0 keeps the model's own thinking default, 9001..9005 asks for a level.
import { normalizeSettingsSnapshot } from "../../packages/settings/src/settings-snapshot.js";

const LEVELS = ["minimal", "low", "medium", "high", "xhigh"];
const BASE = 9001;
const TEXT = {
  en: { model: "Model", auto: "Auto", label: "Effort", none: "This model has no effort control",
    default: "Default", minimal: "Minimal", low: "Low", medium: "Medium", high: "High", xhigh: "XHigh" },
  fa: { model: "مدل", auto: "خودکار", label: "تلاش فکری", none: "برای تنظیم تلاش فکری یک مدل انتخاب کن",
    default: "پیش‌فرض", minimal: "حداقل", low: "کم", medium: "متوسط", high: "زیاد", xhigh: "خیلی زیاد" },
};

// Levels each model family accepts, from Google's thinking guide. Unknown models get none,
// because an unsupported level makes the whole request fail.
export function effortLevels(id) {
  const [all, upToHigh, noMinimal] = [LEVELS, LEVELS.slice(0, 4), LEVELS.slice(1, 4)];
  if (id.includes("image") || id.includes("tts") || id.includes("live")) return [];
  if (id.startsWith("gemini-helium")) return all;
  if (/^gemini-4-(neon|hydrogen)/.test(id)) return LEVELS.slice(1);
  if (/^gemini-(4|3\.[78]|2\.5-pro)/.test(id)) return noMinimal;
  if (/^gemini-3(\.1)?-pro/.test(id)) return noMinimal;
  if (/^gemini-(2\.5-flash|3\.1-flash-lite|3\.[56]|3-flash|flash-lite-latest)/.test(id)) return upToHigh;
  if (/^gemini-(flash|pro)-latest/.test(id)) return noMinimal;
  return [];
}

const isPick = (priority) => priority === 0 || (priority >= BASE && priority < BASE + LEVELS.length);

const isChatModel = (model) => model.tier === "free" && model.present !== false
  && model.id.startsWith("gemini-")
  && (model.api_capability?.workload ?? "chat") === "chat"
  && (!model.methods || model.methods.includes("generateContent"));

export function chatModels(view) {
  const all = (view?.projects ?? []).flatMap(({ models }) => models ?? []).filter(isChatModel);
  const picked = all.find((model) => isPick(model.priority));
  return {
    ids: [...new Set(all.map((model) => model.id))].sort(),
    picked: picked?.id ?? "",
    level: LEVELS[(picked?.priority ?? 0) - BASE] ?? "",
  };
}

export async function pickModel(call, picked, level = "") {
  const priority = effortLevels(picked).includes(level) ? BASE + LEVELS.indexOf(level) : 0;
  const view = await call("providers.list_models", {});
  for (const { project, models } of view?.projects ?? []) {
    for (const model of models ?? []) {
      if (model.id === picked && isChatModel(model)) {
        await call("providers.set_model_pref", { project, model: model.id, enabled: true, priority });
      } else if (isPick(model.priority)) {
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
  const effort = doc.createElement("select");
  const group = (title, control) => {
    const label = doc.createElement("label");
    label.append(title, control);
    return label;
  };
  row.append(group(modelName, models), group(name, effort));

  const text = () => TEXT[doc.documentElement.lang === "fa" ? "fa" : "en"];
  const showLevels = (level) => {
    const levels = effortLevels(models.value);
    effort.replaceChildren(...["", ...levels].map((id) => new Option(text()[id || "default"], id)));
    effort.value = levels.includes(level) ? level : "";
    effort.disabled = levels.length === 0;
    effort.parentElement.title = effort.disabled ? text().none : "";
  };
  const paint = () => {
    modelName.textContent = text().model;
    models.options[0].textContent = text().auto;
    name.textContent = text().label;
    showLevels(effort.value);
  };
  const load = async () => {
    try {
      const { ids, picked, level } = chatModels(await call("providers.list_models", {}));
      const known = [...models.options].slice(1).map((option) => option.value);
      if (ids.join() !== known.join()) {
        models.length = 1;
        models.append(...ids.map((id) => new Option(id.replace("gemini-", "Gemini "), id)));
      }
      models.value = picked;
      showLevels(level);
    } catch { /* discovery may not have run yet */ }
  };
  const save = async (level) => {
    try {
      // The older on/off effort setting would otherwise still apply under "Default".
      const { values } = normalizeSettingsSnapshot(await call("settings.get", { keys: ["minimal_thinking"] }));
      if (values.minimal_thinking) await call("settings.set", { key: "minimal_thinking", value: false });
      await pickModel(call, models.value, level);
    } catch { await load(); }
  };
  models.addEventListener("change", () => {
    const level = effort.value;
    showLevels(level);
    void save(effort.value);
  });
  effort.addEventListener("change", () => void save(effort.value));
  models.addEventListener("focus", load);

  const attach = () => {
    const composer = doc.querySelector(".kira-chat-main .kira-composer");
    if (!composer || composer.nextElementSibling === row) return;
    composer.after(row);
    paint();
    void load();
  };
  new MutationObserver(attach).observe(doc.body, { childList: true, subtree: true });
  new MutationObserver(paint).observe(doc.documentElement, { attributes: true, attributeFilter: ["lang"] });
  attach();
}
