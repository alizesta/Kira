// Adds the "chats" tab that opens the conversation list as a drawer on phone-width screens.
export function installMobileShell() {
  const root = document.documentElement;
  const close = () => root.classList.remove("kira-drawer");
  const scrim = document.createElement("button");
  scrim.type = "button";
  scrim.className = "kira-mobile-scrim";
  scrim.setAttribute("aria-label", "بستن");
  scrim.addEventListener("click", close);
  document.body.append(scrim);

  const ensureTab = () => {
    for (const button of document.querySelectorAll(".kira-settings > .kira-glass-tabs button")) {
      const name = button.textContent?.trim();
      if (name === "Shortcuts" || name === "کلیدهای میانبر") button.setAttribute("data-mobile-hidden", "");
    }
    const nav = document.querySelector(".kira-side");
    if (!nav || nav.querySelector(".kira-mobile-chats")) return;
    const tab = document.createElement("button");
    tab.type = "button";
    tab.className = "kira-mobile-chats";
    const label = document.createElement("small");
    label.textContent = root.lang === "en" ? "Chats" : "گفتگوها";
    tab.append("☰", label);
    tab.addEventListener("click", () => root.classList.toggle("kira-drawer"));
    nav.append(tab);
  };
  new MutationObserver(ensureTab).observe(document.body, { childList: true, subtree: true });
  ensureTab();

  // Picking or creating a conversation closes the drawer.
  document.addEventListener("click", event => {
    const target = /** @type {Element | null} */ (event.target);
    if (target?.closest(".kira-conversation-select, .kira-rail-heading button")) close();
  });
}
