//! How pairing slows down after wrong codes. A rule of time alone: the time comes in
//! as `now`, no clock is read here, so the tests below make it up.

use std::time::{Duration, Instant};

/// Wrong codes allowed in a row (across connections) before pairing slows down.
pub(super) const FREE_FAILURES: u32 = 3;
/// The first pause, after the free wrong codes: each one after it is twice as long.
const FIRST_PAUSE: Duration = Duration::from_secs(30);
/// The longest pause.
const LONGEST_PAUSE: Duration = Duration::from_secs(900);

/// Wrong pairing codes across all connections. After a few, every attempt waits
/// longer (30 s, 1 min, 2 min… up to 15 min), so guessing the 6-digit code from the
/// network would take years instead of minutes.
pub(super) struct Limiter {
    pub(super) failures: u32,
    pub(super) not_before: Option<Instant>,
    pub(super) warned: bool,
    /// When the last wrong code was counted.
    pub(super) last: Option<Instant>,
}

impl Limiter {
    /// No wrong code yet.
    pub(super) const fn new() -> Self {
        Self {
            failures: 0,
            not_before: None,
            warned: false,
            last: None,
        }
    }

    /// How long after `now` the next attempt is allowed; `None`: at once.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        self.not_before
            .and_then(|t| t.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }

    /// An attempt starts at `now`: it counts as a wrong code until it succeeds, so one
    /// that never ends (a connection dropped half way) is not free.
    pub(super) fn begin(&mut self, now: Instant) {
        self.failures += 1;
        self.last = Some(now);
        self.pause(now);
    }

    /// The attempt did not succeed: the pause (if any) runs from `now`. Whether the
    /// person at the PC is to be told now that attempts wait (once, at the first
    /// pause); an attempt that only began is not told, since it may show nothing.
    #[must_use]
    pub(super) fn failed(&mut self, now: Instant) -> bool {
        self.last = Some(now);
        self.pause(now);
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

    /// The pause the wrong codes so far call for, from `now`.
    fn pause(&mut self, now: Instant) {
        if self.failures > FREE_FAILURES {
            let step = (self.failures - FREE_FAILURES - 1).min(5);
            let wait = (FIRST_PAUSE * (1 << step)).min(LONGEST_PAUSE);
            self.not_before = Some(now + wait);
        }
    }

    /// The pause now is lifted: the next attempt may go at once. The free wrong codes
    /// are used up, so the next one that fails pauses again, for the first pause.
    pub(super) fn lift(&mut self) {
        self.not_before = None;
        self.failures = self.failures.min(FREE_FAILURES);
    }

    pub(super) fn succeeded(&mut self) {
        self.failures = 0;
        self.not_before = None;
        self.warned = false;
        self.last = None;
    }

    /// Until when the wrong codes so far must be remembered: until the longest pause
    /// after the last of them is over, so a program that leaves when idle (and starts
    /// afresh for the next connection) cannot forget them and let a guesser start
    /// over; and never before a pause ends. `None`: nothing to remember.
    pub(super) fn remember_until(&self) -> Option<Instant> {
        let last = self.last.filter(|_| self.failures > 0)?;
        Some(
            self.not_before
                .map_or(last + LONGEST_PAUSE, |t| t.max(last + LONGEST_PAUSE)),
        )
    }
}

#[cfg(test)]
mod tests;
