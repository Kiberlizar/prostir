//! "Auto" for the scale of the PC's virtual monitors (`plans/desktop-scale.md`): the
//! main headset picks for each monitor in Auto the smallest scale the PC offers at
//! which a logical pixel of its desktop takes at least [`LINE`] of the headset's
//! pixels where the monitor is shown, and asks the PC for it (`Request::AutoScale`).
//!
//! The number is `k`, headset pixels per logical pixel: the headset pixels a pixel of
//! the stream takes (`clarity::shown`, worked out by the world for each monitor where it
//! goes) times the scale. Monitors glued edge to edge (a row, a stack) get one scale,
//! or a window would change its size across the seam: the smallest at which `k` reaches
//! the line on each of them. One whose scale was chosen by hand keeps it and has no say,
//! but those on either side of it are of one row.
//! Nothing is asked while a monitor is in a hand or being resized: only once the
//! arrangement held for [`SETTLE`], past a margin either way ([`UP_BELOW`],
//! [`DOWN_FROM`]), at most every [`EVERY`] for a monitor, and never again a scale the
//! PC did not give while the monitor keeps its size. The PC's answer stands: where it
//! gave another scale than asked (the nearest its desktop takes) or none, a row goes
//! to the one it gave, and no further scale is tried. The choice depends on where the
//! monitors are shown in the headset only, never on the PC's desktop, so the PC's
//! change (and the layout that follows it) does not come back as another.
//!
//! Nothing is allocated once each monitor has its entry.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::ids::{DisplayKey, PcId};

/// The least headset pixels a logical pixel of the desktop takes in Auto: a stroke of
/// one logical pixel still lands on most of a headset pixel, and text is no worse
/// than at 1:1 (`plans/clarity-2026-11.md`, 6, measured with the compositor's
/// sharpening on, which Auto no longer turns on).
pub const LINE: f32 = 0.85;
/// A larger scale is asked only once `k` fell this far below the line (0.82)...
pub const UP_BELOW: f32 = LINE - MARGIN;
/// ... and a smaller one only when it keeps `k` this far above it (0.88): a monitor
/// moved about the line does not go back and forth.
pub const DOWN_FROM: f32 = LINE + MARGIN;
/// How far past the line `k` goes before the scale changes, either way.
pub const MARGIN: f32 = 0.03;
/// The lines "For development" offers (preview build), in hundredths.
pub const LINES: [u8; 3] = [85, 90, 100];
/// How long the arrangement holds, nothing in a hand, before a scale is asked: as the
/// desktop's arrangement (`world::ARRANGE_AFTER`).
pub const SETTLE: Duration = crate::world::ARRANGE_AFTER;
/// A monitor's scale is asked at most this often.
pub const EVERY: Duration = Duration::from_secs(3);
/// A scale asked that the monitor does not have this long after counts as not given
/// (the PC kept another, or gave the nearest its desktop takes); at once where it
/// shows another than it had.
pub const GIVEN_WITHIN: Duration = Duration::from_secs(5);
/// How often the monitors are looked at (not every frame).
pub const LOOK_EVERY: Duration = Duration::from_millis(200);
/// Monitors looked at together at most, as many as a PC lists.
pub const MAX: usize = 32;

/// `k` of a monitor shown at `p` headset pixels per stream pixel, at `scale` percent.
pub fn k(p: f32, scale: u16) -> f32 {
    p * f32::from(scale) / 100.0
}

/// The smallest of `scales` (percent, 100 or more) at which `k` reaches `line`;
/// where none does, the largest. None without a scale of 100 % or more.
pub fn smallest(p: f32, scales: &[u16], line: f32) -> Option<u16> {
    let ok = || scales.iter().copied().filter(|s| *s >= 100);
    ok().filter(|s| k(p, *s) >= line)
        .min()
        .or_else(|| ok().max())
}

/// The one scale of a row of glued monitors, each shown at so many headset pixels per
/// stream pixel and at its scale now (`row`), by `line`: the smallest at which `k`
/// reaches the line on each of them. A row that has one scale goes to it only where one
/// of them is past the margin (see [`settle_by`]); one with several (a monitor joined
/// it) always does. None for an empty row, or without a scale of 100 % or more.
pub fn for_row(
    row: impl Iterator<Item = (f32, u16)> + Clone,
    scales: &[u16],
    line: f32,
) -> Option<u16> {
    let least = row.clone().map(|(p, _)| p).min_by(f32::total_cmp)?;
    let to = smallest(least, scales, line)?;
    let (_, now) = row.clone().next()?;
    let stays = row
        .into_iter()
        .all(|(p, n)| n == now && settle_by(line, p, now, to) == now);
    Some(if stays { now } else { to })
}

/// The scale a monitor at `now` percent goes to, shown at `p`, `to` chosen for it, by
/// the line [`LINE`]: up only once `k` fell below [`UP_BELOW`], down only where `k`
/// stays at [`DOWN_FROM`] or more.
pub fn settle_on(p: f32, now: u16, to: u16) -> u16 {
    settle_by(LINE, p, now, to)
}

/// [`settle_on`] by the line `line`, the margin [`MARGIN`] either way.
pub fn settle_by(line: f32, p: f32, now: u16, to: u16) -> u16 {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match to.cmp(&now) {
        Equal => now,
        Greater if k(p, now) < line - MARGIN => to,
        Less if k(p, to) >= line + MARGIN => to,
        _ => now,
    }
}

/// A virtual monitor as the headset sees it now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub key: DisplayKey,
    /// In Auto; else its scale was chosen by hand: never asked for, it only joins the
    /// monitors glued to it into one group.
    pub auto: bool,
    /// Headset pixels per stream pixel where it goes (one in Auto).
    pub p: f32,
    /// Its scale now, percent.
    pub now: u16,
    /// Its stream's size, pixels.
    pub size: (u32, u32),
    /// Its group: the index in the list of the first monitor it is glued to (through
    /// others too), its own where none.
    pub group: usize,
}

/// What Auto keeps of a monitor.
#[derive(Debug, Clone, Copy, Default)]
struct Track {
    /// The scale wanted (other than the one it has), since when.
    want: Option<(u16, Instant)>,
    /// The scale asked last, when, the one the monitor had then, and the row's
    /// target it was asked for (itself, or the scale another kept, see [`Auto::pick`]).
    asked: Option<(u16, Instant, u16, u16)>,
    /// The scales the PC did not give, at the size it had then.
    refused: Refused,
}

/// Scales the PC did not give a monitor, while it keeps its size. All of them: with the
/// last one only, two that each rule out the other would be asked in turn for ever.
#[derive(Debug, Clone, Copy, Default)]
struct Refused {
    size: (u32, u32),
    scales: [u16; 16],
    /// For each, the row's target it was asked for.
    fors: [u16; 16],
    len: usize,
}

impl Refused {
    /// Whether `scale` is one of them (any, once there are more than it can hold).
    fn has(&self, scale: u16) -> bool {
        self.len == self.scales.len() || self.scales[..self.len].contains(&scale)
    }

    /// Whether one of them was asked for the row's target `to` in its place (the scale
    /// another kept): that answer was tried for this target already.
    fn fell_back(&self, to: u16) -> bool {
        self.len == self.scales.len()
            || (0..self.len).any(|i| self.fors[i] == to && self.scales[i] != to)
    }

    /// `scale`, asked for the row's target `for_`, was not given at `size`.
    fn add(&mut self, scale: u16, size: (u32, u32), for_: u16) {
        if self.size != size {
            *self = Self {
                size,
                ..Self::default()
            };
        }
        if !self.has(scale) {
            self.scales[self.len] = scale;
            self.fors[self.len] = for_;
            self.len += 1;
        }
    }

    /// The monitor has `scale` now, of `size`: the PC gives it after all (it took
    /// longer), and what it did not give at another size counts no more.
    fn seen(&mut self, scale: u16, size: (u32, u32)) {
        if self.size != size {
            self.len = 0;
        } else if self.len < self.scales.len()
            && let Some(i) = self.scales[..self.len].iter().position(|s| *s == scale)
        {
            self.len -= 1;
            self.scales[i] = self.scales[self.len];
            self.fors[i] = self.fors[self.len];
        }
    }
}

/// A monitor of a row as its scale is chosen: which one (none: not added yet), how it is
/// shown and its scale now.
pub type InRow = (Option<DisplayKey>, f32, u16);

/// Auto of one headset: what it asked and was refused, for each monitor.
#[derive(Debug, Default)]
pub struct Auto {
    tracks: HashMap<DisplayKey, Track>,
    /// When the monitors were last looked at.
    looked: Option<Instant>,
    /// The line `k` is to reach, in hundredths: [`LINE`] unless "For development"
    /// (preview build) chose another of [`LINES`]; none, [`LINE`].
    line: Option<u8>,
}

impl Auto {
    /// The line `k` is to reach.
    pub fn line(&self) -> f32 {
        self.line.map_or(LINE, |l| f32::from(l) / 100.0)
    }

    /// The line in hundredths, as "For development" shows it.
    pub fn line_percent(&self) -> u8 {
        self.line.unwrap_or(85)
    }

    /// Another line (hundredths, one of [`LINES`]), from "For development".
    pub fn set_line(&mut self, line: u8) {
        self.line = (LINES.contains(&line) && line != 85).then_some(line);
    }

    /// The scale a monitor shown at `p` is made at, of `scales`, glued to those of the
    /// `row`: the row's with it (see [`Auto::pick`]), so it needs no other once it is
    /// there. Alone, by the line.
    pub fn new_scale(
        &self,
        p: f32,
        row: impl Iterator<Item = InRow> + Clone,
        scales: &[u16],
    ) -> u16 {
        // As a monitor of the row at its scale.
        let joined = row.clone().next().map(|(_, _, now)| (None, p, now));
        self.pick(&joined.into_iter().chain(row), scales)
            .map(|(scale, _)| scale)
            .or_else(|| smallest(p, scales, self.line()))
            .unwrap_or(100)
    }

    /// The one scale for a `row`, of `scales`: by [`for_row`]; where the PC did not give
    /// one of it that, the scale that one keeps (the PC's answer), if the others can
    /// have it and none of them was refused one in its place for this target (that
    /// answer tried already). A row that has one scale keeps it then. None where there
    /// is no such scale: all stay as they are, and no other scale is tried (each would
    /// be another change of the PC's desktop, a few seconds apart, for a row that may
    /// have none). With the scale, the target it stands for.
    fn pick(
        &self,
        row: &(impl Iterator<Item = InRow> + Clone),
        scales: &[u16],
    ) -> Option<(u16, u16)> {
        let to = for_row(row.clone().map(|(_, p, now)| (p, now)), scales, self.line())?;
        let refused = |(key, _, now): InRow, scale: u16| {
            let track = key.and_then(|k| self.tracks.get(&k));
            now != scale && track.is_some_and(|t| t.refused.has(scale))
        };
        let free = |scale: u16| !row.clone().any(|m| refused(m, scale));
        if free(to) {
            return Some((to, to));
        }
        let (_, _, first) = row.clone().next()?;
        if row.clone().all(|(_, _, now)| now == first) {
            return Some((first, to));
        }
        let tried = row.clone().any(|(key, _, _)| {
            key.and_then(|k| self.tracks.get(&k))
                .is_some_and(|t| t.refused.fell_back(to))
        });
        if tried {
            return None;
        }
        row.clone()
            .filter(|m| refused(*m, to))
            .map(|(_, _, now)| now)
            .find(|now| scales.contains(now) && free(*now))
            .map(|kept| (kept, to))
    }

    /// Whether the monitors are to be looked at `now` (at most every [`LOOK_EVERY`]).
    pub fn look_due(&mut self, now: Instant) -> bool {
        if self
            .looked
            .is_some_and(|at| now.saturating_duration_since(at) < LOOK_EVERY)
        {
            return false;
        }
        self.looked = Some(now);
        true
    }

    /// The scales to ask now for those of `monitors` in Auto (of one PC, with their
    /// groups) out of `scales` (the PC's), into `asks` (emptied first; nothing allocated
    /// once long enough). A group takes one scale (see [`Auto::pick`]). It is asked for
    /// whole, in one look, once each of its changes held [`SETTLE`], none was asked in
    /// the last [`EVERY`] and none may still be answered, so its seams never stand
    /// mismatched and the desktop is laid out once. `moving`: something is in a hand,
    /// nothing is asked and the wait starts again.
    pub fn due(
        &mut self,
        monitors: &[Monitor],
        scales: &[u16],
        moving: bool,
        now: Instant,
        asks: &mut Vec<(DisplayKey, u16)>,
    ) {
        asks.clear();
        let n = monitors.len().min(MAX);
        for mon in monitors.iter().take(n).filter(|m| m.auto) {
            let track = self.tracks.entry(mon.key).or_default();
            track.refused.seen(mon.now, mon.size);
            // Asked, and at another scale than it had (the PC gave the nearest), or
            // answered and still not at it: not given.
            if let Some((s, at, had, for_)) = track.asked
                && s != mon.now
                && (mon.now != had || now.saturating_duration_since(at) >= GIVEN_WITHIN)
            {
                track.refused.add(s, mon.size, for_);
                track.asked = None;
            }
        }
        let mut target = [None; MAX];
        for (g, first) in monitors.iter().enumerate().take(n) {
            // Each group once, from its first monitor.
            if first.group != g {
                continue;
            }
            let of = |m: &&Monitor| m.auto && m.group == g;
            let row = monitors.iter().take(n).filter(of);
            let to = self.pick(&row.map(|m| (Some(m.key), m.p, m.now)), scales);
            for (i, m) in monitors.iter().enumerate().take(n) {
                if of(&m) {
                    target[i] = to;
                }
            }
        }
        // Each monitor: what it wants, since when; whether it holds a group back.
        let mut waits = [false; MAX];
        let mut wants = [false; MAX];
        for (i, mon) in monitors.iter().enumerate().take(n).filter(|m| m.1.auto) {
            let track = self.tracks.entry(mon.key).or_default();
            let Some((to, _)) = target[i].filter(|(to, _)| *to != mon.now) else {
                track.want = None;
                continue;
            };
            wants[i] = true;
            let since = match track.want {
                Some((s, since)) if s == to && !moving => since,
                _ => {
                    track.want = Some((to, now));
                    waits[i] = true;
                    continue;
                }
            };
            // Nor while the last request may still be answered: asked again, it would
            // never count as not given.
            let recent = track.asked.is_some_and(|(s, at, _, _)| {
                s != mon.now || now.saturating_duration_since(at) < EVERY
            });
            waits[i] = recent || now.saturating_duration_since(since) < SETTLE;
        }
        for (g, first) in monitors.iter().enumerate().take(n) {
            if first.group != g {
                continue;
            }
            let group = || (0..n).filter(move |&i| monitors[i].group == g);
            if !group().any(|i| wants[i]) || group().any(|i| wants[i] && waits[i]) {
                continue;
            }
            for i in group().filter(|&i| wants[i]) {
                let mon = &monitors[i];
                let Some((to, for_)) = target[i] else {
                    continue;
                };
                if let Some(track) = self.tracks.get_mut(&mon.key) {
                    track.asked = Some((to, now, mon.now, for_));
                }
                asks.push((mon.key, to));
            }
        }
    }

    /// The scale last asked for monitor `key`, while no answer said otherwise.
    pub fn asked(&self, key: DisplayKey) -> Option<u16> {
        self.tracks.get(&key)?.asked.map(|(s, _, _, _)| s)
    }

    /// The PC did not give `scale` to monitor `key` of `size`: not asked again while
    /// it keeps that size.
    pub fn refused(&mut self, key: DisplayKey, scale: u16, size: (u32, u32)) {
        let track = self.tracks.entry(key).or_default();
        let for_ = track.asked.map_or(scale, |(_, _, _, for_)| for_);
        track.refused.add(scale, size, for_);
        track.asked = None;
    }

    /// Only the monitors `keep` says stay are remembered (no allocation).
    pub fn retain(&mut self, keep: impl Fn(DisplayKey) -> bool) {
        self.tracks.retain(|k, _| keep(*k));
    }

    /// A new session with PC `pc`, or its end: nothing of before counts.
    pub fn forget_pc(&mut self, pc: PcId) {
        self.tracks.retain(|k, _| k.pc != pc);
    }
}

/// Puts each of `monitors` in the group of the first one it is glued to (through
/// others too), by `glued`, which says whether two are. Nothing is allocated.
pub fn group(monitors: &mut [Monitor], glued: impl Fn(DisplayKey, DisplayKey) -> bool) {
    let n = monitors.len().min(MAX);
    for (i, m) in monitors.iter_mut().enumerate().take(n) {
        m.group = i;
    }
    // Joined until nothing changes: a handful of monitors, a handful of passes.
    loop {
        let mut changed = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let (gi, gj) = (monitors[i].group, monitors[j].group);
                if gi == gj || !glued(monitors[i].key, monitors[j].key) {
                    continue;
                }
                let (low, high) = (gi.min(gj), gi.max(gj));
                for m in monitors.iter_mut().take(n) {
                    if m.group == high {
                        m.group = low;
                    }
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "a test's own starting time; the code under test takes the time as a parameter"
)]
mod tests {
    use super::*;
    use prostir_proto::state::DisplayId;

    const SCALES: [u16; 5] = [100, 125, 150, 175, 200];

    /// `Auto::due` of one call: the scales it asks.
    fn due_of(
        auto: &mut Auto,
        monitors: &[Monitor],
        moving: bool,
        now: Instant,
    ) -> Vec<(DisplayKey, u16)> {
        let mut asks = Vec::new();
        auto.due(monitors, &SCALES, moving, now, &mut asks);
        asks
    }

    fn key(id: u32) -> DisplayKey {
        DisplayKey::new(PcId([1; 8]), DisplayId(id))
    }

    fn monitor(id: u32, p: f32, now: u16) -> Monitor {
        Monitor {
            key: key(id),
            auto: true,
            p,
            now,
            size: (2560, 1440),
            group: 0,
        }
    }

    /// The table of the design: 1:1 stays at 100 %; 1920x1080 at the standard size
    /// 125 %; 2560x1440 standard 125 %, at 60 degrees 150 %; portrait 150 %. Never
    /// below 100 %; the largest where none reaches the line.
    #[test]
    fn the_smallest_scale_that_reaches_the_line() {
        let at = |p| smallest(p, &SCALES, LINE).unwrap();
        assert_eq!(at(1.0), 100);
        assert_eq!(at(0.70), 125);
        assert_eq!(at(0.77), 125);
        assert_eq!(at(0.59), 150);
        assert_eq!(at(0.67), 150);
        assert_eq!(at(1.6), 100);
        assert_eq!(at(0.3), 200);
        assert_eq!(smallest(0.7, &[50, 75], LINE), None);
        // Without 150 % (a PC that does not give it every size): the next one up.
        assert_eq!(smallest(0.59, &[100, 125, 200], LINE), Some(200));
    }

    /// A row takes one scale, the smallest that reaches the line on each of it,
    /// whatever its sizes: never one for the 4K and another for those beside it.
    #[test]
    fn a_row_takes_one_scale() {
        let of = |row: &[(f32, u16)]| for_row(row.iter().copied(), &SCALES, LINE);
        assert_eq!(of(&[(0.70, 100), (0.70, 100)]), Some(125));
        // A 4K made at 125 % beside two 2560x1440 at 100 %: each has its line by its own,
        // and they stood so for good.
        assert_eq!(of(&[(0.90, 100), (0.90, 100), (0.70, 125)]), Some(125));
        // All within the margin at 100 %, the 4K made at 125 %.
        assert_eq!(of(&[(0.83, 100), (0.83, 100), (0.83, 125)]), Some(125));
        // All have enough at 100 %, the 4K made elsewhere at 125 %.
        assert_eq!(of(&[(0.99, 100), (0.99, 100), (0.86, 125)]), Some(100));
        // 2560x1440 next to 1920x1080 of the same height: 0.59 and 0.79.
        assert_eq!(of(&[(0.59, 100), (0.79, 100)]), Some(150));
        // One scale already, within the margin: it stays.
        assert_eq!(of(&[(0.83, 100), (0.99, 100)]), Some(100));
        assert_eq!(of(&[(0.59, 100)]), Some(150));
        assert_eq!(of(&[]), None);
    }

    /// Up only below 0.82, down only where 0.88 holds: about the line nothing goes
    /// back and forth.
    #[test]
    fn a_margin_either_way() {
        assert_eq!(settle_on(0.83, 100, 125), 100, "0.83 is enough");
        assert_eq!(settle_on(0.81, 100, 125), 125);
        assert_eq!(settle_on(0.86, 125, 100), 125, "0.86 at 100 % is too near");
        assert_eq!(settle_on(0.89, 125, 100), 100);
        // Moved back and forth about the line: one change at most.
        let mut now = 100;
        for p in [0.84, 0.83, 0.86, 0.84, 0.87, 0.83] {
            let own = smallest(p, &SCALES, LINE).unwrap();
            now = settle_on(p, now, own);
        }
        assert_eq!(now, 100);
    }

    /// Nothing while moving; once let go, one request after the arrangement held for
    /// 0.8 s; not again for 3 s; a scale not given is not asked again at that size,
    /// and is once the size changes.
    #[test]
    fn asked_once_after_letting_go() {
        let mut auto = Auto::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let monitors = [monitor(1, 0.59, 100)];
        assert_eq!(due_of(&mut auto, &monitors, true, at(0)), []);
        assert_eq!(
            due_of(&mut auto, &monitors, true, at(2000)),
            [],
            "in a hand"
        );
        assert_eq!(
            due_of(&mut auto, &monitors, false, at(2100)),
            [],
            "just let go"
        );
        assert_eq!(due_of(&mut auto, &monitors, false, at(2700)), []);
        assert_eq!(
            due_of(&mut auto, &monitors, false, at(2850)),
            [(key(1), 150)]
        );
        assert_eq!(due_of(&mut auto, &monitors, false, at(3200)), [], "asked");
        // Given: nothing more.
        let given = [monitor(1, 0.59, 150)];
        assert_eq!(due_of(&mut auto, &given, false, at(9000)), []);
        // Refused at this size: not asked again; at another size it is.
        auto.refused(key(1), 200, (2560, 1440));
        let smaller = [monitor(1, 0.45, 150)];
        assert_eq!(due_of(&mut auto, &smaller, false, at(10_000)), []);
        assert_eq!(due_of(&mut auto, &smaller, false, at(20_000)), []);
        let resized = [Monitor {
            size: (1920, 1080),
            ..monitor(1, 0.45, 150)
        }];
        assert_eq!(due_of(&mut auto, &resized, false, at(21_000)), []);
        assert_eq!(
            due_of(&mut auto, &resized, false, at(22_000)),
            [(key(1), 200)]
        );
        // Answered but never at it: not given, not asked again at that size.
        assert_eq!(due_of(&mut auto, &resized, false, at(28_000)), []);
        assert_eq!(due_of(&mut auto, &resized, false, at(40_000)), []);
    }

    /// Another line from "For development": the same monitor wants more; back at
    /// 0.85, as before.
    #[test]
    fn another_line() {
        let mut auto = Auto::default();
        let alone = std::iter::empty::<InRow>;
        assert_eq!(auto.new_scale(0.77, alone(), &SCALES), 125);
        auto.set_line(100);
        assert_eq!(auto.line_percent(), 100);
        assert_eq!(auto.new_scale(0.77, alone(), &SCALES), 150);
        assert_eq!(settle_by(1.0, 0.99, 100, 125), 100, "within the margin");
        assert_eq!(settle_by(1.0, 0.96, 100, 125), 125);
        auto.set_line(85);
        assert_eq!(auto.line(), LINE);
        auto.set_line(42);
        assert_eq!(auto.line(), LINE, "not one of the lines");
    }

    /// The margin is the group's: two glued monitors, one past the margin and one
    /// not, both change, asked for in the same look; neither past it, both stay.
    #[test]
    fn a_group_changes_together() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let glued = |a: (f32, u16), b: (f32, u16)| {
            [
                monitor(1, a.0, a.1),
                Monitor {
                    group: 0,
                    ..monitor(2, b.0, b.1)
                },
            ]
        };
        // Up: 0.84 is enough alone, 0.80 is not: both to 125 %.
        let mut auto = Auto::default();
        let up = glued((0.84, 100), (0.80, 100));
        assert!(due_of(&mut auto, &up, false, at(0)).is_empty());
        assert_eq!(
            due_of(&mut auto, &up, false, at(1000)),
            [(key(1), 125), (key(2), 125)]
        );
        // Down: at 125 % one keeps 0.88, the other not quite: both go.
        let mut auto = Auto::default();
        let down = glued((0.705, 150), (0.70, 150));
        assert!(due_of(&mut auto, &down, false, at(0)).is_empty());
        assert_eq!(
            due_of(&mut auto, &down, false, at(1000)),
            [(key(1), 125), (key(2), 125)]
        );
        // Neither past the margin: both stay, nothing asked.
        let mut auto = Auto::default();
        let stay = glued((0.84, 100), (0.83, 100));
        assert!(due_of(&mut auto, &stay, false, at(0)).is_empty());
        assert!(due_of(&mut auto, &stay, false, at(5000)).is_empty());
    }

    /// Monitors of one group, by what each is shown at and its scale now; the one
    /// `by_hand` not in Auto.
    fn row(of: &[(f32, u16)], by_hand: Option<u32>) -> Vec<Monitor> {
        of.iter()
            .zip(1..)
            .map(|(&(p, now), id)| Monitor {
                auto: by_hand != Some(id),
                ..monitor(id, p, now)
            })
            .collect()
    }

    /// Asked over and over for `secs` seconds from `from` (a look every 0.2 s), the PC
    /// giving each scale asked at once: how many times each was asked.
    fn given(auto: &mut Auto, row: &mut [Monitor], from: Instant, secs: u64) -> Vec<usize> {
        let mut asked = vec![0; row.len()];
        for i in 0..secs * 5 {
            let now = from + LOOK_EVERY * i as u32;
            for (key, scale) in due_of(auto, row, false, now) {
                for (m, n) in row.iter_mut().zip(&mut asked) {
                    if m.key == key {
                        m.now = scale;
                        *n += 1;
                    }
                }
            }
        }
        asked
    }

    /// A 4K joins a row of two 2560x1440, leaves it, and is resized in it: one scale for
    /// the row each time, each monitor asked once at most, and then never again; looked
    /// at for a minute each time, nothing goes back and forth.
    #[test]
    fn joined_left_and_resized_the_row_has_one_scale() {
        let mut auto = Auto::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let scales = |row: &[Monitor]| row.iter().map(|m| m.now).collect::<Vec<_>>();
        // The 4K joins at 125 %, which it needs; the others went without.
        let mut three = row(&[(0.90, 100), (0.90, 100), (0.70, 125)], None);
        assert_eq!(given(&mut auto, &mut three, at(0), 60), [1, 1, 0]);
        assert_eq!(scales(&three), [125, 125, 125]);
        // It leaves: they go back, it stays.
        three[2].group = 2;
        assert_eq!(given(&mut auto, &mut three, at(100), 60), [1, 1, 0]);
        assert_eq!(scales(&three), [100, 100, 125]);
        // It joins again, larger: 100 % is enough for all.
        three[2].group = 0;
        three[2].p = 0.95;
        assert_eq!(given(&mut auto, &mut three, at(200), 60), [0, 0, 1]);
        assert_eq!(scales(&three), [100, 100, 100]);
        // Made smaller in the row, down to the margin, then past it.
        three[2].p = 0.83;
        assert_eq!(given(&mut auto, &mut three, at(300), 60), [0, 0, 0]);
        three[2].p = 0.81;
        assert_eq!(given(&mut auto, &mut three, at(400), 60), [1, 1, 1]);
        assert_eq!(scales(&three), [125, 125, 125]);
        // About the line, resized every few seconds: it stays.
        for (i, p) in [0.84, 0.86, 0.83, 0.85, 0.87].into_iter().enumerate() {
            three[2].p = p;
            for m in &mut three[..2] {
                m.p = p;
            }
            let from = at(500 + 10 * i as u64);
            assert_eq!(given(&mut auto, &mut three, from, 5), [0, 0, 0], "{p}");
        }
    }

    /// One whose scale was chosen by hand keeps it and has no say, but those on either
    /// side of it are of one row: one scale.
    #[test]
    fn a_monitor_set_by_hand_joins_its_row_only() {
        let mut list = row(&[(0.90, 100), (0.30, 150), (0.70, 125)], Some(2));
        group(&mut list, |a, b| {
            [(1, 2), (2, 3)]
                .iter()
                .any(|&(x, y)| (key(x), key(y)) == (a, b))
        });
        assert!(list.iter().all(|m| m.group == 0));
        let mut auto = Auto::default();
        let asked = given(&mut auto, &mut list, Instant::now(), 30);
        assert_eq!(asked, [1, 0, 0]);
        assert_eq!(
            list.iter().map(|m| m.now).collect::<Vec<_>>(),
            [125, 150, 125]
        );
        // First in the list, and alone, too.
        for mut list in [
            row(&[(0.30, 100), (0.90, 100), (0.70, 125)], Some(1)),
            row(&[(0.30, 100)], Some(1)),
        ] {
            let asked = given(&mut auto, &mut list, Instant::now(), 30);
            assert_eq!(asked[0], 0);
            assert_eq!(list[0].now, 100);
            assert!(list[1..].iter().all(|m| m.now == 125));
        }
    }

    /// A scale one of a row was not given: the others go to the one it keeps, and
    /// nothing more is asked.
    #[test]
    fn one_not_given_the_scale_keeps_the_row_to_its_own() {
        let mut auto = Auto::default();
        let t0 = Instant::now();
        let mut list = row(&[(0.80, 100), (0.80, 100)], None);
        let later = |ms| t0 + Duration::from_millis(ms);
        assert!(due_of(&mut auto, &list, false, t0).is_empty());
        assert_eq!(
            due_of(&mut auto, &list, false, later(1000)),
            [(key(1), 125), (key(2), 125)]
        );
        list[0].now = 125;
        auto.refused(key(2), 125, list[1].size);
        let asked = given(&mut auto, &mut list, later(5000), 60);
        assert_eq!(asked, [1, 0]);
        assert_eq!((list[0].now, list[1].now), (100, 100));
        // Neither it nor the one that one has (which the PC does not offer) is to be had
        // for both: they stay as the PC has them, no other scale tried.
        let mut list = row(&[(0.80, 125), (0.80, 110)], None);
        assert_eq!(given(&mut auto, &mut list, later(100_000), 60), [0, 0]);
        assert_eq!((list[0].now, list[1].now), (125, 110));
        // A new monitor beside it is made at none of those, so it changes but once.
        let mut auto = Auto::default();
        auto.refused(key(1), 125, (2560, 1440));
        let beside = std::iter::once((Some(key(1)), 0.80, 100));
        assert_eq!(auto.new_scale(0.80, beside, &SCALES), 100);
    }

    /// A scale refused for an earlier target (the monitor shown elsewhere then) does not
    /// count as the one tried for the row's target now: a 2560x1440 refused 175 % once,
    /// now refused 150 % keeping 125 %, the 1920x1080 beside it is asked 125 %, not
    /// left at 150 % with a seam.
    #[test]
    fn a_refusal_for_another_target_leaves_the_row_one_more_scale() {
        let mut auto = Auto::default();
        let t0 = Instant::now();
        let wide = monitor(1, 0.65, 125);
        let full_hd = Monitor {
            size: (1920, 1080),
            ..monitor(2, 0.65, 150)
        };
        let track = auto.tracks.entry(key(1)).or_default();
        track.refused.add(175, wide.size, 175);
        track.refused.add(150, wide.size, 150);
        let list = [wide, full_hd];
        assert!(due_of(&mut auto, &list, false, t0).is_empty());
        assert_eq!(
            due_of(&mut auto, &list, false, t0 + Duration::from_secs(1)),
            [(key(2), 125)]
        );
        // That one refused too: nothing more for this target.
        auto.refused(key(2), 125, full_hd.size);
        assert!(due_of(&mut auto, &list, false, t0 + Duration::from_secs(10)).is_empty());
        assert!(due_of(&mut auto, &list, false, t0 + Duration::from_secs(20)).is_empty());
    }

    /// A PC that gives each monitor only some of the scales it offers (by its size):
    /// asked another, it gives the nearest of those (the larger of two as near) and says
    /// it is done, after `delay`. Asked over and over for `secs` seconds: when each
    /// request was made, and the scales each monitor had, in turn.
    fn nearest_given(
        auto: &mut Auto,
        row: &mut [Monitor],
        gives: &[Vec<u16>],
        delay: Duration,
        secs: u64,
    ) -> (Vec<u64>, Vec<Vec<u16>>) {
        let from = Instant::now();
        let (mut asked, mut had) = (Vec::new(), vec![Vec::new(); row.len()]);
        let mut coming: Vec<(Instant, usize, u16)> = Vec::new();
        for i in 0..secs * 5 {
            let now = from + LOOK_EVERY * i as u32;
            coming.retain(|&(at, m, scale)| {
                if at <= now {
                    row[m].now = scale;
                }
                at > now
            });
            for (h, m) in had.iter_mut().zip(row.iter()) {
                if h.last() != Some(&m.now) {
                    h.push(m.now);
                }
            }
            for (key, scale) in due_of(auto, row, false, now) {
                asked.push(i / 5);
                let m = row.iter().position(|m| m.key == key).expect("listed");
                let near = |s: &u16| (s.abs_diff(scale), u16::MAX - s);
                let given = *gives[m].iter().min_by_key(|s| near(s)).expect("some");
                coming.push((now + delay, m, given));
            }
        }
        (asked, had)
    }

    /// Two of a row that the PC gives different scales (a 2560x1440 at 100, 125
    /// and 200 %, the other 100, 150 and 175 %), each the nearest of its own to what is
    /// asked: the row settles on the first answers (the one the PC kept is asked of the
    /// other once), instead of walking through every scale to find one both take.
    #[test]
    fn a_row_the_pc_gives_the_nearest_settles_on_its_first_answers() {
        let mut auto = Auto::default();
        let mut list = row(&[(0.65, 100), (0.65, 100)], None);
        let gives = [vec![100, 125, 200], vec![100, 150, 175]];
        let (asked, had) = nearest_given(&mut auto, &mut list, &gives, Duration::ZERO, 120);
        let say = format!("{had:?}, asked at {asked:?} s");
        assert!(had.iter().all(|h| h.len() <= 2), "{say}");
        assert!(asked.len() <= 3, "{say}");
        assert!(asked.iter().all(|at| *at < 10), "{say}");
    }

    /// A PC that gives the nearest scale it can and says it is done, on many rows: each
    /// of one to four monitors gives some of the scales, answering at once or just
    /// before or after the next request may be made (3 s) and one counts as not given
    /// (5 s). The requests stop within half a minute, each monitor goes through few
    /// scales (the PC's answers, not every scale in turn), and a row whose monitors all
    /// give the same scales ends with one.
    #[test]
    fn a_pc_that_gives_the_nearest_is_not_asked_forever() {
        let mut seed: u64 = 9;
        let mut below = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % n
        };
        let (mut asking, mut mixed, mut most, mut last) = (Vec::new(), Vec::new(), 0, 0);
        let mut rows = 0;
        for case in 0..400 {
            let n = 1 + below(4);
            let gives: Vec<Vec<u16>> = (0..n)
                .map(|_| {
                    let mut some: Vec<u16> =
                        SCALES.iter().copied().filter(|_| below(3) > 0).collect();
                    if some.is_empty() {
                        some.push(SCALES[below(5)]);
                    }
                    some
                })
                .collect();
            for delay in [0, 1500, 2900, 3100, 4900, 5100] {
                rows += 1;
                let of: Vec<(f32, u16)> = gives
                    .iter()
                    .map(|g| (0.45 + below(60) as f32 / 100.0, g[below(g.len())]))
                    .collect();
                let mut list = row(&of, None);
                let mut auto = Auto::default();
                let delay = Duration::from_millis(delay);
                let (asked, had) = nearest_given(&mut auto, &mut list, &gives, delay, 240);
                let say = || format!("{case} {delay:?} {of:?} {gives:?}: {had:?}, {asked:?}");
                last = last.max(asked.iter().copied().max().unwrap_or(0));
                if asked.iter().any(|at| *at >= 30) {
                    asking.push(say());
                }
                let alike = gives.iter().all(|g| *g == gives[0]);
                if alike && list.iter().any(|m| m.now != list[0].now) {
                    mixed.push(say());
                }
                let had_most = had.iter().map(Vec::len).max().unwrap_or(0);
                most = most.max(had_most);
            }
        }
        eprintln!(
            "still asked after 30 s: {} of {rows}, the last at {last} s, mixed rows of \
             alike monitors: {}, scales one had at most: {most}",
            asking.len(),
            mixed.len()
        );
        assert!(asking.is_empty(), "{}", asking[0]);
        assert!(mixed.is_empty(), "{}", mixed[0]);
        // The one it had and the PC's answers, not every scale in turn.
        assert!(most <= 3, "{most}");
    }

    /// A new monitor is made at the row's scale with it, so nothing changes once it is
    /// there; where it needs more, the row follows.
    #[test]
    fn a_new_monitor_is_made_at_its_rows_scale() {
        let auto = Auto::default();
        let new = |p, row: &[(f32, u16)]| {
            let row = row.iter().zip(1..);
            auto.new_scale(
                p,
                row.map(|(&(p, now), id)| (Some(key(id)), p, now)),
                &SCALES,
            )
        };
        assert_eq!(new(0.83, &[]), 125);
        assert_eq!(new(0.83, &[(0.83, 100)]), 100, "within the margin");
        assert_eq!(new(0.99, &[(0.70, 125), (0.70, 125)]), 125);
        assert_eq!(new(0.70, &[(0.99, 100), (0.99, 100)]), 125);
    }

    /// A headset model not in the table has no `p`: the app puts no such monitor in
    /// the list, so nothing is asked. Groups join through a monitor between two.
    #[test]
    fn groups_join_through_others() {
        let mut list = [
            monitor(1, 0.7, 100),
            monitor(2, 0.7, 100),
            monitor(3, 0.7, 100),
            monitor(4, 0.7, 100),
        ];
        let pairs = [(1, 3), (3, 2)];
        group(&mut list, |a, b| {
            pairs
                .iter()
                .any(|&(x, y)| (key(x), key(y)) == (a, b) || (key(y), key(x)) == (a, b))
        });
        let groups: Vec<usize> = list.iter().map(|m| m.group).collect();
        assert_eq!(groups, [0, 0, 0, 3]);
        let mut auto = Auto::default();
        assert!(due_of(&mut auto, &[], false, Instant::now()).is_empty());
    }
}
