import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

export type Locale = "fa" | "en";
const messages = {
  fa: {
    appName: "کیرا", chat: "گفت‌وگو", memories: "حافظه", voice: "صدا", settings: "تنظیمات",
    welcome: "خوش برگشتی", composerPlaceholder: "پیامت را برای کیرا بنویس...",
    send: "ارسال", ready: "آماده‌به‌کار", mood: "حال‌وهوا", focus: "تمرکز"
  },
  en: {
    appName: "Kira", chat: "Chat", memories: "Memories", voice: "Voice", settings: "Settings",
    welcome: "Welcome back", composerPlaceholder: "Write a message to Kira...",
    send: "Send", ready: "Ready", mood: "Mood", focus: "Focus"
  }
} as const;

type MessageKey = keyof typeof messages.en;
interface I18nValue { locale: Locale; direction: "rtl" | "ltr"; setLocale: (locale: Locale) => void; t: (key: MessageKey) => string }
const I18nContext = createContext<I18nValue | null>(null);

export type FontScale = 100 | 110 | 125 | 150;

export function I18nProvider({ children, initialLocale = "fa", highContrast = false, reduceTransparency = false, fontScale = 100 }: { children: ReactNode; initialLocale?: Locale; highContrast?: boolean; reduceTransparency?: boolean; fontScale?: FontScale }) {
  const [locale, setLocale] = useState<Locale>(initialLocale);
  useEffect(() => {
    const root = document.documentElement;
    const previous = { lang: root.getAttribute("lang"), dir: root.getAttribute("dir"), fontSize: root.style.fontSize };
    root.lang = locale;
    root.dir = locale === "fa" ? "rtl" : "ltr";
    root.style.fontSize = `${fontScale}%`;
    return () => {
      if (previous.lang === null) root.removeAttribute("lang"); else root.setAttribute("lang", previous.lang);
      if (previous.dir === null) root.removeAttribute("dir"); else root.setAttribute("dir", previous.dir);
      root.style.fontSize = previous.fontSize;
    };
  }, [locale, fontScale]);
  const value = useMemo<I18nValue>(() => ({
    locale,
    direction: locale === "fa" ? "rtl" : "ltr",
    setLocale,
    t: key => messages[locale][key]
  }), [locale]);
  return <I18nContext.Provider value={value}><div lang={locale} dir={value.direction} data-kira-locale={locale} data-kira-contrast={highContrast ? "high" : "normal"} data-kira-reduce-transparency={reduceTransparency ? "true" : "false"}>{children}</div></I18nContext.Provider>;
}

export function useI18n(): I18nValue {
  const value = useContext(I18nContext);
  if (!value) throw new Error("useI18n must be used inside I18nProvider");
  return value;
}
