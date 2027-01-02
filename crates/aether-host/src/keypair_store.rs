use aether_proto::AetherKeypair;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::{info, warn};

const KEYPAIR_FILE_NAME: &str = "host-keypair.json";

#[derive(Serialize, Deserialize)]
struct PersistedKeypair {
    private_b64: String,
    public_b64: String,
}

fn short_key_id(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", (hash >> 32) as u32)
}

fn default_keypair_path(config_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = config_path.and_then(|p| p.parent()) {
        if !dir.as_os_str().is_empty() {
            return Some(dir.join(KEYPAIR_FILE_NAME));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let dir = PathBuf::from(local_app_data).join("Aether");
            return Some(dir.join(KEYPAIR_FILE_NAME));
        }
    }
    None
}

fn try_load_keypair(path: &Path) -> Option<AetherKeypair> {
    let raw = std::fs::read_to_string(path).ok()?;
    let parsed: PersistedKeypair = serde_json::from_str(&raw).ok()?;
    let private = B64.decode(parsed.private_b64.trim()).ok()?;
    let public = B64.decode(parsed.public_b64.trim()).ok()?;
    if private.len() != 32 || public.len() != 32 {
        return None;
    }
    Some(AetherKeypair { private, public })
}

fn try_save_keypair(path: &Path, kp: &AetherKeypair) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = PersistedKeypair {
        private_b64: B64.encode(&kp.private),
        public_b64: B64.encode(&kp.public),
    };
    let Ok(json) = serde_json::to_string_pretty(&payload) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, &json).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            warn!("Could not persist host keypair at {}: {e}", path.display());
        }
    }
}

/// Loads the persistent Noise_XX host static keypair if available, or creates and saves one.
pub fn load_or_create_host_keypair(config_path: Option<&Path>) -> anyhow::Result<AetherKeypair> {
    let path_opt = default_keypair_path(config_path);
    if let Some(ref path) = path_opt {
        if let Some(kp) = try_load_keypair(path) {
            info!(
                "Loaded persistent host keypair id={} from {}",
                short_key_id(&kp.public),
                path.display()
            );
            return Ok(kp);
        }
    }
    let kp = AetherKeypair::generate()?;
    if let Some(ref path) = path_opt {
        try_save_keypair(path, &kp);
        info!(
            "Generated and saved persistent host keypair id={} at {}",
            short_key_id(&kp.public),
            path.display()
        );
    } else {
        info!("Generated ephemeral host keypair id={}", short_key_id(&kp.public));
    }
    Ok(kp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_reloads_host_keypair() {
        let dir = std::env::temp_dir().join(format!("aether-kp-test-{}", std::process::id()));
        let cfg = dir.join("host.json");
        let _ = std::fs::remove_dir_all(&dir);

        let kp1 = load_or_create_host_keypair(Some(&cfg)).unwrap();
        let kp2 = load_or_create_host_keypair(Some(&cfg)).unwrap();
        assert_eq!(kp1.public, kp2.public);
        assert_eq!(kp1.private, kp2.private);
        assert!(dir.join(KEYPAIR_FILE_NAME).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
