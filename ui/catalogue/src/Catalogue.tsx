import { useState, type CSSProperties } from "react";
import {
  GlassButton, GlassCard, GlassDialog, GlassField, GlassMenu, GlassPanel, GlassProgress,
  GlassSegmented, GlassSelect, GlassSheet, GlassSlider, GlassSwitch, GlassTabs
} from "@kira/glass";
import { useI18n, type FontScale } from "@kira/i18n";
import { NeonIcon } from "@kira/neon-icons";
import { paletteStyle, type CharacterId, type GlassTier } from "@kira/tokens";

const tiers: GlassTier[] = ["flat", "frost", "refraction", "dispersion"];
const chars: CharacterId[] = ["kira", "ren", "mika"];

export function Catalogue() {
  const { locale, setLocale, direction, highContrast, setHighContrast, reduceTransparency, setReduceTransparency, reduceMotion, setReduceMotion, fontScale, setFontScale } = useI18n();
  const fa = locale === "fa";
  const [character, setCharacter] = useState<CharacterId>("kira");
  const [tier, setTier] = useState<GlassTier>("frost");
  const [tab, setTab] = useState("panels");
  const [enabled, setEnabled] = useState(true);
  const [level, setLevel] = useState(68);
  const [mode, setMode] = useState("balanced");
  const [selection, setSelection] = useState("violet");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [sheetOpen, setSheetOpen] = useState(false);
  const [progress, setProgress] = useState(64);
  const tabPanelId = "kira-catalogue-tab-panel";
  const tabIdPrefix = "kira-catalogue-tabs";

  return <main className="catalogue" data-kira-character={character} style={paletteStyle(character) as CSSProperties} dir={direction}>
    <header className="catalogue__header">
      <div><span className="eyebrow">KIRA · UI FOUNDATION</span><h1>{fa ? "کتابخانه اجزای کیرا" : "Kira component catalogue"}</h1><p>{fa ? "مرجع دیداری توکن‌ها، شیشه و اجزای پایه" : "Visual reference for tokens, glass and primitives"}</p></div>
      <div className="catalogue__actions"><GlassButton onClick={() => setLocale(fa ? "en" : "fa")}>{fa ? "English" : "فارسی"}</GlassButton></div>
    </header>

    <section className="catalogue__toolbar" aria-label={fa ? "تنظیمات پیش‌نمایش" : "Preview settings"}>
      <label>{fa ? "شخصیت" : "Character"}<select value={character} onChange={event => setCharacter(event.target.value as CharacterId)}>{chars.map(id => <option key={id} value={id}>{id}</option>)}</select></label>
      <label>{fa ? "رده شیشه" : "Glass tier"}<select value={tier} onChange={event => setTier(event.target.value as GlassTier)}>{tiers.map(value => <option key={value}>{value}</option>)}</select></label>
      <span className="catalogue__tier-note">{tier === "refraction" || tier === "dispersion" ? (fa ? "اپتیک Glisse؛ نیازمند تأیید روی میزبان نهایی" : "Glisse optics; pending final host validation") : ""}</span>
      <fieldset className="catalogue__a11y" aria-label={fa ? "تنظیمات دسترس‌پذیری" : "Accessibility preferences"}>
        <legend>{fa ? "دسترس‌پذیری" : "Accessibility"}</legend>
        <GlassSwitch checked={highContrast} onChange={setHighContrast} label={fa ? "کنتراست بالا" : "High contrast"} />
        <GlassSwitch checked={reduceTransparency} onChange={setReduceTransparency} label={fa ? "کاهش شفافیت" : "Reduce transparency"} />
        <GlassSwitch checked={reduceMotion} onChange={setReduceMotion} label={fa ? "کاهش حرکت" : "Reduce motion"} />
        <GlassSelect label={fa ? "اندازه متن" : "Text size"} value={String(fontScale)} onChange={value => setFontScale(Number(value) as FontScale)} options={[
          {value:"100",label:"100%"},{value:"110",label:"110%"},{value:"125",label:"125%"},{value:"150",label:"150%"}
        ]} />
      </fieldset>
    </section>

    <GlassTabs idPrefix={tabIdPrefix} panelId={tabPanelId} label={fa ? "گروه اجزا" : "Component groups"} items={[
      {id:"panels",label:fa ? "پنل‌ها" : "Surfaces"},
      {id:"controls",label:fa ? "کنترل‌ها" : "Controls"},
      {id:"overlays",label:fa ? "لایه‌ها" : "Overlays"},
      {id:"icons",label:fa ? "آیکون‌ها" : "Icons"}
    ]} value={tab} onChange={setTab} />

    <section id={tabPanelId} className="catalogue__grid" role="tabpanel" tabIndex={0} aria-labelledby={`${tabIdPrefix}-tab-${tab}`}>
      {tab === "panels" && <>
        <GlassPanel tier={tier} className="sample"><h2>GlassPanel</h2><p>{fa ? "سطح پایه با چهار رده کیفیت" : "Base surface with four quality tiers"}</p></GlassPanel>
        <GlassCard tier={tier} className="sample"><h2>GlassCard</h2><p>Matte glass · Neon rim</p></GlassCard>
        <GlassPanel tier="flat" className="sample"><h2>Flat fallback</h2><p>{fa ? "حالت دسترس‌پذیر و کم‌هزینه" : "Accessible, low-cost fallback"}</p></GlassPanel>
        <GlassPanel tier={tier} interactive className="sample"><h2>Interactive surface</h2><p>{fa ? "تعامل با hover و press" : "Hover and press feedback"}</p></GlassPanel>
      </>}

      {tab === "controls" && <GlassPanel tier={tier} className="sample sample--wide">
        <h2>{fa ? "کنترل‌های فرم" : "Form controls"}</h2>
        <div className="sample-stack">
          <div className="control-row"><GlassButton tone="accent">{fa ? "تأیید" : "Confirm"}</GlassButton><GlassButton>{fa ? "ثانویه" : "Secondary"}</GlassButton><GlassButton tone="quiet">{fa ? "بی‌تأکید" : "Quiet"}</GlassButton><GlassButton disabled>{fa ? "غیرفعال" : "Disabled"}</GlassButton></div>
          <GlassField aria-label={fa ? "ورودی نمونه" : "Sample input"} placeholder={fa ? "یک مقدار وارد کن..." : "Enter a value..."} />
          <GlassSwitch checked={enabled} onChange={setEnabled} label={fa ? "فعال‌سازی قابلیت" : "Enable feature"} />
          <GlassSlider value={level} min={0} max={100} onChange={setLevel} label={fa ? `شدت: ${level}` : `Intensity: ${level}`} />
          <GlassSelect label={fa ? "پالت" : "Palette"} value={selection} onChange={setSelection} options={[{value:"violet",label:"Violet"},{value:"cyan",label:"Cyan"},{value:"rose",label:"Rose"}]} />
          <div><GlassSegmented label={fa ? "حالت" : "Mode"} value={mode} onChange={setMode} options={[{value:"balanced",label:fa ? "متعادل" : "Balanced"},{value:"focus",label:fa ? "تمرکز" : "Focus"},{value:"quiet",label:fa ? "آرام" : "Quiet"}]} /></div>
          <GlassProgress value={progress} label={fa ? "پیشرفت نمونه" : "Sample progress"} />
          <GlassSlider value={progress} min={0} max={100} onChange={setProgress} label={fa ? "پیشرفت" : "Progress"} />
        </div>
      </GlassPanel>}

      {tab === "overlays" && <GlassPanel tier={tier} className="sample">
        <h2>{fa ? "لایه‌های تعاملی" : "Overlays"}</h2>
        <div className="sample-stack">
          <GlassButton tone="accent" onClick={() => setDialogOpen(true)}>{fa ? "باز کردن Dialog" : "Open dialog"}</GlassButton>
          <GlassButton onClick={() => setSheetOpen(true)}>{fa ? "باز کردن Sheet" : "Open sheet"}</GlassButton>
          <GlassMenu label={fa ? "منوی نمونه" : "Sample menu"}><button type="button" onClick={() => setProgress(25)}>{fa ? "پیشرفت ۲۵٪" : "Set progress 25%"}</button><button type="button" onClick={() => setProgress(100)}>{fa ? "پیشرفت ۱۰۰٪" : "Set progress 100%"}</button></GlassMenu>
        </div>
      </GlassPanel>}

      {tab === "icons" && <GlassPanel tier={tier} className="sample"><h2>NeonIcon</h2><div className="icon-row">{(["chat","memory","voice","settings","spark","send"] as const).map(name => <span key={name}><NeonIcon name={name} size={30} />{name}</span>)}</div></GlassPanel>}
    </section>

    <GlassDialog open={dialogOpen} title={fa ? "نمونه پنجره" : "Dialog preview"} closeLabel={fa ? "بستن پنجره" : "Close dialog"} onClose={() => setDialogOpen(false)}>
      <p>{fa ? "فوکوس داخل پنجره نگه داشته می‌شود. Escape یا کلیک بیرون آن را می‌بندد." : "Focus is trapped inside. Escape or clicking outside closes this dialog."}</p>
      <GlassButton tone="accent" onClick={() => setDialogOpen(false)}>{fa ? "بستن" : "Close"}</GlassButton>
    </GlassDialog>
    <GlassSheet open={sheetOpen} title={fa ? "نمونه برگه" : "Sheet preview"} closeLabel={fa ? "بستن برگه" : "Close sheet"} onClose={() => setSheetOpen(false)}>
      <p>{fa ? "برگه واکنش‌گرا با پشتیبانی از صفحه‌کلید." : "Responsive sheet with keyboard support."}</p>
      <GlassButton onClick={() => setSheetOpen(false)}>{fa ? "بستن" : "Close"}</GlassButton>
    </GlassSheet>
  </main>;
}
