export type CharacterId = "kira" | "ren" | "mika";
export type GlassTier = "flat" | "frost" | "refraction" | "dispersion";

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

