import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AvatarSlot, portraitFor } from "../components/AvatarSlot.jsx";
import { createPortal } from "react-dom";
import { MoodCard, Quote } from "./Extras.jsx";
import { Icon } from "../components/Icon.jsx";
import { GlassSurface } from "../glass/GlassSurface.jsx";
import { Dialog, Sheet } from "../components/Overlay.jsx";
import { formatNativeFileError } from "../platform/native-file-errors.js";
import { formatRequestFailure } from "./request-error.js";
import { call as callCore, isTauriAvailable, subscribeEvents } from "../bridge/call.js";
import { readTurnAttachments, replacementMetadata } from "./turn-edit-contract.js";
import {
  MAX_STREAM_DISPLAY_BYTES,
  appendUtf8WithinLimit,
  takeUtf8Prefix,
  flushPendingStreamText
} from "./stream-buffer.js";
import { moodCardViewModel, stripInternalEmotionPrefix } from "./display-text.js";
import { emotionKeyOf } from "./mood-wave.js";
import { mergeSupplementalMessages } from "./message-threading.js";
import { createLocalIdGenerator } from "./local-id.js";
import { parseStoredTimestamp } from "./timestamps.js";
import { isConversationUpdateAck, transcriptFromExport } from "./conversation-contract.js";
import { codingStopOutcome } from "./coding-contract.js";
import { finishToolProgress, updateToolProgress } from "./tool-progress.js";
import { requestOwnerApproval } from "./approval.js";
import { refreshCharacterNews } from "./news-refresh.js";
import { createMessageLoadGuard } from "./message-load-guard.js";
import { isGeminiLiveReady } from "./live-status.js";
import { screenshotMessageFromEvent } from "./screenshot-delivery.js";

const EMOJI_RUN = /((?:\p{Extended_Pictographic}(?:\uFE0F|\u200D\p{Extended_Pictographic}|[\u{1F3FB}-\u{1F3FF}])*)+)/u;
function neonEmoji(text) {
  if (typeof text !== "string" || !text) return text;
  return text.split(EMOJI_RUN).map((part, i) => i % 2 ? <span className="kira-neon-emoji" key={i}>{part}</span> : part);
}


function listOf(value) {
  if (Array.isArray(value)) return value;
  if (!value || typeof value !== "object") return [];
  for (const key of ["items", "results", "messages", "conversations", "characters", "sessions", "news", "posts"]) {
    if (Array.isArray(value[key])) return value[key];
  }
  if (["id", "character_id", "session_id", "conversation_id", "message_id"].some(key => value[key] !== undefined)) {
    return [value];
  }
  return Object.entries(value).map(([id, item]) => {
    if (item && typeof item === "object" && !Array.isArray(item)) return { id, ...item };
    return { id, name: String(item ?? id) };
  });
}

function characterIdOf(item) {
  return String(item?.character_id || item?.id || item?.cid || "");
}

function conversationIdOf(item) {
  return String(item?.conversation_id || item?.id || item?.uuid || "");
}

function sessionActivationSucceeded(result, expectedSessionId) {
  if (result === true) return true;
  return Boolean(result && typeof result === "object"
    && String(result.session_id || "") === String(expectedSessionId || ""));
}

function normalizeNewsRegion(value) {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    return {
      city: String(value.city ?? ""),
      country: String(value.country ?? ""),
      confirmed: value.confirmed === true,
      source: String(value.source ?? ""),
      confirmed_at: String(value.confirmed_at ?? "")
    };
  }
  if (typeof value === "string" && value.trim()) {
    const parts = value.split(",").map(part => part.trim()).filter(Boolean);
    return {
      city: parts.length > 1 ? parts.slice(0, -1).join(", ") : (parts[0] || ""),
      country: parts.length > 1 ? parts[parts.length - 1] : "",
      confirmed: false,
      source: "",
      confirmed_at: ""
    };
  }
  return { city: "", country: "", confirmed: false, source: "", confirmed_at: "" };
}

const IMAGE_ATTACHMENT_EXTENSIONS = new Set([".png", ".jpg", ".jpeg", ".webp", ".gif"]);
const SUPPORTED_ATTACHMENT_EXTENSIONS = new Set([
  ...IMAGE_ATTACHMENT_EXTENSIONS,
  ".txt", ".md", ".rst", ".json", ".jsonl", ".csv", ".tsv", ".log", ".py", ".pyi", ".js", ".jsx", ".ts", ".tsx",
  ".html", ".htm", ".css", ".scss", ".xml", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".conf", ".bat", ".cmd",
  ".ps1", ".sh", ".sql", ".java", ".kt", ".kts", ".c", ".h", ".cpp", ".hpp", ".cs", ".go", ".rs", ".php",
  ".rb", ".swift", ".dart", ".vue", ".svelte", ".gradle", ".properties"
]);
const MAX_ATTACHMENT_COUNT = 5;
// The IPC envelope is capped at 8 MiB. Keep attachment JSON comfortably below
// that cap after image base64 expansion and the surrounding Chat payload.
const MAX_ATTACHMENT_TOTAL_BYTES = 3 * 1024 * 1024;
const MAX_IMAGE_ATTACHMENT_BYTES = 3 * 1024 * 1024;
const MAX_FILE_ATTACHMENT_BYTES = 2 * 1024 * 1024;
const MAX_ATTACHMENT_WIRE_BYTES = 5 * 1024 * 1024;
const ATTACHMENT_ACCEPT = "image/png,image/jpeg,image/gif,image/webp,.txt,.md,.rst,.json,.jsonl,.csv,.tsv,.log,.py,.pyi,.js,.jsx,.ts,.tsx,.html,.htm,.css,.scss,.xml,.yaml,.yml,.toml,.ini,.cfg,.conf,.bat,.cmd,.ps1,.sh,.sql,.java,.kt,.kts,.c,.h,.cpp,.hpp,.cs,.go,.rs,.php,.rb,.swift,.dart,.vue,.svelte,.gradle,.properties";
const CHAT_MESSAGE_PAGE_SIZE = 300;

function readFileAsBase64(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Could not read " + file.name));
    reader.onload = () => {
      const dataUrl = String(reader.result || "");
      const separator = dataUrl.indexOf(",");
      if (separator < 0) reject(new Error("Invalid file encoding: " + file.name));
      else resolve(dataUrl.slice(separator + 1));
    };
    reader.readAsDataURL(file);
  });
}

async function readFileAsText(file) {
  try {
    return await file.text();
  } catch {
    throw new Error("Could not extract text from " + file.name);
  }
}

function normalizeMessage(item, index) {
  const roleValue = String(item?.role || item?.speaker || item?.author || item?.type || "").toLowerCase();
  const metadata = item?.metadata && typeof item.metadata === "object" ? item.metadata : {};
  const rawText = item?.text ?? item?.content ?? item?.message ?? item?.body ?? "";
  const contentText = typeof rawText === "string" ? rawText : String(rawText ?? "");
  const compaction = /^\[KIRA_SESSION_COMPACTED input=(\d+) output=(\d+)\]\r?\n?/.exec(contentText);
  const role = compaction ? "system" : (roleValue.includes("user") || roleValue === "human" ? "user" : "assistant");
  const attachmentItems = Array.isArray(item?.attachments) ? item.attachments :
    Array.isArray(metadata.attachments) ? metadata.attachments : [];
  const storedMarkers = [...contentText.matchAll(/\[(فایل|تصویر) ضمیمه:\s*([^\]]+)\]/g)];
  const normalizedAttachments = attachmentItems.length > 0
    ? attachmentItems.map((attachment, attachmentIndex) => ({
      name: String(attachment?.name || attachment?.filename || "attachment-" + (attachmentIndex + 1)),
      kind: String(attachment?.kind || "file")
    }))
    : storedMarkers.map(match => ({
      name: String(match[2] || "attachment"),
      kind: match[1] === "تصویر" ? "image" : "file"
    }));
  const originalText = typeof metadata.original_text === "string"
    ? metadata.original_text
    : contentText.split(/\n\n\[(?:فایل|تصویر) ضمیمه:/, 1)[0];
  return {
    id: String(item?.id ?? item?.message_id ?? item?.uuid ?? "message-" + index),
    role,
    text: compaction ? "" : (role === "assistant" ? stripInternalEmotionPrefix(originalText) : originalText),
    kind: compaction ? "compaction" : String(item?.kind || metadata.kind || ""),
    compactionInputTokens: compaction ? Number(compaction[1]) : 0,
    compactionOutputTokens: compaction ? Number(compaction[2]) : 0,
    turnId: String(metadata.turn_id || metadata.request_id || item?.turn_id || item?.turnId || item?.request_id || ""),
    attachments: normalizedAttachments,
    attachmentCount: normalizedAttachments.length || Number(metadata.attachment_count || item?.attachmentCount || 0) || (metadata.has_attachments ? 1 : 0),
    createdAt: item?.created_at || item?.timestamp || item?.time || item?.createdAt || null
  };
}

function formatTime(value, locale) {
  if (!value) return "";
  const date = parseStoredTimestamp(value);
  if (Number.isNaN(date.getTime())) return "";
  return new Intl.DateTimeFormat(locale === "fa" ? "fa-IR" : "en-US", {
    hour: "2-digit", minute: "2-digit"
  }).format(date);
}

function VirtualMessageList({ messages, supplementalMessages = [], streamingText, locale, onNearBottom, onMessageAction, text, conversationId, characterLabel = "kira" }) {
  const viewportRef = useRef(null);
  const previousConversationRef = useRef(conversationId);
  const heightsRef = useRef(new Map());
  const [viewport, setViewport] = useState({ top: 0, height: 520 });
  const [measureVersion, setMeasureVersion] = useState(0);
  const stickToBottom = useRef(true);
  const didInitialScroll = useRef(false);
  // Keep the persisted/supplemental transcript stable while stream chunks arrive.
  // Rebuilding this array and its text Set for every token made long chats O(history) per frame.
  const rendered = useMemo(
    () => mergeSupplementalMessages(messages, supplementalMessages),
    [messages, supplementalMessages]
  );
  const hasStreaming = Boolean(streamingText);
  const itemCount = rendered.length + (hasStreaming ? 1 : 0);

  useEffect(() => {
    if (previousConversationRef.current === conversationId) return;
    previousConversationRef.current = conversationId;
    heightsRef.current.clear();
    didInitialScroll.current = false;
    stickToBottom.current = true;
    const element = viewportRef.current;
    if (element) element.scrollTop = 0;
    setViewport(current => ({ top: 0, height: current.height }));
    setMeasureVersion(version => version + 1);
  }, [conversationId]);

  const offsets = useMemo(() => {
    const values = [0];
    for (let i = 0; i < itemCount; i += 1) {
      const id = i === rendered.length ? "__streaming__" : rendered[i]?.id;
      values.push(values[i] + (heightsRef.current.get(id) || 124));
    }
    return values;
  }, [rendered, itemCount, measureVersion]);

  useEffect(() => {
    const element = viewportRef.current;
    if (!element) return undefined;
    const update = () => {
      const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
      stickToBottom.current = distance < 150;
      setViewport({ top: element.scrollTop, height: element.clientHeight });
      onNearBottom?.(stickToBottom.current);
    };
    update();
    element.addEventListener("scroll", update, { passive: true });
    const resize = typeof ResizeObserver !== "undefined" ? new ResizeObserver(update) : null;
    if (resize) resize.observe(element);
    return () => {
      element.removeEventListener("scroll", update);
      resize?.disconnect();
    };
  }, [onNearBottom]);

  useEffect(() => {
    const element = viewportRef.current;
    if (!element || typeof ResizeObserver === "undefined") return undefined;
    const observer = new ResizeObserver(entries => {
      let changed = false;
      for (const entry of entries) {
        const node = entry.target;
        const index = Number(node.getAttribute("data-virtual-index"));
        const item = index === rendered.length && hasStreaming
          ? { id: "__streaming__" }
          : rendered[index];
        if (!item) continue;
        // contentRect excludes the row's vertical padding; spacers replace the whole row.
        const height = Math.ceil(node.getBoundingClientRect().height);
        if (height > 0 && heightsRef.current.get(item.id) !== height) {
          heightsRef.current.set(item.id, height);
          changed = true;
        }
      }
      if (changed) setMeasureVersion(version => version + 1);
    });
    const observeNode = node => {
      if (!node || node.nodeType !== 1) return;
      if (node.matches?.("[data-virtual-index]")) observer.observe(node);
      node.querySelectorAll?.("[data-virtual-index]").forEach(child => observer.observe(child));
    };
    element.querySelectorAll("[data-virtual-index]").forEach(node => observer.observe(node));
    // Virtualized rows are replaced as the user scrolls. Observe every newly mounted row too.
    const mutations = typeof MutationObserver !== "undefined"
      ? new MutationObserver(records => {
        for (const record of records) {
          record.addedNodes.forEach(observeNode);
        }
      })
      : null;
    mutations?.observe(element, { childList: true, subtree: true });
    return () => {
      mutations?.disconnect();
      observer.disconnect();
    };
  }, [rendered, hasStreaming]);

  useEffect(() => {
    const element = viewportRef.current;
    if (element && (!didInitialScroll.current || stickToBottom.current)) {
      element.scrollTop = element.scrollHeight;
      didInitialScroll.current = true;
    }
  }, [itemCount, streamingText, conversationId, measureVersion]);

  let start = 0;
  while (start < itemCount && offsets[start + 1] < viewport.top) start += 1;
  const overscan = 5;
  start = Math.max(0, start - overscan);
  let end = start;
  const edge = viewport.top + viewport.height;
  while (end < itemCount && offsets[end] < edge) end += 1;
  end = Math.min(itemCount, end + overscan);

  return <div className="kira-message-viewport" ref={viewportRef} role="log" aria-live="polite" aria-relevant="additions text">
    <div className="kira-message-spacer" style={{ height: offsets[start] || 0 }} />
    {Array.from({ length: Math.max(0, end - start) }, (_, localIndex) => {
      const index = start + localIndex;
      const message = index === rendered.length && hasStreaming
        ? { id: "__streaming__", role: "assistant", text: streamingText, createdAt: null, streaming: true }
        : rendered[index];
      if (!message) return null;
      if (message.kind === "compaction") {
        const formatCount = value => value >= 1000 ? (value / 1000).toFixed(1).replace(/\.0$/, "") + "K" : String(value);
        return <article className="kira-compaction-event" key={message.id} data-virtual-index={index}>
          <span className="kira-compaction-event__line" />
          <span className="kira-compaction-event__label">
            {locale === "fa" ? "نشست فشرده شد" : "Session compacted"}
            <span> · ~{formatCount(message.compactionInputTokens)} in · ~{formatCount(message.compactionOutputTokens)} out</span>
          </span>
          <span className="kira-compaction-event__line" />
        </article>;
      }
      return <article className={"kira-message kira-message--" + message.role + (message.streaming ? " is-streaming" : "")}
        key={message.id} data-virtual-index={index}>
        {message.role === "assistant" && <AvatarSlot size="small" label={message.character || characterLabel} />}
        <div className="kira-message__body">
          <div className="kira-message__bubble">
            {message.kind && message.kind !== "assistant" && <div className="kira-message__meta">
              <span className={"kira-message-kind kira-message-kind--" + message.kind}>{message.kind === "error" ? (locale === "fa" ? "خطا" : "Error") : message.kind === "local" ? (locale === "fa" ? "محلی" : "Local") : (locale === "fa" ? "پیام سیستم" : "System")}</span>
            </div>}
            <p dir="auto">{neonEmoji(message.role === "assistant" ? stripInternalEmotionPrefix(message.text) : message.text)}</p>
            {message.attachments?.length > 0 ? <div className="kira-message-attachments">
              {message.attachments.map((attachment, attachmentIndex) =>
                attachment.kind === "image" && attachment.mime === "image/png" && typeof attachment.b64 === "string" && attachment.b64.length > 0
                  ? <img className="kira-message-screenshot" key={message.id + "-image-" + attachmentIndex}
                    src={"data:image/png;base64," + attachment.b64} alt={attachment.name || "Screen capture"} />
                  : <span key={attachment.name + attachmentIndex}><Icon name="clip" /> {attachment.name}</span>
              )}
            </div> : message.attachmentCount > 0 ? <div className="kira-message-attachments"><span><Icon name="clip" /> {message.attachmentCount} {text.attachment}</span></div> : null}
            <div className="kira-message__foot">
              {message.createdAt && <time>{formatTime(message.createdAt, locale)}{message.role === "user" ? " ✓✓" : ""}</time>}
              {!message.streaming && <div className="kira-message-actions">
                <button type="button" onClick={() => void onMessageAction?.("copy", message)} title={text.actionCopy} aria-label={text.actionCopy}><Icon name="copy" /></button>
                {message.role === "user" && message.turnId &&
                  <button type="button" onClick={() => void onMessageAction?.("edit", message)} title={text.actionEdit} aria-label={text.actionEdit}><Icon name="edit" /></button>}
                {message.role === "assistant" && message.turnId && !message.threadOnly &&
                  <button type="button" onClick={() => void onMessageAction?.("regenerate", message)} title={text.actionRegenerate} aria-label={text.actionRegenerate}><Icon name="refresh" /></button>}
                {message.role === "assistant" && <button type="button" onClick={() => void onMessageAction?.("speak", message)} title={text.actionSpeak} aria-label={text.actionSpeak}><Icon name="speaker" /></button>}
              </div>}
            </div>
          </div>
        </div>
        {message.role === "user" && <span className="kira-user-avatar" aria-hidden="true">●</span>}
      </article>;
    })}
    <div className="kira-message-spacer" style={{ height: Math.max(0, offsets[itemCount] - offsets[end]) }} />
  </div>;
}

export default function ChatWorkspace({ locale = "fa", onActiveCharacterChange }) {
  const fa = locale === "fa";
  const text = fa ? {
    welcome: "خوش برگشتی", greeting: "امروز از کجا شروع کنیم؟", conversations: "گفتگوها",
    newChat: "گفتگوی تازه", search: "جستجوی گفتگوها", composer: "پیامت را برای کیرا بنویس...",
    send: "ارسال", stop: "توقف", noMessages: "هنوز پیامی در این گفتگو نیست.",
    noConversation: "برای شروع، یک گفتگوی تازه بساز.", unavailable: "اتصال به هسته کیرا برقرار نیست.",
    loading: "در حال بارگذاری...", retry: "تلاش دوباره", mood: "حال‌وهوا", focus: "تمرکز",
    news: "خبرها", profile: "همراه هوشمند", online: "وضعیت هسته", connected: "متصل",
    disconnected: "قطع اتصال", archived: "بایگانی", emptyConversations: "گفتگویی پیدا نشد.",
    conversationOptions: "گزینه‌های گفتگو", renameConversation: "تغییر نام", shareConversation: "کپی متن گفتگو",
    pinConversation: "سنجاق کردن", unpinConversation: "برداشتن سنجاق", deleteConversation: "انتقال به سطل",
    renameTitle: "تغییر نام گفتگو", renamePlaceholder: "نام گفتگو", renameConfirm: "ذخیره نام",
    deleteConfirmTitle: "انتقال گفتگو به سطل؟", deleteConfirmBody: "تاریخچه حذف دائمی نمی‌شود و در سطل قابل بازیابی خواهد بود.",
    deleteConfirm: "انتقال به سطل", conversationRenamed: "نام گفتگو ذخیره شد.", conversationPinned: "گفتگو سنجاق شد.",
    conversationUnpinned: "سنجاق گفتگو برداشته شد.", conversationCopied: "متن گفتگو کپی شد.", conversationTrashed: "گفتگو به سطل منتقل شد.",
    shareFailed: "کپی متن گفتگو انجام نشد.",
    attachment: "افزودن پیوست", attachmentLimit: "حداکثر ۵ فایل و مجموع ۳ مگابایت", removeAttachment: "حذف پیوست", captureScreen: "گرفتن تصویر از پنجره مجاز", captureScreenDone: "تصویر به پیوست‌ها اضافه شد", captureUnavailable: "سرویس تصویربرداری میزبان در دسترس نیست.", archiveConfirmTitle: "بایگانی گفتگو؟", archiveConfirmBody: "این گفتگو از فهرست فعال خارج می‌شود؛ تاریخچه آن حذف نخواهد شد.", confirmArchive: "بایگانی کن", cancel: "انصراف", previewAttachment: "پیش‌نمایش پیوست", activity: "فعالیت کدی", activityOpen: "جزئیات", activityEmpty: "فعلاً فعالیت کدی فعالی وجود ندارد.", activityTitle: "مراحل اجرای ابزار و کد",
    journalOpen: "بازکردن AIWU", journalTitle: "AIWU", journalRegion: "منطقه سلامت محلی میکا", journalRegionHint: "شهر و کشور را دستی وارد کن. هشدارهای محلی فقط پس از تأیید صریح فعال می‌شوند؛ مکان‌یابی خودکار در این پوسته فعال نیست.", journalCity: "شهر", journalCountry: "کشور", journalConfirmRegion: "این منطقه را برای هشدارهای محلی میکا تأیید می‌کنم", journalConfirmed: "تأیید شده", journalNotConfirmed: "تأیید نشده", journalSaveRegion: "ذخیره منطقه", journalRefresh: "به‌روزرسانی فید", journalRefreshed: "درخواست به‌روزرسانی فید ارسال شد.", journalRegionSaved: "منطقه سلامت میکا ذخیره شد.",
    gameAudio: "صدای بازی", gameAudioRunning: "در حال شنود", gameAudioStarting: "در حال راه‌اندازی", gameAudioTranscribing: "در حال تبدیل صدا به متن", gameAudioAllowed: "با Eye Mode فعال می‌شود", gameAudioBlocked: "طبق پروفایل غیرفعال", gameAudioError: "خطای ورودی صدای بازی", refreshVision: "بازخوانی وضعیت",
    tray: "مخفی‌کردن در System Tray", trayUnavailable: "System Tray در دسترس یا فعال نیست", companion: "نمایش / مخفی‌کردن شخصیت", companionFailed: "کنترل شخصیت در دسترس نیست", webSearch: "جست‌وجوی وب", imageSearch: "جست‌وجوی تصویر", today: "امروز", error: "خطا", dismiss: "بستن",
    chooseCharacter: "شخصیت", statusReady: "آماده", unavailableData: "داده‌ای در دسترس نیست",
    actionCopy: "کپی", actionEdit: "ویرایش نوبت", actionRegenerate: "تولید دوباره", actionSpeak: "خواندن با صدا",
    surprise: "غافلگیرم کن", surpriseLocal: "پیشنهاد محلی · بدون درخواست مدل", voiceLast: "خواندن آخرین پاسخ",
    retrying: "در حال اتصال مجدد...", statConversations: "گفتگوها", statMessages: "پیام‌ها", statState: "وضعیت پاسخ", responding: "در حال پاسخ"
  } : {
    welcome: "Welcome back", greeting: "Where shall we begin today?", conversations: "Conversations",
    newChat: "New chat", search: "Search conversations", composer: "Write a message to Kira...",
    send: "Send", stop: "Stop", noMessages: "There are no messages in this conversation yet.",
    noConversation: "Create a new conversation to get started.", unavailable: "Kira Core is not connected.",
    loading: "Loading...", retry: "Retry", mood: "Mood", focus: "Focus",
    news: "News", profile: "AI companion", online: "Core status", connected: "Connected",
    disconnected: "Disconnected", archived: "Archive", emptyConversations: "No conversations found.",
    conversationOptions: "Conversation options", renameConversation: "Rename", shareConversation: "Copy transcript",
    pinConversation: "Pin conversation", unpinConversation: "Unpin conversation", deleteConversation: "Move to trash",
    renameTitle: "Rename conversation", renamePlaceholder: "Conversation title", renameConfirm: "Save title",
    deleteConfirmTitle: "Move conversation to trash?", deleteConfirmBody: "The history will not be permanently deleted and can be restored from trash.",
    deleteConfirm: "Move to trash", conversationRenamed: "Conversation renamed.", conversationPinned: "Conversation pinned.",
    conversationUnpinned: "Conversation unpinned.", conversationCopied: "Conversation transcript copied.", conversationTrashed: "Conversation moved to trash.",
    shareFailed: "Could not copy the conversation transcript.",
    attachment: "Attach files", attachmentLimit: "Up to 5 files, 3 MB combined", removeAttachment: "Remove attachment", captureScreen: "Capture approved window", captureScreenDone: "Screen capture added", captureUnavailable: "The Host capture service is unavailable.", archiveConfirmTitle: "Archive conversation?", archiveConfirmBody: "This conversation will leave the active list; its history will not be deleted.", confirmArchive: "Archive", cancel: "Cancel", previewAttachment: "Attachment preview", activity: "Code activity", activityOpen: "Details", activityEmpty: "No active code activity.", activityTitle: "Tool and code execution stages",
    journalOpen: "Open AIWU", journalTitle: "AIWU", journalRegion: "Mika local health region", journalRegionHint: "Enter a city and country. Local alerts are used only after explicit confirmation; automatic location detection is not enabled in this shell.", journalCity: "City", journalCountry: "Country", journalConfirmRegion: "I confirm this region for Mika's local alerts", journalConfirmed: "Confirmed", journalNotConfirmed: "Not confirmed", journalSaveRegion: "Save region", journalRefresh: "Refresh feed", journalRefreshed: "Feed refresh requested.", journalRegionSaved: "Mika's local health region was saved.",
    gameAudio: "Game Audio", gameAudioRunning: "Listening", gameAudioStarting: "Starting", gameAudioTranscribing: "Transcribing audio", gameAudioAllowed: "Starts with Eye Mode", gameAudioBlocked: "Disabled by profile", gameAudioError: "Game audio input error", refreshVision: "Refresh status",
    tray: "Hide to System Tray", trayUnavailable: "System Tray is not available or enabled", companion: "Toggle companion", companionFailed: "Companion control is unavailable", webSearch: "Web search", imageSearch: "Image search", today: "Today", error: "Error", dismiss: "Dismiss",
    chooseCharacter: "Character", statusReady: "Ready", unavailableData: "No data available",
    actionCopy: "Copy", actionEdit: "Edit turn", actionRegenerate: "Regenerate", actionSpeak: "Read aloud",
    surprise: "Surprise me", surpriseLocal: "Local suggestion · no model request", voiceLast: "Read latest answer",
    retrying: "Reconnecting...", statConversations: "Conversations", statMessages: "Messages", statState: "Response state", responding: "Responding"
  };

  const bridgeReady = isTauriAvailable();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const onNativeFileError = event => {
      setError(formatNativeFileError(event?.detail, locale));
    };
    window.addEventListener("kira-native-file-error", onNativeFileError);
    return () => window.removeEventListener("kira-native-file-error", onNativeFileError);
  }, [locale]);
  const [characters, setCharacters] = useState([]);
  const [activeCharacterId, setActiveCharacterId] = useState("");
  const [sessionId, setSessionId] = useState("");
  const [conversations, setConversations] = useState([]);
  const [activeConversationId, setActiveConversationId] = useState("");
  const [messages, setMessages] = useState([]);
  const [hasMoreMessages, setHasMoreMessages] = useState(false);
  const [loadingOlderMessages, setLoadingOlderMessages] = useState(false);
  const [findOpen, setFindOpen] = useState(false);
  const [find, setFind] = useState("");
  const [roleFilter, setRoleFilter] = useState("");
  const [emojiOpen, setEmojiOpen] = useState(false);
  const [sideSlot, setSideSlot] = useState(null);
  useEffect(() => { setSideSlot(document.getElementById("kira-side-conversations")); }, []);
  useEffect(() => {
    const keys = event => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") { event.preventDefault(); setFindOpen(true); }
      if (event.key === "Escape") { setEmojiOpen(false); setFindOpen(false); setFind(""); }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);
  const [mood, setMood] = useState(null);
  const [news, setNews] = useState([]);
  const [newsRegion, setNewsRegion] = useState({ city: "", country: "", confirmed: false, source: "", confirmed_at: "" });
  const [newsRegionCityDraft, setNewsRegionCityDraft] = useState("");
  const [newsRegionCountryDraft, setNewsRegionCountryDraft] = useState("");
  const [newsRegionConfirmed, setNewsRegionConfirmed] = useState(false);
  const [newsSheetOpen, setNewsSheetOpen] = useState(false);
  const [newsBusy, setNewsBusy] = useState(false);
  const [webSearch, setWebSearch] = useState(false);
  const [imageSearch, setImageSearch] = useState(false);
  const [query, setQuery] = useState("");
  const [draft, setDraft] = useState("");
  const [attachments, setAttachments] = useState([]);
  const [pendingEditTurn, setPendingEditTurn] = useState(null);
  const [attachmentPreview, setAttachmentPreview] = useState(null);
  const [archiveTarget, setArchiveTarget] = useState("");
  const [conversationMenuTarget, setConversationMenuTarget] = useState("");
  const [conversationMenuPos, setConversationMenuPos] = useState(null);
  const [eyeEnabled, setEyeEnabled] = useState(false);
  const [autoSpeak, setAutoSpeak] = useState(false);
  const [liveActive, setLiveActive] = useState(false);
  const [liveBusy, setLiveBusy] = useState(false);
  const lastSpokenRef = useRef("");
  const [renameTarget, setRenameTarget] = useState("");
  const [renameDraft, setRenameDraft] = useState("");
  const [deleteTarget, setDeleteTarget] = useState("");
  const [activityRows, setActivityRows] = useState([]);
  const [activityVisibleRows, setActivityVisibleRows] = useState([]);
  const [activityStatus, setActivityStatus] = useState("");
  const [activityActive, setActivityActive] = useState(false);
  const [activitySheetOpen, setActivitySheetOpen] = useState(false);
  const [kodeOutputs, setKodeOutputs] = useState([]);
  const [localMessages, setLocalMessages] = useState([]);
  const [captureAvailable, setCaptureAvailable] = useState(false);
  const [trayAvailable, setTrayAvailable] = useState(false);
  const [attachmentBusy, setAttachmentBusy] = useState(false);
  const [busy, setBusy] = useState(false);
  const [activeRequestId, setActiveRequestId] = useState("");
  const [toolProgress, setToolProgress] = useState([]);
  const [toolProgressRequestId, setToolProgressRequestId] = useState("");
  const [streamingText, setStreamingTextRaw] = useState("");
  const streamBufferRef = useRef("");
  const streamFrameRef = useRef(0);
  const streamBytesRef = useRef(0);
  const streamTruncatedRef = useRef(false);
  // Resets are immediate and drop any buffered chunks; appends are batched to one render per frame.
  const setStreamingText = useCallback(value => {
    if (typeof value === "function") {
      streamBufferRef.current = "";
      streamBytesRef.current = 0;
      streamTruncatedRef.current = false;
      setStreamingTextRaw(value);
      return;
    }
    const bounded = takeUtf8Prefix(value, MAX_STREAM_DISPLAY_BYTES);
    streamBufferRef.current = "";
    streamBytesRef.current = bounded.bytes;
    streamTruncatedRef.current = bounded.truncated;
    if (streamFrameRef.current) { cancelAnimationFrame(streamFrameRef.current); streamFrameRef.current = 0; }
    setStreamingTextRaw(bounded.text);
  }, []);
  const appendStreamChunk = useCallback(chunk => {
    const bounded = appendUtf8WithinLimit(
      streamBytesRef.current,
      String(chunk),
      MAX_STREAM_DISPLAY_BYTES
    );
    streamBytesRef.current += bounded.bytes;
    streamTruncatedRef.current ||= bounded.truncated;
    if (bounded.text) streamBufferRef.current += bounded.text;
    if (streamFrameRef.current || !bounded.text) return;
    streamFrameRef.current = requestAnimationFrame(() => {
      streamFrameRef.current = 0;
      const pending = streamBufferRef.current;
      streamBufferRef.current = "";
      if (pending) setStreamingTextRaw(value => value + pending);
    });
  }, []);
  useEffect(() => () => { if (streamFrameRef.current) cancelAnimationFrame(streamFrameRef.current); }, []);
  const flushStreamBuffer = useCallback(() => {
    const pending = streamBufferRef.current;
    const frame = streamFrameRef.current;
    streamBufferRef.current = "";
    streamFrameRef.current = 0;
    flushPendingStreamText(pending, frame, cancelAnimationFrame, chunk => {
      setStreamingTextRaw(value => value + chunk);
    });
  }, []);
  const [statusMessage, setStatusMessage] = useState("");
  const [restorableId, setRestorableId] = useState("");
  const isBusy = busy || activityActive;
  const supplementalMessages = useMemo(
    () => [...localMessages, ...kodeOutputs],
    [localMessages, kodeOutputs]
  );
  const visibleMessages = useMemo(() => {
    const query = find.trim().toLowerCase();
    return messages.filter(item =>
      (!roleFilter || item.role === roleFilter)
      && String(item.text || "").toLowerCase().includes(query)
    );
  }, [messages, roleFilter, find]);
  const streamSequence = useRef(0);
  const streamGenerationRef = useRef(0);
  const pendingKodeAnchorRef = useRef(null);
  const kodeRunAnchorsRef = useRef(new Map());
  const fileInputRef = useRef(null);
  const activeCharacterRef = useRef("");
  const activityWasActiveRef = useRef(false);
  const activeSessionRef = useRef("");
  const activeConversationRef = useRef("");
  const messageLoadGuardRef = useRef(createMessageLoadGuard());
  const requestIdRef = useRef("");
  const nextLocalIdRef = useRef(null);
  if (nextLocalIdRef.current === null) nextLocalIdRef.current = createLocalIdGenerator();
  const nextLocalId = (prefix) => nextLocalIdRef.current(prefix);

  const call = useCallback((command, payload = {}, characterId) =>
    callCore(command, payload, characterId), []);

  const [desktopKill, setDesktopKill] = useState(false);
  const toggleDesktopKill = async () => {
    try {
      const res = await call("desktop.kill", { engaged: !desktopKill }, "kira");
      setDesktopKill(res?.engaged === true);
    } catch {
      setStatusMessage(fa ? "تغییر وضعیت توقف اضطراری انجام نشد." : "Could not change the desktop kill switch.");
    }
  };

  const callShell = useCallback(async (method, ...args) => {
    const nativeMethod = window.kiraShell?.[method];
    if (typeof nativeMethod !== "function") return false;
    return await nativeMethod(...args);
  }, []);

  const refreshTrayAvailability = useCallback(async () => {
    try {
      const available = await callShell("hasSystemTray");
      setTrayAvailable(available === true);
    } catch {
      setTrayAvailable(false);
    }
  }, [callShell]);

  const notifyShell = useCallback((title, message) => {
    void callShell("showNotification", title, message).catch(() => {});
  }, [callShell]);

  const copyToClipboard = useCallback(async value => {
    let copied = false;
    try {
      copied = await callShell("copyText", String(value ?? ""));
    } catch {
      copied = false;
    }
    if (copied === true) return;
    const writeText = window.navigator?.clipboard?.writeText;
    if (typeof writeText !== "function") throw new Error(fa ? "کلیپ‌بورد در میزبان در دسترس نیست." : "Clipboard access is unavailable in this host.");
    await writeText.call(window.navigator.clipboard, String(value ?? ""));
  }, [callShell, fa]);

  const loadMessages = useCallback(async (characterId, conversationId) => {
    const token = messageLoadGuardRef.current.beginLoad(characterId || "", conversationId || "");
    if (!characterId || !conversationId) {
      setMessages([]);
      setHasMoreMessages(false);
      setLoadingOlderMessages(false);
      return;
    }
    const result = await call("chat.get_messages", {
      character_id: characterId, conversation_id: conversationId, limit: CHAT_MESSAGE_PAGE_SIZE
    }, characterId);
    if (!messageLoadGuardRef.current.isCurrent(token)) return;
    const loaded = listOf(result).map(normalizeMessage);
    setMessages(loaded);
    setHasMoreMessages(loaded.length === CHAT_MESSAGE_PAGE_SIZE);
    setLoadingOlderMessages(false);
  }, [call]);

  const loadOlderMessages = useCallback(async () => {
    if (loadingOlderMessages || !hasMoreMessages || !activeCharacterRef.current || !activeConversationRef.current) return;
    const beforeId = Number(messages[0]?.id);
    if (!Number.isSafeInteger(beforeId) || beforeId <= 0) {
      setHasMoreMessages(false);
      return;
    }
    setLoadingOlderMessages(true);
    const token = messageLoadGuardRef.current.beginOlder();
    try {
      const result = await call("chat.get_messages", {
        character_id: activeCharacterRef.current,
        conversation_id: activeConversationRef.current,
        limit: CHAT_MESSAGE_PAGE_SIZE,
        before_id: beforeId
      }, activeCharacterRef.current);
      if (!messageLoadGuardRef.current.isCurrent(token)) return;
      const older = listOf(result).map(normalizeMessage);
      setMessages(current => [...older, ...current]);
      setHasMoreMessages(older.length === CHAT_MESSAGE_PAGE_SIZE);
    } catch (cause) {
      if (!messageLoadGuardRef.current.isCurrent(token)) return;
      setError(cause instanceof Error ? cause.message : (fa ? "بارگذاری پیام‌های قدیمی‌تر ناموفق بود." : "Could not load older messages."));
    } finally {
      if (messageLoadGuardRef.current.isCurrent(token)) setLoadingOlderMessages(false);
    }
  }, [call, hasMoreMessages, loadingOlderMessages, messages]);

  const loadConversations = useCallback(async (characterId, preferredId) => {
    if (!characterId) return [];
    const result = await call("chat.list_conversations", { character_id: characterId, statuses: ["active", "closed"] }, characterId);
    const items = listOf(result);
    setConversations(items);
    const selected = items.find(item => conversationIdOf(item) === preferredId) || items[0] || null;
    const selectedId = selected ? conversationIdOf(selected) : "";
    if (activeConversationRef.current && activeConversationRef.current !== selectedId) {
      setPendingEditTurn(null);
      setDraft("");
      setAttachments([]);
    }
    setActiveConversationId(selectedId);
    activeConversationRef.current = selectedId;
    await loadMessages(characterId, selectedId);
    return items;
  }, [call, loadMessages]);

  const loadWorkspace = useCallback(async () => {
    if (!bridgeReady) return;
    const previousCharacterId = activeCharacterRef.current;
    const previousConversationId = activeConversationRef.current;
    setLoading(true);
    setError("");
    try {
      const [settingsResult, characterResult, sessionResult] = await Promise.all([
        call("settings.get", { keys: ["active_character_id", "web_search", "image_search", "news_health_region"] }),
        call("character.list", {}),
        call("session.list", {})
      ]);
      const settings = settingsResult?.values || settingsResult || {};
      setWebSearch(Boolean(settings.web_search));
      setImageSearch(Boolean(settings.image_search));
      const savedNewsRegion = normalizeNewsRegion(settings.news_health_region);
      setNewsRegion(savedNewsRegion);
      setNewsRegionCityDraft(savedNewsRegion.city);
      setNewsRegionCountryDraft(savedNewsRegion.country);
      setNewsRegionConfirmed(savedNewsRegion.confirmed);
      const availableCharacters = listOf(characterResult).map(item => ({
        ...item, id: characterIdOf(item), name: String(item?.name || item?.display_name || characterIdOf(item))
      })).filter(item => item.id);
      setCharacters(availableCharacters);
      const preferred = String(settings.active_character_id || "");
      const chosen = availableCharacters.find(item => item.id === preferred) ||
        availableCharacters.find(item => item.id === "kira") || availableCharacters[0];
      if (!chosen) throw new Error(fa ? "هیچ شخصیتی از هسته دریافت نشد." : "Core returned no characters.");
      const characterId = chosen.id;
      setActiveCharacterId(characterId);
      activeCharacterRef.current = characterId;
      onActiveCharacterChange?.(characterId);

      const sessions = listOf(sessionResult);
      // session.list returns authoritative SessionContext records without a status field.
      // A live session is identified by its character owner and session_id.
      let session = sessions.find(item =>
        String(item.character_id || item.cid || "") === characterId &&
        Boolean(String(item.session_id || ""))
      );
      if (!session || !session.session_id) {
        session = await call("session.create", { character_id: characterId }, characterId);
      } else {
        const activated = await call("session.activate", { session_id: session.session_id, character_id: characterId }, characterId);
        if (sessionActivationSucceeded(activated, session.session_id)) {
          if (activated && typeof activated === "object") session = activated;
        } else {
          throw new Error(fa ? "نشست زنده شخصیت قابل فعال‌سازی نیست." : "The character's live session could not be activated.");
        }
      }
      const nextSessionId = String(session?.session_id || "");
      if (!nextSessionId) throw new Error(fa ? "نشست فعال دریافت نشد." : "No active session was returned.");
      setSessionId(nextSessionId);
      activeSessionRef.current = nextSessionId;

      const conversationsResult = await call("chat.list_conversations", { character_id: characterId, statuses: ["active", "closed"] }, characterId);
      const conversationItems = listOf(conversationsResult);
      setConversations(conversationItems);
      const preferredConversation = String(session?.conversation_id || "");
      const selected = conversationItems.find(item => conversationIdOf(item) === preferredConversation) || conversationItems[0] || null;
      const selectedId = selected ? conversationIdOf(selected) : "";
      setActiveConversationId(selectedId);
      activeConversationRef.current = selectedId;
      if (previousCharacterId !== characterId || (previousConversationId && previousConversationId !== selectedId)) {
        setAttachments([]);
        setDraft("");
        setPendingEditTurn(null);
        setKodeOutputs([]);
        pendingKodeAnchorRef.current = null;
        kodeRunAnchorsRef.current.clear();
        setLocalMessages([]);
      }
      if (selectedId) {
        const bound = await call("session.activate", { session_id: nextSessionId, character_id: characterId, conversation_id: selectedId }, characterId);
        if (!sessionActivationSucceeded(bound, nextSessionId)) throw new Error(fa ? "گفتگوی انتخاب‌شده به نشست متصل نشد." : "Could not bind the selected conversation to the session.");
      }
      await loadMessages(characterId, selectedId);
      try {
        const activity = await call("chat.activity_snapshot", {}, characterId);
        setActivityRows(Array.isArray(activity?.items) ? activity.items : []);
        setActivityVisibleRows(Array.isArray(activity?.visible_rows) ? activity.visible_rows : []);
        setActivityStatus(String(activity?.status || ""));
        activityWasActiveRef.current = activity?.active === true;
        setActivityActive(activityWasActiveRef.current);
      } catch {
        setActivityRows([]);
        setActivityVisibleRows([]);
        setActivityStatus("");
        activityWasActiveRef.current = false;
        setActivityActive(false);
      }
      try {
        const vision = await call("vision.get_state", {}, characterId);
        setCaptureAvailable(vision?.capture_available === true && vision?.eye_mode_enabled === true);
        setEyeEnabled(vision?.eye_mode_enabled === true);
      } catch {
        setCaptureAvailable(false);
        setEyeEnabled(false);
      }

      try { setMood(await call("mood.current", { character_id: characterId }, characterId)); }
      catch { setMood(null); }
      try { setNews(listOf(await call("news.list", { character_id: characterId, limit: 6 }, characterId))); }
      catch { setNews([]); }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setLoading(false);
    }
  }, [call, fa, loadMessages, bridgeReady]);

  useEffect(() => {
    void refreshTrayAvailability();
  }, [refreshTrayAvailability]);

  useEffect(() => {
    if (bridgeReady) {
      void refreshTrayAvailability();
      void loadWorkspace();
    }
  }, [bridgeReady, loadWorkspace, refreshTrayAvailability]);

  const refreshActiveConversation = useCallback(async expectedGeneration => {
    const characterId = activeCharacterRef.current;
    const conversationId = activeConversationRef.current;
    if (!characterId || !conversationId) return false;
    try {
      const result = await call("chat.get_messages", {
        character_id: characterId, conversation_id: conversationId, limit: CHAT_MESSAGE_PAGE_SIZE
      }, characterId);
      // A newer turn may start while the completed turn's history request is in flight.
      // Never let that stale result replace the new turn's optimistic/streaming state.
      if (expectedGeneration !== undefined && expectedGeneration !== streamGenerationRef.current) return false;
      const loaded = listOf(result).map(normalizeMessage);
      setMessages(loaded);
      setHasMoreMessages(loaded.length === CHAT_MESSAGE_PAGE_SIZE);
      setLoadingOlderMessages(false);
      return true;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      return false;
    }
  }, [call]);

  // Keep the last streamed text visible until the authoritative transcript has been
  // loaded. Clearing it before chat.get_messages resolves creates a blank response gap.
  const refreshAndClearStreamingText = useCallback(async generation => {
    const refreshed = await refreshActiveConversation(generation);
    if (refreshed && generation === streamGenerationRef.current) setStreamingText("");
    return refreshed;
  }, [refreshActiveConversation, setStreamingText]);

  // The Core records Kira's emotion when a user message and a reply are committed. Re-read
  // mood.current after each turn and periodically (emotions decay over time). A failed
  // refresh keeps the last known mood instead of resetting the wave to its default.
  const refreshMood = useCallback(async () => {
    const characterId = activeCharacterRef.current;
    if (!characterId) return;
    try {
      const next = await call("mood.current", { character_id: characterId }, characterId);
      if (characterId === activeCharacterRef.current) setMood(next);
    } catch { /* keep the previous mood */ }
  }, [call]);

  useEffect(() => {
    if (!bridgeReady) return undefined;
    const timer = window.setInterval(() => { if (!document.hidden) void refreshMood(); }, 30000);
    return () => window.clearInterval(timer);
  }, [bridgeReady, refreshMood]);

  useEffect(() => {
    const onEvent = raw => {
      let envelope;
      try { envelope = typeof raw === "string" ? JSON.parse(raw) : raw; }
      catch { return; }
      if (envelope?.kind === "stream") {
        const stream = envelope.stream || {};
        if (stream.character_id && activeCharacterRef.current && stream.character_id !== activeCharacterRef.current) return;
        if (stream.session_id && activeSessionRef.current && stream.session_id !== activeSessionRef.current) return;
        if (stream.request_id && requestIdRef.current && stream.request_id !== requestIdRef.current) return;
        if (Number(stream.sequence || 0) <= streamSequence.current) return;
        streamSequence.current = Number(stream.sequence || 0);
        if (stream.truncated === true) streamTruncatedRef.current = true;
        if (stream.chunk) {
          appendStreamChunk(String(stream.chunk));
          window.dispatchEvent(new CustomEvent("kira-performance-stream-chunk", {
            detail: { sequence: Number(stream.sequence || 0), chunkLength: String(stream.chunk).length }
          }));
        }
        if (stream.done) {
          if (stream.truncated === true || streamTruncatedRef.current) {
            setStatusMessage(fa
              ? "نمایش زنده به سقف ۴ مگابایت رسید؛ نسخهٔ ذخیره‌شدهٔ پاسخ را از تاریخچه ببین."
              : "Live display reached its 4 MiB limit; the saved response is available in chat history.");
          }
          const completedGeneration = streamGenerationRef.current;
          setBusy(false);
          setActiveRequestId("");
          requestIdRef.current = "";
          setToolProgressRequestId("");
          setToolProgress(current => finishToolProgress(current, "cancelled"));
          flushStreamBuffer();
          void refreshAndClearStreamingText(completedGeneration);
        }
        return;
      }
      if (envelope?.kind !== "event") return;
      const event = envelope.event || {};
      if (event.event_id === "evt-lagged") {
        const completedGeneration = streamGenerationRef.current;
        setBusy(false);
        setActiveRequestId("");
        requestIdRef.current = "";
        setToolProgressRequestId("");
        setToolProgress(current => finishToolProgress(current, "failed"));
        flushStreamBuffer();
        // EventHub dropped events; reload all active read models instead of trusting partial deltas.
        void loadWorkspace().finally(() => {
          if (completedGeneration === streamGenerationRef.current) setStreamingText("");
        });
        return;
      }
      const eventCharacter = event.character_id || event.payload?.character_id;
      if (eventCharacter && activeCharacterRef.current && eventCharacter !== activeCharacterRef.current) return;
      const eventSession = event.session_id || event.payload?.session_id;
      if (eventSession && activeSessionRef.current && eventSession !== activeSessionRef.current) return;
      const type = event.event_type;
      if (type === "session_compacted") {
        const payload = event.payload || {};
        if (String(payload.conversation_id || "") !== activeConversationRef.current) return;
        void refreshActiveConversation();
        if (payload.automatic !== true) {
          setBusy(false);
          setStatusMessage(fa
            ? "نشست فشرده شد؛ ادامهٔ گفتگو آماده است."
            : "Session compacted. Conversation can continue.");
        } else {
          setStatusMessage(fa ? "نشست به‌صورت خودکار فشرده شد." : "Session compacted automatically.");
        }
      }
      if (type === "session_compaction_failed") {
        const payload = event.payload || {};
        if (String(payload.conversation_id || "") !== activeConversationRef.current) return;
        setBusy(false);
        setStatusMessage("");
        setError(String(payload.message || (fa ? "فشرده‌سازی نشست ناموفق بود." : "Session compaction failed.")));
      }
      if (type === "chat.activity") {
        const payload = event.payload || {};
        const nextActive = payload.active === true;
        const wasActive = activityWasActiveRef.current;
        activityWasActiveRef.current = nextActive;
        setActivityRows(Array.isArray(payload.items) ? payload.items : []);
        setActivityVisibleRows(Array.isArray(payload.visible_rows) ? payload.visible_rows : []);
        setActivityStatus(String(payload.status || ""));
        setActivityActive(nextActive);
        if (wasActive && !nextActive && document.hidden) {
          notifyShell(text.activity, String(payload.status || text.statusReady));
        }
      }
      if (type === "chat.screenshot_attachment") {
        const screenshot = screenshotMessageFromEvent(event.payload || {}, {
          activeRequestId: requestIdRef.current,
          toolProgressRequestId,
          eventCharacter: String(eventCharacter || ""),
          activeCharacter: String(activeCharacterRef.current || ""),
          eventSession: String(eventSession || ""),
          activeSession: String(activeSessionRef.current || ""),
          locale: fa ? "fa" : "en",
          createdAt: new Date().toISOString()
        });
        if (screenshot) {
          setLocalMessages(current => current.some(item => item.id === screenshot.id)
            ? current
            : [...current, screenshot]);
        }
      }
      if (type === "chat.code_output") {
        const payload = event.payload || {};
        const outputText = String(payload.text || "").trim();
        const runId = String(payload.run_id || "").trim();
        const chatToolEvent = ["tool_call", "tool_result", "tool_error", "approval"].includes(String(payload.kind || ""));
        const isCurrentChatTool = Boolean(runId && (
          runId === requestIdRef.current || runId === toolProgressRequestId
        ));
        if (chatToolEvent && isCurrentChatTool) {
          setToolProgress(current => updateToolProgress(current, {
            kind: String(payload.kind || ""),
            name: String(payload.text || ""),
            eventId: String(event.event_id || "")
          }));
        }
        if (payload.kind === "approval" && runId) {
          const isChatApproval = runId === requestIdRef.current || runId === toolProgressRequestId;
          const approvalCharacter = String(eventCharacter || activeCharacterRef.current || "kira");
          const approvalSession = String(eventSession || activeSessionRef.current || "");
          if (!approvalSession) {
            setError(fa
              ? "شناسهٔ نشست برای ارسال تأیید ابزار در دسترس نیست."
              : "The session id for tool approval is unavailable.");
            if (isChatApproval) {
              setToolProgress(current => finishToolProgress(current, "failed"));
              void call("chat.cancel_request", {
                request_id: runId,
                partial_status: "interrupted"
              }, approvalCharacter).catch(cancelCause => {
                const cancelDetail = cancelCause instanceof Error ? cancelCause.message : String(cancelCause);
                setStatusMessage(fa
                  ? `لغو درخواست بدون شناسهٔ نشست پس از شکست تأیید ناموفق بود: ${cancelDetail}`
                  : `Could not cancel the Chat request after approval failed: ${cancelDetail}`);
              });
            }
          } else {
            void requestOwnerApproval(outputText || "Kira tool approval").then(approved =>
              call("coding.approve", {
                session_id: approvalSession,
                character_id: approvalCharacter,
                run_id: runId,
                approved
              }, approvalCharacter)
            ).then(result => {
              if (result !== true) throw new Error("The Host did not accept the tool approval.");
            }).catch(cause => {
              const detail = cause instanceof Error ? cause.message : String(cause);
              setError(fa
                ? `ارسال تأیید ابزار ناموفق بود: ${detail}`
                : `Could not deliver the tool approval: ${detail}`);
              if (isChatApproval) {
                setToolProgress(current => finishToolProgress(current, "failed"));
                void call("chat.cancel_request", {
                  request_id: runId,
                  partial_status: "interrupted"
                }, approvalCharacter).catch(cancelCause => {
                  const cancelDetail = cancelCause instanceof Error ? cancelCause.message : String(cancelCause);
                  setStatusMessage(fa
                    ? `لغو درخواست پس از شکست تأیید هم ناموفق بود: ${cancelDetail}`
                    : `The Chat request could not be cancelled after approval delivery failed: ${cancelDetail}`);
                });
              }
            });
          }
        }
        const pendingAnchor = pendingKodeAnchorRef.current;
        const eventCharacterId = String(eventCharacter || activeCharacterRef.current || "");
        const eventSessionId = String(eventSession || activeSessionRef.current || "");
        const anchor = (runId && kodeRunAnchorsRef.current.get(runId)) || (
          pendingAnchor
          && pendingAnchor.characterId === eventCharacterId
          && pendingAnchor.sessionId === eventSessionId
            ? pendingAnchor
            : null
        );
        if (outputText && runId && anchor?.turnId
          && anchor.characterId === activeCharacterRef.current
          && anchor.conversationId === activeConversationRef.current) {
          // Kode may publish its first event before coding.start resolves. The pending
          // anchor handles that race; the run-id map handles every later event.
          kodeRunAnchorsRef.current.set(runId, anchor);
          setKodeOutputs(current => [...current, {
            id: "kode-output-" + String(envelope.event?.event_id || Date.now()),
            role: "assistant",
            kind: String(payload.kind || payload.role || "assistant"),
            text: outputText,
            turnId: anchor.turnId,
            runId,
            threadOnly: true,
            createdAt: envelope.event?.timestamp || null
          }]);
        }
      }
      if (type === "request_started" || type === "request_submitted") {
        const requestId = String(event.request_id || event.payload?.request_id || "").trim();
        if (requestId) {
          requestIdRef.current = requestId;
          setActiveRequestId(requestId);
          setToolProgressRequestId(requestId);
        }
        setBusy(true);
      }
      // A request emits message_saved for both its user and assistant rows. The terminal
      // event performs one authoritative reload; refreshing on each save duplicates work
      // and can temporarily render the persisted reply beside its still-visible stream.
      if (type === "history_loaded" || (type === "message_saved" && !event.request_id)) {
        void refreshActiveConversation();
      }
      if (type === "request_completed" || type === "request_failed" || type === "request_cancelled") {
        if (event.request_id && requestIdRef.current && event.request_id !== requestIdRef.current) return;
        if (event.payload?.truncated === true || streamTruncatedRef.current) {
          setStatusMessage(fa
            ? "پاسخ از سقف نمایش زندهٔ ۴ مگابایت بیشتر بود؛ متن ذخیره‌شده را در تاریخچه ببین."
            : "The response exceeded the 4 MiB live-display limit; see chat history for the saved text.");
        }
        if (document.hidden && !activityWasActiveRef.current && type !== "request_cancelled") {
          notifyShell(
            type === "request_failed" ? text.error : "Kira",
            type === "request_failed" ? String(event.payload?.message || text.error) : (fa ? "پاسخ آماده است." : "A response is ready.")
          );
        }
        const completedGeneration = streamGenerationRef.current;
        setBusy(false);
        setActiveRequestId("");
        requestIdRef.current = "";
        setToolProgressRequestId("");
        if (type === "request_failed") {
          setToolProgress(current => finishToolProgress(current, "failed"));
        } else if (type === "request_cancelled") {
          setToolProgress(current => finishToolProgress(current, "cancelled"));
        }
        flushStreamBuffer();
        void refreshAndClearStreamingText(completedGeneration);
        void refreshMood();
        if (type === "request_failed") {
          const code = String(event.payload?.code || "").trim();
          const fallback = fa
            ? (code ? `پاسخ‌دهی متوقف شد (کد خطا: ${code}).` : "پاسخ‌دهی با خطا متوقف شد.")
            : (code ? `The response failed (error code: ${code}).` : "The request failed.");
          const known = {
            bad_request: fa ? "ارائه‌دهنده درخواست را نپذیرفت؛ مدل و پارامترهای درخواست را بررسی کنید." : "The provider rejected the request. Check the model and request parameters.",
            credential_rejected: fa ? "کلید API از طرف ارائه‌دهنده رد شد. کلید را در تنظیمات → ارائه‌دهنده‌ها دوباره وارد کنید یا دسترسی آن را بررسی کنید." : "The provider rejected the API key. Re-enter it in Settings → Providers or check its permissions.",
            credential_unreadable: fa ? "کلید ذخیره‌شده با این کاربر ویندوز قابل خواندن نیست. آن را در تنظیمات → ارائه‌دهنده‌ها دوباره وارد کنید." : "The saved key cannot be read by this Windows user. Re-enter it in Settings → Providers.",
            credential_not_configured: fa ? "کلید API تنظیم نشده است. آن را در تنظیمات → ارائه‌دهنده‌ها وارد کنید." : "No API key is set. Add it in Settings → Providers.",
            quota: fa ? "سهمیه یا محدودیت نرخ ارائه‌دهنده تمام شده است. کمی بعد دوباره تلاش کنید." : "Provider quota or rate limit reached. Try again shortly.",
            response_truncated: fa ? "پاسخ Gemini به سقف توکن خروجی رسید و کامل نشده است. متن دریافت‌شده ناقص است؛ درخواست را کوتاه‌تر یا در چند بخش ارسال کن." : "Gemini reached its output token limit before completing the answer. The received text is incomplete; shorten the request or split it into parts.",
            response_incomplete: fa ? "Gemini برای ادامه پاسخ به توکن ادامه نیاز داشت، اما ادامه خودکار هنوز پشتیبانی نمی‌شود. متن فعلی کامل نیست." : "Gemini requested a continuation token, but automatic continuation is not supported yet. The current text is incomplete.",
            stream_incomplete: fa ? "جریان پاسخ Gemini پیش از اعلام پایان طبیعی قطع شد. متن دریافت‌شده کامل نیست؛ دوباره تلاش کن." : "The Gemini stream ended before reporting a natural completion. The received text is incomplete; retry the request.",
            model_not_found: fa ? "مدل انتخاب‌شده پیدا نشد. مدل مسیر را در تنظیمات بررسی کنید." : "The selected model was not found. Check the route's model in Settings.",
            provider_unreachable: fa ? "ارتباط با ارائه‌دهنده برقرار نشد. وضعیت سرویس و مسیر شبکه (DNS/TLS) را بررسی کنید." : "Could not establish a connection to the provider. Check provider availability and the network path (DNS/TLS).",
          };
          setError(formatRequestFailure({
            code,
            detail: event.payload?.detail,
            message: event.payload?.message,
            fallback,
            known,
          }));
        }
      }
    };
    let cancelled = false;
    let unlisten;
    void subscribeEvents(onEvent).then(stop => {
      if (cancelled) stop();
      else unlisten = stop;
    }).catch(() => {
      if (!cancelled) setError(fa ? "اتصال جریان رویدادهای هسته برقرار نشد." : "Could not connect to the Core event stream.");
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [fa, appendStreamChunk, flushStreamBuffer, setStreamingText, refreshActiveConversation, refreshAndClearStreamingText, refreshMood, loadWorkspace, notifyShell, text.activity, text.statusReady, text.gameAudioError, text.error]);

  const selectConversation = async item => {
    const id = conversationIdOf(item);
    if (isBusy || !id || id === activeConversationRef.current) return;
    setError("");
    try {
      const activated = await call("session.activate", {
        session_id: activeSessionRef.current, character_id: activeCharacterRef.current, conversation_id: id
      }, activeCharacterRef.current);
      if (!sessionActivationSucceeded(activated, activeSessionRef.current)) throw new Error(fa ? "تغییر گفتگوی فعال ناموفق بود." : "Could not activate the selected conversation.");
      setActiveConversationId(id);
      activeConversationRef.current = id;
      setPendingEditTurn(null);
      setDraft("");
      setAttachments([]);
      setMessages([]);
      setKodeOutputs([]);
      pendingKodeAnchorRef.current = null;
      kodeRunAnchorsRef.current.clear();
      setLocalMessages([]);
      await loadMessages(activeCharacterRef.current, id);
    } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)); }
  };

  const createConversation = async () => {
    if (isBusy || !activeCharacterRef.current) return false;
    setError("");
    try {
      const created = await call("chat.create_conversation", { character_id: activeCharacterRef.current }, activeCharacterRef.current);
      const id = conversationIdOf(created);
      if (!id) throw new Error(fa ? "شناسه گفتگوی تازه دریافت نشد." : "Core did not return a conversation id.");
      const activated = await call("session.activate", {
        session_id: activeSessionRef.current, character_id: activeCharacterRef.current, conversation_id: id
      }, activeCharacterRef.current);
      if (!sessionActivationSucceeded(activated, activeSessionRef.current)) throw new Error(fa ? "گفتگوی تازه فعال نشد." : "Could not activate the new conversation.");
      const item = { ...created, id, title: created.title || (fa ? "گفتگوی تازه" : "New conversation") };
      setConversations(current => [item, ...current.filter(row => conversationIdOf(row) !== id)]);
      setActiveConversationId(id);
      activeConversationRef.current = id;
      setPendingEditTurn(null);
      setDraft("");
      setAttachments([]);
      setMessages([]);
      setKodeOutputs([]);
      pendingKodeAnchorRef.current = null;
      kodeRunAnchorsRef.current.clear();
      setLocalMessages([]);
      setStatusMessage(fa ? "گفتگوی تازه ساخته شد." : "New conversation created.");
      return true;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      return false;
    }
  };

  const changeCharacter = async characterId => {
    if (isBusy || attachmentBusy || !characterId || characterId === activeCharacterRef.current) return;
    setLoading(true);
    setError("");
    try {
      const activatedCharacter = await call("character.set_active", { character_id: characterId }, characterId);
      if (activatedCharacter === false || activatedCharacter?.success === false) throw new Error(fa ? "تغییر شخصیت فعال تأیید نشد." : "Core did not confirm the active character change.");
      // Host is the durable owner; synchronize both UI read models as soon as it confirms.
      setActiveCharacterId(characterId);
      activeCharacterRef.current = characterId;
      onActiveCharacterChange?.(characterId);
      const sessionResult = await call("session.list", {});
      const sessions = listOf(sessionResult);
      // session.list returns authoritative SessionContext records without a status field.
      // A live session is identified by its character owner and session_id.
      let session = sessions.find(item =>
        String(item.character_id || item.cid || "") === characterId &&
        Boolean(String(item.session_id || ""))
      );
      if (!session || !session.session_id) session = await call("session.create", { character_id: characterId }, characterId);
      else {
        const activated = await call("session.activate", { session_id: session.session_id, character_id: characterId }, characterId);
        if (sessionActivationSucceeded(activated, session.session_id)) {
          if (activated && typeof activated === "object") session = activated;
        } else {
          throw new Error(fa ? "نشست زنده شخصیت قابل فعال‌سازی نیست." : "The character's live session could not be activated.");
        }
      }
      const nextSessionId = String(session?.session_id || "");
      if (!nextSessionId) throw new Error(fa ? "نشست شخصیت فعال نشد." : "Could not activate the character session.");
      setPendingEditTurn(null);
      setDraft("");
      setAttachments([]);
      setSessionId(nextSessionId);
      activeSessionRef.current = nextSessionId;
      const result = await call("chat.list_conversations", { character_id: characterId }, characterId);
      const items = listOf(result);
      setConversations(items);
      const selected = items[0] || null;
      const id = selected ? conversationIdOf(selected) : "";
      setActiveConversationId(id);
      activeConversationRef.current = id;
      if (id) {
        const bound = await call("session.activate", { session_id: nextSessionId, character_id: characterId, conversation_id: id }, characterId);
        if (!sessionActivationSucceeded(bound, nextSessionId)) throw new Error(fa ? "گفتگوی انتخاب‌شده به نشست متصل نشد." : "Could not bind the selected conversation to the session.");
      }
      await loadMessages(characterId, id);
      try { setMood(await call("mood.current", { character_id: characterId }, characterId)); }
      catch { setMood(null); }
      setStreamingText("");
      setBusy(false);
      setActiveRequestId("");
      requestIdRef.current = "";
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setLoading(false);
    }
  };

  const addFiles = async fileList => {
    const files = Array.from(fileList || []);
    if (!files.length || attachmentBusy) return;
    setAttachmentBusy(true);
    try {
      if (attachments.length + files.length > MAX_ATTACHMENT_COUNT) {
        throw new Error(fa ? "حداکثر ۵ فایل را می‌توان پیوست کرد." : "You can attach up to 5 files.");
      }
      const existingBytes = attachments.reduce((sum, item) => sum + item.size, 0);
      const added = [];
      let addedBytes = 0;
      for (const file of files) {
        const dot = file.name.lastIndexOf(".");
        const extension = dot >= 0 ? file.name.slice(dot).toLowerCase() : "";
        if (!SUPPORTED_ATTACHMENT_EXTENSIONS.has(extension)) {
          throw new Error(fa ? "این نوع فایل پشتیبانی نمی‌شود: " + file.name : "Unsupported file type: " + file.name);
        }
        if (!file.size) throw new Error(fa ? "فایل خالی قابل پیوست نیست: " + file.name : "Empty files cannot be attached: " + file.name);
        const kind = IMAGE_ATTACHMENT_EXTENSIONS.has(extension) ? "image" : "file";
        const maxBytes = kind === "image" ? MAX_IMAGE_ATTACHMENT_BYTES : MAX_FILE_ATTACHMENT_BYTES;
        if (file.size > maxBytes) {
          throw new Error(fa ? "حجم فایل از محدودیت مجاز بیشتر است: " + file.name : "File exceeds the supported size: " + file.name);
        }
        addedBytes += file.size;
        if (existingBytes + addedBytes > MAX_ATTACHMENT_TOTAL_BYTES) {
          throw new Error(fa ? "مجموع پیوست‌ها نباید بیشتر از ۳ مگابایت باشد." : "Combined attachments must not exceed 3 MB.");
        }
        const b64 = kind === "image" ? await readFileAsBase64(file) : "";
        const text = kind === "file" ? await readFileAsText(file) : "";
        const attachment = {
          id: nextLocalId("attachment"),
          name: file.name,
          kind,
          b64,
          text,
          size: file.size,
          mime: file.type || (kind === "image" ? "image/*" : "text/plain")
        };
        const candidate = [...attachments, ...added, attachment];
        const wireBytes = new TextEncoder().encode(JSON.stringify(candidate)).byteLength;
        if (wireBytes > MAX_ATTACHMENT_WIRE_BYTES) {
          throw new Error(fa ? "حجم دادهٔ پیوست پس از کدگذاری از حد مجاز بیشتر است." : "Encoded attachments exceed the IPC size budget.");
        }
        added.push(attachment);
      }
      setAttachments(current => [...current, ...added]);
      setError("");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setAttachmentBusy(false);
    }
  };

  const removeAttachment = id => setAttachments(current => current.filter(item => item.id !== id));
  const closeAttachmentSheet = useCallback(() => setAttachmentPreview(null), []);
  const closeArchiveDialog = useCallback(() => setArchiveTarget(""), []);
  const closeConversationMenu = useCallback(() => setConversationMenuTarget(""), []);
  useEffect(() => {
    if (!conversationMenuTarget) return undefined;
    const close = () => setConversationMenuTarget("");
    const onKey = event => { if (event.key === "Escape") close(); };
    document.addEventListener("click", close);
    document.addEventListener("keydown", onKey);
    window.addEventListener("resize", close);
    return () => { document.removeEventListener("click", close); document.removeEventListener("keydown", onKey); window.removeEventListener("resize", close); };
  }, [conversationMenuTarget]);
  const closeRenameDialog = useCallback(() => { setRenameTarget(""); setRenameDraft(""); }, []);
  const closeDeleteDialog = useCallback(() => setDeleteTarget(""), []);
  const closeActivitySheet = useCallback(() => setActivitySheetOpen(false), []);
  const closeNewsSheet = useCallback(() => setNewsSheetOpen(false), []);

  const captureScreen = async () => {
    if (isBusy || attachmentBusy || !activeCharacterRef.current) return;
    setAttachmentBusy(true);
    setError("");
    try {
      if (attachments.length >= MAX_ATTACHMENT_COUNT) throw new Error(fa ? "حداکثر ۵ فایل را می‌توان پیوست کرد." : "You can attach up to 5 files.");
      const visionState = await call("vision.get_state", {}, activeCharacterRef.current);
      const captureReady = visionState?.capture_available === true;
      setCaptureAvailable(captureReady);
      if (!captureReady) throw new Error(text.captureUnavailable);
      const nativeWindow = window.__TAURI__?.window?.getCurrentWindow?.();
      let captured;
      let hidden = false;
      try {
        if (nativeWindow) {
          await nativeWindow.hide();
          hidden = true;
          await new Promise(resolve => window.setTimeout(resolve, 120));
        }
        captured = await call("vision.capture_attachment", { user_confirmed: true }, activeCharacterRef.current);
      } finally {
        if (nativeWindow && hidden) {
          try { await nativeWindow.show(); }
          finally { await nativeWindow.setFocus(); }
        }
      }
      const b64 = String(captured?.b64 || "");
      const size = Number(captured?.size || 0);
      const total = attachments.reduce((sum, item) => sum + item.size, 0);
      if (!b64 || !size || size > MAX_IMAGE_ATTACHMENT_BYTES || total + size > MAX_ATTACHMENT_TOTAL_BYTES
        || new TextEncoder().encode(JSON.stringify([...attachments, { kind: "image", b64 }])).byteLength > MAX_ATTACHMENT_WIRE_BYTES) {
        throw new Error(fa ? "تصویر گرفته‌شده از محدودیت حجم پیوست بیشتر است." : "Captured image exceeds the attachment size limit.");
      }
      setAttachments(current => [...current, {
        id: nextLocalId("capture"),
        name: String(captured.name || "screen-capture.png"),
        kind: "image",
        b64,
        size,
        mime: String(captured.mime || "image/png")
      }]);
      setStatusMessage(text.captureScreenDone);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      const localized = fa ? ({
        "The foreground window is blocked by the privacy policy.": "پنجره فعال طبق سیاست حریم خصوصی مجاز به تصویربرداری نیست.",
        "Screen capture rate limit reached; wait before capturing another frame.": "به محدودیت دفعات تصویربرداری رسیدی؛ کمی صبر کن و دوباره تلاش کن.",
        "Screen capture did not finish in time.": "تصویربرداری در زمان مجاز کامل نشد.",
        "Screen capture is unavailable on this platform.": "قابلیت تصویربرداری در این محیط در دسترس نیست.",
        "The approved foreground window could not be captured.": "گرفتن تصویر از پنجره فعال ممکن نشد.",
        "A screen capture is already in progress.": "یک تصویربرداری دیگر در حال انجام است."
      })[message] || message : message;
      setError(localized);
    } finally {
      setAttachmentBusy(false);
    }
  };

  const submit = async event => {
    event?.preventDefault?.();
    const messageText = draft.trim();
    if ((!messageText && attachments.length === 0) || isBusy || attachmentBusy || !activeCharacterRef.current || !activeSessionRef.current) return;
    if (/^\/compact$/i.test(messageText)) {
      if (attachments.length) {
        setError(fa ? "برای اجرای /compact ابتدا پیوست‌ها را حذف کن." : "Remove attachments before running /compact.");
        return;
      }
      const conversationId = activeConversationRef.current;
      if (!conversationId) {
        setError(fa ? "گفتگویی برای فشرده‌سازی انتخاب نشده است." : "There is no active conversation to compact.");
        return;
      }
      setError("");
      setDraft("");
      setBusy(true);
      setStatusMessage(fa ? "در حال فشرده‌سازی نشست..." : "Compacting session...");
      try {
        const result = await call("chat.compact_session", {
          session_id: activeSessionRef.current,
          character_id: activeCharacterRef.current,
          conversation_id: conversationId
        }, activeCharacterRef.current);
        if (result?.accepted === false) throw new Error(fa ? "هسته فشرده‌سازی را نپذیرفت." : "Core rejected session compaction.");
      } catch (cause) {
        setBusy(false);
        setStatusMessage("");
        setError(cause instanceof Error ? cause.message : String(cause));
      }
      return;
    }
    setError("");
    setStatusMessage("");
    let conversationId = activeConversationRef.current;
    let replacementTurnId = "";
    let kodeTurnId = "";
    let kodeUserMessageId = "";
    try {
      if (!conversationId) {
        const created = await call("chat.create_conversation", { character_id: activeCharacterRef.current }, activeCharacterRef.current);
        conversationId = conversationIdOf(created);
        if (!conversationId) throw new Error(fa ? "ساخت گفتگو ناموفق بود." : "Could not create a conversation.");
        const bound = await call("session.activate", {
          session_id: activeSessionRef.current, character_id: activeCharacterRef.current, conversation_id: conversationId
        }, activeCharacterRef.current);
        if (!sessionActivationSucceeded(bound, activeSessionRef.current)) throw new Error(fa ? "گفتگوی تازه فعال نشد." : "Could not activate the new conversation.");
        const item = { ...created, id: conversationId, title: messageText.slice(0, 48) || (fa ? "پیوست‌ها" : "Attachments") };
        setConversations(current => [item, ...current]);
        setActiveConversationId(conversationId);
        activeConversationRef.current = conversationId;
      }
      replacementTurnId = pendingEditTurn
        && pendingEditTurn.characterId === activeCharacterRef.current
        && pendingEditTurn.conversationId === conversationId
        ? pendingEditTurn.turnId : "";
      if (replacementTurnId && !messages.some(item => item.role === "user" && item.turnId === replacementTurnId)) {
        throw new Error(fa ? "نوبت موردنظر دیگر در تاریخچهٔ فعلی نیست." : "The turn being edited is no longer in the current history.");
      }
      const submittedAttachments = attachments.map(({ kind, name, b64, text, mime }) => ({
        kind, name, ...(typeof b64 === "string" ? { b64 } : {}),
        ...(typeof text === "string" ? { text } : {}),
        ...(typeof mime === "string" ? { mime } : {})
      }));
      const kodeMatch = /^\/kode\s+(.+?)\s*\|\s*([\s\S]+)$/i.exec(messageText.trim());
      kodeTurnId = kodeMatch && activeCharacterRef.current === "kira"
        ? "kode-turn-" + Date.now().toString(36)
        : "";
      kodeUserMessageId = kodeTurnId ? "kode-user-" + kodeTurnId : "";
      const optimistic = {
        id: "pending-" + Date.now(), role: "user", text: messageText,
        createdAt: kodeTurnId ? new Date().toISOString() : null, pending: true,
        ...(kodeTurnId ? { turnId: kodeTurnId } : {}),
        attachmentCount: attachments.length, attachments: attachments.map(item => ({ name: item.name, kind: item.kind }))
      };
      setMessages(current => {
        const targetIndex = replacementTurnId
          ? current.findIndex(item => item.role === "user" && item.turnId === replacementTurnId)
          : -1;
        const retained = targetIndex >= 0 ? current.slice(0, targetIndex) : current;
        return [...retained, optimistic];
      });
      setDraft("");
      streamGenerationRef.current += 1;
      setBusy(true);
      setToolProgress([]);
      setToolProgressRequestId("");
      requestIdRef.current = "";
      setActiveRequestId("");
      setStreamingText("");
      streamSequence.current = 0;
      if (kodeMatch && activeCharacterRef.current === "kira") {
        if (replacementTurnId) throw new Error(fa ? "برای اجرای Kode ابتدا ویرایش پیام را لغو کن." : "Cancel the pending edit before starting a Kode task.");
        const anchor = {
          turnId: optimistic.turnId,
          conversationId,
          characterId: "kira",
          sessionId: activeSessionRef.current
        };
        setMessages(current => current.filter(item => item.id !== optimistic.id));
        setLocalMessages(current => [...current, {
          ...optimistic,
          id: kodeUserMessageId,
          pending: false
        }]);
        pendingKodeAnchorRef.current = anchor;
        setBusy(false);
        try {
          const started = await call("coding.start", {
            session_id: activeSessionRef.current,
            character_id: "kira",
            workspace: kodeMatch[1],
            task: kodeMatch[2]
          }, "kira");
          const runId = String(started?.run_id || started?.runId || "").trim();
          if (!runId) throw new Error(fa ? "شناسه اجرای Kode از هسته دریافت نشد." : "Core did not return a Kode run id.");
          kodeRunAnchorsRef.current.set(runId, anchor);
        } finally {
          if (pendingKodeAnchorRef.current === anchor) pendingKodeAnchorRef.current = null;
        }
        return;
      }
      const result = await call("chat.submit_message", {
        session_id: activeSessionRef.current,
        character_id: activeCharacterRef.current,
        conversation_id: conversationId,
        text: messageText,
        voice: false,
        attachments: submittedAttachments,
        ...(replacementTurnId ? { metadata: replacementMetadata("edit", replacementTurnId) } : {})
      }, activeCharacterRef.current);
      if (result?.accepted === false) throw new Error(fa ? "هسته پیام یا پیوست‌ها را نپذیرفت." : "Core rejected the message or attachments.");
      setAttachments([]);
      setPendingEditTurn(null);
      const requestId = String(result?.request_id || result?.requestId || "");
      if (requestId) {
        setActiveRequestId(requestId);
        requestIdRef.current = requestId;
        setToolProgressRequestId(requestId);
      } else {
        setBusy(false);
        setToolProgressRequestId("");
        await refreshActiveConversation();
      }
    } catch (cause) {
      setBusy(false);
      setActiveRequestId("");
      requestIdRef.current = "";
      setToolProgressRequestId("");
      setToolProgress(current => finishToolProgress(current, "failed"));
      setMessages(current => current.filter(item => !String(item.id).startsWith("pending-")));
      if (kodeUserMessageId) {
        setLocalMessages(current => current.filter(item => item.id !== kodeUserMessageId));
      }
      if (kodeTurnId) {
        setKodeOutputs(current => current.filter(item => item.turnId !== kodeTurnId));
        for (const [runId, anchor] of kodeRunAnchorsRef.current) {
          if (anchor?.turnId === kodeTurnId) kodeRunAnchorsRef.current.delete(runId);
        }
        if (pendingKodeAnchorRef.current?.turnId === kodeTurnId) pendingKodeAnchorRef.current = null;
      }
      setDraft(messageText);
      setError(cause instanceof Error ? cause.message : String(cause));
      if (replacementTurnId && activeConversationRef.current === conversationId) {
        try { await loadMessages(activeCharacterRef.current, conversationId); } catch { /* Keep the original submission error visible. */ }
      }
    }
  };

  const refreshLive = useCallback(async () => {
    try {
      const st = await call("voice.status", {}, activeCharacterRef.current);
      setLiveActive(isGeminiLiveReady(st));
    } catch { /* keep last value */ }
  }, []);
  const waitForLiveReady = async (characterId) => {
    const deadline = Date.now() + 36_000;
    let latest = null;
    while (Date.now() < deadline) {
      latest = await call("voice.status", {}, characterId);
      if (isGeminiLiveReady(latest)) return latest;
      await new Promise(resolve => window.setTimeout(resolve, 200));
    }
    const detail = String(latest?.last_error_message || latest?.last_error_code || "").trim();
    throw new Error(detail || "Gemini Live did not become ready within 36 seconds.");
  };
  const startLive = async (characterId = activeCharacterRef.current) => {
    await call("voice.update_settings", { values: { voice_engine: "gemini_live" } }, characterId);
    await call("voice.command", { operation: "start", route: "gemini_live" }, characterId);
    await waitForLiveReady(characterId);
    setLiveActive(true);
  };
  const stopLive = async () => {
    await call("voice.command", { operation: "stop_primary" }, activeCharacterRef.current);
    setLiveActive(false);
  };
  const failStatus = error => setStatusMessage(error instanceof Error && error.message ? error.message : (fa ? "عملیات ناموفق بود." : "Operation failed."));
  const toggleLive = async () => {
    if (liveBusy) return;
    setLiveBusy(true);
    try {
      if (liveActive) {
        if (eyeEnabled) { try { await call("vision.stop_live", {}, activeCharacterRef.current); } catch { /* not streaming */ } }
        await stopLive();
      } else await startLive();
    } catch (error) { failStatus(error); } finally { setLiveBusy(false); void refreshLive(); }
  };
  const toggleEye = async () => {
    if (liveBusy) return;
    setLiveBusy(true);
    const id = activeCharacterRef.current;
    const turningOn = !eyeEnabled;
    const startedLive = turningOn && !liveActive;
    try {
      if (eyeEnabled) {
        try { await call("vision.stop_live", {}, id); } catch { /* not streaming */ }
        await stopLive();
        await call("vision.set_eye_enabled", { enabled: false, user_confirmed: true }, id);
        setEyeEnabled(false);
        setCaptureAvailable(false);
      } else {
        await call("vision.set_eye_enabled", { enabled: true, user_confirmed: true }, id);
        setEyeEnabled(true);
        if (!liveActive) await startLive(id);
        else await waitForLiveReady(id);
        await call("vision.start_live", { user_confirmed: true }, id);
        const vision = await call("vision.get_state", {}, id);
        setCaptureAvailable(vision?.capture_available === true && vision?.eye_mode_enabled === true);
      }
    } catch (error) {
      if (turningOn) {
        // never leave the Eye button lit when screen sharing did not start
        if (startedLive) { try { await stopLive(); } catch { /* never started */ } }
        try { await call("vision.set_eye_enabled", { enabled: false, user_confirmed: true }, id); } catch { /* keep the original error */ }
        setEyeEnabled(false);
        setCaptureAvailable(false);
      }
      failStatus(error);
    } finally { setLiveBusy(false); void refreshLive(); }
  };
  const performMessageAction = async (action, message) => {
    if (action === "copy") {
      try {
        await copyToClipboard(message.text);
        setStatusMessage(fa ? "متن پیام کپی شد." : "Message copied.");
      } catch {
        setError(fa ? "دسترسی به کلیپ‌بورد در این میزبان در دسترس نیست." : "Clipboard access is unavailable in this host.");
      }
      return;
    }
    if (action === "speak") {
      try { await call("voice.speak", { character_id: activeCharacterRef.current, text: message.text, test: false }, activeCharacterRef.current); }
      catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)); }
      return;
    }
    if (!message.turnId || isBusy) return;
    const characterId = activeCharacterRef.current;
    const sessionId = activeSessionRef.current;
    const conversationId = activeConversationRef.current;
    if (!characterId || !sessionId || !conversationId) return;
    const userMessage = message.role === "user" ? message : messages.find(item => item.role === "user" && item.turnId === message.turnId);
    if (!userMessage) {
      setError(fa ? "پیام کاربر برای این نوبت در تاریخچه پیدا نشد." : "The user message for this turn was not found.");
      return;
    }
    try {
      let restoredAttachments = [];
      if (userMessage.attachmentCount > 0) {
        const payload = await call("chat.get_turn_attachments", {
          session_id: sessionId,
          character_id: characterId,
          conversation_id: conversationId,
          turn_id: message.turnId
        }, characterId);
        let storedAttachments;
        try { storedAttachments = readTurnAttachments(payload); }
        catch {
          throw new Error(fa
            ? "پاسخ بازیابی پیوست‌ها از هسته معتبر نیست."
            : "Core returned an invalid turn-attachments response.");
        }
        if (storedAttachments.length !== userMessage.attachmentCount) {
          throw new Error(fa
            ? "محتوای اصلی همه پیوست‌ها در دسترس نیست؛ فایل‌ها را در پیام تازه دوباره بارگذاری کن."
            : "The original payload for every attachment is not available. Reattach the files in a new message.");
        }
        let restoredBytes = 0;
        restoredAttachments = storedAttachments.map((item, index) => {
          const kind = String(item?.kind || "");
          const name = String(item?.name || "attachment-" + (index + 1));
          const size = Number(item?.size || 0);
          if (!["image", "file", "text"].includes(kind) || !Number.isFinite(size) || size <= 0) {
            throw new Error(fa ? "اطلاعات پیوست ذخیره‌شده معتبر نیست." : "Stored attachment metadata is invalid.");
          }
          const limit = kind === "image" ? MAX_IMAGE_ATTACHMENT_BYTES : MAX_FILE_ATTACHMENT_BYTES;
          if (size > limit) throw new Error(fa ? "حجم پیوست از حد مجاز بیشتر است." : "An attachment exceeds its supported size.");
          const b64 = typeof item?.b64 === "string" ? item.b64 : "";
          const text = typeof item?.text === "string" ? item.text : undefined;
          if ((kind === "image" || kind === "file") && !b64) {
            throw new Error(fa ? "محتوای پیوست قابل بازیابی نیست." : "The attachment payload could not be restored.");
          }
          if (kind === "text" && text === undefined) {
            throw new Error(fa ? "محتوای متنی پیوست قابل بازیابی نیست." : "The text attachment could not be restored.");
          }
          restoredBytes += size;
          return {
            id: "restored-" + message.turnId + "-" + index,
            name, kind, b64, text, size,
            mime: String(item?.mime || (kind === "image" ? "application/octet-stream" : kind === "text" ? "text/plain" : "application/octet-stream"))
          };
        });
        if (restoredBytes > MAX_ATTACHMENT_TOTAL_BYTES) {
          throw new Error(fa ? "مجموع حجم پیوست‌ها از حد مجاز بیشتر است." : "Combined attachment size exceeds the supported limit.");
        }
      }

      if (activeCharacterRef.current !== characterId || activeConversationRef.current !== conversationId) return;
      if (action === "edit") {
        setDraft(userMessage.text);
        setAttachments(restoredAttachments);
        setPendingEditTurn({
          turnId: message.turnId,
          characterId,
          conversationId
        });
        setStatusMessage(fa
          ? "متن و پیوست‌ها آمادهٔ ویرایش‌اند؛ تاریخچه تا زمان ارسال تغییر نمی‌کند."
          : "Text and attachments are ready to edit; history stays unchanged until you send.");
        return;
      }
      setPendingEditTurn(null);
      streamGenerationRef.current += 1;
      setBusy(true);
      setToolProgress([]);
      setToolProgressRequestId("");
      requestIdRef.current = "";
      setActiveRequestId("");
      setStreamingText("");
      streamSequence.current = 0;
      const result = await call("chat.submit_message", {
        session_id: sessionId,
        character_id: characterId,
        conversation_id: conversationId,
        text: userMessage.text,
        voice: false,
        attachments: restoredAttachments.map(({ kind, name, b64, text, mime }) => ({
          kind, name, ...(typeof b64 === "string" && b64 ? { b64 } : {}),
          ...(typeof text === "string" ? { text } : {}),
          ...(typeof mime === "string" ? { mime } : {})
        })),
        metadata: replacementMetadata("regenerate", message.turnId)
      }, activeCharacterRef.current);
      if (result?.accepted === false) throw new Error(fa ? "هسته درخواست تولید دوباره را نپذیرفت." : "Core rejected the regeneration request.");
      const requestId = String(result?.request_id || result?.requestId || "");
      if (requestId) {
        setActiveRequestId(requestId);
        requestIdRef.current = requestId;
        setToolProgressRequestId(requestId);
      } else {
        setBusy(false);
        setToolProgressRequestId("");
        await refreshActiveConversation();
      }
    } catch (cause) {
      setBusy(false);
      setError(cause instanceof Error ? cause.message : String(cause));
      await refreshActiveConversation();
    }
  };

  const refreshJournal = async () => {
    if (!activeCharacterRef.current || newsBusy) return;
    setNewsBusy(true);
    setError("");
    const characterId = activeCharacterRef.current;
    try {
      const outcome = await refreshCharacterNews({ call, characterId, getActiveCharacter: () => activeCharacterRef.current });
      if (!outcome.applied) return;
      if (outcome.rejected) throw new Error(fa ? "هسته درخواست به‌روزرسانی AIWU را نپذیرفت." : "Core rejected the AIWU refresh request.");
      setNews(listOf(outcome.news));
      setStatusMessage(text.journalRefreshed);
    } catch (cause) {
      if (activeCharacterRef.current !== characterId) return;
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setNewsBusy(false);
    }
  };

  const saveNewsRegion = async () => {
    const city = newsRegionCityDraft.trim().replace(/\s+/g, " ");
    const country = newsRegionCountryDraft.trim().replace(/\s+/g, " ");
    if (!city || !country || newsBusy) return;
    const confirmed = Boolean(newsRegionConfirmed);
    const region = {
      city,
      country,
      confirmed,
      source: confirmed ? "user_confirmed" : "",
      confirmed_at: confirmed ? new Date().toISOString() : ""
    };
    setNewsBusy(true);
    setError("");
    try {
      await call("settings.set", { key: "news_health_region", value: region });
      setNewsRegion(region);
      setStatusMessage(text.journalRegionSaved);
      const refreshed = await call("news.refresh", { character_id: "mika" }, "mika");
      if (refreshed === false || refreshed?.success === false) throw new Error(fa ? "منطقه ذخیره شد اما به‌روزرسانی فید میکا تأیید نشد." : "The region was saved, but Core did not confirm Mika's feed refresh.");
      if (activeCharacterRef.current === "mika") {
        setNews(listOf(await call("news.list", { character_id: "mika", limit: 100 }, "mika")));
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setNewsBusy(false);
    }
  };

  const updateSearchSetting = async (key, value) => {
    try {
      await call("settings.set", { key, value });
      if (key === "web_search") setWebSearch(Boolean(value));
      if (key === "image_search") setImageSearch(Boolean(value));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const cancel = async () => {
    try {
      if (activityActive && activeCharacterRef.current === "kira" && activeSessionRef.current) {
        const stopped = await call("coding.stop", {
          session_id: activeSessionRef.current,
          character_id: "kira"
        }, "kira");
        const outcome = codingStopOutcome(stopped);
        if (outcome === "none") throw new Error(fa ? "عملیات فعالی برای توقف وجود ندارد." : "There is no active Kode operation to stop.");
        if (outcome !== "stopped") throw new Error(fa ? "Kode توقف عملیات را تأیید نکرد." : "Kode did not confirm an active operation to stop.");
        setStatusMessage(fa ? "درخواست توقف Kode ارسال شد." : "Kode stop requested.");
        return;
      }
      const id = activeRequestId || requestIdRef.current;
      if (!id) return;
      await call("chat.cancel_request", { request_id: id, partial_status: "cancelled" }, activeCharacterRef.current);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const selectedConversation = id => conversations.find(item => conversationIdOf(item) === id);

  const updateConversationTitle = async () => {
    const id = renameTarget;
    const title = renameDraft.trim().replace(/\s+/g, " ");
    if (!id || !title || isBusy) return;
    try {
      const updated = await call("chat.update_conversation", {
        character_id: activeCharacterRef.current,
        conversation_id: id,
        title
      }, activeCharacterRef.current);
      if (!isConversationUpdateAck(updated, id)) throw new Error(fa ? "هسته تغییر نام را تأیید نکرد." : "Core did not confirm the title update.");
      setConversations(current => current.map(item =>
        conversationIdOf(item) === id ? { ...item, title } : item
      ));
      setStatusMessage(text.conversationRenamed);
      closeRenameDialog();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const toggleConversationPin = async id => {
    if (!id || isBusy) return;
    const item = selectedConversation(id);
    const pinned = item?.metadata?._ui_pinned === true;
    try {
      const updated = await call("chat.update_conversation", {
        character_id: activeCharacterRef.current,
        conversation_id: id,
        pinned: !pinned
      }, activeCharacterRef.current);
      if (!isConversationUpdateAck(updated, id)) throw new Error(fa ? "هسته وضعیت سنجاق را تأیید نکرد." : "Core did not confirm the pin update.");
      setConversations(current => current.map(row => conversationIdOf(row) === id
        ? { ...row, metadata: { ...(row.metadata || {}), _ui_pinned: !pinned } }
        : row
      ));
      setStatusMessage(pinned ? text.conversationUnpinned : text.conversationPinned);
      closeConversationMenu();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const shareConversation = async id => {
    if (!id || isBusy) return;
    try {
      const exported = await call("chat.export_transcript", {
        character_id: activeCharacterRef.current,
        conversation_id: id
      }, activeCharacterRef.current);
      const parsed = transcriptFromExport(exported);
      if (!parsed) {
        throw new Error(fa ? "خروجی گفتگو از هسته دریافت نشد." : "Core did not return a conversation transcript.");
      }
      await copyToClipboard(parsed.transcript);
      setStatusMessage(parsed.truncated
        ? (fa ? "متن گفتگو کپی شد؛ بخشی از آن به‌دلیل حجم کوتاه شده است." : "Conversation transcript copied; it was truncated because of its size.")
        : text.conversationCopied);
      closeConversationMenu();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : text.shareFailed);
    }
  };

  const trashConversation = async id => {
    if (!id || isBusy) return;
    const wasActive = id === activeConversationRef.current;
    try {
      if (wasActive) {
        const created = await createConversation();
        if (!created) throw new Error(fa ? "پیش از انتقال گفتگو، ساخت گفتگوی تازه ناموفق بود." : "Could not create a replacement chat before moving this conversation to trash.");
      }
      const result = await call("chat.trash_conversation", {
        character_id: activeCharacterRef.current,
        conversation_id: id
      }, activeCharacterRef.current);
      if (result === false || result?.success === false) throw new Error(fa ? "انتقال گفتگو به سطل تأیید نشد." : "Core did not confirm moving the conversation to trash.");
      setConversations(current => current.filter(item => conversationIdOf(item) !== id));
      setKodeOutputs([]);
      pendingKodeAnchorRef.current = null;
      kodeRunAnchorsRef.current.clear();
      setStatusMessage(text.conversationTrashed);
      closeDeleteDialog();
    } catch (cause) {
      if (wasActive) {
        try {
          const bound = await call("session.activate", {
            session_id: activeSessionRef.current,
            character_id: activeCharacterRef.current,
            conversation_id: id
          }, activeCharacterRef.current);
          if (sessionActivationSucceeded(bound, activeSessionRef.current)) {
            activeConversationRef.current = id;
            setActiveConversationId(id);
            await loadMessages(activeCharacterRef.current, id);
          }
        } catch { /* Preserve the original failure for the user. */ }
      }
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const restoreConversation = async id => {
    const characterId = activeCharacterRef.current;
    if (isBusy || !id || !characterId) return;
    try {
      const restored = await call("chat.restore_conversation", { conversation_id: id, character_id: characterId }, characterId);
      if (restored === false || restored?.success === false || restored?.restored === false) throw new Error(fa ? "بازیابی گفتگو ناموفق بود." : "Could not restore the conversation.");
      setRestorableId("");
      await loadConversations(characterId, activeConversationRef.current);
      setStatusMessage(fa ? "گفتگو بازیابی شد." : "Conversation restored.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const archiveConversation = async id => {
    if (isBusy || !id || !activeCharacterRef.current) return;
    try {
      const archived = await call("chat.archive_conversation", { conversation_id: id, character_id: activeCharacterRef.current }, activeCharacterRef.current);
      if (archived === false || archived?.success === false || archived?.archived === false) throw new Error(fa ? "بایگانی گفتگو ناموفق بود." : "Could not archive the conversation.");
      const next = conversations.filter(row => conversationIdOf(row) !== id);
      setConversations(next);
      if (activeConversationRef.current === id) {
        setPendingEditTurn(null);
        setDraft("");
        setAttachments([]);
        const selected = next[0] || null;
        const nextId = selected ? conversationIdOf(selected) : "";
        setActiveConversationId(nextId);
        activeConversationRef.current = nextId;
        setKodeOutputs([]);
        pendingKodeAnchorRef.current = null;
        kodeRunAnchorsRef.current.clear();
        setLocalMessages([]);
        if (nextId) {
          const bound = await call("session.activate", { session_id: activeSessionRef.current, character_id: activeCharacterRef.current, conversation_id: nextId }, activeCharacterRef.current);
          if (!sessionActivationSucceeded(bound, activeSessionRef.current)) throw new Error(fa ? "گفتگوی بعدی فعال نشد." : "Could not activate the next conversation.");
        }
        await loadMessages(activeCharacterRef.current, nextId);
      }
      setRestorableId(id);
      setStatusMessage(fa ? "گفتگو بایگانی شد." : "Conversation archived.");
      closeArchiveDialog();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const filteredConversations = useMemo(() => conversations
    .filter(item => {
      const title = String(item.title || item.name || item.preview || "");
      return title.toLocaleLowerCase().includes(query.toLocaleLowerCase());
    })
    .sort((left, right) => Number(right.metadata?._ui_pinned === true) - Number(left.metadata?._ui_pinned === true)),
  [conversations, query]);

  const [historyOpen, setHistoryOpen] = useState(false);
  const externalRef = useRef(null);
  useEffect(() => {
    const pick = event => externalRef.current?.character(event.detail?.id);
    const journal = () => externalRef.current?.journal();
    window.addEventListener("kira-select-character", pick);
    window.addEventListener("kira-open-aiwu", journal);
    return () => {
      window.removeEventListener("kira-select-character", pick);
      window.removeEventListener("kira-open-aiwu", journal);
    };
  }, []);

  useEffect(() => {
    if (["kira", "ren", "mika"].includes(activeCharacterId)) {
      onActiveCharacterChange?.(activeCharacterId);
    }
  }, [activeCharacterId, onActiveCharacterChange]);

  const activeCharacter = characters.find(item => item.id === activeCharacterId);
  const { moodName, moodSub, moodLevel } = moodCardViewModel(mood, locale);
  const newsItems = news.slice(0, 6);
  const lastReadableMessage = [...messages, ...kodeOutputs, ...localMessages].reverse()
    .find(item => item.role === "assistant" && String(item.text || "").trim());

  useEffect(() => { void refreshLive(); }, [refreshLive, activeCharacterId]);
  useEffect(() => {
    if (!autoSpeak) return;
    const id = lastReadableMessage ? String(lastReadableMessage.id) : "";
    if (!lastSpokenRef.current) { lastSpokenRef.current = id; return; }
    if (!id || id === lastSpokenRef.current || lastReadableMessage.streaming || isBusy) return;
    lastSpokenRef.current = id;
    if (liveActive || lastReadableMessage.kind === "local") return; /* Gemini Live speaks by itself: local TTS stays off */
    void performMessageAction("speak", lastReadableMessage);
  }); // eslint-disable-line react-hooks/exhaustive-deps

  const characterName = activeCharacter?.name || "Kira";
  const hour = new Date().getHours();
  const greetingTitle = fa
    ? (hour < 12 ? "صبح بخیر، عزیزم" : hour < 18 ? "ظهر بخیر، عزیزم" : "عصر بخیر، عزیزم")
    : (hour < 12 ? "Good morning, darling" : hour < 18 ? "Good afternoon, darling" : "Good evening, darling");


  externalRef.current = {
    character: id => { if (id !== activeCharacterRef.current && !isBusy && !loading) void changeCharacter(id); },
    journal: () => setNewsSheetOpen(true)
  };

  return <section className={"kira-chat-workspace" + (historyOpen ? " is-history-open" : "")} dir="ltr">
    {sideSlot && createPortal(<aside className="kira-conversation-rail" dir={fa ? "rtl" : "ltr"}>
      <div className="kira-rail-heading">
        <div><span className="kira-eyebrow">KIRA · CHAT</span><h2>{text.conversations}</h2></div>
        <button className="kira-icon-button" type="button" disabled={isBusy || loading} onClick={createConversation} title={text.newChat} aria-label={text.newChat}><Icon name="plus" /></button>
      </div>
      <label className="kira-search">
        <Icon name="search" />
        <input aria-label={text.search} value={query} onChange={event => setQuery(event.target.value)} placeholder={text.search} />
      </label>
      <div className="kira-conversation-list" role="list" aria-label={text.conversations}>
        {filteredConversations.map((item, index) => {
          const id = conversationIdOf(item);
          const title = String(item.title || item.name || item.preview || (fa ? "گفتگو" : "Conversation " + (index + 1)));
          return <React.Fragment key={id || index}><div className={"kira-conversation-row" + (id === activeConversationId ? " is-active" : "")} role="listitem">
            <button type="button" className="kira-conversation-select" disabled={isBusy} aria-current={id === activeConversationId ? "true" : undefined} onClick={() => void selectConversation(item)}>
              <span className="kira-conversation-glyph">{item.metadata?._ui_pinned === true ? "◆" : "◌"}</span>
              <span className="kira-conversation-copy"><strong>{title}</strong><small>{item.updated_at || item.last_message_at ? formatTime(item.updated_at || item.last_message_at, locale) : (fa ? "گفتگوی ذخیره‌شده" : "Saved conversation")}</small></span>
            </button>
            <button className="kira-conversation-archive" type="button" disabled={isBusy} title={text.conversationOptions} aria-label={text.conversationOptions} aria-expanded={conversationMenuTarget === id} onClick={event => { event.stopPropagation(); const r = event.currentTarget.getBoundingClientRect(); setConversationMenuPos({ top: r.top, left: r.right + 6 }); setConversationMenuTarget(current => current === id ? "" : id); }}><Icon name="dots" /></button>
          </div>
          </React.Fragment>;
        })}
        {!loading && filteredConversations.length === 0 && <p className="kira-empty-hint">{text.emptyConversations}</p>}
      </div>
      <div className="kira-character-picker">
        <span>{text.chooseCharacter}</span>
        <div className="kira-character-tabs" role="group" aria-label={text.chooseCharacter}>
          {characters.map(character => <button type="button" key={character.id}
            className={character.id === activeCharacterId ? "is-active" : ""} aria-pressed={character.id === activeCharacterId} disabled={isBusy || loading}
            onClick={() => void changeCharacter(character.id)} title={character.name}>
            <span>{character.name.slice(0, 1).toUpperCase()}</span><small>{character.name}</small>
          </button>)}
        </div>
      </div>
    </aside>, sideSlot)}

    {conversationMenuTarget && conversationMenuPos && (() => { const id = conversationMenuTarget; const menuItem = conversations.find(row => conversationIdOf(row) === id); return menuItem ? createPortal(
          <div className="kira-conversation-popover" role="menu" style={{ top: Math.min(conversationMenuPos.top, window.innerHeight - 220), left: Math.min(conversationMenuPos.left, window.innerWidth - 170) }} onClick={event => event.stopPropagation()}>
            <button type="button" role="menuitem" disabled={isBusy} onClick={() => { setRenameDraft(String(menuItem?.title || "")); setRenameTarget(id); closeConversationMenu(); }}><Icon name="edit" /><span>{fa ? "نام" : "Rename"}</span></button>
            <button type="button" role="menuitem" disabled={isBusy} onClick={() => { void shareConversation(id); closeConversationMenu(); }}><Icon name="copy" /><span>{fa ? "کپی" : "Copy"}</span></button>
            <button type="button" role="menuitem" disabled={isBusy} onClick={() => { void toggleConversationPin(id); closeConversationMenu(); }}><Icon name="star" /><span>{menuItem?.metadata?._ui_pinned === true ? (fa ? "برداشتن" : "Unpin") : (fa ? "سنجاق" : "Pin")}</span></button>
            <button type="button" role="menuitem" disabled={isBusy} onClick={() => { setArchiveTarget(id); closeConversationMenu(); }}><Icon name="clip" /><span>{fa ? "بایگانی" : "Archive"}</span></button>
            <button type="button" role="menuitem" className="is-danger" disabled={isBusy} onClick={() => { setDeleteTarget(id); closeConversationMenu(); }}><Icon name="close" /><span>{fa ? "سطل" : "Trash"}</span></button>
          </div>
    , document.body) : null; })()}

    <main className="kira-chat-main" dir={fa ? "rtl" : "ltr"}>
      {error && <div className="kira-chat-error" role="alert"><strong>{text.error}</strong><span>{error}</span><button type="button" aria-label={text.dismiss} onClick={() => setError("")}>×</button></div>}
      {!bridgeReady ? <div className="kira-chat-empty"><AvatarSlot size="large" label={activeCharacterId || "kira"} /><h2>{text.unavailable}</h2><p>{text.disconnected}</p></div> :
        loading ? <div className="kira-chat-empty"><span className="kira-loading-orb" /><p>{text.loading}</p></div> :
        <GlassSurface className="kira-chat-card" onScrollCapture={event => {
          // Reaching the top of the message list loads the older page automatically.
          if (event.target.scrollTop < 60 && hasMoreMessages && !loadingOlderMessages) void loadOlderMessages();
        }}>
          <header className="kira-chat-header">
            <div><h1>{greetingTitle} <Icon name="heart" /></h1><p>{text.greeting}</p></div>
            <div className="kira-chat-header-actions">
              <button className="kira-chat-companion-button" type="button"
                disabled={typeof window.kiraShell?.toggleCompanion !== "function"}
                title={fa ? "نمایش همراه شناور" : "Show floating companion"}
                aria-label={fa ? "نمایش همراه شناور" : "Show floating companion"}
                onClick={async () => {
                  try { await window.kiraShell?.toggleCompanion?.(); }
                  catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)); }
                }}>
                <Icon name="user-round" /><span>{fa ? "همراه شناور" : "Companion"}</span>
              </button>
            </div>
          </header>
          <div className="kira-chat-toolbar">
            <span className="kira-today">{fa ? "امروز" : "Today"}</span>
            {findOpen && <input autoFocus value={find} onChange={event => setFind(event.target.value)} onKeyDown={event => { if (event.key === "Escape") { setFindOpen(false); setFind(""); } }} placeholder={fa ? "جستجو در پیام‌ها" : "Search messages"} />}
            <button type="button" title={text.companion} aria-label={text.companion} onClick={() => void callShell("toggleCompanion").catch(() => setError(text.companionFailed))}><Icon name="person" /></button>
            <span className="kira-ready"><Icon name="sparkle" /> {isBusy ? text.responding : (bridgeReady ? text.statusReady : text.disconnected)}</span>
            <button type="button" title={(fa ? "جستجو" : "Search") + " (Ctrl+F)"} aria-label={fa ? "جستجو" : "Search"} onClick={() => { setFindOpen(open => !open); setFind(""); }}><Icon name="search" /></button>
            <button type="button" title={fa ? "فیلتر فرستنده" : "Filter by sender"} aria-label={fa ? "فیلتر فرستنده" : "Filter by sender"} onClick={() => setRoleFilter(value => value === "" ? "assistant" : value === "assistant" ? "user" : "")}><Icon name="filter" />{roleFilter && <small> {roleFilter === "user" ? (fa ? "من" : "You") : "Kira"}</small>}</button>
          </div>
          {messages.length === 0 && kodeOutputs.length === 0 && localMessages.length === 0 && !streamingText ? <div className="kira-chat-empty"><AvatarSlot size="large" label={activeCharacterId || "kira"} /><h2>{text.greeting}</h2><p>{text.noConversation}</p></div> :
            <VirtualMessageList messages={visibleMessages} supplementalMessages={supplementalMessages} streamingText={streamingText} locale={locale} text={text} onMessageAction={performMessageAction} conversationId={activeConversationId} characterLabel={activeCharacterId || "kira"} />}
          {isBusy && toolProgressRequestId && toolProgressRequestId === activeRequestId && toolProgress.length > 0 && <div className="kira-chat-tool-progress" role="status" aria-live="polite">
            <strong>{fa ? "فعالیت ابزارهای کیرا" : "Kira tool activity"}</strong>
            <div className="kira-chat-tool-progress__items">
              {toolProgress.slice(-5).map(item => {
                const labels = {
                  running: fa ? "در حال اجرا" : "Running",
                  approval: fa ? "در انتظار تأیید" : "Waiting for approval",
                  success: fa ? "انجام شد" : "Completed",
                  error: fa ? "خطا" : "Failed",
                  failed: fa ? "درخواست ناموفق" : "Request failed",
                  cancelled: fa ? "لغو شد" : "Cancelled"
                };
                return <div className={`kira-chat-tool-progress__item is-${item.status}`} key={item.id}>
                  <span className="kira-chat-tool-progress__dot" aria-hidden="true" />
                  <span className="kira-chat-tool-progress__name">{item.name}</span>
                  <small>{labels[item.status] || item.status}</small>
                </div>;
              })}
            </div>
          </div>}
          {isBusy && <p className="kira-typing-text" role="status" aria-live="polite">{characterName} {fa ? "در حال نوشتن" : "is typing"}</p>}
          {emojiOpen && <div className="kira-emoji">{["😊", "😂", "🥰", "😢", "🔥", "💜", "✨", "👍"].map(e => <button type="button" key={e} onClick={() => { setDraft(value => value + e); setEmojiOpen(false); }}>{e}</button>)}</div>}
          {attachments.length > 0 && <div className="kira-pending-attachments">
            {attachments.map(item => <div className="kira-pending-attachment" key={item.id}>
              {item.kind === "image" ? <span className="kira-pending-attachment-icon">▧</span> : <span className="kira-pending-attachment-icon"><Icon name="clip" /></span>}
              <button type="button" className="kira-pending-attachment__preview" title={text.previewAttachment}
                onClick={() => setAttachmentPreview(item)}>{item.name}</button>
              <button type="button" onClick={() => removeAttachment(item.id)} title={text.removeAttachment} aria-label={text.removeAttachment}>×</button>
            </div>)}
            <small>{text.attachmentLimit}</small>
          </div>}
          <form className="kira-composer" onSubmit={submit}
            onDragOver={event => event.preventDefault()}
            onDrop={event => { event.preventDefault(); void addFiles(event.dataTransfer.files); }}>
            <input ref={fileInputRef} className="kira-file-input" type="file" tabIndex={-1} aria-hidden="true" multiple accept={ATTACHMENT_ACCEPT}
              disabled={!bridgeReady || loading || isBusy || attachmentBusy}
              onChange={event => { void addFiles(event.target.files); event.target.value = ""; }} />
            <button className="kira-composer-tool" type="button" disabled={!bridgeReady || loading || busy || attachmentBusy}
              title={text.attachment} aria-label={text.attachment} onClick={() => fileInputRef.current?.click()}><Icon name="plus" /></button>
            <button className="kira-composer-tool" type="button" disabled={!bridgeReady || loading || isBusy || attachmentBusy || !activeSessionRef.current || !captureAvailable}
              title={captureAvailable ? text.captureScreen : text.captureUnavailable} aria-label={captureAvailable ? text.captureScreen : text.captureUnavailable} onClick={() => void captureScreen()}><Icon name="eye" /></button>
            <textarea aria-label={text.composer} value={draft} rows={1} disabled={!bridgeReady || loading || isBusy}
              placeholder={text.composer} onChange={event => setDraft(event.target.value)}
              onKeyDown={event => {
                if (event.key === "Enter" && !event.shiftKey) {
                  event.preventDefault();
                  void submit(event);
                }
              }}
              onPaste={event => {
                const pastedFiles = event.clipboardData?.files;
                if (pastedFiles?.length) {
                  event.preventDefault();
                  void addFiles(pastedFiles);
                }
              }} />
            {isBusy ? <button className="kira-send-button is-stop" type="button" onClick={cancel} title={text.stop} aria-label={text.stop}><Icon name="stop" /></button> :
              <button className="kira-send-button" type="submit" disabled={(!draft.trim() && attachments.length === 0) || !bridgeReady || loading || busy || attachmentBusy} title={text.send} aria-label={text.send}><Icon name="send" /></button>}
          </form>
          {(statusMessage || pendingEditTurn || restorableId) && <div className="kira-composer-footer">
            <span>{statusMessage}</span>
            {pendingEditTurn && <button type="button" className="kira-dialog-action" disabled={isBusy} onClick={() => {
              setPendingEditTurn(null);
              setStatusMessage(fa ? "ویرایش لغو شد؛ متن به‌عنوان پیام تازه ارسال می‌شود." : "Edit cancelled; the draft will be sent as a new message.");
            }}>{fa ? "لغو ویرایش" : "Cancel edit"}</button>}
            {restorableId && <button type="button" className="kira-dialog-action" disabled={isBusy} onClick={() => void restoreConversation(restorableId)}>{fa ? "واگرد" : "Undo"}</button>}
          </div>}
        </GlassSurface>
      }
    </main>

    <aside className="kira-chat-side-rail" dir={fa ? "rtl" : "ltr"}>
      <GlassSurface className="kira-hero-card">
        <div className="kira-hero-portrait">
          <img src={portraitFor(characterName)} alt={characterName} />
          <div><h2>{characterName} <Icon name="sparkle" /></h2><p>{text.profile}</p></div>
        </div>
        <div className="kira-hero-actions">
          <button type="button" className={liveActive ? "is-on" : ""} aria-pressed={liveActive} disabled={!bridgeReady || loading || liveBusy}
            title={liveActive ? (fa ? "پایان مکالمه‌ی زنده" : "End live conversation") : (fa ? "شروع مکالمه‌ی زنده (Gemini Live)" : "Start live conversation (Gemini Live)")}
            onClick={() => void toggleLive()}><Icon name="voice" /><span>{fa ? "مکالمه" : "Live"}</span></button>
          <button type="button" className={autoSpeak && !liveActive ? "is-on" : ""} aria-pressed={autoSpeak} disabled={!bridgeReady || loading}
            title={liveActive ? (fa ? "در مکالمه‌ی زنده، TTS محلی خاموش است" : "Local TTS is off during live conversation") : (fa ? "خواندن خودکار پاسخ‌ها با TTS" : "Read replies aloud with TTS")}
            onClick={() => { lastSpokenRef.current = ""; setAutoSpeak(value => !value); }}><Icon name="wave" /><span>{fa ? "صدا" : "Voice"}</span></button>
          <button type="button" className={eyeEnabled ? "is-on" : ""} aria-pressed={eyeEnabled} disabled={!bridgeReady || loading || liveBusy}
            title={eyeEnabled ? (fa ? "خاموش کردن Eye Vision" : "Turn Eye Vision off") : (fa ? "Eye Vision: ببیند، حرف بزند و بخواند" : "Eye Vision: see, talk and read")}
            onClick={() => void toggleEye()}><Icon name="eye" /><span>Eye Vision</span></button>
        </div>
      </GlassSurface>
      <MoodCard fa={fa} moodName="" moodSub="" level={moodLevel} emotion={emotionKeyOf(mood)} />
      {activityActive && <button type="button" className="kira-activity-open" onClick={() => setActivitySheetOpen(true)}>{fa ? "فعالیت کدی" : "Code activity"}</button>}
    </aside>
    <Dialog open={Boolean(renameTarget)} title={text.renameTitle} dir={fa ? "rtl" : "ltr"}
      onClose={closeRenameDialog}
      actions={<>
        <button type="button" className="kira-dialog-action" onClick={closeRenameDialog}>{text.cancel}</button>
        <button type="button" className="kira-dialog-action is-primary" disabled={!renameDraft.trim() || isBusy}
          onClick={() => void updateConversationTitle()}>{text.renameConfirm}</button>
      </>}>
      <label className="kira-conversation-rename-field">
        <span>{text.renamePlaceholder}</span>
        <input className="kira-conversation-rename-input" maxLength={120} value={renameDraft}
          disabled={isBusy} onChange={event => setRenameDraft(event.target.value)} onKeyDown={event => { if (event.key === "Enter") void updateConversationTitle(); }} />
      </label>
    </Dialog>
    <Dialog open={Boolean(deleteTarget)} title={text.deleteConfirmTitle} description={text.deleteConfirmBody}
      dir={fa ? "rtl" : "ltr"} onClose={closeDeleteDialog}
      actions={<>
        <button type="button" className="kira-dialog-action" onClick={closeDeleteDialog}>{text.cancel}</button>
        <button type="button" className="kira-dialog-action is-danger" disabled={isBusy}
          onClick={() => void trashConversation(deleteTarget)}>{text.deleteConfirm}</button>
      </>}>
      <p>{selectedConversation(deleteTarget)?.title || text.conversations}</p>
    </Dialog>
    <Dialog open={Boolean(archiveTarget)} title={text.archiveConfirmTitle} description={text.archiveConfirmBody}
      dir={fa ? "rtl" : "ltr"} onClose={closeArchiveDialog}
      actions={<>
        <button type="button" className="kira-dialog-action" onClick={closeArchiveDialog}>{text.cancel}</button>
        <button type="button" className="kira-dialog-action is-primary" onClick={() => void archiveConversation(archiveTarget)}>{text.confirmArchive}</button>
      </>}>
      <p>{conversations.find(item => conversationIdOf(item) === archiveTarget)?.title || text.conversation}</p>
    </Dialog>
    <Sheet open={newsSheetOpen} title={text.journalTitle} dir={fa ? "rtl" : "ltr"}
      onClose={closeNewsSheet} actions={<>
        <button type="button" className="kira-dialog-action" onClick={closeNewsSheet}>{text.cancel}</button>
        <button type="button" className="kira-dialog-action is-primary" disabled={newsBusy} onClick={() => void refreshJournal()}>{text.journalRefresh}</button>
      </>}>
      <div className="kira-journal-panel">
        <p className="kira-journal-region-hint">{text.journalRegionHint}</p>
        <div className="kira-domain-two-col">
          <label className="kira-conversation-rename-field">
            <span>{text.journalCity}</span>
            <input className="kira-conversation-rename-input" maxLength={100} value={newsRegionCityDraft}
              disabled={newsBusy} onChange={event => {
                setNewsRegionCityDraft(event.target.value);
                setNewsRegionConfirmed(false);
              }} />
          </label>
          <label className="kira-conversation-rename-field">
            <span>{text.journalCountry}</span>
            <input className="kira-conversation-rename-input" maxLength={100} value={newsRegionCountryDraft}
              disabled={newsBusy} onChange={event => {
                setNewsRegionCountryDraft(event.target.value);
                setNewsRegionConfirmed(false);
              }} />
          </label>
        </div>
        <label className="kira-journal-confirm">
          <input type="checkbox" checked={newsRegionConfirmed}
            disabled={newsBusy || !newsRegionCityDraft.trim() || !newsRegionCountryDraft.trim()}
            onChange={event => setNewsRegionConfirmed(event.target.checked)} />
          <span>{text.journalConfirmRegion}</span>
        </label>
        <div className="kira-journal-region-actions">
          <small>{newsRegion.city && newsRegion.country
            ? (fa ? "منطقه ذخیره‌شده: " : "Saved region: ") + newsRegion.city + ", " + newsRegion.country
              + " · " + (newsRegion.confirmed ? text.journalConfirmed : text.journalNotConfirmed)
            : (fa ? "منطقه‌ای ذخیره نشده است." : "No region has been saved.")}</small>
          <button type="button" className="kira-dialog-action"
            disabled={!newsRegionCityDraft.trim() || !newsRegionCountryDraft.trim() || newsBusy}
            onClick={() => void saveNewsRegion()}>{text.journalSaveRegion}</button>
        </div>
        <div className="kira-journal-list">
          {news.length > 0 ? news.map((item, index) => {
            const title = String(item.title || item.headline || item.name || (fa ? "بدون عنوان" : "Untitled"));
            const body = String(item.summary || item.caption || item.description || item.content || "");
            const source = String(item.source || item.publisher || "");
            const date = formatTime(item.published_at || item.created_at, locale);
            return <article className={"kira-journal-item kira-aiwu-card kira-accent-" + (activeCharacterId || "kira")} key={item.id || item.url || index}>
              <strong>{title}</strong>
              {body && <p>{body}</p>}
              {(source || date) && <small>{[source, date].filter(Boolean).join(" · ")}</small>}
            </article>;
          }) : <p className="kira-empty-hint">{text.unavailableData}</p>}
        </div>
      </div>
    </Sheet>
    <Sheet open={activitySheetOpen} title={text.activityTitle} dir={fa ? "rtl" : "ltr"}
      onClose={closeActivitySheet} actions={<button type="button" className="kira-dialog-action" onClick={closeActivitySheet}>{text.cancel}</button>}>
      {activityRows.length > 0 ? <div className="kira-code-activity-list">
        {activityRows.map((row, index) => <div className="kira-activity-row" key={index}>
          <span>{row.state === "done" ? "✓" : row.state === "failed" ? "✗" : row.state === "stopped" ? "!" : "◌"}</span>
          <small>{String(row.text || "")}</small>
        </div>)}
      </div> : <p className="kira-domain-empty">{text.activityEmpty}</p>}
    </Sheet>
    <Sheet open={Boolean(attachmentPreview)} title={attachmentPreview?.name || text.previewAttachment}
      dir={fa ? "rtl" : "ltr"} onClose={closeAttachmentSheet}
      actions={attachmentPreview ? <>
        <button type="button" className="kira-dialog-action" onClick={closeAttachmentSheet}>{text.cancel}</button>
        <button type="button" className="kira-dialog-action is-danger" onClick={() => {
          removeAttachment(attachmentPreview.id); closeAttachmentSheet();
        }}>{text.removeAttachment}</button>
      </> : null}>
      {attachmentPreview && <div className="kira-attachment-preview">
        {attachmentPreview.kind === "image" && attachmentPreview.b64
          ? <img src={"data:" + (attachmentPreview.mime || "image/jpeg") + ";base64," + attachmentPreview.b64} alt={attachmentPreview.name} />
          : <p>{attachmentPreview.name}</p>}
        <small>{(attachmentPreview.size / (1024 * 1024)).toFixed(2)} MB</small>
      </div>}
    </Sheet>
  </section>;
}
