import React from "react";

export function AOneMark({ size = "medium" }) {
  return (
    <span
      className={`aone-mark aone-mark--${size} aone-mark--product-mark`}
      role="img"
      aria-label="AOne"
      style={{ display: "grid", placeItems: "center", borderRadius: "50%", fontWeight: 700, letterSpacing: "0.04em" }}
    >
      <span aria-hidden="true">A</span>
    </span>
  );
}
