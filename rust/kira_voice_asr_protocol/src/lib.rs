//! Shared JSON-lines contract between Kira and its isolated Shenava ASR host.
use serde::{Deserialize, Serialize};

pub const SHENAVA_SAMPLE_RATE: u32 = 16_000;
pub const SHENAVA_FEATURE_DIM: i32 = 80;
pub const MAX_UTTERANCE_SECONDS: usize = 25;
pub const MAX_UTTERANCE_SAMPLES: usize = SHENAVA_SAMPLE_RATE as usize * MAX_UTTERANCE_SECONDS;
pub const MAX_PROTOCOL_LINE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsrHostErrorCode {
    RuntimeMissing,
    RuntimeIncompatible,
    ModelMissing,
    ValidationFailed,
    InitializationFailed,
    InferenceFailed,
    InferenceTimeout,
    Cancelled,
    ProtocolError,
}

impl AsrHostErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RuntimeMissing => "runtime_missing",
            Self::RuntimeIncompatible => "runtime_incompatible",
            Self::ModelMissing => "model_missing",
            Self::ValidationFailed => "validation_failed",
            Self::InitializationFailed => "initialization_failed",
            Self::InferenceFailed => "inference_failed",
            Self::InferenceTimeout => "inference_timeout",
            Self::Cancelled => "cancelled",
            Self::ProtocolError => "protocol_error",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AsrHostCommand {
    Transcribe {
        job_id: u64,
        turn_epoch: u64,
        sample_rate: u32,
        samples: Vec<f32>,
    },
    Shutdown,
}

#[derive(Debug, Serialize)]
pub struct AsrHostResponse {
    pub kind: &'static str,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_epoch: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inference_ms: Option<f64>,
}

impl AsrHostResponse {
    pub fn ready(load_ms: f64) -> Self {
        Self {
            kind: "ready", ok: true, job_id: None, turn_epoch: None, text: None,
            error_code: None, error: None, inference_ms: Some(load_ms),
        }
    }

    pub fn startup_failure(code: AsrHostErrorCode, message: impl Into<String>) -> Self {
        Self {
            kind: "ready", ok: false, job_id: None, turn_epoch: None, text: None,
            error_code: Some(code.as_str()), error: Some(message.into()), inference_ms: None,
        }
    }

    pub fn failure(
        job_id: Option<u64>,
        turn_epoch: Option<u64>,
        code: AsrHostErrorCode,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind: "result", ok: false, job_id, turn_epoch, text: None,
            error_code: Some(code.as_str()), error: Some(message.into()), inference_ms: None,
        }
    }

    pub fn success(job_id: u64, turn_epoch: u64, text: String, elapsed_ms: f64) -> Self {
        Self {
            kind: "result", ok: true, job_id: Some(job_id), turn_epoch: Some(turn_epoch),
            text: Some(text), error_code: None, error: None, inference_ms: Some(elapsed_ms),
        }
    }
}

pub fn validate_audio(sample_rate: u32, samples: &[f32]) -> Result<(), AsrHostErrorCode> {
    if sample_rate != SHENAVA_SAMPLE_RATE || samples.is_empty()
        || samples.len() > MAX_UTTERANCE_SAMPLES
        || samples.iter().any(|sample| !sample.is_finite())
    {
        return Err(AsrHostErrorCode::ValidationFailed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_protocol_accepts_the_python_supervisor_request_shape() {
        let request = r#"{"op":"transcribe","job_id":7,"turn_epoch":2,"sample_rate":16000,"samples":[0.0,0.2]}"#;
        assert!(matches!(
            serde_json::from_str::<AsrHostCommand>(request),
            Ok(AsrHostCommand::Transcribe {
                job_id: 7, turn_epoch: 2, sample_rate: SHENAVA_SAMPLE_RATE, ..
            })
        ));
        assert!(matches!(
            serde_json::from_str::<AsrHostCommand>(r#"{"op":"shutdown"}"#),
            Ok(AsrHostCommand::Shutdown)
        ));
    }

    #[test]
    fn response_shape_matches_python_ready_and_final_result_handshake() {
        let ready = serde_json::to_value(AsrHostResponse::ready(12.5)).expect("ready JSON");
        assert_eq!(ready["kind"], "ready");
        assert_eq!(ready["ok"], true);
        let result = serde_json::to_value(AsrHostResponse::success(7, 2, "سلام".to_owned(), 4.5))
            .expect("result JSON");
        assert_eq!(result["kind"], "result");
        assert_eq!(result["job_id"], 7);
        assert_eq!(result["turn_epoch"], 2);
        assert_eq!(result["text"], "سلام");
    }

    #[test]
    fn rejects_audio_outside_the_vad_contract() {
        assert!(validate_audio(SHENAVA_SAMPLE_RATE, &[0.0]).is_ok());
        assert_eq!(validate_audio(8_000, &[0.0]), Err(AsrHostErrorCode::ValidationFailed));
        assert_eq!(validate_audio(SHENAVA_SAMPLE_RATE, &[]), Err(AsrHostErrorCode::ValidationFailed));
        assert_eq!(
            validate_audio(SHENAVA_SAMPLE_RATE, &vec![0.0; MAX_UTTERANCE_SAMPLES + 1]),
            Err(AsrHostErrorCode::ValidationFailed)
        );
        assert_eq!(validate_audio(SHENAVA_SAMPLE_RATE, &[f32::NAN]), Err(AsrHostErrorCode::ValidationFailed));
    }

    #[test]
    fn utterance_bound_is_exactly_twenty_five_seconds_at_sixteen_kilohertz() {
        assert_eq!(MAX_UTTERANCE_SAMPLES, 400_000);
    }
}
