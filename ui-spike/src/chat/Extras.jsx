import React, { useId } from "react";
import { GlassSurface } from "../glass/GlassSurface.jsx";
import { Icon } from "../components/Icon.jsx";

const WAVE = "M2 36C22 8 40 8 58 36S94 64 112 36 148 8 166 36 202 60 218 30";

export function MoodCard({ fa, moodName, moodSub = "" }) {
  const id = useId().replace(/[^a-zA-Z0-9]/g, "");
  return <GlassSurface className="kira-info-card kira-mood-card">
    <header className="kira-mood-head"><Icon name="cat" /><small>{fa ? "حال کیرا" : "Kira's Mood"}</small></header>
    <div className="kira-mood-row">
      <div className="kira-mood-text"><strong>{moodName}</strong>{moodSub && <span>{moodSub}</span>}</div>
      <svg className="kira-wave" viewBox="0 0 220 72" preserveAspectRatio="none" aria-hidden="true">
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

const QUOTES = [["You don't have to be perfect to be important to me.", "لازم نیست بی‌نقص باشی تا برام مهم باشی."],
  ["Small steps still count.", "قدم‌های کوچک هم حساب‌اند."], ["I'm glad you're here.", "خوشحالم که اینجایی."]];
export function Quote({ fa }) {
  return <GlassSurface className="kira-info-card kira-quote"><p>“{QUOTES[new Date().getDate() % QUOTES.length][fa ? 1 : 0]}”</p><Icon name="heart" /></GlassSurface>;
}
