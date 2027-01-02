use crate::bitstream_check::is_keyframe_payload;
use crate::session::{
    is_session_alive, AetherIosCallbacks, DISPLAY_SWITCH_TX, FORCE_IDR_REQ, INPUT_TX, MIC_TX,
};
use aether_client_core::{ClientEvent, ConnectedHost, StreamSession};
use aether_proto::{FeedbackPacket, InputEvent, TransportCipher, VideoCodec};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

struct LoopState {
    last_ka: Instant,
    last_fb: Instant,
    last_metrics: Instant,
    last_host_rx: Instant,
    prev_total_rx: u64,
    need_idr_req: bool,
    waiting_for_idr: bool,
    waiting_idr_since: Instant,
    frames_win: u64,
    dropped_win: u64,
    frames_metric_win: u64,
    dropped_metric_win: u64,
    first_frame_logged: bool,
}

impl LoopState {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            last_ka: now,
            last_fb: now,
            last_metrics: now,
            last_host_rx: now,
            prev_total_rx: 0,
            need_idr_req: false,
            waiting_for_idr: false,
            waiting_idr_since: now,
            frames_win: 0,
            dropped_win: 0,
            frames_metric_win: 0,
            dropped_metric_win: 0,
            first_frame_logged: false,
        }
    }
}

pub(crate) async fn pump_ios_session(
    cb: AetherIosCallbacks,
    my_gen: u64,
    conn: ConnectedHost,
    session_id: u32,
    cipher: TransportCipher,
    codec: VideoCodec,
) -> anyhow::Result<()> {
    let (in_tx, mut in_rx) = mpsc::unbounded_channel::<InputEvent>();
    let (mic_tx, mut mic_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (disp_tx, mut disp_rx) = mpsc::unbounded_channel::<i32>();
    if let Ok(mut g) = INPUT_TX.lock() {
        *g = Some(in_tx);
    }
    if let Ok(mut g) = MIC_TX.lock() {
        *g = Some(mic_tx);
    }
    if let Ok(mut g) = DISPLAY_SWITCH_TX.lock() {
        *g = Some(disp_tx);
    }

    let mut session = StreamSession::new(conn.sock, conn.host_addr, session_id, cipher);
    session.send_keepalive_ping().await;
    let mut st = LoopState::new();

    while is_session_alive(my_gen) {
        tokio::select! {
            biased;
            Some(ev) = in_rx.recv() => {
                session.send_input(&ev).await;
                while let Ok(more) = in_rx.try_recv() {
                    session.send_input(&more).await;
                }
            }
            Some(target_disp) = disp_rx.recv() => {
                session.send_display_switch(target_disp).await;
                st.need_idr_req = true;
                cb.log(&format!("Requested hot display switch -> {target_disp}"));
            }
            Some(mic_pkt) = mic_rx.recv() => {
                session.send_mic_frame(&mic_pkt).await;
                while let Ok(more) = mic_rx.try_recv() {
                    session.send_mic_frame(&more).await;
                }
            }
            _ = session.wait_readable(Duration::from_millis(8)) => {}
        }

        for event in session.try_drain_packets() {
            while let Ok(ev) = in_rx.try_recv() {
                session.send_input(&ev).await;
            }
            handle_event(&cb, codec, &mut st, event);
        }

        send_periodic_updates(&cb, &mut session, &mut st).await;

        if session.rx_pkts > st.prev_total_rx {
            st.prev_total_rx = session.rx_pkts;
            st.last_host_rx = Instant::now();
        } else if st.last_host_rx.elapsed() >= Duration::from_secs(3) {
            cb.log("Host connection lost (3s RX timeout)");
            return Err(anyhow::anyhow!("host rx timeout (3s)"));
        }
    }

    session.send_disconnect().await;
    Ok(())
}

fn handle_event(cb: &AetherIosCallbacks, codec: VideoCodec, st: &mut LoopState, ev: ClientEvent) {
    match ev {
        ClientEvent::VideoFrame(frame) => {
            let is_idr = is_keyframe_payload(codec, &frame.data);
            if frame.skipped_frames > 0 {
                st.dropped_win += frame.skipped_frames;
                st.dropped_metric_win += frame.skipped_frames;
                st.need_idr_req = true;
                if !is_idr {
                    if !st.waiting_for_idr {
                        st.waiting_idr_since = Instant::now();
                    }
                    st.waiting_for_idr = true;
                    return;
                }
            }
            if st.waiting_for_idr {
                if is_idr {
                    st.waiting_for_idr = false;
                } else {
                    return;
                }
            }
            st.frames_win += 1;
            st.frames_metric_win += 1;
            if !st.first_frame_logged {
                st.first_frame_logged = true;
                cb.stage(3);
                cb.log(&format!("First video frame received: {} bytes", frame.data.len()));
            }
            if let Some(f) = cb.on_video_frame {
                f(cb.user_data, frame.data.as_ptr(), frame.data.len());
            }
        }
        ClientEvent::AudioFrame { payload, .. } => {
            if payload.len() > 4 {
                let sr = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as i32;
                let opus = &payload[4..];
                if let Some(f) = cb.on_audio_frame {
                    f(cb.user_data, opus.as_ptr(), opus.len(), sr);
                }
            }
        }
        ClientEvent::RumbleFeedback {
            left_motor,
            right_motor,
            ..
        } => {
            if let Some(f) = cb.on_rumble {
                f(cb.user_data, (left_motor >> 8) as i32, (right_motor >> 8) as i32);
            }
        }
        ClientEvent::Pong { .. } | ClientEvent::CursorShape { .. } | ClientEvent::DecryptError { .. } => {}
    }
}

async fn send_periodic_updates(
    cb: &AetherIosCallbacks,
    session: &mut StreamSession,
    st: &mut LoopState,
) {
    if FORCE_IDR_REQ.swap(false, Ordering::SeqCst) {
        st.need_idr_req = true;
    }
    if st.waiting_for_idr && st.waiting_idr_since.elapsed() >= Duration::from_millis(1_100) {
        st.need_idr_req = true;
        st.waiting_idr_since = Instant::now();
    }
    if (st.need_idr_req && st.last_fb.elapsed() >= Duration::from_millis(150))
        || st.last_fb.elapsed() >= Duration::from_millis(250)
    {
        let total = st.frames_win + st.dropped_win;
        let loss_ppm = if st.need_idr_req {
            if total > 0 {
                (((st.dropped_win.max(1) * 1_000_000) / total.max(1)) as u32).max(10_000)
            } else {
                10_000
            }
        } else {
            0
        };
        let fb = FeedbackPacket {
            rtt_us: if session.has_rtt_sample() { session.last_rtt_us() } else { 15_000 },
            jitter_us: session.jitter_us(),
            loss_rate_ppm: loss_ppm,
            last_good_frame_id: session.last_completed_frame_id(),
        };
        session.send_feedback(&fb).await;
        st.need_idr_req = false;
        st.last_fb = Instant::now();
    }

    if st.last_metrics.elapsed() >= Duration::from_millis(500) {
        let elapsed_ms = st.last_metrics.elapsed().as_millis().max(1) as u64;
        let (udp_loss, bytes_delta) = session.take_metrics_window();
        let tot = st.frames_metric_win + st.dropped_metric_win;
        let frame_loss = if tot > 0 { (st.dropped_metric_win as f32 * 100.0) / tot as f32 } else { 0.0 };
        let loss_pct = udp_loss.max(frame_loss).clamp(0.0, 100.0);
        let rtt_ms = if session.has_rtt_sample() { session.last_rtt_us() as f32 / 1000.0 } else { -1.0 };
        let video_ms = if session.has_video_proc_sample() { session.last_video_proc_us() as f32 / 1000.0 } else { -1.0 };
        let jitter_ms = session.jitter_us() as f32 / 1000.0;
        let bitrate_kbps = ((bytes_delta * 8) / elapsed_ms) as i32;
        if let Some(f) = cb.on_metrics {
            f(cb.user_data, rtt_ms, video_ms, jitter_ms, loss_pct, bitrate_kbps);
        }
        session.send_keepalive_ping().await;
        st.frames_metric_win = 0;
        st.dropped_metric_win = 0;
        st.last_metrics = Instant::now();
    }

    if st.last_ka.elapsed() >= Duration::from_secs(2) {
        session.send_keepalive_ping().await;
        st.frames_win = 0;
        st.dropped_win = 0;
        st.last_ka = Instant::now();
    }
}
