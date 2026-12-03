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
