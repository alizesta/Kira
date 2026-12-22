import React, { useCallback, useEffect, useRef, useState } from "react";
import { createRequestGuard } from "./request-guard.js";
import { call } from "../bridge/call.js";
import { createNewsClient } from "../news/news-client.js";
import { Icon } from "../components/Icon.jsx";
import { GlassButton, GlassField, GlassPanel, GlassSelect } from "@kira/glass";
import { useI18n } from "@kira/i18n";
import { getNewsHealth, getNewsMetadata, getNewsSentiment } from "../news/news-presentation.js";

const newsClient = createNewsClient(call);

function listOf(value, key) {
  if (Array.isArray(value)) return value;
  if (!value || typeof value !== "object") return [];
  if (key && Array.isArray(value[key])) return value[key];
  for (const name of ["characters", "posts", "items"]) if (Array.isArray(value[name])) return value[name];
  return [];
}

function asRecord(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

function refreshErrorsOf(value) {
  const page = asRecord(value);
  const persisted = String(page.last_refresh_error || "").split(";").map(item => item.trim()).filter(Boolean);
  const transient = Array.isArray(page.refresh_errors)
    ? page.refresh_errors.map(item => String(item || "").trim()).filter(Boolean)
    : [];
  return [...new Set([...persisted, ...transient])].slice(0, 5);
}

function safeExternalUrl(value) {
  try {
    const raw = String(value || "");
    if (raw.length > 2048) return "";
    const url = new URL(raw);
    return (url.protocol === "https:" || url.protocol === "http:") && !url.username && !url.password ? url.href : "";
  } catch {
    return "";
  }
}

function formatDate(value, locale) {
  if (value === undefined || value === null || value === "") return "";
  const numeric = typeof value === "number" ? value : Number.NaN;
  const date = new Date(Number.isFinite(numeric) ? (numeric < 1e12 ? numeric * 1000 : numeric) : value);
  return Number.isNaN(date.getTime()) ? String(value) : date.toLocaleString(locale === "fa" ? "fa-IR" : "en-US");
}

export default function AIWUPage() {
  const { locale } = useI18n();
  const fa = locale === "fa";
  const [characters, setCharacters] = useState([]);
  const [characterId, setCharacterId] = useState("kira");
  const feedGuard = useRef(createRequestGuard());
  const [posts, setPosts] = useState([]);
  const [newsOffset, setNewsOffset] = useState(0);
  const [hasMorePosts, setHasMorePosts] = useState(false);
  const [loadingMorePosts, setLoadingMorePosts] = useState(false);
  const [region, setRegion] = useState({ city: "", country: "", confirmed: false, source: "manual", confirmed_at: "" });
  const [cityDraft, setCityDraft] = useState("");
  const [countryDraft, setCountryDraft] = useState("");
  const [regionConfirmed, setRegionConfirmed] = useState(false);
  const [loading, setLoading] = useState(true);
  const [savingRegion, setSavingRegion] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [readingId, setReadingId] = useState("");
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [feedHealth, setFeedHealth] = useState(null);

  const loadInitial = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const [characterResult, settingsResult] = await Promise.all([
        newsClient.listCharacters(),
        newsClient.getSettings(["active_character_id", "news_health_region"])
      ]);
      const found = listOf(characterResult, "characters").map(item => ({
        id: String(item.character_id || item.id || item.cid || ""),
        name: String(item.name || item.display_name || item.character_id || item.id || "")
      })).filter(item => item.id);
      setCharacters(found);
      const values = asRecord(asRecord(settingsResult).values || settingsResult);
      const savedId = String(values.active_character_id || "kira");
      const nextId = found.some(item => item.id === savedId) ? savedId : found[0]?.id || "kira";
      setCharacterId(nextId);
      const savedRegion = asRecord(values.news_health_region);
      const nextRegion = {
        city: String(savedRegion.city || ""),
        country: String(savedRegion.country || ""),
        confirmed: savedRegion.confirmed === true,
        source: String(savedRegion.source || "manual"),
        confirmed_at: String(savedRegion.confirmed_at || "")
      };
      setRegion(nextRegion);
      setCityDraft(nextRegion.city);
      setCountryDraft(nextRegion.country);
      setRegionConfirmed(nextRegion.confirmed);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "بارگذاری AIWU ناموفق بود." : "AIWU could not be loaded."));
    } finally {
      setLoading(false);
    }
  }, [fa]);

  useEffect(() => { void loadInitial(); }, [loadInitial]);

  useEffect(() => {
    if (!characterId) return;
    let active = true;
    const token = feedGuard.current.begin(characterId);
    setLoading(true);
    setLoadingMorePosts(false);
    setError("");
    setPosts([]);
    setFeedHealth(null);
    setNewsOffset(0);
    setHasMorePosts(false);
    newsClient.list(characterId, 50, 0)
      .then(result => {
        if (!active || !feedGuard.current.isCurrent(token)) return;
        const page = asRecord(result);
        const items = listOf(page, "posts");
        setFeedHealth(getNewsHealth(page));
        setPosts(items);
        setNewsOffset(Number(page.next_offset) || items.length);
        setHasMorePosts(page.has_more === true);
        const refreshErrors = refreshErrorsOf(page);
        setStatus(refreshErrors.length
          ? (fa ? "آخرین به‌روزرسانی خبرها با خطا مواجه شد: " : "The latest News refresh reported errors: ") + refreshErrors.join(" · ")
          : page.refreshing === true
            ? (fa ? "به‌روزرسانی خبرها در Core در حال انجام است." : "Core is refreshing News.")
            : "");
      })
      .catch(cause => { if (active) setError(cause instanceof Error ? cause.message : (fa ? "فید خبر بارگذاری نشد." : "News feed could not be loaded.")); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [characterId, fa]);

  const reloadSavedFeed = async () => {
    if (!characterId || loading) return;
    setLoading(true);
    setError("");
    const token = feedGuard.current.begin(characterId);
    try {
      const result = asRecord(await newsClient.list(characterId, 50, 0));
      if (!feedGuard.current.isCurrent(token)) return;
      const items = listOf(result, "posts");
      setFeedHealth(getNewsHealth(result));
      setPosts(items);
      setNewsOffset(Number(result.next_offset) || items.length);
      setHasMorePosts(result.has_more === true);
      const refreshErrors = refreshErrorsOf(result);
      setStatus(refreshErrors.length
        ? (fa ? "آخرین به‌روزرسانی خبرها با خطا مواجه شد: " : "The latest News refresh reported errors: ") + refreshErrors.join(" · ")
        : result.refreshing === true
          ? (fa ? "به‌روزرسانی خبرها در Core در حال انجام است." : "Core is refreshing News.")
          : (fa ? "فید ذخیره‌شده دوباره خوانده شد." : "Saved feed reloaded from Core."));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "خواندن فید ناموفق بود." : "Feed reload failed."));
    } finally {
      setLoading(false);
    }
  };

  const loadMorePosts = async () => {
    if (!characterId || loadingMorePosts || !hasMorePosts) return;
    setLoadingMorePosts(true);
    setError("");
    const token = feedGuard.current.current();
    try {
      const result = asRecord(await newsClient.list(characterId, 50, newsOffset));
      if (!feedGuard.current.isCurrent(token)) return;
      const items = listOf(result, "posts");
      setPosts(current => [...current, ...items]);
      setNewsOffset(Number(result.next_offset) || (newsOffset + items.length));
      setHasMorePosts(result.has_more === true);
    } catch (cause) {
      if (!feedGuard.current.isCurrent(token)) return;
      setError(cause instanceof Error ? cause.message : (fa ? "خبرهای قدیمی‌تر بارگذاری نشدند." : "Older news could not be loaded."));
    } finally {
      setLoadingMorePosts(false);
    }
  };

  const refreshFeed = async () => {
    if (!characterId || refreshing) return;
    setRefreshing(true);
    setError("");
    setStatus("");
    try {
      const result = asRecord(await newsClient.refresh(characterId));
      const payload = asRecord(result.payload);
      const started = result.started === true || payload.started === true;
      const inProgress = result.refreshing === true || payload.refreshing === true;
      setStatus(started
        ? (fa ? "به‌روزرسانی خبرها در Core آغاز شد." : "Core started the News refresh.")
        : inProgress
          ? (fa ? "به‌روزرسانی این شخصیت از قبل در حال اجراست." : "A News refresh is already running for this character.")
          : (fa ? "به‌روزرسانی خبرها آغاز نشد." : "Core did not start a News refresh."));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "شروع به‌روزرسانی خبرها ناموفق بود." : "Could not start the News refresh."));
    } finally {
      setRefreshing(false);
    }
  };

  const saveRegion = async () => {
    const city = cityDraft.trim().replace(/\s+/g, " ");
    const country = countryDraft.trim().replace(/\s+/g, " ");
    if (!city || !country || savingRegion) return;
    setSavingRegion(true);
    setError("");
    setStatus("");
    const next = {
      city, country, confirmed: Boolean(regionConfirmed), source: "manual",
      confirmed_at: regionConfirmed ? new Date().toISOString() : ""
    };
    try {
      await newsClient.saveRegion(next);
      setRegion(next);
      setStatus(fa ? "منطقه سلامت میکا ذخیره شد." : "Mika's health region was saved.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "ذخیره منطقه ناموفق بود." : "Region could not be saved."));
    } finally {
      setSavingRegion(false);
    }
  };

  const readAloud = async post => {
    const id = String(post.id || post.url || post.title || "");
    const text = [post.title, post.summary].map(value => String(value || "").trim()).filter(Boolean).join(". ");
    if (!text || readingId) return;
    setReadingId(id);
    setStatus("");
    try {
      await newsClient.speak(characterId, text);
      setStatus(fa ? "خواندن خبر شروع شد." : "Read-aloud started.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "خواندن خبر ناموفق بود." : "Could not read this article aloud."));
    } finally {
      setReadingId("");
    }
  };

  const characterOptions = characters.map(character => ({ value: character.id, label: character.name }));
  const healthLabels = {
    healthy: fa ? "منابع سالم" : "Sources healthy",
    degraded: fa ? "فید دچار اختلال است" : "Feed degraded",
    stale: fa ? "داده‌های خبر قدیمی هستند" : "News data is stale",
    empty: fa ? "منابع سالم اما خالی هستند" : "Sources are healthy but empty",
    unknown: fa ? "وضعیت منابع نامشخص است" : "Source health unknown"
  };
  const sourceStatusLabels = {
    success: fa ? "موفق" : "Success",
    empty: fa ? "خالی" : "Empty",
    parse_error: fa ? "خطای تجزیه" : "Parse error",
    fetch_error: fa ? "خطای دریافت" : "Fetch error",
    cancelled: fa ? "لغوشده" : "Cancelled"
  };
  return <section className="kira-aiwu-page" dir={fa ? "rtl" : "ltr"} aria-labelledby="kira-aiwu-title">
    <header className="kira-aiwu-header">
      <div>
        <p className="kira-home-eyebrow">AIWU · JOURNAL</p>
        <h1 id="kira-aiwu-title">{fa ? "خبرها و ژورنال" : "News & Journal"}</h1>
        <p>{fa ? "فید ذخیره‌شده و مستقل هر شخصیت؛ بدون محتوای ساختگی یا مکان‌یابی خودکار." : "A separate saved feed for each character, with no fabricated content or automatic geolocation."}</p>
      </div>
      <div className="kira-aiwu-toolbar">
        <GlassSelect label={fa ? "شخصیت" : "Character"} value={characterId} options={characterOptions} disabled={loading || loadingMorePosts || !characterOptions.length} onChange={setCharacterId} />
        <GlassButton tone="accent" disabled={loading || loadingMorePosts || refreshing || !characterId} onClick={() => void refreshFeed()}>
          <Icon name="refresh" size={16} /> {refreshing ? (fa ? "در حال شروع…" : "Starting…") : (fa ? "به‌روزرسانی خبرها" : "Refresh news")}
        </GlassButton>
        <GlassButton tone="neutral" disabled={loading || loadingMorePosts || refreshing || !characterId} onClick={() => void reloadSavedFeed()}>
          <Icon name="refresh" size={16} /> {fa ? "بازخوانی ذخیره‌ها" : "Reload saved feed"}
        </GlassButton>
      </div>
    </header>

    {error && <div className="kira-home-error" role="alert">{error}</div>}
    {status && <div className="kira-home-status" role="status">{status}</div>}
    {feedHealth && feedHealth.sourceCount > 0 && <div className={`kira-home-status kira-aiwu-health kira-aiwu-health--${feedHealth.status}`} role="status">
      <strong>{healthLabels[feedHealth.status] || healthLabels.unknown}</strong>
      <span>
        {fa
          ? `${feedHealth.sourceCount} منبع · ${feedHealth.healthySources} سالم · ${feedHealth.emptySources} خالی · ${feedHealth.failedSources} خطادار · ${feedHealth.staleSources} قدیمی`
          : `${feedHealth.sourceCount} sources · ${feedHealth.healthySources} healthy · ${feedHealth.emptySources} empty · ${feedHealth.failedSources} failed · ${feedHealth.staleSources} stale`}
      </span>
      <details>
        <summary>{fa ? "جزئیات منابع" : "Source details"}</summary>
        <ul>
          {feedHealth.sources.map((source, index) => <li key={source.sourceKey || `${source.label}-${index}`}>
            <strong>{source.label}</strong>
            <span>{sourceStatusLabels[source.status] || sourceStatusLabels.fetch_error}</span>
            {source.lastAttemptAt > 0 && <small>{(fa ? "آخرین تلاش: " : "Last attempt: ") + formatDate(source.lastAttemptAt, locale)}</small>}
            {source.lastSuccessAt > 0 && <small>{(fa ? "آخرین موفقیت: " : "Last success: ") + formatDate(source.lastSuccessAt, locale)}</small>}
            <small>{fa ? `${source.itemCount} آیتم · ${source.durationMs}ms` : `${source.itemCount} items · ${source.durationMs}ms`}</small>
            {source.errorCode && <code>{source.errorCode}</code>}
          </li>)}
        </ul>
      </details>
    </div>}
    {loading && <p className="kira-home-loading" role="status">{fa ? "در حال دریافت خبرهای ذخیره‌شده…" : "Loading saved articles…"}</p>}

    {characterId === "mika" && <GlassPanel className="kira-aiwu-region">
      <div>
        <h2>{fa ? "منطقه سلامت محلی میکا" : "Mika's local health region"}</h2>
        <p>{fa ? "شهر و کشور را دستی وارد کن. هشدار محلی فقط با تأیید صریح ثبت می‌شود." : "Enter a city and country manually. Local alerts are recorded only after explicit confirmation."}</p>
      </div>
      <div className="kira-aiwu-region__fields">
        <label><span>{fa ? "شهر" : "City"}</span><GlassField value={cityDraft} maxLength={100} disabled={savingRegion} onChange={event => setCityDraft(event.target.value)} /></label>
        <label><span>{fa ? "کشور" : "Country"}</span><GlassField value={countryDraft} maxLength={100} disabled={savingRegion} onChange={event => setCountryDraft(event.target.value)} /></label>
      </div>
      <label className="kira-aiwu-confirm">
        <input type="checkbox" checked={regionConfirmed} disabled={savingRegion || !cityDraft.trim() || !countryDraft.trim()} onChange={event => setRegionConfirmed(event.target.checked)} />
        <span>{fa ? "این منطقه را برای هشدارهای محلی میکا تأیید می‌کنم" : "I confirm this region for Mika's local alerts"}</span>
      </label>
      <div className="kira-aiwu-region__footer">
        <small>{region.city && region.country ? (fa ? "منطقه ذخیره‌شده: " : "Saved region: ") + region.city + ", " + region.country + " · " + (region.confirmed ? (fa ? "تأیید شده" : "Confirmed") : (fa ? "تأیید نشده" : "Not confirmed")) : (fa ? "هنوز منطقه‌ای ذخیره نشده است." : "No region saved yet.")}</small>
        <GlassButton tone="accent" disabled={savingRegion || !cityDraft.trim() || !countryDraft.trim()} onClick={() => void saveRegion()}>{fa ? "ذخیره منطقه" : "Save region"}</GlassButton>
      </div>
    </GlassPanel>}

    {!loading && !error && <div className="kira-aiwu-feed">
      {posts.map((post, index) => {
        const url = safeExternalUrl(post.url);
        const title = String(post.title || (fa ? "بدون عنوان" : "Untitled"));
        const summary = String(post.summary || "");
        const metadata = getNewsMetadata(post);
        const id = String(post.id || post.url || title + "-" + index);
        return <GlassPanel key={id} tier="flat" className="kira-aiwu-article" data-news-sentiment={characterId === "ren" ? getNewsSentiment(post) : undefined}>
          <div className="kira-aiwu-article__meta">
            <span>{String(post.category || (fa ? "خبر" : "News"))}</span>
            {(metadata.publishedAt ?? post.published_at) && <time>{formatDate(metadata.publishedAt ?? post.published_at, locale)}</time>}
            {metadata.updatedAt && <small>{(fa ? "به‌روزرسانی: " : "Updated: ") + formatDate(metadata.updatedAt, locale)}</small>}
            {post.expires_at && <small>{(fa ? "انقضا: " : "Expires: ") + formatDate(post.expires_at, locale)}</small>}
            {metadata.importance && <span className={`kira-aiwu-badge kira-aiwu-badge--importance-${metadata.importance}`}>{({
              urgent: fa ? "فوری" : "Urgent", high: fa ? "مهم" : "High importance",
              normal: fa ? "عادی" : "Normal", low: fa ? "کم‌اهمیت" : "Low"
            })[metadata.importance]}</span>}
            {metadata.confidence && <span className="kira-aiwu-badge kira-aiwu-badge--confidence">{({
              confirmed: fa ? "تأییدشده" : "Confirmed", reported: fa ? "گزارش‌شده" : "Reported",
              unverified: fa ? "تأییدنشده" : "Unverified"
            })[metadata.confidence]}</span>}
            {metadata.sentiment && <span className={`kira-aiwu-badge kira-aiwu-badge--sentiment kira-aiwu-badge--sentiment-${metadata.sentiment}`}>{({
              positive: fa ? "حس مثبت" : "Positive",
              negative: fa ? "حس منفی" : "Negative",
              neutral: fa ? "خنثی" : "Neutral"
            })[metadata.sentiment]}</span>}
            {metadata.updateState && metadata.updateState !== "new" && <span className={`kira-aiwu-badge kira-aiwu-badge--update kira-aiwu-badge--update-${metadata.updateState}`}>{({
              duplicate: fa ? "تکراری" : "Duplicate", updated: fa ? "به‌روزرسانی‌شده" : "Updated",
              corrected: fa ? "اصلاح‌شده" : "Corrected", retracted: fa ? "پس‌گرفته‌شده" : "Retracted",
              conflicting: fa ? "گزارش‌های متناقض" : "Conflicting reports"
            })[metadata.updateState]}</span>}
            {metadata.corroborationCount !== null && <small>{fa ? `${metadata.corroborationCount} ناشر مستقل` : `${metadata.corroborationCount} independent publishers`}</small>}
          </div>
          <h2>{title}</h2>
          {summary && <p>{summary}</p>}
          {metadata.sources.length > 0 && <ul className="kira-aiwu-article__sources" aria-label={fa ? "منابع خبر" : "News sources"}>
            {metadata.sources.map((source, sourceIndex) => <li key={source.url || `${source.label}-${sourceIndex}`}>
              {source.url
                ? <a href={source.url} target="_blank" rel="noopener noreferrer">{source.label || (fa ? "مشاهده منبع" : "Open source")}</a>
                : <span>{source.label}</span>}
              {source.publishedAt && <time>{formatDate(source.publishedAt, locale)}</time>}
            </li>)}
          </ul>}
          <div className="kira-aiwu-article__footer">
            <small>{[post.source, post.region].filter(Boolean).map(String).join(" · ")}</small>
            <div>
              <GlassButton tone="quiet" disabled={readingId === id || !summary && !title} onClick={() => void readAloud(post)}>
                <Icon name="speaker" size={15} /> {readingId === id ? (fa ? "در حال خواندن…" : "Reading…") : (fa ? "خواندن" : "Read aloud")}
              </GlassButton>
              {url && <a href={url} target="_blank" rel="noopener noreferrer">{fa ? "منبع" : "Open source"}</a>}
            </div>
          </div>
        </GlassPanel>;
      })}
      {!posts.length && <p className="kira-home-empty">{fa ? "برای این شخصیت خبر ذخیره‌شده‌ای وجود ندارد." : "No saved articles for this character."}</p>}
      {hasMorePosts && <div className="kira-aiwu-feed__more">
        <GlassButton tone="quiet" disabled={loadingMorePosts} onClick={() => void loadMorePosts()}>
          {loadingMorePosts ? (fa ? "در حال بارگذاری…" : "Loading…") : (fa ? "خبرهای قدیمی‌تر" : "Load older news")}
        </GlassButton>
      </div>}
    </div>}
    <p className="kira-aiwu-note">{fa ? "به‌روزرسانی در Core انجام می‌شود؛ پس از پایان، فید ذخیره‌شده را دوباره بارگذاری کن." : "Refresh runs in Core. Reload the saved feed after it finishes to view new items."}</p>
  </section>;
}
