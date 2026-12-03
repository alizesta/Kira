import React, { useEffect, useRef, useState } from "react";

export function StatCards({ fa, total, moodName }) {
  const level = Math.floor(Math.sqrt(total / 5)) + 1;
  const low = 5 * (level - 1) ** 2, high = 5 * level ** 2;
  const percent = Math.round(((total - low) / (high - low)) * 100);
  const h = new Date().getHours();
  const vibe = h < 6 ? ["☾", fa ? "شب آرام" : "Quiet night", fa ? "وقت حرف‌های عمیق" : "perfect for deep talks"]
    : h < 12 ? ["☀", fa ? "صبح تازه" : "Fresh morning", fa ? "یک شروع خوب" : "a gentle start"]
    : h < 18 ? ["⛅", fa ? "بعدازظهر" : "Bright afternoon", fa ? "وقت تمرکز" : "time to focus"]
    : ["☁", fa ? "عصر دنج" : "Cozy evening", fa ? "عالی برای گپ" : "perfect for deep talks"];
  return <div className="kira-chat-stats" role="group">
    <article><div><span>♡ {fa ? "پیوند ما" : "Our Bond"}</span><strong>{fa ? "سطح " : "Level "}{level}</strong><small>{total} {fa ? "پیام" : "messages"}</small></div>
      <i className="kira-ring" style={{ "--p": percent + "%" }}><b>{percent}%</b></i></article>
    <article><div><span>☺ {fa ? "حال کیرا" : "Kira's Mood"}</span><strong>{moodName}</strong>
      <svg className="kira-wave" viewBox="0 0 120 24" aria-hidden="true"><path d="M0 12 Q10 0 20 12 T40 12 T60 12 T80 12 T100 12 T120 12" /></svg></div></article>
    <article><div><span>☆ {fa ? "حال امروز" : "Today's Vibe"}</span><strong>{vibe[1]}</strong><small>{vibe[2]}</small></div><i className="kira-vibe">{vibe[0]}</i></article>
  </div>;
}

export function Playlist({ fa }) {
  const audio = useRef(null), input = useRef(null);
  const [track, setTrack] = useState(null);
  const [playing, setPlaying] = useState(false);
  useEffect(() => () => { if (track) URL.revokeObjectURL(track.url); }, [track]);
  useEffect(() => {
    const open = () => input.current?.click();
    window.addEventListener("kira-open-music", open);
    return () => window.removeEventListener("kira-open-music", open);
  }, []);
  return <section className="kira-info-card kira-playlist">
    <small>♫ {fa ? "پلی‌لیست کیرا" : "Kira's Playlist"}</small>
    <div><button type="button" className="kira-track" onClick={() => input.current?.click()}>{track ? track.name : (fa ? "انتخاب آهنگ…" : "Choose a song…")}</button>
      <button type="button" className="kira-play" aria-label="Play" onClick={() => { if (!track) input.current.click(); else if (playing) audio.current.pause(); else void audio.current.play(); }}>{playing ? "❚❚" : "▶"}</button></div>
    <div className={"kira-bars" + (playing ? " is-on" : "")} aria-hidden="true">{Array.from({ length: 28 }, (_, i) => <i key={i} style={{ height: 4 + (i * 7) % 15, animationDelay: (i % 7) / 10 + "s" }} />)}</div>
    <input hidden ref={input} type="file" accept="audio/*" onChange={e => { const f = e.target.files?.[0]; if (f) setTrack({ name: f.name.replace(/\.[^.]+$/, ""), url: URL.createObjectURL(f) }); }} />
    {track && <audio ref={audio} src={track.url} autoPlay onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} />}
  </section>;
}

const QUOTES = [["You don't have to be perfect to be important to me.", "لازم نیست بی‌نقص باشی تا برام مهم باشی."],
  ["Small steps still count.", "قدم‌های کوچک هم حساب‌اند."], ["I'm glad you're here.", "خوشحالم که اینجایی."]];
export function Quote({ fa }) {
  return <section className="kira-info-card kira-quote"><p>“{QUOTES[new Date().getDate() % QUOTES.length][fa ? 1 : 0]}”</p><span>♡</span></section>;
}
