//! Versioned, bounded protocol between the Kira runtime and its isolated ASR process.
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
pub const SHENAVA_SAMPLE_RATE: u32 = 16_000;
pub const SHENAVA_FEATURE_DIM: i32 = 80;
pub const MAX_UTTERANCE_SECONDS: usize = 25;
pub const MAX_UTTERANCE_SAMPLES: usize = SHENAVA_SAMPLE_RATE as usize * MAX_UTTERANCE_SECONDS;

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

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AsrHostCommand {
    Transcribe {
        protocol_version: u32,
        request_id: u64,
        turn_epoch: u64,
        sample_rate: u32,
        samples: Vec<f32>,
    },
    Shutdown {
        protocol_version: u32,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AsrHostMessage {
    Ready {
        protocol_version: u32,
        engine: String,
        sample_rate: u32,
        feature_dim: i32,
        supports_partial: bool,
    },
    StartupError {
        protocol_version: u32,
        code: AsrHostErrorCode,
        message: String,
    },
    Transcript {
        protocol_version: u32,
        request_id: u64,
        turn_epoch: u64,
        text: String,
    },
    Error {
        protocol_version: u32,
        request_id: u64,
        turn_epoch: u64,
        code: AsrHostErrorCode,
        message: String,
    },
    Shutdown {
        protocol_version: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_protocol_round_trips_typed_transcription_commands() {
        let request = AsrHostCommand::Transcribe {
            protocol_version: PROTOCOL_VERSION,
            request_id: 7,
            turn_epoch: 42,
            sample_rate: SHENAVA_SAMPLE_RATE,
            samples: vec![0.0, 0.25, -0.25],
        };
        let encoded = serde_json::to_string(&request).expect("serialize request");
        let decoded: AsrHostCommand = serde_json::from_str(&encoded).expect("deserialize request");
        match decoded {
            AsrHostCommand::Transcribe { request_id, turn_epoch, sample_rate, samples, .. } => {
                assert_eq!(request_id, 7);
                assert_eq!(turn_epoch, 42);
                assert_eq!(sample_rate, SHENAVA_SAMPLE_RATE);
                assert_eq!(samples, [0.0, 0.25, -0.25]);
            }
            _ => panic!("unexpected protocol command"),
        }
    }

    #[test]
    fn protocol_error_codes_keep_python_compatible_names() {
        assert_eq!(AsrHostErrorCode::RuntimeMissing.as_str(), "runtime_missing");
        assert_eq!(AsrHostErrorCode::RuntimeIncompatible.as_str(), "runtime_incompatible");
        assert_eq!(AsrHostErrorCode::ModelMissing.as_str(), "model_missing");
        assert_eq!(AsrHostErrorCode::InitializationFailed.as_str(), "initialization_failed");
        assert_eq!(AsrHostErrorCode::InferenceFailed.as_str(), "inference_failed");
    }

    #[test]
    fn utterance_bound_is_exactly_twenty_five_seconds_at_sixteen_kilohertz() {
        assert_eq!(MAX_UTTERANCE_SAMPLES, 400_000);
    }
}
