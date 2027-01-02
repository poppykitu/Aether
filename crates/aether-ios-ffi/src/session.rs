use crate::cstr_to_string;
use crate::session_loop::pump_ios_session;
use aether_client_core::{
    connect_to_host, perform_client_handshake, ClientHandshakeParams, ConnectParams, ConnectTarget,
};
use aether_proto::{AetherKeypair, DecoderCapabilities, InputEvent, VideoCodec};
use std::ffi::{c_void, CString};
use std::os::raw::c_char;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::mpsc;

pub(crate) static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static SESSION_GEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static FORCE_IDR_REQ: AtomicBool = AtomicBool::new(false);
pub(crate) static INPUT_TX: Mutex<Option<mpsc::UnboundedSender<InputEvent>>> = Mutex::new(None);
pub(crate) static MIC_TX: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>> = Mutex::new(None);
pub(crate) static DISPLAY_SWITCH_TX: Mutex<Option<mpsc::UnboundedSender<i32>>> = Mutex::new(None);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AetherIosCallbacks {
    pub user_data: *mut c_void,
    pub on_log: Option<extern "C" fn(*mut c_void, *const c_char)>,
    pub on_lan_endpoint: Option<extern "C" fn(*mut c_void, *const c_char)>,
    pub on_negotiated: Option<extern "C" fn(*mut c_void, i32, i32, i32, *const c_char)>,
    pub on_video_frame: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    pub on_audio_frame: Option<extern "C" fn(*mut c_void, *const u8, usize, i32)>,
    pub on_rumble: Option<extern "C" fn(*mut c_void, i32, i32)>,
    pub on_metrics: Option<extern "C" fn(*mut c_void, f32, f32, f32, f32, i32)>,
    pub on_stage: Option<extern "C" fn(*mut c_void, i32)>,
}

unsafe impl Send for AetherIosCallbacks {}
unsafe impl Sync for AetherIosCallbacks {}

impl AetherIosCallbacks {
    pub(crate) fn log(&self, msg: &str) {
        if let Some(f) = self.on_log {
            if let Ok(cs) = CString::new(msg.replace('\0', "")) {
                f(self.user_data, cs.as_ptr());
            }
        }
    }

    pub(crate) fn lan_endpoint(&self, addr: &str) {
        if let Some(f) = self.on_lan_endpoint {
            if let Ok(cs) = CString::new(addr.replace('\0', "")) {
                f(self.user_data, cs.as_ptr());
            }
        }
    }

    pub(crate) fn negotiated(&self, codec_id: i32, w: i32, h: i32, displays_json: &str) {
        if let Some(f) = self.on_negotiated {
            if let Ok(cs) = CString::new(displays_json.replace('\0', "")) {
                f(self.user_data, codec_id, w, h, cs.as_ptr());
            }
        }
    }

    pub(crate) fn stage(&self, stage: i32) {
        if let Some(f) = self.on_stage {
            f(self.user_data, stage);
        }
    }
}

pub(crate) fn is_session_alive(my_gen: u64) -> bool {
    SESSION_ACTIVE.load(Ordering::SeqCst) && SESSION_GEN.load(Ordering::SeqCst) == my_gen
}

fn clear_channels() {
    if let Ok(mut g) = INPUT_TX.lock() {
        *g = None;
    }
    if let Ok(mut g) = MIC_TX.lock() {
        *g = None;
    }
    if let Ok(mut g) = DISPLAY_SWITCH_TX.lock() {
        *g = None;
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn aether_ios_start_session(
    direct_host_ip: *const c_char,
    signal_ws_url: *const c_char,
    stun_addr_str: *const c_char,
    auth_token: *const c_char,
    target_device_id: *const c_char,
    invite_code: *const c_char,
    caps_json: *const c_char,
    callbacks: *const AetherIosCallbacks,
) -> bool {
    if callbacks.is_null() {
        return false;
    }
    let cb = unsafe { *callbacks };
    let direct_ip = cstr_to_string(direct_host_ip);
    let signal_url = cstr_to_string(signal_ws_url);
    let stun_str = cstr_to_string(stun_addr_str);
    let token = cstr_to_string(auth_token);
    let target_id = cstr_to_string(target_device_id);
    let invite = cstr_to_string(invite_code);
    let caps_raw = cstr_to_string(caps_json);

    FORCE_IDR_REQ.store(false, Ordering::SeqCst);
    let my_gen = SESSION_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    SESSION_ACTIVE.store(true, Ordering::SeqCst);
    cb.stage(0);

    let res = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt.block_on(run_ios_session(
            cb, my_gen, direct_ip, signal_url, stun_str, token, target_id, invite, caps_raw,
        )),
        Err(e) => Err(anyhow::anyhow!("tokio runtime init failed: {e}")),
    };

    if let Err(ref e) = res {
        cb.log(&format!("ERROR: {e:#}"));
    }
    if SESSION_GEN.load(Ordering::SeqCst) == my_gen {
        clear_channels();
        SESSION_ACTIVE.store(false, Ordering::SeqCst);
    }
    cb.stage(4);
    res.is_ok()
}

#[allow(clippy::too_many_arguments)]
async fn run_ios_session(
    cb: AetherIosCallbacks,
    my_gen: u64,
    direct_ip: String,
    signal_url: String,
    stun_str: String,
    token: String,
    target_id: String,
    invite: String,
    caps_raw: String,
) -> anyhow::Result<()> {
    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();
    let caps: DecoderCapabilities = serde_json::from_str(&caps_raw)?;

    let fast_lan = try_fast_lan_connect(&cb, my_gen, &direct_ip, &client_kp, session_id, &caps).await;
    let (conn, cipher, negotiated) = if let Some(hit) = fast_lan {
        hit
    } else {
        cb.stage(0);
        let target = ConnectTarget::Signaling {
            signal_url,
            stun_addr: stun_str,
            auth_token: token,
            device_id: "aether-ios-client".into(),
            device_name: "Aether-iPhone".into(),
            target_device_id: target_id,
            invite_code: Some(invite),
        };
        let Some(conn) = connect_to_host(
            ConnectParams {
                target,
                client_kp: &client_kp,
                session_id,
                recv_buf_bytes: 2 * 1024 * 1024,
                send_buf_bytes: 1024 * 1024,
                punch_timeout: Duration::from_secs(7),
            },
            || !is_session_alive(my_gen),
            |msg| cb.log(msg),
        )
        .await?
        else {
            return Ok(());
        };
        cb.stage(1);
        let Some((cipher, negotiated, _)) = perform_client_handshake(
            &conn.sock,
            ClientHandshakeParams {
                host_addr: conn.host_addr,
                session_id,
                client_kp: &client_kp,
                caps: &caps,
                ready_tag: b"aether-ios-ready",
                expected_remote_pubkey: conn.expected_host_pub.as_deref(),
            },
            || !is_session_alive(my_gen),
        )
        .await?
        else {
            return Ok(());
        };
        (conn, cipher, negotiated)
    };

    cb.log("Noise_XX transport established");
    if let std::net::IpAddr::V4(v4) = conn.host_addr.ip() {
        if v4.is_private() {
            cb.lan_endpoint(&conn.host_addr.to_string());
        }
    }

    let codec_id = match negotiated.codec {
        VideoCodec::Av1 => 0,
        VideoCodec::Hevc => 1,
        VideoCodec::H264 => 2,
    };
    let displays_json =
        serde_json::to_string(&negotiated.available_displays).unwrap_or_else(|_| "[]".into());
    cb.negotiated(
        codec_id,
        caps.max_width as i32,
        caps.max_height as i32,
        &displays_json,
    );
    cb.stage(2);
    cb.log(&format!(
        "Negotiated {:?} ({}x{}@{}fps, displays={})",
        negotiated.codec,
        caps.max_width,
        caps.max_height,
        caps.max_fps,
        negotiated.available_displays.len()
    ));

    pump_ios_session(cb, my_gen, conn, session_id, cipher, negotiated.codec).await
}

async fn try_fast_lan_connect(
    cb: &AetherIosCallbacks,
    my_gen: u64,
    direct_ip: &str,
    client_kp: &AetherKeypair,
    session_id: u32,
    caps: &DecoderCapabilities,
) -> Option<(
    aether_client_core::ConnectedHost,
    aether_proto::TransportCipher,
    aether_proto::NegotiatedStreamConfig,
)> {
    let trimmed = direct_ip.trim();
    if trimmed.is_empty() {
        return None;
    }
    cb.log(&format!("Fast LAN probe -> {trimmed}"));
    let conn = tokio::time::timeout(
        Duration::from_millis(900),
        connect_to_host(
            ConnectParams {
                target: ConnectTarget::Direct {
                    addr: trimmed.to_string(),
                },
                client_kp,
                session_id,
                recv_buf_bytes: 2 * 1024 * 1024,
                send_buf_bytes: 1024 * 1024,
                punch_timeout: Duration::from_millis(800),
            },
            || !is_session_alive(my_gen),
            |msg| cb.log(msg),
        ),
    )
    .await
    .ok()?
    .ok()??;

    cb.stage(1);
    let hs = tokio::time::timeout(
        Duration::from_millis(900),
        perform_client_handshake(
            &conn.sock,
            ClientHandshakeParams {
                host_addr: conn.host_addr,
                session_id,
                client_kp,
                caps,
                ready_tag: b"aether-ios-ready",
                expected_remote_pubkey: conn.expected_host_pub.as_deref(),
            },
            || !is_session_alive(my_gen),
        ),
    )
    .await
    .ok()?
    .ok()??;

    Some((conn, hs.0, hs.1))
}
