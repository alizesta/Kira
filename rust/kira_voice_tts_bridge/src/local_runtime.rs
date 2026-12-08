//! Compatibility adapter for the pre-Tauri Python host.
//! All capture, ASR, TTS, turn and device state lives in kira_voice_runtime.
use kira_voice_runtime::{AudioError,DeviceMetrics,LocalVoiceConfig,LocalVoiceEvent,LocalVoiceRuntime,MetricQuantiles};
use pyo3::{exceptions::{PyRuntimeError,PyValueError},prelude::*,types::PyDict};
use std::panic::{catch_unwind,AssertUnwindSafe};
use std::path::PathBuf;
#[pyclass(name="LocalVoiceRuntime")]
pub(crate) struct PyLocalVoiceRuntime{runtime:Option<LocalVoiceRuntime>,poll_error_streak:u32}
fn map_audio_error(error:AudioError)->PyErr{let message=error.to_string();match error{AudioError::InvalidConfiguration(_)|AudioError::InvalidBuffer(_)|AudioError::UnsupportedFormat(_)|AudioError::InvalidState(_)=>PyValueError::new_err(message),_=>PyRuntimeError::new_err(message)}}
#[pymethods]
impl PyLocalVoiceRuntime{
 #[new]
 #[pyo3(signature=(asr_host_path,asr_model_path,asr_tokens_path,python_path,project_root,temp_dir,input_device=String::new(),output_device=String::new(),sensitivity=100,barge_in_enabled=true,asr_threads=4,asr_timeout_seconds=30,tts_timeout_seconds=120,initial_turn_epoch=1,mic_gain_milli=1000))]
 fn new(py:Python<'_>,asr_host_path:String,asr_model_path:String,asr_tokens_path:String,python_path:String,project_root:String,temp_dir:String,input_device:String,output_device:String,sensitivity:u16,barge_in_enabled:bool,asr_threads:u8,asr_timeout_seconds:u64,tts_timeout_seconds:u64,initial_turn_epoch:u64,mic_gain_milli:u16)->PyResult<Self>{
  let config=LocalVoiceConfig{asr_host_path:PathBuf::from(asr_host_path),asr_model_path:PathBuf::from(asr_model_path),asr_tokens_path:PathBuf::from(asr_tokens_path),python_path:PathBuf::from(python_path),project_root:PathBuf::from(project_root),temp_dir:PathBuf::from(temp_dir),input_device,output_device,sensitivity,barge_in_enabled,mic_gain:f32::from(mic_gain_milli.clamp(500,3000))/1000.0,asr_threads,asr_timeout_seconds,tts_timeout_seconds,initial_turn_epoch};
  let runtime=py.detach(move||catch_unwind(AssertUnwindSafe(||LocalVoiceRuntime::open(config))).map_err(|_|AudioError::EngineFailure("native Local Voice initialization panicked".to_owned()))?).map_err(|e|PyRuntimeError::new_err(e.to_string()))?;
  Ok(Self{runtime:Some(runtime),poll_error_streak:0})
 }
 #[pyo3(signature=(text,character_id,voice_id,model_id,rate_milli,volume_milli,pitch_milli,length_scale_milli=1000,noise_scale_milli=667,noise_w_milli=800,comma_pause_ms=180,sentence_pause_ms=320))]
 #[allow(clippy::too_many_arguments)]
 fn speak(&mut self,text:String,character_id:String,voice_id:Option<String>,model_id:Option<String>,rate_milli:u16,volume_milli:u16,pitch_milli:i16,length_scale_milli:u16,noise_scale_milli:u16,noise_w_milli:u16,comma_pause_ms:u16,sentence_pause_ms:u16)->PyResult<u64>{
  let r=catch_unwind(AssertUnwindSafe(||self.runtime.as_mut().ok_or(AudioError::InvalidState("Local Voice runtime is closed"))?.speak(text,character_id,voice_id,model_id,rate_milli,volume_milli,pitch_milli,length_scale_milli,noise_scale_milli,noise_w_milli,comma_pause_ms,sentence_pause_ms)));
  match r{Ok(Ok(id))=>Ok(id),Ok(Err(e))=>Err(map_audio_error(e)),Err(_)=>Err(PyRuntimeError::new_err("native Local Voice TTS operation panicked"))}
 }
 fn set_muted(&mut self,muted:bool)->PyResult<()>{let r=catch_unwind(AssertUnwindSafe(||{self.runtime.as_mut().ok_or(AudioError::InvalidState("Local Voice runtime is closed"))?.set_muted(muted);Ok::<(),AudioError>(())}));match r{Ok(Ok(()))=>Ok(()),Ok(Err(e))=>Err(map_audio_error(e)),Err(_)=>Err(PyRuntimeError::new_err("native Local Voice mute operation panicked"))}}
 fn interrupt(&mut self)->PyResult<u64>{let r=catch_unwind(AssertUnwindSafe(||self.runtime.as_mut().ok_or(AudioError::InvalidState("Local Voice runtime is closed"))?.interrupt()));match r{Ok(Ok(e))=>Ok(e),Ok(Err(e))=>Err(map_audio_error(e)),Err(_)=>Err(PyRuntimeError::new_err("native Local Voice interruption panicked"))}}
 fn poll_events(&mut self,py:Python<'_>)->PyResult<Vec<Py<PyDict>>>{
  let epoch=self.runtime.as_ref().map(LocalVoiceRuntime::current_turn_epoch).unwrap_or(0);
  let r=catch_unwind(AssertUnwindSafe(||self.runtime.as_mut().ok_or(AudioError::InvalidState("Local Voice runtime is closed"))?.poll()));
  let events=match r{Ok(Ok(v))=>{self.poll_error_streak=0;v},Ok(Err(e))=>{self.poll_error_streak=self.poll_error_streak.saturating_add(1);if self.poll_error_streak==1||self.poll_error_streak%100==0{vec![LocalVoiceEvent{kind:"error",turn_epoch:epoch,request_id:None,text:None,code:Some("runtime_poll_failed".into()),message:Some(format!("runtime_poll: {e}"))}]}else{Vec::new()}},Err(_)=>{self.poll_error_streak=self.poll_error_streak.saturating_add(1);if self.poll_error_streak==1||self.poll_error_streak%100==0{vec![LocalVoiceEvent{kind:"error",turn_epoch:epoch,request_id:None,text:None,code:Some("runtime_poll_panicked".into()),message:Some("runtime_poll: native Local Voice polling panicked".into())}]}else{Vec::new()}}};
  let mut out=Vec::with_capacity(events.len());for e in events{let d=PyDict::new(py);d.set_item("type",e.kind)?;d.set_item("turn_epoch",e.turn_epoch)?;if let Some(v)=e.request_id{d.set_item("request_id",v)?;}if let Some(v)=e.text{d.set_item("text",v)?;}if let Some(v)=e.code{d.set_item("code",v)?;}if let Some(v)=e.message{d.set_item("message",v)?;}out.push(d.unbind());}Ok(out)
 }
 fn poll_levels(&self,py:Python<'_>)->PyResult<Py<PyDict>>{
  let result=catch_unwind(AssertUnwindSafe(||->PyResult<Py<PyDict>>{
   let metrics=self.runtime.as_ref()
    .ok_or_else(||PyRuntimeError::new_err("Local Voice runtime is closed"))?
    .metrics().map_err(map_audio_error)?;
   let dict=metrics_to_dict(py,&metrics.device)?;
   dict.bind(py).set_item("input_level",metrics.input_level)?;
   dict.bind(py).set_item("output_level",metrics.output_level)?;
   Ok(dict)
  }));
  match result{
   Ok(value)=>value,
   Err(_)=>Err(PyRuntimeError::new_err("native Local Voice level polling panicked")),
  }
 }
 fn metrics(&self,py:Python<'_>)->PyResult<Py<PyDict>>{
  let result=catch_unwind(AssertUnwindSafe(||->PyResult<Py<PyDict>>{
   let metrics=self.runtime.as_ref()
    .ok_or_else(||PyRuntimeError::new_err("Local Voice runtime is closed"))?
    .metrics().map_err(map_audio_error)?;
   let dict=PyDict::new(py);
   dict.set_item("turn_epoch",metrics.turn_epoch)?;
   dict.set_item("is_speaking",metrics.is_speaking)?;
   dict.set_item("pending_frame_bytes",metrics.pending_frame_bytes)?;
   dict.set_item("asr_inference",quantiles_to_dict(py,metrics.asr_inference)?)?;
   dict.set_item("asr_samples_ns",metrics.asr_samples_ns)?;
   dict.set_item("tts_submitted",metrics.tts.submitted)?;
   dict.set_item("tts_synthesized",metrics.tts.synthesized)?;
   dict.set_item("tts_failed",metrics.tts.failed)?;
   dict.set_item("tts_cancelled",metrics.tts.cancelled)?;
   dict.set_item("tts_queue_overflows",metrics.tts.queue_overflows)?;
   dict.set_item("tts_synthesis_duration",quantiles_to_dict(py,metrics.tts.synthesis_duration)?)?;
   dict.set_item("device_metrics",metrics_to_dict(py,&metrics.device)?)?;
   let samples=PyDict::new(py);
   samples.set_item("capture_callback_ns",metrics.diagnostic_samples.capture_callback_ns)?;
   samples.set_item("playback_callback_ns",metrics.diagnostic_samples.playback_callback_ns)?;
   samples.set_item("capture_queue_age_ns",metrics.diagnostic_samples.capture_queue_age_ns)?;
   samples.set_item("playback_queue_age_ns",metrics.diagnostic_samples.playback_queue_age_ns)?;
   samples.set_item("dsp_processing_ns",metrics.diagnostic_samples.dsp_processing_ns)?;
   samples.set_item("first_audio_latency_ns",metrics.diagnostic_samples.first_audio_latency_ns)?;
   samples.set_item("barge_in_latency_ns",metrics.diagnostic_samples.barge_in_latency_ns)?;
   samples.set_item("level_tap_ns",metrics.diagnostic_samples.level_tap_ns)?;
   dict.set_item("diagnostic_samples",samples)?;
   dict.set_item("input_device",metrics.input_device)?;
   dict.set_item("output_device",metrics.output_device)?;
   Ok(dict.unbind())
  }));
  match result{
   Ok(value)=>value,
   Err(_)=>Err(PyRuntimeError::new_err("native Local Voice metrics collection panicked")),
  }
 }
 fn is_speaking(&self)->bool{
  match catch_unwind(AssertUnwindSafe(||self.runtime.as_ref().map(LocalVoiceRuntime::is_speaking).unwrap_or(false))){
   Ok(value)=>value,Err(_)=>false,
  }
 }
 fn is_closed(&self)->bool{
  match catch_unwind(AssertUnwindSafe(||self.runtime.as_ref().map(LocalVoiceRuntime::is_closed).unwrap_or(true))){
   Ok(value)=>value,Err(_)=>true,
  }
 }
 fn close(&mut self,py:Python<'_>)->PyResult<()>{
  let runtime=self.runtime.take();
  match py.detach(move||catch_unwind(AssertUnwindSafe(||drop(runtime)))){
   Ok(())=>Ok(()),
   Err(_)=>Err(PyRuntimeError::new_err("native Local Voice shutdown panicked")),
  }
 }
}
fn metrics_to_dict(py:Python<'_>,m:&DeviceMetrics)->PyResult<Py<PyDict>>{
 let d=PyDict::new(py);d.set_item("captured_samples",m.captured_samples)?;d.set_item("played_samples",m.played_samples)?;d.set_item("capture_drops",m.capture_drops)?;d.set_item("playback_underruns",m.playback_underruns)?;d.set_item("callback_errors",m.callback_errors)?;d.set_item("capture_queue_depth",m.capture_queue_depth)?;d.set_item("playback_queue_depth",m.playback_queue_depth)?;d.set_item("capture_queue_high_water",m.capture_queue_high_water)?;d.set_item("playback_queue_high_water",m.playback_queue_high_water)?;d.set_item("output_latency_frames",m.output_latency_frames)?;
 d.set_item("capture_callback",quantiles_to_dict(py,m.capture_callback)?)?;d.set_item("playback_callback",quantiles_to_dict(py,m.playback_callback)?)?;d.set_item("capture_queue_age",quantiles_to_dict(py,m.capture_queue_age)?)?;d.set_item("playback_queue_age",quantiles_to_dict(py,m.playback_queue_age)?)?;d.set_item("dsp_processing",quantiles_to_dict(py,m.dsp_processing)?)?;d.set_item("first_audio_latency",quantiles_to_dict(py,m.first_audio_latency)?)?;d.set_item("barge_in_latency",quantiles_to_dict(py,m.barge_in_latency)?)?;d.set_item("level_tap",quantiles_to_dict(py,m.level_tap)?)?;Ok(d.unbind())
}
fn quantiles_to_dict(py:Python<'_>,m:MetricQuantiles)->PyResult<Py<PyDict>>{let d=PyDict::new(py);d.set_item("samples",m.samples)?;d.set_item("p50_ns",m.p50_ns)?;d.set_item("p95_ns",m.p95_ns)?;d.set_item("p99_ns",m.p99_ns)?;d.set_item("max_ns",m.max_ns)?;Ok(d.unbind())}
