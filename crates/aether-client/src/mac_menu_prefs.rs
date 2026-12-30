use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// macOS-only Menu Bar preferences stored separately so the app's base
/// `aether-config.json` / `StreamSettings` is never mutated or broken.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct MacMenuPrefs {
    pub hud_collapsed: bool,
    pub hud_show_fps: bool,
    pub hud_show_codec: bool,
    pub hud_show_bitrate: bool,
    pub hud_show_rtt: bool,
    pub hud_show_jitter: bool,
    pub hud_show_loss: bool,
    pub keep_aspect: bool,
    pub mouse_sens_pct: u32,
}

impl Default for MacMenuPrefs {
    fn default() -> Self {
        Self {
            hud_collapsed: false,
            hud_show_fps: true,
            hud_show_codec: true,
            hud_show_bitrate: true,
            hud_show_rtt: true,
            hud_show_jitter: false,
            hud_show_loss: true,
            keep_aspect: true,
            mouse_sens_pct: 100,
        }
    }
}

impl MacMenuPrefs {
    pub(crate) fn default_path() -> Option<PathBuf> {
        let home = std::env::var("HOME").ok()?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("app.aether.stream")
                .join("mac-menu-prefs.json"),
        )
    }

    pub(crate) fn load() -> Self {
        Self::default_path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub(crate) fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut prefs: Self = serde_json::from_str(&raw).unwrap_or_default();
        prefs.mouse_sens_pct = prefs.mouse_sens_pct.clamp(40, 300);
        prefs
    }

    pub(crate) fn save(&self) {
        if let Some(path) = Self::default_path() {
            self.save_to(&path);
        }
    }

    pub(crate) fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

/// Read-only stream settings inherited from the in-app `StreamSettings` via env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InheritedStreamEnv {
    pub bitrate_kbps: u32,
    pub encode_scale_pct: u32,
    pub show_hud: bool,
    pub audio_muted: bool,
    pub output_index: Option<u32>,
}

impl InheritedStreamEnv {
    pub(crate) fn from_env() -> Self {
        let bitrate_kbps = std::env::var("AETHER_MAX_BITRATE_KBPS")
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(0);
        let encode_scale_pct = match std::env::var("AETHER_RENDER_SCALE")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "100" => 100,
            "75" => 75,
            "50" => 50,
            _ => 0,
        };
        let show_hud = std::env::var("AETHER_SHOW_HUD")
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let audio_muted = std::env::var("AETHER_AUDIO_MUTED")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let output_index = std::env::var("AETHER_OUTPUT_INDEX")
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        Self {
            bitrate_kbps,
            encode_scale_pct,
            show_hud,
            audio_muted,
            output_index,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_prefs_roundtrip_and_clamp() {
        let dir = std::env::temp_dir().join(format!("aether_prefs_test_{}", std::process::id()));
        let path = dir.join("mac-menu-prefs.json");
        let prefs = MacMenuPrefs {
            hud_collapsed: true,
            hud_show_jitter: true,
            keep_aspect: false,
            mouse_sens_pct: 999,
            ..Default::default()
        };
        prefs.save_to(&path);
        let loaded = MacMenuPrefs::load_from(&path);
        assert!(loaded.hud_collapsed);
        assert!(loaded.hud_show_jitter);
        assert!(!loaded.keep_aspect);
        assert_eq!(loaded.mouse_sens_pct, 300);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
