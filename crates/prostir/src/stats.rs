//! What the encoders made, as the router's report says it now and then: per stream,
//! its frames, bytes, keyframes and encoding time, and what its frame gate let through.

use crate::encoder::Level;

/// What one stream's encoder made over one window of the router's report (see
/// [`Router::report`](crate::router::Router::report)), whoever got it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamStats {
    /// How long the window was.
    pub window_ms: u32,
    /// Frames encoded, and of them those that repeat the picture before (a source's
    /// keepalive on a still screen: encoded for nothing new).
    pub frames: u32,
    pub repeats: u32,
    /// Their bytes.
    pub bytes: u64,
    /// Keyframes among them, and the largest.
    pub keyframes: u32,
    pub keyframe_max: u32,
    /// Keyframes asked for early, to sharpen a still picture after a big change (see
    /// [`Router::still_keyframes`](crate::router::Router::still_keyframes)).
    pub sharpened: u32,
    /// From a frame entering the converter to leaving the parser, microseconds.
    pub encode_us_avg: u32,
    pub encode_us_max: u32,
    /// What its frame gate let through, once the encoder runs (see `encoder/gate.rs`).
    pub gate: Option<GateStats>,
}

/// What a stream's frame gate let through over one window of the router's report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateStats {
    /// Its level at the end of the window.
    pub level: Level,
    /// The monitor's full rate, and what the level lets through, mHz.
    pub rate_mhz: u32,
    pub fps_mhz: u32,
    /// Frames that waited for their turn at the gate, frames not encoded since
    /// nothing changed, and frames dropped before the encoder, still busy with the
    /// ones before.
    pub held: u32,
    pub unchanged: u32,
    pub dropped: u32,
}

impl GateStats {
    /// `half rate 30/s, 12 frames held by rate, 3 skipped for no change, 0 dropped by
    /// a busy encoder`.
    pub fn summary(&self) -> String {
        let fps = f64::from(self.fps_mhz) / 1e3;
        let level = match self.level {
            Level::Full => format!("full rate {fps:.0}/s"),
            Level::Side => format!("half rate {fps:.0}/s"),
            Level::Glance => format!("Focus {fps:.0}/s"),
        };
        format!(
            "{level}, {} frames held by rate, {} skipped for no change, {} dropped by a \
             busy encoder",
            self.held, self.unchanged, self.dropped
        )
    }
}

impl StreamStats {
    /// `encoded 600 frames (60.0/s, 0.5/s a still picture again), 24.1 Mbit/s,
    /// keyframes 1 (1 to sharpen a still picture), max 750 KB; encoder avg 4.3 max
    /// 9.1 ms`.
    pub fn summary(&self) -> String {
        let secs = (f64::from(self.window_ms) / 1e3).max(1e-3);
        format!(
            "encoded {} frames ({:.1}/s, {:.1}/s a still picture again), {:.1} Mbit/s, \
             keyframes {} ({} to sharpen a still picture), max {:.0} KB; encoder avg {:.1} \
             max {:.1} ms",
            self.frames,
            f64::from(self.frames) / secs,
            f64::from(self.repeats) / secs,
            self.bytes as f64 * 8.0 / secs / 1e6,
            self.keyframes,
            self.sharpened,
            f64::from(self.keyframe_max) / 1024.0,
            f64::from(self.encode_us_avg) / 1e3,
            f64::from(self.encode_us_max) / 1e3,
        ) + &self
            .gate
            .map_or_else(String::new, |g| format!("; gate: {}", g.summary()))
    }

    /// Whether its encoder could not keep up with the frames it got: [`BEHIND_DROPS`]
    /// or more were dropped before it, still busy with the ones before, and more than
    /// one in twenty of all that came.
    pub fn behind(&self) -> bool {
        self.gate.is_some_and(|g| {
            g.dropped >= BEHIND_DROPS
                && u64::from(g.dropped) * 20 > u64::from(self.frames + g.dropped)
        })
    }
}

/// Frames dropped before a busy encoder in one window of the report from which on it
/// counts as behind (see [`StreamStats::behind`]).
const BEHIND_DROPS: u32 = 10;

#[cfg(test)]
mod tests {
    use super::*;

    /// The report says what each gate let through, and when an encoder getting every
    /// frame of a busy picture takes longer than a frame of its monitor lasts.
    #[test]
    fn the_report_says_what_the_gate_held() {
        let gate = GateStats {
            level: Level::Side,
            rate_mhz: 60_000,
            fps_mhz: 30_000,
            held: 300,
            unchanged: 12,
            dropped: 0,
        };
        assert_eq!(
            gate.summary(),
            "half rate 30/s, 300 frames held by rate, 12 skipped for no change, 0 dropped by a \
             busy encoder"
        );
        let full = GateStats {
            level: Level::Full,
            fps_mhz: 60_000,
            dropped: 40,
            ..gate
        };
        let stats = StreamStats {
            window_ms: 10_000,
            frames: 560,
            encode_us_avg: 20_000,
            gate: Some(full),
            ..StreamStats::default()
        };
        assert!(
            stats.summary().ends_with(
                "; gate: full rate 60/s, 300 frames held by rate, 12 skipped for no change, 40 \
                 dropped by a busy encoder"
            ),
            "{}",
            stats.summary()
        );
        assert!(stats.behind(), "40 of 600 dropped");
        let keeps_up = StreamStats {
            gate: Some(GateStats { dropped: 2, ..full }),
            ..stats
        };
        assert!(!keeps_up.behind(), "a few");
        let slow_only = StreamStats {
            gate: Some(GateStats { dropped: 0, ..full }),
            ..stats
        };
        assert!(
            !slow_only.behind(),
            "slow to come out, but every frame encoded"
        );
    }
}
