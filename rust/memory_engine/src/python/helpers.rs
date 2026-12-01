use super::*;

pub(super) fn map_error(error: MemoryError) -> PyErr {
    if matches!(
        &error,
        MemoryError::InvalidCharacterId(_)
            | MemoryError::InvalidFactId
            | MemoryError::InvalidInput(_)
    ) {
        PyValueError::new_err(error.to_string())
    } else {
        MemoryEngineError::new_err(error.to_string())
    }
}

pub(super) fn parse_json(value: &str, label: &str) -> PyResult<Value> {
    serde_json::from_str(value).map_err(|error| PyValueError::new_err(format!("{label}: {error}")))
}

#[pyfunction]
pub(super) fn normalize_text(value: &str) -> String {
    crate::text::normalize(value)
}

#[pyfunction]
pub(super) fn query_from_context(context_json: &str) -> PyResult<String> {
    let value = parse_json(context_json, "query context")?;
    let rows = value
        .as_array()
        .ok_or_else(|| PyValueError::new_err("query context must be an array"))?;
    let users: Vec<String> = rows
        .iter()
        .filter_map(|row| {
            let object = row.as_object()?;
            if object.get("role").and_then(Value::as_str) != Some("user") {
                return None;
            }
            object
                .get("content")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let current = users.last().map(String::as_str).unwrap_or_default();
    let previous = if users.len() > 1 {
        users[users.len() - 2].as_str()
    } else {
        ""
    };
    Ok(prompt::query_from_context(previous, current))
}
