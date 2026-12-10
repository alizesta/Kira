import React, { useEffect, useId, useRef } from "react";

const FOCUSABLE_SELECTOR = [
  "a[href]",
  "area[href]",
  "button:not(:disabled)",
  "input:not(:disabled):not([type='hidden'])",
  "select:not(:disabled)",
  "textarea:not(:disabled)",
  "summary",
  "iframe",
  "audio[controls]",
  "video[controls]",
  "[contenteditable]:not([contenteditable='false'])",
  "[tabindex]:not([tabindex='-1'])"
].join(",");

function getFocusableElements(container) {
  if (!container) return [];
  return [...container.querySelectorAll(FOCUSABLE_SELECTOR)].filter(element => {
    if (!(element instanceof HTMLElement) || element.matches(":disabled")) return false;
    if (element.closest('[inert], [aria-hidden="true"]')) return false;
    const style = window.getComputedStyle(element);
    return style.display !== "none" && style.visibility !== "hidden" && element.getClientRects().length > 0;
  });
}

function useOverlayFocus(open, onClose, ref) {
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    if (!open) return undefined;

    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const previousOverflow = document.body.style.overflow;
    const node = ref.current;
    document.body.style.overflow = "hidden";
    node?.focus();

    const focusInside = edge => {
      const items = getFocusableElements(node);
      if (edge === "last") items[items.length - 1]?.focus();
      else items[0]?.focus();
      if (!items.length) node?.focus();
    };

    const onKeyDown = event => {
      if (event.key === "Escape" && !event.defaultPrevented) {
        event.preventDefault();
        closeRef.current?.();
        return;
      }
      if (event.key !== "Tab" || !node) return;

      const items = getFocusableElements(node);
      if (!items.length) {
        event.preventDefault();
        node.focus();
        return;
      }

      const active = document.activeElement;
      const activeIndex = items.indexOf(active);
      if (event.shiftKey && (activeIndex === 0 || activeIndex < 0)) {
        event.preventDefault();
        items[items.length - 1].focus();
      } else if (!event.shiftKey && (activeIndex === items.length - 1 || activeIndex < 0)) {
        event.preventDefault();
        items[0].focus();
      }
    };

    const onFocusIn = event => {
      if (node && !node.contains(event.target)) focusInside("first");
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onFocusIn);
      document.body.style.overflow = previousOverflow;
      if (previousFocus?.isConnected) previousFocus.focus();
    };
  }, [open, ref]);
}

export function Dialog({
  open, title, description, children, actions, onClose, dir = "ltr", className = "", closeLabel
}) {
  const panelRef = useRef(null);
  const titleId = useId();
  const descriptionId = useId();
  useOverlayFocus(open, onClose, panelRef);
  if (!open) return null;

  const resolvedCloseLabel = closeLabel || (dir === "rtl" ? "بستن پنجره" : "Close dialog");
  return <div className="kira-overlay" dir={dir} onMouseDown={event => {
    if (event.target === event.currentTarget) onClose?.();
  }}>
    <section ref={panelRef} className={"kira-dialog " + className} role="dialog" aria-modal="true"
      aria-labelledby={titleId} aria-describedby={description ? descriptionId : undefined} tabIndex={-1}>
      <header className="kira-dialog__header">
        <div>
          <h2 id={titleId}>{title}</h2>
          {description && <p id={descriptionId}>{description}</p>}
        </div>
        <button type="button" className="kira-dialog__close" onClick={onClose} aria-label={resolvedCloseLabel}>×</button>
      </header>
      <div className="kira-dialog__body">{children}</div>
      {actions && <footer className="kira-dialog__actions">{actions}</footer>}
    </section>
  </div>;
}

export function Sheet({
  open, title, children, actions, onClose, dir = "ltr", side = "end", closeLabel
}) {
  const panelRef = useRef(null);
  const titleId = useId();
  useOverlayFocus(open, onClose, panelRef);
  if (!open) return null;

  const resolvedCloseLabel = closeLabel || (dir === "rtl" ? "بستن پنل" : "Close panel");
  return <div className="kira-overlay kira-overlay--sheet" dir={dir} onMouseDown={event => {
    if (event.target === event.currentTarget) onClose?.();
  }}>
    <aside ref={panelRef} className={"kira-sheet kira-sheet--" + side} role="dialog" aria-modal="true"
      aria-labelledby={titleId} tabIndex={-1}>
      <header className="kira-sheet__header">
        <h2 id={titleId}>{title}</h2>
        <button type="button" className="kira-dialog__close" onClick={onClose} aria-label={resolvedCloseLabel}>×</button>
      </header>
      <div className="kira-sheet__body">{children}</div>
      {actions && <footer className="kira-dialog__actions">{actions}</footer>}
    </aside>
  </div>;
}
