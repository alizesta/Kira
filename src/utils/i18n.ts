import type { UiLang } from "../types/kira.ts";

export function greetingText(lang: UiLang, hour = new Date().getHours()): string {
  const part =
    hour >= 5 && hour < 12
      ? "morning"
      : hour >= 12 && hour < 17
        ? "afternoon"
        : hour >= 17 && hour < 22
          ? "evening"
          : "night";

  if (lang === "fa") {
    const map = {
      morning: "صبح بخیر",
      afternoon: "ظهر بخیر",
      evening: "عصر بخیر",
      night: "شب بخیر",
    };
    return `${map[part]}، عزیزم`;
  }
  const map = {
    morning: "Good morning",
    afternoon: "Good afternoon",
    evening: "Good evening",
    night: "Good night",
  };
  return `${map[part]}, darling`;
}

export const TEXT = {
  en: {
    brandSub: "Your AI Companion",
    navChat: "Chat",
    navJournal: "AIWU",
    navCall: "Voice Call",
    navMemories: "Memories",
    navSettings: "Settings",
    conversations: "Conversations",
    newChat: "New chat",
    quickPeople: "Quick People",
    online: "Online",
    greetingSub: "Hope your day was kind to you.",
    today: "Today",
    moodTitle: (name: string) => `${name}'s Mood`,
    energy: "Energy",
    call: "Call",
    endCall: "End",
    voice: "Voice",
    surprise: "Surprise",
    quote: "You don't have to be perfect to be important to me.",
    isTyping: (name: string) => `${name} is typing…`,
    inputPlaceholder: (name: string) => `Message ${name}... (Enter to send, Shift+Enter for newline)`,
    webSearch: "Web Search",
    activeModes: "Active Mode",
    readAloud: "Read Aloud",
    pin: "Pin",
    unpin: "Unpin",
    rename: "Rename",
    delete: "Delete",
    copy: "Copy",
    copied: "Copied",
    regenerate: "Regenerate",
    sources: "Sources",
    listening: "Listening... speak now",
    voiceUnsupported: "Speech recognition is not supported in this browser.",
    emptyTitle: (name: string) => `Start a conversation with ${name}`,
    emptyHint: "Ask anything, attach an image or file, or just chat.",
  },
  fa: {
    brandSub: "دستیار هوشمند تو",
    navChat: "گفتگو",
    navJournal: "AIWU",
    navCall: "تماس صوتی",
    navMemories: "خاطرات",
    navSettings: "تنظیمات",
    conversations: "گفتگوها",
    newChat: "چت جدید",
    quickPeople: "افراد سریع",
    online: "آنلاین",
    greetingSub: "امیدوارم روزت مهربان بوده باشه.",
    today: "امروز",
    moodTitle: (name: string) => `حال ${name}`,
    energy: "انرژی",
    call: "تماس",
    endCall: "پایان",
    voice: "صدا",
    surprise: "سورپرایز",
    quote: "لازم نیست بی‌نقص باشی تا برام مهم باشی.",
    isTyping: (name: string) => `${name} در حال نوشتن است…`,
    inputPlaceholder: (name: string) => `پیام به ${name}... (Enter ارسال، Shift+Enter خط جدید)`,
    webSearch: "جستجوی وب",
    activeModes: "حالت هوشمند",
    readAloud: "خواندن صوتی",
    pin: "پین کردن",
    unpin: "برداشتن پین",
    rename: "تغییر نام",
    delete: "حذف",
    copy: "کپی",
    copied: "کپی شد",
    regenerate: "تولید مجدد",
    sources: "منابع",
    listening: "در حال شنیدن... صحبت کن",
    voiceUnsupported: "تشخیص گفتار در این مرورگر پشتیبانی نمی‌شود.",
    emptyTitle: (name: string) => `گفتگو با ${name} را شروع کن`,
    emptyHint: "هر سوالی داری بپرس، عکس یا فایل بفرست، یا فقط گپ بزن.",
  },
};
