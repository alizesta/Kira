import { useEffect, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Cpu,
  Eye,
  EyeOff,
  Globe,
  Palette,
  Plus,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  Users,
  Volume2,
  X,
} from "lucide-react";
import { BASE_TRAITS, BUILTIN_CHARACTERS } from "../data/characters.ts";
import type {
  AppSettings,
  CharacterProfile,
  CharacterTraits,
  RouteConfig,
} from "../types/kira.ts";

interface Props {
  open: boolean;
  onClose: () => void;
  settings: AppSettings;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  characters: CharacterProfile[];
  activeCharacter: CharacterProfile;
  onSelectCharacter: (id: string) => void;
  onUpdateCharacter: (id: string, patch: Partial<CharacterProfile>) => void;
  onCreateCharacter: (profile: CharacterProfile) => void;
  onDeleteCharacter: (id: string) => void;
  geminiConfigured: boolean;
}

type TabKey = "general" | "appearance" | "routes" | "characters";

const GEMINI_MODELS = [
  {
    id: "gemini-4-hydrogen",
    title: "Gemini 4 Hydrogen",
    titleFa: "Gemini 4 Hydrogen (پیش‌فرض)",
    desc: "Balanced reasoning, rich personality & fast conversational flow",
    descFa: "تعادل عالی بین سرعت، هوشمندی و لحن طبیعی گفتگو",
  },
  {
    id: "gemini-3.1-flash-lite",
    title: "Gemini 3.1 Flash Lite",
    titleFa: "Gemini 3.1 Flash Lite (سبک و سریع)",
    desc: "Ultra-low latency lightweight model for quick casual chats",
    descFa: "مدل سبک با تأخیر بسیار کم برای چت‌های سریع و روزمره",
  },
];

const BG_SWATCHES = [
  { hex: "#0A0A1C", label: "Obsidian", labelFa: "ابسیدین" },
  { hex: "#120826", label: "Deep Violet", labelFa: "بنفش تیره" },
  { hex: "#071620", label: "Midnight Teal", labelFa: "سرمه‌ای شب" },
  { hex: "#1B0918", label: "Velvet Plum", labelFa: "آلبالویی" },
  { hex: "#08090F", label: "Pure Abyss", labelFa: "مشکی عمیق" },
];

const CHAR_COLOR_SWATCHES = ["#8C63FF", "#35D9F2", "#F59E0B", "#EC4899", "#34D399", "#F43F5E"];

const PORTRAIT_PRESETS = [
  {
    id: "kira",
    label: "Kira Style",
    labelFa: "سبک کیرا",
    image: "/assets/characters/kira_portrait.png",
    dashboardPortrait: "/assets/dashboard/kira_portrait.jpg",
    chatBackground: "/assets/characters/kira_chat_background.jpg",
  },
  {
    id: "ren",
    label: "Ren Style",
    labelFa: "سبک رِن",
    image: "/assets/characters/ren_portrait.jpg",
    dashboardPortrait: "/assets/dashboard/ren_portrait.jpg",
    chatBackground: "/assets/characters/ren_chat_background.jpg",
  },
  {
    id: "mika",
    label: "Mika Style",
    labelFa: "سبک میکا",
    image: "/assets/characters/mika_portrait.jpg",
    dashboardPortrait: "/assets/dashboard/mika_portrait.jpg",
    chatBackground: "/assets/characters/mika_chat_background.jpg",
  },
];

const ROUTE_PRESETS = [
  {
    label: "Groq",
    baseUrl: "https://api.groq.com/openai/v1",
    model: "llama-3.3-70b-versatile",
  },
  {
    label: "OpenRouter",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "google/gemini-2.5-flash",
  },
  {
    label: "Together AI",
    baseUrl: "https://api.together.xyz/v1",
    model: "meta-llama/Llama-3.3-70B-Instruct-Turbo",
  },
  {
    label: "Local / Ollama",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5:14b",
  },
];

const TRAIT_LABELS: Record<keyof CharacterTraits, { en: string; fa: string }> = {
  playfulness: { en: "Playfulness", fa: "شوخ‌طبعی" },
  warmth: { en: "Warmth", fa: "صمیمیت" },
  curiosity: { en: "Curiosity", fa: "کنجکاوی" },
  confidence: { en: "Confidence", fa: "اعتمادبه‌نفس" },
  assertiveness: { en: "Assertiveness", fa: "قاطعیت" },
  teasing: { en: "Teasing", fa: "سربه‌سر گذاشتن" },
  empathy: { en: "Empathy", fa: "همدلی" },
  independence: { en: "Independence", fa: "استقلال" },
  patience: { en: "Patience", fa: "صبوری" },
  carefulness: { en: "Carefulness", fa: "دقت" },
};

function ToggleSwitch({
  checked,
  onChange,
  accent,
  rtl,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  accent: string;
  rtl?: boolean;
}) {
  const translateClass = checked
    ? rtl
      ? "-translate-x-5"
      : "translate-x-5"
    : "translate-x-0";

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border p-0.5 transition-colors duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60"
      style={{
        background: checked ? accent : "rgba(255, 255, 255, 0.10)",
        borderColor: checked ? accent : "rgba(255, 255, 255, 0.20)",
        boxShadow: checked ? `0 0 14px ${accent}55` : "none",
      }}
    >
      <span
        className={`pointer-events-none inline-block h-4.5 w-4.5 rounded-full bg-white shadow-md transition-transform duration-200 ${translateClass}`}
      />
    </button>
  );
}

function ThemedSlider({
  value,
  min,
  max,
  step = 1,
  accent,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  accent: string;
  onChange: (val: number) => void;
}) {
  const pct = Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100));
  return (
    <input
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => onChange(parseFloat(e.target.value))}
      className="kira-range w-full"
      style={
        {
          "--kira-accent": accent,
          background: `linear-gradient(90deg, ${accent} 0%, ${accent} ${pct}%, rgba(255,255,255,0.12) ${pct}%)`,
        } as React.CSSProperties
      }
    />
  );
}

export function SettingsModal({
  open,
  onClose,
  settings,
  onUpdateSettings,
  characters,
  activeCharacter,
  onSelectCharacter,
  onUpdateCharacter,
  onCreateCharacter,
  onDeleteCharacter,
  geminiConfigured,
}: Props) {
  const [tab, setTab] = useState<TabKey>("general");
  const [editingCharId, setEditingCharId] = useState<string>(activeCharacter.id);
  const [showCreateChar, setShowCreateChar] = useState(false);

  const [newCharName, setNewCharName] = useState("");
  const [newCharDesc, setNewCharDesc] = useState("");
  const [newCharPrompt, setNewCharPrompt] = useState("");
  const [newCharColor, setNewCharColor] = useState("#35D9F2");
  const [newCharPresetIdx, setNewCharPresetIdx] = useState(0);

  const [newRouteLabel, setNewRouteLabel] = useState("");
  const [newRouteBase, setNewRouteBase] = useState("https://api.groq.com/openai/v1");
  const [newRouteModel, setNewRouteModel] = useState("llama-3.3-70b-versatile");
  const [newRouteKey, setNewRouteKey] = useState("");
  const [showRouteKey, setShowRouteKey] = useState(false);

  useEffect(() => {
    if (open) {
      setEditingCharId(activeCharacter.id);
    }
  }, [open, activeCharacter.id]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const fa = settings.uiLang === "fa";
  const theme = activeCharacter.theme;
  const editingCharacter =
    characters.find((c) => c.id === editingCharId) || activeCharacter;

  const navItems: Array<{ key: TabKey; label: string; desc: string; icon: typeof SlidersHorizontal }> = [
    {
      key: "general",
      label: fa ? "عمومی و زبان" : "General & Voice",
      desc: fa ? "زبان، دما و جستجو" : "Language, mode & speech",
      icon: SlidersHorizontal,
    },
    {
      key: "appearance",
      label: fa ? "ظاهر و شیشه" : "Appearance",
      desc: fa ? "شفافیت، نور و رنگ" : "Glass, glow & backdrop",
      icon: Palette,
    },
    {
      key: "routes",
      label: fa ? "مدل‌ها و مسیرها" : "AI Routes",
      desc: fa ? "جمینای و API سفارشی" : "Gemini & custom endpoints",
      icon: Cpu,
    },
    {
      key: "characters",
      label: fa ? "شخصیت‌ها" : "Characters",
      desc: fa ? "ویژگی‌ها و ساخت جدید" : "Traits, notes & roster",
      icon: Users,
    },
  ];

  const activeNavMeta = navItems.find((n) => n.key === tab) || navItems[0];

  const handleTestVoice = () => {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
    window.speechSynthesis.cancel();
    const text = fa
      ? `سلام! من ${activeCharacter.name_fa} هستم. صدام چطوره؟`
      : `Hey there! I'm ${activeCharacter.name}. How does my voice sound?`;
    const utter = new SpeechSynthesisUtterance(text);
    utter.lang = fa ? "fa-IR" : "en-US";
    utter.rate = 1.02;
    window.speechSynthesis.speak(utter);
  };

  const handleResetAppearance = () => {
    onUpdateSettings({
      appearance: {
        backgroundColor: "#0A0A1C",
        brightness: 100,
        glow: 58,
        transparency: 28,
      },
    });
  };

  const handleResetTraits = (char: CharacterProfile) => {
    const builtin = BUILTIN_CHARACTERS.find((b) => b.id === char.id);
    onUpdateCharacter(char.id, {
      traits: builtin ? { ...builtin.traits } : { ...BASE_TRAITS },
    });
  };

  const handleAddCharacter = (e: React.FormEvent) => {
    e.preventDefault();
    if (!newCharName.trim()) return;
    const id = `custom-${newCharName.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${Date.now().toString(36).slice(-4)}`;
    const hex = newCharColor;
    const r = parseInt(hex.slice(1, 3), 16) || 60;
    const g = parseInt(hex.slice(3, 5), 16) || 120;
    const b = parseInt(hex.slice(5, 7), 16) || 240;
    const preset = PORTRAIT_PRESETS[newCharPresetIdx] || PORTRAIT_PRESETS[0];

    onCreateCharacter({
      id,
      name: newCharName.trim(),
      name_fa: newCharName.trim(),
      gender: "other",
      description: newCharDesc.trim() || "Custom companion profile",
      description_en: newCharDesc.trim() || "Custom companion profile",
      subtitle_en: "Custom companion",
      subtitle_fa: "شخصیت سفارشی",
      badge: "sparkle",
      image: preset.image,
      dashboardPortrait: preset.dashboardPortrait,
      chatBackground: preset.chatBackground,
      prompt:
        newCharPrompt.trim() ||
        `You are ${newCharName.trim()}. Stay in character naturally and reply in the user's language.`,
      specialtyPrompt: "",
      notes: "",
      traits: { ...BASE_TRAITS },
      theme: {
        main: hex,
        second: "#35D9F2",
        deep: [Math.round(r / 6), Math.round(g / 6), Math.round(b / 6)],
        bubble: `#${Math.min(255, Math.round(r / 4 + 18))
          .toString(16)
          .padStart(2, "0")}${Math.min(255, Math.round(g / 4 + 18))
          .toString(16)
          .padStart(2, "0")}${Math.min(255, Math.round(b / 4 + 18))
          .toString(16)
          .padStart(2, "0")}`,
        name: hex,
        ticks: hex,
      },
      builtIn: false,
    });
    setEditingCharId(id);
    setShowCreateChar(false);
    setNewCharName("");
    setNewCharDesc("");
    setNewCharPrompt("");
  };

  const handleAddRoute = (e: React.FormEvent) => {
    e.preventDefault();
    if (!newRouteLabel.trim() || !newRouteModel.trim() || !newRouteBase.trim() || !newRouteKey.trim()) return;
    const route: RouteConfig = {
      id: `route-${Date.now().toString(36)}`,
      label: newRouteLabel.trim(),
      provider: "openai_compat",
      model: newRouteModel.trim(),
      baseUrl: newRouteBase.trim(),
      apiKey: newRouteKey.trim(),
      enabled: true,
    };
    onUpdateSettings({
      routes: [...settings.routes, route],
      activeRouteId: route.id,
    });
    setNewRouteLabel("");
    setNewRouteKey("");
  };

  const previewGlassAlpha = Math.max(
    0.26,
    Math.min(0.92, 0.9 - settings.appearance.transparency * 0.0078)
  );
  const previewGlowPx = Math.round(settings.appearance.glow * 0.36);

  return (
    <div
      dir={fa ? "rtl" : "ltr"}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/72 p-3 sm:p-5 backdrop-blur-md"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={fa ? "تنظیمات Project Kira" : "Project Kira Settings"}
        className="kira-modal-enter relative flex h-[min(90vh,740px)] w-full max-w-5xl flex-col overflow-hidden rounded-[24px] border backdrop-blur-2xl shadow-2xl md:flex-row"
        style={{
          background: `radial-gradient(circle at 85% 12%, rgba(${theme.deep[0] + 10}, ${theme.deep[1] + 8}, ${theme.deep[2] + 18}, 0.95), rgba(9, 7, 22, 0.97))`,
          borderColor: `${theme.main}66`,
          boxShadow: `0 24px 70px rgba(0, 0, 0, 0.72), 0 0 ${Math.round(settings.appearance.glow * 0.45)}px ${theme.main}33`,
        }}
      >
        {/* LEFT RAIL (Desktop) / TOP BAR (Mobile) */}
        <aside
          className="flex shrink-0 flex-col border-b border-white/10 md:w-[250px] md:border-b-0 md:border-e"
          style={{
            background: `rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, 0.55)`,
          }}
        >
          {/* Companion Header */}
          <div className="flex items-center justify-between gap-3 px-5 pt-5 pb-4">
            <div className="flex items-center gap-3 min-w-0">
              <div className="relative shrink-0">
                <img
                  src={activeCharacter.dashboardPortrait}
                  alt={activeCharacter.name}
                  className="h-11 w-11 rounded-2xl object-cover object-top border"
                  style={{
                    borderColor: `${theme.main}88`,
                    boxShadow: `0 0 14px ${theme.main}44`,
                  }}
                />
              </div>
              <div className="min-w-0">
                <div className="truncate text-sm font-bold text-white">
                  {fa ? "تنظیمات کیرا" : "Kira Settings"}
                </div>
                <div className="truncate text-xs" style={{ color: theme.name }}>
                  {fa ? activeCharacter.name_fa : activeCharacter.name}
                </div>
              </div>
            </div>

            <button
              type="button"
              onClick={onClose}
              aria-label={fa ? "بستن" : "Close"}
              className="flex h-10 w-10 items-center justify-center rounded-xl border border-white/10 bg-white/5 text-[#B8C0DC] transition hover:bg-white/10 hover:text-white md:hidden"
            >
              <X className="h-5 w-5" />
            </button>
          </div>

          {/* Navigation Items */}
          <nav className="flex gap-1.5 overflow-x-auto px-4 pb-3 md:flex-1 md:flex-col md:overflow-visible md:px-3 md:py-2">
            {navItems.map((item) => {
              const Icon = item.icon;
              const active = tab === item.key;
              return (
                <button
                  key={item.key}
                  type="button"
                  onClick={() => setTab(item.key)}
                  className="flex shrink-0 items-center gap-3 rounded-xl px-3.5 py-2.5 text-start transition-all duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/50 whitespace-nowrap"
                  style={
                    active
                      ? {
                          background: `linear-gradient(90deg, ${theme.main}55, ${theme.main}20)`,
                          boxShadow: `inset 0 0 0 1px ${theme.main}70`,
                          color: "#ffffff",
                        }
                      : {
                          color: "#A9B4D2",
                        }
                  }
                >
                  <Icon
                    className="h-4 w-4 shrink-0"
                    style={{ color: active ? theme.name : "#8E9BC4" }}
                  />
                  <div className="min-w-0">
                    <div className="text-sm font-semibold leading-tight">{item.label}</div>
                    <div className="hidden text-[11px] text-white/55 md:block truncate mt-0.5">
                      {item.desc}
                    </div>
                  </div>
                </button>
              );
            })}
          </nav>

          {/* Desktop Footer Info */}
          <div className="hidden border-t border-white/10 px-5 py-3.5 text-xs text-[#8E9BC4] md:flex md:items-center md:justify-between">
            <span className="truncate">
              {settings.activeRouteId === "gemini-default"
                ? settings.selectedModel
                : settings.routes.find((r) => r.id === settings.activeRouteId)?.label || "Custom"}
            </span>
            <span className="tabular-nums text-white/60">
              {settings.uiLang.toUpperCase()}
            </span>
          </div>
        </aside>

        {/* RIGHT CONTENT WORKSPACE */}
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {/* Top Workspace Header */}
          <header className="flex items-center justify-between gap-4 border-b border-white/10 px-6 py-4">
            <div className="min-w-0">
              <h2 className="text-lg font-bold text-white truncate">{activeNavMeta.label}</h2>
              <p className="text-xs text-[#A9B4D2] truncate mt-0.5">{activeNavMeta.desc}</p>
            </div>
            <button
              type="button"
              onClick={onClose}
              aria-label={fa ? "بستن تنظیمات" : "Close settings"}
              className="hidden h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-white/15 bg-white/5 text-[#CBBCCF] transition hover:bg-white/10 hover:text-white md:flex"
            >
              <X className="h-5 w-5" />
            </button>
          </header>

          {/* Scrollable Body */}
          <div className="flex-1 overflow-y-auto px-6 py-6 space-y-6">
            {/* ==================== GENERAL TAB ==================== */}
            {tab === "general" && (
              <>
                <section className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold text-white">
                      {fa ? "زبان رابط کاربری" : "Interface Language"}
                    </h3>
                    <span className="text-xs text-[#8E9BC4]">
                      {fa ? "تغییر جهت و ترجمه آنی" : "Instant layout & copy switch"}
                    </span>
                  </div>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    {(
                      [
                        {
                          code: "en",
                          title: "English",
                          sample: "Good evening, darling · LTR",
                        },
                        {
                          code: "fa",
                          title: "فارسی",
                          sample: "عصر بخیر، عزیزم · راست‌به‌چپ",
                        },
                      ] as const
                    ).map((langOption) => {
                      const active = settings.uiLang === langOption.code;
                      return (
                        <button
                          key={langOption.code}
                          type="button"
                          onClick={() => onUpdateSettings({ uiLang: langOption.code })}
                          className="flex items-center justify-between gap-3 rounded-2xl border px-4 py-3.5 text-start transition"
                          style={
                            active
                              ? {
                                  background: `${theme.main}26`,
                                  borderColor: theme.main,
                                  boxShadow: `0 0 18px ${theme.main}22`,
                                }
                              : {
                                  background: "rgba(255,255,255,0.03)",
                                  borderColor: "rgba(255,255,255,0.10)",
                                }
                          }
                        >
                          <div>
                            <div className="text-sm font-semibold text-white">
                              {langOption.title}
                            </div>
                            <div className="mt-0.5 text-xs text-[#A9B4D2]">
                              {langOption.sample}
                            </div>
                          </div>
                          {active && (
                            <Check className="h-4 w-4 shrink-0" style={{ color: theme.name }} />
                          )}
                        </button>
                      );
                    })}
                  </div>
                </section>

                <div className="h-px bg-white/10" />

                <section className="space-y-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold text-white">
                        {fa ? "خلاقیت پاسخ (Temperature)" : "Response Creativity (Temperature)"}
                      </h3>
                      <p className="text-xs text-[#A9B4D2] mt-0.5">
                        {fa
                          ? "مقدار کمتر یعنی پاسخ دقیق‌تر و فنی‌تر؛ مقدار بیشتر یعنی لحن آزادتر."
                          : "Lower values stay focused and factual; higher values feel more playful."}
                      </p>
                    </div>
                    <span
                      className="font-mono text-sm font-bold tabular-nums"
                      style={{ color: theme.name }}
                    >
                      {settings.temperature.toFixed(2)}
                    </span>
                  </div>

                  <ThemedSlider
                    value={settings.temperature}
                    min={0}
                    max={1.4}
                    step={0.05}
                    accent={theme.main}
                    onChange={(val) => onUpdateSettings({ temperature: val })}
                  />

                  <div className="flex flex-wrap gap-2">
                    {[
                      { val: 0.25, label: fa ? "دقیق (0.25)" : "Precise (0.25)" },
                      { val: 0.7, label: fa ? "متعادل (0.70)" : "Balanced (0.70)" },
                      { val: 1.05, label: fa ? "خلاق (1.05)" : "Creative (1.05)" },
                    ].map((preset) => {
                      const active = Math.abs(settings.temperature - preset.val) < 0.03;
                      return (
                        <button
                          key={preset.val}
                          type="button"
                          onClick={() => onUpdateSettings({ temperature: preset.val })}
                          className="rounded-xl border px-3 py-1.5 text-xs font-medium transition whitespace-nowrap"
                          style={
                            active
                              ? {
                                  background: `${theme.main}2D`,
                                  borderColor: theme.main,
                                  color: "#ffffff",
                                }
                              : {
                                  background: "rgba(255,255,255,0.03)",
                                  borderColor: "rgba(255,255,255,0.12)",
                                  color: "#A9B4D2",
                                }
                          }
                        >
                          {preset.label}
                        </button>
                      );
                    })}
                  </div>
                </section>

                <div className="h-px bg-white/10" />

                <section className="divide-y divide-white/10 rounded-2xl border border-white/10 bg-white/[0.025]">
                  <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                    <div>
                      <div className="text-sm font-semibold text-white">
                        {fa ? "حالت هوشمند گفتگو (Active Mode)" : "Active Mode Detection"}
                      </div>
                      <div className="text-xs text-[#A9B4D2] mt-0.5">
                        {fa
                          ? "تشخیص خودکار سوالات فنی یا کاری برای دقت بالاتر"
                          : "Automatically shifts between Chat, Task, and Strict modes"}
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={settings.activeModes}
                      onChange={(next) => onUpdateSettings({ activeModes: next })}
                      accent={theme.main}
                      rtl={fa}
                    />
                  </div>

                  <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                    <div>
                      <div className="text-sm font-semibold text-white">
                        {fa ? "جستجوی زنده وب (Google Search)" : "Web Search Grounding"}
                      </div>
                      <div className="text-xs text-[#A9B4D2] mt-0.5">
                        {fa
                          ? "استفاده از جستجوی گوگل در مدل‌های Gemini برای اطلاعات به‌روز"
                          : "Grounds Gemini answers with live web results and source links"}
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={settings.webSearch}
                      onChange={(next) => onUpdateSettings({ webSearch: next })}
                      accent={theme.main}
                      rtl={fa}
                    />
                  </div>

                  <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                    <div className="min-w-0 flex-1">
                      <div className="text-sm font-semibold text-white">
                        {fa ? "خواندن خودکار پاسخ‌ها" : "Read Replies Aloud"}
                      </div>
                      <div className="text-xs text-[#A9B4D2] mt-0.5">
                        {fa
                          ? "پخش صوتی پاسخ دستیار از طریق مرورگر (Web Speech)"
                          : "Speaks assistant messages automatically using browser speech"}
                      </div>
                    </div>
                    <div className="flex items-center gap-3 shrink-0">
                      <button
                        type="button"
                        onClick={handleTestVoice}
                        className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-medium text-[#D8D0ED] transition hover:bg-white/10 hover:text-white whitespace-nowrap"
                      >
                        <Volume2 className="h-3.5 w-3.5" style={{ color: theme.name }} />
                        {fa ? "تست صدا" : "Test"}
                      </button>
                      <ToggleSwitch
                        checked={settings.speakReplies}
                        onChange={(next) => onUpdateSettings({ speakReplies: next })}
                        accent={theme.main}
                        rtl={fa}
                      />
                    </div>
                  </div>
                </section>
              </>
            )}

            {/* ==================== APPEARANCE TAB ==================== */}
            {tab === "appearance" && (
              <>
                {/* Live Mini Preview */}
                <section className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold text-white">
                      {fa ? "پیش‌نمایش زنده فضا" : "Live Atmosphere Preview"}
                    </h3>
                    <button
                      type="button"
                      onClick={handleResetAppearance}
                      className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-medium text-[#D8D0ED] transition hover:bg-white/10 hover:text-white whitespace-nowrap"
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      {fa ? "بازنشانی ظاهر" : "Reset"}
                    </button>
                  </div>

                  <div
                    className="relative overflow-hidden rounded-2xl border p-4"
                    style={{
                      backgroundColor: settings.appearance.backgroundColor,
                      borderColor: `${theme.main}66`,
                      boxShadow: `0 0 ${previewGlowPx}px ${theme.main}44`,
                      filter: `brightness(${settings.appearance.brightness}%)`,
                    }}
                  >
                    <div
                      className="pointer-events-none absolute inset-0 bg-cover bg-center opacity-55"
                      style={{ backgroundImage: `url("${activeCharacter.chatBackground}")` }}
                    />
                    <div
                      className="pointer-events-none absolute inset-0"
                      style={{
                        background: `radial-gradient(circle at 80% 20%, rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, 0.55), rgba(8, 4, 24, 0.86))`,
                      }}
                    />

                    <div
                      className="relative z-10 flex flex-col gap-2.5 rounded-2xl border p-3.5 backdrop-blur-xl"
                      style={{
                        background: `rgba(${theme.deep[0] + 4}, ${theme.deep[1] + 2}, ${theme.deep[2] + 8}, ${previewGlassAlpha})`,
                        borderColor: `${theme.main}55`,
                        boxShadow: `0 0 ${previewGlowPx}px ${theme.main}33`,
                      }}
                    >
                      <div className="flex items-center gap-2.5">
                        <img
                          src={activeCharacter.dashboardPortrait}
                          alt={activeCharacter.name}
                          className="h-8 w-8 rounded-full object-cover object-top border border-white/20"
                        />
                        <div
                          className="rounded-xl border px-3 py-2 text-xs text-white"
                          style={{
                            background: theme.bubble,
                            borderColor: `${theme.main}44`,
                          }}
                        >
                          {fa
                            ? "اینجا می‌تونی شفافیت شیشه و درخشش نئون رو زنده ببینی ✨"
                            : "Live glass depth & neon aura preview right here ✨"}
                        </div>
                      </div>
                      <div className="flex justify-end">
                        <div
                          className="rounded-xl border px-3 py-1.5 text-xs text-[#EAF2FF]"
                          style={{
                            background: "#1f1445",
                            borderColor: `${theme.main}44`,
                          }}
                        >
                          {fa ? "خیلی تمیز شد!" : "Looks super clean!"}
                        </div>
                      </div>
                    </div>
                  </div>
                </section>

                {/* Background Color Swatches */}
                <section className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold text-white">
                      {fa ? "رنگ پایه پس‌زمینه" : "Backdrop Base Tint"}
                    </h3>
                    <span className="font-mono text-xs text-[#A9B4D2] uppercase tabular-nums">
                      {settings.appearance.backgroundColor}
                    </span>
                  </div>
                  <div className="flex flex-wrap items-center gap-2.5">
                    {BG_SWATCHES.map((swatch) => {
                      const active =
                        settings.appearance.backgroundColor.toLowerCase() ===
                        swatch.hex.toLowerCase();
                      return (
                        <button
                          key={swatch.hex}
                          type="button"
                          onClick={() =>
                            onUpdateSettings({
                              appearance: { ...settings.appearance, backgroundColor: swatch.hex },
                            })
                          }
                          className="flex items-center gap-2 rounded-xl border px-3 py-2 text-xs font-medium text-white transition whitespace-nowrap"
                          style={{
                            background: active ? `${theme.main}26` : "rgba(255,255,255,0.03)",
                            borderColor: active ? theme.main : "rgba(255,255,255,0.12)",
                          }}
                        >
                          <span
                            className="h-4 w-4 rounded-full border border-white/25"
                            style={{ backgroundColor: swatch.hex }}
                          />
                          <span>{fa ? swatch.labelFa : swatch.label}</span>
                        </button>
                      );
                    })}

                    <label className="flex cursor-pointer items-center gap-2 rounded-xl border border-white/15 bg-white/[0.03] px-3 py-1.5 text-xs font-medium text-[#D8D0ED] hover:bg-white/10">
                      <input
                        type="color"
                        value={settings.appearance.backgroundColor}
                        onChange={(e) =>
                          onUpdateSettings({
                            appearance: {
                              ...settings.appearance,
                              backgroundColor: e.target.value,
                            },
                          })
                        }
                        className="h-5 w-6 cursor-pointer rounded border-0 bg-transparent p-0"
                      />
                      <span>{fa ? "رنگ دلخواه" : "Custom"}</span>
                    </label>
                  </div>
                </section>

                <div className="h-px bg-white/10" />

                {/* Sliders */}
                <section className="space-y-5">
                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-sm">
                      <span className="font-semibold text-white">
                        {fa ? "شفافیت شیشه‌ای پنل‌ها" : "Glass Panel Transparency"}
                      </span>
                      <span className="font-mono text-xs font-semibold tabular-nums text-[#35D9F2]">
                        {settings.appearance.transparency}%
                      </span>
                    </div>
                    <ThemedSlider
                      value={settings.appearance.transparency}
                      min={0}
                      max={80}
                      accent={theme.main}
                      onChange={(val) =>
                        onUpdateSettings({
                          appearance: { ...settings.appearance, transparency: val },
                        })
                      }
                    />
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-sm">
                      <span className="font-semibold text-white">
                        {fa ? "شدت درخشش نئون" : "Neon Glow Intensity"}
                      </span>
                      <span className="font-mono text-xs font-semibold tabular-nums text-[#35D9F2]">
                        {settings.appearance.glow}%
                      </span>
                    </div>
                    <ThemedSlider
                      value={settings.appearance.glow}
                      min={0}
                      max={100}
                      accent={theme.main}
                      onChange={(val) =>
                        onUpdateSettings({
                          appearance: { ...settings.appearance, glow: val },
                        })
                      }
                    />
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-sm">
                      <span className="font-semibold text-white">
                        {fa ? "روشنایی کلی محیط" : "Overall Brightness"}
                      </span>
                      <span className="font-mono text-xs font-semibold tabular-nums text-[#35D9F2]">
                        {settings.appearance.brightness}%
                      </span>
                    </div>
                    <ThemedSlider
                      value={settings.appearance.brightness}
                      min={60}
                      max={135}
                      accent={theme.main}
                      onChange={(val) =>
                        onUpdateSettings({
                          appearance: { ...settings.appearance, brightness: val },
                        })
                      }
                    />
                  </div>
                </section>
              </>
            )}

            {/* ==================== AI ROUTES TAB ==================== */}
            {tab === "routes" && (
              <>
                <section className="space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold text-white">
                        {fa ? "مسیر پیش‌فرض Google Gemini" : "Google Gemini (Server-Side)"}
                      </h3>
                      <p className="text-xs text-[#A9B4D2] mt-0.5">
                        {geminiConfigured
                          ? fa
                            ? "کلید GEMINI_API_KEY در سرور متصل و آماده استفاده است."
                            : "Connected via server-side GEMINI_API_KEY."
                          : fa
                            ? "کلید GEMINI_API_KEY در متغیرهای محیطی یافت نشد؛ می‌توانید یک مسیر سفارشی اضافه کنید."
                            : "GEMINI_API_KEY is not set in environment secrets; configure a custom route below."}
                      </p>
                    </div>
                    <div
                      className={`inline-flex items-center gap-1.5 text-xs font-semibold ${
                        geminiConfigured ? "text-emerald-300" : "text-amber-300"
                      }`}
                    >
                      {geminiConfigured ? (
                        <CheckCircle2 className="h-4 w-4" />
                      ) : (
                        <AlertTriangle className="h-4 w-4" />
                      )}
                      <span>
                        {geminiConfigured
                          ? fa
                            ? "آماده"
                            : "Connected"
                          : fa
                            ? "نیازمند کلید"
                            : "Key missing"}
                      </span>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    {GEMINI_MODELS.map((m) => {
                      const isActive =
                        settings.activeRouteId === "gemini-default" &&
                        settings.selectedModel === m.id;
                      return (
                        <button
                          key={m.id}
                          type="button"
                          onClick={() =>
                            onUpdateSettings({
                              selectedModel: m.id,
                              activeRouteId: "gemini-default",
                            })
                          }
                          className="flex flex-col justify-between gap-2 rounded-2xl border p-4 text-start transition"
                          style={
                            isActive
                              ? {
                                  background: `${theme.main}26`,
                                  borderColor: theme.main,
                                  boxShadow: `0 0 18px ${theme.main}22`,
                                }
                              : {
                                  background: "rgba(255,255,255,0.03)",
                                  borderColor: "rgba(255,255,255,0.10)",
                                }
                          }
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-sm font-bold text-white">
                              {fa ? m.titleFa : m.title}
                            </span>
                            {isActive && (
                              <Check className="h-4 w-4 shrink-0" style={{ color: theme.name }} />
                            )}
                          </div>
                          <p className="text-xs leading-relaxed text-[#A9B4D2]">
                            {fa ? m.descFa : m.desc}
                          </p>
                          <span className="font-mono text-[11px] text-white/50">{m.id}</span>
                        </button>
                      );
                    })}
                  </div>
                </section>

                <div className="h-px bg-white/10" />

                {/* Active Route Switcher */}
                <section className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold text-white">
                      {fa ? "مسیرهای سفارشی (OpenAI-Compatible)" : "Custom OpenAI-Compatible Routes"}
                    </h3>
                    <span className="text-xs text-[#8E9BC4] tabular-nums">
                      {settings.routes.length} {fa ? "مسیر" : "saved"}
                    </span>
                  </div>

                  {settings.routes.length > 0 && (
                    <div className="space-y-2">
                      {settings.routes.map((r) => {
                        const active = settings.activeRouteId === r.id;
                        return (
                          <div
                            key={r.id}
                            className="flex items-center justify-between gap-3 rounded-2xl border px-4 py-3 transition"
                            style={
                              active
                                ? {
                                    background: `${theme.main}24`,
                                    borderColor: theme.main,
                                  }
                                : {
                                    background: "rgba(255,255,255,0.03)",
                                    borderColor: "rgba(255,255,255,0.10)",
                                  }
                            }
                          >
                            <button
                              type="button"
                              onClick={() => onUpdateSettings({ activeRouteId: r.id })}
                              className="min-w-0 flex-1 text-start"
                            >
                              <div className="flex items-center gap-2">
                                <span className="text-sm font-semibold text-white truncate">
                                  {r.label}
                                </span>
                                {active && (
                                  <span
                                    className="text-xs font-semibold"
                                    style={{ color: theme.name }}
                                  >
                                    · {fa ? "فعال" : "Active"}
                                  </span>
                                )}
                              </div>
                              <div className="mt-0.5 truncate font-mono text-xs text-[#A9B4D2]">
                                {r.model} · {r.baseUrl}
                              </div>
                            </button>
                            <button
                              type="button"
                              onClick={() =>
                                onUpdateSettings({
                                  routes: settings.routes.filter((x) => x.id !== r.id),
                                  activeRouteId:
                                    settings.activeRouteId === r.id
                                      ? "gemini-default"
                                      : settings.activeRouteId,
                                })
                              }
                              aria-label={fa ? "حذف مسیر" : "Delete route"}
                              className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl text-rose-300 transition hover:bg-rose-500/20"
                            >
                              <Trash2 className="h-4 w-4" />
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  )}

                  {/* Quick Provider Presets */}
                  <form
                    onSubmit={handleAddRoute}
                    className="space-y-3 rounded-2xl border border-white/10 bg-white/[0.025] p-4"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-[#D8D0ED]">
                        {fa ? "افزودن مسیر جدید یا انتخاب آماده:" : "Add Route or Fill Preset:"}
                      </span>
                      <div className="flex flex-wrap gap-1.5">
                        {ROUTE_PRESETS.map((p) => (
                          <button
                            key={p.label}
                            type="button"
                            onClick={() => {
                              setNewRouteLabel(p.label);
                              setNewRouteBase(p.baseUrl);
                              setNewRouteModel(p.model);
                            }}
                            className="rounded-lg border border-white/15 bg-white/5 px-2.5 py-1 text-xs font-medium text-[#CBBCCF] transition hover:bg-white/10 hover:text-white whitespace-nowrap"
                          >
                            {p.label}
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <input
                        type="text"
                        value={newRouteLabel}
                        onChange={(e) => setNewRouteLabel(e.target.value)}
                        placeholder={fa ? "نام ارائه‌دهنده (مثلاً Groq)" : "Provider label (e.g. Groq)"}
                        className="h-10 rounded-xl border border-white/15 bg-black/25 px-3.5 text-xs text-white placeholder:text-white/40 outline-none focus:border-[#35D9F2]"
                      />
                      <input
                        type="text"
                        value={newRouteModel}
                        onChange={(e) => setNewRouteModel(e.target.value)}
                        placeholder={fa ? "شناسه مدل (Model ID)" : "Model ID"}
                        className="h-10 rounded-xl border border-white/15 bg-black/25 px-3.5 font-mono text-xs text-white placeholder:text-white/40 outline-none focus:border-[#35D9F2]"
                      />
                      <input
                        type="text"
                        value={newRouteBase}
                        onChange={(e) => setNewRouteBase(e.target.value)}
                        placeholder={fa ? "آدرس پایه (https://.../v1)" : "Base URL (https://.../v1)"}
                        className="h-10 rounded-xl border border-white/15 bg-black/25 px-3.5 font-mono text-xs text-white placeholder:text-white/40 outline-none focus:border-[#35D9F2]"
                      />
                      <div className="relative flex items-center">
                        <input
                          type={showRouteKey ? "text" : "password"}
                          value={newRouteKey}
                          onChange={(e) => setNewRouteKey(e.target.value)}
                          placeholder={fa ? "کلید API" : "API Key"}
                          className="h-10 w-full rounded-xl border border-white/15 bg-black/25 px-3.5 pe-10 font-mono text-xs text-white placeholder:text-white/40 outline-none focus:border-[#35D9F2]"
                        />
                        <button
                          type="button"
                          onClick={() => setShowRouteKey((s) => !s)}
                          aria-label={showRouteKey ? "Hide API key" : "Show API key"}
                          className="absolute end-2.5 rounded-lg p-1 text-white/50 hover:text-white"
                        >
                          {showRouteKey ? (
                            <EyeOff className="h-4 w-4" />
                          ) : (
                            <Eye className="h-4 w-4" />
                          )}
                        </button>
                      </div>
                    </div>

                    <div className="flex justify-end">
                      <button
                        type="submit"
                        className="inline-flex h-10 items-center gap-2 rounded-xl px-4 text-xs font-semibold text-white transition hover:brightness-110 whitespace-nowrap"
                        style={{ background: theme.main }}
                      >
                        <Plus className="h-4 w-4" />
                        {fa ? "ذخیره و فعال‌سازی مسیر" : "Add & Activate Route"}
                      </button>
                    </div>
                  </form>
                </section>
              </>
            )}

            {/* ==================== CHARACTERS TAB ==================== */}
            {tab === "characters" && (
              <>
                {/* Character Roster Strip */}
                <section className="space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">
                      {fa ? "انتخاب شخصیت برای ویرایش" : "Select Character"}
                    </h3>
                    <button
                      type="button"
                      onClick={() => setShowCreateChar((s) => !s)}
                      className="inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-semibold text-white transition hover:brightness-110 whitespace-nowrap"
                      style={{
                        background: showCreateChar ? theme.main : `${theme.main}26`,
                        borderColor: theme.main,
                      }}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      {fa
                        ? showCreateChar
                          ? "بستن فرم ساخت"
                          : "شخصیت جدید"
                        : showCreateChar
                          ? "Close Creator"
                          : "New Character"}
                    </button>
                  </div>

                  <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-4">
                    {characters.map((char) => {
                      const isEditing = char.id === editingCharacter.id && !showCreateChar;
                      const isActiveChat = char.id === activeCharacter.id;
                      return (
                        <button
                          key={char.id}
                          type="button"
                          onClick={() => {
                            setEditingCharId(char.id);
                            setShowCreateChar(false);
                          }}
                          className="flex items-center gap-2.5 rounded-2xl border p-2.5 text-start transition"
                          style={
                            isEditing
                              ? {
                                  background: `${char.theme.main}2A`,
                                  borderColor: char.theme.main,
                                  boxShadow: `0 0 16px ${char.theme.main}2A`,
                                }
                              : {
                                  background: "rgba(255,255,255,0.03)",
                                  borderColor: "rgba(255,255,255,0.10)",
                                }
                          }
                        >
                          <img
                            src={char.dashboardPortrait}
                            alt={char.name}
                            className="h-10 w-10 shrink-0 rounded-xl object-cover object-top border border-white/15"
                          />
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-sm font-semibold text-white">
                              {fa ? char.name_fa : char.name}
                            </div>
                            <div
                              className="truncate text-[11px]"
                              style={{ color: isActiveChat ? char.theme.name : "#8E9BC4" }}
                            >
                              {isActiveChat
                                ? fa
                                  ? "فعال در چت"
                                  : "Active in chat"
                                : fa
                                  ? char.subtitle_fa
                                  : char.subtitle_en}
                            </div>
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </section>

                {/* Create Custom Character Panel OR Selected Character Studio */}
                {showCreateChar ? (
                  <form
                    onSubmit={handleAddCharacter}
                    className="space-y-4 rounded-2xl border border-white/15 bg-white/[0.03] p-5"
                  >
                    <div className="flex items-center gap-2 text-sm font-bold text-white">
                      <Sparkles className="h-4 w-4" style={{ color: theme.name }} />
                      <span>{fa ? "ساخت همراه هوشمند جدید" : "Create Custom Companion"}</span>
                    </div>

                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <div className="space-y-1.5">
                        <label className="text-xs font-medium text-[#D8D0ED]">
                          {fa ? "نام شخصیت" : "Character Name"}
                        </label>
                        <input
                          type="text"
                          value={newCharName}
                          onChange={(e) => setNewCharName(e.target.value)}
                          placeholder={fa ? "مثلاً آوا" : "e.g. Nova"}
                          className="h-10 w-full rounded-xl border border-white/15 bg-black/25 px-3.5 text-sm text-white outline-none focus:border-[#35D9F2]"
                        />
                      </div>

                      <div className="space-y-1.5">
                        <label className="text-xs font-medium text-[#D8D0ED]">
                          {fa ? "توضیح کوتاه" : "Short Tagline"}
                        </label>
                        <input
                          type="text"
                          value={newCharDesc}
                          onChange={(e) => setNewCharDesc(e.target.value)}
                          placeholder={fa ? "مثلاً طراح بازی و هم‌صحبت شبانه" : "e.g. Late-night coding & sci-fi buddy"}
                          className="h-10 w-full rounded-xl border border-white/15 bg-black/25 px-3.5 text-sm text-white outline-none focus:border-[#35D9F2]"
                        />
                      </div>
                    </div>

                    <div className="space-y-2">
                      <label className="text-xs font-medium text-[#D8D0ED]">
                        {fa ? "تصویر و تم پایه" : "Visual Portrait Preset"}
                      </label>
                      <div className="flex flex-wrap gap-2.5">
                        {PORTRAIT_PRESETS.map((preset, idx) => (
                          <button
                            key={preset.id}
                            type="button"
                            onClick={() => setNewCharPresetIdx(idx)}
                            className="flex items-center gap-2 rounded-xl border px-3 py-1.5 text-xs font-medium text-white transition"
                            style={{
                              background:
                                newCharPresetIdx === idx
                                  ? `${theme.main}2D`
                                  : "rgba(255,255,255,0.03)",
                              borderColor:
                                newCharPresetIdx === idx ? theme.main : "rgba(255,255,255,0.12)",
                            }}
                          >
                            <img
                              src={preset.dashboardPortrait}
                              alt={preset.label}
                              className="h-6 w-6 rounded-full object-cover object-top"
                            />
                            <span>{fa ? preset.labelFa : preset.label}</span>
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="space-y-2">
                      <label className="text-xs font-medium text-[#D8D0ED]">
                        {fa ? "رنگ نئون شخصیت" : "Accent Color"}
                      </label>
                      <div className="flex flex-wrap items-center gap-2">
                        {CHAR_COLOR_SWATCHES.map((hex) => (
                          <button
                            key={hex}
                            type="button"
                            onClick={() => setNewCharColor(hex)}
                            className="h-7 w-7 rounded-full border-2 transition-transform hover:scale-110"
                            style={{
                              backgroundColor: hex,
                              borderColor:
                                newCharColor.toLowerCase() === hex.toLowerCase()
                                  ? "#ffffff"
                                  : "transparent",
                            }}
                          />
                        ))}
                        <input
                          type="color"
                          value={newCharColor}
                          onChange={(e) => setNewCharColor(e.target.value)}
                          className="h-7 w-10 cursor-pointer rounded border border-white/20 bg-transparent"
                        />
                      </div>
                    </div>

                    <div className="space-y-1.5">
                      <label className="text-xs font-medium text-[#D8D0ED]">
                        {fa ? "پرامپت و هویت شخصیت" : "System Prompt & Persona"}
                      </label>
                      <textarea
                        rows={3}
                        dir="auto"
                        value={newCharPrompt}
                        onChange={(e) => setNewCharPrompt(e.target.value)}
                        placeholder={
                          fa
                            ? "نحوه صحبت، علایق و رفتار شخصیت را بنویسید..."
                            : "Describe personality, tone, interests, and speaking style..."
                        }
                        className="w-full rounded-xl border border-white/15 bg-black/25 p-3 text-sm text-white outline-none focus:border-[#35D9F2]"
                      />
                    </div>

                    <div className="flex justify-end gap-2">
                      <button
                        type="button"
                        onClick={() => setShowCreateChar(false)}
                        className="h-10 rounded-xl border border-white/15 bg-white/5 px-4 text-xs font-semibold text-[#D8D0ED] hover:bg-white/10"
                      >
                        {fa ? "انصراف" : "Cancel"}
                      </button>
                      <button
                        type="submit"
                        className="inline-flex h-10 items-center gap-1.5 rounded-xl px-5 text-xs font-semibold text-white transition hover:brightness-110"
                        style={{ background: theme.main }}
                      >
                        <Plus className="h-4 w-4" />
                        {fa ? "ایجاد شخصیت" : "Create Character"}
                      </button>
                    </div>
                  </form>
                ) : (
                  <div className="space-y-5">
                    {/* Selected Character Banner */}
                    <div
                      className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border p-4"
                      style={{
                        background: `linear-gradient(135deg, ${editingCharacter.theme.main}1C, rgba(255,255,255,0.02))`,
                        borderColor: `${editingCharacter.theme.main}55`,
                      }}
                    >
                      <div className="flex items-center gap-3.5 min-w-0">
                        <img
                          src={editingCharacter.dashboardPortrait}
                          alt={editingCharacter.name}
                          className="h-14 w-14 shrink-0 rounded-2xl object-cover object-top border"
                          style={{ borderColor: `${editingCharacter.theme.main}88` }}
                        />
                        <div className="min-w-0">
                          <div className="text-base font-bold text-white truncate">
                            {fa ? editingCharacter.name_fa : editingCharacter.name}
                          </div>
                          <div className="text-xs text-[#C9B8F5] truncate">
                            {fa ? editingCharacter.subtitle_fa : editingCharacter.subtitle_en}
                          </div>
                          <p className="mt-1 text-xs text-[#A9B4D2] line-clamp-2">
                            {fa ? editingCharacter.description : editingCharacter.description_en}
                          </p>
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-2 shrink-0">
                        {editingCharacter.id !== activeCharacter.id && (
                          <button
                            type="button"
                            onClick={() => onSelectCharacter(editingCharacter.id)}
                            className="inline-flex h-9 items-center gap-1.5 rounded-xl px-3.5 text-xs font-semibold text-white transition hover:brightness-110 whitespace-nowrap"
                            style={{ background: editingCharacter.theme.main }}
                          >
                            <Globe className="h-3.5 w-3.5" />
                            {fa ? "فعال کردن در چت" : "Activate in Chat"}
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => handleResetTraits(editingCharacter)}
                          className="inline-flex h-9 items-center gap-1.5 rounded-xl border border-white/15 bg-white/5 px-3 text-xs font-medium text-[#D8D0ED] transition hover:bg-white/10 whitespace-nowrap"
                        >
                          <RotateCcw className="h-3.5 w-3.5" />
                          {fa ? "ریست ویژگی‌ها" : "Reset Traits"}
                        </button>
                        {!editingCharacter.builtIn && (
                          <button
                            type="button"
                            onClick={() => {
                              onDeleteCharacter(editingCharacter.id);
                              setEditingCharId("kira");
                            }}
                            className="inline-flex h-9 items-center gap-1.5 rounded-xl border border-rose-400/30 bg-rose-500/15 px-3 text-xs font-medium text-rose-200 transition hover:bg-rose-500/25 whitespace-nowrap"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            {fa ? "حذف" : "Delete"}
                          </button>
                        )}
                      </div>
                    </div>

                    {/* Custom Tone Notes */}
                    <div className="space-y-2">
                      <label className="block text-sm font-semibold text-white">
                        {fa ? "یادداشت‌های تکمیلی لحن و شخصیت" : "Extra Personality & Tone Notes"}
                      </label>
                      <textarea
                        rows={3}
                        dir="auto"
                        value={editingCharacter.notes}
                        onChange={(e) =>
                          onUpdateCharacter(editingCharacter.id, { notes: e.target.value })
                        }
                        placeholder={
                          fa
                            ? "نکات دلخواه درباره لحن، شوخی‌ها یا موضوعات مورد علاقه این شخصیت..."
                            : "Optional custom notes refining tone, humor, or favorite topics..."
                        }
                        className="w-full rounded-2xl border border-white/15 bg-black/25 p-3.5 text-sm text-white placeholder:text-white/40 outline-none focus:border-[#35D9F2]"
                      />
                    </div>

                    {/* 10 Temperament Traits */}
                    <div className="space-y-3">
                      <h4 className="text-sm font-semibold text-white">
                        {fa ? "تنظیم دقیق ویژگی‌های رفتاری" : "Temperament & Behavioral Sliders"}
                      </h4>
                      <div className="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
                        {(Object.keys(BASE_TRAITS) as (keyof CharacterTraits)[]).map(
                          (traitKey) => (
                            <div key={traitKey} className="space-y-1.5">
                              <div className="flex items-center justify-between text-xs">
                                <span className="font-medium text-[#E6E0F8]">
                                  {fa ? TRAIT_LABELS[traitKey].fa : TRAIT_LABELS[traitKey].en}
                                </span>
                                <span
                                  className="font-mono font-semibold tabular-nums"
                                  style={{ color: editingCharacter.theme.name }}
                                >
                                  {Math.round(editingCharacter.traits[traitKey] * 100)}%
                                </span>
                              </div>
                              <ThemedSlider
                                value={editingCharacter.traits[traitKey]}
                                min={0}
                                max={1}
                                step={0.02}
                                accent={editingCharacter.theme.main}
                                onChange={(val) =>
                                  onUpdateCharacter(editingCharacter.id, {
                                    traits: {
                                      ...editingCharacter.traits,
                                      [traitKey]: val,
                                    },
                                  })
                                }
                              />
                            </div>
                          )
                        )}
                      </div>
                    </div>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
