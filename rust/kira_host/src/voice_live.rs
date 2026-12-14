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
    fn start(&self, mut config: GeminiLiveConfig) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
        // Move the credential directly into the bridge's zeroizing owner. The
        // config's Drop then clears any credential not transferred successfully.
        let api_key = std::mem::take(&mut config.api_key);
        let setup_payload = std::mem::take(&mut config.setup_payload);
        let input_device = std::mem::take(&mut config.input_device);
        let output_device = std::mem::take(&mut config.output_device);
        let transport = GeminiLiveTransport::start(
            api_key,
            setup_payload,
            input_device,
            output_device,
            config.mic_gain,
            config.output_gain,
        )
        .map_err(|_| VoiceError::LiveInitializationFailed)?;
        Ok(Box::new(HostGeminiLiveTransport(transport)))
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use kira_app::voice::GeminiLiveConfig;

    #[test]
    fn bridge_initialization_failure_is_mapped_to_the_safe_voice_error() {
        let result = HostGeminiLiveTransportFactory.start(GeminiLiveConfig {
            api_key: String::new(),
            setup_payload: r#"{"setup":{}}"#.into(),
            input_device: String::new(),
            output_device: String::new(),
            mic_gain: 1.0,
            output_gain: 1.0,
        });
        assert!(matches!(result, Err(VoiceError::LiveInitializationFailed)));
    }
}
