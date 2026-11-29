import type { NewsItem } from "../src/types/kira.ts";

interface FeedSpec {
  characterId: "kira" | "ren" | "mika";
  category: string;
  categoryLabel: string;
  source: string;
  url: string;
}

const FEEDS: FeedSpec[] = [
  // Kira: Gaming & Hardware
  {
    characterId: "kira",
    category: "gaming_news",
    categoryLabel: "Game Industry",
    source: "Google News · Gaming",
    url: "https://news.google.com/rss/search?q=video+game+industry+news+studios+publishers+when:7d&hl=en-US&gl=US&ceid=US:en",
  },
  {
    characterId: "kira",
    category: "gaming_hardware",
    categoryLabel: "Gaming Hardware",
    source: "Google News · Hardware",
    url: "https://news.google.com/rss/search?q=gaming+PC+OR+graphics+card+OR+GPU+OR+PlayStation+when:7d&hl=en-US&gl=US&ceid=US:en",
  },
  // Ren: Economy, Markets & Crypto
  {
    characterId: "ren",
    category: "economy_markets",
    categoryLabel: "Economy & Markets",
    source: "Google News · Markets",
    url: "https://news.google.com/rss/search?q=economy+OR+inflation+OR+central+bank+OR+stock+market+when:7d&hl=en-US&gl=US&ceid=US:en",
  },
  {
    characterId: "ren",
    category: "crypto",
    categoryLabel: "Crypto & Tech",
    source: "Google News · Crypto",
    url: "https://news.google.com/rss/search?q=Bitcoin+OR+Ethereum+OR+AI+semiconductor+when:7d&hl=en-US&gl=US&ceid=US:en",
  },
  // Mika: Health, Medicine & Wellness
  {
    characterId: "mika",
    category: "medical_science",
    categoryLabel: "Medical Science",
    source: "Google News · Health",
    url: "https://news.google.com/rss/search?q=medical+research+OR+clinical+trial+OR+public+health+when:7d&hl=en-US&gl=US&ceid=US:en",
  },
  {
    characterId: "mika",
    category: "nutrition",
    categoryLabel: "Nutrition & Wellness",
    source: "Google News · Wellness",
    url: "https://news.google.com/rss/search?q=nutrition+OR+healthy+eating+OR+sleep+OR+hydration+when:7d&hl=en-US&gl=US&ceid=US:en",
  },
];

const NEGATIVE_WORDS = [
  "crash", "plunge", "drop", "fall", "loss", "ban", "layoff", "hack", "breach", "crisis", "warning",
  "سقوط", "ریزش", "افت", "کاهش", "زیان", "بحران", "هک", "تحریم", "خطر",
];
const POSITIVE_WORDS = [
  "growth", "gain", "surge", "rise", "record", "profit", "win", "launch", "improve", "breakthrough",
  "رشد", "افزایش", "صعود", "سود", "جهش", "رکورد", "موفق", "بهبود", "پیشرفت",
];

function guessSentiment(text: string): "positive" | "negative" | "neutral" {
  const lower = text.toLowerCase();
  let bad = 0;
  let good = 0;
  for (const w of NEGATIVE_WORDS) if (lower.includes(w)) bad++;
  for (const w of POSITIVE_WORDS) if (lower.includes(w)) good++;
  if (bad > good) return "negative";
  if (good > bad) return "positive";
  return "neutral";
}

function decodeHtml(str: string): string {
  const unescaped = str
    .replace(/<!\[CDATA\[([\s\S]*?)\]\]>/g, "$1")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&nbsp;/g, " ");
  return unescaped
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function extractTag(block: string, tag: string): string {
  const rx = new RegExp(`<${tag}[^>]*>([\\s\\S]*?)</${tag}>`, "i");
  const m = rx.exec(block);
  return m ? decodeHtml(m[1]) : "";
}

function parseRssItems(xml: string, spec: FeedSpec): NewsItem[] {
  const items: NewsItem[] = [];
  const itemRx = /<(?:item|entry)[\s>]([\s\S]*?)<\/(?:item|entry)>/gi;
  let match: RegExpExecArray | null;
  let idx = 0;
  while ((match = itemRx.exec(xml)) !== null && idx < 6) {
    const block = match[1];
    const title = extractTag(block, "title");
    let link = extractTag(block, "link");
    if (!link) {
      const hrefMatch = /<link[^>]+href=["']([^"']+)["']/i.exec(block);
      if (hrefMatch) link = hrefMatch[1];
    }
    const summary = extractTag(block, "description") || extractTag(block, "summary") || title;
    const pubDate = extractTag(block, "pubDate") || extractTag(block, "published") || new Date().toISOString();
    const sourceTag = extractTag(block, "source") || spec.source;
    if (!title) continue;
    items.push({
      id: `${spec.characterId}-${spec.category}-${idx}-${title.slice(0, 18)}`,
      characterId: spec.characterId,
      category: spec.category,
      categoryLabel: spec.categoryLabel,
      source: sourceTag,
      title: title.slice(0, 180),
      summary: summary.slice(0, 260),
      link: link.startsWith("http") ? link : "https://news.google.com",
      publishedAt: pubDate,
      sentiment: guessSentiment(`${title} ${summary}`),
    });
    idx++;
  }
  return items;
}

const cache = new Map<string, { at: number; items: NewsItem[] }>();
const CACHE_TTL_MS = 15 * 60 * 1000;

export async function fetchCharacterNews(characterId: string, force = false): Promise<NewsItem[]> {
  const cid = (characterId === "ren" || characterId === "mika" ? characterId : "kira") as "kira" | "ren" | "mika";
  const cached = cache.get(cid);
  if (!force && cached && Date.now() - cached.at < CACHE_TTL_MS) {
    return cached.items;
  }

  const specs = FEEDS.filter((f) => f.characterId === cid);
  const results = await Promise.allSettled(
    specs.map(async (spec) => {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 7000);
      try {
        const resp = await fetch(spec.url, {
          signal: controller.signal,
          headers: { "User-Agent": "ProjectKira/1.6" },
        });
        if (!resp.ok) return [];
        const xml = await resp.text();
        return parseRssItems(xml, spec);
      } finally {
        clearTimeout(timer);
      }
    })
  );

  const items: NewsItem[] = [];
  for (const res of results) {
    if (res.status === "fulfilled") {
      items.push(...res.value);
    }
  }

  const unique = items.slice(0, 9);
  if (unique.length > 0) {
    cache.set(cid, { at: Date.now(), items: unique });
  }
  return unique;
}
