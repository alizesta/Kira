import React from "react";

export function AvatarSlot({ size = "medium" }) {
  return (
    <span
      className={`avatar-slot avatar-slot--${size} avatar-slot--product-mark`}
      role="img"
      aria-label="Kira"
      style={{ display: "grid", placeItems: "center", borderRadius: "50%", fontWeight: 700, letterSpacing: "0.04em" }}
    >
      <span aria-hidden="true">K</span>
    </span>
  );
}
