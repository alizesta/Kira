"""Broad PC access tiers (HNS-178). Descriptive: AccessManager still decides; this maps a tool to the owner-facing tier."""
from __future__ import annotations

import re

from .contracts.risk import SideEffect, classify

FREE, APPROVAL, EXCLUDED = "free", "approval", "excluded"
_EXCLUDED = re.compile(r"password|passwd|credential|keychain|vault|banking|bank_|card_number|cvv|otp|رمز|بانک", re.I)
_SEND_BUY = re.compile(r"send|email|mail|post_|purchase|buy|order|pay|checkout|ارسال|خرید|پرداخت", re.I)


def tier_of(tool) -> str:
    name = str(getattr(tool, "name", "") or "")
    if _EXCLUDED.search(name):
        return EXCLUDED                                  # passwords and banking are never automated
    effect = classify(tool)
    if effect in (SideEffect.DESTRUCTIVE, SideEffect.SECURITY) or _SEND_BUY.search(name):
        return APPROVAL
    return FREE if effect in (SideEffect.READ_ONLY, SideEffect.REVERSIBLE) else APPROVAL
