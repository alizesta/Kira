//! Host adapter for the application-owned live Voice transport port.
use kira_app::voice::{
    GeminiLiveConfig, LiveVoiceTransport, LiveVoiceTransportFactory, VoiceError,
};
use kira_voice_live_bridge::GeminiLiveTransport;

pub struct HostGeminiLiveTransportFactory;

struct HostGeminiLiveTransport(GeminiLiveTransport);

impl LiveVoiceTransport for HostGeminiLiveTransport {
    fn send_video_frame(&self, jpeg: &[u8]) -> bool {
        self.0.send_video_frame(jpeg)
    }

    fn clear_video_frame(&self) {
        self.0.clear_video_frame();
    }

    fn drain_events(&self) -> Vec<String> {
        self.0.drain_events()
    }

    fn interrupt(&self) -> Result<u64, VoiceError> {
        self.0
            .interrupt()
            .map_err(|_| VoiceError::LiveOperationFailed)
    }

    fn output_level(&self) -> f32 {
        self.0.output_level()
    }

    fn is_stopped(&self) -> bool {
        self.0.is_stopped()
    }
}

impl LiveVoiceTransportFactory for HostGeminiLiveTransportFactory {
    fn start(&self, config: GeminiLiveConfig) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
        let transport = GeminiLiveTransport::start(
            config.api_key,
            config.setup_payload,
            config.input_device,
            config.output_device,
            config.mic_gain,
            config.output_gain,
        )
        .map_err(|_| VoiceError::LiveInitializationFailed)?;
        Ok(Box::new(HostGeminiLiveTransport(transport)))
    }
}
