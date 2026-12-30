use crate::jstr;
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_proto::AetherKeypair;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeDiscoverDevices<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    signal_ws_url: JString<'local>,
    google_token: JString<'local>,
) -> jstring {
    let url = jstr(&mut env, &signal_ws_url);
    let token = jstr(&mut env, &google_token);
    let json = tokio::runtime::Runtime::new()
        .ok()
        .map(|rt| {
            rt.block_on(async move {
                match SignalingClient::connect_and_register(
                    &url,
                    &token,
                    "aether-android-probe",
                    "Aether-Android",
                    false,
                    "",
                )
                .await
                {
                    Ok((_, _, devices)) => serde_json::json!({
                        "ok": true,
                        "devices": devices
                    })
                    .to_string(),
                    Err(e) => serde_json::json!({
                        "ok": false,
                        "error": format!("{e}")
                    })
                    .to_string(),
                }
            })
        })
        .unwrap_or_else(|| {
            serde_json::json!({
                "ok": false,
                "error": "Failed to initialize Tokio runtime"
            })
            .to_string()
        });
    env.new_string(json).expect("alloc jstring").into_raw()
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeClaimPairQr<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    signal_ws_url: JString<'local>,
    pair_token: JString<'local>,
    device_id: JString<'local>,
    device_name: JString<'local>,
) -> jstring {
    let url = jstr(&mut env, &signal_ws_url);
    let token = jstr(&mut env, &pair_token);
    let dev_id = jstr(&mut env, &device_id);
    let dev_name = jstr(&mut env, &device_name);

    let json = tokio::runtime::Runtime::new()
        .ok()
        .map(|rt| {
            rt.block_on(async move {
                let res: anyhow::Result<serde_json::Value> = async {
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
                        let msg = sig.recv().await?;
                        match msg {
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
                                    "devices": devices,
                                }));
                            }
                            SignalMsg::Error { message } => {
                                anyhow::bail!("{message}");
                            }
                            _ => continue,
                        }
                    }
                }
                .await;

                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({
                        "ok": false,
                        "error": format!("{e:#}"),
                    })
                    .to_string(),
                }
            })
        })
        .unwrap_or_else(|| r#"{"ok":false,"error":"tokio runtime init failed"}"#.to_string());

    env.new_string(json).expect("alloc jstring").into_raw()
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeApproveLoginQr<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    signal_ws_url: JString<'local>,
    auth_token: JString<'local>,
    login_token: JString<'local>,
) -> jstring {
    let url = jstr(&mut env, &signal_ws_url);
    let token = jstr(&mut env, &auth_token);
    let login_tok = jstr(&mut env, &login_token);

    let json = tokio::runtime::Runtime::new()
        .ok()
        .map(|rt| {
            rt.block_on(async move {
                let res: anyhow::Result<serde_json::Value> = async {
                    let (mut sig, _sub, _devices) = SignalingClient::connect_and_register(
                        &url,
                        &token,
                        "aether-android-approver",
                        "Aether-Android",
                        false,
                        "",
                    )
                    .await?;
                    sig.send(&SignalMsg::ApproveLoginQr {
                        login_token: login_tok,
                    })
                    .await?;
                    loop {
                        let msg = sig.recv().await?;
                        match msg {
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
                                    "error": if ok { "" } else { message.as_str() },
                                }));
                            }
                            SignalMsg::Error { message } => {
                                anyhow::bail!("{message}");
                            }
                            _ => continue,
                        }
                    }
                }
                .await;

                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({
                        "ok": false,
                        "error": format!("{e:#}"),
                    })
                    .to_string(),
                }
            })
        })
        .unwrap_or_else(|| r#"{"ok":false,"error":"tokio runtime init failed"}"#.to_string());

    env.new_string(json).expect("alloc jstring").into_raw()
}
