// Six selectable fonts. A font becomes available once a file whose name contains its id is in
// src/fonts (for example Estedad-Bold.woff2), so adding one needs no code change.
export const FONTS = [
  { id: "estedad", fa: "استعداد", en: "Estedad" },
  { id: "vazirmatn", fa: "وزیرمتن", en: "Vazirmatn" },
  { id: "dast", fa: "دستخط", en: "Handwriting" },
  { id: "sahel", fa: "ساحل", en: "Sahel" },
  { id: "arad", fa: "آراد", en: "Arad" },
  { id: "mikhak", fa: "میخک", en: "Mikhak" },
];
const KEY = "kira.ui.font";
const WEIGHTS = [["extralight", 200], ["semibold", 600], ["extrabold", 800], ["thin", 100],
  ["light", 300], ["medium", 500], ["bold", 700], ["black", 900]];

function weightOf(path) {
  const name = path.split("/").pop().toLowerCase();
  if (/variable|wght|\[|-vf\b/.test(name)) return "100 900";
  return WEIGHTS.find(([word]) => name.includes(word))?.[1] ?? 400;
}

export function fontFaces(files, id) {
  return Object.entries(files)
    .filter(([path]) => path.split("/").pop().toLowerCase().includes(id))
    .map(([path, url]) => `@font-face{font-family:"kira-user-${id}";src:url("${url}");font-weight:${weightOf(path)}}`)
    .join("");
}

export function fontCss(files, id) {
  const faces = fontFaces(files, id);
  if (!faces) return "";
  return `${faces}body,body :not(pre):not(code):not(kbd):not(pre *){font-family:"kira-user-${id}",var(--kira-font-body)!important}`;
}

function stored() {
  try { return localStorage.getItem(KEY); } catch { return null; }
}

export function installFontPicker(files, doc = document) {
  const style = doc.createElement("style");
  doc.head.append(style);
  let chosen = stored() ?? "estedad";
  const inUse = () => (fontFaces(files, chosen) ? chosen : "vazirmatn");
  const apply = () => { style.textContent = fontCss(files, inUse()); };

  const row = doc.createElement("label");
  row.className = "kira-setting-row kira-font-row";
  const name = doc.createElement("span");
  const select = doc.createElement("select");
  row.append(name, select);
  const paint = () => {
    const fa = doc.documentElement.lang === "fa";
    name.textContent = fa ? "فونت برنامه" : "App font";
    select.replaceChildren(...FONTS.map((font) => {
      const missing = !fontFaces(files, font.id);
      const label = (fa ? font.fa : font.en) + (missing ? (fa ? " (فایل ندارد)" : " (no file)") : "");
      const option = new Option(label, font.id);
      option.disabled = missing;
      return option;
    }));
    // Show the font really in use when the chosen one has no file yet.
    select.value = inUse();
  };
  select.addEventListener("change", () => {
    chosen = select.value;
    try { localStorage.setItem(KEY, chosen); } catch { /* lasts until the app closes */ }
    apply();
  });

  const attach = () => {
    const panel = [...doc.querySelectorAll(".kira-settings__panel")].find((node) =>
      ["Appearance", "ظاهر"].includes(node.querySelector("h2")?.textContent));
    if (!panel) { row.remove(); return; }
    // the panel wraps its content, so the row need not be a direct child
    if (panel.contains(row)) return;
    paint();
    panel.querySelector(".kira-settings__list")?.before(row);
  };
  new MutationObserver(attach).observe(doc.body, { childList: true, subtree: true, characterData: true });
  // The companion window and the main window share this choice.
  doc.defaultView?.addEventListener("storage", (event) => {
    if (event.key === KEY && event.newValue) { chosen = event.newValue; apply(); paint(); }
  });
  apply();
  attach();
}
