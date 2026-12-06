use aether_proto::FeedbackPacket;

/// Adaptive Bitrate (ABR) controller driven by periodic Client `FeedbackPacket`s.
pub struct AbrController {
    current_kbps: u32,
    min_kbps: u32,
    max_kbps: u32,
}

impl AbrController {
    pub fn new(initial_kbps: u32, min_kbps: u32, max_kbps: u32) -> Self {
        Self {
            current_kbps: initial_kbps.clamp(min_kbps, max_kbps),
            min_kbps,
            max_kbps,
        }
    }

    pub fn current_bitrate_kbps(&self) -> u32 {
        self.current_kbps
    }

    /// Updates target bitrate based on RTT, jitter, and packet loss (ppm).
    /// Returns `Some(new_kbps)` if bitrate changed significantly (>5%).
    pub fn on_feedback(&mut self, fb: &FeedbackPacket) -> Option<u32> {
        let prev = self.current_kbps;
        if fb.loss_rate_ppm >= 20_000 || fb.jitter_us > 20_000 {
            // Multiplicative decrease (30% cut) on congestion/packet loss
            self.current_kbps = ((self.current_kbps as u64 * 70) / 100)
                .max(self.min_kbps as u64) as u32;
        } else if fb.loss_rate_ppm <= 2_000 && fb.rtt_us < 60_000 && fb.jitter_us < 10_000 {
            // Conservative additive increase (+5% or +500 kbps) when link is clean
            let step = (self.current_kbps / 20).max(500);
            self.current_kbps = (self.current_kbps + step).min(self.max_kbps);
        }

        let diff = self.current_kbps.abs_diff(prev);
        if diff * 20 >= prev.max(1) {
            Some(self.current_kbps)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abr_cuts_on_loss_and_ramps_on_clean_link() {
        let mut abr = AbrController::new(40_000, 3_000, 80_000);
        // 3% packet loss -> multiplicative decrease
        let new_br = abr
            .on_feedback(&FeedbackPacket {
                rtt_us: 30_000,
                jitter_us: 5_000,
                loss_rate_ppm: 30_000,
                last_good_frame_id: 100,
            })
            .unwrap();
        assert_eq!(new_br, 28_000);

        // Clean link -> additive ramp
        let ramped = abr
            .on_feedback(&FeedbackPacket {
                rtt_us: 15_000,
                jitter_us: 1_000,
                loss_rate_ppm: 0,
                last_good_frame_id: 120,
            })
            .unwrap();
        assert_eq!(ramped, 29_400);
    }
}
