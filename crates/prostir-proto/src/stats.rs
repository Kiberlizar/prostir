//! Small, cheap statistics for the periodic log lines on both sides: how long things
//! wait (a histogram with percentiles), pauses between events, and when to report.
//!
//! Nothing here allocates after creation or reads the clock by itself: callers pass
//! `now`, so the types are tested without waiting.

use std::time::{Duration, Instant};

/// Upper bounds of the histogram buckets, in microseconds. Fine below a few
/// milliseconds (queue waits are often sub-millisecond), coarse above 100 ms.
const BOUNDS_US: [u64; 20] = [
    100, 250, 500, 1_000, 2_000, 3_000, 5_000, 7_500, 10_000, 15_000, 20_000, 30_000, 50_000,
    75_000, 100_000, 150_000, 250_000, 500_000, 1_000_000, 2_000_000,
];

/// Durations sorted into fixed buckets. Percentiles are the upper bound of the bucket
/// they fall in, never more than the largest value seen (which is kept exactly).
#[derive(Debug, Clone, Default)]
pub struct Histogram {
    /// One count per bound, plus one for everything above the last bound.
    buckets: [u32; BOUNDS_US.len() + 1],
    count: u32,
    sum_us: u64,
    max_us: u64,
}

impl Histogram {
    pub fn add(&mut self, d: Duration) {
        let us = u64::try_from(d.as_micros()).unwrap_or(u64::MAX);
        let i = BOUNDS_US.partition_point(|&b| b < us);
        // One more bucket than bounds: `i` is always one.
        if let Some(bucket) = self.buckets.get_mut(i) {
            *bucket = bucket.saturating_add(1);
        }
        self.count = self.count.saturating_add(1);
        self.sum_us = self.sum_us.saturating_add(us);
        self.max_us = self.max_us.max(us);
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn max(&self) -> Duration {
        Duration::from_micros(self.max_us)
    }

    pub fn mean(&self) -> Duration {
        Duration::from_micros(self.sum_us / u64::from(self.count.max(1)))
    }

    /// The value below which a share `p` (0..=1) of the samples lie; zero when empty.
    pub fn percentile(&self, p: f64) -> Duration {
        if self.count == 0 {
            return Duration::ZERO;
        }
        // The rank of the sample asked for, 1-based.
        let rank = ((p.clamp(0.0, 1.0) * f64::from(self.count)).ceil() as u32).max(1);
        let mut seen = 0;
        for (i, &n) in self.buckets.iter().enumerate() {
            seen += n;
            if seen >= rank {
                let bound = BOUNDS_US.get(i).copied().unwrap_or(u64::MAX);
                return Duration::from_micros(bound.min(self.max_us));
            }
        }
        self.max()
    }

    /// `p50 0.3 p95 2.0 max 15.1 ms`, for logs; `none` without samples.
    pub fn summary_ms(&self) -> String {
        if self.count == 0 {
            return "none".into();
        }
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        format!(
            "p50 {:.1} p95 {:.1} max {:.1} ms",
            ms(self.percentile(0.5)),
            ms(self.percentile(0.95)),
            ms(self.max())
        )
    }
}

/// The pauses counted by [`Gaps`]: longer than each of these.
pub const GAP_LIMITS: [Duration; 4] = [
    Duration::from_millis(30),
    Duration::from_millis(50),
    Duration::from_millis(100),
    Duration::from_millis(250),
];

/// Pauses between events (messages arriving, say): how many were longer than each of
/// [`GAP_LIMITS`], and the longest.
#[derive(Debug, Clone, Default)]
pub struct Gaps {
    last: Option<Instant>,
    over: [u32; GAP_LIMITS.len()],
    longest: Duration,
    events: u32,
}

impl Gaps {
    pub fn event(&mut self, now: Instant) {
        self.events = self.events.saturating_add(1);
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let gap = now.saturating_duration_since(last);
        self.longest = self.longest.max(gap);
        for (limit, n) in GAP_LIMITS.iter().zip(&mut self.over) {
            if gap > *limit {
                *n += 1;
            }
        }
    }

    /// How many pauses were longer than each of [`GAP_LIMITS`].
    pub fn over(&self) -> [u32; GAP_LIMITS.len()] {
        self.over
    }

    pub fn longest(&self) -> Duration {
        self.longest
    }

    pub fn events(&self) -> u32 {
        self.events
    }

    /// Starts counting anew, measuring the next pause from the last event.
    pub fn restart(&mut self) {
        *self = Self {
            last: self.last,
            ..Self::default()
        };
    }

    /// `over 30/50/100/250 ms: 3/1/0/0 (18/6/0/0 per min), longest 62 ms` for a
    /// count taken over `window`.
    pub fn summary(&self, window: Duration) -> String {
        let join =
            |v: [u32; GAP_LIMITS.len()]| v.iter().map(u32::to_string).collect::<Vec<_>>().join("/");
        let per_min = self.over.map(|n| per_minute(n, window).round() as u32);
        format!(
            "over 30/50/100/250 ms: {} ({} per min), longest {} ms",
            join(self.over),
            join(per_min),
            self.longest.as_millis()
        )
    }
}

/// `n` events in `window`, as a rate per minute.
pub fn per_minute(n: u32, window: Duration) -> f64 {
    f64::from(n) * 60.0 / window.as_secs_f64().max(1e-3)
}

/// Pings in flight, for the round trip of each pong. Pings left unanswered are
/// forgotten after a few newer ones.
#[derive(Debug, Clone, Default)]
pub struct Pings {
    next: u32,
    sent: std::collections::VecDeque<(u32, Instant)>,
}

/// How many unanswered pings are remembered.
const PINGS_KEPT: usize = 8;

impl Pings {
    /// A ping goes out at `now`: its number.
    pub fn ping(&mut self, now: Instant) -> u32 {
        let seq = self.next;
        self.next = self.next.wrapping_add(1);
        if self.sent.len() >= PINGS_KEPT {
            self.sent.pop_front();
        }
        self.sent.push_back((seq, now));
        seq
    }

    /// The pong for ping `seq` came at `now`: the round trip, if that ping is known.
    /// Older pings are forgotten with it.
    pub fn pong(&mut self, seq: u32, now: Instant) -> Option<Duration> {
        let i = self.sent.iter().position(|(s, _)| *s == seq)?;
        let (_, at) = *self.sent.get(i)?;
        self.sent.drain(..=i);
        Some(now.saturating_duration_since(at))
    }
}

/// Says when a periodic report is due.
#[derive(Debug, Clone)]
pub struct Period {
    every: Duration,
    since: Option<Instant>,
}

impl Period {
    pub const fn new(every: Duration) -> Self {
        Self { every, since: None }
    }

    /// The time covered when a report is due (and a new period starts), else `None`.
    /// The first call starts the first period.
    pub fn due(&mut self, now: Instant) -> Option<Duration> {
        let since = *self.since.get_or_insert(now);
        let covered = now.saturating_duration_since(since);
        if covered < self.every {
            return None;
        }
        self.since = Some(now);
        Some(covered)
    }
}

/// The PC's sound as it came (`Audio.seq`, `Audio.at`), counted for the log: slices
/// lost on the way (a gap in their numbers), silence the PC did not send (a jump in the
/// first sample with the numbers in a row), and slices out of step (a number again, or
/// a sample back in time), after which the counting starts over from that slice.
#[derive(Debug, Default)]
pub struct SoundGaps {
    /// The number and first sample the next slice should have.
    next: Option<(u32, u64)>,
    /// Slices lost.
    pub lost: u64,
    /// Samples of silence the PC held back.
    pub silence: u64,
    /// Slices out of step.
    pub out_of_step: u32,
}

/// Whether number `seq` (of a slice of sound, a piece of an up stream) is the one
/// numbered `next` or after it: the numbers wrap round modulo 2^32, so the one ahead is
/// less than 2^31 numbers on.
pub fn not_behind(seq: u32, next: u32) -> bool {
    seq.wrapping_sub(next) < 1 << 31
}

impl SoundGaps {
    /// Slice `seq`, whose first sample is `at`, of `samples` samples.
    pub fn slice(&mut self, seq: u32, at: u64, samples: u64) {
        if let Some((next_seq, next_at)) = self.next {
            // The numbers come from the PC: counted up to where they stop, never past
            // (a jump of `at` near 2^64, twice, must not overflow the count).
            if !not_behind(seq, next_seq) || at < next_at {
                self.out_of_step = self.out_of_step.saturating_add(1);
            } else {
                let lost = seq.wrapping_sub(next_seq);
                self.lost = self.lost.saturating_add(u64::from(lost));
                // What the lost slices held is not silence: the PC made a slice of the
                // same length each time.
                let missing = at.saturating_sub(next_at);
                let in_lost = u64::from(lost).saturating_mul(samples);
                self.silence = self.silence.saturating_add(missing.saturating_sub(in_lost));
            }
        }
        self.next = Some((seq.wrapping_add(1), at.saturating_add(samples)));
    }

    /// What was counted since the last time, for the log: slices lost, milliseconds of
    /// silence, slices out of step. Counted from zero again after it.
    pub fn take(&mut self) -> (u64, u64, u32) {
        // Samples to milliseconds without `silence * 1000`, which overflows for a count
        // the PC's numbers can make: 48 samples a millisecond.
        const PER_MS: u64 = crate::AUDIO_RATE as u64 / 1000;
        let ms = self.silence / PER_MS;
        let taken = (self.lost, ms, self.out_of_step);
        (self.lost, self.silence, self.out_of_step) = (0, 0, 0);
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lost slices and silence held back are told apart by the numbers; a slice out of
    /// step is counted and the counting goes on from it.
    #[test]
    fn sound_gaps_tell_loss_from_silence() {
        let mut g = SoundGaps::default();
        g.slice(0, 0, 480);
        g.slice(1, 480, 480);
        assert_eq!(g.take(), (0, 0, 0));
        // Slices 2 and 3 lost.
        g.slice(4, 4 * 480, 480);
        // Then 200 ms of silence held back, the next number in a row.
        g.slice(5, 5 * 480 + 9600, 480);
        assert_eq!(g.take(), (2, 200, 0));
        // A number again, then time back: out of step, in step again from each.
        g.slice(5, 6 * 480 + 9600, 480);
        g.slice(6, 480, 480);
        g.slice(7, 960, 480);
        assert_eq!(g.take(), (0, 0, 2));
        // Round the end of the numbers: in a row, then one lost across it.
        let mut w = SoundGaps::default();
        w.slice(u32::MAX - 1, 0, 480);
        w.slice(u32::MAX, 480, 480);
        w.slice(1, 3 * 480, 480);
        assert_eq!(w.take(), (1, 0, 0));
        assert!(not_behind(0, u32::MAX) && !not_behind(u32::MAX, 0));
        assert!(not_behind(5, 5) && !not_behind(4, 5));
    }

    /// The PC's numbers count up to where a `u64` ends and no further: two jumps of
    /// `at` near 2^64 (with the counting started over between them) and a report of
    /// them never overflow.
    #[test]
    fn sound_gaps_of_any_numbers_never_overflow() {
        let mut g = SoundGaps::default();
        g.slice(0, 0, 480);
        g.slice(1, u64::MAX - 1, 480);
        g.slice(2, 0, 480);
        g.slice(3, u64::MAX - 1, 480);
        g.slice(4, u64::MAX, 480);
        let (lost, silence_ms, out_of_step) = g.take();
        assert_eq!((lost, out_of_step), (0, 1));
        assert_eq!(silence_ms, u64::MAX / 48);
        // Numbers far apart: slices lost, as many as there are.
        g.slice(0, 0, u64::MAX);
        g.slice(u32::MAX >> 1, u64::MAX, u64::MAX);
        assert_eq!(g.take().0, u64::from(u32::MAX >> 1) - 1);
    }

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn percentiles_come_from_the_buckets() {
        let mut h = Histogram::default();
        assert_eq!(h.percentile(0.5), Duration::ZERO);
        assert_eq!(h.summary_ms(), "none");
        for _ in 0..90 {
            h.add(Duration::from_micros(400));
        }
        for _ in 0..9 {
            h.add(ms(12));
        }
        h.add(ms(40));
        assert_eq!(h.count(), 100);
        // 400 µs is in the bucket up to 500 µs.
        assert_eq!(h.percentile(0.5), Duration::from_micros(500));
        assert_eq!(h.percentile(0.95), ms(15));
        assert_eq!(h.percentile(1.0), ms(40));
        assert_eq!(h.max(), ms(40));
        assert_eq!(h.summary_ms(), "p50 0.5 p95 15.0 max 40.0 ms");
    }

    #[test]
    fn a_percentile_is_never_above_the_max() {
        let mut h = Histogram::default();
        h.add(ms(11));
        assert_eq!(h.percentile(0.5), ms(11));
        // Beyond the last bucket.
        h.add(Duration::from_secs(9));
        assert_eq!(h.percentile(1.0), Duration::from_secs(9));
        assert_eq!(h.mean(), Duration::from_micros(4_505_500));
    }

    #[test]
    fn gaps_are_counted_per_limit() {
        let t0 = Instant::now();
        let mut g = Gaps::default();
        for at in [0, 10, 50, 60, 160, 460, 470] {
            g.event(t0 + ms(at));
        }
        // Pauses: 10, 40, 10, 100, 300, 10.
        assert_eq!(g.over(), [3, 2, 1, 1]);
        assert_eq!(g.longest(), ms(300));
        assert_eq!(g.events(), 7);
        assert_eq!(
            g.summary(Duration::from_secs(30)),
            "over 30/50/100/250 ms: 3/2/1/1 (6/4/2/2 per min), longest 300 ms"
        );
        // The next pause is measured from the last event even after a restart.
        g.restart();
        g.event(t0 + ms(530));
        assert_eq!(g.over(), [1, 1, 0, 0]);
    }

    #[test]
    fn pongs_give_round_trips() {
        let t0 = Instant::now();
        let mut p = Pings::default();
        let a = p.ping(t0);
        let b = p.ping(t0 + ms(1000));
        assert_ne!(a, b);
        assert_eq!(p.pong(b, t0 + ms(1012)), Some(ms(12)));
        // Answered late, after a newer one: forgotten.
        assert_eq!(p.pong(a, t0 + ms(1500)), None);
        assert_eq!(p.pong(77, t0), None, "never sent");
        // Only the newest few are kept.
        for i in 0..20 {
            p.ping(t0 + ms(i));
        }
        assert_eq!(p.sent.len(), PINGS_KEPT);
    }

    #[test]
    fn a_period_reports_what_it_covered() {
        let t0 = Instant::now();
        let mut p = Period::new(Duration::from_secs(10));
        assert_eq!(p.due(t0), None);
        assert_eq!(p.due(t0 + Duration::from_secs(9)), None);
        assert_eq!(
            p.due(t0 + Duration::from_secs(11)),
            Some(Duration::from_secs(11))
        );
        assert_eq!(p.due(t0 + Duration::from_secs(12)), None);
        assert_eq!(per_minute(3, Duration::from_secs(30)), 6.0);
    }
}
