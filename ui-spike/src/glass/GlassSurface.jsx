import React from "react";
import { Glass } from "glisse";
export function GlassSurface({ className = "", children, ...props }) {
  return <Glass className={("glass-surface " + className).trim()} {...props}>{children}</Glass>;
}
