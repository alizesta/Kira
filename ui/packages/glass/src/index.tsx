import { useEffect, useId, useRef, type ButtonHTMLAttributes, type CSSProperties, type HTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";
import { Glass } from "glisse";
import type { GlassTier } from "@kira/tokens";
import "./glass.css";

type SurfaceProps = HTMLAttributes<HTMLDivElement> & { tier?: GlassTier; interactive?: boolean; children: ReactNode };

export function GlassPanel({ tier = "frost", interactive = false, className = "", children, ...props }: SurfaceProps) {
  const lensStyle = {
    "--lg-glass-bend": tier === "dispersion" ? 0.58 : 0.45,
    "--lg-glass-dispersion": tier === "dispersion" ? 0.4 : 0.08,
    "--lg-blur": "0px",
    "--lg-rim-shine": 0.16
  } as unknown as CSSProperties;
  const optical = tier === "refraction" || tier === "dispersion";
  return <div {...props} className={["kira-glass", interactive ? "kira-glass--interactive" : "", className].filter(Boolean).join(" ")} data-glass-tier={tier}>
    {optical && <Glass className="kira-glass__lens" style={lensStyle} aria-hidden="true" />}
    <div className="kira-glass__content">{children}</div>
  </div>;
}

export function GlassCard(props: SurfaceProps) {
  return <GlassPanel {...props} className={["kira-glass-card", props.className].filter(Boolean).join(" ")} />;
}

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { tone?: "accent" | "neutral" | "quiet" };
export function GlassButton({ tone = "neutral", className = "", type = "button", ...props }: ButtonProps) {
  return <button type={type} className={["kira-glass-button", `kira-glass-button--${tone}`, className].filter(Boolean).join(" ")} {...props} />;
}

export function GlassField({ className = "", ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return <input className={["kira-glass-field", className].filter(Boolean).join(" ")} {...props} />;
}

export interface GlassTabItem { id: string; label: string; disabled?: boolean }
export function GlassTabs({ items, value, onChange, label, panelId, idPrefix }: { items: GlassTabItem[]; value: string; onChange: (id: string) => void; label: string; panelId?: string; idPrefix?: string }) {
  const generatedPrefix = useId();
  const tabPrefix = idPrefix ?? generatedPrefix;
  return <div className="kira-glass-tabs" role="tablist" aria-label={label} aria-orientation="horizontal">
    {items.map(item => <button key={item.id} id={`${tabPrefix}-tab-${item.id}`} data-tab-id={item.id}
      type="button" role="tab" aria-selected={value === item.id} aria-controls={panelId}
      tabIndex={value === item.id ? 0 : -1} disabled={item.disabled}
      onClick={() => onChange(item.id)} onKeyDown={event => {
        if (!["ArrowRight", "ArrowLeft", "Home", "End"].includes(event.key)) return;
        const tabs = Array.from(event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="tab"]:not(:disabled)') ?? []);
        if (!tabs.length) return;
        const current = tabs.indexOf(event.currentTarget);
        const rtl = event.currentTarget.closest("[dir]")?.getAttribute("dir") === "rtl";
        const forward = (event.key === "ArrowRight") !== rtl;
        const next = event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : (current + (forward ? 1 : -1) + tabs.length) % tabs.length;
        event.preventDefault();
        tabs[next]?.focus();
        const id = tabs[next]?.dataset.tabId;
        if (id) onChange(id);
      }}>{item.label}</button>)}
  </div>;
}

export function GlassSwitch({ checked, onChange, label, disabled = false }: { checked: boolean; onChange: (checked: boolean) => void; label: string; disabled?: boolean }) {
  return <label className="kira-glass-switch"><span>{label}</span><input type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={event => onChange(event.target.checked)} /><span className="kira-glass-switch__track" aria-hidden="true" /></label>;
}

export function GlassSlider({ value, min = 0, max = 100, step = 1, onChange, label, disabled = false }: { value: number; min?: number; max?: number; step?: number; onChange: (value: number) => void; label: string; disabled?: boolean }) {
  return <label className="kira-glass-slider"><span>{label}</span><input type="range" min={min} max={max} step={step} value={value} disabled={disabled} onChange={event => onChange(Number(event.target.value))} /></label>;
}

export function GlassSelect({ value, options, onChange, label, disabled = false, dir }: { value: string; options: Array<{ value: string; label: string; disabled?: boolean }>; onChange: (value: string) => void; label: string; disabled?: boolean; dir?: "ltr" | "rtl" | "auto" }) {
  return <label className="kira-glass-select"><span>{label}</span><select dir={dir} value={value} disabled={disabled} onChange={event => onChange(event.target.value)}>{options.map(option => <option key={option.value} value={option.value} disabled={option.disabled}>{option.label}</option>)}</select></label>;
}

export function GlassSegmented({ value, options, onChange, label, disabled = false }: { value: string; options: Array<{ value: string; label: string }>; onChange: (value: string) => void; label: string; disabled?: boolean }) {
  return <div className="kira-glass-segmented" role="group" aria-label={label} aria-disabled={disabled}>{options.map(option => <button type="button" key={option.value} disabled={disabled} aria-pressed={value === option.value} onClick={() => onChange(option.value)}>{option.label}</button>)}</div>;
}

function GlassModal({ open, title, onClose, closeLabel = "Close", children, variant }: { open: boolean; title: string; onClose: () => void; closeLabel?: string; children: ReactNode; variant: "dialog" | "sheet" }) {
  const panelRef = useRef<HTMLElement | null>(null);
  const closeRef = useRef(onClose);
  const titleId = useId();
  closeRef.current = onClose;

  useEffect(() => {
    if (!open) return;
    const panel = panelRef.current;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const focusable = () => {
      const candidates = Array.from(panel?.querySelectorAll<HTMLElement>(
        'a[href], area[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, iframe, [contenteditable="true"], [tabindex]:not([tabindex="-1"])'
      ) ?? []);
      return candidates.filter(element =>
        element.getClientRects().length > 0 &&
        !element.closest('[inert], [aria-hidden="true"]')
      );
    };
    const items = focusable();
    const initialTarget = items.find(element => element.hasAttribute("autofocus")) ?? items[0] ?? panel;
    initialTarget?.focus();

    const onFocusIn = (event: FocusEvent) => {
      if (!panel || panel.contains(event.target as Node)) return;
      const currentItems = focusable();
      (currentItems[0] ?? panel).focus();
    };

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) {
        event.preventDefault();
        closeRef.current();
        return;
      }
      if (event.key !== "Tab") return;
      const items = focusable();
      if (!items.length) {
        event.preventDefault();
        panel?.focus();
        return;
      }
      const firstItem = items[0];
      const lastItem = items[items.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && (active === firstItem || !panel?.contains(active))) {
        event.preventDefault();
        lastItem.focus();
      } else if (!event.shiftKey && (active === lastItem || !panel?.contains(active))) {
        event.preventDefault();
        firstItem.focus();
      }
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onFocusIn);
      if (previous?.isConnected) previous.focus();
    };
  }, [open]);

  if (!open) return null;
  const className = variant === "dialog" ? "kira-glass-dialog" : "kira-glass-sheet";
  const overlayClass = variant === "dialog" ? "kira-glass-overlay" : "kira-glass-overlay kira-glass-overlay--sheet";
  return <div className={overlayClass} onMouseDown={event => { if (event.target === event.currentTarget) closeRef.current(); }}>
    <section ref={panelRef} tabIndex={-1} className={`kira-glass ${className}`} role="dialog" aria-modal="true" aria-labelledby={titleId}>
      <header><h2 id={titleId}>{title}</h2><button type="button" className="kira-glass-button kira-glass-button--quiet" onClick={() => closeRef.current()} aria-label={closeLabel}>×</button></header>
      {children}
    </section>
  </div>;
}

export function GlassDialog(props: { open: boolean; title: string; onClose: () => void; closeLabel?: string; children: ReactNode }) {
  return <GlassModal {...props} variant="dialog" />;
}

export function GlassSheet(props: { open: boolean; title: string; onClose: () => void; closeLabel?: string; children: ReactNode }) {
  return <GlassModal {...props} variant="sheet" />;
}

export function GlassMenu({ label, children }: { label: string; children: ReactNode }) {
  return <details className="kira-glass-menu"><summary>{label}</summary><div className="kira-glass-menu__content">{children}</div></details>;
}

export function GlassProgress({ value, max = 100, label }: { value: number; max?: number; label: string }) {
  const safeMax = Number.isFinite(max) && max > 0 ? max : 100;
  const safeValue = Number.isFinite(value) ? Math.min(safeMax, Math.max(0, value)) : 0;
  return <div className="kira-glass-progress" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={safeMax} aria-valuenow={safeValue} aria-valuetext={`${Math.round((safeValue / safeMax) * 100)}%`}>
    <span className="kira-glass-progress__track"><span style={{ inlineSize: `${(safeValue / safeMax) * 100}%` }} /></span>
    <span className="kira-glass-progress__value">{Math.round((safeValue / safeMax) * 100)}%</span>
  </div>;
}
