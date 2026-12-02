//! The PC's own displays put clear of the monitors as the eye sees them
//! (plans/pc-display-placement.md, section 5): the group, one piece, turned down round
//! the eye (or up, when it stands over the monitors) by the least angle at which no
//! monitor is seen over any of it, from the eye or from the head leaning 10 cm any way,
//! and none cuts into it in the room; its middles no lower than 45° below eye level,
//! no lower than the floor. Where there is no such place it is made smaller, down to
//! 60 %; where there is none then either, it goes where it is seen least into the
//! monitors, if that is less than where it stands. Monitors never cut into each other:
//! where every such place cuts, the group goes further, down as low as a hand may put a
//! monitor or up as high as the view goes, to the nearest place that does not (and,
//! where even that cuts, out of those bounds). Turned round the eye, it is seen as
//! large as before, and as far from the monitors over it as the angle it turned.
//!
//! Pure: `World` calls it once after something that may have covered the group, when
//! nothing is in a hand.
//!
//! TODO(plans/curved-overlap.md): a curved display or group is looked at as its chord,
//! a flat face, as everywhere in the layout code for now; the four flat strips the note
//! asks for go in with the curved monitors' fix.

#![forbid(unsafe_code)]

use glam::{Quat, Vec3};
use prostir_layout::space::{Frame, VIEW_CONE, cuts, elevation};

use super::apart::Look;
use super::limit::{Bounds, within};
use super::{Key, Placement, SEEN_SLACK};

/// The lowest the middle of a display of the group goes below eye level (45°: how one
/// looks at a laptop on a desk).
pub const LOW: f32 = 45.0 * std::f32::consts::PI / 180.0;

/// Where the floor is not known, how far below the eye the group's lower edge goes at
/// most (1 m: eyes over a low sofa).
pub const FLOOR_GUESS: f32 = 1.0;

/// How far apart, as seen from the eye, a display of the group and a monitor stand
/// once put apart (radians: a centimetre a metre away), but where they meet at an
/// edge (the group hung from a monitor).
pub const GAP: f64 = 0.01;

/// How far the head leans from where the arrangement was laid out around, each way,
/// for the monitors still to hide none of the group (sitting, a lean of 10 cm).
pub const LEAN: f32 = 0.10;

/// The most looks of a display of the group against a monitor one search takes (a few
/// milliseconds on the headset); past it the search takes what it found.
pub const CLEAR_WORK: usize = 40_000;

/// The sizes the group is tried at, as large as it is first.
const SCALES: [f32; 5] = [1.0, 0.9, 0.8, 0.7, 0.6];

/// The step the group is turned by while it looks for room: a degree, a centimetre
/// and a half a metre away, less than any monitor is high, so none is passed over.
const STEP: f32 = std::f32::consts::PI / 180.0;

/// How many halvings between the last step that did not clear and the first that did.
const HALVINGS: u32 = 10;

/// Two seen further apart than this (radians) are not looked at closer: apart with
/// [`GAP`] to spare.
const APART: f64 = 3.0 * GAP;

/// How much higher than the middle of each monitor seen over it (radians, about 3°)
/// the middle of a group is that goes up out of their way rather than down.
const OVER: f64 = 0.05;

/// How bad a cut is, past any depth seen (a sine, no more than 1).
const CUT: f64 = 2.0;

/// A place found further out: how far turned, how, and what it is seen into there.
type Found<K> = (f32, Turn, Vec<(K, K, f64)>);

/// A display: its number, where it stands, how high it is.
pub type Face<K> = (K, Placement, f32);

/// How the group is moved: made `scale` times as large round `hinge` (the middle of its
/// top edge going down, of its bottom edge going up), then turned by `angle` (radians)
/// round `axis` through `eye`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub eye: Vec3,
    pub axis: Vec3,
    pub angle: f32,
    pub hinge: Vec3,
    pub scale: f32,
}

/// `p` moved by `t`.
pub fn turned(p: &Placement, t: &Turn) -> Placement {
    let scaled = t.hinge + (p.position - t.hinge) * t.scale;
    let q = Quat::from_axis_angle(t.axis, t.angle);
    Placement {
        position: t.eye + q * (scaled - t.eye),
        rotation: (q * p.rotation).normalize(),
        width: p.width * t.scale,
    }
}

/// What the group is to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Cleared<K> {
    /// Stay: nothing is seen over it deeper than allowed.
    Stays,
    /// Move so: clear of every monitor.
    Moved(Turn),
    /// No room: move so (none: stay), the least bad place; the pairs seen into each
    /// other there and how deep (radians, from the eye or leaning, the most), which
    /// they may stay from now on but get no deeper.
    Least(Option<Turn>, Vec<(K, K, f64)>),
}

/// What the group is cleared of, and within what.
#[derive(Debug, Clone, Copy)]
pub struct Clear<'a, K> {
    /// The PC's own displays shown, the first one's plane the group's: where each
    /// stands, or would stand in the group when its stream has not come yet.
    pub group: &'a [Face<K>],
    /// The monitors (window panels, menus and the keyboard are not).
    pub others: &'a [Face<K>],
    /// Pairs (of the group, a monitor) that may be seen this deep into each other
    /// (radians): put so by hand, or as the least bad place.
    pub base: &'a [(K, K, f64)],
    /// The arrangement's frame: its eye is where the group is looked at from.
    pub frame: Frame,
    /// The floor's height, where known.
    pub floor: Option<f32>,
    pub bounds: Bounds,
}

/// The eyes the group is looked at from: the frame's, and leaning [`LEAN`] from it
/// along each of the frame's axes.
pub fn eyes(frame: &Frame) -> [Vec3; 7] {
    let off = |v: Vec3| frame.eye + frame.turn * (v * LEAN);
    [
        frame.eye,
        off(Vec3::X),
        off(-Vec3::X),
        off(Vec3::Y),
        off(-Vec3::Y),
        off(Vec3::Z),
        off(-Vec3::Z),
    ]
}

/// How the group stands as moved by a [`Turn`].
#[derive(Debug)]
struct Judged<K> {
    /// Nothing is cut, and nothing seen deeper into it than allowed.
    keep: bool,
    /// And apart by [`GAP`] from the eye, where nothing allows more.
    place: bool,
    /// The most a pair is seen into each other past what it may (radians), from any
    /// eye; a cut, more than any.
    worst: f64,
    /// The pairs seen into each other, and how deep at most.
    depths: Vec<(K, K, f64)>,
    /// The monitors seen over it from the eye deeper than they may.
    over: Vec<usize>,
}

/// A search for room, with what does not change in it.
struct Search<'a, K> {
    c: &'a Clear<'a, K>,
    eyes: [Vec3; 7],
    /// The monitors as each eye sees them.
    seen: Vec<[Look; 7]>,
    axis: Vec3,
    top: Vec3,
    bottom: Vec3,
    /// The middle of the group's box, in the frame.
    middle: Vec3,
    /// How many looks one judgement takes at most.
    per: usize,
}

/// Where the group goes, if anywhere (see the module's description). `work` counts the
/// looks taken (see [`CLEAR_WORK`]).
pub fn clear_group<K: Key>(c: &Clear<'_, K>, work: &mut usize) -> Cleared<K> {
    match Search::new(c) {
        Some(search) => search.run(work),
        None => Cleared::Stays,
    }
}

/// The pairs (of the group, a monitor) seen into each other where the group stands, and
/// how deep at most from the eye or leaning (see [`Cleared::Least`]): where a hand put
/// the group, they may stay so, no deeper.
pub fn seen_depths<K: Key>(c: &Clear<'_, K>) -> Vec<(K, K, f64)> {
    let Some(search) = Search::new(c) else {
        return Vec::new();
    };
    let mut work = 0;
    let none = search.turn(true, 0.0, 1.0);
    let base = Clear { base: &[], ..*c };
    Search { c: &base, ..search }
        .judge(&none, true, &mut work)
        .depths
}

impl<'a, K: Key> Search<'a, K> {
    fn new(c: &'a Clear<'a, K>) -> Option<Self> {
        let first = c.group.first()?;
        let eyes = eyes(&c.frame);
        let seen = c
            .others
            .iter()
            .map(|o| eyes.map(|e| Look::new(&o.1, o.2, e)))
            .collect();
        // The group's box in the first one's plane: its middle, and the middles of its
        // top and bottom edges.
        let (at, inv) = (first.1, first.1.rotation.inverse());
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for g in c.group {
            for corner in g.1.corners(g.2) {
                let l = inv * (corner - at.position);
                (lo, hi) = (lo.min(l), hi.max(l));
            }
        }
        let x = (lo.x + hi.x) / 2.0;
        let on = |y: f32| at.position + at.rotation * Vec3::new(x, y, 0.0);
        let middle = c.frame.to_local(on((lo.y + hi.y) / 2.0));
        let ahead = Vec3::new(middle.x, 0.0, middle.z).normalize_or(Vec3::NEG_Z);
        Some(Self {
            c,
            eyes,
            seen,
            // Turned round it by a positive angle, the group goes up.
            axis: c.frame.turn * ahead.cross(Vec3::Y),
            top: on(hi.y),
            bottom: on(lo.y),
            middle,
            per: c.group.len() * c.others.len() * eyes.len(),
        })
    }
}

impl<K: Key> Search<'_, K> {
    fn turn(&self, down: bool, angle: f32, scale: f32) -> Turn {
        Turn {
            eye: self.c.frame.eye,
            axis: self.axis,
            angle: if down { -angle } else { angle },
            hinge: if down { self.top } else { self.bottom },
            scale,
        }
    }

    fn run(&self, work: &mut usize) -> Cleared<K> {
        let now = self.judge(&self.turn(true, 0.0, 1.0), true, work);
        if now.keep {
            return Cleared::Stays;
        }
        // Up only for a group over the monitors seen over it: under them it would go
        // through them, a jump nobody expects.
        let middle = |p: &Placement| elevation(self.c.frame.to_local(p.position).as_dvec3());
        let group_up = elevation(self.middle.as_dvec3());
        let over = !now.over.is_empty()
            && now.over.iter().all(|&i| {
                self.c
                    .others
                    .get(i)
                    .is_some_and(|o| middle(&o.1) + OVER < group_up)
            });
        // The places tried at the group's size, for the least bad one.
        let mut tried: Vec<(Turn, Judged<K>)> = Vec::new();
        'sizes: for scale in SCALES {
            let narrowest = self
                .c
                .group
                .iter()
                .map(|g| g.1.width)
                .fold(f32::MAX, f32::min);
            if narrowest * scale < self.c.bounds.width_min_m - 1e-6 {
                break;
            }
            let mut found: Option<Turn> = None;
            for down in [true, false] {
                if !down && (scale != 1.0 || !over) {
                    continue;
                }
                let mut was = 0.0;
                for i in 1..=90 {
                    let angle = i as f32 * STEP;
                    let t = self.turn(down, angle, scale);
                    if !self.low(&t) {
                        break;
                    }
                    if *work + self.per > CLEAR_WORK {
                        break 'sizes;
                    }
                    let j = self.judge(&t, scale == 1.0, work);
                    let place = j.place;
                    if scale == 1.0 {
                        tried.push((t, j));
                    }
                    if place {
                        let (mut lo, mut hi) = (was, angle);
                        for _ in 0..HALVINGS {
                            if *work + self.per > CLEAR_WORK {
                                break;
                            }
                            let mid = (lo + hi) / 2.0;
                            if self.judge(&self.turn(down, mid, scale), false, work).place {
                                hi = mid;
                            } else {
                                lo = mid;
                            }
                        }
                        if found.is_none_or(|f| hi < f.angle.abs()) {
                            found = Some(self.turn(down, hi, scale));
                        }
                        break;
                    }
                    was = angle;
                }
            }
            if let Some(t) = found {
                return Cleared::Moved(t);
            }
        }
        let least = tried.into_iter().min_by(|a, b| {
            a.1.worst
                .total_cmp(&b.1.worst)
                .then(a.0.angle.abs().total_cmp(&b.0.angle.abs()))
        });
        let (t, j) = match least {
            Some((t, j)) if j.worst < now.worst => (Some(t), j),
            _ => (None, now),
        };
        if j.worst < CUT {
            return Cleared::Least(t, j.depths);
        }
        // Monitors never cut into each other: where every place within those bounds
        // cuts, further down, as low as a hand may put a monitor (70° below eye level,
        // or the floor where it is known), the least turn to a place clear as seen, or
        // else to one that cuts into none; only where there is none, up as high as the
        // view goes.
        let mut clear: Option<Found<K>> = None;
        let mut uncut: Option<Found<K>> = None;
        // Last, where even that cuts, wherever it cuts into none (as far as a quarter
        // of a turn each way), out of the bounds too.
        let mut out: Option<Found<K>> = None;
        for down in [true, false] {
            // Lower first: up only where down finds nothing within the bounds.
            if !down && (clear.is_some() || uncut.is_some()) {
                break;
            }
            let mut bounded = true;
            for i in 1..=90 {
                let angle = i as f32 * STEP;
                let t = self.turn(down, angle, 1.0);
                if *work + self.per > CLEAR_WORK {
                    break;
                }
                bounded &= self.may_stand(&t) && self.in_view(&t);
                if !bounded && (clear.is_some() || uncut.is_some()) {
                    break;
                }
                let j = self.judge(&t, true, work);
                if j.worst >= CUT {
                    continue;
                }
                let found = Some((angle, t, j.depths));
                let nearer = |c: &Option<Found<K>>| c.as_ref().is_none_or(|c| angle < c.0);
                if !bounded {
                    if nearer(&out) {
                        out = found;
                    }
                    break;
                }
                if j.place {
                    if nearer(&clear) {
                        clear = found;
                    }
                    break;
                }
                if nearer(&uncut) {
                    uncut = found;
                }
            }
        }
        match clear.or(uncut).or(out) {
            Some((_, t, depths)) => Cleared::Least(Some(t), depths),
            None => Cleared::Least(t, j.depths),
        }
    }

    /// Whether the middle of every display of the group moved by `t` is seen no higher
    /// than the view's cone.
    fn in_view(&self, t: &Turn) -> bool {
        let c = self.c;
        c.group
            .iter()
            .all(|g| elevation(c.frame.to_local(turned(&g.1, t).position).as_dvec3()) <= VIEW_CONE)
    }

    /// Whether every display of the group moved by `t` stands where a hand may put a
    /// monitor (as loosened for where it stands now; see `limit::within`).
    fn may_stand(&self, t: &Turn) -> bool {
        let c = self.c;
        let eye = c.frame.eye;
        c.group.iter().all(|g| {
            let aspect = g.2 / g.1.width.max(1e-6);
            within(
                &turned(&g.1, t),
                aspect,
                eye,
                c.floor,
                &c.bounds.loosened_for(&g.1, aspect, eye),
            )
        })
    }

    /// Whether every display of the group moved by `t` stands within the bounds: its
    /// middle no lower than [`LOW`] and no higher than the view's cone, its lower edge
    /// over the floor (or no lower than [`FLOOR_GUESS`] under the eye), and where a
    /// monitor may stand (as loosened for where it stands now).
    fn low(&self, t: &Turn) -> bool {
        let c = self.c;
        let eye = c.frame.eye;
        let floor = c
            .floor
            .map_or(eye.y - FLOOR_GUESS, |y| y + c.bounds.floor_gap_m);
        c.group.iter().all(|g| {
            let p = turned(&g.1, t);
            let up = elevation(c.frame.to_local(p.position).as_dvec3());
            let lowest = p
                .corners(g.2 * t.scale)
                .iter()
                .map(|v| v.y)
                .fold(f32::MAX, f32::min);
            up >= -f64::from(LOW) && up <= VIEW_CONE && lowest >= floor - 1e-4
        }) && self.may_stand(t)
    }

    /// How the group stands moved by `t`. Unless `full`, only until it is plain it
    /// cannot stay there.
    fn judge(&self, t: &Turn, full: bool, work: &mut usize) -> Judged<K> {
        let c = self.c;
        let mut j = Judged {
            keep: true,
            place: true,
            worst: f64::MIN,
            depths: Vec::new(),
            over: Vec::new(),
        };
        for g in c.group {
            let p = turned(&g.1, t);
            let h = g.2 * t.scale;
            let looks = self.eyes.map(|e| Look::new(&p, h, e));
            for (i, o) in c.others.iter().enumerate() {
                let base = c
                    .base
                    .iter()
                    .find(|b| b.0 == g.0 && b.1 == o.0)
                    .map_or(0.0, |b| b.2);
                let seen = &self.seen[i];
                let cut = cuts(&p, h, &o.1, o.2);
                // Hung from it: no lean shows more of one than the eye does.
                let edge = !looks[0].apart_by(&seen[0], APART) && at_edge((&p, h), (&o.1, o.2));
                let mut most = f64::MIN;
                for (e, look) in looks.iter().enumerate() {
                    if e > 0 && edge {
                        break;
                    }
                    let d = if look.apart_by(&seen[e], APART) {
                        -APART / 2.0
                    } else {
                        *work += 1;
                        look.depth(&seen[e])
                    };
                    most = most.max(d);
                    if d > base + SEEN_SLACK {
                        j.keep = false;
                        if e == 0 {
                            j.over.push(i);
                        }
                    }
                    if e == 0 && base <= 0.0 && !edge && d > -GAP {
                        j.place = false;
                    }
                    j.worst = j.worst.max(d - base);
                }
                if cut {
                    j.keep = false;
                    j.worst = j.worst.max(CUT + most);
                }
                j.place &= j.keep;
                if most > 0.0 {
                    j.depths.push((g.0, o.0, most));
                }
                if !full && !j.place {
                    return j;
                }
            }
        }
        j
    }
}

/// Whether two displays (place, height) meet at an edge: an edge of each along one line
/// (within 5 mm) over a centimetre at least, as a display hung from a monitor.
fn at_edge(a: (&Placement, f32), b: (&Placement, f32)) -> bool {
    let edges = |(p, h): (&Placement, f32)| {
        let c = p.corners(h);
        [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])]
    };
    edges(a).into_iter().any(|(p, q)| {
        let dir = (q - p).normalize_or_zero();
        let length = (q - p).length();
        edges(b).into_iter().any(|(r, s)| {
            let off = |x: Vec3| (x - p).reject_from_normalized(dir).length();
            let (t0, t1) = ((r - p).dot(dir), (s - p).dot(dir));
            let overlap = t0.max(t1).min(length) - t0.min(t1).max(0.0);
            off(r) < 0.005 && off(s) < 0.005 && overlap > 0.01
        })
    })
}

#[cfg(test)]
mod tests;
