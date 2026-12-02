//! Pure, deterministic text and PCM helpers for Kira's speech pipeline.
//!
//! This crate intentionally has no dependency on audio devices, Qt, the voice
//! runtime, or the emotional engine. Python remains the default implementation
//! until the owner enables and accepts the optional extension.
pub mod clean;
pub mod effects;
pub mod normalize;
pub mod numbers;
pub mod pcm;
pub mod prosody;
pub mod speech_text;
pub mod split;

#[cfg(feature = "python-extension")]
mod python;

pub use clean::clean_for_speech;
pub use effects::{apply_pcm_effects_i16, PitchShiftConfig};
pub use normalize::{normalize_fa, normalize_persian_tts_text};
pub use numbers::{expand_persian_numbers, persian_number_words};
pub use pcm::{envelope_i16, join_wav_with_pauses, prepend_wav_silence, WavPcm};
pub use prosody::{resolve_prosody, ProsodyProfile};
pub use speech_text::{clean_transcript, grace_for, is_hallucination, merge_text};
pub use split::{split_sentences, StreamSplitter};

#[cfg(test)]
mod golden_vectors {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct TextVector {
        input: String,
        normalize_fa: Option<String>,
        normalize_tts: Option<String>,
        split: Option<Vec<String>>,
        clean: Option<String>,
        numbers: Option<String>,
    }

    #[test]
    fn python_golden_text_vectors_match() {
        let corpus: Vec<TextVector> =
            serde_json::from_str(include_str!("../tests/golden_vectors.json"))
                .expect("valid golden vector corpus");
        assert!(!corpus.is_empty(), "golden corpus must not be empty");
        for vector in corpus {
            if let Some(expected) = vector.normalize_fa {
                assert_eq!(normalize_fa(&vector.input), expected, "normalize_fa: {}", vector.input);
            }
            if let Some(expected) = vector.normalize_tts {
                assert_eq!(normalize_persian_tts_text(&vector.input), expected, "normalize_tts: {}", vector.input);
            }
            if let Some(expected) = vector.split {
                assert_eq!(split_sentences(&vector.input), expected, "split: {}", vector.input);
            }
            if let Some(expected) = vector.clean {
                assert_eq!(clean_for_speech(&vector.input), expected, "clean: {}", vector.input);
            }
            if let Some(expected) = vector.numbers {
                assert_eq!(expand_persian_numbers(&vector.input), expected, "numbers: {}", vector.input);
            }
        }
    }
}
