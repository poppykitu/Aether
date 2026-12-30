use crate::state::AppState;
use crate::ws_handler;
use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/auth/google/config", get(google_oauth_config))
        .route("/auth/google/exchange", post(google_oauth_exchange))
        .route("/auth/google/session", post(google_oauth_session))
        .route("/ws", get(ws_handler))
        .with_state(state)
}

async fn google_oauth_config(State(state): State<AppState>) -> impl IntoResponse {
    if state.google_client_id.is_none() && state.google_web_client_id.is_none() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": "Google OAuth chưa được cấu hình trên server" })),
        );
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "client_id": state.google_client_id,
            "web_client_id": state.google_web_client_id,
        })),
    )
}

#[derive(Deserialize)]
struct GoogleSessionReq {
    id_token: String,
    device_id: String,
}

async fn google_oauth_session(
    State(state): State<AppState>,
    Json(req): Json<GoogleSessionReq>,
) -> impl IntoResponse {
    match state.verify_google_id_token(&req.id_token).await {
        Ok((sub, email)) => {
            let dev_id = if req.device_id.trim().is_empty() {
                "aether-android".to_string()
            } else {
                req.device_id.trim().to_string()
            };
            let device_token = state.mint_device_token(&sub, &dev_id);
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "device_token": device_token,
                    "user_sub": sub,
                    "email": email,
                })),
            )
        }
        Err(e) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": format!("Google auth failed: {e}") })),
        ),
    }
}

#[derive(Deserialize)]
struct GoogleExchangeReq {
    code: String,
    redirect_uri: String,
    code_verifier: String,
}

async fn google_oauth_exchange(
    State(state): State<AppState>,
    Json(req): Json<GoogleExchangeReq>,
) -> impl IntoResponse {
    let (Some(ref cid), Some(ref secret)) = (&state.google_client_id, &state.google_client_secret)
    else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": "Google OAuth chưa được cấu hình trên server" })),
        );
    };

    let params = [
        ("code", req.code.as_str()),
        ("client_id", cid.as_str()),
        ("client_secret", secret.as_str()),
        ("redirect_uri", req.redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", req.code_verifier.as_str()),
    ];

    #[derive(Deserialize)]
    struct TokenResp {
        id_token: Option<String>,
        error: Option<String>,
        error_description: Option<String>,
    }

    let resp = match state
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&params)
        .send()
        .await
    {
        Ok(r) => match r.json::<TokenResp>().await {
            Ok(j) => j,
            Err(e) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(serde_json::json!({ "error": format!("Token parse error: {e}") })),
                );
            }
        },
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": format!("Token request failed: {e}") })),
            );
        }
    };

    if let Some(err) = resp.error {
        let desc = resp.error_description.unwrap_or_default();
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": format!("{err}: {desc}") })),
        );
    }

    let Some(id_token) = resp.id_token else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": "Google did not return an id_token" })),
        );
    };

    (
        StatusCode::OK,
        Json(serde_json::json!({ "id_token": id_token })),
    )
}
