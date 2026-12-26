import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

export type Locale = "fa" | "en";
export type FontScale = 100 | 110 | 125 | 150;
const messages = {
  fa: {
    appName: "ای‌وان", chat: "گفت‌وگو", memories: "حافظه", voice: "صدا", settings: "تنظیمات",
    welcome: "خوش برگشتی", composerPlaceholder: "پیامت را برای ای‌وان بنویس...",
    send: "ارسال", ready: "آماده‌به‌کار", mood: "حال‌وهوا", focus: "تمرکز"
  },
  en: {
    appName: "AOne", chat: "Chat", memories: "Memories", voice: "Voice", settings: "Settings",
    welcome: "Welcome back", composerPlaceholder: "Write a message to AOne...",
    send: "Send", ready: "Ready", mood: "Mood", focus: "Focus"
  }
} as const;

type MessageKey = keyof typeof messages.en;
interface I18nValue {
  locale: Locale;
  direction: "rtl" | "ltr";
  setLocale: (locale: Locale) => void;
  t: (key: MessageKey) => string;
  highContrast: boolean;
  setHighContrast: (enabled: boolean) => void;
  reduceTransparency: boolean;
  setReduceTransparency: (enabled: boolean) => void;
  reduceMotion: boolean;
  setReduceMotion: (enabled: boolean) => void;
  fontScale: FontScale;
  setFontScale: (scale: FontScale) => void;
}
const I18nContext = createContext<I18nValue | null>(null);

type I18nProviderProps = {
  children: ReactNode;
  initialLocale?: Locale;
  highContrast?: boolean;
  reduceTransparency?: boolean;
  reduceMotion?: boolean;
  fontScale?: FontScale;
};

export function I18nProvider({
  children,
  initialLocale = "en",
  highContrast: initialHighContrast,
  reduceTransparency: initialReduceTransparency,
  reduceMotion: initialReduceMotion,
  fontScale: initialFontScale
}: I18nProviderProps) {
  const [locale, setLocale] = useState<Locale>(initialLocale);
  const [highContrast, setHighContrast] = useState(initialHighContrast ?? false);
  const [reduceTransparency, setReduceTransparency] = useState(initialReduceTransparency ?? false);
  const [reduceMotion, setReduceMotion] = useState(initialReduceMotion ?? false);
  const [fontScale, setFontScale] = useState<FontScale>(initialFontScale ?? 100);

  useEffect(() => { if (initialHighContrast !== undefined) setHighContrast(initialHighContrast); }, [initialHighContrast]);
  useEffect(() => { if (initialReduceTransparency !== undefined) setReduceTransparency(initialReduceTransparency); }, [initialReduceTransparency]);
  useEffect(() => { if (initialReduceMotion !== undefined) setReduceMotion(initialReduceMotion); }, [initialReduceMotion]);
  useEffect(() => { if (initialFontScale !== undefined) setFontScale(initialFontScale); }, [initialFontScale]);

  useEffect(() => {
    const root = document.documentElement;
    const attributes = ["lang", "dir", "data-aone-contrast", "data-aone-reduce-transparency", "data-aone-reduce-motion"] as const;
    const previous = Object.fromEntries(attributes.map(name => [name, root.getAttribute(name)])) as Record<typeof attributes[number], string | null>;
    const previousFontSize = root.style.fontSize;

    root.lang = locale;
    root.dir = locale === "fa" ? "rtl" : "ltr";
    root.setAttribute("data-aone-contrast", highContrast ? "high" : "normal");
    root.setAttribute("data-aone-reduce-transparency", String(reduceTransparency));
    root.setAttribute("data-aone-reduce-motion", String(reduceMotion));
    root.style.fontSize = `${fontScale}%`;

    return () => {
      for (const name of attributes) {
        const value = previous[name];
        if (value === null) root.removeAttribute(name);
        else root.setAttribute(name, value);
      }
      root.style.fontSize = previousFontSize;
    };
  }, [locale, highContrast, reduceTransparency, reduceMotion, fontScale]);

  const direction = locale === "fa" ? "rtl" : "ltr";
  const value = useMemo<I18nValue>(() => ({
    locale,
    direction,
    setLocale,
    t: key => messages[locale][key],
    highContrast,
    setHighContrast,
    reduceTransparency,
    setReduceTransparency,
    reduceMotion,
    setReduceMotion,
    fontScale,
    setFontScale
  }), [locale, direction, highContrast, reduceTransparency, reduceMotion, fontScale]);

  return <I18nContext.Provider value={value}>
    <div lang={locale} dir={direction} data-aone-locale={locale}
      data-aone-contrast={highContrast ? "high" : "normal"}
      data-aone-reduce-transparency={String(reduceTransparency)}
      data-aone-reduce-motion={String(reduceMotion)}>
      {children}
    </div>
  </I18nContext.Provider>;
}

export function useI18n(): I18nValue {
  const value = useContext(I18nContext);
  if (!value) throw new Error("useI18n must be used inside I18nProvider");
  return value;
}
