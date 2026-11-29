export type UiLang = "en" | "fa";

export type ModeName = "chat" | "task" | "strict";

export interface CharacterTraits {
  playfulness: number;
  warmth: number;
  curiosity: number;
  confidence: number;
  assertiveness: number;
  teasing: number;
  empathy: number;
  independence: number;
  patience: number;
  carefulness: number;
}

export interface CharacterTheme {
  main: string;
  second: string;
  deep: [number, number, number];
  bubble: string;
  name: string;
  ticks: string;
}

export interface CharacterProfile {
  id: string;
  name: string;
  name_fa: string;
  gender: "female" | "male" | "other";
  description: string;
  description_en: string;
  subtitle_en: string;
  subtitle_fa: string;
  badge: "star" | "bull" | "snake" | "sparkle";
  image: string;
  dashboardPortrait: string;
  chatBackground: string;
  prompt: string;
  specialtyPrompt: string;
  notes: string;
  traits: CharacterTraits;
  theme: CharacterTheme;
  builtIn: boolean;
}

export interface AttachmentItem {
  id: string;
  name: string;
  mimeType: string;
  kind: "image" | "text";
  dataUrl?: string;
  base64?: string;
  textContent?: string;
  size: number;
}

export interface GroundingSource {
  title: string;
  url: string;
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  timestamp: string;
  emotion?: string;
  intensity?: number;
  mode?: ModeName;
  attachments?: AttachmentItem[];
  sources?: GroundingSource[];
  modelUsed?: string;
}

export interface Conversation {
  id: string;
  characterId: string;
  title: string;
  pinned: boolean;
  createdAt: string;
  updatedAt: string;
  messages: ChatMessage[];
}

export interface MemoryItem {
  id: string;
  characterId: string;
  content: string;
  sourceQuote: string;
  category: "fact" | "preference" | "moment";
  createdAt: string;
}

export interface MoodState {
  scores: Record<string, number>;
  behaviorScores: Record<string, number>;
  energy: number;
  updated: number;
  lastChat: number;
  userStates: string[];
  awayHours: number;
  dominantEmotion: string;
  intensity: number;
  dominantBehavior: string;
  energyLabel: string;
}

export interface AppearanceSettings {
  backgroundColor: string;
  brightness: number;
  glow: number;
  transparency: number;
}

export interface RouteConfig {
  id: string;
  label: string;
  provider: "gemini" | "openai_compat";
  model: string;
  enabled: boolean;
  baseUrl?: string;
  apiKey?: string;
}

export interface AppSettings {
  uiLang: UiLang;
  activeCharacterId: string;
  temperature: number;
  webSearch: boolean;
  speakReplies: boolean;
  activeModes: boolean;
  appearance: AppearanceSettings;
  selectedModel: string;
  routes: RouteConfig[];
  activeRouteId: string;
}

export interface NewsItem {
  id: string;
  characterId: string;
  category: string;
  categoryLabel: string;
  source: string;
  title: string;
  summary: string;
  link: string;
  publishedAt: string;
  sentiment: "positive" | "negative" | "neutral";
}
