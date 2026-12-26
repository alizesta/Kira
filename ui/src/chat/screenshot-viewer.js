// Chat screenshots are listed by name only; activating the name shows the picture.
const SELECTOR = ".aone-message-attachments";

export function installScreenshotViewer(doc = document) {
  let viewer = null;
  const close = () => { viewer?.remove(); viewer = null; };
  const open = row => {
    const image = row?.querySelector("img.aone-message-screenshot");
    if (!image) return false;
    close();
    viewer = doc.createElement("div");
    viewer.className = "aone-shot-viewer";
    viewer.setAttribute("role", "dialog");
    viewer.setAttribute("aria-label", image.alt);
    const full = doc.createElement("img");
    full.src = image.src;
    full.alt = image.alt;
    viewer.append(full);
    viewer.addEventListener("click", close);
    doc.body.append(viewer);
    return true;
  };
  // Make the name reachable by keyboard as rows are mounted.
  const prepare = () => {
    for (const image of doc.querySelectorAll(`${SELECTOR}:not([tabindex]) img.aone-message-screenshot`)) {
      const row = image.closest(SELECTOR);
      if (!(row instanceof HTMLElement)) continue;
      row.tabIndex = 0;
      row.setAttribute("role", "button");
    }
  };
  new MutationObserver(prepare).observe(doc.body, { childList: true, subtree: true });
  doc.addEventListener("click", event => {
    const target = event.target instanceof Element ? event.target : null;
    open(target?.closest(SELECTOR));
  });
  doc.addEventListener("keydown", event => {
    const target = event.target instanceof Element ? event.target : null;
    if (event.key === "Escape") close();
    else if ((event.key === "Enter" || event.key === " ") && target?.matches(SELECTOR) && open(target)) event.preventDefault();
  });
}
