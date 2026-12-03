export type CharacterId = "kira" | "ren" | "mika";
export type GlassTier = "flat" | "frost" | "refraction" | "dispersion";

export interface CharacterPalette {
  accent: string;
  accentStrong: string;
  accentSoft: string;
  secondary: string;
  glow: string;
}

export const characterPalettes: Record<CharacterId, CharacterPalette> = {
  kira: {
    accent: "oklch(76% 0.19 292)",
    accentStrong: "oklch(68% 0.22 292)",
    accentSoft: "oklch(84% 0.12 292)",
    secondary: "oklch(82% 0.13 205)",
    glow: "oklch(72% 0.2 292 / 0.34)"
  },
  ren: {
    accent: "oklch(73% 0.16 25)",
    accentStrong: "oklch(64% 0.19 25)",
    accentSoft: "oklch(83% 0.1 25)",
    secondary: "oklch(78% 0.14 55)",
    glow: "oklch(70% 0.18 25 / 0.32)"
  },
  mika: {
    accent: "oklch(78% 0.16 350)",
    accentStrong: "oklch(69% 0.2 350)",
    accentSoft: "oklch(86% 0.1 350)",
    secondary: "oklch(82% 0.13 205)",
    glow: "oklch(75% 0.18 350 / 0.32)"
  }
};

export const designTokens = {
  color: {
    canvas: "oklch(13% 0.025 285)",
    surface: "oklch(20% 0.035 285 / 0.76)",
    surfaceRaised: "oklch(24% 0.04 285 / 0.88)",
    text: "oklch(96% 0.012 285)",
    textMuted: "oklch(75% 0.025 285)",
    border: "oklch(82% 0.06 285 / 0.18)",
    success: "oklch(78% 0.14 155)",
    warning: "oklch(82% 0.15 85)",
    danger: "oklch(70% 0.19 25)"
  },
  radius: { sm: "0.625rem", md: "1rem", lg: "1.5rem", pill: "999px" },
  space: { 1: "0.25rem", 2: "0.5rem", 3: "0.75rem", 4: "1rem", 6: "1.5rem", 8: "2rem" },
  motion: { fast: "120ms", normal: "200ms", slow: "320ms", ease: "cubic-bezier(.2,.8,.2,1)" },
  typography: {
    body: '"Vazirmatn", "Segoe UI", Tahoma, sans-serif',
    mono: '"Cascadia Code", "Consolas", monospace'
  }
} as const;

export function paletteStyle(character: CharacterId): Record<string, string> {
  const palette = characterPalettes[character];
  return {
    "--kira-accent": palette.accent,
    "--kira-accent-strong": palette.accentStrong,
    "--kira-accent-soft": palette.accentSoft,
    "--kira-secondary": palette.secondary,
    "--kira-glow": palette.glow
  };
}
