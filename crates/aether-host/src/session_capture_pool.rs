use super::session_capture::DxgiCaptureSource;
use crate::win_backend::WinVirtualDisplay;
use crate::VirtualDisplayDriver;
use aether_win_native::{AetherDisplaySpec, InputInjector};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{info, warn};

const MAX_STANDBY_CAPTURES: usize = 4;
const VDD_DETACH_SETTLE_DELAY: Duration = Duration::from_millis(200);
const VDD_DETACH_RETRIES: u32 = 5;
const VDD_DETACH_RETRY_DELAY: Duration = Duration::from_millis(120);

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
        if self.slots.contains_key(&vdd_idx) {
            warn!("VDD output_index={vdd_idx} overlaps existing slot; replacing with VDD handle");
        }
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
        if self.vdd_attached {
            return self.detach_vdd_and_open_physical(target_idx, vdd, injector);
        }
        self.switch_between_physical(target_idx, injector)
    }

    fn detach_vdd_and_open_physical(
        &mut self,
        target_idx: u32,
        vdd: &WinVirtualDisplay,
        injector: &InputInjector,
    ) -> bool {
        // Release VDD and any standby handles created while VDD was attached before detaching,
        // so Windows restores physical DXGI output indices cleanly and `old_idx == target_idx`
        // can never delete the newly opened capture slot.
        self.slots.clear();
        if self.monitors_blanked {
            let _ = vdd.set_physical_monitors_enabled(true);
            self.monitors_blanked = false;
        }
        vdd.detach_active();
        self.vdd_attached = false;
        // Mirror `aether_vdd_attach`'s settle window so DWM drops the virtual output before rebinding DXGI.
        std::thread::sleep(VDD_DETACH_SETTLE_DELAY);

        let mut opened: Option<(u32, DxgiCaptureSource)> = None;
        for attempt in 0..VDD_DETACH_RETRIES {
            if attempt > 0 {
                std::thread::sleep(VDD_DETACH_RETRY_DELAY);
            }
            if let Some(cap) = DxgiCaptureSource::new(target_idx) {
                opened = Some((target_idx, cap));
                break;
            }
        }
        if opened.is_none() && target_idx != 0 {
            warn!(
                "DXGI capture unavailable for display {target_idx} after VDD detach; falling back to primary display 0"
            );
            if let Some(cap) = DxgiCaptureSource::new(0) {
                opened = Some((0, cap));
            }
        }
        let Some((resolved_idx, cap)) = opened else {
            warn!("Hot-switch to physical display {target_idx} failed after VDD detach (no DXGI output available)");
            return false;
        };
        self.slots.insert(resolved_idx, cap);
        self.active_output_idx = resolved_idx;
        self.sync_injector_rect(injector);
        info!("Detached VDD and switched capture -> physical display {resolved_idx} (requested={target_idx})");
        true
    }

    fn switch_between_physical(&mut self, target_idx: u32, injector: &InputInjector) -> bool {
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
        self.active_output_idx = target_idx;
        self.sync_injector_rect(injector);
        info!("Hot-switched capture -> physical display {target_idx}");
        true
    }
}
