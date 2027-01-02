use crate::security::{LanPinGate, PinVerifyResult};
use crate::signaling::{PendingAuthMap, PendingSessionAuth};
use aether_proto::{
    encode_packet, extract_pin_from_ready_tag, negotiate_stream_config,
    recommended_max_bitrate_kbps, AetherKeypair, ClientPermissions, DecoderCapabilities,
    HandshakeSession, HostDisplayInfo, NegotiatedStreamConfig, PacketHeader, PacketType,
    TransportCipher, VideoCodec,
};
use aether_win_native::{list_dxgi_displays, AetherCodec, VideoEncoder};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tracing::{info, warn};

pub struct EstablishedSession {
    pub session_id: u32,
    pub peer: SocketAddr,
    pub cipher: Arc<TransportCipher>,
    pub client_caps: DecoderCapabilities,
    pub negotiated: NegotiatedStreamConfig,
    pub permissions: ClientPermissions,
}

pub enum HandshakeOutcome {
    Established(EstablishedSession),
    Preempted(Vec<u8>, SocketAddr),
    Failed,
}

#[allow(clippy::too_many_arguments)]
pub async fn perform_host_handshake(
    sock: &UdpSocket,
    host_kp: &AetherKeypair,
    session_id: u32,
    peer: SocketAddr,
    init_payload: &[u8],
    pending_auths: &PendingAuthMap,
    lan_pin_gate: &Mutex<LanPinGate>,
    buf: &mut [u8],
) -> anyhow::Result<HandshakeOutcome> {
    let mut hs = HandshakeSession::new_responder(host_kp)?;
    let caps_bytes = match hs.read_message(init_payload) {
        Ok(b) => b,
        Err(e) => {
            warn!("HandshakeInit Noise read_message failed from {peer}: {e}");
            return Ok(HandshakeOutcome::Failed);
        }
    };
    let client_caps: DecoderCapabilities = match serde_json::from_slice(&caps_bytes) {
        Ok(c) => c,
        Err(e) => {
            warn!("HandshakeInit caps JSON parse failed from {peer}: {e}");
            return Ok(HandshakeOutcome::Failed);
        }
    };
    info!("Client DecoderCapabilities: {client_caps:?}");

    let host_codecs = detect_host_codecs();
    info!("Host supported HW codecs: {host_codecs:?}");
    let selected_codec = [VideoCodec::Av1, VideoCodec::Hevc, VideoCodec::H264]
        .into_iter()
        .find(|c| client_caps.hw_codecs.contains(c) && host_codecs.contains(c))
        .unwrap_or(VideoCodec::H264);
    let recommended_kbps = recommended_max_bitrate_kbps(
        selected_codec,
        client_caps.max_width.clamp(1280, 3840),
        client_caps.max_height.clamp(720, 2160),
        client_caps.max_fps.clamp(30, 240),
    );
    let max_kbps = client_caps
        .max_bitrate_kbps
        .map(|kbps| kbps.clamp(2_000, 150_000))
        .unwrap_or(recommended_kbps);
    let mut negotiated = negotiate_stream_config(&client_caps, &host_codecs, true, false, max_kbps);
    negotiated.available_displays = list_dxgi_displays()
        .into_iter()
        .map(|d| HostDisplayInfo {
            output_index: d.output_index,
            name: d.name,
            width: d.width,
            height: d.height,
            is_primary: d.is_primary,
        })
        .collect();
    negotiated.supports_hot_display_switch = true;
    info!("Negotiated stream config: {negotiated:?}");

    let m2 = hs.write_message(&serde_json::to_vec(&negotiated)?)?;
    let resp = encode_packet(
        &PacketHeader::new(PacketType::HandshakeResp, session_id, 1),
        &m2,
    );
    sock.send_to(&resp, peer).await?;
    info!(
        "Sent HandshakeResp ({}B) to {peer}, waiting for HandshakeFin...",
        resp.len()
    );

    let fin_payload = match wait_for_handshake_fin(sock, session_id, peer, &resp, buf).await? {
        FinWaitOutcome::Payload(p) => p,
        FinWaitOutcome::Preempted(pkt, src) => return Ok(HandshakeOutcome::Preempted(pkt, src)),
        FinWaitOutcome::Failed => return Ok(HandshakeOutcome::Failed),
    };

    let fin_decrypted = match hs.read_message(&fin_payload) {
        Ok(bytes) => bytes,
        Err(e) => {
            warn!("HandshakeFin Noise read_message failed from {peer}: {e}");
            return Ok(HandshakeOutcome::Failed);
        }
    };
    let (cipher, remote_static) = hs.into_transport()?;

    let Some(permissions) =
        verify_client_permissions(pending_auths, lan_pin_gate, session_id, peer, &remote_static, &fin_decrypted)
    else {
        return Ok(HandshakeOutcome::Failed);
    };

    info!("Noise_XX session established with {peer} (session={session_id}, perms={permissions:?})");
    Ok(HandshakeOutcome::Established(EstablishedSession {
        session_id,
        peer,
        cipher: Arc::new(cipher),
        client_caps,
        negotiated,
        permissions,
    }))
}

enum FinWaitOutcome {
    Payload(Vec<u8>),
    Preempted(Vec<u8>, SocketAddr),
    Failed,
}

async fn wait_for_handshake_fin(
    sock: &UdpSocket,
    session_id: u32,
    peer: SocketAddr,
    resp: &[u8],
    buf: &mut [u8],
) -> anyhow::Result<FinWaitOutcome> {
    let hs_deadline = Instant::now() + Duration::from_secs(5);
    let mut dup_init_count = 0u32;
    loop {
        let rem = hs_deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            warn!("HandshakeFin timeout from {peer} (session={session_id}, dup_inits={dup_init_count})");
            return Ok(FinWaitOutcome::Failed);
        }
        let Ok(Ok((len3, peer3))) = tokio::time::timeout(rem, sock.recv_from(buf)).await else {
            warn!("HandshakeFin timeout from {peer} (session={session_id}, dup_inits={dup_init_count})");
            return Ok(FinWaitOutcome::Failed);
        };
        let Ok((hdr3, payload3)) = PacketHeader::decode(&buf[..len3]) else {
            continue;
        };
        if hdr3.packet_type == PacketType::Ping {
            let pong = encode_packet(
                &PacketHeader::new(PacketType::Pong, hdr3.session_id, hdr3.sequence),
                b"ICE",
            );
            let _ = sock.send_to(&pong, peer3).await;
            continue;
        }
        if hdr3.packet_type == PacketType::Pong {
            continue;
        }
        if hdr3.packet_type == PacketType::HandshakeInit {
            if peer3 == peer && hdr3.session_id == session_id {
                dup_init_count += 1;
                if dup_init_count <= 3 || dup_init_count.is_multiple_of(10) {
                    info!("Duplicate HandshakeInit #{dup_init_count} from {peer}; resending HandshakeResp");
                    let _ = sock.send_to(resp, peer).await;
                }
                continue;
            }
            info!("New HandshakeInit from {peer3} (session={}) preempting pending handshake", hdr3.session_id);
            return Ok(FinWaitOutcome::Preempted(buf[..len3].to_vec(), peer3));
        }
        if peer3 == peer && hdr3.session_id == session_id && hdr3.packet_type == PacketType::HandshakeFin {
            return Ok(FinWaitOutcome::Payload(payload3.to_vec()));
        }
    }
}

fn verify_client_permissions(
    pending_auths: &PendingAuthMap,
    lan_pin_gate: &Mutex<LanPinGate>,
    session_id: u32,
    peer: SocketAddr,
    remote_static: &[u8],
    fin_decrypted: &[u8],
) -> Option<ClientPermissions> {
    let auth = pending_auths.lock().ok().and_then(|mut map| map.remove(&session_id));
    match auth {
        Some(PendingSessionAuth { permissions, expected_pubkey }) => {
            if let Some(expected) = expected_pubkey {
                if remote_static != expected {
                    warn!("Rejecting session={session_id} from {peer}: Noise_XX static key mismatch");
                    return None;
                }
            }
            Some(permissions)
        }
        None => {
            let provided_pin = extract_pin_from_ready_tag(fin_decrypted);
            let verdict = lan_pin_gate
                .lock()
                .map(|mut g| g.verify(peer.ip(), provided_pin, Instant::now()))
                .unwrap_or(PinVerifyResult::Disabled);
            match verdict {
                PinVerifyResult::Allowed => {
                    info!("Direct LAN PIN verified for {peer}: granting VIEW_STREAM");
                    Some(ClientPermissions::VIEW_STREAM)
                }
                PinVerifyResult::Disabled => {
                    warn!("Rejecting direct LAN connection from {peer}: direct LAN disabled");
                    None
                }
                PinVerifyResult::WrongPin { remaining_attempts } => {
                    warn!("Rejecting direct LAN connection from {peer}: wrong PIN ({remaining_attempts} attempts left)");
                    None
                }
                PinVerifyResult::LockedOut { retry_after_secs } => {
                    warn!("Rejecting direct LAN connection from {peer}: locked out for {retry_after_secs}s");
                    None
                }
            }
        }
    }
}

fn detect_host_codecs() -> Vec<VideoCodec> {
    let mut codecs = Vec::new();
    if VideoEncoder::is_supported(AetherCodec::Av1) {
        codecs.push(VideoCodec::Av1);
    }
    if VideoEncoder::is_supported(AetherCodec::Hevc) {
        codecs.push(VideoCodec::Hevc);
    }
    if VideoEncoder::is_supported(AetherCodec::H264) || codecs.is_empty() {
        codecs.push(VideoCodec::H264);
    }
    codecs
}
