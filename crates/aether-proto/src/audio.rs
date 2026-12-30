use crate::packets::ProtoError;
use audiopus::{
    coder::{Decoder, Encoder},
    Application, Bitrate, Channels, SampleRate,
};

/// 48kHz stereo Opus encoder tuned for ultra-low-latency game & mic streaming (5ms / 10ms frames).
pub struct OpusAudioEncoder {
    inner: Encoder,
}

impl OpusAudioEncoder {
    pub fn new(bitrate_bps: i32) -> Result<Self, ProtoError> {
        let mut enc = Encoder::new(SampleRate::Hz48000, Channels::Stereo, Application::LowDelay)
            .map_err(|e| ProtoError::Fec(format!("opus encoder init: {e}")))?;
        enc.set_bitrate(Bitrate::BitsPerSecond(bitrate_bps))
            .map_err(|e| ProtoError::Fec(format!("opus bitrate: {e}")))?;
        enc.set_inband_fec(true)
            .map_err(|e| ProtoError::Fec(format!("opus fec: {e}")))?;
        enc.set_packet_loss_perc(5)
            .map_err(|e| ProtoError::Fec(format!("opus loss perc: {e}")))?;
        Ok(Self { inner: enc })
    }

    /// Encodes 48kHz stereo `i16` PCM (240 frames = 480 samples for 5ms, or 480 frames = 960 samples for 10ms).
    pub fn encode(&self, pcm_interleaved: &[i16], out: &mut [u8]) -> Result<usize, ProtoError> {
        self.inner
            .encode(pcm_interleaved, out)
            .map_err(|e| ProtoError::Fec(format!("opus encode: {e}")))
    }
}

/// 48kHz stereo Opus decoder with Packet Loss Concealment (PLC).
pub struct OpusAudioDecoder {
    inner: Decoder,
}

impl OpusAudioDecoder {
    pub fn new() -> Result<Self, ProtoError> {
        let dec = Decoder::new(SampleRate::Hz48000, Channels::Stereo)
            .map_err(|e| ProtoError::Fec(format!("opus decoder init: {e}")))?;
        Ok(Self { inner: dec })
    }

    /// Decodes an Opus packet into `out_pcm` (returns decoded frames per channel).
    pub fn decode(
        &mut self,
        packet: &[u8],
        out_pcm: &mut [i16],
        fec: bool,
    ) -> Result<usize, ProtoError> {
        let input = if packet.is_empty() {
            None
        } else {
            Some(packet)
        };
        self.inner
            .decode(input, out_pcm, fec)
            .map_err(|e| ProtoError::Fec(format!("opus decode: {e}")))
    }
}
