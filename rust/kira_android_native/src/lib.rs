//! Android aggregation library and versioned JNI boundary; domain calls are integrated by AND-036.
#![deny(unsafe_op_in_unsafe_fn)]

mod jni_bridge;

pub use kira_core::{CharacterId, CoreError, PolicyVersion};
pub use kira_emotional_engine::{
    CharacterProfile, CharacterRegistry, CharacterState, EmotionalEngine, EmotionEvent,
    SelfAwarenessRuntime,
};
pub use kira_memory_engine::{
    FactDraft, FactRecord, MemoryError, MemoryStore, SummaryRecord,
};
pub use kira_voice_asr_protocol::{
    validate_audio, AsrHostErrorCode, SHENAVA_SAMPLE_RATE, MAX_UTTERANCE_SAMPLES,
};
pub use kira_voice_text::{
    clean_for_speech, normalize_fa, normalize_persian_tts_text, resolve_prosody,
};

/// Stable smoke-test symbol for the native Android library before JNI bindings land.
#[unsafe(no_mangle)]
pub extern "C" fn kira_android_native_abi_version() -> u32 {
    1
}
