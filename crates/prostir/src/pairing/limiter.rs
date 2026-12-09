//! How pairing slows down after wrong codes.

use std::time::{Duration, Instant};

/// Wrong codes allowed in a row (across connections) before pairing slows down.
pub(super) const FREE_FAILURES: u32 = 3;

/// Wrong pairing codes across all connections. After a few, every attempt waits
/// longer (30 s, 1 min, 2 min… up to 15 min), so guessing the 6-digit code from the
/// network would take years instead of minutes.
pub(super) struct Limiter {
    pub(super) failures: u32,
    pub(super) not_before: Option<Instant>,
    pub(super) warned: bool,
}

impl Limiter {
    /// How long until the next attempt is allowed.
    pub(super) fn wait(&self) -> Option<Duration> {
        self.not_before
            .and_then(|t| t.checked_duration_since(Instant::now()))
            .filter(|d| !d.is_zero())
    }

    /// An attempt starts: it counts as a wrong code until it succeeds, so one that
    /// never ends (a connection dropped half way) is not free.
    pub(super) fn begin(&mut self) {
        self.failures += 1;
        self.pause();
    }

    /// The attempt did not succeed: the pause (if any) runs from now. Whether the
    /// person at the PC is to be told now that attempts wait (once, at the first
    /// pause); an attempt that only began is not told, since it may show nothing.
    #[must_use]
    pub(super) fn failed(&mut self) -> bool {
        self.pause();
        let tell = self.failures > FREE_FAILURES && !self.warned;
        self.warned |= tell;
        tell
    }

    /// The attempt that began showed nothing (the PC has no dialog for the code): it
    /// does not count.
    pub(super) fn not_attempted(&mut self) {
        self.failures = self.failures.saturating_sub(1);
        // Begun, it was not paused: a pause it set is its own.
        self.not_before = None;
    }

    fn pause(&mut self) {
        if self.failures > FREE_FAILURES {
            let step = (self.failures - FREE_FAILURES - 1).min(5);
            let wait = Duration::from_secs((30u64 << step).min(900));
            self.not_before = Some(Instant::now() + wait);
        }
    }

    pub(super) fn succeeded(&mut self) {
        self.failures = 0;
        self.not_before = None;
        self.warned = false;
    }
}
