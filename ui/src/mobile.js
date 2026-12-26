// Adds the "chats" tab that opens the conversation list as a drawer on phone-width screens.
export function installMobileShell() {
  const root = document.documentElement;
  const close = () => root.classList.remove("aone-drawer");
  const scrim = document.createElement("button");
  scrim.type = "button";
  scrim.className = "aone-mobile-scrim";
  scrim.setAttribute("aria-label", "بستن");
  scrim.addEventListener("click", close);
  document.body.append(scrim);

  const ensureTab = () => {
    for (const button of document.querySelectorAll(".aone-settings > .aone-glass-tabs button")) {
      const name = button.textContent?.trim();
      if (name === "Shortcuts" || name === "کلیدهای میانبر") button.setAttribute("data-mobile-hidden", "");
    }
    const nav = document.querySelector(".aone-side");
    if (!nav || nav.querySelector(".aone-mobile-chats")) return;
    const tab = document.createElement("button");
    tab.type = "button";
    tab.className = "aone-mobile-chats";
    const label = document.createElement("small");
    label.textContent = root.lang === "en" ? "Chats" : "گفتگوها";
    tab.append("☰", label);
    tab.addEventListener("click", () => root.classList.toggle("aone-drawer"));
    nav.append(tab);
  };
  new MutationObserver(ensureTab).observe(document.body, { childList: true, subtree: true });
  ensureTab();

  // Picking or creating a conversation closes the drawer.
  document.addEventListener("click", event => {
    const target = /** @type {Element | null} */ (event.target);
    if (target?.closest(".aone-conversation-select, .aone-rail-heading button")) close();
  });
}
