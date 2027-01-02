use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/poppykitu/Aether/releases/latest";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: u64,
    pub asset_sha256: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// Parses `vX.Y.Z` / `X.Y.Z` (ignoring optional `-prerelease` / `+build` suffix).
fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

fn is_allowed_download_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://github.com/poppykitu/aether/releases/download/")
        || lower.starts_with("https://objects.githubusercontent.com/")
}

fn parse_sha256_digest(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    let hex = s.strip_prefix("sha256:").or_else(|| s.strip_prefix("SHA256:"))?;
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn select_platform_asset<'a>(assets: &'a [GhAsset], target_os: &str) -> Option<&'a GhAsset> {
    match target_os {
        "windows" => assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("Aether-Setup.exe")),
        "macos" => assets
            .iter()
            .find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".dmg") && n.contains("aarch64")
            })
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
            }),
        _ => None,
    }
}

fn verify_downloaded_file(
    bytes: &[u8],
    expected_size: u64,
    expected_sha256: Option<&str>,
    target_os: &str,
) -> Result<(), String> {
    if bytes.len() < 1024 {
        return Err("Tệp cập nhật quá nhỏ hoặc bị hỏng.".to_string());
    }
    if expected_size > 0 && bytes.len() as u64 != expected_size {
        return Err(format!(
            "Kích thước tệp không khớp (tải {} byte, mong đợi {} byte).",
            bytes.len(),
            expected_size
        ));
    }
    if target_os == "windows" && !bytes.starts_with(b"MZ") {
        return Err("Tệp cập nhật Windows không hợp lệ (thiếu PE header MZ).".to_string());
    }
    if let Some(expected_hex) = expected_sha256 {
        let digest = Sha256::digest(bytes);
        let actual_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        if actual_hex != expected_hex.to_ascii_lowercase() {
            return Err("Kiểm tra SHA-256 thất bại — tệp tải về có thể bị lỗi.".to_string());
        }
    }
    Ok(())
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("Aether-Desktop/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| format!("Không thể khởi tạo HTTP client: {e}"))
}

#[tauri::command]
pub fn get_app_version() -> String {
    CURRENT_VERSION.to_string()
}

#[tauri::command]
pub async fn check_for_update() -> Result<UpdateInfo, String> {
    let client = build_http_client(12)?;
    let resp = client
        .get(GITHUB_LATEST_RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Không thể kiểm tra cập nhật: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API trả mã lỗi HTTP {}.", resp.status()));
    }
    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("Không đọc được dữ liệu bản phát hành: {e}"))?;

    let latest_version = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer_version(CURRENT_VERSION, &rel.tag_name);
    let target_os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "other"
    };
    let asset = select_platform_asset(&rel.assets, target_os);

    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        update_available,
        release_url: rel.html_url,
        release_notes: rel.body.trim().chars().take(600).collect(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size).unwrap_or(0),
        asset_sha256: asset.and_then(|a| parse_sha256_digest(a.digest.as_deref())),
        published_at: rel.published_at,
    })
}

#[tauri::command]
pub async fn download_and_install_update(
    asset_url: String,
    asset_name: String,
    asset_size: u64,
    asset_sha256: Option<String>,
) -> Result<String, String> {
    if !is_allowed_download_url(&asset_url) {
        return Err("Đường dẫn tải cập nhật không thuộc nguồn GitHub Releases hợp lệ.".to_string());
    }
    let safe_name = Path::new(&asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| "Tên tệp cập nhật không hợp lệ.".to_string())?;

    let client = build_http_client(180)?;
    let resp = client
        .get(&asset_url)
        .send()
        .await
        .map_err(|e| format!("Tải bản cập nhật thất bại: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Tải bản cập nhật thất bại (HTTP {}).", resp.status()));
    }
    if !is_allowed_download_url(resp.url().as_str()) {
        return Err("Chuyển hướng tải về sang nguồn không hợp lệ.".to_string());
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Lỗi đọc dữ liệu cập nhật: {e}"))?;

    let target_os = if cfg!(target_os = "windows") { "windows" } else { "macos" };
    verify_downloaded_file(&bytes, asset_size, asset_sha256.as_deref(), target_os)?;

    let dir = std::env::temp_dir().join("aether-updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục tạm: {e}"))?;
    let dest = dir.join(safe_name);
    std::fs::write(&dest, &bytes).map_err(|e| format!("Không ghi được tệp cập nhật: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new(&dest)
            .arg("--update")
            .spawn()
            .map_err(|e| format!("Không mở được trình cập nhật: {e}"))?;
        return Ok(format!("Đã tải và mở trình cập nhật: {safe_name}"));
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&dest)
            .spawn()
            .map_err(|e| format!("Không mở được tệp DMG: {e}"))?;
        return Ok(format!("Đã tải và mở bộ cài: {safe_name}"));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    Ok(dest.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("v0.2.1"), Some((0, 2, 1)));
        assert_eq!(parse_semver("0.2.0-macos.1"), Some((0, 2, 0)));
        assert!(is_newer_version("0.2.0", "v0.2.1"));
        assert!(is_newer_version("0.2.9", "0.3.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.1", "v0.2.0"));
    }

    #[test]
    fn url_allowlist_blocks_untrusted_sources() {
        assert!(is_allowed_download_url(
            "https://github.com/poppykitu/Aether/releases/download/v0.2.1/Aether-Setup.exe"
        ));
        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-123"
        ));
        assert!(!is_allowed_download_url("http://github.com/poppykitu/Aether/releases/download/v0.2.1/Aether-Setup.exe"));
        assert!(!is_allowed_download_url("https://evil.example.com/Aether-Setup.exe"));
    }

    #[test]
    fn selects_expected_asset_per_os() {
        let assets = vec![
            GhAsset { name: "Aether_0.2.1_aarch64.dmg".into(), browser_download_url: "u1".into(), size: 1, digest: None },
            GhAsset { name: "Aether-Setup.exe".into(), browser_download_url: "u2".into(), size: 2, digest: None },
            GhAsset { name: "Aether_0.2.1_unsigned.ipa".into(), browser_download_url: "u3".into(), size: 3, digest: None },
        ];
        assert_eq!(select_platform_asset(&assets, "windows").unwrap().name, "Aether-Setup.exe");
        assert_eq!(select_platform_asset(&assets, "macos").unwrap().name, "Aether_0.2.1_aarch64.dmg");
        assert!(select_platform_asset(&assets, "linux").is_none());
    }

    #[test]
    fn verifies_size_sha256_and_pe_magic() {
        let mut payload = vec![b'M', b'Z'];
        payload.resize(2048, 0x42);
        let hex: String = Sha256::digest(&payload).iter().map(|b| format!("{b:02x}")).collect();
        let digest = parse_sha256_digest(Some(&format!("sha256:{hex}"))).unwrap();
        assert!(verify_downloaded_file(&payload, payload.len() as u64, Some(&digest), "windows").is_ok());
        assert!(verify_downloaded_file(&payload, payload.len() as u64, Some(&"0".repeat(64)), "windows").is_err());
        assert!(verify_downloaded_file(&payload, 9999, Some(&digest), "windows").is_err());
        let mut bad_pe = vec![0u8; 2048];
        bad_pe[0] = b'X';
        assert!(verify_downloaded_file(&bad_pe, 2048, None, "windows").is_err());
    }
}
