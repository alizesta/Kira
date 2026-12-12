import type { SVGProps } from "react";

const paths = {
  chat: <><path d="M20 11.5a7.5 7.5 0 0 1-7.5 7.5H6l-3 2v-6.5A7.5 7.5 0 1 1 20 11.5Z" /><path d="M8 11h.01M12 11h.01M16 11h.01" /></>,
  memory: <><path d="M12 3v18M5 7h14M5 17h14" /><circle cx="12" cy="12" r="8" /></>,
  voice: <><rect x="9" y="2" width="6" height="13" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v4m-4 0h8" /></>,
  settings: <><circle cx="12" cy="12" r="3" /><path d="m19.4 15 .1.1 1.4 1.1-1.4 2.4-1.7-.7a8 8 0 0 1-1.7 1l-.3 1.8h-2.8l-.3-1.8a8 8 0 0 1-1.7-1l-1.7.7-1.4-2.4 1.4-1.1a7 7 0 0 1 0-2l-1.4-1.1 1.4-2.4 1.7.7a8 8 0 0 1 1.7-1l.3-1.8h2.8l.3 1.8a8 8 0 0 1 1.7 1l1.7-.7 1.4 2.4-1.4 1.1a7 7 0 0 1 0 2Z" /></>,
  spark: <><path d="m12 2 1.8 7.2L21 12l-7.2 1.8L12 21l-1.8-7.2L3 12l7.2-2.8L12 2Z" /></>,
  send: <><path d="m22 2-7 20-4-9-9-4Z" /><path d="M22 2 11 13" /></>
} as const;

export type NeonIconName = keyof typeof paths;
export function NeonIcon({ name, size = 22, ...props }: SVGProps<SVGSVGElement> & { name: NeonIconName; size?: number }) {
  return <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false" {...props}>{paths[name]}</svg>;
}


/** Neon line icons (24x24). The glow itself comes from CSS (.kira-icon), so every icon follows currentColor. */
const P = {
  home: "M3 11 12 3l9 8v10h-6v-6H9v6H3z",
  chat: "M21 12a9 9 0 0 1-13 8l-5 1 1-5A9 9 0 1 1 21 12z",
  voice: "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M9 21h6",
  memories: "M12 20S3 15 3 8.5A4.5 4.5 0 0 1 12 6a4.5 4.5 0 0 1 9 2.5C21 15 12 20 12 20z",
  heart: "M12 20S3 15 3 8.5A4.5 4.5 0 0 1 12 6a4.5 4.5 0 0 1 9 2.5C21 15 12 20 12 20z",
  projects: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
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
  cat: "M4 8.8V3.6l4.7 3.2c1-.3 2.2-.5 3.3-.5s2.300.2 3.300.5L20 3.6v5.2c.7 1.2 1 2.500 1 3.900 0 4.200-4 7.300-9 7.300s-9-3.100-9-7.300c0-1.400.4-2.700 1-3.900zM8 11.700q1-1 2 0M14 11.700q1-1 2 0M11 14h2l-1 1.100zM12 15.100v1.100M12 16.200q-1.300 1.100-2.600.3M12 16.200q1.300 1.100 2.600.3M2.500 14.500l3.500.7M2.800 17.300l3.400-1M21.500 14.500l-3.500.7M21.200 17.300l-3.400-1",
  bull: "M3 4.500c.2 3.600 2.200 6 5.500 7M21 4.500c-.2 3.600-2.200 6-5.500 7M8.500 8.500c2.200-.8 4.800-.8 7 0l-.7 6.200c-.2 1.500-.8 2.700-1.700 3.600v.7a1.800 1.800 0 0 1-3.600 0v-.7c-.9-.9-1.500-2.100-1.700-3.600zM8.500 9.500 5.500 10.300M15.500 9.500l3 .8M9.500 10.500l1.500.5M14.500 10.500 13 11M10 12.800h.01M14 12.800h.01M11 17.500h.01M13 17.500h.01M10.800 20.800q1.200 1.400 2.400 0",
  snake: "M12 2.500c-3.700 0-6 2.800-6 6 0 2.300 1.300 3.800 2.600 5.300 1 1.200 1.400 2.200 1.400 3.700V21M12 2.500c3.700 0 6 2.800 6 6 0 2.300-1.300 3.800-2.600 5.300-1 1.200-1.400 2.200-1.400 3.700V21M9.700 7.500v2M14.300 7.500v2M11.300 5h.01M12.700 5h.01M9 12c1.500 1.500 4.500 1.500 6 0M12 14.200v2.200M12 16.400l-1.100 1.100M12 16.400l1.100 1.100",
  close: "M6 6l12 12M18 6L6 18"
};

/** Character emblems shown next to the "Online" label (cat / bull / medical snake). */
export const EMBLEM = { kira: "cat", ren: "bull", mika: "snake" };

export const Icon = ({ name, size }: { name: string; size?: number }) => <svg className={"kira-icon kira-icon--" + name} viewBox="0 0 24 24"
  width={size} height={size} aria-hidden="true" focusable="false"><path d={P[name as keyof typeof P] || P.sparkle} /></svg>;
