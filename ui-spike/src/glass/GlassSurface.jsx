import React, { useEffect, useState } from "react";
import { Glass } from "glisse";

/** Spike-only adapter. Refraction is enabled only for the selected owner measurement tier. */
export function GlassSurface({ className = "", children, ...props }) {
  const [tier, setTier] = useState(() => document.documentElement.dataset.kiraGlassTier || "refraction");

  useEffect(() => {
    const updateTier = event => {
      const next = event.detail?.tier;
      if (next === "flat" || next === "frost" || next === "refraction") setTier(next);
    };
    window.addEventListener("kira-glass-tier-change", updateTier);
    return () => window.removeEventListener("kira-glass-tier-change", updateTier);
  }, []);

  const classes = ("glass-surface " + className).trim();
  if (tier === "refraction") {
    return <Glass className={classes} data-glass-tier={tier} {...props}>{children}</Glass>;
  }
  return <div className={classes} data-glass-tier={tier} {...props}>{children}</div>;
}
