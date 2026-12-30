use aether_nat::signaling_client::{DeviceRecord, SignalMsg};
use aether_proto::ClientPermissions;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc;

pub const PAIR_QR_TTL_SECS: u64 = 120;
const DEVICE_TOKEN_TTL_SECS: u64 = 90 * 24 * 3600;

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        k[..32].copy_from_slice(&digest);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteRecord {
    pub invite_code: String,
    pub host_device_id: String,
    pub host_owner_sub: String,
    pub permissions: ClientPermissions,
}

#[derive(Debug, Clone)]
pub struct PairRecord {
    pub host_device_id: String,
    pub host_owner_sub: String,
    pub expires_at_unix: u64,
}

#[derive(Clone)]
pub struct PendingLoginRecord {
    pub device_id: String,
    pub device_name: String,
    pub is_host: bool,
    pub noise_public_key_b64: String,
    pub expires_at_unix: u64,
    pub tx: mpsc::UnboundedSender<SignalMsg>,
    pub conn_id: u64,
    pub current_device_id: Arc<std::sync::Mutex<Option<String>>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct DeviceTokenPayload {
    sub: String,
    dev: String,
    exp: u64,
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub struct PeerConn {
    pub conn_id: u64,
    pub record: DeviceRecord,
    pub tx: mpsc::UnboundedSender<SignalMsg>,
}

#[derive(Clone)]
pub struct AppState {
    pub peers: Arc<DashMap<String, PeerConn>>,
    pub invites: Arc<DashMap<String, InviteRecord>>,
    pub pair_tokens: Arc<DashMap<String, PairRecord>>,
    pub login_tokens: Arc<DashMap<String, PendingLoginRecord>>,
    pub auth_secret: Arc<Vec<u8>>,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub google_web_client_id: Option<String>,
    pub google_android_client_id: Option<String>,
    #[cfg(test)]
    pub allow_test_dev_tokens: bool,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn mint_device_token(&self, user_sub: &str, device_id: &str) -> String {
        let payload = DeviceTokenPayload {
            sub: user_sub.to_string(),
            dev: device_id.to_string(),
            exp: unix_now() + DEVICE_TOKEN_TTL_SECS,
        };
        let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap_or_default());
        let sig = hmac_sha256(&self.auth_secret, payload_b64.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
        format!("aether_dev:{payload_b64}.{sig_b64}")
    }

    pub fn verify_device_token(&self, token: &str) -> anyhow::Result<String> {
        let rest = token
            .strip_prefix("aether_dev:")
            .ok_or_else(|| anyhow::anyhow!("invalid device token prefix"))?;
        let (payload_b64, sig_b64) = rest
            .split_once('.')
            .ok_or_else(|| anyhow::anyhow!("malformed device token"))?;
        let sig = URL_SAFE_NO_PAD.decode(sig_b64)?;
        let expected = hmac_sha256(&self.auth_secret, payload_b64.as_bytes());
        if !ct_eq(&sig, &expected) {
            anyhow::bail!("device token signature mismatch");
        }
        let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64)?;
        let payload: DeviceTokenPayload = serde_json::from_slice(&payload_bytes)?;
        if payload.exp < unix_now() {
            anyhow::bail!("device token expired");
        }
        Ok(payload.sub)
    }

    pub async fn verify_google_id_token(
        &self,
        token: &str,
    ) -> anyhow::Result<(String, Option<String>)> {
        #[derive(Deserialize)]
        struct TokenInfo {
            sub: String,
            aud: Option<String>,
            email: Option<String>,
        }
        let resp: TokenInfo = self
            .http
            .get("https://oauth2.googleapis.com/tokeninfo")
            .query(&[("id_token", token)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let mut allowed: Vec<String> = Vec::new();
        for opt in [
            &self.google_client_id,
            &self.google_web_client_id,
            &self.google_android_client_id,
        ]
        .into_iter()
        .flatten()
        {
            allowed.extend(
                opt.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
        if !allowed.is_empty() {
            let aud = resp.aud.as_deref().unwrap_or("");
            if !allowed.iter().any(|a| a == aud) {
                anyhow::bail!("Google token audience mismatch");
            }
        }
        Ok((resp.sub, resp.email))
    }

    pub async fn verify_auth_token(&self, token: &str) -> anyhow::Result<String> {
        if token.starts_with("aether_dev:") {
            return self.verify_device_token(token);
        }
        #[cfg(test)]
        if self.allow_test_dev_tokens && token.starts_with("dev:") {
            return Ok(token.strip_prefix("dev:").unwrap_or(token).to_string());
        }
        if token.starts_with("dev:") {
            anyhow::bail!("dev tokens are disabled in production");
        }
        let (sub, _) = self.verify_google_id_token(token).await?;
        Ok(sub)
    }

    pub fn devices_for_owner(&self, owner_sub: &str) -> Vec<DeviceRecord> {
        self.peers
            .iter()
            .filter(|p| p.record.owner_sub == owner_sub)
            .map(|p| p.record.clone())
            .collect()
    }
}
