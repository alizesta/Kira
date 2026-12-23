import React from "react";

/**
 * A neutral product mark, not a character portrait or animated avatar.
 * Character artwork is intentionally absent from the standalone Kira UI.
 */
export function portraitFor() {
  return null;
}

export function AvatarSlot({ size = "medium" }) {
  return (
    <span
      className={`avatar-slot avatar-slot--${size} avatar-slot--product-mark`}
      role="img"
      aria-label="Kira"
    >
      <span aria-hidden="true">K</span>
    </span>
  );
}
