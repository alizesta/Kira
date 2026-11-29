import { useEffect, useState } from "react";
import { ExternalLink, RefreshCw, TrendingDown, TrendingUp } from "lucide-react";
import type { CharacterProfile, NewsItem, UiLang } from "../types/kira.ts";

interface Props {
  character: CharacterProfile;
  lang: UiLang;
}

export function NewsFeedPanel({ character, lang }: Props) {
  const [items, setItems] = useState<NewsItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const fa = lang === "fa";

  const loadNews = async (force = false) => {
    setLoading(true);
    setError("");
    try {
      const cid = character.id === "ren" || character.id === "mika" ? character.id : "kira";
      const resp = await fetch(`/api/news/${cid}${force ? "?force=1" : ""}`);
      const data = (await resp.json()) as { ok: boolean; items: NewsItem[]; error?: string };
      if (!data.ok && data.error) setError(data.error);
      setItems(data.items || []);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Could not load news feed.");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadNews(false);
  }, [character.id]);

  const subtitle =
    character.id === "ren"
      ? fa
        ? "رِن · اقتصاد، بازار و فناوری"
        : "Ren · Economy, Markets & Crypto"
      : character.id === "mika"
        ? fa
          ? "میکا · پزشکی، تغذیه و سلامت"
          : "Mika · Health, Medicine & Wellness"
        : fa
          ? "کیرا · اخبار بازی و سخت‌افزار"
          : "Kira · Gaming & Hardware";

  return (
    <div
      className="flex h-full flex-col overflow-hidden rounded-[20px] border p-4 backdrop-blur-xl"
      style={{
        background: "rgba(14, 7, 32, 0.72)",
        borderColor: `${character.theme.main}55`,
      }}
    >
      <div className="mb-4 flex items-center justify-between gap-3 border-b border-white/10 pb-3">
        <div>
          <h2 className="text-base font-bold text-white flex items-center gap-2">
            <span>AIWU</span>
            <span className="text-xs font-medium px-2 py-0.5 rounded-full bg-white/10" style={{ color: character.theme.name }}>
              {subtitle}
            </span>
          </h2>
          <p className="text-xs text-[#A9B4D2] mt-0.5">
            {fa ? "اخبار زنده متناسب با تخصص شخصیت فعال" : "Live curated RSS headlines matched to the active character"}
          </p>
        </div>
        <button
          type="button"
          onClick={() => loadNews(true)}
          disabled={loading}
          className="flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-semibold text-white transition hover:brightness-110 disabled:opacity-50"
          style={{
            background: `${character.theme.main}2A`,
            borderColor: `${character.theme.main}70`,
          }}
        >
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          {fa ? "به‌روزرسانی" : "Refresh"}
        </button>
      </div>

      {error && (
        <div className="mb-3 rounded-xl border border-rose-400/40 bg-rose-950/40 px-3 py-2 text-xs text-rose-200">
          {error}
        </div>
      )}

      <div className="flex-1 overflow-y-auto pr-1">
        {loading && items.length === 0 ? (
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2 lg:grid-cols-3">
            {Array.from({ length: 6 }).map((_, idx) => (
              <div
                key={idx}
                className="h-44 animate-pulse rounded-2xl border border-white/10 bg-white/5 p-4"
              />
            ))}
          </div>
        ) : items.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center text-center text-sm text-[#A9B4D2]">
            <p className="font-semibold text-white">
              {fa ? "هنوز خبری دریافت نشده" : "No stories available right now"}
            </p>
            <p className="mt-1 text-xs opacity-80">
              {fa ? "دکمه به‌روزرسانی را بزنید تا فیدها بررسی شوند." : "Click Refresh to fetch the latest headlines."}
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
            {items.map((item) => {
              const positive = item.sentiment === "positive";
              const negative = item.sentiment === "negative";
              const borderCol = positive ? "#35d07f" : `${character.theme.main}66`;
              return (
                <article
                  key={item.id}
                  className="flex flex-col justify-between rounded-2xl border p-3.5 transition hover:translate-y-[-1px]"
                  style={{
                    background: positive ? "rgba(8, 32, 21, 0.88)" : "rgba(17, 11, 39, 0.86)",
                    borderColor: borderCol,
                  }}
                >
                  <div>
                    <div className="mb-2 flex items-center justify-between gap-2 text-[11px]">
                      <span
                        className="rounded-md px-2 py-0.5 font-semibold"
                        style={{
                          background: positive ? "rgba(53, 208, 127, 0.2)" : `${character.theme.main}26`,
                          color: positive ? "#7ff0b3" : character.theme.name,
                        }}
                      >
                        {item.categoryLabel}
                      </span>
                      {(positive || negative) && (
                        <span
                          className={`flex items-center gap-1 font-semibold ${
                            positive ? "text-[#35d07f]" : "text-[#ff5964]"
                          }`}
                        >
                          {positive ? <TrendingUp className="h-3 w-3" /> : <TrendingDown className="h-3 w-3" />}
                          {positive ? (fa ? "مثبت" : "Positive") : fa ? "منفی" : "Negative"}
                        </span>
                      )}
                    </div>
                    <h3 className="line-clamp-2 text-sm font-bold leading-snug text-white">
                      {item.title}
                    </h3>
                    <p className="mt-1.5 line-clamp-3 text-xs leading-relaxed text-[#D8D0ED]">
                      {item.summary}
                    </p>
                  </div>

                  <div className="mt-3 flex items-center justify-between gap-2 border-t border-white/10 pt-2.5">
                    <span className="truncate text-[11px] text-[#A9B4D2]">{item.source}</span>
                    <a
                      href={item.link}
                      target="_blank"
                      rel="noreferrer"
                      className="flex shrink-0 items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-semibold text-white transition hover:brightness-125"
                      style={{
                        background: positive ? "rgba(30, 140, 88, 0.45)" : `${character.theme.main}33`,
                        borderColor: positive ? "#35d07f88" : `${character.theme.main}88`,
                      }}
                    >
                      {fa ? "مشاهده" : "Open"}
                      <ExternalLink className="h-3 w-3" />
                    </a>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
