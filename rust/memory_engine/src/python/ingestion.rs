use super::*;

#[pymethods]
impl PyMemoryEngine {

    fn ingest_model_facts(
        &self, py: Python<'_>, batch_id: &str, raw_json: &str, sources_json: &str, now: i64,
    ) -> PyResult<Option<String>> {
        let sources_value = parse_json(sources_json, "model fact sources")?;
        let rows = sources_value.as_array().ok_or_else(|| PyValueError::new_err("model fact sources must be an array"))?;
        let mut sources = Vec::with_capacity(rows.len().min(2_000));
        for row in rows.iter().take(2_000) {
            let object = row.as_object().ok_or_else(|| PyValueError::new_err("model fact source must be an object"))?;
            sources.push(ModelSource {
                source_id: object.get("source_id").map(|v| if let Some(s)=v.as_str(){s.to_owned()}else{v.to_string()}).unwrap_or_default(),
                speaker: object.get("speaker").and_then(Value::as_str).unwrap_or_default().to_owned(),
                text: object.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let batch_id = batch_id.to_owned();
        let raw_json = raw_json.to_owned();
        py.detach(move || ingest::ingest_model_facts(&store, &character, &batch_id, &raw_json, &sources, now)
            .map(|report| report.map(|item| json!({"accepted":item.accepted,"rejected":item.rejected}).to_string()))).map_err(map_error)
    }


    fn retrieve(&self, py: Python<'_>, query: &str, query_vector_json: Option<String>, model_tag: Option<String>, index_version: u32, limit: usize, now: i64) -> PyResult<String> {
        let vector = match query_vector_json {
            Some(raw) => Some(serde_json::from_str::<Vec<f32>>(&raw).map_err(|error| PyValueError::new_err(error.to_string()))?),
            None => None,
        };
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let query = query.to_owned();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let results = store.retrieve_hybrid(&character, &query, vector.as_deref(), model_tag.as_deref(), index_version, limit, now, 2_000, 20_000)?;
            let values = results.into_iter().map(|item| json!({
                "id": item.id, "text": item.text, "score": item.score,
                "pinned": item.pinned, "earlier_value": item.earlier_value
            })).collect();
            serde_json::to_string(&Value::Array(values)).map_err(MemoryError::from)
        }))
    }


    fn pending_vector_batch(&self, py: Python<'_>, limit: usize) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let batch = store.pending_vector_batch(&character, limit)?;
            serde_json::to_string(&batch.iter().map(|item| json!({"fact_id":item.fact_id,"text":item.text})).collect::<Vec<_>>())
                .map_err(MemoryError::from)
        }))
    }


    fn save_vector(&self, py: Python<'_>, fact_id: &str, model_tag: &str, index_version: u32, vector_json: &str, now: i64) -> PyResult<()> {
        let vector: Vec<f32> = serde_json::from_str(vector_json).map_err(|error| PyValueError::new_err(error.to_string()))?;
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let fact_id = FactId::parse(&character, fact_id.to_owned()).map_err(map_error)?;
        let model_tag = model_tag.to_owned();
        py.detach(move || store.save_vector(&character, &fact_id, &model_tag, index_version, &vector, now)).map_err(map_error)
    }


    fn backfill_history_batch(&self, py: Python<'_>, rows_json: &str, now: i64) -> PyResult<String> {
        let value = parse_json(rows_json, "backfill rows")?;
        let rows = value.as_array().ok_or_else(|| PyValueError::new_err("backfill rows must be an array"))?;
        if rows.len() > 500 { return Err(PyValueError::new_err("backfill batch exceeds 500 rows")); }
        let mut parsed = Vec::with_capacity(rows.len());
        for row in rows {
            let object = row.as_object().ok_or_else(|| PyValueError::new_err("backfill row must be an object"))?;
            let id_value = object.get("id").ok_or_else(|| PyValueError::new_err("backfill row has no id"))?;
            let id = if let Some(value) = id_value.as_str() { value.to_owned() } else { id_value.to_string() };
            let numeric_id = id.parse::<i64>().map_err(|_| PyValueError::new_err("chat message IDs must be numeric"))?;
            if numeric_id < 0 { return Err(PyValueError::new_err("chat message IDs must be non-negative")); }
            parsed.push((
                numeric_id, id,
                object.get("role").and_then(Value::as_str).unwrap_or_default().to_owned(),
                object.get("content").and_then(Value::as_str).unwrap_or_default().to_owned(),
                object.get("local_date").and_then(Value::as_str).unwrap_or("1970-01-01").to_owned(),
                object.get("local_hour").and_then(Value::as_u64).unwrap_or(0).min(23) as u8,
                object.get("assistant_style_ok").and_then(Value::as_bool).unwrap_or(false),
                object.get("timestamp").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0),
            ));
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || {
            let watermark = store.get_meta(&character, "history_watermark")?.unwrap_or_else(|| "0".to_owned()).parse::<i64>()
                .map_err(|_| MemoryError::CorruptDatabase("history watermark is not numeric".to_owned()))?;
            let mut processed = 0usize;
            let mut latest = watermark;
            for (numeric_id, id, role, content, local_date, local_hour, style_ok, message_time) in parsed {
                if numeric_id <= watermark { continue; }
                let flags = ObservationFlags { local_date, local_hour, assistant_style_ok: style_ok };
                ingest::observe_message(&store, &character, &id, &role, &content, message_time, &flags)?;
                processed += 1;
                latest = latest.max(numeric_id);
            }
            if latest > watermark { store.set_meta(&character, "history_watermark", &latest.to_string())?; }
            Ok(json!({"processed":processed,"watermark":latest}).to_string())
        }).map_err(map_error)
    }
}
