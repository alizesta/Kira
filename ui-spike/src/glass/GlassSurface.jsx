import React from "react";
import { Glass } from "glisse";

/** Spike-only adapter. Production @kira/glass will own the final area budget and tier policy. */
export function GlassSurface({ className = "", children, ...props }) {
  return <Glass className={("glass-surface " + className).trim()} {...props}>{children}</Glass>;
}
