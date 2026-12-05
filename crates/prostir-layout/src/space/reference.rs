//! For the tests: whether two faces, flat or curved, cut into each other, worked out
//! apart from [`super::cut`] by brute force. Each face is a family of straight lines
//! along its height (a curved one's along its cylinder's axis), one every half a
//! millimetre across it; a line of one that goes through the other, both made `shrink`
//! smaller on every side, is a cut, and so is one that lies on the other (to a twentieth
//! of a millimetre) for some length within both. Slow, and it may miss a cut shorter
//! across both than half a millimetre: a difference from [`super::cut`] counts only
//! where this gives the same answer made a twentieth of a millimetre smaller and larger,
//! and with lines ten times closer together.
//!
//! Where it is blind: a line within about 1e-6 of the other's axis or plane counts as
//! along it, and a cut is found only as a sign change between two neighbouring lines;
//! at angles a little larger, up to some 1e-3, the place a line goes through the other
//! moves metres from one line to the next, and a cut can fall between lines. A line
//! within `ON` (0.05 mm) of the other counts as on it. A cut less than about a tenth of a
//! millimetre across both may be missed. The random pairs of `space::exact` meet none
//! of these that the checks above do not catch; the desks of the headset's tests ask
//! only for cuts deeper than a millimetre.

use crate::m;
use glam::DVec3;

use super::Face;

/// How far apart the lines are, across a face (metres).
pub const STEP: f64 = 0.0005;

/// A line lying this close to a face is on it (metres).
const ON: f64 = 0.00005;

/// A face in `f64`, made smaller on every side.
#[derive(Debug, Clone, Copy)]
struct Shape {
    o: DVec3,
    x: DVec3,
    y: DVec3,
    z: DVec3,
    hw: f64,
    hh: f64,
    /// For a curved one: its axis level with the chord's middle, radius, half angle.
    arc: Option<(DVec3, f64, f64)>,
}

impl Shape {
    fn new(f: &Face, shrink: f64) -> Option<Self> {
        let q = f.at.rotation.as_dquat().normalize();
        let (x, y, z) = (q * DVec3::X, q * DVec3::Y, q * DVec3::Z);
        let o = f.at.position.as_dvec3();
        let half = f64::from(f.at.width) / 2.0;
        let hh = f64::from(f.height) / 2.0 - shrink;
        if hh <= 0.0 || half <= 0.0 {
            return None;
        }
        match f.radius {
            None => {
                let hw = half - shrink;
                (hw > 0.0).then_some(Self {
                    o,
                    x,
                    y,
                    z,
                    hw,
                    hh,
                    arc: None,
                })
            }
            Some(r) => {
                let r = f64::from(r).max(half);
                let axis = o + z * (r * r - half * half).max(0.0).sqrt();
                let a = m::asin((half / r).min(1.0)) - shrink / r;
                (a > 0.0).then_some(Self {
                    o,
                    x,
                    y,
                    z,
                    hw: r * m::sin(a),
                    hh,
                    arc: Some((axis, r, a)),
                })
            }
        }
    }

    /// Its lines, `step` apart: a point of each level with its middle (and the way
    /// along all of them, `y`).
    fn lines(&self, step: f64) -> impl Iterator<Item = DVec3> + '_ {
        let across = match self.arc {
            None => 2.0 * self.hw,
            Some((_, r, a)) => 2.0 * a * r,
        };
        let n = (across / step).ceil().max(1.0) as usize;
        (0..n).map(move |i| {
            let s = (i as f64 + 0.5) / n as f64 * 2.0 - 1.0;
            match self.arc {
                None => self.o + self.x * (s * self.hw),
                Some((axis, r, a)) => {
                    let t = s * a;
                    axis + self.x * (r * m::sin(t)) - self.z * (r * m::cos(t))
                }
            }
        })
    }

    /// Whether `p`, taken to be on its surface, lies within it.
    fn holds(&self, p: DVec3) -> bool {
        match self.arc {
            None => {
                let d = p - self.o;
                d.dot(self.x).abs() < self.hw && d.dot(self.y).abs() < self.hh
            }
            Some((axis, _, a)) => {
                let d = p - axis;
                d.dot(self.y).abs() < self.hh && m::atan2(d.dot(self.x), -d.dot(self.z)).abs() < a
            }
        }
    }
}

/// Whether a line of `a` goes through `b`, or lies on it for some length within both.
/// Lines along `b` (along its plane, or its axis) do not go through it: there, one that
/// lies on it, or two next to each other on its two sides (where `a` crosses it between
/// them), and the point between them some length within both.
fn through(a: &Shape, b: &Shape, step: f64) -> bool {
    let way = a.y;
    let mut last: Option<(DVec3, f64)> = None;
    a.lines(step).any(|from| {
        let at = |v: f64| from + way * v;
        let within = |v: f64| v.abs() < a.hh && b.holds(at(v));
        // How far from `b` a line along it is (signed), or none for one across it.
        let off = match b.arc {
            None => {
                let (along, off) = (way.dot(b.z), (from - b.o).dot(b.z));
                if along.abs() > 1e-9 {
                    return within(-off / along);
                }
                off
            }
            Some((axis, r, _)) => {
                let d = from - axis;
                let (dx, dz) = (d.dot(b.x), d.dot(b.z));
                let (wx, wz) = (way.dot(b.x), way.dot(b.z));
                let k = wx * wx + wz * wz;
                if k > 1e-12 {
                    let (h, c) = (dx * wx + dz * wz, dx * dx + dz * dz - r * r);
                    let disc = h * h - k * c;
                    if disc <= 0.0 {
                        return false;
                    }
                    let root = disc.sqrt();
                    return within((-h - root) / k) || within((-h + root) / k);
                }
                m::hypot(dx, dz) - r
            }
        };
        let before = last.replace((from, off));
        if off.abs() < ON && lies_on(a, b, from) {
            return true;
        }
        before.is_some_and(|(p, f)| {
            (f < 0.0) != (off < 0.0)
                && f.abs() >= ON
                && off.abs() >= ON
                && lies_on(a, b, p + (from - p) * (f / (f - off)))
        })
    })
}

/// Whether the line of `a` from `from` (on `b`: along its axis, or in its plane) has
/// some length within both: along it, where it is within `b` is where its coordinates
/// on `b` (each linear in how far along it) are.
fn lies_on(a: &Shape, b: &Shape, from: DVec3) -> bool {
    let (mut lo, mut hi) = (-a.hh, a.hh);
    let mut keep = |at: f64, way: f64, half: f64| {
        // |at + way v| < half.
        if way.abs() < 1e-12 {
            if at.abs() >= half {
                hi = lo;
            }
            return;
        }
        let (p, q) = ((-half - at) / way, (half - at) / way);
        lo = lo.max(p.min(q));
        hi = hi.min(p.max(q));
    };
    match b.arc {
        None => {
            let d = from - b.o;
            keep(d.dot(b.x), a.y.dot(b.x), b.hw);
            keep(d.dot(b.y), a.y.dot(b.y), b.hh);
        }
        Some((axis, _, half)) => {
            let d = from - axis;
            if m::atan2(d.dot(b.x), -d.dot(b.z)).abs() >= half {
                return false;
            }
            keep(d.dot(b.y), a.y.dot(b.y), b.hh);
        }
    }
    hi > lo
}

/// Whether `a` and `b`, each made `shrink` smaller on every side (a curved one along its
/// arc), cut into each other (see the module's notes).
pub fn cuts(a: &Face, b: &Face, shrink: f64) -> bool {
    cuts_by_step(a, b, shrink, STEP)
}

/// [`cuts`] with the lines `step` apart.
pub fn cuts_by_step(a: &Face, b: &Face, shrink: f64, step: f64) -> bool {
    let (Some(x), Some(y)) = (Shape::new(a, shrink), Shape::new(b, shrink)) else {
        return false;
    };
    // Further apart than both reach: they cannot.
    let reach = |s: &Shape| {
        let deep = s.arc.map_or(0.0, |(_, r, a)| r * (1.0 - m::cos(a)));
        m::hypot(m::hypot(s.hw, s.hh), deep)
    };
    if x.o.distance(y.o) > reach(&x) + reach(&y) {
        return false;
    }
    through(&x, &y, step) || through(&y, &x, step)
}

/// Whether [`cuts`] says the same made `by` smaller and larger, as `shrink`: not a case
/// on the edge.
pub fn settled(a: &Face, b: &Face, shrink: f64, by: f64) -> bool {
    let at = cuts(a, b, shrink);
    cuts(a, b, shrink - by) == at && cuts(a, b, shrink + by) == at
}

/// How deep `a` and `b` cut into each other by [`cuts_by_step`] (metres, to a tenth of
/// a millimetre): the least each has to be made smaller on every side not to; 0 where
/// they do not at `from`.
pub fn depth(a: &Face, b: &Face, from: f64, step: f64) -> f64 {
    let cuts = |by: f64| cuts_by_step(a, b, by, step);
    if !cuts(from) {
        return 0.0;
    }
    let (mut lo, mut hi) = (from, f64::from(a.at.width.max(b.at.width)));
    while hi - lo > 1e-4 {
        let mid = (lo + hi) / 2.0;
        if cuts(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}
