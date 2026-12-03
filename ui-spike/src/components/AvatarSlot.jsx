import React from "react";
const PORTRAITS = ["kira", "ren", "mika"];
export function portraitFor(label = "Kira") {
  const id = String(label).trim().toLowerCase();
  return "./avatars/" + (PORTRAITS.includes(id) ? id : "kira") + ".jpg";
}
/** Static portrait slot; animated/live avatar work remains outside this task. */
export function AvatarSlot({size="medium",label="Kira"}){return <span className={`avatar-slot avatar-slot--${size}`}><img src={portraitFor(label)} alt={label} loading="eager"/></span>;}
