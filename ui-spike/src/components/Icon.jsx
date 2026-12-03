import React from "react";
const P = {
  home: "M3 11 12 3l9 8v10h-6v-6H9v6H3z", chat: "M21 12a9 9 0 0 1-13 8l-5 1 1-5A9 9 0 1 1 21 12z",
  voice: "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3",
  memories: "M12 20S3 15 3 8.5A4.5 4.5 0 0 1 12 6a4.5 4.5 0 0 1 9 2.500C21 15 12 20 12 20z",
  gallery: "M4 4h16v16H4zM4 17l5-5 4 4 3-3 4 4M15 8h.01", journal: "M12 6C9 4 6 4 3 5v14c3-1 6-1 9 1 3-2 6-2 9-1V5c-3-1-6-1-9 1zv14",
  settings: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2",
  person: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM5 21a7 7 0 0 1 14 0", search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l5 5",
  filter: "M3 6h18M3 12h18M3 18h18M8 4v4M16 10v4M10 16v4", eye: "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  smile: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 14q4 4 8 0M9 9h.01M15 9h.01", send: "M21 3 3 10l7 3 3 7zM10 13l5-5",
};
export const Icon = ({ name }) => <svg className="kira-icon" viewBox="0 0 24 24" aria-hidden="true"><path d={P[name]} /></svg>;
