// Chat screenshots are listed by name only; activating the name shows the picture.
const SELECTOR = ".kira-message-attachments";

export function installScreenshotViewer(doc = document) {
  let viewer = null;
  const close = () => { viewer?.remove(); viewer = null; };
  const open = row => {
    const image = row?.querySelector("img.kira-message-screenshot");
    if (!image) return false;
    close();
    viewer = doc.createElement("div");
    viewer.className = "kira-shot-viewer";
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
    for (const image of doc.querySelectorAll(`${SELECTOR}:not([tabindex]) img.kira-message-screenshot`)) {
      const row = image.closest(SELECTOR);
      row.tabIndex = 0;
      row.setAttribute("role", "button");
    }
  };
  new MutationObserver(prepare).observe(doc.body, { childList: true, subtree: true });
  doc.addEventListener("click", event => { open(event.target.closest?.(SELECTOR)); });
  doc.addEventListener("keydown", event => {
    if (event.key === "Escape") close();
    else if ((event.key === "Enter" || event.key === " ") && event.target.matches?.(SELECTOR) && open(event.target)) event.preventDefault();
  });
}
