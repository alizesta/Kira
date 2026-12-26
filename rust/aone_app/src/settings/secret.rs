//! Secret material normalization contract before credentials enter the vault.
#[allow(unused_imports)]
use super::*;

/// Validate and normalize a credential exactly once before it enters the vault.
pub(super) fn normalize_secret(value: &[u8]) -> Result<&[u8], SettingsError> {
    let text = std::str::from_utf8(value).map_err(|_| SettingsError::InvalidValue {
        key: "secret".into(),
        reason: "encoding",
    })?;
    let trimmed = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let without_bom = trimmed.strip_prefix('\u{feff}').unwrap_or(trimmed);
    let normalized = without_bom.trim_matches(|character: char| character.is_ascii_whitespace());
    if normalized.chars().any(char::is_control) {
        return Err(SettingsError::InvalidValue {
            key: "secret".into(),
            reason: "control_character",
        });
    }
    if normalized.len() > MAX_SECRET_LEN {
        return Err(SettingsError::SecretTooLong);
    }
    Ok(normalized.as_bytes())
}
