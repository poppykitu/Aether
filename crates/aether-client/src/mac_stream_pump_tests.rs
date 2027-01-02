use super::*;
use crate::config::{build_client_capabilities, ClientConfig};
use aether_client_core::{StreamSession};
use aether_proto::{
    AetherKeypair, FeedbackPacket, HandshakeSession, PacketHeader, PacketType, TransportCipher,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;

#[derive(serde::Deserialize, Debug, PartialEq, Eq)]
struct HostDisplaySwitchCmd {
    switch_display: i32,
}

async fn make_loopback_pair() -> (StreamSession, UdpSocket, TransportCipher, u32) {
    let host_kp = AetherKeypair::generate().unwrap();
    let client_kp = AetherKeypair::generate().unwrap();
    let mut init = HandshakeSession::new_initiator(&client_kp).unwrap();
    let mut resp = HandshakeSession::new_responder(&host_kp).unwrap();
    let m1 = init.write_message(b"m1").unwrap();
    resp.read_message(&m1).unwrap();
    let m2 = resp.write_message(b"m2").unwrap();
    init.read_message(&m2).unwrap();
    let m3 = init.write_message(b"m3").unwrap();
    resp.read_message(&m3).unwrap();
    let (client_cipher, _) = init.into_transport().unwrap();
    let (host_cipher, _) = resp.into_transport().unwrap();

    let host_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let client_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let session_id = 0xA1B2_C3D4;
    let session = StreamSession::new(
        client_sock,
        host_sock.local_addr().unwrap(),
        session_id,
        client_cipher,
    );
    (session, host_sock, host_cipher, session_id)
}

#[tokio::test]
async fn modern_host_hot_switches_displays_including_packed_index_65536() {
    let (mut session, host_sock, host_cipher, session_id) = make_loopback_pair().await;
    let (ui_tx, _ui_rx) = mpsc::sync_channel(64);
    let (_in_tx, mut in_rx) = tokio::sync::mpsc::unbounded_channel();
    let (_menu_tx, mut menu_rx) = tokio::sync::mpsc::unbounded_channel();
    let closed = AtomicBool::new(false);
    let mut settings = MacLiveSettings::from_config(&ClientConfig::default());
    let mut ctx = PumpCtx {
        ui_tx: &ui_tx,
        base_title: "Test",
        codec_label: "HEVC",
        supports_hot_display_switch: true,
        settings: &mut settings,
        input_rx: &mut in_rx,
        menu_rx: &mut menu_rx,
        closed_flag: &closed,
        stop_flag: None,
    };

    let mut buf = [0u8; 2048];
    for target in [1i32, 65536, 0, -1] {
        let exit = handle_menu_action(
            MenuAction::SelectDisplay(target),
            &mut session,
            &mut ctx,
            60.0,
            10_000,
            0.0,
        )
        .await;
        assert!(exit.is_none(), "modern host must stay warm for target={target}");

        let mut seen = Vec::new();
        while let Ok(Ok((n, _))) =
            tokio::time::timeout(Duration::from_millis(80), host_sock.recv_from(&mut buf)).await
        {
            let (hdr, payload) = PacketHeader::decode(&buf[..n]).unwrap();
            assert_eq!(hdr.session_id, session_id);
            assert_eq!(
                hdr.packet_type,
                PacketType::Feedback,
                "must send Feedback, never Disconnect"
            );
            let pt = host_cipher
                .decrypt_with_nonce(hdr.sequence as u64, payload)
                .unwrap();
            assert!(
                serde_json::from_slice::<FeedbackPacket>(&pt).is_err(),
                "DisplaySwitchCmd must not deserialize as FeedbackPacket"
            );
            let cmd: HostDisplaySwitchCmd = serde_json::from_slice(&pt).unwrap();
            seen.push(cmd.switch_display);
        }
        assert_eq!(seen, vec![target, target], "expected 2 redundant switch packets");
    }
}

#[tokio::test]
async fn legacy_host_falls_back_to_renegotiate_with_selected_display() {
    let (mut session, host_sock, _host_cipher, session_id) = make_loopback_pair().await;
    let (ui_tx, _ui_rx) = mpsc::sync_channel(64);
    let (_in_tx, mut in_rx) = tokio::sync::mpsc::unbounded_channel();
    let (_menu_tx, mut menu_rx) = tokio::sync::mpsc::unbounded_channel();
    let closed = AtomicBool::new(false);
    let mut cfg = ClientConfig::default();
    let mut settings = MacLiveSettings::from_config(&cfg);
    let mut ctx = PumpCtx {
        ui_tx: &ui_tx,
        base_title: "Test",
        codec_label: "HEVC",
        supports_hot_display_switch: false,
        settings: &mut settings,
        input_rx: &mut in_rx,
        menu_rx: &mut menu_rx,
        closed_flag: &closed,
        stop_flag: None,
    };

    let exit = handle_menu_action(
        MenuAction::SelectDisplay(65536),
        &mut session,
        &mut ctx,
        60.0,
        10_000,
        0.0,
    )
    .await;
    assert!(matches!(exit, Some(PumpExit::Renegotiate)));

    let mut disconnect_count = 0usize;
    let mut buf = [0u8; 256];
    while let Ok(Ok((n, _))) =
        tokio::time::timeout(Duration::from_millis(80), host_sock.recv_from(&mut buf)).await
    {
        let (hdr, _) = PacketHeader::decode(&buf[..n]).unwrap();
        assert_eq!(hdr.session_id, session_id);
        assert_eq!(hdr.packet_type, PacketType::Disconnect);
        disconnect_count += 1;
    }
    assert_eq!(disconnect_count, 6, "expected 2 spaced waves x 3 Disconnect datagrams");

    settings.apply_to_config(&mut cfg);
    assert!(!cfg.use_vdd);
    assert_eq!(settings.display_index, Some(65536));
    let mut caps = build_client_capabilities(false, true, true, (1920, 1080), &cfg);
    caps.display_index = if settings.use_vdd {
        None
    } else {
        settings.display_index
    };
    assert!(!caps.use_vdd);
    assert_eq!(caps.display_index, Some(65536));
}

#[test]
fn feedback_packet_does_not_deserialize_as_display_switch_cmd() {
    let fb = FeedbackPacket {
        rtt_us: 12_000,
        jitter_us: 1_000,
        loss_rate_ppm: 500,
        last_good_frame_id: 99,
    };
    let json = serde_json::to_vec(&fb).unwrap();
    assert!(serde_json::from_slice::<HostDisplaySwitchCmd>(&json).is_err());
}
