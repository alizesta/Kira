import React from "react";
import { GlassSurface } from "../glass/GlassSurface.jsx";

export function MoodCard({ fa, moodName }) {
  return <GlassSurface className="kira-info-card kira-mood-card"><small>🐱 {fa ? "حال کیرا" : "Kira's Mood"}</small><strong>{moodName}</strong>
    <svg className="kira-wave" viewBox="0 0 120 24" aria-hidden="true"><path d="M0 12 Q15 0 30 12 T60 12 T90 12 T120 12" /></svg></GlassSurface>;
}

const QUOTES = [["You don't have to be perfect to be important to me.", "لازم نیست بی‌نقص باشی تا برام مهم باشی."],
  ["Small steps still count.", "قدم‌های کوچک هم حساب‌اند."], ["I'm glad you're here.", "خوشحالم که اینجایی."]];
export function Quote({ fa }) {
  return <GlassSurface className="kira-info-card kira-quote"><p>“{QUOTES[new Date().getDate() % QUOTES.length][fa ? 1 : 0]}”</p><span>♡</span></GlassSurface>;
}
