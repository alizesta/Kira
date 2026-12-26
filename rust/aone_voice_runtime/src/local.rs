//! Native full-duplex local Voice owner, independent of Python/Qt bindings.
use crate::{enumerate_devices,mix_to_mono,resampled_frame_count,AudioBuffer,AudioDeviceRuntime,AudioError,AudioFrame,AudioResult,AudioSpec,AsrEngine,DeviceDiagnosticRing,DeviceMetrics,EndpointId,FrameMetadata,LinearResampler,MetricQuantiles,PiperProcessBackend,PiperWavAdapter,RuntimeEvent,SampleFormat,SherpaAsrConfig,SherpaAsrEngine,TtsEngine,TtsEngineKind,TtsEvent,TtsMetrics,TtsProfileSnapshot,TtsProsodySnapshot,TtsRequest,TtsScheduler,TtsSchedulerConfig,VadConfig,VadEngine,VadResult,VadSegmenter};
use std::collections::{HashMap,VecDeque};
use std::path::PathBuf;
use std::time::{Duration,Instant};
const VAD_RATE:u32=16_000;
const VAD_BLOCK:usize=512;
const MAX_PENDING_FRAME_BYTES:usize=64*1024*1024;
const MAX_CAPTURE_FRAMES_PER_POLL:usize=128;
#[derive(Debug,Clone)]
pub struct LocalVoiceConfig{
 pub asr_host_path:PathBuf,pub asr_model_path:PathBuf,pub asr_tokens_path:PathBuf,
 pub piper_path:PathBuf,pub default_voice_model:PathBuf,pub temp_dir:PathBuf,
 pub input_device:String,pub output_device:String,pub sensitivity:u16,pub barge_in_enabled:bool,
 pub mic_gain:f32,pub asr_threads:u8,pub asr_timeout_seconds:u64,pub tts_timeout_seconds:u64,
 pub initial_turn_epoch:u64,
}
impl LocalVoiceConfig {
    fn validate_common(&self) -> AudioResult<()> {
        if self.initial_turn_epoch == 0 {
            return Err(AudioError::InvalidConfiguration("initial voice turn epoch must be positive"));
        }
        if !(1..=8).contains(&self.asr_threads) {
            return Err(AudioError::InvalidConfiguration("ASR threads must be between 1 and 8"));
        }
        if !(50..=200).contains(&self.sensitivity) {
            return Err(AudioError::InvalidConfiguration("microphone sensitivity must be between 50 and 200"));
        }
        if !(5..=120).contains(&self.asr_timeout_seconds)
            || !(5..=120).contains(&self.tts_timeout_seconds)
        {
            return Err(AudioError::InvalidConfiguration("ASR/TTS timeout must be between 5 and 120 seconds"));
        }
        for (name, path) in [
            ("ASR host", self.asr_host_path.as_path()),
            ("ASR model", self.asr_model_path.as_path()),
            ("ASR tokens", self.asr_tokens_path.as_path()),
        ] {
            if path.as_os_str().is_empty() {
                return Err(AudioError::InvalidConfiguration(match name {
                    "ASR host" => "ASR host path is empty",
                    "ASR model" => "ASR model path is empty",
                    _ => "ASR tokens path is empty",
                }));
            }
        }
        Ok(())
    }

    /// Piper-specific validation for the compatibility open constructor.
    pub fn validate(&self) -> AudioResult<()> {
        self.validate_common()?;
        for (name, path) in [
            ("Piper executable", self.piper_path.as_path()),
            ("default voice model", self.default_voice_model.as_path()),
            ("temporary directory", self.temp_dir.as_path()),
        ] {
            if path.as_os_str().is_empty() {
                return Err(AudioError::InvalidConfiguration(match name {
                    "Piper executable" => "Piper executable path is empty",
                    "default voice model" => "default voice model path is empty",
                    _ => "temporary directory path is empty",
                }));
            }
        }
        Ok(())
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct LocalVoiceEvent{pub kind:&'static str,pub turn_epoch:u64,pub request_id:Option<u64>,pub text:Option<String>,pub code:Option<String>,pub message:Option<String>}
impl LocalVoiceEvent{
 fn new(kind:&'static str,turn_epoch:u64)->Self{Self{kind,turn_epoch,request_id:None,text:None,code:None,message:None}}
 fn error(operation:&'static str,code:&'static str,message:impl Into<String>,epoch:u64)->Self{Self{kind:"error",turn_epoch:epoch,request_id:None,text:None,code:Some(code.to_owned()),message:Some(format!("{operation}: {}",message.into()))}}
}
#[derive(Debug,Clone)]
pub struct LocalVoiceMetrics{
 pub turn_epoch:u64,pub is_speaking:bool,pub pending_frame_bytes:usize,pub input_level:f32,pub output_level:f32,
 pub device:DeviceMetrics,pub asr_inference:MetricQuantiles,pub asr_samples_ns:Vec<u64>,pub tts:TtsMetrics,
 pub diagnostic_samples:DeviceDiagnosticRing,pub input_device:String,pub output_device:String,
}
struct PendingFrame{request_id:u64,turn_epoch:u64,frame:AudioFrame}
struct SubmittedFrame{request_id:u64,turn_epoch:u64,frame_count:usize}
struct RequestState{turn_epoch:u64,expected_frames:usize,submitted_frames:usize,reclaimed_frames:usize,started:bool,cancelled:bool,started_at:Instant}
pub struct LocalVoiceRuntime{
 device:Option<AudioDeviceRuntime>,asr:Option<SherpaAsrEngine>,scheduler:Option<TtsScheduler>,vad:VadSegmenter,
 input_resampler:LinearResampler,mono_input_spec:AudioSpec,vad_spec:AudioSpec,capture_tail:VecDeque<f32>,
 tail_epoch:Option<u64>,barge_source_epoch:Option<u64>,tail_next_sample_index:u64,next_vad_sequence:u64,current_turn_epoch:u64,
 active_asr_epoch:Option<u64>,pending_asr_finish:Option<u64>,pending_draft_id:Option<u64>,completed_draft:Option<(u64,String)>,barge_in_enabled:bool,mic_gain:f32,input_level:f32,muted:bool,
 next_request_id:u64,pending_frames:VecDeque<PendingFrame>,submitted_frames:VecDeque<SubmittedFrame>,
 requests:HashMap<u64,RequestState>,
}
fn selected_endpoint(selection: &str, input: bool) -> AudioResult<Option<EndpointId>> {
    let selected = selection.trim();
    if selected.is_empty() || selected.eq_ignore_ascii_case("default") {
        return Ok(None);
    }
    let mut desired_name = selected.to_owned();
    let mut desired_host = String::new();
    let mut desired_index = None;
    if let Some(token) = selected.strip_prefix("kira-pa-v1:") {
        let identity: serde_json::Value = serde_json::from_str(token)
            .map_err(|_| AudioError::InvalidConfiguration("stored audio endpoint token is malformed"))?;
        desired_name = identity.get("name").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
        desired_host = identity.get("hostapi").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
        desired_index = identity.get("index").and_then(serde_json::Value::as_u64)
            .and_then(|value| usize::try_from(value).ok());
    } else if selected.contains('|') {
        let parts = selected.split('|').collect::<Vec<_>>();
        if parts.len() >= 2 {
            desired_host = parts[0].trim().to_owned();
            desired_name = parts[1].trim().to_owned();
            desired_index = parts.get(2).and_then(|value| value.trim().parse::<usize>().ok());
        }
    }
    if desired_name.is_empty() {
        return Err(AudioError::InvalidConfiguration("selected audio endpoint has no device name"));
    }
    let devices = enumerate_devices()?;
    let mut matches = devices.into_iter().filter(|device| {
        (if input { device.supports_input } else { device.supports_output })
            && (desired_name.is_empty() || device.id.name.eq_ignore_ascii_case(&desired_name))
            && (desired_host.is_empty() || device.id.host_api.eq_ignore_ascii_case(&desired_host))
    }).collect::<Vec<_>>();
    if let Some(index) = desired_index {
        if let Some(position) = matches.iter().position(|device| device.id.index == Some(index)) {
            return Ok(Some(matches.swap_remove(position).id));
        }
    }
    matches.into_iter().next().map(|device| Some(device.id)).ok_or_else(|| {
        AudioError::DeviceUnavailable(format!(
            "selected {} device was not found: {selected}",
            if input { "input" } else { "output" }
        ))
    })
}

impl LocalVoiceRuntime{
 pub fn open(config: LocalVoiceConfig) -> AudioResult<Self> {
  config.validate()?;
  let piper = PiperProcessBackend::new(
   config.piper_path.clone(),
   config.default_voice_model.clone(),
   config.temp_dir.clone(),
   Duration::from_secs(config.tts_timeout_seconds),
  )?;
  Self::open_with_tts_engine(config, move |output_spec| PiperWavAdapter::new(piper, output_spec))
 }

 /// Opens the production Piper backend and reports child-process exits through a
 /// non-blocking observer without coupling the audio crate to application diagnostics.
 pub fn open_with_piper_exit_observer<F>(
  config: LocalVoiceConfig,
  observer: F,
 ) -> AudioResult<Self>
 where
  F: Fn(Option<i32>) + Send + Sync + 'static,
 {
  config.validate()?;
  let piper = PiperProcessBackend::new(
   config.piper_path.clone(),
   config.default_voice_model.clone(),
   config.temp_dir.clone(),
   Duration::from_secs(config.tts_timeout_seconds),
  )?
  .with_exit_observer(observer);
  Self::open_with_tts_engine(config, move |output_spec| PiperWavAdapter::new(piper, output_spec))
 }

 /// Opens Piper TTS and wires both Piper and Sherpa ASR exit evidence observers.
 pub fn open_with_piper_and_exit_observers<F>(
  config: LocalVoiceConfig,
  piper_observer: F,
  asr_observer: crate::AsrExitObserver,
 ) -> AudioResult<Self>
 where
  F: Fn(Option<i32>) + Send + Sync + 'static,
 {
  config.validate()?;
  let piper = PiperProcessBackend::new(
   config.piper_path.clone(),
   config.default_voice_model.clone(),
   config.temp_dir.clone(),
   Duration::from_secs(config.tts_timeout_seconds),
  )?
  .with_exit_observer(piper_observer);
  Self::open_with_tts_engine_and_exit_observer(
   config,
   move |output_spec| PiperWavAdapter::new(piper, output_spec),
   asr_observer,
  )
 }

 /// Opens the one local capture/playback runtime with an injected TTS engine router.
 /// The supplied engine still runs behind the same bounded TTS scheduler and device owner.
 pub fn open_with_tts_engine<E, F>(config: LocalVoiceConfig, engine_factory: F) -> AudioResult<Self>
 where
  E: TtsEngine,
  F: FnOnce(AudioSpec) -> AudioResult<E>,
 {
  Self::open_with_tts_engine_and_exit_observer(
   config,
   engine_factory,
   std::sync::Arc::new(|_, _, _| {}),
  )
 }

 pub fn open_with_tts_engine_and_exit_observer<E, F>(
  config: LocalVoiceConfig,
  engine_factory: F,
  asr_observer: crate::AsrExitObserver,
 ) -> AudioResult<Self>
 where
  E: TtsEngine,
  F: FnOnce(AudioSpec) -> AudioResult<E>,
 {
  config.validate_common()?;
  let asr_config = SherpaAsrConfig::new(
   config.asr_host_path,
   config.asr_model_path,
   config.asr_tokens_path,
   config.asr_threads,
   Duration::from_secs(config.asr_timeout_seconds),
  )?;
  let mut asr = SherpaAsrEngine::new_with_exit_observer(asr_config, asr_observer)?;
  asr.warmup()?;
  let input = selected_endpoint(&config.input_device, true)?;
  let output = selected_endpoint(&config.output_device, false)?;
  let device = AudioDeviceRuntime::open(input, output, config.initial_turn_epoch)?;
  let mono_input_spec = AudioSpec::new(device.input_spec.sample_rate_hz(), 1, SampleFormat::F32)?;
  let vad_spec = AudioSpec::new(VAD_RATE, 1, SampleFormat::F32)?;
  let input_resampler = LinearResampler::new(mono_input_spec, vad_spec);
  let mut vad_config = VadConfig::default();
  vad_config.sensitivity = config.sensitivity.clamp(50, 200);
  let vad = VadSegmenter::new(vad_config)?;
  let engine = engine_factory(device.output_spec)?;
  let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig::default(), config.initial_turn_epoch)?;
  Ok(Self {
   device: Some(device),
   asr: Some(asr),
   scheduler: Some(scheduler),
   vad,
   input_resampler,
   mono_input_spec,
   vad_spec,
   capture_tail: VecDeque::with_capacity(VAD_BLOCK * 4),
   tail_epoch: None,
   barge_source_epoch: None,
   tail_next_sample_index: 0,
   next_vad_sequence: 1,
   current_turn_epoch: config.initial_turn_epoch,
   active_asr_epoch: None,
   pending_asr_finish: None,
   pending_draft_id: None,
   completed_draft: None,
   barge_in_enabled: config.barge_in_enabled,
   mic_gain: if config.mic_gain.is_finite() { config.mic_gain.clamp(0.5, 3.0) } else { 1.0 },
   input_level: 0.0,
   muted: false,
   next_request_id: 1,
   pending_frames: VecDeque::new(),
   submitted_frames: VecDeque::new(),
   requests: HashMap::new(),
  })
 }
 #[allow(clippy::too_many_arguments)]
 pub fn speak(
  &mut self,
  text: String,
  character_id: String,
  voice_id: Option<String>,
  model_id: Option<String>,
  rate_milli: u16,
  volume_milli: u16,
  pitch_milli: i16,
  length_scale_milli: u16,
  noise_scale_milli: u16,
  noise_w_milli: u16,
  comma_pause_ms: u16,
  sentence_pause_ms: u16,
 ) -> AudioResult<u64> {
  let profile = TtsProfileSnapshot {
   character_id,
   engine: TtsEngineKind::Piper,
   voice_id,
   model_id,
   rate_milli,
   volume_milli,
   prosody: TtsProsodySnapshot {
    pitch_milli: pitch_milli.clamp(-550, 550),
    length_scale_milli: length_scale_milli.clamp(500, 1500),
    noise_scale_milli: noise_scale_milli.clamp(500, 900),
    noise_w_milli: noise_w_milli.clamp(600, 950),
    comma_pause_ms: comma_pause_ms.min(1500),
    sentence_pause_ms: sentence_pause_ms.min(2500),
   },
  };
  self.speak_with_profile(text, profile)
 }

 pub fn speak_with_profile(&mut self, text: String, profile: TtsProfileSnapshot) -> AudioResult<u64> {
  if text.trim().is_empty() || text.len() > 32_000 {
   return Err(AudioError::InvalidConfiguration("TTS text is empty or too long"));
  }
  profile.validate()?;
  let request_id = self.next_request_id;
  self.next_request_id = self.next_request_id.checked_add(1)
   .ok_or(AudioError::InvalidState("TTS request identifier exhausted"))?;
  let request = TtsRequest {
   request_id,
   turn_epoch: self.current_turn_epoch,
   character_id: profile.character_id.clone(),
   text,
   voice_id: profile.voice_id.clone(),
   model_id: profile.model_id.clone(),
   rate_milli: i32::from(profile.rate_milli),
   volume_milli: profile.volume_milli,
  };
  self.scheduler.as_ref()
   .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?
   .submit(request, profile, 0)?;
  self.requests.insert(request_id, RequestState {
   turn_epoch: self.current_turn_epoch,
   expected_frames: 0,
   submitted_frames: 0,
   reclaimed_frames: 0,
   started: false,
   cancelled: false,
   started_at: Instant::now(),
  });
  Ok(request_id)
 }

 pub fn set_muted(&mut self,muted:bool){self.muted=muted;}
 pub fn interrupt(&mut self)->AudioResult<u64>{self.advance_epoch()}
 pub fn poll(&mut self)->AudioResult<Vec<LocalVoiceEvent>>{self.poll_native()}
 pub fn current_turn_epoch(&self)->u64{self.current_turn_epoch}
 pub fn input_level(&self)->f32{self.input_level}
 pub fn is_speaking(&self)->bool{self.is_speaking_native()}
 pub fn is_closed(&self)->bool{self.device.is_none()||self.asr.is_none()||self.scheduler.is_none()}
 pub fn metrics(&self)->AudioResult<LocalVoiceMetrics>{
  let device=self.device.as_ref().ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
  let asr=self.asr.as_ref().ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?;
  let tts=self.scheduler.as_ref().ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?;
  Ok(LocalVoiceMetrics{turn_epoch:self.current_turn_epoch,is_speaking:self.is_speaking_native(),pending_frame_bytes:self.pending_bytes(),input_level:self.input_level,output_level:device.output_level(),device:device.metrics(),asr_inference:asr.inference_metrics(),asr_samples_ns:asr.inference_samples_ns(),tts:tts.metrics(),diagnostic_samples:device.diagnostic_ring(),input_device:device.input_endpoint.name.clone(),output_device:device.output_endpoint.name.clone()})
 }
 pub fn shutdown(&mut self){
  self.cancel_asr_draft();
  self.pending_frames.clear();self.submitted_frames.clear();self.requests.clear();self.active_asr_epoch=None;self.capture_tail.clear();
  if let Some(mut scheduler)=self.scheduler.take(){scheduler.shutdown();}
  let asr=self.asr.take();drop(asr);
  if let Some(device)=self.device.take(){device.stop();}
 }
    fn start_asr_turn(&mut self, epoch: u64) -> AudioResult<()> {
        if self.active_asr_epoch == Some(epoch) {
            return Ok(());
        }
        self.cancel_asr_draft();
        if let Some(previous) = self.active_asr_epoch.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(previous);
            }
        }
        self.asr.as_mut()
            .ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?
            .start_turn(epoch, self.vad_spec)?;
        self.active_asr_epoch = Some(epoch);
        Ok(())
    }

    fn start_asr_draft(&mut self, epoch: u64) -> AudioResult<()> {
        if self.pending_draft_id.is_some() {
            return Ok(());
        }
        let samples = self.vad.draft_snapshot();
        if samples.is_empty() {
            return Ok(());
        }
        let draft_id = self.asr.as_mut()
            .ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?
            .submit_draft(epoch, &samples)?;
        self.pending_draft_id = Some(draft_id);
        self.completed_draft = None;
        Ok(())
    }

    fn cancel_asr_draft(&mut self) {
        if let Some(draft_id) = self.pending_draft_id.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_draft(draft_id);
            }
        }
        self.completed_draft = None;
    }

    fn advance_turn_for_barge_in(&mut self, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<u64> {
        let next = self.current_turn_epoch.checked_add(1)
            .ok_or(AudioError::InvalidState("voice turn epoch exhausted"))?;
        self.cancel_asr_draft();
        if let Some(previous) = self.active_asr_epoch.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(previous);
            }
        }
        self.scheduler.as_ref()
            .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?
            .begin_turn(next)?;
        let device = self.device.as_ref()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        device.begin_playback_turn(next);
        device.diagnostics_handle().mark_barge_in_started();
        self.vad.advance_turn_epoch(next);
        let old_epoch = self.current_turn_epoch;
        self.current_turn_epoch = next;
        // The interrupting sentence started before this point: keep the buffered samples and
        // still accept microphone frames stamped with the old epoch.
        self.barge_source_epoch = Some(old_epoch);
        self.input_resampler.carry_turn_epoch(next);
        self.tail_epoch = Some(next);
        for state in self.requests.values_mut() {
            if state.turn_epoch == old_epoch {
                state.cancelled = true;
            }
        }
        self.pending_frames.retain(|frame| frame.turn_epoch == next);
        self.requests.retain(|_, state| {
            !(state.cancelled && state.reclaimed_frames >= state.submitted_frames)
        });
        self.start_asr_turn(next)?;
        events.push(LocalVoiceEvent::new("playback_interrupted", next));
        Ok(next)
    }

    fn process_capture_frame(
        &mut self,
        frame: &AudioFrame,
        events: &mut Vec<LocalVoiceEvent>,
    ) -> AudioResult<()> {
        if frame.metadata.turn_epoch < self.current_turn_epoch
            && self.barge_source_epoch != Some(frame.metadata.turn_epoch)
        {
            return Ok(());
        }
        if frame.metadata.turn_epoch > self.current_turn_epoch {
            self.cancel_asr_draft();
            self.current_turn_epoch = frame.metadata.turn_epoch;
            self.capture_tail.clear();
            self.tail_epoch = None;
            if let Some(active) = self.active_asr_epoch.take() {
                if let Some(asr) = self.asr.as_mut() {
                    let _ = asr.cancel_turn(active);
                }
            }
        }

        let source = frame.buffer.f32()?;
        let source_frames = frame.frame_count();
        let mut mono_buffer = AudioBuffer::new(SampleFormat::F32, source_frames);
        mix_to_mono(source, frame.spec.channels(), mono_buffer.f32_capacity_mut()?)?;
        if (self.mic_gain - 1.0).abs() > f32::EPSILON {
            for sample in mono_buffer.f32_capacity_mut()?.iter_mut().take(source_frames) {
                *sample = (*sample * self.mic_gain).clamp(-1.0, 1.0);
            }
        }
        mono_buffer.set_valid_samples(source_frames)?;
        if source_frames > 0 {
            let mut sum_squares = 0.0f64;
            for sample in mono_buffer.f32()?.iter().take(source_frames) {
                let value = f64::from(*sample);
                sum_squares += value * value;
            }
            self.input_level = (sum_squares / source_frames as f64).sqrt().clamp(0.0, 1.0) as f32;
        } else {
            self.input_level = 0.0;
        }
        let metadata = FrameMetadata { turn_epoch: self.current_turn_epoch, ..frame.metadata };
        let mono_frame = AudioFrame::new(self.mono_input_spec, metadata, mono_buffer)?;

        let capacity = resampled_frame_count(
            source_frames, self.mono_input_spec.sample_rate_hz(), VAD_RATE,
        )?.saturating_add(8);
        let output = AudioBuffer::new(SampleFormat::F32, capacity);
        let resampled = self.input_resampler.process_frame(&mono_frame, output)?;
        let epoch = resampled.metadata.turn_epoch;
        let first_sample_index = resampled.metadata.first_sample_index;
        let samples = resampled.buffer.f32()?;

        if self.tail_epoch != Some(epoch) {
            self.capture_tail.clear();
            self.tail_epoch = Some(epoch);
            self.tail_next_sample_index = first_sample_index;
        } else if self.tail_next_sample_index.saturating_add(self.capture_tail.len() as u64) != first_sample_index {
            self.capture_tail.clear();
            self.tail_next_sample_index = first_sample_index;
        }
        self.capture_tail.extend(samples.iter().copied());

        while self.capture_tail.len() >= VAD_BLOCK {
            let block: Vec<f32> = self.capture_tail.drain(..VAD_BLOCK).collect();
            let block_start = self.tail_next_sample_index;
            self.tail_next_sample_index = self.tail_next_sample_index.saturating_add(VAD_BLOCK as u64);
            // A barge-in inside this loop moves the remaining blocks to the new turn.
            self.process_vad_block(&block, block_start, self.current_turn_epoch, events)?;
        }
        Ok(())
    }

    fn process_vad_block(
        &mut self,
        samples: &[f32],
        first_sample_index: u64,
        epoch: u64,
        events: &mut Vec<LocalVoiceEvent>,
    ) -> AudioResult<()> {
        let device = self.device.as_ref()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        let speaking = device.playback.outstanding() > 0
            || self.scheduler.as_ref().is_some_and(|scheduler| !scheduler.is_idle());
        let output_level = device.output_level();
        if self.muted || (speaking && !self.barge_in_enabled) {
            return Ok(());
        }

        self.vad.set_playback_reference(speaking, output_level);
        let mut buffer = AudioBuffer::new(SampleFormat::F32, VAD_BLOCK);
        buffer.f32_capacity_mut()?.copy_from_slice(samples);
        buffer.set_valid_samples(VAD_BLOCK)?;
        let frame = AudioFrame::new(self.vad_spec, FrameMetadata {
            sequence: self.next_vad_sequence,
            first_sample_index,
            captured_at_ns: 0,
            turn_epoch: epoch,
        }, buffer)?;
        self.next_vad_sequence = self.next_vad_sequence.saturating_add(1);

        let vad_result = self.vad.process(&frame)?;
        if let Some(paused) = self.vad.take_pause_transition() {
            if paused {
                match self.start_asr_draft(epoch) {
                    Ok(()) | Err(AudioError::QueueFull) => {}
                    Err(error) => events.push(LocalVoiceEvent::error(
                        "asr_draft", "draft_unavailable", error.to_string(), epoch,
                    )),
                }
            } else {
                self.cancel_asr_draft();
            }
        }
        if self.vad.take_rejected_segment() {
            self.cancel_asr_draft();
            if let Some(active) = self.active_asr_epoch.take() {
                if let Some(asr) = self.asr.as_mut() {
                    let _ = asr.cancel_turn(active);
                }
            }
        }
        match vad_result {
            VadResult::SpeechStarted { .. } => {
                self.start_asr_turn(epoch)?;
                events.push(LocalVoiceEvent::new("speech_started", epoch));
            }
            VadResult::SpeechBargeIn { .. } => {
                let next = self.advance_turn_for_barge_in(events)?;
                events.push(LocalVoiceEvent::new("speech_started", next));
            }
            VadResult::SpeechEnded { .. } => {
                self.finish_asr_turn(epoch, events)?;
                events.push(LocalVoiceEvent::new("speech_ended", epoch));
            }
            VadResult::SpeechOngoing | VadResult::Silence => {}
        }
        Ok(())
    }

    fn finish_asr_turn(&mut self, epoch: u64, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<()> {
        // Drain a draft that may have completed on the endpoint block itself.
        self.poll_asr(events)?;
        if self.active_asr_epoch != Some(epoch) {
            self.start_asr_turn(epoch)?;
        }
        if let Some((completed_id, text)) = self.completed_draft.take() {
            if self.pending_draft_id == Some(completed_id) {
                self.pending_draft_id = None;
                if let Some(asr) = self.asr.as_mut() {
                    let _ = asr.cancel_turn(epoch);
                }
                self.active_asr_epoch = None;
                let mut event = LocalVoiceEvent::new("transcript_final", epoch);
                event.text = Some(text);
                events.push(event);
                return Ok(());
            }
        }
        self.cancel_asr_draft();
        let Some(samples) = self.vad.last_segment() else {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(epoch);
            }
            self.active_asr_epoch = None;
            return Ok(());
        };
        let mut buffer = AudioBuffer::new(SampleFormat::F32, samples.len());
        buffer.f32_capacity_mut()?.copy_from_slice(samples);
        buffer.set_valid_samples(samples.len())?;
        let frame = AudioFrame::new(self.vad_spec, FrameMetadata {
            sequence: self.next_vad_sequence,
            first_sample_index: 0,
            captured_at_ns: 0,
            turn_epoch: epoch,
        }, buffer)?;
        self.next_vad_sequence = self.next_vad_sequence.saturating_add(1);
        let asr = self.asr.as_mut()
            .ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?;
        asr.submit(frame)?;
        // BUG-058: a full ASR queue defers the finish (samples stay buffered in the engine) and
        // poll_capture retries it; the utterance is neither dropped nor merged into the next one.
        if !finish_or_defer(&mut self.pending_asr_finish, epoch, || asr.finish_turn(epoch))? {
            return Ok(());
        }
        self.active_asr_epoch = None;
        let mut event = LocalVoiceEvent::new("asr_submitted", epoch);
        event.message = Some(format!("{} samples", samples.len()));
        events.push(event);
        Ok(())
    }

    fn poll_capture(&mut self, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<()> {
        if let Some(epoch) = self.pending_asr_finish {
            let active = self.active_asr_epoch;
            let asr = self.asr.as_mut();
            let accepted = retry_pending_finish(&mut self.pending_asr_finish, active, || match asr {
                Some(asr) => asr.finish_turn(epoch),
                None => Err(AudioError::InvalidState("Local ASR runtime is closed")),
            })?;
            if accepted {
                self.active_asr_epoch = None;
                events.push(LocalVoiceEvent::new("asr_submitted", epoch));
            }
            if self.pending_asr_finish.is_some() {
                // Backpressure: leave capture frames queued until the ASR accepts the utterance.
                return Ok(());
            }
        }
        let mut processed = 0usize;
        while processed < MAX_CAPTURE_FRAMES_PER_POLL {
            let frame = match self.device.as_mut() {
                Some(device) => device.capture.try_read(),
                None => None,
            };
            let Some(frame) = frame else { break; };
            let result = self.process_capture_frame(&frame, events);
            if let Some(device) = self.device.as_mut() {
                let _ = device.capture.recycle(frame);
            }
            result?;
            processed += 1;
        }
        if let Some(device) = self.device.as_ref() {
            for event in device.drain_device_events() {
                match event {
                    RuntimeEvent::DeviceLost { input, device_id } => {
                        let mut item = LocalVoiceEvent::new("device_lost", self.current_turn_epoch);
                        item.code = Some(if input { "input_device_lost" } else { "output_device_lost" }.to_owned());
                        item.message = Some(device_id);
                        events.push(item);
                    }
                    RuntimeEvent::Error { operation, message } => {
                        events.push(LocalVoiceEvent::error(operation, "device_error", message, self.current_turn_epoch));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn poll_asr(&mut self, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<()> {
        let Some(asr) = self.asr.as_mut() else { return Ok(()); };
        for event in asr.drain_events()? {
            match event {
                RuntimeEvent::TranscriptFinal { turn_epoch, text } => {
                    if turn_epoch == self.current_turn_epoch {
                        let mut item = LocalVoiceEvent::new("transcript_final", turn_epoch);
                        item.text = Some(text);
                        events.push(item);
                    }
                }
                RuntimeEvent::TranscriptDraft { draft_id, turn_epoch, text } => {
                    if draft_event_matches(self.pending_draft_id, self.current_turn_epoch, draft_id, turn_epoch) {
                        self.completed_draft = Some((draft_id, text));
                    }
                }
                RuntimeEvent::AsrDraftError { draft_id, turn_epoch, .. } => {
                    if turn_epoch == self.current_turn_epoch
                        && self.pending_draft_id == Some(draft_id)
                    {
                        self.pending_draft_id = None;
                        self.completed_draft = None;
                    }
                }
                RuntimeEvent::TranscriptPartial { turn_epoch, text } => {
                    if turn_epoch == self.current_turn_epoch {
                        let mut item = LocalVoiceEvent::new("transcript_partial", turn_epoch);
                        item.text = Some(text);
                        events.push(item);
                    }
                }
                RuntimeEvent::AsrError { turn_epoch, code, message } => {
                    if turn_epoch == self.current_turn_epoch {
                        let mut item = LocalVoiceEvent::new("asr_error", turn_epoch);
                        item.code = Some(code);
                        item.message = Some(message);
                        events.push(item);
                    }
                }
                RuntimeEvent::Error { operation, message } => {
                    events.push(LocalVoiceEvent::error(operation, "asr_runtime_error", message, self.current_turn_epoch));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn poll_tts(&mut self, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<()> {
        let Some(scheduler) = self.scheduler.as_ref() else { return Ok(()); };
        for event in scheduler.poll_events(64) {
            match event {
                TtsEvent::SynthesisReady { request_id, turn_epoch, frames, .. } => {
                    if turn_epoch != self.current_turn_epoch {
                        continue;
                    }
                    let expected_frames = frames.iter().map(AudioFrame::frame_count).sum::<usize>();
                    let incoming_bytes = frames.iter().fold(0usize, |total, frame| {
                        total.saturating_add(frame.buffer.valid_samples().saturating_mul(4))
                    });
                    if self.pending_bytes().saturating_add(incoming_bytes) > MAX_PENDING_FRAME_BYTES {
                        self.requests.remove(&request_id);
                        events.push(LocalVoiceEvent::error(
                            "tts_queue", "pending_audio_limit",
                            "Native TTS pending audio exceeded its 64 MiB bound", turn_epoch,
                        ));
                        continue;
                    }
                    if let Some(state) = self.requests.get_mut(&request_id) {
                        state.expected_frames = expected_frames;
                    } else {
                        self.requests.insert(request_id, RequestState {
                            turn_epoch,
                            expected_frames,
                            submitted_frames: 0,
                            reclaimed_frames: 0,
                            started: false,
                            cancelled: false,
                            started_at: Instant::now(),
                        });
                    }
                    for frame in frames {
                        self.pending_frames.push_back(PendingFrame { request_id, turn_epoch, frame });
                    }
                }
                TtsEvent::SynthesisFailed { request_id, turn_epoch, message } => {
                    self.requests.remove(&request_id);
                    let mut item = LocalVoiceEvent::error("tts_synthesis", "tts_synthesis_failed", message, turn_epoch);
                    item.request_id = Some(request_id);
                    events.push(item);
                }
                TtsEvent::SynthesisCancelled { request_id, turn_epoch } => {
                    let remove = if let Some(state) = self.requests.get_mut(&request_id) {
                        state.cancelled = true;
                        state.reclaimed_frames >= state.submitted_frames
                    } else {
                        false
                    };
                    if remove {
                        self.requests.remove(&request_id);
                    }
                    let mut item = LocalVoiceEvent::new("synthesis_cancelled", turn_epoch);
                    item.request_id = Some(request_id);
                    events.push(item);
                }
            }
        }
        Ok(())
    }

    fn pump_playback(&mut self, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<()> {
        let device = self.device.as_mut()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        let mut attempts = 0usize;
        while attempts < 64 {
            let Some(pending) = self.pending_frames.pop_front() else { break; };
            if pending.turn_epoch != self.current_turn_epoch {
                attempts += 1;
                continue;
            }
            let started_at = self.requests.get(&pending.request_id)
                .filter(|state| state.turn_epoch == pending.turn_epoch)
                .map(|state| state.started_at);
            let frame_count = pending.frame.frame_count();
            match device.try_submit_tts_frame_at(pending.frame, started_at) {
                Ok(()) => {
                    let mut announce_start = false;
                    if let Some(state) = self.requests.get_mut(&pending.request_id) {
                        state.submitted_frames = state.submitted_frames.saturating_add(frame_count);
                        if !state.started && !state.cancelled {
                            state.started = true;
                            announce_start = true;
                        }
                    }
                    if announce_start {
                        let mut item = LocalVoiceEvent::new("playback_started", pending.turn_epoch);
                        item.request_id = Some(pending.request_id);
                        events.push(item);
                    }
                    self.submitted_frames.push_back(SubmittedFrame {
                        request_id: pending.request_id,
                        turn_epoch: pending.turn_epoch,
                        frame_count,
                    });
                }
                Err((AudioError::QueueFull, frame)) => {
                    self.pending_frames.push_front(PendingFrame {
                        request_id: pending.request_id,
                        turn_epoch: pending.turn_epoch,
                        frame,
                    });
                    break;
                }
                Err((error, _frame)) => {
                    let mut item = LocalVoiceEvent::error("tts_playback", "playback_submit_failed", error.to_string(), pending.turn_epoch);
                    item.request_id = Some(pending.request_id);
                    events.push(item);
                    // The request can never finish now: drop it and its remaining audio.
                    self.requests.remove(&pending.request_id);
                    self.pending_frames.retain(|frame| frame.request_id != pending.request_id);
                }
            }
            attempts += 1;
        }
        Ok(())
    }

    fn reclaim_playback(&mut self, events: &mut Vec<LocalVoiceEvent>) -> AudioResult<()> {
        let device = self.device.as_mut()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        let mut reclaimed = Vec::<AudioBuffer>::new();
        device.reclaim_playback(&mut reclaimed);
        for _buffer in reclaimed {
            let Some(meta) = self.submitted_frames.pop_front() else { break; };
            let mut finished = false;
            let mut remove = false;
            if let Some(state) = self.requests.get_mut(&meta.request_id) {
                if state.turn_epoch == meta.turn_epoch {
                    state.reclaimed_frames = state.reclaimed_frames.saturating_add(meta.frame_count);
                    finished = !state.cancelled
                        && state.expected_frames > 0
                        && state.reclaimed_frames >= state.expected_frames;
                    remove = state.cancelled && state.reclaimed_frames >= state.submitted_frames;
                }
            }
            if finished {
                let mut item = LocalVoiceEvent::new("playback_finished", meta.turn_epoch);
                item.request_id = Some(meta.request_id);
                events.push(item);
                remove = true;
            }
            if remove {
                self.requests.remove(&meta.request_id);
            }
        }
        Ok(())
    }

    fn poll_native(&mut self) -> AudioResult<Vec<LocalVoiceEvent>> {
        let mut events = Vec::new();
        self.poll_capture(&mut events)?;
        self.poll_asr(&mut events)?;
        self.poll_tts(&mut events)?;
        self.pump_playback(&mut events)?;
        self.reclaim_playback(&mut events)?;
        Ok(events)
    }

    fn advance_epoch(&mut self) -> AudioResult<u64> {
        let old = self.current_turn_epoch;
        let next = old.checked_add(1)
            .ok_or(AudioError::InvalidState("voice turn epoch exhausted"))?;
        self.cancel_asr_draft();
        if let Some(active) = self.active_asr_epoch.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(active);
            }
        }
        self.scheduler.as_ref()
            .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?
            .begin_turn(next)?;
        let device = self.device.as_ref()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        device.begin_playback_turn(next);
        self.vad.advance_turn_epoch(next);
        self.current_turn_epoch = next;
        self.barge_source_epoch = None;
        self.capture_tail.clear();
        self.tail_epoch = Some(next);
        for state in self.requests.values_mut() {
            if state.turn_epoch == old {
                state.cancelled = true;
            }
        }
        self.pending_frames.retain(|frame| frame.turn_epoch == next);
        self.requests.retain(|_, state| {
            !(state.cancelled && state.reclaimed_frames >= state.submitted_frames)
        });
        Ok(next)
    }

    fn is_speaking_native(&self) -> bool {
        !self.pending_frames.is_empty()
            || !self.submitted_frames.is_empty()
            || self.device.as_ref().is_some_and(|device| device.playback.outstanding() > 0)
            || self.scheduler.as_ref().is_some_and(|scheduler| !scheduler.is_idle())
    }

    fn pending_bytes(&self) -> usize {
        self.pending_frames.iter().fold(0usize, |total, pending| {
            total.saturating_add(pending.frame.buffer.valid_samples().saturating_mul(4))
        })
    }
}
impl Drop for LocalVoiceRuntime{fn drop(&mut self){self.shutdown();}}
fn draft_event_matches(
    pending_draft_id: Option<u64>,
    current_turn_epoch: u64,
    draft_id: u64,
    event_turn_epoch: u64,
) -> bool {
    pending_draft_id == Some(draft_id) && current_turn_epoch == event_turn_epoch
}

/// Ok(true): ASR accepted the finish. Ok(false): queue full, finish deferred for `epoch`.
fn finish_or_defer(
    pending: &mut Option<u64>,
    epoch: u64,
    finish: impl FnOnce() -> AudioResult<()>,
) -> AudioResult<bool> {
    match finish() {
        Ok(()) => {
            *pending = None;
            Ok(true)
        }
        Err(AudioError::QueueFull) => {
            *pending = Some(epoch);
            Ok(false)
        }
        Err(error) => {
            *pending = None;
            Err(error)
        }
    }
}

/// Retries a deferred finish. A pending finish whose epoch is no longer the active ASR epoch
/// (cancel, barge-in, reset) is discarded so nothing leaks into a newer epoch.
fn retry_pending_finish(
    pending: &mut Option<u64>,
    active: Option<u64>,
    finish: impl FnOnce() -> AudioResult<()>,
) -> AudioResult<bool> {
    let Some(epoch) = *pending else { return Ok(false); };
    if active != Some(epoch) {
        *pending = None;
        return Ok(false);
    }
    finish_or_defer(pending, epoch, finish)
}

#[cfg(test)]
mod speculative_draft_tests {
    use super::draft_event_matches;

    #[test]
    fn only_the_current_unrevoked_draft_can_be_promoted() {
        assert!(draft_event_matches(Some(9), 4, 9, 4));
        assert!(!draft_event_matches(None, 4, 9, 4), "resume/cancel discards late results");
        assert!(!draft_event_matches(Some(10), 4, 9, 4), "older draft ids are stale");
        assert!(!draft_event_matches(Some(9), 5, 9, 4), "older turns are stale");
    }
}

#[cfg(test)]
mod pending_finish_tests {
    use super::*;

    #[test]
    fn queue_full_defers_then_retry_delivers_exactly_once() {
        let mut pending = None;
        assert!(!finish_or_defer(&mut pending, 7, || Err(AudioError::QueueFull)).unwrap());
        assert_eq!(pending, Some(7));
        let mut calls = 0;
        assert!(!retry_pending_finish(&mut pending, Some(7), || { calls += 1; Err(AudioError::QueueFull) }).unwrap());
        assert_eq!(pending, Some(7));
        assert!(retry_pending_finish(&mut pending, Some(7), || { calls += 1; Ok(()) }).unwrap());
        assert_eq!((pending, calls), (None, 2));
        assert!(!retry_pending_finish(&mut pending, Some(7), || panic!("no pending finish")).unwrap());
    }

    #[test]
    fn epoch_change_discards_the_pending_finish() {
        let mut pending = Some(7);
        assert!(!retry_pending_finish(&mut pending, Some(8), || panic!("must not finish a stale epoch")).unwrap());
        assert_eq!(pending, None);
        let mut pending = Some(7);
        assert!(!retry_pending_finish(&mut pending, None, || panic!("cancelled")).unwrap());
        assert_eq!(pending, None);
    }

    #[test]
    fn real_errors_are_propagated_and_clear_the_pending_state() {
        let mut pending = Some(3);
        let err = finish_or_defer(&mut pending, 3, || Err(AudioError::EngineFailure("x".into())));
        assert!(err.is_err());
        assert_eq!(pending, None);
    }
}

#[cfg(test)]
mod tests{
 use super::*;
 fn valid_config()->LocalVoiceConfig{LocalVoiceConfig{asr_host_path:PathBuf::from("host.exe"),asr_model_path:PathBuf::from("model.onnx"),asr_tokens_path:PathBuf::from("tokens.txt"),piper_path:PathBuf::from("piper.exe"),default_voice_model:PathBuf::from("voice.onnx"),temp_dir:PathBuf::from("tmp"),input_device:String::new(),output_device:String::new(),sensitivity:100,barge_in_enabled:true,mic_gain:1.0,asr_threads:4,asr_timeout_seconds:30,tts_timeout_seconds:120,initial_turn_epoch:1}}
 #[test]fn local_voice_config_accepts_bounded_defaults(){assert!(valid_config().validate().is_ok());}
 #[test]fn non_piper_voice_backends_do_not_require_piper_paths(){let mut c=valid_config();c.piper_path=PathBuf::new();c.default_voice_model=PathBuf::new();c.temp_dir=PathBuf::new();assert!(c.validate_common().is_ok());assert!(c.validate().is_err());}
 #[test]fn local_voice_config_rejects_invalid_epoch_threads_sensitivity_and_timeouts(){let mut c=valid_config();c.initial_turn_epoch=0;assert!(c.validate().is_err());c=valid_config();c.asr_threads=0;assert!(c.validate().is_err());c=valid_config();c.sensitivity=201;assert!(c.validate().is_err());c=valid_config();c.asr_timeout_seconds=4;assert!(c.validate().is_err());c=valid_config();c.tts_timeout_seconds=121;assert!(c.validate().is_err());}
 #[test]fn local_voice_config_rejects_missing_process_paths(){let mut c=valid_config();c.asr_tokens_path=PathBuf::new();assert!(c.validate().is_err());}
}
