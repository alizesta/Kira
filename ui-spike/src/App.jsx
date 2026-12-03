import React, { lazy, Suspense, useEffect, useRef, useState } from "react";
import { AvatarSlot } from "./components/AvatarSlot.jsx";
import { PAGE_REGISTRY, resolvePage } from "./navigation/pageRegistry.js";
import { Button, Switch } from "glisse";
import { GlassSurface } from "./glass/GlassSurface.jsx";
const PreviewPage = lazy(() => import("./pages/PreviewPage.jsx"));

const answer = "سلام! این نمونه برای بررسی کیفیت شیشه، خوانایی فارسی، اسکرول و پاسخ جریانی ساخته شده است. هنوز به سرویس‌های اصلی کیرا متصل نیست.";
const words = {
 fa: { title:"کیرا", subtitle:"همراه هوشمند تو", chat:"گفت‌وگو", memories:"حافظه", voice:"صدا", settings:"تنظیمات", welcome:"خوش برگشتی", prompt:"امروز از کجا شروع کنیم؟", mood:"حال‌وهوا", focus:"تمرکز", composer:"پیامت را برای کیرا بنویس...", send:"ارسال", stream:"نمایش پاسخ جریانی", language:"زبان", quality:"کیفیت شیشه", flat:"تخت", frost:"مات", refract:"شکست نور", glow:"نور نئون", ready:"آماده‌به‌کار", note:"نمونه مستقل؛ بدون اتصال به Core" },
 en: { title:"Kira", subtitle:"Your intelligent companion", chat:"Chat", memories:"Memories", voice:"Voice", settings:"Settings", welcome:"Welcome back", prompt:"Where shall we begin?", mood:"Mood", focus:"Focus", composer:"Write a message to Kira...", send:"Send", stream:"Stream sample reply", language:"Language", quality:"Glass quality", flat:"Flat", frost:"Frost", refract:"Refraction", glow:"Neon glow", ready:"Ready", note:"Standalone prototype; no Core connection" }
};
function Glyph({ children }) { return <span className="glyph" aria-hidden="true">{children}</span>; }

export default function App() {
 const [lang,setLang]=useState("fa"), [tier,setTier]=useState("refract"), [glow,setGlow]=useState(true);
 const [input,setInput]=useState(""), [reply,setReply]=useState(""), [streaming,setStreaming]=useState(false), [elapsed,setElapsed]=useState(0), [bridgeStats,setBridgeStats]=useState(""), [bridgeReady,setBridgeReady]=useState(false), [activePage,setActivePage]=useState("chat");
 const timer=useRef(null), t=words[lang], rtl=lang==="fa";
 useEffect(()=>{const ready=()=>{setBridgeReady(Boolean(window.kiraBridge));window.kiraShell?.notifyPageLifecycle(activePage,true);};window.addEventListener("kira-qt-bridge-ready",ready);ready();return()=>{window.removeEventListener("kira-qt-bridge-ready",ready);clearInterval(timer.current);};},[]);
 useEffect(()=>{const nativeNavigate=e=>{const pageId=e.detail?.pageId;if(resolvePage(pageId))setActivePage(pageId);};window.addEventListener("kira-shell-navigate",nativeNavigate);window.dispatchEvent(new CustomEvent("kira-page-activated",{detail:{pageId:activePage}}));window.kiraShell?.notifyPageLifecycle(activePage,true);return()=>{window.removeEventListener("kira-shell-navigate",nativeNavigate);window.dispatchEvent(new CustomEvent("kira-page-deactivated",{detail:{pageId:activePage}}));window.kiraShell?.notifyPageLifecycle(activePage,false);if(activePage==="chat"){clearInterval(timer.current);setStreaming(false);}};},[activePage]);
 const navigate=pageId=>{if(!resolvePage(pageId))return;setActivePage(pageId);window.kiraShell?.navigate(pageId);};
 const stream=()=>{ clearInterval(timer.current); setReply(""); setElapsed(0); setStreaming(true); let n=0; const start=performance.now(); timer.current=setInterval(()=>{ n=Math.min(answer.length,n+3); setReply(answer.slice(0,n)); setElapsed(performance.now()-start); if(n===answer.length){clearInterval(timer.current);setStreaming(false);} },60); };
 const send=()=>{if(input.trim()){clearInterval(timer.current);setStreaming(false);setReply(input.trim());setInput("");}};
 const benchmarkBridge=async()=>{const bridge=window.kiraBridge;if(!bridge?.dispatch)return;const samples=[];for(let i=0;i<500;i++){const start=performance.now();await new Promise(resolve=>bridge.dispatch(JSON.stringify({protocol_version:1,request_id:`bridge-bench-${i}`,command:"__benchmark__",payload:{}}),()=>{samples.push(performance.now()-start);resolve();}));}samples.sort((x,y)=>x-y);const median=(samples[249]+samples[250])/2;const p95=samples[Math.ceil(samples.length*.95)-1];setBridgeStats(`median ${median.toFixed(2)} ms · P95 ${p95.toFixed(2)} ms · n=500`);};
 return <main className={"app "+(glow?"glow":"")} dir={rtl?"rtl":"ltr"} data-tier={tier}>
  <div className="backdrop" {...(tier === "refract" ? { "data-glisse-backdrop": "" } : {})}><i className="orb a"/><i className="orb b"/><i className="grid"/></div>
  <header className="top"><div className="brand"><b className="logo">✧</b><div><strong>{t.title}</strong><small>{t.subtitle}</small></div></div><div className="top-actions"><span className="live"/>{t.ready}<Button size="sm" onClick={()=>setLang(rtl?"en":"fa")}>{t.language}: {rtl?"FA":"EN"}</Button></div></header>
  <div className="layout">
   <GlassSurface className="nav"><button className={activePage==="chat"?"selected":""} aria-current={activePage==="chat"?"page":undefined} onClick={()=>navigate("chat")}>◉<small>{PAGE_REGISTRY.chat.label[lang]}</small><i>Preview</i></button><button className={activePage==="memories"?"selected":""} aria-current={activePage==="memories"?"page":undefined} onClick={()=>navigate("memories")}>◇<small>{PAGE_REGISTRY.memories.label[lang]}</small><i>Preview</i></button><button className={activePage==="voice"?"selected":""} aria-current={activePage==="voice"?"page":undefined} onClick={()=>navigate("voice")}>♫<small>{PAGE_REGISTRY.voice.label[lang]}</small><i>Preview</i></button><button className={activePage==="settings"?"selected":""} aria-current={activePage==="settings"?"page":undefined} onClick={()=>navigate("settings")}>⚙<small>{PAGE_REGISTRY.settings.label[lang]}</small><i>Preview</i></button><AvatarSlot size="small"/></GlassSurface>
   {activePage==="chat" ? <section className="center">
    <div className="welcome"><div><small>✦ {t.ready}</small><h1>{t.welcome}</h1><p>{t.prompt}</p></div><span className="spark">✧</span></div>
    <div className="stats"><GlassSurface className="stat"><small>{t.mood}</small><b>آرام و مشتاق</b><em>+12%</em></GlassSurface><GlassSurface className="stat"><small>{t.focus}</small><b>78%</b><em>Stable</em></GlassSurface><GlassSurface className="stat"><small>Runtime</small><b>Local</b><em>Spike</em></GlassSurface></div>
    <GlassSurface className="chat"><div className="chat-head"><div><small>{t.chat}</small><h2>{t.welcome}</h2></div><span className="status">● {t.ready}</span></div>
     <div className="messages"><div className="message"><b className="avatar">K</b><div><small>Kira</small><p>سلام! {t.prompt}</p></div></div>{reply&&<div className="message"><b className="avatar">K</b><div><small>Kira</small><p>{reply}{streaming?" ▍":""}</p></div></div>}</div>
     <form className="composer" onSubmit={e=>{e.preventDefault();send();}}><input value={input} onChange={e=>setInput(e.target.value)} placeholder={t.composer} disabled/><Button type="submit" variant="filled" aria-label={t.send} disabled>➤</Button></form>
     <div className="tools"><Button size="sm" onClick={stream} disabled>{t.stream}</Button><small>{t.note}</small></div>
    </GlassSurface>
   </section> : <Suspense fallback={<div className="preview-page">Loading…</div>}><PreviewPage page={PAGE_REGISTRY[activePage]} lang={lang}/></Suspense>}
   <aside className="side">
    <GlassSurface className="profile"><AvatarSlot size="large"/><h2>Kira</h2><small>AI Companion</small><p className="status">● {t.ready}</p></GlassSurface>
    <GlassSurface className="controls"><h3>Spike controls</h3><label htmlFor="tier">{t.quality}</label><select id="tier" value={tier} onChange={e=>setTier(e.target.value)}><option value="flat">{t.flat}</option><option value="frost">{t.frost}</option><option value="refract">{t.refract}</option></select><div className="switch"><span>{t.glow}</span><Switch checked={glow} onCheckedChange={setGlow}/></div></GlassSurface>
    <GlassSurface className="telemetry"><h3>Spike telemetry</h3><p><span>Reply elapsed</span><b>{elapsed?Math.round(elapsed)+" ms":"—"}</b></p><p><span>Stream</span><b>{streaming?"active":"idle"}</b></p><p><span>Tier</span><b>{tier}</b></p><Button size="sm" onClick={benchmarkBridge} disabled={!bridgeReady}>QWebChannel ×500</Button><small className="bridge-stats">{bridgeStats || "Qt bridge probe available in Qt host"}</small></GlassSurface>
   </aside>
  </div>
  <footer><span>Kira UI platform spike</span><span>React · Vite · Glisse · Offline bundle</span></footer>
 </main>;
}
