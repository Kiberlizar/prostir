//! The report of what the streams sent: what the router counted goes into the control
//! loop's report (`crate::stats`), and an encoder that kept falling behind comes out
//! moved to the faster preset.

use super::*;

impl Displays {
    /// The first headset is about to come: the report counts from now, not what the
    /// encoders made for nobody before.
    pub fn reports_attach(&mut self) {
        if !self.fits.is_empty() {
            return;
        }
        self.reports.restart();
        let _ = self.router.take_counts(Instant::now());
    }

    /// Logs, every [`crate::stats::REPORT_EVERY`] while a headset has a session, what
    /// each stream sent and each headset got (see [`crate::stats::Reports::report`]).
    /// The stream whose encoder kept dropping frames goes to the faster preset, at a
    /// keyframe asked for now; said once, here.
    pub(super) fn report(&mut self, now: Instant) {
        if self.fits.is_empty() {
            return;
        }
        let Some(window) = self.reports.due(now) else {
            return;
        };
        let counts = self.router.take_counts(now);
        for (id, started, name, secs) in self.reports.report(window, counts) {
            if self.router.slow_down(id, started) {
                warn!(
                    "{name}: the encoder kept dropping frames for {secs} s with target-usage 4 \
                     (sharper text): switched to target-usage 6, which is faster"
                );
            }
        }
    }
}
