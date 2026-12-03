import React from "react";
/** Static portrait slot; animated/live avatar work remains outside this task. */
export function AvatarSlot({size="medium",label="Kira"}){return <span className={`avatar-slot avatar-slot--${size}`}><img src="./avatars/kira.svg" alt={label} loading="eager"/></span>;}
