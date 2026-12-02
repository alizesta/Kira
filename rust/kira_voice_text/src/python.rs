use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use crate::{clean_for_speech,normalize_fa,normalize_persian_tts_text,expand_persian_numbers,split_sentences};
use crate::telemetry::{measure, snapshot, Stage};
use crate::speech_text::{is_hallucination,grace_for,merge_text,clean_transcript};
use crate::prosody::{resolve_prosody,split_comma_clauses};
use crate::pcm::{join_wav_with_pauses,prepend_wav_silence,envelope_i16};
use crate::effects::{apply_pcm_effects_i16,apply_wav_effects,PitchShiftConfig};
use crate::split::{StreamSplitter,strip_think};

#[pyclass(name="StreamSplitter")]
struct PyStreamSplitter { inner: StreamSplitter }
#[pymethods]
impl PyStreamSplitter {
 #[new]
 fn new()->Self {Self{inner:StreamSplitter::new()}}
 fn push(&mut self,delta:Option<&str>)->Vec<String>{self.inner.push(delta.unwrap_or(""))}
 fn flush(&mut self)->Vec<String>{self.inner.flush()}
}

#[pyfunction(name="normalize_fa")]
fn py_normalize_fa(text:&str)->String{measure(Stage::NormalizeFa, || normalize_fa(text))}
#[pyfunction(name="normalize_persian_tts_text")]
fn py_normalize_tts(text:&str)->String{measure(Stage::NormalizeTts, || normalize_persian_tts_text(text))}
#[pyfunction(name="expand_persian_numbers")]
fn py_expand_numbers(text:&str)->String{measure(Stage::NumberExpansion, || expand_persian_numbers(text))}
#[pyfunction(name="clean_for_speech")]
fn py_clean_speech(text:&str)->String{measure(Stage::SpeechCleanup, || clean_for_speech(text))}
#[pyfunction(name="split_sentences")]
fn py_split_sentences(text:&str)->Vec<String>{measure(Stage::SentenceSplit, || split_sentences(text))}
#[pyfunction(name="strip_think")]
fn py_strip_think(text:&str)->String{strip_think(text)}
#[pyfunction(name="is_hallucination")]
fn py_is_hallucination(text:&str)->bool{is_hallucination(text)}
#[pyfunction(name="grace_for")]
fn py_grace_for(text:&str)->f32{grace_for(text)}
#[pyfunction(name="merge_text")]
fn py_merge_text(first:&str,second:&str)->String{merge_text(first,second)}
#[pyfunction(name="clean_transcript")]
fn py_clean_transcript(text:&str,language:Option<&str>)->String{measure(Stage::TranscriptCleanup, || clean_transcript(text,language))}
#[pyfunction(name="split_comma_clauses")]
fn py_split_clauses(text:&str)->Vec<String>{measure(Stage::ClauseSplit, || split_comma_clauses(text))}
#[pyfunction(name="resolve_prosody")]
fn py_resolve_prosody(py:Python<'_>,emotions:Vec<String>,intensity:Option<f32>)->PyResult<Py<PyDict>>{
 let profile=measure(Stage::Prosody, || resolve_prosody(&emotions.iter().map(String::as_str).collect::<Vec<_>>(),intensity));
 let dict=PyDict::new(py);
 dict.set_item("length_scale",profile.length_scale)?;dict.set_item("noise_scale",profile.noise_scale)?;
 dict.set_item("noise_w",profile.noise_w)?;dict.set_item("gain_db",profile.gain_db)?;
 dict.set_item("pitch_semitones",profile.pitch_semitones)?;dict.set_item("pause_comma_ms",profile.pause_comma_ms)?;
 dict.set_item("pause_sentence_ms",profile.pause_sentence_ms)?;dict.set_item("emotion_ids",profile.emotion_ids)?;
 dict.set_item("intensity",profile.intensity)?;Ok(dict.unbind())
}
#[pyfunction(name="join_wav_with_pauses")]
fn py_join_wavs<'py>(py:Python<'py>,items:Vec<(Vec<u8>,u32)>)->PyResult<Bound<'py,PyBytes>>{
 let bytes=measure(Stage::WavAssembly, || join_wav_with_pauses(&items))
  .map_err(|error| pyo3::exceptions::PyValueError::new_err(error))?;
 Ok(PyBytes::new(py,&bytes))
}
#[pyfunction(name="prepend_wav_silence")]
fn py_prepend_silence<'py>(py:Python<'py>,payload:Vec<u8>,pause_ms:u32)->PyResult<Bound<'py,PyBytes>>{
 let bytes=measure(Stage::WavSilence, || prepend_wav_silence(&payload,pause_ms))
  .map_err(|error| pyo3::exceptions::PyValueError::new_err(error))?;
 Ok(PyBytes::new(py,&bytes))
}
#[pyfunction(name="apply_pcm_effects_i16")]
fn py_effects(samples:Vec<i16>,channels:usize,gain_db:f32,pitch_semitones:f32)->PyResult<Vec<i16>>{
 measure(Stage::PitchPcm, || apply_pcm_effects_i16(&samples,channels,PitchShiftConfig{gain_db,pitch_semitones})).map_err(|error| pyo3::exceptions::PyValueError::new_err(error))
}
#[pyfunction(name="apply_audio_effects_wav")]
fn py_apply_wav_effects<'py>(py:Python<'py>,payload:Vec<u8>,gain_db:f32,pitch_semitones:f32)->PyResult<Bound<'py,PyBytes>>{
 let bytes=measure(Stage::PitchWav, || apply_wav_effects(&payload,PitchShiftConfig{gain_db,pitch_semitones}))
  .map_err(|error|pyo3::exceptions::PyValueError::new_err(error))?;
 Ok(PyBytes::new(py,&bytes))
}
#[pyfunction(name="envelope_i16")]
fn py_envelope(samples:Vec<i16>,sample_rate:u32)->Vec<f32>{envelope_i16(&samples,sample_rate)}
#[pyfunction(name="diagnostics")]
fn py_diagnostics(py:Python<'_>)->PyResult<Py<PyDict>>{
 let output=PyDict::new(py);
 for (name,metrics,samples) in snapshot(){
  let stage=PyDict::new(py);
  stage.set_item("samples",metrics.samples)?;
  stage.set_item("p50_ns",metrics.p50_ns)?;
  stage.set_item("p95_ns",metrics.p95_ns)?;
  stage.set_item("p99_ns",metrics.p99_ns)?;
  stage.set_item("max_ns",metrics.max_ns)?;
  stage.set_item("samples_ns",samples)?;
  output.set_item(name,stage)?;
 }
 Ok(output.unbind())
}

#[pymodule]
fn kira_voice_text(module:&Bound<'_,PyModule>)->PyResult<()>{
 module.add_class::<PyStreamSplitter>()?;
 module.add_function(wrap_pyfunction!(py_normalize_fa,module)?)?;
 module.add_function(wrap_pyfunction!(py_normalize_tts,module)?)?;
 module.add_function(wrap_pyfunction!(py_expand_numbers,module)?)?;
 module.add_function(wrap_pyfunction!(py_clean_speech,module)?)?;
 module.add_function(wrap_pyfunction!(py_split_sentences,module)?)?;
 module.add_function(wrap_pyfunction!(py_strip_think,module)?)?;
 module.add_function(wrap_pyfunction!(py_is_hallucination,module)?)?;
 module.add_function(wrap_pyfunction!(py_grace_for,module)?)?;
 module.add_function(wrap_pyfunction!(py_merge_text,module)?)?;
 module.add_function(wrap_pyfunction!(py_clean_transcript,module)?)?;
 module.add_function(wrap_pyfunction!(py_split_clauses,module)?)?;
 module.add_function(wrap_pyfunction!(py_resolve_prosody,module)?)?;
 module.add_function(wrap_pyfunction!(py_join_wavs,module)?)?;
 module.add_function(wrap_pyfunction!(py_prepend_silence,module)?)?;
 module.add_function(wrap_pyfunction!(py_effects,module)?)?;
 module.add_function(wrap_pyfunction!(py_apply_wav_effects,module)?)?;
 module.add_function(wrap_pyfunction!(py_envelope,module)?)?;
 module.add_function(wrap_pyfunction!(py_diagnostics,module)?)?;
 Ok(())
}
