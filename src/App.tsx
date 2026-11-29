import { useEffect, useMemo, useRef, useState } from "react";
import {
  BookOpen,
  Check,
  Copy,
  ExternalLink,
  Gift,
  Globe,
  Heart,
  Menu,
  MessageSquare,
  Mic,
  MicOff,
  MoreVertical,
  Paperclip,
  Pencil,
  Phone,
  Pin,
  Plus,
  RefreshCw,
  Send,
  Settings,
  Smile,
  Sparkles,
  Square,
  Trash2,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { BUILTIN_CHARACTERS, SURPRISES } from "./data/characters.ts";
import { greetingText, TEXT } from "./utils/i18n.ts";
import { MoodSparkline } from "./components/MoodSparkline.tsx";
import { MarkdownMessage } from "./components/MarkdownMessage.tsx";
import { NewsFeedPanel } from "./components/NewsFeedPanel.tsx";
import { MemoriesModal } from "./components/MemoriesModal.tsx";
import { SettingsModal } from "./components/SettingsModal.tsx";
import type {
  AppSettings,
  AttachmentItem,
  CharacterProfile,
  ChatMessage,
  Conversation,
  MemoryItem,
  ModeName,
  MoodState,
} from "./types/kira.ts";

const STORAGE_KEYS = {
  settings: "kira_web_settings_v1",
  characters: "kira_web_characters_v1",
  conversations: "kira_web_conversations_v1",
  activeConvByChar: "kira_web_active_conv_v1",
  memories: "kira_web_memories_v1",
  moods: "kira_web_moods_v1",
};

const DEFAULT_SETTINGS: AppSettings = {
  uiLang: "en",
  activeCharacterId: "kira",
  temperature: 0.7,
  webSearch: true,
  speakReplies: false,
  activeModes: true,
  appearance: {
    backgroundColor: "#0A0A1C",
    brightness: 100,
    glow: 58,
    transparency: 28,
  },
  selectedModel: "gemini-4-hydrogen",
  routes: [],
  activeRouteId: "gemini-default",
};

const DEFAULT_MOOD: MoodState = {
  scores: { playful: 24, affectionate: 18, curious: 14 },
  behaviorScores: { playful: 22, affectionate: 20, cheerful: 14 },
  energy: 78,
  updated: Date.now() / 1000,
  lastChat: Date.now() / 1000,
  userStates: [],
  awayHours: 0,
  dominantEmotion: "playful",
  intensity: 24,
  dominantBehavior: "playful",
  energyLabel: "active",
};

const QUICK_EMOJIS = ["✨", "💜", "😏", "😂", "🔥", "❤️", "🥺", "👀", "☕", "🎮", "💻", "🫶"];

function loadJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function formatClock(iso: string): string {
  try {
    return new Date(iso).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  } catch {
    return "";
  }
}

function speakText(text: string, lang: string) {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
  try {
    window.speechSynthesis.cancel();
    const utter = new SpeechSynthesisUtterance(text);
    const hasPersian = /[\u0600-\u06FF]/.test(text);
    utter.lang = hasPersian ? "fa-IR" : lang === "fa" ? "fa-IR" : "en-US";
    utter.rate = 1.02;
    window.speechSynthesis.speak(utter);
  } catch {
    // ignore speech synthesis errors
  }
}

export function App() {
  const [settings, setSettings] = useState<AppSettings>(() => ({
    ...DEFAULT_SETTINGS,
    ...loadJson<Partial<AppSettings>>(STORAGE_KEYS.settings, {}),
  }));

  const [characters, setCharacters] = useState<CharacterProfile[]>(() => {
    const saved = loadJson<CharacterProfile[]>(STORAGE_KEYS.characters, []);
    if (!Array.isArray(saved) || saved.length === 0) return BUILTIN_CHARACTERS;
    const merged = BUILTIN_CHARACTERS.map((b) => {
      const match = saved.find((s) => s.id === b.id);
      return match ? { ...b, notes: match.notes ?? b.notes, traits: match.traits ?? b.traits } : b;
    });
    const custom = saved.filter((s) => !s.builtIn);
    return [...merged, ...custom];
  });

  const [conversations, setConversations] = useState<Conversation[]>(() =>
    loadJson<Conversation[]>(STORAGE_KEYS.conversations, [])
  );
  const [activeConvByChar, setActiveConvByChar] = useState<Record<string, string>>(() =>
    loadJson<Record<string, string>>(STORAGE_KEYS.activeConvByChar, {})
  );
  const [memories, setMemories] = useState<MemoryItem[]>(() =>
    loadJson<MemoryItem[]>(STORAGE_KEYS.memories, [])
  );
  const [moods, setMoods] = useState<Record<string, MoodState>>(() =>
    loadJson<Record<string, MoodState>>(STORAGE_KEYS.moods, {})
  );

  const [centerView, setCenterView] = useState<"chat" | "journal">("chat");
  const [input, setInput] = useState("");
  const [attachments, setAttachments] = useState<AttachmentItem[]>([]);
  const [isGenerating, setIsGenerating] = useState(false);
  const [lastMode, setLastMode] = useState<ModeName>("chat");
  const [errorBanner, setErrorBanner] = useState("");
  const [showTray, setShowTray] = useState(false);
  const [showEmoji, setShowEmoji] = useState(false);
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const [memoriesOpen, setMemoriesOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [geminiConfigured, setGeminiConfigured] = useState(true);
  const [convMenuId, setConvMenuId] = useState<string | null>(null);
  const [renamingConvId, setRenamingConvId] = useState<string | null>(null);
  const [renameText, setRenameText] = useState("");
  const [copiedMsgId, setCopiedMsgId] = useState<string | null>(null);
  const [isListening, setIsListening] = useState(false);
  const [typingDot, setTypingDot] = useState(0);

  const surpriseBagRef = useRef<Record<string, string[]>>({});
  const abortRef = useRef<AbortController | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const chatEndRef = useRef<HTMLDivElement | null>(null);
  const recognitionRef = useRef<{ stop: () => void } | null>(null);

  const activeCharacter = useMemo(
    () => characters.find((c) => c.id === settings.activeCharacterId) || characters[0],
    [characters, settings.activeCharacterId]
  );

  const activeMood = moods[activeCharacter.id] || DEFAULT_MOOD;
  const t = TEXT[settings.uiLang];
  const fa = settings.uiLang === "fa";

  const charConversations = useMemo(() => {
    return conversations
      .filter((c) => c.characterId === activeCharacter.id)
      .sort((a, b) => {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
        return new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime();
      });
  }, [conversations, activeCharacter.id]);

  const activeConversation = useMemo(() => {
    const cid = activeConvByChar[activeCharacter.id];
    return charConversations.find((c) => c.id === cid) || charConversations[0] || null;
  }, [charConversations, activeConvByChar, activeCharacter.id]);

  // Persist state
  useEffect(() => {
    localStorage.setItem(STORAGE_KEYS.settings, JSON.stringify(settings));
  }, [settings]);
  useEffect(() => {
    localStorage.setItem(STORAGE_KEYS.characters, JSON.stringify(characters));
  }, [characters]);
  useEffect(() => {
    localStorage.setItem(STORAGE_KEYS.conversations, JSON.stringify(conversations));
  }, [conversations]);
  useEffect(() => {
    localStorage.setItem(STORAGE_KEYS.activeConvByChar, JSON.stringify(activeConvByChar));
  }, [activeConvByChar]);
  useEffect(() => {
    localStorage.setItem(STORAGE_KEYS.memories, JSON.stringify(memories));
  }, [memories]);
  useEffect(() => {
    localStorage.setItem(STORAGE_KEYS.moods, JSON.stringify(moods));
  }, [moods]);

  useEffect(() => {
    fetch("/api/health")
      .then((r) => r.json())
      .then((data: { geminiConfigured?: boolean }) => {
        if (typeof data.geminiConfigured === "boolean") {
          setGeminiConfigured(data.geminiConfigured);
        }
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    chatEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [activeConversation?.messages.length, isGenerating, centerView]);

  useEffect(() => {
    if (!isGenerating) return;
    const timer = setInterval(() => setTypingDot((d) => (d + 1) % 3), 380);
    return () => clearInterval(timer);
  }, [isGenerating]);

  const ensureConversation = (charId: string): string => {
    const existingId = activeConvByChar[charId];
    if (existingId && conversations.some((c) => c.id === existingId && c.characterId === charId)) {
      return existingId;
    }
    const first = conversations.find((c) => c.characterId === charId);
    if (first) {
      setActiveConvByChar((prev) => ({ ...prev, [charId]: first.id }));
      return first.id;
    }
    const newId = `conv-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
    const now = new Date().toISOString();
    const conv: Conversation = {
      id: newId,
      characterId: charId,
      title: fa ? "گفتگوی جدید" : "New chat",
      pinned: false,
      createdAt: now,
      updatedAt: now,
      messages: [],
    };
    setConversations((prev) => [conv, ...prev]);
    setActiveConvByChar((prev) => ({ ...prev, [charId]: newId }));
    return newId;
  };

  const createNewChat = () => {
    const newId = `conv-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
    const now = new Date().toISOString();
    const conv: Conversation = {
      id: newId,
      characterId: activeCharacter.id,
      title: fa ? "گفتگوی جدید" : "New chat",
      pinned: false,
      createdAt: now,
      updatedAt: now,
      messages: [],
    };
    setConversations((prev) => [conv, ...prev]);
    setActiveConvByChar((prev) => ({ ...prev, [activeCharacter.id]: newId }));
    setCenterView("chat");
  };

  const appendMessages = (convId: string, newMsgs: ChatMessage[], autoTitle?: string) => {
    const now = new Date().toISOString();
    setConversations((prev) =>
      prev.map((c) => {
        if (c.id !== convId) return c;
        const shouldRetitle =
          autoTitle && (c.messages.length === 0 || c.title === "New chat" || c.title === "گفتگوی جدید");
        return {
          ...c,
          title: shouldRetitle ? autoTitle.slice(0, 38) : c.title,
          updatedAt: now,
          messages: [...c.messages, ...newMsgs],
        };
      })
    );
  };

  const handleFilesSelected = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    const loaded: AttachmentItem[] = [];
    for (const file of Array.from(files).slice(0, 4)) {
      if (file.type.startsWith("image/")) {
        const dataUrl = await new Promise<string>((resolve) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result || ""));
          reader.readAsDataURL(file);
        });
        const base64 = dataUrl.split(",")[1] || "";
        loaded.push({
          id: `att-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
          name: file.name,
          mimeType: file.type,
          kind: "image",
          dataUrl,
          base64,
          size: file.size,
        });
      } else {
        const textContent = (await file.text()).slice(0, 18000);
        loaded.push({
          id: `att-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
          name: file.name,
          mimeType: file.type || "text/plain",
          kind: "text",
          textContent,
          size: file.size,
        });
      }
    }
    setAttachments((prev) => [...prev, ...loaded].slice(0, 4));
  };

  const sendMessage = async (overrideText?: string, regenerateFromConvId?: string) => {
    const textToSend = (overrideText ?? input).trim();
    const attsToSend = overrideText !== undefined ? [] : attachments;
    if ((!textToSend && attsToSend.length === 0) || isGenerating) return;

    setErrorBanner("");
    setShowEmoji(false);

    const char = activeCharacter;
    const convId = regenerateFromConvId || ensureConversation(char.id);
    const existingConv = conversations.find((c) => c.id === convId);
    const historyForApi = existingConv ? existingConv.messages : [];

    if (overrideText === undefined) {
      const userMsg: ChatMessage = {
        id: `msg-${Date.now()}-u`,
        role: "user",
        content: textToSend,
        timestamp: new Date().toISOString(),
        attachments: attsToSend.length > 0 ? attsToSend : undefined,
      };
      appendMessages(convId, [userMsg], textToSend || attsToSend[0]?.name);
      setInput("");
      setAttachments([]);
    }

    setIsGenerating(true);
    const controller = new AbortController();
    abortRef.current = controller;

    try {
      const activeRoute =
        settings.activeRouteId !== "gemini-default"
          ? settings.routes.find((r) => r.id === settings.activeRouteId)
          : undefined;

      const resp = await fetch("/api/chat", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        signal: controller.signal,
        body: JSON.stringify({
          character: char,
          history: historyForApi,
          userText: textToSend,
          attachments: attsToSend,
          mood: moods[char.id] || DEFAULT_MOOD,
          memories: memories.filter((m) => m.characterId === char.id),
          temperature: settings.temperature,
          webSearch: settings.webSearch,
          activeModes: settings.activeModes,
          model: settings.selectedModel,
          route: activeRoute,
        }),
      });

      const data = (await resp.json()) as {
        reply?: string;
        emotion?: string;
        intensity?: number;
        mode?: ModeName;
        mood?: MoodState;
        sources?: { title: string; url: string }[];
        modelUsed?: string;
        error?: string;
      };

      if (!resp.ok || data.error) {
        throw new Error(data.error || `Request failed (${resp.status})`);
      }

      if (data.mood) {
        setMoods((prev) => ({ ...prev, [char.id]: data.mood! }));
      }
      if (data.mode) {
        setLastMode(data.mode);
      }

      const assistantMsg: ChatMessage = {
        id: `msg-${Date.now()}-a`,
        role: "assistant",
        content: data.reply || "",
        timestamp: new Date().toISOString(),
        emotion: data.emotion,
        intensity: data.intensity,
        mode: data.mode,
        sources: data.sources,
        modelUsed: data.modelUsed,
      };
      appendMessages(convId, [assistantMsg]);

      if (settings.speakReplies && assistantMsg.content) {
        speakText(assistantMsg.content, settings.uiLang);
      }
    } catch (err) {
      if ((err as Error).name !== "AbortError") {
        setErrorBanner(err instanceof Error ? err.message : "Could not generate reply.");
      }
    } finally {
      setIsGenerating(false);
      abortRef.current = null;
    }
  };

  const handleRegenerate = async () => {
    if (!activeConversation || isGenerating) return;
    const msgs = [...activeConversation.messages];
    if (msgs.length === 0) return;
    while (msgs.length > 0 && msgs[msgs.length - 1].role === "assistant") {
      msgs.pop();
    }
    const lastUser = msgs[msgs.length - 1];
    if (!lastUser || lastUser.role !== "user") return;
    const historyBefore = msgs.slice(0, -1);
    setConversations((prev) =>
      prev.map((c) => (c.id === activeConversation.id ? { ...c, messages: msgs } : c))
    );

    setIsGenerating(true);
    setErrorBanner("");
    const controller = new AbortController();
    abortRef.current = controller;
    try {
      const activeRoute =
        settings.activeRouteId !== "gemini-default"
          ? settings.routes.find((r) => r.id === settings.activeRouteId)
          : undefined;
      const resp = await fetch("/api/chat", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        signal: controller.signal,
        body: JSON.stringify({
          character: activeCharacter,
          history: historyBefore,
          userText: lastUser.content,
          attachments: lastUser.attachments || [],
          mood: moods[activeCharacter.id] || DEFAULT_MOOD,
          memories: memories.filter((m) => m.characterId === activeCharacter.id),
          temperature: settings.temperature,
          webSearch: settings.webSearch,
          activeModes: settings.activeModes,
          model: settings.selectedModel,
          route: activeRoute,
        }),
      });
      const data = await resp.json();
      if (!resp.ok || data.error) throw new Error(data.error || "Regenerate failed");
      if (data.mood) setMoods((prev) => ({ ...prev, [activeCharacter.id]: data.mood }));
      appendMessages(activeConversation.id, [
        {
          id: `msg-${Date.now()}-a`,
          role: "assistant",
          content: data.reply || "",
          timestamp: new Date().toISOString(),
          emotion: data.emotion,
          intensity: data.intensity,
          mode: data.mode,
          sources: data.sources,
          modelUsed: data.modelUsed,
        },
      ]);
    } catch (err) {
      if ((err as Error).name !== "AbortError") {
        setErrorBanner(err instanceof Error ? err.message : "Regenerate failed.");
      }
    } finally {
      setIsGenerating(false);
      abortRef.current = null;
    }
  };

  const triggerSurprise = () => {
    const key = fa ? "fa" : "en";
    let bag = surpriseBagRef.current[key];
    if (!bag || bag.length === 0) {
      bag = [...SURPRISES[key]].sort(() => Math.random() - 0.5);
      surpriseBagRef.current[key] = bag;
    }
    const line = bag.pop()!;
    const convId = ensureConversation(activeCharacter.id);
    appendMessages(convId, [
      {
        id: `msg-${Date.now()}-s`,
        role: "assistant",
        content: line,
        timestamp: new Date().toISOString(),
        emotion: "playful",
        intensity: 60,
      },
    ]);
    setCenterView("chat");
  };

  const toggleVoiceCall = () => {
    if (isListening) {
      recognitionRef.current?.stop();
      setIsListening(false);
      return;
    }
    const SpeechRec =
      (window as unknown as { SpeechRecognition?: unknown; webkitSpeechRecognition?: unknown })
        .SpeechRecognition ||
      (window as unknown as { webkitSpeechRecognition?: unknown }).webkitSpeechRecognition;

    if (!SpeechRec) {
      setErrorBanner(t.voiceUnsupported);
      return;
    }

    const rec = new (SpeechRec as new () => {
      lang: string;
      interimResults: boolean;
      onresult: (e: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void;
      onerror: () => void;
      onend: () => void;
      start: () => void;
      stop: () => void;
    })();
    rec.lang = fa ? "fa-IR" : "en-US";
    rec.interimResults = false;
    rec.onresult = (event) => {
      const transcript = event.results[0]?.[0]?.transcript || "";
      if (transcript.trim()) {
        setInput((prev) => (prev ? `${prev} ${transcript}` : transcript));
      }
    };
    rec.onerror = () => setIsListening(false);
    rec.onend = () => setIsListening(false);
    recognitionRef.current = rec;
    setIsListening(true);
    rec.start();
  };

  const activeRouteLabel = useMemo(() => {
    if (settings.activeRouteId !== "gemini-default") {
      const r = settings.routes.find((x) => x.id === settings.activeRouteId);
      if (r) return r.model;
    }
    return settings.selectedModel;
  }, [settings.activeRouteId, settings.routes, settings.selectedModel]);

  const theme = activeCharacter.theme;
  const glassOpacity = Math.max(0.32, Math.min(0.94, 0.92 - settings.appearance.transparency * 0.0075));
  const panelGlassAlpha = Math.max(0.36, Math.min(0.92, 0.94 - settings.appearance.transparency * 0.0068));
  const chatGlassAlpha = Math.max(0.26, Math.min(0.9, 0.88 - settings.appearance.transparency * 0.0075));
  const glowShadow = `0 0 ${Math.round(settings.appearance.glow * 0.38)}px ${theme.main}38`;

  const lastAssistantMsg = useMemo(() => {
    const msgs = activeConversation?.messages || [];
    for (let i = msgs.length - 1; i >= 0; i--) {
      if (msgs[i].role === "assistant") return msgs[i];
    }
    return null;
  }, [activeConversation]);

  const portraitSubtitle = fa ? activeCharacter.subtitle_fa : activeCharacter.subtitle_en;

  return (
    <div
      className="relative flex h-screen w-screen overflow-hidden select-none"
      style={{
        backgroundColor: settings.appearance.backgroundColor,
        filter: `brightness(${settings.appearance.brightness}%)`,
      }}
    >
      {/* Active character background wallpaper */}
      <div
        className="pointer-events-none absolute inset-0 bg-cover bg-center transition-all duration-700"
        style={{
          backgroundImage: `url("${activeCharacter.chatBackground}")`,
        }}
      />
      <div
        className="pointer-events-none absolute inset-0 transition-colors duration-500"
        style={{
          background: `radial-gradient(circle at 72% 24%, rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, ${
            glassOpacity * 0.72
          }), rgba(8, 4, 24, ${Math.min(0.9, glassOpacity)}))`,
        }}
      />

      {/* Main 3-Column Dashboard Shell */}
      <div className="relative z-10 flex h-full w-full gap-3 p-3">
        {/* Mobile sidebar backdrop */}
        {mobileNavOpen && (
          <div
            className="fixed inset-0 z-30 bg-black/60 lg:hidden"
            onClick={() => setMobileNavOpen(false)}
          />
        )}

        {/* LEFT COLUMN: Brand, Navigation, Conversations, Quick People */}
        <aside
          className={`${
            mobileNavOpen ? "fixed inset-y-3 left-3 z-40 flex" : "hidden lg:flex"
          } w-[250px] shrink-0 flex-col overflow-hidden rounded-[20px] border p-2.5 backdrop-blur-xl transition-all`}
          style={{
            background: `rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, ${panelGlassAlpha})`,
            borderColor: `${theme.main}55`,
            boxShadow: glowShadow,
          }}
        >
          {/* Brand */}
          <div className="px-1.5 pt-1 pb-2">
            <div className="flex items-center gap-2">
              <img
                src="/assets/icons/cat.svg"
                alt="Kira"
                className="h-8 w-8 brightness-150"
                style={{ filter: "drop-shadow(0 0 8px rgba(196,166,255,0.8))" }}
              />
              <span className="text-[24px] font-extrabold tracking-[2px]" style={{ color: theme.name }}>
                KIRA
              </span>
              <Sparkles className="h-4 w-4 -mt-3" style={{ color: theme.main }} />
              <button
                type="button"
                onClick={() => setMobileNavOpen(false)}
                className="ml-auto rounded-lg p-1 text-white/70 hover:bg-white/10 lg:hidden"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <p className="mt-0.5 text-xs font-medium text-[#C9B8F5]">{t.brandSub}</p>
          </div>

          {/* Navigation */}
          <nav className="space-y-1 py-1">
            <button
              type="button"
              onClick={() => {
                setCenterView("chat");
                setMobileNavOpen(false);
              }}
              className="flex h-10 w-full items-center gap-2.5 rounded-xl px-3.5 text-sm transition"
              style={
                centerView === "chat"
                  ? {
                      background: `linear-gradient(90deg, ${theme.main}99, ${theme.main}55)`,
                      color: "#ffffff",
                    }
                  : { color: "#CBBCCF" }
              }
            >
              <MessageSquare className="h-4 w-4" />
              <span>{t.navChat}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setCenterView("journal");
                setMobileNavOpen(false);
              }}
              className="flex h-10 w-full items-center gap-2.5 rounded-xl px-3.5 text-sm transition hover:bg-white/5"
              style={
                centerView === "journal"
                  ? {
                      background: `linear-gradient(90deg, ${theme.main}99, ${theme.main}55)`,
                      color: "#ffffff",
                    }
                  : { color: "#CBBCCF" }
              }
            >
              <BookOpen className="h-4 w-4" />
              <span>{t.navJournal}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                toggleVoiceCall();
                setMobileNavOpen(false);
              }}
              className={`flex h-10 w-full items-center gap-2.5 rounded-xl px-3.5 text-sm transition hover:bg-white/5 ${
                isListening ? "text-emerald-300 bg-emerald-500/15" : "text-[#CBBCCF]"
              }`}
            >
              {isListening ? <MicOff className="h-4 w-4" /> : <Mic className="h-4 w-4" />}
              <span>{isListening ? (fa ? "توقف صدا" : "Stop Mic") : t.navCall}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setMemoriesOpen(true);
                setMobileNavOpen(false);
              }}
              className="flex h-10 w-full items-center gap-2.5 rounded-xl px-3.5 text-sm text-[#CBBCCF] transition hover:bg-white/5"
            >
              <Heart className="h-4 w-4" />
              <span>{t.navMemories}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setSettingsOpen(true);
                setMobileNavOpen(false);
              }}
              className="flex h-10 w-full items-center gap-2.5 rounded-xl px-3.5 text-sm text-[#CBBCCF] transition hover:bg-white/5"
            >
              <Settings className="h-4 w-4" />
              <span>{t.navSettings}</span>
            </button>
          </nav>

          {/* Conversations List */}
          <div className="mt-2 flex min-h-0 flex-1 flex-col border-t border-white/10 pt-2">
            <div className="mb-1.5 flex items-center justify-between px-1.5">
              <span className="text-xs font-semibold text-[#9A86C9]">{t.conversations}</span>
              <button
                type="button"
                onClick={createNewChat}
                title={t.newChat}
                className="flex h-7 w-7 items-center justify-center rounded-full border transition hover:brightness-125"
                style={{
                  background: `${theme.main}22`,
                  borderColor: `${theme.main}88`,
                  color: theme.name,
                }}
              >
                <Plus className="h-4 w-4" />
              </button>
            </div>

            <div className="flex-1 space-y-1 overflow-y-auto pr-0.5">
              {charConversations.length === 0 ? (
                <button
                  type="button"
                  onClick={createNewChat}
                  className="w-full rounded-xl border border-dashed border-white/15 px-3 py-2 text-left text-xs text-[#A9B4D2] hover:bg-white/5"
                >
                  + {t.newChat}
                </button>
              ) : (
                charConversations.map((conv) => {
                  const isActive = activeConversation?.id === conv.id;
                  return (
                    <div
                      key={conv.id}
                      className="group relative flex items-center gap-1 rounded-[10px] px-2 py-1.5 transition"
                      style={
                        isActive
                          ? { background: "rgba(255, 255, 255, 0.10)" }
                          : undefined
                      }
                    >
                      {conv.pinned && <Pin className="h-3 w-3 shrink-0 text-[#35D9F2]" />}
                      {renamingConvId === conv.id ? (
                        <form
                          onSubmit={(e) => {
                            e.preventDefault();
                            if (renameText.trim()) {
                              setConversations((prev) =>
                                prev.map((c) => (c.id === conv.id ? { ...c, title: renameText.trim() } : c))
                              );
                            }
                            setRenamingConvId(null);
                          }}
                          className="flex-1"
                        >
                          <input
                            autoFocus
                            value={renameText}
                            onChange={(e) => setRenameText(e.target.value)}
                            onBlur={() => setRenamingConvId(null)}
                            className="w-full rounded bg-black/50 px-1.5 py-0.5 text-xs text-white outline-none"
                          />
                        </form>
                      ) : (
                        <button
                          type="button"
                          onClick={() => {
                            setActiveConvByChar((prev) => ({ ...prev, [activeCharacter.id]: conv.id }));
                            setCenterView("chat");
                          }}
                          className="min-w-0 flex-1 truncate text-left text-xs font-medium text-[#EAF2FF]"
                        >
                          {conv.title}
                        </button>
                      )}

                      {isActive && (
                        <span className="shrink-0 text-[10px] text-[#9A86C9]">
                          {formatClock(conv.updatedAt)}
                        </span>
                      )}

                      <button
                        type="button"
                        onClick={() => setConvMenuId(convMenuId === conv.id ? null : conv.id)}
                        className="rounded p-0.5 text-[#9A86C9] opacity-60 hover:bg-white/10 hover:text-white group-hover:opacity-100"
                      >
                        <MoreVertical className="h-3.5 w-3.5" />
                      </button>

                      {convMenuId === conv.id && (
                        <div className="absolute right-1 top-8 z-30 w-32 rounded-xl border border-white/15 bg-[#120F26] p-1 shadow-xl">
                          <button
                            type="button"
                            onClick={() => {
                              setConversations((prev) =>
                                prev.map((c) => (c.id === conv.id ? { ...c, pinned: !c.pinned } : c))
                              );
                              setConvMenuId(null);
                            }}
                            className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-xs text-white/90 hover:bg-white/10"
                          >
                            <Pin className="h-3 w-3" />
                            {conv.pinned ? t.unpin : t.pin}
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setRenamingConvId(conv.id);
                              setRenameText(conv.title);
                              setConvMenuId(null);
                            }}
                            className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-xs text-white/90 hover:bg-white/10"
                          >
                            <Pencil className="h-3 w-3" />
                            {t.rename}
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setConversations((prev) => prev.filter((c) => c.id !== conv.id));
                              setConvMenuId(null);
                            }}
                            className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-xs text-rose-300 hover:bg-rose-500/20"
                          >
                            <Trash2 className="h-3 w-3" />
                            {t.delete}
                          </button>
                        </div>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Quick People (Character Switcher) */}
          <div className="mt-2 border-t border-white/10 pt-2">
            <div className="mb-1.5 flex items-center justify-between px-1.5">
              <span className="text-xs font-semibold text-[#9A86C9]">{t.quickPeople}</span>
              <button
                type="button"
                onClick={() => setSettingsOpen(true)}
                className="rounded-lg border border-dashed px-2 py-0.5 text-[11px] font-semibold transition hover:bg-white/10"
                style={{ borderColor: `${theme.main}88`, color: theme.name }}
              >
                +
              </button>
            </div>
            <div className="space-y-1 max-h-44 overflow-y-auto pr-0.5">
              {characters.map((char) => {
                const selected = char.id === activeCharacter.id;
                const badgeIcon =
                  char.badge === "bull"
                    ? "/assets/icons/bull.svg"
                    : char.badge === "snake"
                      ? "/assets/icons/snake.svg"
                      : "/assets/icons/star.svg";
                return (
                  <button
                    key={char.id}
                    type="button"
                    onClick={() => {
                      setSettings((prev) => ({ ...prev, activeCharacterId: char.id }));
                      setErrorBanner("");
                    }}
                    className="flex w-full items-center gap-2.5 rounded-xl border px-2 py-1.5 text-left transition"
                    style={
                      selected
                        ? {
                            background: `linear-gradient(135deg, ${char.theme.main}36, ${char.theme.second}22)`,
                            borderColor: `${char.theme.main}88`,
                          }
                        : {
                            background: "transparent",
                            borderColor: "transparent",
                          }
                    }
                  >
                    <div className="relative h-10 w-10 shrink-0">
                      <img
                        src={char.dashboardPortrait}
                        alt={char.name}
                        className="h-10 w-10 rounded-full object-cover object-top border border-white/20"
                      />
                      <img
                        src={badgeIcon}
                        alt=""
                        className="absolute -right-1 -top-1 h-4 w-4 rounded-full bg-[#0A0A1C] p-0.5"
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-sm font-semibold text-white">
                        {fa ? char.name_fa : char.name}
                      </div>
                      <div className="text-[11px] text-[#46E08A]">● {t.online}</div>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        </aside>

        {/* CENTER COLUMN: Greeting Header + Chat Card / News Feed */}
        <main className="flex min-w-0 flex-1 flex-col gap-3">
          {/* Greeting Row */}
          <header className="flex items-center justify-between gap-3 px-1">
            <div className="flex items-center gap-3 min-w-0">
              <button
                type="button"
                onClick={() => setMobileNavOpen(true)}
                className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border border-white/15 bg-white/5 text-white lg:hidden"
              >
                <Menu className="h-5 w-5" />
              </button>
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <h1 className="truncate text-xl font-semibold text-[#F4F0FF] sm:text-2xl">
                    {greetingText(settings.uiLang)}
                  </h1>
                  <Heart className="h-5 w-5 shrink-0 fill-[#a855f7] text-[#a855f7]" />
                </div>
                <p className="text-xs text-[#9A86C9]">{t.greetingSub}</p>
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <span
                className="hidden sm:inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-semibold"
                style={{
                  background: `${theme.main}1E`,
                  borderColor: `${theme.main}66`,
                  color: theme.name,
                }}
              >
                <Sparkles className="h-3.5 w-3.5" />
                {activeRouteLabel}
              </span>
              <button
                type="button"
                onClick={() => setSettingsOpen(true)}
                className="flex h-9 w-9 items-center justify-center rounded-full border border-white/15 bg-[#150C2E]/80 text-[#CBBCCF] hover:bg-white/10 hover:text-white lg:hidden"
              >
                <Settings className="h-4 w-4" />
              </button>
            </div>
          </header>

          {centerView === "journal" ? (
            <div className="min-h-0 flex-1">
              <NewsFeedPanel character={activeCharacter} lang={settings.uiLang} />
            </div>
          ) : (
            /* Chat Card */
            <section
              className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[20px] border backdrop-blur-xl"
              style={{
                background: `rgba(${theme.deep[0] + 4}, ${theme.deep[1] + 2}, ${theme.deep[2] + 8}, ${chatGlassAlpha})`,
                borderColor: `${theme.main}55`,
                boxShadow: glowShadow,
              }}
            >
              {/* Chat Header */}
              <div className="flex items-center justify-between border-b border-white/10 px-4 py-2.5">
                <div className="flex items-center gap-2">
                  <span
                    className="rounded-xl border px-3.5 py-1 text-xs font-semibold"
                    style={{
                      background: "rgba(21, 12, 46, 0.85)",
                      borderColor: `${theme.main}44`,
                      color: "#CBBCCF",
                    }}
                  >
                    {t.today}
                  </span>
                  {settings.activeModes && (
                    <span className="rounded-lg border border-white/10 bg-white/5 px-2 py-0.5 text-[11px] uppercase tracking-wider text-[#A9B4D2]">
                      {lastMode}
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => setSettings((p) => ({ ...p, webSearch: !p.webSearch }))}
                    title={t.webSearch}
                    className={`flex items-center gap-1 rounded-xl border px-2.5 py-1 text-xs transition ${
                      settings.webSearch
                        ? "border-[#35D9F2]/60 bg-[#35D9F2]/15 text-[#A6F7FF]"
                        : "border-white/10 bg-white/5 text-[#8E9BC4]"
                    }`}
                  >
                    <Globe className="h-3.5 w-3.5" />
                    <span className="hidden sm:inline">{t.webSearch}</span>
                  </button>
                </div>
              </div>

              {errorBanner && (
                <div className="mx-4 mt-3 flex items-center justify-between gap-2 rounded-xl border border-rose-400/50 bg-rose-950/60 px-3.5 py-2 text-xs text-rose-100">
                  <span>{errorBanner}</span>
                  <button type="button" onClick={() => setErrorBanner("")} className="text-rose-200 hover:text-white">
                    <X className="h-4 w-4" />
                  </button>
                </div>
              )}

              {/* Messages Feed */}
              <div className="flex-1 overflow-y-auto px-4 py-4 space-y-4">
                {!activeConversation || activeConversation.messages.length === 0 ? (
                  <div className="flex h-full flex-col items-center justify-center text-center px-6">
                    <img
                      src={activeCharacter.dashboardPortrait}
                      alt={activeCharacter.name}
                      className="h-24 w-24 rounded-full object-cover object-top border-2 shadow-lg mb-4"
                      style={{ borderColor: theme.main }}
                    />
                    <h2 className="text-lg font-bold text-white">
                      {t.emptyTitle(fa ? activeCharacter.name_fa : activeCharacter.name)}
                    </h2>
                    <p className="mt-1 max-w-md text-xs text-[#B9A3F5]">{t.emptyHint}</p>
                    <p className="mt-2 max-w-lg text-[11px] text-[#8E9BC4]">
                      {fa ? activeCharacter.description : activeCharacter.description_en}
                    </p>
                  </div>
                ) : (
                  activeConversation.messages.map((msg, idx) => {
                    const isUser = msg.role === "user";
                    const isLastAssistant =
                      !isUser && idx === activeConversation.messages.length - 1;
                    return (
                      <div
                        key={msg.id}
                        className={`flex gap-3 ${isUser ? "justify-end" : "justify-start"}`}
                      >
                        {!isUser && (
                          <img
                            src={activeCharacter.dashboardPortrait}
                            alt={activeCharacter.name}
                            className="h-11 w-11 shrink-0 rounded-full object-cover object-top border border-white/20 mt-0.5"
                          />
                        )}
                        <div
                          className={`group relative max-w-[82%] rounded-2xl border px-4 py-3 shadow-sm ${
                            isUser ? "rounded-tr-sm" : "rounded-tl-sm"
                          }`}
                          style={{
                            background: isUser ? "#1f1445" : theme.bubble,
                            borderColor: `${theme.main}44`,
                          }}
                        >
                          {/* Attachments */}
                          {msg.attachments && msg.attachments.length > 0 && (
                            <div className="mb-2 flex flex-wrap gap-2">
                              {msg.attachments.map((att) =>
                                att.kind === "image" && att.dataUrl ? (
                                  <img
                                    key={att.id}
                                    src={att.dataUrl}
                                    alt={att.name}
                                    className="max-h-52 rounded-xl border border-white/15 object-contain"
                                  />
                                ) : (
                                  <div
                                    key={att.id}
                                    className="rounded-lg border border-white/15 bg-black/30 px-2.5 py-1 text-[11px] text-[#A6F7FF]"
                                  >
                                    📎 {att.name}
                                  </div>
                                )
                              )}
                            </div>
                          )}

                          <MarkdownMessage content={msg.content} />

                          {/* Grounding Sources */}
                          {msg.sources && msg.sources.length > 0 && (
                            <div className="mt-2.5 border-t border-white/10 pt-2">
                              <div className="mb-1 text-[10px] font-bold uppercase tracking-wider text-[#A9B4D2]">
                                {t.sources}
                              </div>
                              <div className="flex flex-wrap gap-1.5">
                                {msg.sources.slice(0, 5).map((src, sIdx) => (
                                  <a
                                    key={sIdx}
                                    href={src.url}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="inline-flex items-center gap-1 rounded-lg border border-white/15 bg-white/5 px-2 py-0.5 text-[11px] text-[#58D9FF] hover:bg-white/10"
                                  >
                                    <span className="max-w-[160px] truncate">{src.title}</span>
                                    <ExternalLink className="h-2.5 w-2.5" />
                                  </a>
                                ))}
                              </div>
                            </div>
                          )}

                          {/* Footer metadata */}
                          <div className="mt-2 flex items-center justify-between gap-4 text-[11px]">
                            <div className="flex items-center gap-1.5 text-[#C4B5FD]">
                              <span>{formatClock(msg.timestamp)}</span>
                              {isUser && <span style={{ color: theme.ticks }}>✓✓</span>}
                              {!isUser && msg.emotion && (
                                <span className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] capitalize text-white/80">
                                  {msg.emotion}
                                </span>
                              )}
                            </div>

                            <div className="flex items-center gap-1 opacity-0 transition group-hover:opacity-100">
                              <button
                                type="button"
                                onClick={() => {
                                  navigator.clipboard.writeText(msg.content);
                                  setCopiedMsgId(msg.id);
                                  setTimeout(() => setCopiedMsgId(null), 1500);
                                }}
                                title={t.copy}
                                className="rounded p-1 text-[#C4B5FD] hover:bg-white/10 hover:text-white"
                              >
                                {copiedMsgId === msg.id ? (
                                  <Check className="h-3.5 w-3.5 text-[#35D07F]" />
                                ) : (
                                  <Copy className="h-3.5 w-3.5" />
                                )}
                              </button>
                              {isLastAssistant && !isGenerating && (
                                <button
                                  type="button"
                                  onClick={handleRegenerate}
                                  title={t.regenerate}
                                  className="rounded p-1 text-[#C4B5FD] hover:bg-white/10 hover:text-white"
                                >
                                  <RefreshCw className="h-3.5 w-3.5" />
                                </button>
                              )}
                            </div>
                          </div>
                        </div>
                      </div>
                    );
                  })
                )}
                <div ref={chatEndRef} />
              </div>

              {/* Typing Box */}
              {isGenerating && (
                <div className="mx-4 mb-2 flex items-center gap-2 rounded-xl border border-white/10 bg-[#120A26]/90 px-3.5 py-1.5 text-xs text-[#B9A3F5]">
                  <span className="flex gap-1">
                    {[0, 1, 2].map((dot) => (
                      <span
                        key={dot}
                        style={{
                          color: dot === typingDot ? theme.main : "#4B2BB8",
                        }}
                      >
                        ●
                      </span>
                    ))}
                  </span>
                  <span>{t.isTyping(fa ? activeCharacter.name_fa : activeCharacter.name)}</span>
                </div>
              )}

              {/* Pending Attachments */}
              {attachments.length > 0 && (
                <div className="mx-4 mb-2 flex flex-wrap gap-2">
                  {attachments.map((att) => (
                    <div
                      key={att.id}
                      className="relative flex items-center gap-2 rounded-xl border border-[#35D9F2]/40 bg-white/5 px-2.5 py-1.5 text-xs text-white"
                    >
                      {att.kind === "image" && att.dataUrl ? (
                        <img src={att.dataUrl} alt={att.name} className="h-8 w-8 rounded object-cover" />
                      ) : (
                        <span>📄</span>
                      )}
                      <span className="max-w-[140px] truncate">{att.name}</span>
                      <button
                        type="button"
                        onClick={() => setAttachments((prev) => prev.filter((x) => x.id !== att.id))}
                        className="rounded-full bg-black/60 p-0.5 text-white/80 hover:text-white"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {/* Composer Pill */}
              <div className="relative p-3 pt-1">
                {showEmoji && (
                  <div className="absolute bottom-20 right-16 z-30 flex flex-wrap gap-1.5 w-56 rounded-2xl border border-white/15 bg-[#120F26] p-2.5 shadow-2xl">
                    {QUICK_EMOJIS.map((em) => (
                      <button
                        key={em}
                        type="button"
                        onClick={() => {
                          setInput((prev) => prev + em);
                          setShowEmoji(false);
                        }}
                        className="rounded-lg p-1.5 text-lg hover:bg-white/10"
                      >
                        {em}
                      </button>
                    ))}
                  </div>
                )}

                <div
                  className="flex flex-col rounded-[26px] border px-2.5 py-1.5 backdrop-blur-md transition"
                  style={{
                    background: "rgba(18, 10, 38, 0.82)",
                    borderColor: `${theme.main}99`,
                  }}
                >
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setShowTray((s) => !s)}
                      title="Tools & Modes"
                      className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full border-2 transition"
                      style={{
                        background: showTray ? theme.main : "#1A1038",
                        borderColor: theme.main,
                        color: showTray ? "#fff" : theme.name,
                      }}
                    >
                      <Sparkles className="h-4 w-4" />
                    </button>

                    <textarea
                      rows={1}
                      dir="auto"
                      value={input}
                      onChange={(e) => setInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          sendMessage();
                        }
                      }}
                      placeholder={
                        isListening
                          ? t.listening
                          : t.inputPlaceholder(fa ? activeCharacter.name_fa : activeCharacter.name)
                      }
                      className="max-h-32 min-h-[38px] flex-1 resize-none bg-transparent py-2 text-sm text-[#EAF2FF] placeholder:text-[#9A86C9]/80 outline-none"
                    />

                    <button
                      type="button"
                      onClick={() => setShowEmoji((s) => !s)}
                      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-[#B18AFF] hover:bg-white/10 hover:text-white"
                    >
                      <Smile className="h-5 w-5" />
                    </button>

                    <input
                      ref={fileInputRef}
                      type="file"
                      multiple
                      accept="image/*,.txt,.md,.json,.ts,.tsx,.js,.py,.csv,.log"
                      onChange={(e) => {
                        handleFilesSelected(e.target.files);
                        e.target.value = "";
                      }}
                      className="hidden"
                    />
                    <button
                      type="button"
                      onClick={() => fileInputRef.current?.click()}
                      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full border text-[#C4A6FF] hover:bg-white/10 hover:text-white"
                      style={{
                        background: `${theme.main}1A`,
                        borderColor: `${theme.main}66`,
                      }}
                    >
                      <Paperclip className="h-4 w-4" />
                    </button>

                    {isGenerating ? (
                      <button
                        type="button"
                        onClick={() => abortRef.current?.abort()}
                        className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-[#FF94C1] bg-[#A83261] text-white hover:bg-[#D3447C]"
                      >
                        <Square className="h-4 w-4 fill-current" />
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => sendMessage()}
                        disabled={!input.trim() && attachments.length === 0}
                        className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full border-2 text-white transition hover:brightness-110 disabled:opacity-40"
                        style={{
                          background: `linear-gradient(135deg, ${theme.main}, ${theme.second})`,
                          borderColor: `${theme.name}88`,
                        }}
                      >
                        <Send className="h-4 w-4" />
                      </button>
                    )}
                  </div>

                  {showTray && (
                    <div className="mt-1.5 flex flex-wrap items-center gap-2 border-t border-white/10 pt-2 pb-1 px-1 text-[11px]">
                      <button
                        type="button"
                        onClick={() => setSettings((p) => ({ ...p, activeModes: !p.activeModes }))}
                        className={`rounded-lg border px-2.5 py-1 transition ${
                          settings.activeModes
                            ? "border-[#35D9F2]/60 bg-[#35D9F2]/15 text-white"
                            : "border-white/15 bg-white/5 text-[#A9B4D2]"
                        }`}
                      >
                        {t.activeModes}: {settings.activeModes ? "ON" : "OFF"}
                      </button>
                      <button
                        type="button"
                        onClick={() => setSettings((p) => ({ ...p, webSearch: !p.webSearch }))}
                        className={`rounded-lg border px-2.5 py-1 transition ${
                          settings.webSearch
                            ? "border-[#35D9F2]/60 bg-[#35D9F2]/15 text-white"
                            : "border-white/15 bg-white/5 text-[#A9B4D2]"
                        }`}
                      >
                        {t.webSearch}: {settings.webSearch ? "ON" : "OFF"}
                      </button>
                      <button
                        type="button"
                        onClick={() => setSettings((p) => ({ ...p, speakReplies: !p.speakReplies }))}
                        className={`rounded-lg border px-2.5 py-1 transition ${
                          settings.speakReplies
                            ? "border-[#35D9F2]/60 bg-[#35D9F2]/15 text-white"
                            : "border-white/15 bg-white/5 text-[#A9B4D2]"
                        }`}
                      >
                        {t.readAloud}: {settings.speakReplies ? "ON" : "OFF"}
                      </button>
                      <span className="ml-auto text-[#A9B4D2]">
                        Temp: {settings.temperature.toFixed(2)}
                      </span>
                    </div>
                  )}
                </div>
              </div>
            </section>
          )}
        </main>

        {/* RIGHT COLUMN: Character Portrait Card, Actions, Mood Sparkline, Quote */}
        <aside className="hidden xl:flex w-[265px] shrink-0 flex-col gap-3">
          {/* Portrait Card */}
          <div
            className="relative flex-1 min-h-[260px] overflow-hidden rounded-[20px] border shadow-xl"
            style={{
              borderColor: `${theme.main}66`,
              boxShadow: glowShadow,
            }}
          >
            <img
              src={activeCharacter.dashboardPortrait}
              alt={activeCharacter.name}
              className="h-full w-full object-cover object-top"
            />
            <div
              className="absolute inset-x-0 bottom-0 h-28 flex flex-col justify-end p-4"
              style={{
                background: `linear-gradient(to top, rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, 0.96), transparent)`,
              }}
            >
              <div className="text-xl font-bold text-white">
                {fa ? activeCharacter.name_fa : activeCharacter.name} ✦
              </div>
              <div className="text-xs font-medium" style={{ color: theme.name }}>
                {portraitSubtitle}
              </div>
            </div>
          </div>

          {/* Action Row: Call, Voice, Surprise */}
          <div
            className="grid grid-cols-3 gap-1.5 rounded-2xl border p-2 backdrop-blur-xl"
            style={{
              background: `rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, ${panelGlassAlpha})`,
              borderColor: `${theme.main}55`,
            }}
          >
            <button
              type="button"
              onClick={toggleVoiceCall}
              className={`flex items-center justify-center gap-1 rounded-xl border py-2 text-xs font-medium transition ${
                isListening ? "text-white" : "text-[#E9E3FF] hover:bg-white/10"
              }`}
              style={
                isListening
                  ? { background: `${theme.main}55`, borderColor: theme.main }
                  : { background: "rgba(255,255,255,0.04)", borderColor: `${theme.main}33` }
              }
            >
              <Phone className="h-3.5 w-3.5" style={{ color: theme.name }} />
              <span>{isListening ? t.endCall : t.call}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                const next = !settings.speakReplies;
                setSettings((p) => ({ ...p, speakReplies: next }));
                if (next && lastAssistantMsg?.content) {
                  speakText(lastAssistantMsg.content, settings.uiLang);
                } else if (!next && "speechSynthesis" in window) {
                  window.speechSynthesis.cancel();
                }
              }}
              className="flex items-center justify-center gap-1 rounded-xl border py-2 text-xs font-medium text-[#E9E3FF] transition hover:bg-white/10"
              style={
                settings.speakReplies
                  ? { background: `${theme.main}55`, borderColor: theme.main }
                  : { background: "rgba(255,255,255,0.04)", borderColor: `${theme.main}33` }
              }
            >
              {settings.speakReplies ? (
                <Volume2 className="h-3.5 w-3.5" style={{ color: theme.name }} />
              ) : (
                <VolumeX className="h-3.5 w-3.5" style={{ color: theme.name }} />
              )}
              <span>{t.voice}</span>
            </button>

            <button
              type="button"
              onClick={triggerSurprise}
              className="flex items-center justify-center gap-1 rounded-xl border py-2 text-xs font-medium text-[#E9E3FF] transition hover:bg-white/10"
              style={{
                background: "rgba(255,255,255,0.04)",
                borderColor: `${theme.main}33`,
              }}
            >
              <Gift className="h-3.5 w-3.5" style={{ color: theme.name }} />
              <span>{t.surprise}</span>
            </button>
          </div>

          {/* Living Mood Card */}
          <div
            className="rounded-2xl border p-3 backdrop-blur-xl"
            style={{
              background: `rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, ${panelGlassAlpha})`,
              borderColor: `${theme.main}55`,
            }}
          >
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium" style={{ color: theme.name }}>
                {t.moodTitle(fa ? activeCharacter.name_fa : activeCharacter.name)}
              </span>
              <span className="text-[11px] text-[#8F7BC0]">
                {t.energy} {Math.round(activeMood.energy)}%
              </span>
            </div>

            <div className="mt-1.5 flex items-center gap-2.5">
              <div className="min-w-0 flex-1">
                <div className="truncate text-base font-bold capitalize text-[#F4F0FF]">
                  {activeMood.dominantEmotion}
                </div>
                <div className="truncate text-[11px] capitalize text-[#8F7BC0]">
                  {activeMood.dominantBehavior} · {activeMood.intensity}%
                </div>
              </div>
              <div className="w-28 shrink-0">
                <MoodSparkline
                  emotion={activeMood.dominantEmotion}
                  intensity={activeMood.intensity}
                  accentColor={theme.second}
                />
              </div>
            </div>
          </div>

          {/* Quote Card */}
          <div
            className="rounded-2xl border p-3.5 backdrop-blur-xl"
            style={{
              background: `rgba(${theme.deep[0]}, ${theme.deep[1]}, ${theme.deep[2]}, ${panelGlassAlpha})`,
              borderColor: `${theme.main}55`,
            }}
          >
            <p className="text-xs leading-relaxed text-[#D9CCFF]">{t.quote}</p>
            <div className="mt-1.5 flex justify-end">
              <Heart className="h-4 w-4 fill-[#a855f7] text-[#a855f7]" />
            </div>
          </div>
        </aside>
      </div>

      <MemoriesModal
        open={memoriesOpen}
        onClose={() => setMemoriesOpen(false)}
        character={activeCharacter}
        memories={memories}
        onAdd={(item) =>
          setMemories((prev) => [
            {
              ...item,
              id: `mem-${Date.now().toString(36)}`,
              createdAt: new Date().toISOString(),
            },
            ...prev,
          ])
        }
        onDelete={(id) => setMemories((prev) => prev.filter((m) => m.id !== id))}
        lang={settings.uiLang}
      />

      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        settings={settings}
        onUpdateSettings={(patch) => setSettings((prev) => ({ ...prev, ...patch }))}
        characters={characters}
        activeCharacter={activeCharacter}
        onSelectCharacter={(id) => {
          setSettings((prev) => ({ ...prev, activeCharacterId: id }));
          setErrorBanner("");
        }}
        onUpdateCharacter={(id, patch) =>
          setCharacters((prev) => prev.map((c) => (c.id === id ? { ...c, ...patch } : c)))
        }
        onCreateCharacter={(profile) => {
          setCharacters((prev) => [...prev, profile]);
          setSettings((prev) => ({ ...prev, activeCharacterId: profile.id }));
        }}
        onDeleteCharacter={(id) => {
          setCharacters((prev) => prev.filter((c) => c.id !== id));
          setSettings((prev) => ({ ...prev, activeCharacterId: "kira" }));
        }}
        geminiConfigured={geminiConfigured}
      />
    </div>
  );
}

export default App;
