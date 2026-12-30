use crate::commands::connect_and_spawn_reader;
use crate::state::{url_encode, AppState, PendingOAuth, DEFAULT_OAUTH_PORT};
use axum::{
    extract::{Query, State},
    response::Html,
    routing::get,
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use tauri::AppHandle;
use tokio::sync::oneshot;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkceChallenge {
    pub code_verifier: String,
    pub code_challenge: String,
    pub auth_url: String,
}

/// Converts `ws://host:port/ws` or `wss://host:port/ws` into `http://host:port` / `https://host:port`.
pub fn signal_http_base(signal_url: &str) -> String {
    let trimmed = signal_url.trim().trim_end_matches('/');
    let without_ws = trimmed.strip_suffix("/ws").unwrap_or(trimmed);
    let base = if let Some(rest) = without_ws.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = without_ws.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        without_ws.to_string()
    };
    if base.contains(".supabase.co") && !base.contains("/functions/v1/") {
        format!("{base}/functions/v1/signaling-api")
    } else {
        base
    }
}

/// Fetches the public Google OAuth `client_id` from `aether-signaling` so the client
/// never needs to embed or ask users for OAuth credentials.
pub async fn fetch_google_client_id(
    http: &reqwest::Client,
    signal_url: &str,
) -> Result<String, String> {
    let url = format!("{}/auth/google/config", signal_http_base(signal_url));
    #[derive(Deserialize)]
    struct CfgResp {
        client_id: Option<String>,
        error: Option<String>,
    }
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Không thể lấy cấu hình Google OAuth từ server: {e}"))?;
    let body: CfgResp = resp
        .json()
        .await
        .map_err(|e| format!("Phản hồi cấu hình Google OAuth không hợp lệ: {e}"))?;
    if let Some(err) = body.error {
        return Err(err);
    }
    body.client_id
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Server chưa cấu hình Google OAuth Client ID.".to_string())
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

pub fn decode_jwt_email(jwt: &str) -> Option<String> {
    let payload_b64 = jwt.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    val.get("email")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

#[derive(Clone)]
struct CallbackCtx {
    app_state: AppState,
    app_handle: AppHandle,
}

#[derive(Deserialize)]
struct OAuthCallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

fn callback_html(ok: bool, title: &str, body: &str) -> Html<String> {
    let accent = if ok { "#3fb950" } else { "#f85149" };
    let script = if ok {
        "<script>setTimeout(()=>window.close(), 1800)</script>"
    } else {
        ""
    };
    Html(format!(
        "<!doctype html><html><head><meta charset='utf-8'/><title>Aether</title></head>
        <body style='margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#0b0e14;color:#e6edf3;font-family:Inter,Segoe UI,sans-serif;'>
          <div style='background:#131824;border:1px solid #232b3d;border-radius:20px;padding:32px 36px;max-width:440px;text-align:center;'>
            <h2 style='margin:0 0 10px 0;color:{accent};font-size:20px;'>{title}</h2>
            <p style='margin:0;color:#8b949e;font-size:14px;line-height:1.5;'>{body}</p>
          </div>
          {script}
        </body></html>"
    ))
}

async fn handle_oauth_callback(
    State(ctx): State<CallbackCtx>,
    Query(q): Query<OAuthCallbackQuery>,
) -> Html<String> {
    let app = &ctx.app_state;
    let handle = &ctx.app_handle;

    if let Some(err) = q.error {
        {
            let mut st = app.inner.lock().await;
            st.oauth_pending = false;
            st.pending_oauth = None;
            st.last_error = Some(format!("Đăng nhập Google thất bại: {err}"));
            st.log(format!("Google OAuth error: {err}"));
            if let Some(tx) = st.oauth_shutdown.take() {
                let _ = tx.send(());
            }
        }
        app.emit_state(handle).await;
        return callback_html(false, "Đăng nhập Google thất bại", &err);
    }

    let Some(code) = q.code else {
        return callback_html(
            false,
            "Thiếu mã xác thực",
            "Không nhận được authorization code từ Google.",
        );
    };

    let pending: Option<PendingOAuth> = {
        let mut st = app.inner.lock().await;
        st.oauth_pending = false;
        if let Some(tx) = st.oauth_shutdown.take() {
            let _ = tx.send(());
        }
        st.pending_oauth.take()
    };

    let Some(pending) = pending else {
        app.emit_state(handle).await;
        return callback_html(
            false,
            "Phiên đăng nhập đã hết hạn",
            "Vui lòng thử lại từ ứng dụng Aether.",
        );
    };

    if q.state.as_deref() != Some(pending.state.as_str()) {
        {
            let mut st = app.inner.lock().await;
            st.last_error = Some("Xác thực OAuth không khớp trạng thái (state mismatch).".into());
        }
        app.emit_state(handle).await;
        return callback_html(
            false,
            "Lỗi bảo mật OAuth",
            "Trạng thái xác thực không khớp.",
        );
    }

    #[derive(Deserialize)]
    struct TokenResp {
        id_token: Option<String>,
        error: Option<String>,
    }

    let exchange_url = format!(
        "{}/auth/google/exchange",
        signal_http_base(&pending.signal_url)
    );
    let resp = app
        .http
        .post(&exchange_url)
        .json(&serde_json::json!({
            "code": code,
            "redirect_uri": pending.redirect_uri,
            "code_verifier": pending.code_verifier,
        }))
        .send()
        .await;

    let token_resp: TokenResp = match resp {
        Ok(r) => match r.json().await {
            Ok(j) => j,
            Err(e) => {
                let msg = format!("Không thể đọc phản hồi token từ Signaling: {e}");
                app.inner.lock().await.last_error = Some(msg.clone());
                app.emit_state(handle).await;
                return callback_html(false, "Lỗi xác thực", &msg);
            }
        },
        Err(e) => {
            let msg = format!("Không thể kết nối tới Signaling OAuth exchange: {e}");
            app.inner.lock().await.last_error = Some(msg.clone());
            app.emit_state(handle).await;
            return callback_html(false, "Lỗi kết nối", &msg);
        }
    };

    if let Some(err) = token_resp.error {
        {
            let mut st = app.inner.lock().await;
            st.last_error = Some(format!("Google từ chối cấp token: {err}"));
            st.log(format!("Google token exchange failed: {err}"));
        }
        app.emit_state(handle).await;
        return callback_html(false, "Đăng nhập thất bại", &err);
    }

    let Some(id_token) = token_resp.id_token else {
        app.inner.lock().await.last_error = Some("Google không trả về id_token.".into());
        app.emit_state(handle).await;
        return callback_html(
            false,
            "Thiếu id_token",
            "Google không trả về id_token hợp lệ.",
        );
    };

    let email = decode_jwt_email(&id_token);

    // Exchange short-lived Google id_token for a persistent 90-day HMAC device_token
    // so both UI and the spawned aether-host process share a stable credential.
    let session_url = format!(
        "{}/auth/google/session",
        signal_http_base(&pending.signal_url)
    );
    let persistent_token = match app
        .http
        .post(&session_url)
        .json(&serde_json::json!({
            "id_token": &id_token,
            "device_id": &pending.device_id,
        }))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => {
            r.json::<serde_json::Value>().await.ok().and_then(|v| {
                v.get("device_token")
                    .and_then(|t| t.as_str())
                    .map(|s| s.to_string())
            })
        }
        _ => None,
    };

    let effective_token = persistent_token.clone().unwrap_or(id_token);
    match connect_and_spawn_reader(
        app,
        handle,
        &pending.signal_url,
        &effective_token,
        &pending.device_id,
        &pending.device_name,
        "google",
        email,
        persistent_token,
    )
    .await
    {
        Ok(()) => callback_html(
            true,
            "Đăng nhập Aether thành công",
            "Bạn có thể đóng tab này và quay lại ứng dụng Aether trên Windows.",
        ),
        Err(e) => {
            {
                let mut st = app.inner.lock().await;
                st.last_error = Some(e.clone());
                st.log(e.clone());
            }
            app.emit_state(handle).await;
            callback_html(false, "Đăng ký Signaling thất bại", &e)
        }
    }
}

/// Spawns a temporary localhost callback server for Google OAuth PKCE.
/// Returns the exact redirect URI (e.g. `http://127.0.0.1:48080/oauth/callback`).
pub async fn spawn_oauth_callback_server(
    app_state: AppState,
    app_handle: AppHandle,
) -> Result<(String, oneshot::Sender<()>), String> {
    let preferred: SocketAddr = ([127, 0, 0, 1], DEFAULT_OAUTH_PORT).into();
    let listener = match tokio::net::TcpListener::bind(preferred).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|e| format!("Không thể mở cổng OAuth callback cục bộ: {e}"))?,
    };
    let port = listener
        .local_addr()
        .map_err(|e| format!("Không thể lấy cổng callback: {e}"))?
        .port();

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let router = Router::new()
        .route("/oauth/callback", get(handle_oauth_callback))
        .with_state(CallbackCtx {
            app_state,
            app_handle,
        });

    tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    Ok((
        format!("http://127.0.0.1:{port}/oauth/callback"),
        shutdown_tx,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_auth_url_contains_s256_challenge() {
        let pkce = build_google_pkce_auth_url(
            "test-client.apps.googleusercontent.com",
            "http://127.0.0.1:48080/oauth/callback",
            "state-xyz",
        );
        assert!(!pkce.code_verifier.is_empty());
        assert!(!pkce.code_challenge.is_empty());
        assert!(pkce.auth_url.contains("code_challenge_method=S256"));
        assert!(pkce
            .auth_url
            .contains("client_id=test-client.apps.googleusercontent.com"));
        assert!(pkce.auth_url.contains("state=state-xyz"));
    }

    #[test]
    fn jwt_email_decoding() {
        let payload = URL_SAFE_NO_PAD.encode(r#"{"sub":"123","email":"user@aether.app"}"#);
        let fake_jwt = format!("hdr.{payload}.sig");
        assert_eq!(
            decode_jwt_email(&fake_jwt).as_deref(),
            Some("user@aether.app")
        );
    }
}
