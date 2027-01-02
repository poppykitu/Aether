use crate::{cstr_to_string, string_to_cstr};
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_proto::AetherKeypair;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::os::raw::c_char;
use std::time::Duration;

const SIGNAL_OP_TIMEOUT: Duration = Duration::from_secs(15);

fn run_json_op<F>(fut_builder: impl FnOnce() -> F) -> *mut c_char
where
    F: std::future::Future<Output = anyhow::Result<serde_json::Value>>,
{
    let json = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
        .map(|rt| {
            rt.block_on(async move {
                let res = match tokio::time::timeout(SIGNAL_OP_TIMEOUT, fut_builder()).await {
                    Ok(inner) => inner,
                    Err(_) => Err(anyhow::anyhow!("Hết thời gian kết nối tới máy chủ Signaling")),
                };
                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({
                        "ok": false,
                        "error": format!("{e:#}")
                    })
                    .to_string(),
                }
            })
        })
        .unwrap_or_else(|| r#"{"ok":false,"error":"Failed to initialize Tokio runtime"}"#.to_string());
    string_to_cstr(json)
}

#[no_mangle]
pub extern "C" fn aether_ios_discover_devices(
    signal_ws_url: *const c_char,
    auth_token: *const c_char,
) -> *mut c_char {
    let url = cstr_to_string(signal_ws_url);
    let token = cstr_to_string(auth_token);
    run_json_op(move || async move {
        let (_, user_sub, devices) = SignalingClient::connect_and_register(
            &url,
            &token,
            "aether-ios-probe",
            "Aether-iPhone",
            false,
            "",
        )
        .await?;
        Ok(serde_json::json!({
            "ok": true,
            "user_sub": user_sub,
            "devices": devices
        }))
    })
}

#[no_mangle]
pub extern "C" fn aether_ios_claim_pair_qr(
    signal_ws_url: *const c_char,
    pair_token: *const c_char,
    device_id: *const c_char,
    device_name: *const c_char,
) -> *mut c_char {
    let url = cstr_to_string(signal_ws_url);
    let token = cstr_to_string(pair_token);
    let dev_id = cstr_to_string(device_id);
    let dev_name = cstr_to_string(device_name);

    run_json_op(move || async move {
        let mut sig = SignalingClient::connect_only(&url).await?;
        let kp = AetherKeypair::generate()?;
        sig.send(&SignalMsg::ClaimPairQr {
            pair_token: token,
            device_id: dev_id,
            device_name: dev_name,
            noise_public_key_b64: B64.encode(&kp.public),
        })
        .await?;
        loop {
            match sig.recv().await? {
                SignalMsg::PairClaimed {
                    device_token,
                    user_sub,
                    host_device_id,
                    devices,
                } => {
                    return Ok(serde_json::json!({
                        "ok": true,
                        "device_token": device_token,
                        "user_sub": user_sub,
                        "host_device_id": host_device_id,
                        "devices": devices
                    }));
                }
                SignalMsg::Error { message } => anyhow::bail!("{message}"),
                _ => continue,
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn aether_ios_approve_login_qr(
    signal_ws_url: *const c_char,
    auth_token: *const c_char,
    login_token: *const c_char,
) -> *mut c_char {
    let url = cstr_to_string(signal_ws_url);
    let token = cstr_to_string(auth_token);
    let login_tok = cstr_to_string(login_token);

    run_json_op(move || async move {
        let (mut sig, _sub, _devices) = SignalingClient::connect_and_register(
            &url,
            &token,
            "aether-ios-approver",
            "Aether-iPhone",
            false,
            "",
        )
        .await?;
        sig.send(&SignalMsg::ApproveLoginQr {
            login_token: login_tok,
        })
        .await?;
        loop {
            match sig.recv().await? {
                SignalMsg::LoginQrResult {
                    ok,
                    device_id,
                    device_name,
                    message,
                } => {
                    return Ok(serde_json::json!({
                        "ok": ok,
                        "device_id": device_id,
                        "device_name": device_name,
                        "error": if ok { "" } else { message.as_str() }
                    }));
                }
                SignalMsg::Error { message } => anyhow::bail!("{message}"),
                _ => continue,
            }
        }
    })
}
