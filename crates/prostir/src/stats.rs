//! The report of what the streams sent, logged every [`REPORT_EVERY`] while a headset
//! has a session: the control loop's (`Displays` keeps a [`Reports`]), with the time
//! passed in. Per stream: its frames, bytes, keyframes and encoding time, and what its
//! frame gate let through; per headset: what its outbox sent and dropped, frames
//! skipped waiting for a keyframe, how long frames took to show, sound, pings.
//!
//! The router only counts (`Router::take_counts`, which starts the counts anew). What
//! the counts mean is decided here: whether an encoder falls behind its monitor or
//! keeps up again (said once each way), and whether one that kept falling behind with
//! the slower preset goes to the faster one (`Router::slow_down`).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use log::{info, warn};
use prostir_proto::stats::{Histogram, Period};

use crate::encoder::Level;
use crate::events::SessionId;
use crate::outbox::OutboxStats;
use crate::screen::ScreenId;

/// How often the report is logged (see [`Reports::report`]).
pub const REPORT_EVERY: Duration = Duration::from_secs(10);

/// What one stream's encoder made over one window of the report (see
/// [`Reports::report`]), whoever got it.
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

/// A stream whose encoder is behind this long, in every window of the report, goes to
/// the faster preset (about one window of [`REPORT_EVERY`]: a window is a little
/// short or long).
const SLOW_DOWN_AFTER_MS: u32 = 9_000;

/// What the router counted since it was last asked (see `Router::take_counts`).
#[derive(Debug, Default)]
pub struct Counts {
    /// What each stream's encoder made, whoever got it.
    pub streams: Vec<Made>,
    /// What went to the headset of each session.
    pub sessions: Vec<Delivered>,
    /// Slices of sound not sent, being silence.
    pub silent: u32,
}

/// What one stream's encoder made.
#[derive(Debug)]
pub struct Made {
    pub id: ScreenId,
    /// The screen's name, for the log.
    pub name: String,
    /// When its encoder started: one encoder of the stream told from the next.
    pub started: Instant,
    /// Raised each time its encoder is tuned anew (a new gate, another bitrate or
    /// preset): whether it falls behind counts from then.
    pub tunings: u32,
    /// Its encoder sharpens a still picture (the slower preset), and it fell back to
    /// the faster one already.
    pub sharpens: bool,
    pub slowed: bool,
    pub stats: StreamStats,
}

/// What went to the headset of one session.
#[derive(Debug)]
pub struct Delivered {
    pub session: SessionId,
    pub outbox: OutboxStats,
    pub streams: Vec<Shown>,
}

/// Of one stream, for one headset.
#[derive(Debug)]
pub struct Shown {
    pub id: ScreenId,
    pub name: String,
    /// Encoded on the PC to handed to the headset's compositor, as it reported back.
    pub shown: Histogram,
    /// Frames not queued because it waited for a keyframe.
    pub skipped: u32,
}

/// What the report keeps of one stream's encoder between its windows.
#[derive(Debug, Clone, Copy)]
struct Watch {
    /// The encoder and its tuning it is about (see [`Made`]).
    started: Instant,
    tunings: u32,
    /// Its encoder was said to fall behind its monitor's full rate.
    behind: bool,
    /// For how long, in milliseconds, its encoder was behind in every window since.
    behind_ms: u32,
    /// What it made in the last window.
    measured: StreamStats,
}

impl Watch {
    /// A window of `made` ended: whether its encoder, with the slower preset, was
    /// behind in every window for [`SLOW_DOWN_AFTER_MS`] now, and is to go to the
    /// faster one.
    fn note_window(&mut self, made: &Made) -> bool {
        let stats = &made.stats;
        if stats.frames > 0 && stats.behind() {
            self.behind_ms = self.behind_ms.saturating_add(stats.window_ms);
        } else {
            self.behind_ms = 0;
        }
        made.sharpens && !made.slowed && self.behind_ms >= SLOW_DOWN_AFTER_MS
    }
}

/// When the report is due, and what it keeps of each stream between its windows.
#[derive(Debug)]
pub struct Reports {
    period: Period,
    streams: BTreeMap<ScreenId, Watch>,
}

impl Default for Reports {
    fn default() -> Self {
        Self {
            period: Period::new(REPORT_EVERY),
            streams: BTreeMap::new(),
        }
    }
}

/// An encoder to go to the faster preset: the stream, its encoder (see [`Made`]), its
/// name and for how many seconds it fell behind.
pub type SlowDown = (ScreenId, Instant, String, u32);

impl Reports {
    /// The first headset came: the next window starts at the next look (see
    /// [`Reports::due`]), the counts having been started anew.
    pub fn restart(&mut self) {
        self.period = Period::new(REPORT_EVERY);
    }

    /// Whether a window of the report ends at `now`: how long it was. The first look
    /// starts the first window.
    pub fn due(&mut self, now: Instant) -> Option<Duration> {
        self.period.due(now)
    }

    /// What the encoder of stream `id` that started at `started` (see [`Made`]) made
    /// in the last window of the report, once one ended: nothing of an encoder before
    /// it, nor of a stream gone (`started` none).
    pub fn measured(&self, id: ScreenId, started: Option<Instant>) -> Option<StreamStats> {
        self.streams
            .get(&id)
            .filter(|w| Some(w.started) == started)
            .map(|w| w.measured)
    }

    /// Logs a window of `window` from `counts`: one line per stream and per stream
    /// and headset, then one for sound and one for the round trip of the pings, for
    /// each headset (with more than one, each line names its session). Returns the
    /// encoders to go to the faster preset.
    pub fn report(&mut self, window: Duration, counts: Counts) -> Vec<SlowDown> {
        let Counts {
            streams,
            sessions,
            silent,
        } = counts;
        // A stream gone is forgotten, so a new one with its number starts afresh.
        self.streams
            .retain(|id, _| streams.iter().any(|m| m.id == *id));
        let mut slow = Vec::new();
        for made in &streams {
            let watch = self.watch(made);
            let stats = made.stats;
            // Said once when its encoder falls behind, once when it keeps up.
            let news = (stats.frames > 0)
                .then(|| stats.behind())
                .filter(|b| *b != watch.behind);
            if let Some(b) = news {
                watch.behind = b;
            }
            if watch.note_window(made) {
                slow.push((
                    made.id,
                    made.started,
                    made.name.clone(),
                    stats.window_ms / 1000,
                ));
            }
            log_stream(&made.name, &stats, news);
        }
        let several = sessions.len() > 1;
        for delivered in sessions {
            log_session(window, delivered, silent, several);
        }
        slow
    }

    /// What the report keeps of the encoder `made` is about: anew for another encoder,
    /// and counting behind anew once it is tuned anew.
    fn watch(&mut self, made: &Made) -> &mut Watch {
        let fresh = Watch {
            started: made.started,
            tunings: made.tunings,
            behind: false,
            behind_ms: 0,
            measured: made.stats,
        };
        let watch = self.streams.entry(made.id).or_insert(fresh);
        if watch.started != made.started {
            *watch = fresh;
        } else if watch.tunings != made.tunings {
            watch.tunings = made.tunings;
            watch.behind_ms = 0;
        }
        watch.measured = made.stats;
        watch
    }
}

/// Logs what a stream's encoder made, and whether it fell behind or keeps up again
/// (`behind`: news only).
fn log_stream(name: &str, stats: &StreamStats, behind: Option<bool>) {
    if stats.frames > 0 {
        info!("{name}: {}", stats.summary());
    }
    let hz = stats.gate.map_or(0.0, |g| f64::from(g.rate_mhz) / 1e3);
    match behind {
        Some(true) => warn!(
            "{name}: the encoder dropped {} frames in {} s, still busy with the ones \
             before (it takes {:.1} ms a frame): it cannot keep up with the monitor at \
             {hz:.0} Hz",
            stats.gate.map_or(0, |g| g.dropped),
            stats.window_ms / 1000,
            f64::from(stats.encode_us_avg) / 1e3
        ),
        Some(false) => info!("{name}: the encoder keeps up with {hz:.0} Hz again"),
        None => {}
    }
}

/// Logs what went to one headset in a window of `window`, with the slices of sound
/// held back as `silent` (`several`: each line names its session).
fn log_session(window: Duration, delivered: Delivered, silent: u32, several: bool) {
    let Delivered {
        session,
        outbox: mut stats,
        streams,
    } = delivered;
    let whose = if several {
        format!(" (session {session})")
    } else {
        String::new()
    };
    for Shown {
        id,
        name,
        shown,
        skipped,
    } in streams
    {
        let video = stats.video.remove(&id.wire()).unwrap_or_default();
        if video.frames == 0 && video.dropped.total() == 0 && skipped == 0 {
            continue;
        }
        let shown = match shown.count() {
            0 => "no reports".to_owned(),
            n => format!("{} ({n} reports)", shown.summary_ms()),
        };
        info!(
            "{name}: {}; {skipped} skipped waiting for a keyframe; encoded → shown in headset {shown}{whose}",
            video.summary(window),
        );
    }
    if stats.audio_wait.count() > 0 || stats.audio_dropped > 0 || silent > 0 {
        info!(
            "sound: sent {} slices, waited in outbox {}; dropped {}; {silent} of \
             silence not sent{whose}",
            stats.audio_wait.count(),
            stats.audio_wait.summary_ms(),
            stats.audio_dropped
        );
    }
    info!(
        "link: round trip {} ({} pings answered){whose}",
        stats.round_trip.summary_ms(),
        stats.round_trip.count()
    );
}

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

    fn id(n: u32) -> ScreenId {
        ScreenId::from_wire(prostir_proto::state::DisplayId(n))
    }

    /// A window of `window_ms` of stream 5's encoder that started at `started`, tuned
    /// `tunings` times, with the slower preset, in which `dropped` frames were dropped
    /// before it.
    fn window(started: Instant, tunings: u32, dropped: u32, window_ms: u32) -> Made {
        Made {
            id: id(5),
            name: "test".into(),
            started,
            tunings,
            sharpens: true,
            slowed: false,
            stats: StreamStats {
                window_ms,
                frames: 560,
                gate: Some(GateStats {
                    level: Level::Full,
                    rate_mhz: 60_000,
                    fps_mhz: 60_000,
                    held: 0,
                    unchanged: 0,
                    dropped,
                }),
                ..StreamStats::default()
            },
        }
    }

    /// Whether the report of `made` alone moves its encoder to the faster preset.
    fn slows(reports: &mut Reports, made: Made) -> bool {
        let counts = Counts {
            streams: vec![made],
            ..Counts::default()
        };
        !reports.report(Duration::from_secs(10), counts).is_empty()
    }

    /// A stream whose encoder is behind in the windows of one report for about 10 s,
    /// with the slower preset, is to go to the faster one; a window that keeps up starts
    /// the count again, and so does the encoder tuned anew or started over. A stream
    /// already on the faster preset is left alone.
    #[test]
    fn a_stream_behind_for_ten_seconds_goes_to_the_faster_preset() {
        let mut reports = Reports::default();
        let t = Instant::now();
        let r = &mut reports;
        assert!(!slows(r, window(t, 1, 2, 10_000)), "a few frames");
        assert!(
            slows(r, window(t, 1, 40, 10_000)),
            "40 of 600 dropped over 10 s"
        );
        // A shorter window of dropping is not yet 10 s, and one that keeps up resets it.
        assert!(!slows(r, window(t, 1, 2, 10_000)));
        assert!(!slows(r, window(t, 1, 40, 4_000)) && !slows(r, window(t, 1, 40, 4_000)));
        assert!(slows(r, window(t, 1, 40, 4_000)), "12 s");
        let idle = Made {
            stats: StreamStats::default(),
            ..window(t, 1, 0, 10_000)
        };
        assert!(!slows(r, idle), "no frames: nothing counted");
        // Tuned anew, or another encoder: counted from then.
        assert!(!slows(r, window(t, 1, 40, 4_000)) && !slows(r, window(t, 1, 40, 4_000)));
        assert!(!slows(r, window(t, 2, 40, 4_000)), "4 s since it was tuned");
        assert!(!slows(r, window(t, 2, 40, 4_000)));
        let later = t + Duration::from_secs(1);
        assert!(
            !slows(r, window(later, 2, 40, 4_000)),
            "4 s of this encoder"
        );
        // Not with the faster preset (nothing to fall back from), nor once fell back.
        let fast = Made {
            sharpens: false,
            ..window(later, 3, 40, 10_000)
        };
        assert!(!slows(r, fast));
        let slowed = Made {
            slowed: true,
            ..window(later, 4, 40, 10_000)
        };
        assert!(!slows(r, slowed));
        assert!(
            slows(r, window(later, 5, 40, 10_000)),
            "the person chose again"
        );
        assert_eq!(
            reports.measured(id(5), Some(later)),
            Some(window(later, 5, 40, 10_000).stats),
            "what the last window measured"
        );
        // A stream gone is forgotten.
        reports.report(Duration::from_secs(10), Counts::default());
        assert_eq!(reports.measured(id(5), Some(later)), None);
    }

    /// What a window measured is said only of the encoder it measured: not of one that
    /// started the stream over since, nor of a stream gone, before the next window.
    #[test]
    fn what_was_measured_is_of_its_encoder_only() {
        let mut reports = Reports::default();
        let t = Instant::now();
        let made = window(t, 1, 0, 10_000);
        let stats = made.stats;
        slows(&mut reports, made);
        assert_eq!(reports.measured(id(5), Some(t)), Some(stats));
        let anew = t + Duration::from_secs(1);
        assert_eq!(reports.measured(id(5), Some(anew)), None, "another encoder");
        assert_eq!(reports.measured(id(5), None), None, "the stream is gone");
        assert_eq!(reports.measured(id(6), Some(t)), None, "another stream");
    }
}
