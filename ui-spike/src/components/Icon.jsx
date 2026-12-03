import React from "react";

/** Neon line icons (24x24). The glow itself comes from CSS (.kira-icon), so every icon follows currentColor. */
const P = {
  home: "M3 11 12 3l9 8v10h-6v-6H9v6H3z",
  chat: "M21 12a9 9 0 0 1-13 8l-5 1 1-5A9 9 0 1 1 21 12z",
  voice: "M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a2 2 0 0 1-2 2A15 15 0 0 1 3 6a2 2 0 0 1 2-2z",
  memories: "M12 20S3 15 3 8.5A4.5 4.5 0 0 1 12 6a4.5 4.5 0 0 1 9 2.5C21 15 12 20 12 20z",
  heart: "M12 20S3 15 3 8.5A4.5 4.5 0 0 1 12 6a4.5 4.5 0 0 1 9 2.5C21 15 12 20 12 20z",
  gallery: "M4 4h16v16H4zM4 17l5-5 4 4 3-3 4 4M15 8h.01",
  aiwu: "M12 6C9 4 6 4 3 5v14c3-1 6-1 9 1 3-2 6-2 9-1V5c-3-1-6-1-9 1zM12 6v14",
  settings: "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
  person: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM5 21a7 7 0 0 1 14 0",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l5 5",
  filter: "M4 7h10M18 7h2M4 17h2M10 17h10M16 4v6M8 14v6",
  eye: "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  smile: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 14q4 4 8 0M9 9h.01M15 9h.01",
  send: "M21 3 3 10l7 3 3 7zM10 13l5-5",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  speaker: "M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11",
  edit: "M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4",
  refresh: "M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7",
  wave: "M3 12h.01M7 8v8M11 4v16M15 7v10M19 10v4",
  gift: "M4 11h16v9H4zM3 7h18v4H3zM12 7v13M12 7C12 4 9 3 8 4.5S9 7 12 7zM12 7c0-3 3-4 4-2.5S15 7 12 7z",
  plus: "M12 5v14M5 12h14",
  stop: "M7 7h10v10H7z",
  dots: "M5 12h.01M12 12h.01M19 12h.01",
  clip: "M21 11l-8.5 8.5a5 5 0 0 1-7-7L14 4a3.5 3.5 0 0 1 5 5l-8.5 8.5a2 2 0 0 1-3-3L15 7",
  sparkle: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8zM19 16l.7 2 2 .7-2 .7-.7 2-.7-2-2-.7 2-.7z",
  star: "M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1L3.2 9.5l6.1-.9z",
  cat: "M4 4l4 3h8l4-3v10a8 8 0 0 1-16 0zM9 12h.01M15 12h.01M10 16q2 1.5 4 0",
  bull: "M3 4c0 4 2 6 4.5 7M21 4c0 4-2 6-4.5 7M7.5 11h9l1.5 5.5a3 3 0 0 1-3 3.5H9a3 3 0 0 1-3-3.5zM9.5 15h.01M14.5 15h.01M10 18h4",
  snake: "M12 2.5c3.5 0 6 3 6 6.5 0 3-2 5-4 6.5V21M12 2.5C8.5 2.5 6 5.5 6 9c0 3 2 5 4 6.5V21M9.5 9h.01M14.5 9h.01",
  close: "M6 6l12 12M18 6L6 18"
};

/** Character emblems shown next to the "Online" label (legacy: star / bull / cobra). */
export const EMBLEM = { kira: "star", ren: "bull", mika: "snake" };

export const Icon = ({ name, size }) => <svg className={"kira-icon kira-icon--" + name} viewBox="0 0 24 24"
  width={size} height={size} aria-hidden="true" focusable="false"><path d={P[name] || P.sparkle} /></svg>;
