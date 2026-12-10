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
    surfaceOpaque: "oklch(22% 0.035 285)",
    contrastAccentBg: "var(--kira-accent-strong)",
    contrastAccentText: "var(--kira-text)",
    focus: "var(--kira-secondary)",
    text: "oklch(96% 0.012 285)",
    textMuted: "oklch(75% 0.025 285)",
    border: "oklch(82% 0.06 285 / 0.18)",
    success: "oklch(78% 0.14 155)",
    warning: "oklch(82% 0.15 85)",
    danger: "oklch(70% 0.19 25)"
  },
  radius: { sm: "0.625rem", md: "1rem", lg: "1.5rem", pill: "999px" },
  space: { 1: "0.25rem", 2: "0.5rem", 3: "0.75rem", 4: "1rem", 5: "1.25rem", 6: "1.5rem", 7: "1.75rem", 8: "2rem", 10: "2.5rem", 12: "3rem" },
  motion: { fast: "120ms", normal: "200ms", slow: "320ms", ease: "cubic-bezier(.2,.8,.2,1)" },
  typography: {
    body: '"Vazirmatn", "Segoe UI", Tahoma, sans-serif',
    mono: '"Cascadia Code", "Consolas", monospace',
    size: { xs: "0.75rem", sm: "0.875rem", md: "1rem", lg: "1.125rem", xl: "1.25rem", display: "1.75rem" },
    lineHeight: { body: 1.55, compact: 1.35, heading: 1.2 },
    weight: { normal: 400, medium: 500, semibold: 600, bold: 700 }
  },
  elevation: { sm: "0 4px 14px oklch(0% 0 0 / 18%)", md: "0 12px 32px oklch(0% 0 0 / 24%)", lg: "0 18px 48px oklch(0% 0 0 / 28%)" }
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
