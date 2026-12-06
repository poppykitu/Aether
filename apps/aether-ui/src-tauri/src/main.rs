use aether_nat::signaling_client::{DeviceRecord, SignalMsg, SignalingClient};
use aether_proto::ClientPermissions;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Json},
    routing::{get, post},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::tungstenite::Message as WsMsg;

const UI_HTML: &str = include_str!("../../index.html");
const DEFAULT_PORT: u16 = 48080;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkceChallenge {
    pub code_verifier: String,
    pub code_challenge: String,
    pub auth_url: String,
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

/// Generates a Google OAuth 2.0 PKCE challenge & browser authorization URL.
pub fn build_google_pkce_auth_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
) -> PkceChallenge {
    let raw: [u8; 32] = rand::random();
    let code_verifier = URL_SAFE_NO_PAD.encode(raw);
    let digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(digest);

    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope=openid%20email%20profile&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=select_account",
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(&code_challenge),
        url_encode(state),
    );

    PkceChallenge {
        code_verifier,
        code_challenge,
        auth_url,
    }
}

/// Converts UI permission flags into Aether's `ClientPermissions` bitmask.
pub fn build_invite_permissions(
    view: bool,
    mouse_kb: bool,
    gamepad: bool,
    mic: bool,
    clipboard: bool,
) -> ClientPermissions {
    let mut perms = ClientPermissions::empty();
    if view {
        perms |= ClientPermissions::VIEW_STREAM;
    }
    if mouse_kb {
        perms |= ClientPermissions::MOUSE_INPUT | ClientPermissions::KEYBOARD_INPUT;
    }
    if gamepad {
        perms |= ClientPermissions::GAMEPAD_INPUT;
    }
    if mic {
        perms |= ClientPermissions::MIC_PASSTHRU;
    }
    if clipboard {
        perms |= ClientPermissions::CLIPBOARD;
    }
    perms
}

#[derive(Debug, Clone, Serialize)]
struct ActiveQr {
    pair_token: String,
    qr_payload: String,
    expires_at_unix: u64,
}

#[derive(Debug, Clone)]
struct PendingOAuth {
    state: String,
    code_verifier: String,
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    signal_url: String,
    device_id: String,
    device_name: String,
}

#[derive(Debug, Clone, Serialize)]
struct UiStateSnapshot {
    signed_in: bool,
    auth_mode: String,
    user_sub: Option<String>,
    user_email: Option<String>,
    signal_url: String,
    stun_url: String,
    device_id: String,
    device_name: String,
    devices: Vec<DeviceRecord>,
    active_qr: Option<ActiveQr>,
    last_invite_code: Option<String>,
    logs: Vec<String>,
}

struct InnerState {
    signed_in: bool,
    auth_mode: String,
    user_sub: Option<String>,
    user_email: Option<String>,
    signal_url: String,
    stun_url: String,
    device_id: String,
    device_name: String,
    devices: Vec<DeviceRecord>,
    active_qr: Option<ActiveQr>,
    last_invite_code: Option<String>,
    logs: VecDeque<String>,
    signal_tx: Option<mpsc::UnboundedSender<SignalMsg>>,
    pending_oauth: Option<PendingOAuth>,
}

impl InnerState {
    fn log(&mut self, msg: impl Into<String>) {
        let now = unix_now() % 86400;
        let h = now / 3600;
        let m = (now % 3600) / 60;
        let s = now % 60;
        let line = format!("[{h:02}:{m:02}:{s:02}] {}", msg.into());
        if self.logs.len() >= 120 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    fn snapshot(&self) -> UiStateSnapshot {
        UiStateSnapshot {
            signed_in: self.signed_in,
            auth_mode: self.auth_mode.clone(),
            user_sub: self.user_sub.clone(),
            user_email: self.user_email.clone(),
            signal_url: self.signal_url.clone(),
            stun_url: self.stun_url.clone(),
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            devices: self.devices.clone(),
            active_qr: self.active_qr.clone(),
            last_invite_code: self.last_invite_code.clone(),
            logs: self.logs.iter().cloned().collect(),
        }
    }
}

#[derive(Clone)]
struct AppState {
    inner: Arc<Mutex<InnerState>>,
    http: reqwest::Client,
    ui_port: u16,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn err_json(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

async fn connect_and_spawn_reader(
    app: &AppState,
    signal_url: &str,
    auth_token: &str,
    device_id: &str,
    device_name: &str,
    auth_mode: &str,
    email: Option<String>,
) -> Result<(), String> {
    let (client, user_sub, devices) = SignalingClient::connect_and_register(
        signal_url,
        auth_token,
        device_id,
        device_name,
        true,
        "host-ui-test-pubkey",
    )
    .await
    .map_err(|e| format!("Signaling connect/register failed: {e}"))?;

    let (mut ws_tx, mut ws_rx) = client.into_parts();
    let (tx, mut rx) = mpsc::unbounded_channel::<SignalMsg>();

    {
        let mut st = app.inner.lock().await;
        st.signed_in = true;
        st.auth_mode = auth_mode.to_string();
        st.user_sub = Some(user_sub.clone());
        st.user_email = email;
        st.signal_url = signal_url.to_string();
        st.device_id = device_id.to_string();
        st.device_name = device_name.to_string();
        st.devices = devices.clone();
        st.signal_tx = Some(tx.clone());
        st.log(format!(
            "Registered on signaling ({signal_url}) as sub={user_sub}, devices={}",
            devices.len()
        ));
    }

    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Ok(txt) = serde_json::to_string(&msg) {
                if ws_tx.send(WsMsg::Text(txt.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let app_clone = app.clone();
    tokio::spawn(async move {
        while let Some(Ok(WsMsg::Text(txt))) = ws_rx.next().await {
            let Ok(msg) = serde_json::from_str::<SignalMsg>(&txt) else {
                continue;
            };
            let mut st = app_clone.inner.lock().await;
            match msg {
                SignalMsg::PairQrCreated {
                    pair_token,
                    expires_in_secs,
                } => {
                    let qr_payload = format!(
                        "aether://pair?signal={}&stun={}&token={}&host_id={}&host_name={}",
                        url_encode(&st.signal_url),
                        url_encode(&st.stun_url),
                        url_encode(&pair_token),
                        url_encode(&st.device_id),
                        url_encode(&st.device_name),
                    );
                    st.active_qr = Some(ActiveQr {
                        pair_token: pair_token.clone(),
                        qr_payload,
                        expires_at_unix: unix_now() + expires_in_secs,
                    });
                    st.log(format!("PairQrCreated token={pair_token} (ttl={expires_in_secs}s)"));
                }
                SignalMsg::PeerPaired {
                    device_id,
                    device_name,
                } => {
                    st.active_qr = None;
                    st.log(format!("PeerPaired! Android linked: {device_name} ({device_id})"));
                    if let Some(ref tx) = st.signal_tx {
                        let _ = tx.send(SignalMsg::ListDevices);
                    }
                }
                SignalMsg::DevicesUpdated { devices } => {
                    st.log(format!("DevicesUpdated: {} device(s) online", devices.len()));
                    st.devices = devices;
                }
                SignalMsg::InviteCreated { invite_code } => {
                    st.last_invite_code = Some(invite_code.clone());
                    st.log(format!("InviteCreated code={invite_code}"));
                }
                SignalMsg::IncomingConnect {
                    from_device_id,
                    from_user_sub,
                    session_id,
                    ..
                } => {
                    st.log(format!(
                        "IncomingConnect from {from_device_id} (sub={from_user_sub}, session={session_id})"
                    ));
                }
                SignalMsg::Error { message } => {
                    st.log(format!("Signaling Error: {message}"));
                }
                other => {
                    st.log(format!("SignalMsg: {other:?}"));
                }
            }
        }
        let mut st = app_clone.inner.lock().await;
        if st.signed_in {
            st.signed_in = false;
            st.signal_tx = None;
            st.log("Signaling WebSocket disconnected");
        }
    });

    Ok(())
}

async fn api_index() -> Html<&'static str> {
    Html(UI_HTML)
}

async fn api_state(State(app): State<AppState>) -> Json<UiStateSnapshot> {
    let st = app.inner.lock().await;
    Json(st.snapshot())
}

#[derive(Deserialize)]
struct DevLoginReq {
    signal_url: String,
    stun_url: Option<String>,
    dev_sub: String,
    device_id: Option<String>,
    device_name: Option<String>,
}

async fn api_auth_dev(
    State(app): State<AppState>,
    Json(req): Json<DevLoginReq>,
) -> impl IntoResponse {
    let dev_id = req
        .device_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "aether-win-host".into());
    let dev_name = req
        .device_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Aether-Windows-Host".into());
    if let Some(stun) = req.stun_url.filter(|s| !s.trim().is_empty()) {
        app.inner.lock().await.stun_url = stun;
    }
    let token = if req.dev_sub.starts_with("dev:") {
        req.dev_sub.clone()
    } else {
        format!("dev:{}", req.dev_sub.trim())
    };
    match connect_and_spawn_reader(&app, req.signal_url.trim(), &token, &dev_id, &dev_name, "dev", None).await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
        Err(e) => {
            app.inner.lock().await.log(e.clone());
            err_json(StatusCode::BAD_GATEWAY, e)
        }
    }
}

#[derive(Deserialize)]
struct GoogleStartReq {
    client_id: String,
    client_secret: Option<String>,
    signal_url: String,
    stun_url: Option<String>,
    device_id: Option<String>,
    device_name: Option<String>,
}

async fn api_auth_google_start(
    State(app): State<AppState>,
    Json(req): Json<GoogleStartReq>,
) -> impl IntoResponse {
    let client_id = req.client_id.trim().to_string();
    if client_id.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "Google Client ID is required");
    }
    let redirect_uri = format!("http://127.0.0.1:{}/oauth/callback", app.ui_port);
    let state_bytes: [u8; 16] = rand::random();
    let oauth_state = URL_SAFE_NO_PAD.encode(state_bytes);
    let pkce = build_google_pkce_auth_url(&client_id, &redirect_uri, &oauth_state);

    let dev_id = req
        .device_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "aether-win-host".into());
    let dev_name = req
        .device_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Aether-Windows-Host".into());

    {
        let mut st = app.inner.lock().await;
        if let Some(stun) = req.stun_url.filter(|s| !s.trim().is_empty()) {
            st.stun_url = stun;
        }
        st.pending_oauth = Some(PendingOAuth {
            state: oauth_state,
            code_verifier: pkce.code_verifier,
            client_id,
            client_secret: req.client_secret.unwrap_or_default().trim().to_string(),
            redirect_uri,
            signal_url: req.signal_url.trim().to_string(),
            device_id: dev_id,
            device_name: dev_name,
        });
        st.log("Started Google OAuth PKCE flow; opening browser...");
    }

    let _ = open_browser(&pkce.auth_url);
    (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "auth_url": pkce.auth_url })),
    )
}

#[derive(Deserialize)]
struct OAuthCallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn api_oauth_callback(
    State(app): State<AppState>,
    Query(q): Query<OAuthCallbackQuery>,
) -> Html<String> {
    if let Some(err) = q.error {
        app.inner.lock().await.log(format!("Google OAuth error: {err}"));
        return Html(format!("<h2>Google Sign-In Failed</h2><p>{err}</p>"));
    }
    let Some(code) = q.code else {
        return Html("<h2>Missing authorization code</h2>".to_string());
    };
    let pending = {
        let mut st = app.inner.lock().await;
        st.pending_oauth.take()
    };
    let Some(pending) = pending else {
        return Html("<h2>No pending OAuth session</h2>".to_string());
    };
    if q.state.as_deref() != Some(pending.state.as_str()) {
        return Html("<h2>OAuth state mismatch</h2>".to_string());
    }

    let mut params = vec![
        ("code", code),
        ("client_id", pending.client_id.clone()),
        ("redirect_uri", pending.redirect_uri.clone()),
        ("grant_type", "authorization_code".to_string()),
        ("code_verifier", pending.code_verifier.clone()),
    ];
    if !pending.client_secret.is_empty() {
        params.push(("client_secret", pending.client_secret.clone()));
    }

    #[derive(Deserialize)]
    struct TokenResp {
        id_token: Option<String>,
        error: Option<String>,
        error_description: Option<String>,
    }

    let resp = app
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&params)
        .send()
        .await;

    let token_resp: TokenResp = match resp {
        Ok(r) => match r.json().await {
            Ok(j) => j,
            Err(e) => return Html(format!("<h2>Token parse error</h2><p>{e}</p>")),
        },
        Err(e) => return Html(format!("<h2>Token request failed</h2><p>{e}</p>")),
    };

    if let Some(err) = token_resp.error {
        let desc = token_resp.error_description.unwrap_or_default();
        app.inner
            .lock()
            .await
            .log(format!("Google token exchange failed: {err} {desc}"));
        return Html(format!("<h2>Token exchange failed</h2><p>{err}: {desc}</p>"));
    }

    let Some(id_token) = token_resp.id_token else {
        return Html("<h2>Google did not return an id_token</h2>".to_string());
    };

    let email = decode_jwt_email(&id_token);
    match connect_and_spawn_reader(
        &app,
        &pending.signal_url,
        &id_token,
        &pending.device_id,
        &pending.device_name,
        "google",
        email,
    )
    .await
    {
        Ok(()) => Html(
            "<html><body style='background:#0b0e14;color:#e6edf3;font-family:sans-serif;padding:40px'>
            <h2 style='color:#3fb950'>Google Sign-In Successful</h2>
            <p>Aether Host is now registered on Signaling. You can close this tab and return to the Aether Host UI.</p>
            <script>setTimeout(()=>window.close(), 1500)</script>
            </body></html>"
                .to_string(),
        ),
        Err(e) => {
            app.inner.lock().await.log(e.clone());
            Html(format!("<h2>Signaling Registration Failed</h2><p>{e}</p>"))
        }
    }
}

fn decode_jwt_email(jwt: &str) -> Option<String> {
    let payload_b64 = jwt.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    val.get("email").and_then(|v| v.as_str()).map(|s| s.to_string())
}

async fn api_auth_logout(State(app): State<AppState>) -> Json<serde_json::Value> {
    let mut st = app.inner.lock().await;
    st.signed_in = false;
    st.user_sub = None;
    st.user_email = None;
    st.devices.clear();
    st.active_qr = None;
    st.signal_tx = None;
    st.log("Signed out");
    Json(serde_json::json!({ "ok": true }))
}

async fn api_qr_create(State(app): State<AppState>) -> impl IntoResponse {
    let st = app.inner.lock().await;
    let Some(ref tx) = st.signal_tx else {
        return err_json(StatusCode::BAD_REQUEST, "Not signed in to signaling");
    };
    let _ = tx.send(SignalMsg::CreatePairQr {
        host_device_id: st.device_id.clone(),
    });
    (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
}

async fn api_qr_simulate_claim(State(app): State<AppState>) -> impl IntoResponse {
    let (signal_url, pair_token) = {
        let st = app.inner.lock().await;
        let Some(ref qr) = st.active_qr else {
            return err_json(StatusCode::BAD_REQUEST, "No active QR code to claim");
        };
        (st.signal_url.clone(), qr.pair_token.clone())
    };

    let mut client = match SignalingClient::connect_only(&signal_url).await {
        Ok(c) => c,
        Err(e) => return err_json(StatusCode::BAD_GATEWAY, format!("WS connect failed: {e}")),
    };

    let sim_id = format!("android-sim-{}", rand::random::<u16>());
    if let Err(e) = client
        .send(&SignalMsg::ClaimPairQr {
            pair_token,
            device_id: sim_id.clone(),
            device_name: "Simulated Android Phone".into(),
            noise_public_key_b64: "sim-android-pubkey".into(),
        })
        .await
    {
        return err_json(StatusCode::BAD_GATEWAY, format!("Send failed: {e}"));
    }

    match client.recv().await {
        Ok(SignalMsg::PairClaimed {
            device_token,
            user_sub,
            host_device_id,
            devices,
        }) => {
            app.inner.lock().await.log(format!(
                "Simulated Android claim succeeded! sub={user_sub}, host={host_device_id}, token_prefix={}...",
                &device_token[..device_token.len().min(22)]
            ));
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "ok": true,
                    "device_id": sim_id,
                    "user_sub": user_sub,
                    "host_device_id": host_device_id,
                    "device_token": device_token,
                    "devices_count": devices.len(),
                })),
            )
        }
        Ok(SignalMsg::Error { message }) => err_json(StatusCode::BAD_REQUEST, message),
        Ok(other) => err_json(StatusCode::BAD_GATEWAY, format!("Unexpected: {other:?}")),
        Err(e) => err_json(StatusCode::BAD_GATEWAY, format!("Recv failed: {e}")),
    }
}

async fn api_devices_refresh(State(app): State<AppState>) -> impl IntoResponse {
    let st = app.inner.lock().await;
    if let Some(ref tx) = st.signal_tx {
        let _ = tx.send(SignalMsg::ListDevices);
        (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
    } else {
        err_json(StatusCode::BAD_REQUEST, "Not signed in")
    }
}

#[derive(Deserialize)]
struct CreateInviteReq {
    mouse_kb: bool,
    gamepad: bool,
    mic: bool,
    clipboard: bool,
}

async fn api_invite_create(
    State(app): State<AppState>,
    Json(req): Json<CreateInviteReq>,
) -> impl IntoResponse {
    let st = app.inner.lock().await;
    let Some(ref tx) = st.signal_tx else {
        return err_json(StatusCode::BAD_REQUEST, "Not signed in to signaling");
    };
    let perms = build_invite_permissions(true, req.mouse_kb, req.gamepad, req.mic, req.clipboard);
    let _ = tx.send(SignalMsg::CreateInvite {
        host_device_id: st.device_id.clone(),
        permissions: perms,
    });
    (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
}

fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let escaped = url.replace('\'', "''");
        std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &format!("Start-Process '{escaped}'"),
            ])
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn()?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
    }
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port: u16 = std::env::var("AETHER_UI_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let signal_url = std::env::var("AETHER_SIGNAL_URL")
        .unwrap_or_else(|_| "ws://127.0.0.1:8443/ws".to_string());
    let stun_url = std::env::var("AETHER_STUN_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:3478".to_string());

    let mut inner = InnerState {
        signed_in: false,
        auth_mode: "none".into(),
        user_sub: None,
        user_email: None,
        signal_url,
        stun_url,
        device_id: "aether-win-host".into(),
        device_name: "Aether-Windows-Host".into(),
        devices: Vec::new(),
        active_qr: None,
        last_invite_code: None,
        logs: VecDeque::new(),
        signal_tx: None,
        pending_oauth: None,
    };
    inner.log(format!("Aether Host Test UI ready on http://127.0.0.1:{port}"));

    let state = AppState {
        inner: Arc::new(Mutex::new(inner)),
        http: reqwest::Client::new(),
        ui_port: port,
    };

    let router = Router::new()
        .route("/", get(api_index))
        .route("/oauth/callback", get(api_oauth_callback))
        .route("/api/state", get(api_state))
        .route("/api/auth/dev", post(api_auth_dev))
        .route("/api/auth/google/start", post(api_auth_google_start))
        .route("/api/auth/logout", post(api_auth_logout))
        .route("/api/qr/create", post(api_qr_create))
        .route("/api/qr/simulate-claim", post(api_qr_simulate_claim))
        .route("/api/devices/refresh", post(api_devices_refresh))
        .route("/api/invite/create", post(api_invite_create))
        .with_state(state);

    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let url = format!("http://127.0.0.1:{port}");
    println!("Aether Host Test UI listening on {url}");
    let _ = open_browser(&url);
    axum::serve(listener, router).await?;
    Ok(())
}
