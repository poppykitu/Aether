use super::session_capture::{DxgiCaptureSource, SessionStats};
use crate::capture::{acquire_with_recovery, AcquireOutcome, CaptureSource, RecoveryPolicy};
use crate::win_backend::WinInputSink;
use crate::HostInputSink;
use aether_nat::stun::is_stun_binding_response;
use aether_proto::{encode_packet, InputEvent, PacketHeader, PacketType};
use aether_win_native::VideoEncoder;
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{broadcast, mpsc};

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_rx_task(
    rx_sock: Arc<UdpSocket>,
    rx_stop_flag: Arc<AtomicBool>,
    rx_stun_tx: broadcast::Sender<Vec<u8>>,
    rx_video_proc_us: Arc<AtomicU32>,
    rx_last_ms: Arc<AtomicU64>,
    rx_session_id: u32,
    start: Instant,
    rx_tx: mpsc::Sender<(Vec<u8>, SocketAddr)>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut rbuf = vec![0u8; 65536];
        while !rx_stop_flag.load(Ordering::Relaxed) {
            let Ok(Ok((ilen, src_addr))) =
                tokio::time::timeout(Duration::from_millis(50), rx_sock.recv_from(&mut rbuf)).await
            else {
                continue;
            };
            if is_stun_binding_response(&rbuf[..ilen]) {
                let _ = rx_stun_tx.send(rbuf[..ilen].to_vec());
                continue;
            }
            if let Ok((ihdr, _)) = PacketHeader::decode(&rbuf[..ilen]) {
                if ihdr.session_id == rx_session_id {
                    rx_last_ms.store(start.elapsed().as_millis() as u64, Ordering::Relaxed);
                    if ihdr.packet_type == PacketType::Ping {
                        let proc_us = rx_video_proc_us.load(Ordering::Relaxed);
                        let pong = encode_packet(
                            &PacketHeader::new(PacketType::Pong, rx_session_id, ihdr.sequence),
                            &proc_us.to_le_bytes(),
                        );
                        let _ = rx_sock.send_to(&pong, src_addr).await;
                        continue;
                    }
                }
            }
            let _ = rx_tx.try_send((rbuf[..ilen].to_vec(), src_addr));
        }
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn acquire_frame_step(
    capture: &mut DxgiCaptureSource,
    input_sink: &WinInputSink,
    stats: &mut SessionStats,
    encoder: &mut Option<VideoEncoder>,
    encoder_device_key: &mut Option<(usize, u32, u32)>,
    force_idr_pending: &mut bool,
    last_encoded_instant: Instant,
    acq_timeout_ms: u32,
) -> Result<Option<(*mut std::ffi::c_void, *mut std::ffi::c_void, u32, u32)>, String> {
    match capture.acquire_frame(acq_timeout_ms) {
        Ok(Some(frame)) => Ok(Some(frame)),
        Ok(None) => {
            stats.capture_none += 1;
            if !stats.first_capture_logged && stats.capture_none >= 10 && stats.capture_none % 30 == 10 {
                let _ = input_sink.inject_input(InputEvent::MouseMoveRelative { dx: 0, dy: 0 });
            }
            Ok(
                if *force_idr_pending || last_encoded_instant.elapsed() >= Duration::from_millis(200) {
                    capture.repeat_last_frame()
                } else {
                    None
                },
            )
        }
        Err(_) => {
            *force_idr_pending = true;
            let rebound = capture.try_rebind();
            if !rebound {
                *encoder = None;
                *encoder_device_key = None;
            }
            let outcome = if rebound {
                match capture.acquire_frame(acq_timeout_ms) {
                    Ok(Some(f)) => AcquireOutcome::RecoveredFrame(f),
                    Ok(None) => AcquireOutcome::RecoveredIdle,
                    Err(_) => {
                        *encoder = None;
                        *encoder_device_key = None;
                        acquire_with_recovery(capture, acq_timeout_ms, RecoveryPolicy::default()).await
                    }
                }
            } else {
                acquire_with_recovery(capture, acq_timeout_ms, RecoveryPolicy::default()).await
            };
            match outcome {
                AcquireOutcome::Frame(f) | AcquireOutcome::RecoveredFrame(f) => Ok(Some(f)),
                AcquireOutcome::Timeout | AcquireOutcome::RecoveredIdle => {
                    stats.capture_none += 1;
                    Ok(capture.repeat_last_frame())
                }
                AcquireOutcome::Fatal(e) => Err(e.to_string()),
            }
        }
    }
}
