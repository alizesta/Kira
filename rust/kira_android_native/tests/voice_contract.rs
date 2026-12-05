use kira_android_native::{
    resolve_prosody, validate_audio, MAX_UTTERANCE_SAMPLES, SHENAVA_SAMPLE_RATE,
};

#[test]
fn voice_prosody_keeps_emotion_and_parameter_bounds() {
    let profile = resolve_prosody(&["happy", "calm"], Some(75.0));
    assert_eq!(profile.emotion_ids, vec!["happy".to_owned(), "calm".to_owned()]);
    assert_eq!(profile.intensity, 75);
    assert!((0.82..=1.22).contains(&profile.length_scale));
    assert!((0.5..=0.9).contains(&profile.noise_scale));
    assert!((0.6..=0.95).contains(&profile.noise_w));
    assert!((-2.5..=1.5).contains(&profile.gain_db));
    assert!((-0.55..=0.55).contains(&profile.pitch_semitones));
    assert!((70..=240).contains(&profile.pause_comma_ms));
    assert!((140..=480).contains(&profile.pause_sentence_ms));
}

#[test]
fn android_audio_contract_rejects_wrong_rate_nonfinite_and_oversize_buffers() {
    assert!(validate_audio(SHENAVA_SAMPLE_RATE, &[0.0]).is_ok());
    assert!(validate_audio(8_000, &[0.0]).is_err());
    assert!(validate_audio(SHENAVA_SAMPLE_RATE, &[]).is_err());
    assert!(validate_audio(SHENAVA_SAMPLE_RATE, &[f32::NAN]).is_err());
    let oversized = vec![0.0; MAX_UTTERANCE_SAMPLES + 1];
    assert!(validate_audio(SHENAVA_SAMPLE_RATE, &oversized).is_err());
}
