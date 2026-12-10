//! What a stream's encoder made, counted as its frames come, until the control loop
//! takes the counts for its report (`crate::stats`).

use std::time::Instant;

use crate::encoder::FrameTiming;
use crate::stats::StreamStats;

/// What a stream's encoder made since the counts were last taken (see
/// [`super::Router::take_counts`]).
#[derive(Debug, Default)]
pub(super) struct Tally {
    since: Option<Instant>,
    frames: u32,
    repeats: u32,
    bytes: u64,
    keyframes: u32,
    keyframe_max: u32,
    pub(super) sharpened: u32,
    timed: u32,
    encode_us: u64,
    encode_us_max: u32,
}

impl Tally {
    pub(super) fn add(&mut self, keyframe: bool, bytes: usize, timing: Option<FrameTiming>) {
        self.since.get_or_insert_with(Instant::now);
        self.frames += 1;
        self.bytes += bytes as u64;
        if keyframe {
            self.keyframes += 1;
            self.keyframe_max = self.keyframe_max.max(bytes as u32);
        }
        if let Some(t) = timing {
            self.repeats += u32::from(t.repeat);
            self.timed += 1;
            self.encode_us += u64::from(t.encode_us);
            self.encode_us_max = self.encode_us_max.max(t.encode_us);
        }
    }

    /// What it counted up to `now`, and counts anew from there.
    pub(super) fn take(&mut self, now: Instant) -> StreamStats {
        let t = std::mem::take(self);
        self.since = Some(now);
        StreamStats {
            window_ms: t
                .since
                .map_or(0, |s| now.duration_since(s).as_millis() as u32),
            frames: t.frames,
            repeats: t.repeats,
            bytes: t.bytes,
            keyframes: t.keyframes,
            keyframe_max: t.keyframe_max,
            sharpened: t.sharpened,
            encode_us_avg: (t.encode_us / u64::from(t.timed.max(1))) as u32,
            encode_us_max: t.encode_us_max,
            gate: None,
        }
    }
}
