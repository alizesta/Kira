//! Foundational contracts and bounded audio-buffer primitives for Kira.
mod audio;
mod buffer;
mod config;
mod contracts;
mod error;
mod events;
mod lifecycle;
mod devices;
pub use audio::{AudioBuffer, AudioFrame, AudioSpec, FrameMetadata, SampleClock, SampleFormat};
pub use buffer::{create_buffer_pool, BufferPoolAcquire, BufferPoolReturn, QueueMetrics, SpscQueue, SpscConsumer, SpscProducer};
pub use config::{OverflowPolicy, RuntimeConfig, UnderrunPolicy};
pub use contracts::{AsrEngine, CaptureDevice, PlaybackDevice, ProviderTransport, Resampler, TtsEngine, VadEngine, VadResult};
pub use error::{AudioError, AudioResult};
pub use events::{RuntimeCommand, RuntimeEvent, RuntimeRoute, TtsRequest};
pub use lifecycle::RuntimeState;

pub use devices::{enumerate_devices, AudioDeviceRuntime, CaptureReceiver, DeviceDescriptor, DeviceMetrics, DeviceMonitor, EndpointDirection, EndpointId, PlaybackSender};
