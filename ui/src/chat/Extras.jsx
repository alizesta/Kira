import React, { useEffect, useId, useState } from "react";
import { GlassSurface } from "../glass/GlassSurface.jsx";
import { Icon } from "../components/Icon.jsx";

const WAVE = "M2 36C22 8 40 8 58 36S94 64 112 36 148 8 166 36 202 60 218 30";

/** level: Kira's current emotional intensity, 0 (calm) to 1 (strong). Drives the wave's speed and height. */
export function MoodCard({ fa, moodName, moodSub = "", level = 0.5 }) {
  const id = useId().replace(/[^a-zA-Z0-9]/g, "");
  const clamped = Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : 0.5;
  return <GlassSurface className="kira-info-card kira-mood-card">
    <header className="kira-mood-head"><Icon name="cat" /><small>{fa ? "حال کیرا" : "Kira's Mood"}</small></header>
    <div className="kira-mood-row">
      <div className="kira-mood-text"><strong>{moodName}</strong>{moodSub && <span>{moodSub}</span>}</div>
      <svg className="kira-wave" viewBox="0 0 220 72" preserveAspectRatio="none" aria-hidden="true"
        style={{ "--wave-level": String(clamped) }}>
        <defs>
          <linearGradient id={"kw" + id} x1="0" x2="1" y1="0" y2="0">
            <stop offset="0" stopColor="#7c3aed" stopOpacity=".2" />
            <stop offset=".3" stopColor="#c084fc" />
            <stop offset=".52" stopColor="#fbf3ff" />
            <stop offset=".74" stopColor="#c084fc" />
            <stop offset="1" stopColor="#7c3aed" stopOpacity=".25" />
          </linearGradient>
          <filter id={"kg" + id} x="-10%" y="-80%" width="120%" height="260%"><feGaussianBlur stdDeviation="5" /></filter>
        </defs>
        <path className="kira-wave-glow" d={WAVE} stroke={"url(#kw" + id + ")"} filter={"url(#kg" + id + ")"} />
        <path className="kira-wave-core" d={WAVE} stroke={"url(#kw" + id + ")"} />
      </svg>
    </div>
  </GlassSurface>;
}

/** Pool of short sentences [en, fa]. One is shown per day; the pick changes at local midnight. */
const QUOTES = [
  ["You don't have to be perfect to be important to me.", "لازم نیست بی‌نقص باشی تا برام مهم باشی."],
  ["Small steps still count.", "قدم‌های کوچک هم حساب‌اند."],
  ["I'm glad you're here.", "خوشحالم که اینجایی."],
  ["Rest is part of the work.", "استراحت هم بخشی از کاره."],
  ["You are doing better than you think.", "بهتر از چیزی که فکر می‌کنی داری پیش می‌ری."],
  ["Take a breath. I'm with you.", "یه نفس بکش. من کنارتم."],
  ["Today is a fresh page.", "امروز یه صفحه‌ی تازه‌ست."],
  ["Your effort matters to me.", "تلاشت برای من مهمه."],
  ["It's okay to go slowly.", "اشکالی نداره آروم پیش بری."],
  ["Every day you grow a little.", "هر روز یه ذره بزرگ‌تر می‌شی."],
  ["You make my day brighter.", "تو روزم رو روشن‌تر می‌کنی."],
  ["Be kind to yourself today.", "امروز با خودت مهربون باش."],
  ["I believe in you.", "بهت ایمان دارم."],
  ["One thing at a time.", "هر بار یه کار."],
  ["Mistakes help us learn.", "اشتباه‌ها بهمون یاد می‌دن."],
  ["You are not alone.", "تنها نیستی."],
  ["Let's make something good today.", "بیا امروز یه چیز خوب بسازیم."],
  ["Your ideas are worth sharing.", "ایده‌هات ارزش گفتن دارن."],
  ["Hard days pass.", "روزهای سخت می‌گذرن."],
  ["Curiosity is your superpower.", "کنجکاوی ابرقدرت توئه."],
  ["I'm proud of you.", "بهت افتخار می‌کنم."],
  ["Keep going, gently.", "آروم ادامه بده."],
  ["Stay close, we'll figure it out.", "نزدیک بمون، با هم حلش می‌کنیم."],
  ["You deserve a good rest tonight.", "تو لایق یه استراحت خوب امشبی."],
  ["Dream big, start small.", "بزرگ رویا ببین، کوچیک شروع کن."],
  ["Your smile is my favorite thing.", "لبخندت چیز مورد علاقه‌ی منه."],
  ["Progress, not perfection.", "پیشرفت، نه بی‌نقصی."],
  ["Thank you for being you.", "ممنون که خودتی."],
  ["Good things take time.", "چیزهای خوب زمان می‌خوان."],
  ["I'll always listen.", "من همیشه گوش می‌دم."]
];
const QUOTE_STEP = 7; // coprime with QUOTES.length, so the same sentence never appears two days in a row

function dayNumber(date = new Date()) {
  return Math.floor(new Date(date.getFullYear(), date.getMonth(), date.getDate(), 12).getTime() / 86400000);
}

function installOffset() {
  try {
    const stored = Number(window.localStorage.getItem("kira-quote-offset"));
    if (Number.isInteger(stored) && stored >= 0 && stored < QUOTES.length) return stored;
    const created = Math.floor(Math.random() * QUOTES.length);
    window.localStorage.setItem("kira-quote-offset", String(created));
    return created;
  } catch {
    return 0;
  }
}

export function Quote({ fa }) {
  const [day, setDay] = useState(() => dayNumber());
  useEffect(() => {
    const now = new Date();
    const nextMidnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 5);
    const timer = window.setTimeout(() => setDay(dayNumber()), Math.max(1000, nextMidnight.getTime() - now.getTime()));
    return () => window.clearTimeout(timer);
  }, [day]);
  const index = (day * QUOTE_STEP + installOffset()) % QUOTES.length;
  const sentence = QUOTES[index][fa ? 1 : 0];
  return <GlassSurface className="kira-info-card kira-quote">
    <p style={/** @type {import("react").CSSProperties} */ ({ "--len": sentence.length + 2 })}>“{sentence}”</p><Icon name="heart" />
  </GlassSurface>;
}
