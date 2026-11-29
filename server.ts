import express from "express";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { GoogleGenAI } from "@google/genai";
import { detectMode, temperatureFor } from "./server/modes.ts";
import {
  applyReplyEmotions,
  applyUserMessage,
  createInitialMood,
  parseReplyEmotion,
} from "./server/mood.ts";
import { buildSystemPrompt } from "./server/prompts.ts";
import { fetchCharacterNews } from "./server/news.ts";
import type {
  AttachmentItem,
  CharacterProfile,
  ChatMessage,
  GroundingSource,
  MemoryItem,
  MoodState,
  RouteConfig,
} from "./src/types/kira.ts";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const PORT = Number(process.env.PORT || 3000);
const DEFAULT_GEMINI_MODEL = "gemini-4-hydrogen";

function createGeminiClient(overrideKey?: string): GoogleGenAI | null {
  const apiKey = (overrideKey || process.env.GEMINI_API_KEY || "").trim();
  if (!apiKey) return null;
  return new GoogleGenAI({
    apiKey,
    httpOptions: {
      headers: {
        "User-Agent": "aistudio-build",
      },
    },
  });
}

async function callOpenAICompat(opts: {
  route: RouteConfig;
  systemPrompt: string;
  history: ChatMessage[];
  userText: string;
  attachments: AttachmentItem[];
  temperature: number;
}): Promise<string> {
  const { route, systemPrompt, history, userText, attachments, temperature } = opts;
  const baseUrl = (route.baseUrl || "").replace(/\/+$/, "");
  if (!baseUrl || !route.apiKey) {
    throw new Error("Custom route requires both a Base URL and an API key.");
  }

  const messages: Array<{ role: string; content: unknown }> = [
    { role: "system", content: systemPrompt },
  ];

  for (const m of history.slice(-16)) {
    messages.push({ role: m.role, content: m.content });
  }

  const textAttachments = attachments
    .filter((a) => a.kind === "text" && a.textContent)
    .map((a) => `--- فایل ضمیمه: ${a.name} ---\n${a.textContent}`)
    .join("\n\n");
  const fullUserText = [userText, textAttachments].filter(Boolean).join("\n\n");
  const imageAtts = attachments.filter((a) => a.kind === "image" && a.base64);

  if (imageAtts.length > 0) {
    messages.push({
      role: "user",
      content: [
        { type: "text", text: fullUserText || "(Attached image)" },
        ...imageAtts.map((img) => ({
          type: "image_url",
          image_url: { url: `data:${img.mimeType};base64,${img.base64}` },
        })),
      ],
    });
  } else {
    messages.push({ role: "user", content: fullUserText });
  }

  const resp = await fetch(`${baseUrl}/chat/completions`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${route.apiKey}`,
    },
    body: JSON.stringify({
      model: route.model,
      messages,
      temperature,
      max_tokens: 2048,
    }),
  });

  if (!resp.ok) {
    const errText = await resp.text().catch(() => resp.statusText);
    throw new Error(`Provider error (${resp.status}): ${errText.slice(0, 240)}`);
  }

  const data = (await resp.json()) as {
    choices?: Array<{ message?: { content?: string } }>;
  };
  return data.choices?.[0]?.message?.content || "";
}

async function startServer() {
  const app = express();
  app.use(express.json({ limit: "15mb" }));

  app.get("/api/health", (_req, res) => {
    res.json({
      ok: true,
      geminiConfigured: Boolean((process.env.GEMINI_API_KEY || "").trim()),
      defaultModel: DEFAULT_GEMINI_MODEL,
    });
  });

  app.get("/api/news/:characterId", async (req, res) => {
    try {
      const force = req.query.force === "1";
      const items = await fetchCharacterNews(req.params.characterId, force);
      res.json({ ok: true, items });
    } catch (err) {
      res.status(500).json({
        ok: false,
        error: err instanceof Error ? err.message : "Failed to fetch news",
        items: [],
      });
    }
  });

  app.post("/api/chat", async (req, res) => {
    try {
      const {
        character,
        history = [],
        userText = "",
        attachments = [],
        mood: incomingMood,
        memories = [],
        temperature = 0.7,
        webSearch = false,
        activeModes = true,
        model = DEFAULT_GEMINI_MODEL,
        route,
      } = req.body as {
        character: CharacterProfile;
        history: ChatMessage[];
        userText: string;
        attachments: AttachmentItem[];
        mood?: MoodState;
        memories?: MemoryItem[];
        temperature?: number;
        webSearch?: boolean;
        activeModes?: boolean;
        model?: string;
        route?: RouteConfig;
      };

      if (!character || (!String(userText).trim() && attachments.length === 0)) {
        res.status(400).json({ error: "Character and message content are required." });
        return;
      }

      const previousUser = history
        .filter((m) => m.role === "user")
        .map((m) => m.content);
      const hasFiles = attachments.length > 0;
      const mode = activeModes
        ? detectMode(userText, previousUser, hasFiles)
        : { name: "chat" as const, game: false, why: "active modes disabled" };

      const updatedMood = applyUserMessage(incomingMood || createInitialMood(), userText);
      const systemPrompt = buildSystemPrompt({
        character,
        mood: updatedMood,
        mode,
        memories,
      });

      const effectiveTemp = temperatureFor(mode, Number(temperature) || 0.7);
      let rawReply = "";
      let sources: GroundingSource[] = [];
      let modelUsed = model || DEFAULT_GEMINI_MODEL;

      if (route && route.provider === "openai_compat" && route.apiKey && route.baseUrl) {
        modelUsed = route.model;
        rawReply = await callOpenAICompat({
          route,
          systemPrompt,
          history,
          userText,
          attachments,
          temperature: effectiveTemp,
        });
      } else {
        const ai = createGeminiClient(route?.provider === "gemini" ? route.apiKey : undefined);
        if (!ai) {
          res.status(503).json({
            error:
              "Gemini API key is not configured. Set GEMINI_API_KEY in AI Studio Secrets or add a custom API route in Settings.",
          });
          return;
        }

        const textAttachments = attachments
          .filter((a) => a.kind === "text" && a.textContent)
          .map((a) => `--- فایل ضمیمه: ${a.name} ---\n${a.textContent}`)
          .join("\n\n");
        const fullUserText = [userText.trim(), textAttachments].filter(Boolean).join("\n\n");

        const contents: Array<{
          role: "user" | "model";
          parts: Array<{ text?: string; inlineData?: { data: string; mimeType: string } }>;
        }> = history.slice(-18).map((msg) => ({
          role: msg.role === "assistant" ? "model" : "user",
          parts: [{ text: msg.content || "(empty)" }],
        }));

        const userParts: Array<{ text?: string; inlineData?: { data: string; mimeType: string } }> = [];
        if (fullUserText) {
          userParts.push({ text: fullUserText });
        }
        for (const att of attachments) {
          if (att.kind === "image" && att.base64) {
            userParts.push({
              inlineData: {
                data: att.base64,
                mimeType: att.mimeType || "image/png",
              },
            });
          }
        }
        if (userParts.length === 0) {
          userParts.push({ text: "(Attachment)" });
        }
        contents.push({ role: "user", parts: userParts });

        const targetModel = route?.model || model || DEFAULT_GEMINI_MODEL;
        modelUsed = targetModel;

        const response = await ai.models.generateContent({
          model: targetModel,
          contents,
          config: {
            systemInstruction: systemPrompt,
            temperature: effectiveTemp,
            ...(webSearch ? { tools: [{ googleSearch: {} }] } : {}),
          },
        });

        rawReply = response.text || "";

        const chunks = response.candidates?.[0]?.groundingMetadata?.groundingChunks;
        if (Array.isArray(chunks)) {
          const seen = new Set<string>();
          for (const chunk of chunks) {
            const url = chunk.web?.uri;
            const title = chunk.web?.title || url;
            if (url && !seen.has(url)) {
              seen.add(url);
              sources.push({ title: title || url, url });
            }
          }
        }
      }

      const parsed = parseReplyEmotion(rawReply);
      const finalMood = applyReplyEmotions(updatedMood, parsed.emotions, parsed.intensity);

      res.json({
        reply: parsed.text || rawReply.trim(),
        emotion: parsed.emotions[0] || finalMood.dominantEmotion || "playful",
        intensity: parsed.intensity ?? finalMood.intensity ?? 45,
        mode: mode.name,
        userStates: parsed.userStates.length ? parsed.userStates : updatedMood.userStates,
        mood: finalMood,
        sources,
        modelUsed,
      });
    } catch (err) {
      const message = err instanceof Error ? err.message : "Failed to generate reply.";
      res.status(500).json({ error: message });
    }
  });

  if (process.env.NODE_ENV !== "production") {
    const { createServer: createViteServer } = await import("vite");
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: "spa",
    });
    app.use(vite.middlewares);
  } else {
    const distPath = path.join(__dirname, "dist");
    app.use(express.static(distPath));
    app.get("/{*splat}", (_req, res) => {
      res.sendFile(path.join(distPath, "index.html"));
    });
  }

  app.listen(PORT, "0.0.0.0", () => {
    console.log(`Project Kira web server running on http://0.0.0.0:${PORT}`);
  });
}

startServer();
