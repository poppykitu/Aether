use crate::config::ClientConfig;
use crate::mac_menu_prefs::{InheritedStreamEnv, MacMenuPrefs};
use aether_mac_native::{HudData, MenuAction, MenuState};

/// Outcome of applying a native macOS Menu Bar action during a live session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuOutcome {
    None,
    Renegotiate,
    SwitchDisplay(i32),
    RequestIdr,
    SendKeyCombo(i32),
    SyncClipboard,
    CopyLog,
    Disconnect,
    ToggleFullscreen,
    ResizePreset(i32),
}

/// Mutable in-session macOS streaming & HUD settings mirrored to `NSApp.mainMenu`.
#[derive(Debug, Clone)]
pub(crate) struct MacLiveSettings {
    pub fps: u32,
    pub codec_pref: u8, // 0=auto, 1=hevc, 2=h264
    pub bitrate_kbps: u32, // 0=auto
    pub resolution: u8, // 0=native, 1=1440p, 2=1080p, 3=720p
    pub encode_scale_pct: u32, // 0=auto
    pub use_vdd: bool,
    pub display_index: Option<u32>,
    pub audio_muted: bool,
    pub mouse_locked: bool,
    pub mouse_sens_pct: u32,
    pub show_hud: bool,
    pub hud_collapsed: bool,
    pub hud_show_fps: bool,
    pub hud_show_codec: bool,
    pub hud_show_bitrate: bool,
    pub hud_show_rtt: bool,
    pub hud_show_jitter: bool,
    pub hud_show_loss: bool,
    pub keep_aspect: bool,
}

impl MacLiveSettings {
    /// Inherits base stream settings read-only from in-app Settings (`ClientConfig` + env)
    /// and restores macOS-only Menu Bar preferences from `mac-menu-prefs.json`.
    pub fn from_config(cfg: &ClientConfig) -> Self {
        let env = InheritedStreamEnv::from_env();
        let prefs = MacMenuPrefs::load();
        Self::build_initial(cfg, env, prefs)
    }

    fn build_initial(cfg: &ClientConfig, env: InheritedStreamEnv, prefs: MacMenuPrefs) -> Self {
        let codec_pref = match cfg.codec_pref.trim().to_ascii_lowercase().as_str() {
            "hevc" | "h265" => 1,
            "h264" => 2,
            _ => 0,
        };
        let resolution = match cfg.resolution.trim().to_ascii_lowercase().as_str() {
            "1440p" => 1,
            "1080p" => 2,
            "720p" => 3,
            _ => 0,
        };
        Self {
            fps: match cfg.max_fps { 0..=75 => 60, 76..=105 => 90, _ => 120 },
            codec_pref,
            bitrate_kbps: env.bitrate_kbps,
            resolution,
            encode_scale_pct: env.encode_scale_pct,
            use_vdd: cfg.use_vdd,
            display_index: if cfg.use_vdd { None } else { env.output_index },
            audio_muted: env.audio_muted,
            mouse_locked: false,
            mouse_sens_pct: prefs.mouse_sens_pct,
            show_hud: env.show_hud,
            hud_collapsed: prefs.hud_collapsed,
            hud_show_fps: prefs.hud_show_fps,
            hud_show_codec: prefs.hud_show_codec,
            hud_show_bitrate: prefs.hud_show_bitrate,
            hud_show_rtt: prefs.hud_show_rtt,
            hud_show_jitter: prefs.hud_show_jitter,
            hud_show_loss: prefs.hud_show_loss,
            keep_aspect: prefs.keep_aspect,
        }
    }

    pub fn menu_prefs(&self) -> MacMenuPrefs {
        MacMenuPrefs {
            hud_collapsed: self.hud_collapsed,
            hud_show_fps: self.hud_show_fps,
            hud_show_codec: self.hud_show_codec,
            hud_show_bitrate: self.hud_show_bitrate,
            hud_show_rtt: self.hud_show_rtt,
            hud_show_jitter: self.hud_show_jitter,
            hud_show_loss: self.hud_show_loss,
            keep_aspect: self.keep_aspect,
            mouse_sens_pct: self.mouse_sens_pct,
        }
    }

    pub fn apply_to_config(&self, cfg: &mut ClientConfig) {
        cfg.max_fps = self.fps;
        cfg.codec_pref = match self.codec_pref { 1 => "hevc".into(), 2 => "h264".into(), _ => "auto".into() };
        cfg.resolution = match self.resolution { 1 => "1440p".into(), 2 => "1080p".into(), 3 => "720p".into(), _ => "native".into() };
        cfg.use_vdd = self.use_vdd;
    }

    pub fn to_menu_state(&self) -> MenuState {
        MenuState {
            fps: self.fps,
            codec_pref: self.codec_pref,
            bitrate_kbps: self.bitrate_kbps,
            resolution: self.resolution,
            encode_scale_pct: self.encode_scale_pct,
            use_vdd: self.use_vdd,
            selected_display: if self.use_vdd { -1 } else { self.display_index.unwrap_or(0) as i32 },
            audio_muted: self.audio_muted,
            mouse_locked: self.mouse_locked,
            mouse_sens_pct: self.mouse_sens_pct,
            show_hud: self.show_hud,
            hud_collapsed: self.hud_collapsed,
            hud_show_fps: self.hud_show_fps,
            hud_show_codec: self.hud_show_codec,
            hud_show_bitrate: self.hud_show_bitrate,
            hud_show_rtt: self.hud_show_rtt,
            hud_show_jitter: self.hud_show_jitter,
            hud_show_loss: self.hud_show_loss,
            keep_aspect: self.keep_aspect,
        }
    }

    pub fn build_hud(&self, codec_label: &str, fps: f32, bitrate_kbps: u32, rtt_ms: f32, jitter_ms: f32, loss_pct: f32) -> HudData {
        let mut hud = HudData {
            visible: self.show_hud, collapsed: self.hud_collapsed,
            show_fps: self.hud_show_fps, show_codec: self.hud_show_codec,
            show_bitrate: self.hud_show_bitrate, show_rtt: self.hud_show_rtt,
            show_jitter: self.hud_show_jitter, show_loss: self.hud_show_loss,
            fps, bitrate_kbps, rtt_ms, jitter_ms, loss_pct, codec_label: [0; 16],
        };
        hud.set_codec_label(codec_label);
        hud
    }

    pub fn apply_action(&mut self, action: MenuAction) -> MenuOutcome {
        match action {
            MenuAction::Reconnect => MenuOutcome::Renegotiate,
            MenuAction::RequestIdr => MenuOutcome::RequestIdr,
            MenuAction::ToggleMute => { self.audio_muted = !self.audio_muted; MenuOutcome::None }
            MenuAction::Disconnect => MenuOutcome::Disconnect,
            MenuAction::SetFps(fps) if self.fps != fps => { self.fps = fps; MenuOutcome::Renegotiate }
            MenuAction::SetCodec(c) if self.codec_pref != c => { self.codec_pref = c; MenuOutcome::Renegotiate }
            MenuAction::SetBitrateKbps(k) if self.bitrate_kbps != k => { self.bitrate_kbps = k; MenuOutcome::Renegotiate }
            MenuAction::SetResolution(r) if self.resolution != r => { self.resolution = r; MenuOutcome::Renegotiate }
            MenuAction::SetEncodeScalePct(p) if self.encode_scale_pct != p => { self.encode_scale_pct = p; MenuOutcome::Renegotiate }
            MenuAction::ToggleVdd => {
                self.use_vdd = !self.use_vdd;
                MenuOutcome::SwitchDisplay(if self.use_vdd { -1 } else { self.display_index.unwrap_or(0) as i32 })
            }
            MenuAction::SelectDisplay(val) if val < 0 => {
                if self.use_vdd && self.display_index.is_none() { return MenuOutcome::None; }
                self.use_vdd = true; self.display_index = None; MenuOutcome::SwitchDisplay(-1)
            }
            MenuAction::SelectDisplay(val) => {
                let target = Some(val as u32);
                if !self.use_vdd && self.display_index == target { return MenuOutcome::None; }
                self.use_vdd = false; self.display_index = target; MenuOutcome::SwitchDisplay(val)
            }
            MenuAction::ToggleHud => { self.show_hud = !self.show_hud; MenuOutcome::None }
            MenuAction::ToggleHudCollapse => { self.hud_collapsed = !self.hud_collapsed; self.menu_prefs().save(); MenuOutcome::None }
            MenuAction::ToggleHudMetric(idx) => {
                match idx {
                    0 => self.hud_show_fps = !self.hud_show_fps,
                    1 => self.hud_show_codec = !self.hud_show_codec,
                    2 => self.hud_show_bitrate = !self.hud_show_bitrate,
                    3 => self.hud_show_rtt = !self.hud_show_rtt,
                    4 => self.hud_show_jitter = !self.hud_show_jitter,
                    5 => self.hud_show_loss = !self.hud_show_loss,
                    _ => {}
                }
                self.menu_prefs().save();
                MenuOutcome::None
            }
            MenuAction::ToggleFullscreen => MenuOutcome::ToggleFullscreen,
            MenuAction::ToggleKeepAspect => { self.keep_aspect = !self.keep_aspect; self.menu_prefs().save(); MenuOutcome::None }
            MenuAction::SetMouseLock(explicit) => { self.mouse_locked = explicit.unwrap_or(!self.mouse_locked); MenuOutcome::None }
            MenuAction::SetMouseSensPct(pct) => { self.mouse_sens_pct = pct.clamp(40, 300); self.menu_prefs().save(); MenuOutcome::None }
            MenuAction::SendKeyCombo(id) => MenuOutcome::SendKeyCombo(id),
            MenuAction::SyncClipboard => MenuOutcome::SyncClipboard,
            MenuAction::ResizePreset(preset) => MenuOutcome::ResizePreset(preset),
            MenuAction::CopyLog => MenuOutcome::CopyLog,
            _ => MenuOutcome::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherits_env_and_applies_menu_prefs() {
        let cfg = ClientConfig { use_vdd: false, max_fps: 90, ..Default::default() };
        let env = InheritedStreamEnv {
            bitrate_kbps: 40_000,
            encode_scale_pct: 75,
            show_hud: false,
            audio_muted: true,
            output_index: Some(2),
        };
        let prefs = MacMenuPrefs { hud_collapsed: true, keep_aspect: false, mouse_sens_pct: 150, ..Default::default() };
        let st = MacLiveSettings::build_initial(&cfg, env, prefs);
        assert_eq!(st.fps, 90);
        assert_eq!(st.bitrate_kbps, 40_000);
        assert_eq!(st.encode_scale_pct, 75);
        assert!(!st.show_hud);
        assert!(st.audio_muted);
        assert_eq!(st.display_index, Some(2));
        assert!(st.hud_collapsed);
        assert!(!st.keep_aspect);
        assert_eq!(st.mouse_sens_pct, 150);
    }

    #[test]
    fn menu_actions_update_state_and_switch_display() {
        let mut st = MacLiveSettings::build_initial(&ClientConfig::default(), InheritedStreamEnv {
            bitrate_kbps: 0, encode_scale_pct: 0, show_hud: true, audio_muted: false, output_index: None,
        }, MacMenuPrefs::default());
        assert_eq!(st.apply_action(MenuAction::SetFps(60)), MenuOutcome::Renegotiate);
        assert_eq!(st.apply_action(MenuAction::SetFps(60)), MenuOutcome::None);
        assert_eq!(st.apply_action(MenuAction::SelectDisplay(2)), MenuOutcome::SwitchDisplay(2));
        assert_eq!(st.to_menu_state().selected_display, 2);
        assert_eq!(st.apply_action(MenuAction::SelectDisplay(-1)), MenuOutcome::SwitchDisplay(-1));
        assert!(st.use_vdd);
    }
}
