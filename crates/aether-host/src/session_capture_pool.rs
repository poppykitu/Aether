use super::session_capture::DxgiCaptureSource;
use crate::win_backend::WinVirtualDisplay;
use crate::VirtualDisplayDriver;
use aether_win_native::{AetherDisplaySpec, InputInjector};
use std::collections::HashMap;
use tracing::{info, warn};

const MAX_STANDBY_CAPTURES: usize = 4;

/// Holds the active DXGI capture plus paused standby handles for instant display switching.
/// Inactive monitors are never polled or encoded (0% NVENC / bandwidth / frame-loop cost).
pub(crate) struct CapturePool {
    active_output_idx: u32,
    vdd_attached: bool,
    monitors_blanked: bool,
    slots: HashMap<u32, DxgiCaptureSource>,
}

impl CapturePool {
    pub(crate) fn new(
        initial_output_idx: u32,
        initial_capture: DxgiCaptureSource,
        vdd_attached: bool,
        monitors_blanked: bool,
    ) -> Self {
        let mut slots = HashMap::new();
        slots.insert(initial_output_idx, initial_capture);
        Self {
            active_output_idx: initial_output_idx,
            vdd_attached,
            monitors_blanked,
            slots,
        }
    }

    pub(crate) fn active_mut(&mut self) -> Option<&mut DxgiCaptureSource> {
        self.slots.get_mut(&self.active_output_idx)
    }

    pub(crate) fn active_output_idx(&self) -> u32 {
        self.active_output_idx
    }

    pub(crate) fn is_vdd(&self) -> bool {
        self.vdd_attached
    }

    pub(crate) fn monitors_blanked(&self) -> bool {
        self.monitors_blanked
    }

    /// Ensures Windows absolute mouse rect always matches the active DXGI output coordinates.
    pub(crate) fn sync_injector_rect(&self, injector: &InputInjector) {
        if let Some(cap) = self.slots.get(&self.active_output_idx) {
            if let Some((l, t, r, b)) = cap.desktop_rect() {
                injector.set_display_rect(l, t, r, b);
                info!(
                    "Mouse absolute rect synced to display {}: ({l},{t}) -> ({r},{b})",
                    self.active_output_idx
                );
            }
        }
    }

    /// Hot-switches to `target` (`-1` = VDD, `>= 0` = DXGI `output_index`).
    /// Standby physical captures stay paused in `slots` for instant `<5ms` round-trips.
    /// Returns `true` when the active output changed and the caller should force an IDR keyframe.
    pub(crate) fn switch_to(
        &mut self,
        target: i32,
        vdd: &WinVirtualDisplay,
        vdd_spec: &AetherDisplaySpec,
        privacy_blank: bool,
        injector: &InputInjector,
    ) -> bool {
        if target < 0 {
            return self.switch_to_vdd(vdd, vdd_spec, privacy_blank, injector);
        }
        self.switch_to_physical(target as u32, vdd, injector)
    }

    fn switch_to_vdd(
        &mut self,
        vdd: &WinVirtualDisplay,
        vdd_spec: &AetherDisplaySpec,
        privacy_blank: bool,
        injector: &InputInjector,
    ) -> bool {
        if self.vdd_attached {
            return false;
        }
        let Some(vdd_idx) = vdd.attach_spec(vdd_spec, injector) else {
            warn!("Hot-switch to VDD failed; keeping display {}", self.active_output_idx);
            return false;
        };
        let Some(cap) = DxgiCaptureSource::new(vdd_idx) else {
            warn!("DXGI capture unavailable for VDD output_index={vdd_idx}; detaching VDD");
            vdd.detach_active();
            self.sync_injector_rect(injector);
            return false;
        };
        // Previous physical monitor remains paused in `self.slots` (zero active cost).
        self.slots.insert(vdd_idx, cap);
        self.active_output_idx = vdd_idx;
        self.vdd_attached = true;
        if privacy_blank && vdd.set_physical_monitors_enabled(false).is_ok() {
            self.monitors_blanked = true;
        }
        self.sync_injector_rect(injector);
        info!("Hot-switched capture -> VDD (output_index={vdd_idx})");
        true
    }

    fn switch_to_physical(
        &mut self,
        target_idx: u32,
        vdd: &WinVirtualDisplay,
        injector: &InputInjector,
    ) -> bool {
        if !self.vdd_attached && self.active_output_idx == target_idx {
            return false;
        }
        // Keep physical slots bounded so repeated switches never accumulate stale handles.
        if !self.slots.contains_key(&target_idx) {
            if self.slots.len() >= MAX_STANDBY_CAPTURES {
                let evict_key = self
                    .slots
                    .keys()
                    .copied()
                    .find(|&k| k != self.active_output_idx && k != target_idx);
                if let Some(k) = evict_key {
                    self.slots.remove(&k);
                }
            }
            let Some(cap) = DxgiCaptureSource::new(target_idx) else {
                warn!("Hot-switch to physical display {target_idx} failed (DXGI unavailable)");
                return false;
            };
            self.slots.insert(target_idx, cap);
            info!("Opened & cached physical display {target_idx} in CapturePool");
        } else {
            info!("Reused paused standby capture for display {target_idx} (instant switch)");
        }

        let old_idx = self.active_output_idx;
        let was_vdd = self.vdd_attached;
        self.active_output_idx = target_idx;
        self.vdd_attached = false;

        if was_vdd {
            // Remove old VDD handle before detaching so DXGI releases it cleanly.
            self.slots.remove(&old_idx);
            if self.monitors_blanked {
                let _ = vdd.set_physical_monitors_enabled(true);
                self.monitors_blanked = false;
            }
            vdd.detach_active();
        }
        self.sync_injector_rect(injector);
        info!("Hot-switched capture -> physical display {target_idx}");
        true
    }
}
