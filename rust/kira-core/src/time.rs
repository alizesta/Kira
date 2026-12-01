use crate::CoreError;

/// Validate a Unix timestamp represented as seconds since the epoch.
pub fn validate_unix_timestamp(value: i64) -> Result<i64, CoreError> {
    if value < 0 {
        return Err(CoreError::InvalidTimestamp(
            "timestamp must be non-negative",
        ));
    }
    Ok(value)
}

/// Validate a floating-point timestamp represented as seconds since the epoch.
pub fn validate_finite_timestamp(value: f64) -> Result<f64, CoreError> {
    if !value.is_finite() || value < 0.0 {
        return Err(CoreError::InvalidTimestamp(
            "timestamp must be finite and non-negative",
        ));
    }
    Ok(value)
}
