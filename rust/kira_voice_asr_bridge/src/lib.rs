#![cfg(feature = "python-extension")]

use kira_voice_runtime::{
    AsrEngine, AudioBuffer, AudioFrame, AudioSpec, FrameMetadata, RuntimeEvent,
    SampleFormat, SherpaAsrConfig, SherpaAsrEngine, SpeechEvent, TurnHoldBuffer, TurnHoldConfig,
    VadConfig, VadSegmenter as RustVadSegmenter,
};
use pyo3::{exceptions::{PyRuntimeError, PyValueError}, prelude::*, types::PyDict};
use std::time::Duration;

#[pyclass(name = "SherpaAsrEngine")]
struct PySherpaAsrEngine {
    engine: Option<SherpaAsrEngine>,
    sequence: u64,
    next_sample_index: u64,
    active_epoch: Option<u64>,
}

#[pymethods]
impl PySherpaAsrEngine {
    #[new]
    #[pyo3(signature = (host_path, model_path, tokens_path, threads=4, timeout_seconds=30))]
    fn new(
        py: Python<'_>,
        host_path: String,
        model_path: String,
        tokens_path: String,
        threads: u8,
        timeout_seconds: u64,
    ) -> PyResult<Self> {
        let config = SherpaAsrConfig::new(
            host_path,
            model_path,
            tokens_path,
            threads,
            Duration::from_secs(timeout_seconds),
        ).map_err(|error| PyValueError::new_err(error.to_string()))?;
        let mut engine = SherpaAsrEngine::new(config)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        py.detach(|| engine.warmup())
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        Ok(Self {
            engine: Some(engine),
            sequence: 0,
            next_sample_index: 0,
            active_epoch: None,
        })
    }

    fn start_turn(&mut self, turn_epoch: u64) -> PyResult<()> {
        if self.active_epoch.is_some() {
            return Err(PyRuntimeError::new_err("an ASR turn is already active"));
        }
        let spec = AudioSpec::new(16_000, 1, SampleFormat::F32)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.engine.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("ASR engine is closed"))?
            .start_turn(turn_epoch, spec)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        self.sequence = 0;
        self.next_sample_index = 0;
        self.active_epoch = Some(turn_epoch);
        Ok(())
    }

    fn submit(&mut self, turn_epoch: u64, samples: Vec<f32>) -> PyResult<()> {
        if self.active_epoch != Some(turn_epoch) {
            return Err(PyRuntimeError::new_err("audio chunk does not match the active ASR turn"));
        }
        if samples.is_empty() {
            return Ok(());
        }
        if samples.len() > 400_000 {
            return Err(PyValueError::new_err("ASR utterance exceeds the 25-second sample limit"));
        }
        let count = u64::try_from(samples.len())
            .map_err(|_| PyValueError::new_err("audio chunk exceeds the sample clock range"))?;
        let next_index = self.next_sample_index.checked_add(count)
            .ok_or_else(|| PyValueError::new_err("ASR sample clock overflow"))?;
        let next_sequence = self.sequence.checked_add(1)
            .ok_or_else(|| PyValueError::new_err("ASR frame sequence overflow"))?;
        let spec = AudioSpec::new(16_000, 1, SampleFormat::F32)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let mut buffer = AudioBuffer::new(SampleFormat::F32, samples.len());
        buffer.f32_capacity_mut()
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?
            .copy_from_slice(&samples);
        buffer.set_valid_samples(samples.len())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let metadata = FrameMetadata {
            sequence: self.sequence,
            first_sample_index: self.next_sample_index,
            captured_at_ns: 0,
            turn_epoch,
        };
        let frame = AudioFrame::new(spec, metadata, buffer)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.engine.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("ASR engine is closed"))?
            .submit(frame)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        self.sequence = next_sequence;
        self.next_sample_index = next_index;
        Ok(())
    }

    fn finish_turn(&mut self, turn_epoch: u64) -> PyResult<()> {
        if self.active_epoch != Some(turn_epoch) {
            return Err(PyRuntimeError::new_err("finish_turn epoch does not match the active ASR turn"));
        }
        self.engine.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("ASR engine is closed"))?
            .finish_turn(turn_epoch)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        self.active_epoch = None;
        Ok(())
    }

    fn cancel_turn(&mut self, turn_epoch: u64) -> PyResult<()> {
        if self.active_epoch == Some(turn_epoch) {
            self.active_epoch = None;
        }
        self.engine.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("ASR engine is closed"))?
            .cancel_turn(turn_epoch)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))
    }

    fn poll_events(&mut self, py: Python<'_>) -> PyResult<Vec<Py<PyDict>>> {
        let events = self.engine.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("ASR engine is closed"))?
            .drain_events()
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        let mut output = Vec::with_capacity(events.len());
        for event in events {
            let dict = PyDict::new(py);
            match event {
                RuntimeEvent::TranscriptFinal { turn_epoch, text } => {
                    dict.set_item("type", "transcript_final")?;
                    dict.set_item("turn_epoch", turn_epoch)?;
                    dict.set_item("text", text)?;
                }
                RuntimeEvent::AsrError { turn_epoch, code, message } => {
                    dict.set_item("type", "error")?;
                    dict.set_item("turn_epoch", turn_epoch)?;
                    dict.set_item("code", code)?;
                    dict.set_item("message", message)?;
                }
                _ => continue,
            }
            output.push(dict.unbind());
        }
        Ok(output)
    }

    fn metrics(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let engine = self.engine.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("ASR engine is closed"))?;
        let metrics = engine.inference_metrics();
        let dict = PyDict::new(py);
        dict.set_item("inference_samples", metrics.samples)?;
        dict.set_item("inference_p50_ns", metrics.p50_ns)?;
        dict.set_item("inference_p95_ns", metrics.p95_ns)?;
        dict.set_item("inference_p99_ns", metrics.p99_ns)?;
        dict.set_item("inference_max_ns", metrics.max_ns)?;
        dict.set_item("inference_samples_ns", engine.inference_samples_ns())?;
        Ok(dict.unbind())
    }

    fn close(&mut self, py: Python<'_>) {
        if let Some(mut engine) = self.engine.take() {
            if let Some(epoch) = self.active_epoch.take() {
                let _ = engine.cancel_turn(epoch);
            }
            py.detach(move || drop(engine));
        }
    }

    fn is_closed(&self) -> bool {
        self.engine.is_none()
    }
}



#[pyclass(name = "VadSegmenter")]
struct PyVadSegmenter {
    inner: RustVadSegmenter,
}

#[pymethods]
impl PyVadSegmenter {
    #[new]
    #[pyo3(signature = (sensitivity=100, noise_reduction_enabled=false))]
    fn new(sensitivity: u16, noise_reduction_enabled: bool) -> PyResult<Self> {
        let config = VadConfig {
            sensitivity,
            noise_reduction_enabled,
            ..VadConfig::default()
        };
        let inner = RustVadSegmenter::new(config)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        Ok(Self { inner })
    }

    #[getter]
    fn speaking(&self) -> bool { self.inner.is_speaking() }

    #[getter]
    fn block(&self) -> usize { self.inner.block_samples() }

    #[getter]
    fn captured_samples(&self) -> usize { self.inner.captured_samples() }

    fn calibrate(&mut self, samples: Vec<f32>) -> PyResult<bool> {
        self.inner.calibrate(&samples)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    fn feed(
        &mut self,
        samples: Vec<f32>,
        kira_speaking: bool,
        kira_level: f32,
    ) -> PyResult<Vec<(String, Vec<f32>)>> {
        let event = self.inner.feed(&samples, kira_speaking, kira_level)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let Some(event) = event else { return Ok(Vec::new()); };
        let converted = match event {
            SpeechEvent::Started { barge_in: true } => ("barge".to_owned(), Vec::new()),
            SpeechEvent::Started { barge_in: false } => ("start".to_owned(), Vec::new()),
            SpeechEvent::Segment { samples, .. } => ("segment".to_owned(), samples.to_vec()),
            SpeechEvent::RejectedNoise => ("noise".to_owned(), Vec::new()),
        };
        Ok(vec![converted])
    }

    fn snapshot(&self) -> Vec<f32> { self.inner.snapshot() }

    fn reset(&mut self) { self.inner.reset(); }
}

#[pyclass(name = "TurnHoldBuffer")]
struct PyTurnHoldBuffer {
    inner: TurnHoldBuffer,
}

#[pymethods]
impl PyTurnHoldBuffer {
    #[new]
    #[pyo3(signature = (max_hold_seconds=40))]
    fn new(max_hold_seconds: u64) -> PyResult<Self> {
        if !(1..=120).contains(&max_hold_seconds) {
            return Err(PyValueError::new_err("max_hold_seconds must be between 1 and 120"));
        }
        Ok(Self {
            inner: TurnHoldBuffer::new(TurnHoldConfig {
                max_hold: Duration::from_secs(max_hold_seconds),
            }),
        })
    }

    fn push_segment(&mut self, text: &str) -> String {
        self.inner.push_segment(text, std::time::Instant::now());
        self.inner.pending().to_owned()
    }

    fn pending(&self) -> String {
        self.inner.pending().to_owned()
    }

    fn is_due(&self) -> bool {
        self.inner.is_due(std::time::Instant::now())
    }

    fn take_due(&mut self) -> Option<String> {
        self.inner.take_due(std::time::Instant::now())
    }

    fn flush(&mut self) -> Option<String> {
        self.inner.flush()
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

#[pymodule]
fn kira_voice_asr_bridge(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PySherpaAsrEngine>()?;
    module.add_class::<PyVadSegmenter>()?;
    module.add_class::<PyTurnHoldBuffer>()?;
    Ok(())
}
