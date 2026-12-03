import { useState, type CSSProperties } from "react";
import { GlassButton, GlassCard, GlassField, GlassPanel, GlassTabs } from "@kira/glass";
import { useI18n } from "@kira/i18n";
import { NeonIcon } from "@kira/neon-icons";
import { paletteStyle, type CharacterId, type GlassTier } from "@kira/tokens";

const tiers: GlassTier[] = ["flat", "frost", "refraction", "dispersion"];
const chars: CharacterId[] = ["kira", "ren", "mika"];

export function Catalogue() {
  const { locale, setLocale, direction } = useI18n();
  const [character, setCharacter] = useState<CharacterId>("kira");
  const [tier, setTier] = useState<GlassTier>("frost");
  const [tab, setTab] = useState("panels");
  return <main className="catalogue" data-kira-character={character} style={paletteStyle(character) as CSSProperties} dir={direction}>
    <header className="catalogue__header">
      <div><span className="eyebrow">KIRA · UI FOUNDATION</span><h1>{locale === "fa" ? "کتابخانه اجزای کیرا" : "Kira component catalogue"}</h1><p>{locale === "fa" ? "مرجع دیداری توکن‌ها، شیشه و اجزای پایه" : "Visual reference for tokens, glass and primitives"}</p></div>
      <div className="catalogue__actions"><GlassButton onClick={() => setLocale(locale === "fa" ? "en" : "fa")}>{locale === "fa" ? "English" : "فارسی"}</GlassButton></div>
    </header>
    <section className="catalogue__toolbar">
      <label>{locale === "fa" ? "شخصیت" : "Character"}<select value={character} onChange={event => setCharacter(event.target.value as CharacterId)}>{chars.map(id => <option key={id} value={id}>{id}</option>)}</select></label>
      <label>{locale === "fa" ? "رده شیشه" : "Glass tier"}<select value={tier} onChange={event => setTier(event.target.value as GlassTier)}>{tiers.map(value => <option key={value}>{value}</option>)}</select></label>
    </section>
    <GlassTabs label="Component groups" items={[{id:"panels",label:locale === "fa" ? "پنل‌ها" : "Panels"},{id:"controls",label:locale === "fa" ? "کنترل‌ها" : "Controls"},{id:"icons",label:locale === "fa" ? "آیکون‌ها" : "Icons"}]} value={tab} onChange={setTab} />
    <section className="catalogue__grid">
      {tab === "panels" && <><GlassPanel tier={tier} className="sample"><h2>GlassPanel</h2><p>{locale === "fa" ? "سطح پایه با چهار رده کیفیت" : "Base surface with four quality tiers"}</p></GlassPanel><GlassCard tier={tier} className="sample"><h2>GlassCard</h2><p>Matte glass · Neon rim</p></GlassCard></>}
      {tab === "controls" && <GlassPanel tier={tier} className="sample"><h2>Controls</h2><div className="control-row"><GlassButton tone="accent">{locale === "fa" ? "تأیید" : "Confirm"}</GlassButton><GlassButton>{locale === "fa" ? "ثانویه" : "Secondary"}</GlassButton></div><GlassField placeholder={locale === "fa" ? "یک مقدار وارد کن..." : "Enter a value..."} /></GlassPanel>}
      {tab === "icons" && <GlassPanel tier={tier} className="sample"><h2>NeonIcon</h2><div className="icon-row">{(["chat","memory","voice","settings","spark","send"] as const).map(name => <span key={name}><NeonIcon name={name} size={30} />{name}</span>)}</div></GlassPanel>}
    </section>
  </main>;
}
