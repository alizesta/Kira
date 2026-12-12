/** One route registry and one navigation model for the desktop shell. */
export const PAGE_REGISTRY = Object.freeze({
  chat: Object.freeze({ id: "chat", label: { fa: "گفت‌وگو", en: "Chat" }, status: "available" }),
  aiwu: Object.freeze({ id: "aiwu", label: { fa: "AIWU", en: "AIWU" }, status: "available" }),
  memories: Object.freeze({ id: "memories", label: { fa: "حافظه", en: "Memories" }, status: "available" }),
  projects: Object.freeze({ id: "projects", label: { fa: "پروژه‌ها", en: "Projects" }, status: "available" }),
  home: Object.freeze({ id: "home", label: { fa: "خانه", en: "Home" }, status: "available" }),
  gallery: Object.freeze({ id: "gallery", label: { fa: "گالری", en: "Gallery" }, status: "available" }),
  voice: Object.freeze({ id: "voice", label: { fa: "صدا", en: "Voice" }, status: "available" }),
  settings: Object.freeze({ id: "settings", label: { fa: "تنظیمات", en: "Settings" }, status: "available" })
});

export const NAVIGATION_ITEMS = Object.freeze([
  Object.freeze({ id: "home", kind: "page", icon: "home", label: PAGE_REGISTRY.home.label }),
  Object.freeze({ id: "aiwu", kind: "page", icon: "aiwu", label: { fa: "AIWU", en: "AIWU" } }),
  Object.freeze({ id: "chat", kind: "page", icon: "chat", label: PAGE_REGISTRY.chat.label }),
  Object.freeze({ id: "memories", kind: "page", icon: "memories", label: PAGE_REGISTRY.memories.label }),
  Object.freeze({ id: "projects", kind: "page", icon: "projects", label: PAGE_REGISTRY.projects.label }),
  Object.freeze({ id: "gallery", kind: "page", icon: "gallery", label: PAGE_REGISTRY.gallery.label }),
  Object.freeze({ id: "voice", kind: "page", icon: "voice", label: PAGE_REGISTRY.voice.label }),
  Object.freeze({ id: "settings", kind: "page", icon: "settings", label: PAGE_REGISTRY.settings.label })
]);

export function resolvePage(pageId) {
  if (typeof pageId !== "string" || !Object.prototype.hasOwnProperty.call(PAGE_REGISTRY, pageId)) return null;
  return PAGE_REGISTRY[pageId];
}
