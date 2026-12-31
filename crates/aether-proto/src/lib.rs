#[cfg(feature = "opus")]
pub mod audio;
pub mod control;
pub mod fec;
pub mod handshake;
pub mod host_ipc;
pub mod packets;
pub mod settings;

#[cfg(feature = "opus")]
pub use audio::{OpusAudioDecoder, OpusAudioEncoder};

pub use control::ReliableControlChannel;
pub use fec::{compute_parity_shards, decode_fec_shards, FecDecoder, FecEncoder};
pub use handshake::{AetherKeypair, HandshakeSession, TransportCipher};
pub use host_ipc::{
    encode_pin_ready_tag, extract_pin_from_ready_tag, EndReason, HostCommand, HostEvent,
    HostServiceConfig, Route, HOST_PIPE_NAME,
};
pub use packets::{
    encode_packet, negotiate_stream_config, recommended_max_bitrate_kbps, ChromaFormat,
    ClientPermissions, ControlMessage, ControllerKind, DecoderCapabilities, DisplayInfo,
    DisplayMode, FeedbackPacket, GamepadState, InputEvent, NegotiatedStreamConfig, PacketHeader, PacketType,
    ProtoError, StreamConfig, VideoCodec, AETHER_HEADER_LEN, AETHER_MAGIC, AETHER_PROTOCOL_VERSION,
};
pub use settings::{recommend_bitrate_for_link, HostConfig, NetworkProbeResult, StreamSettings};

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn rejects_non_aether_magic() {
        let bad = b"MOON\x00\x01\x10\x00\x00\x00\x00\x01\x00\x00\x00\x01";
        let err = PacketHeader::decode(bad).unwrap_err();
        assert!(matches!(err, ProtoError::InvalidMagic));
    }

    #[test]
    fn roundtrip_header_and_noise_handshake() {
        let client_kp = AetherKeypair::generate().unwrap();
        let host_kp = AetherKeypair::generate().unwrap();

        let mut client_hs = HandshakeSession::new_initiator(&client_kp).unwrap();
        let mut host_hs = HandshakeSession::new_responder(&host_kp).unwrap();

        let m1 = client_hs.write_message(b"aether-client-hello").unwrap();
        let p1 = host_hs.read_message(&m1).unwrap();
        assert_eq!(p1, b"aether-client-hello");

        let m2 = host_hs.write_message(b"aether-host-hello").unwrap();
        let p2 = client_hs.read_message(&m2).unwrap();
        assert_eq!(p2, b"aether-host-hello");

        let m3 = client_hs.write_message(b"google-jwt-token").unwrap();
        let p3 = host_hs.read_message(&m3).unwrap();
        assert_eq!(p3, b"google-jwt-token");

        assert!(client_hs.is_finished());
        assert!(host_hs.is_finished());

        let (mut c_tx, h_pub) = client_hs.into_transport().unwrap();
        let (mut h_tx, c_pub) = host_hs.into_transport().unwrap();
        assert_eq!(h_pub, host_kp.public);
        assert_eq!(c_pub, client_kp.public);

        let ct = c_tx.encrypt(b"secret-input-frame").unwrap();
        let pt = h_tx.decrypt(&ct).unwrap();
        assert_eq!(pt, b"secret-input-frame");
    }

    #[test]
    fn fec_recovers_under_simulated_5pct_loss() {
        let data_shards = 16;
        let parity_shards = 4; // tolerates up to 20% shard loss per frame
        let enc = FecEncoder::new(data_shards, parity_shards).unwrap();
        let dec = FecDecoder::new(data_shards, parity_shards).unwrap();

        for frame_idx in 0..50u32 {
            let frame = vec![(frame_idx as u8).wrapping_mul(17); 16384];
            let shards = enc.encode_frame(&frame).unwrap();
            let mut received: Vec<Option<Vec<u8>>> = shards.into_iter().map(Some).collect();
            received[(frame_idx as usize) % 20] = None;
            if frame_idx % 2 == 0 {
                received[((frame_idx as usize) + 7) % 20] = None;
            }
            let recovered = dec.decode_frame(received).unwrap();
            assert_eq!(recovered, frame);
        }
    }

    #[test]
    fn codec_auto_negotiation_3_tiers() {
        let host_codecs = vec![VideoCodec::Av1, VideoCodec::Hevc, VideoCodec::H264];

        let av1_client = DecoderCapabilities {
            hw_codecs: vec![VideoCodec::Av1, VideoCodec::Hevc, VideoCodec::H264],
            supports_10bit: true,
            supports_hdr: true,
            supports_444: false,
            max_width: 2400,
            max_height: 1080,
            max_fps: 120,
            use_vdd: true,
            max_bitrate_kbps: None,
            encode_scale_pct: None,
            privacy_blank_monitors: None,
            target_display_index: None,
        };
        let neg1 = negotiate_stream_config(&av1_client, &host_codecs, true, false, 40_000);
        assert_eq!(neg1.codec, VideoCodec::Av1);
        assert_eq!(neg1.bit_depth, 10);
        assert_eq!(neg1.chroma, ChromaFormat::Yuv420);

        let desktop_client = DecoderCapabilities {
            hw_codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
            supports_10bit: true,
            supports_hdr: false,
            supports_444: true,
            max_width: 2560,
            max_height: 1440,
            max_fps: 144,
            use_vdd: true,
            max_bitrate_kbps: None,
            encode_scale_pct: None,
            privacy_blank_monitors: None,
            target_display_index: None,
        };
        let neg2 = negotiate_stream_config(&desktop_client, &host_codecs, true, true, 80_000);
        assert_eq!(neg2.codec, VideoCodec::Hevc);
        assert_eq!(neg2.chroma, ChromaFormat::Yuv444);

        let legacy_client = DecoderCapabilities {
            hw_codecs: vec![VideoCodec::H264],
            supports_10bit: false,
            supports_hdr: false,
            supports_444: false,
            max_width: 1920,
            max_height: 1080,
            max_fps: 60,
            use_vdd: true,
            max_bitrate_kbps: None,
            encode_scale_pct: None,
            privacy_blank_monitors: None,
            target_display_index: None,
        };
        let neg3 = negotiate_stream_config(&legacy_client, &host_codecs, true, false, 20_000);
        assert_eq!(neg3.codec, VideoCodec::H264);
        assert_eq!(neg3.bit_depth, 8);
    }

    #[test]
    fn reliable_control_reorders_and_retransmits() {
        let mut sender = ReliableControlChannel::new(Duration::from_millis(50));
        let mut receiver = ReliableControlChannel::new(Duration::from_millis(50));

        let (s1, p1) = sender
            .queue_send(&ControlMessage::ClipboardText { text: "one".into() })
            .unwrap();
        let (s2, p2) = sender
            .queue_send(&ControlMessage::ClipboardText { text: "two".into() })
            .unwrap();

        assert_eq!(receiver.on_receive(s2, &p2).unwrap(), s2);
        assert!(receiver.pop_ready().is_none());

        let retx = sender.poll_retransmits(Instant::now() + Duration::from_millis(60));
        assert_eq!(retx.len(), 2);

        assert_eq!(receiver.on_receive(s1, &p1).unwrap(), s1);
        assert!(matches!(
            receiver.pop_ready(),
            Some(ControlMessage::ClipboardText { text }) if text == "one"
        ));
        assert!(matches!(
            receiver.pop_ready(),
            Some(ControlMessage::ClipboardText { text }) if text == "two"
        ));

        sender.on_ack(s1);
        sender.on_ack(s2);
        assert_eq!(sender.in_flight_count(), 0);
    }

    #[test]
    fn recommended_bitrate_and_adaptive_fec_scales_reasonably() {
        let av1_1080 = recommended_max_bitrate_kbps(VideoCodec::Av1, 1920, 1080, 60);
        let hevc_1080 = recommended_max_bitrate_kbps(VideoCodec::Hevc, 1920, 1080, 60);
        let h264_1080 = recommended_max_bitrate_kbps(VideoCodec::H264, 1920, 1080, 60);
        assert_eq!(av1_1080, 8_000);
        assert!(hevc_1080 > av1_1080 && h264_1080 > hevc_1080);

        let av1_4k = recommended_max_bitrate_kbps(VideoCodec::Av1, 3840, 2160, 60);
        assert!(av1_4k > av1_1080 && av1_4k <= 45_000);

        // Clean link P-frame (small): only 1 parity shard instead of 3
        assert_eq!(compute_parity_shards(3, 0, false), 1);
        // Clean link P-frame (large): ~10%
        assert_eq!(compute_parity_shards(30, 0, false), 3);
        // Lossy link (>= 1.5%): ~25%
        assert_eq!(compute_parity_shards(40, 20_000, false), 10);
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_roundtrip_5ms_frame() {
        let enc = OpusAudioEncoder::new(160_000).unwrap();
        let mut dec = OpusAudioDecoder::new().unwrap();
        // 240 frames * 2 channels = 480 samples (5ms @ 48kHz stereo)
        let pcm_in: Vec<i16> = (0..480).map(|i| ((i * 37) % 1000) as i16).collect();
        let mut pkt = [0u8; 512];
        let n = enc.encode(&pcm_in, &mut pkt).unwrap();
        assert!(n > 0 && n < 512);

        let mut pcm_out = vec![0i16; 480];
        let frames = dec.decode(&pkt[..n], &mut pcm_out, false).unwrap();
        assert_eq!(frames, 240);
    }
}
