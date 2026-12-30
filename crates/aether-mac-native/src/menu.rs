use std::ffi::c_char;

/// Raw C representation of a menu bar action from `NSApp.mainMenu`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RawMenuAction {
    pub action_id: u32,
    pub value: i32,
}

/// Safe Rust descriptor for a Host monitor shown in the native Display submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacDisplayInfo {
    pub output_index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

/// Raw C representation matching `AetherMacDisplayInfo`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawDisplayInfo {
    pub output_index: u32,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
    pub name: [c_char; 64],
}

impl From<&MacDisplayInfo> for RawDisplayInfo {
    fn from(info: &MacDisplayInfo) -> Self {
        let mut name = [0 as c_char; 64];
        for (dst, b) in name.iter_mut().zip(info.name.bytes().take(63)) {
            *dst = b as c_char;
        }
        Self {
            output_index: info.output_index,
            width: info.width,
            height: info.height,
            is_primary: info.is_primary,
            name,
        }
    }
}

/// Safe Rust enum representing every action from the native macOS Menu Bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Reconnect,
    RequestIdr,
    ToggleMute,
    Disconnect,
    SetFps(u32),
    SetCodec(u8),
    SetBitrateKbps(u32),
    SetResolution(u8),
    SetEncodeScalePct(u32),
    ToggleVdd,
    /// `-1` = VDD virtual display, `>= 0` = Host DXGI `output_index`.
    SelectDisplay(i32),
    ToggleHud,
    ToggleHudCollapse,
    ToggleHudMetric(u8),
    ToggleFullscreen,
    ToggleKeepAspect,
    /// `None` = toggle (menu click), `Some(true/false)` = explicit sync from F8/resign-key.
    SetMouseLock(Option<bool>),
    SetMouseSensPct(u32),
    SendKeyCombo(i32),
    SyncClipboard,
    ResizePreset(i32),
    CopyLog,
}

impl MenuAction {
    pub fn from_raw(raw: RawMenuAction) -> Option<Self> {
        match raw.action_id {
            1 => Some(Self::Reconnect),
            2 => Some(Self::RequestIdr),
            3 => Some(Self::ToggleMute),
            4 => Some(Self::Disconnect),
            10 => Some(Self::SetFps(raw.value.max(30) as u32)),
            11 => Some(Self::SetCodec(raw.value.clamp(0, 2) as u8)),
            12 => Some(Self::SetBitrateKbps(raw.value.max(0) as u32)),
            13 => Some(Self::SetResolution(raw.value.clamp(0, 3) as u8)),
            14 => Some(Self::SetEncodeScalePct(raw.value.max(0) as u32)),
            15 => Some(Self::ToggleVdd),
            16 => Some(Self::SelectDisplay(raw.value)),
            20 => Some(Self::ToggleHud),
            21 => Some(Self::ToggleHudCollapse),
            22 => Some(Self::ToggleHudMetric(raw.value.clamp(0, 5) as u8)),
            23 => Some(Self::ToggleFullscreen),
            24 => Some(Self::ToggleKeepAspect),
            30 => match raw.value {
                1 => Some(Self::SetMouseLock(Some(true))),
                2 => Some(Self::SetMouseLock(Some(false))),
                _ => Some(Self::SetMouseLock(None)),
            },
            31 => Some(Self::SetMouseSensPct(raw.value.clamp(40, 300) as u32)),
            32 => Some(Self::SendKeyCombo(raw.value)),
            33 => Some(Self::SyncClipboard),
            40 => Some(Self::ResizePreset(raw.value)),
            41 => Some(Self::CopyLog),
            _ => None,
        }
    }
}

/// Menu checkmark state mirrored to `NSApp.mainMenu`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuState {
    pub fps: u32,
    pub codec_pref: u8,
    pub bitrate_kbps: u32,
    pub resolution: u8,
    pub encode_scale_pct: u32,
    pub use_vdd: bool,
    pub selected_display: i32,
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

/// Live performance metrics sent to the translucent macOS HUD overlay.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HudData {
    pub visible: bool,
    pub collapsed: bool,
    pub show_fps: bool,
    pub show_codec: bool,
    pub show_bitrate: bool,
    pub show_rtt: bool,
    pub show_jitter: bool,
    pub show_loss: bool,
    pub fps: f32,
    pub bitrate_kbps: u32,
    pub rtt_ms: f32,
    pub jitter_ms: f32,
    pub loss_pct: f32,
    pub codec_label: [c_char; 16],
}

impl Default for HudData {
    fn default() -> Self {
        Self {
            visible: false,
            collapsed: false,
            show_fps: true,
            show_codec: true,
            show_bitrate: true,
            show_rtt: true,
            show_jitter: false,
            show_loss: true,
            fps: 0.0,
            bitrate_kbps: 0,
            rtt_ms: -1.0,
            jitter_ms: -1.0,
            loss_pct: 0.0,
            codec_label: [0; 16],
        }
    }
}

impl HudData {
    pub fn set_codec_label(&mut self, label: &str) {
        self.codec_label = [0; 16];
        for (dst, b) in self.codec_label.iter_mut().zip(label.bytes().take(15)) {
            *dst = b as c_char;
        }
    }
}
