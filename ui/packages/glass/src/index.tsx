import type { ButtonHTMLAttributes, HTMLAttributes, InputHTMLAttributes, ReactNode } from "react";
import "./glass.css";

type Tier = "flat" | "frost" | "refraction" | "dispersion";
type SurfaceProps = HTMLAttributes<HTMLDivElement> & { tier?: Tier; interactive?: boolean; children: ReactNode };

export function GlassPanel({ tier = "frost", interactive = false, className = "", children, ...props }: SurfaceProps) {
  return <div className={["kira-glass", interactive ? "kira-glass--interactive" : "", className].filter(Boolean).join(" ")} data-glass-tier={tier} {...props}>{children}</div>;
}

export function GlassCard(props: SurfaceProps) {
  return <GlassPanel {...props} className={["kira-glass-card", props.className].filter(Boolean).join(" ")} />;
}

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { tone?: "accent" | "neutral" | "quiet" };
export function GlassButton({ tone = "neutral", className = "", ...props }: ButtonProps) {
  return <button className={["kira-glass-button", `kira-glass-button--${tone}`, className].filter(Boolean).join(" ")} {...props} />;
}

export function GlassField({ className = "", ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return <input className={["kira-glass-field", className].filter(Boolean).join(" ")} {...props} />;
}

export interface GlassTabItem { id: string; label: string; disabled?: boolean }
export function GlassTabs({ items, value, onChange, label }: { items: GlassTabItem[]; value: string; onChange: (id: string) => void; label: string }) {
  return <div className="kira-glass-tabs" role="tablist" aria-label={label}>
    {items.map(item => <button key={item.id} type="button" role="tab" aria-selected={value === item.id} disabled={item.disabled} onClick={() => onChange(item.id)}>{item.label}</button>)}
  </div>;
}

export function GlassSwitch({ checked, onChange, label, disabled = false }: { checked: boolean; onChange: (checked: boolean) => void; label: string; disabled?: boolean }) {
  return <label className="kira-glass-switch"><span>{label}</span><input type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={event => onChange(event.target.checked)} /><span className="kira-glass-switch__track" aria-hidden="true" /></label>;
}

export function GlassSlider({ value, min = 0, max = 100, step = 1, onChange, label, disabled = false }: { value: number; min?: number; max?: number; step?: number; onChange: (value: number) => void; label: string; disabled?: boolean }) {
  return <label className="kira-glass-slider"><span>{label}</span><input type="range" min={min} max={max} step={step} value={value} disabled={disabled} onChange={event => onChange(Number(event.target.value))} /></label>;
}

export function GlassSelect({ value, options, onChange, label, disabled = false }: { value: string; options: Array<{ value: string; label: string }>; onChange: (value: string) => void; label: string; disabled?: boolean }) {
  return <label className="kira-glass-select"><span>{label}</span><select value={value} disabled={disabled} onChange={event => onChange(event.target.value)}>{options.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}</select></label>;
}

export function GlassSegmented({ value, options, onChange, label }: { value: string; options: Array<{ value: string; label: string }>; onChange: (value: string) => void; label: string }) {
  return <div className="kira-glass-segmented" role="group" aria-label={label}>{options.map(option => <button type="button" key={option.value} aria-pressed={value === option.value} onClick={() => onChange(option.value)}>{option.label}</button>)}</div>;
}

export function GlassDialog({ open, title, onClose, children }: { open: boolean; title: string; onClose: () => void; children: ReactNode }) {
  if (!open) return null;
  return <div className="kira-glass-overlay" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}><section className="kira-glass kira-glass-dialog" role="dialog" aria-modal="true" aria-label={title}><header><h2>{title}</h2><button type="button" className="kira-glass-button kira-glass-button--quiet" onClick={onClose} aria-label="Close">×</button></header>{children}</section></div>;
}

export function GlassSheet({ open, title, onClose, children }: { open: boolean; title: string; onClose: () => void; children: ReactNode }) {
  if (!open) return null;
  return <div className="kira-glass-overlay kira-glass-overlay--sheet" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}><section className="kira-glass kira-glass-sheet" role="dialog" aria-modal="true" aria-label={title}><header><h2>{title}</h2><button type="button" className="kira-glass-button kira-glass-button--quiet" onClick={onClose} aria-label="Close">×</button></header>{children}</section></div>;
}

export function GlassMenu({ label, children }: { label: string; children: ReactNode }) {
  return <details className="kira-glass-menu"><summary>{label}</summary><div className="kira-glass-menu__content">{children}</div></details>;
}
