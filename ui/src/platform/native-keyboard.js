export function isEditableKeyboardTarget(target) {
  return Boolean(target && (
    target.isContentEditable || /^(INPUT|SELECT|TEXTAREA)$/.test(String(target.tagName || ""))
  ));
}
