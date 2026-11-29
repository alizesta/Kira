# Project Kira (Web Edition)

Project Kira is an AI companion and multi-character assistant web application ported from the original `alizesta/Kira` Python/PySide6 desktop app to Node.js, Express, React, Vite, and Tailwind CSS.

## Features

- **Multi-Character Companion Dashboard**: Switch between **Kira** (coding & software specialist), **Ren** (markets & intelligence analyst), and **Mika** (health & wellness guide), or create custom character profiles with custom accent themes and 10 temperament trait sliders.
- **Adaptive Emotion & Mood Engine**: Server-side mood state tracking with exponential decay, user-state detection (English & Persian), `[emotion:intensity]` tag parsing, and an animated neon sparkline wave.
- **Active Mode Detection**: Automatically classifies turns into `CHAT`, `TASK`, or `STRICT` modes with temperature capping for practical/technical accuracy.
- **Server-Side Gemini AI & Custom Routes**: Powered by `@google/genai` (`gemini-4-hydrogen` default) with optional Google Search grounding, multimodal image & text file attachments, and custom OpenAI-compatible route configuration.
- **AIWU News Feed**: Live character-themed RSS news cards with sentiment badges.
- **Bilingual EN / FA Support**: Full English and Persian (`فارسی`) UI and auto-RTL/LTR message rendering with bundled `Poppins` and `Vazirmatn` fonts.
- **Voice & Surprises**: Browser speech-to-text voice input, read-aloud TTS synthesis, and bilingual offline Surprise lines.

## Running Locally

```bash
npm install
npm run dev
```

Set `GEMINI_API_KEY` in your environment (or AI Studio Secrets) for server-side Gemini access.
