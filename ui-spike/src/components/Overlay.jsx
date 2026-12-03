import React, { useEffect, useId, useRef } from "react";

function useOverlayFocus(open, onClose, ref) {
  useEffect(() => {
    if (!open) return undefined;
    const previousFocus = document.activeElement;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const node = ref.current;
    node?.focus();

    const onKeyDown = event => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose?.();
        return;
      }
      if (event.key !== "Tab" || !node) return;
      const focusable = [...node.querySelectorAll(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])'
      )];
      if (!focusable.length) {
        event.preventDefault();
        node.focus();
        return;
      }
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.body.style.overflow = previousOverflow;
      if (previousFocus && typeof previousFocus.focus === "function") previousFocus.focus();
    };
  }, [open, onClose, ref]);
}

export function Dialog({ open, title, description, children, actions, onClose, dir = "ltr", className = "" }) {
  const panelRef = useRef(null);
  const titleId = useId();
  const descriptionId = useId();
  useOverlayFocus(open, onClose, panelRef);
  if (!open) return null;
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
        <button type="button" className="kira-dialog__close" onClick={onClose} aria-label="Close dialog">×</button>
      </header>
      <div className="kira-dialog__body">{children}</div>
      {actions && <footer className="kira-dialog__actions">{actions}</footer>}
    </section>
  </div>;
}

export function Sheet({ open, title, children, actions, onClose, dir = "ltr", side = "end" }) {
  const panelRef = useRef(null);
  const titleId = useId();
  useOverlayFocus(open, onClose, panelRef);
  if (!open) return null;
  return <div className="kira-overlay kira-overlay--sheet" dir={dir} onMouseDown={event => {
    if (event.target === event.currentTarget) onClose?.();
  }}>
    <aside ref={panelRef} className={"kira-sheet kira-sheet--" + side} role="dialog" aria-modal="true"
      aria-labelledby={titleId} tabIndex={-1}>
      <header className="kira-sheet__header">
        <h2 id={titleId}>{title}</h2>
        <button type="button" className="kira-dialog__close" onClick={onClose} aria-label="Close panel">×</button>
      </header>
      <div className="kira-sheet__body">{children}</div>
      {actions && <footer className="kira-dialog__actions">{actions}</footer>}
    </aside>
  </div>;
}
