import React from "react";

export function KiraMark({ size = "medium" }) {
  return (
    <span
      className={`kira-mark kira-mark--${size} kira-mark--product-mark`}
      role="img"
      aria-label="AOne"
      style={{ display: "grid", placeItems: "center", borderRadius: "50%", fontWeight: 700, letterSpacing: "0.04em" }}
    >
      <span aria-hidden="true">A</span>
    </span>
  );
}
