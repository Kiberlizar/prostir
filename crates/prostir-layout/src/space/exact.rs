//! Whether a curved monitor cuts into another, exactly (`plans/curved-overlap.md`).
//!
//! A curved monitor is a part of a cylinder: in its own axes (x right, y up along the
//! cylinder's axis, z towards the viewer) the points `axis + x r sin t - z r cos t + y v`
//! for `|t| < a`, `|v| < h / 2`, its chord the flat monitor at `axis - z r cos a`. Both
//! faces are made [`CUT_SLACK`] smaller on every side first (a curved one on the same
//! cylinder), and they cut when they share a curve of some length.
//!
//! - Curved and flat: the plane meets the cylinder in an ellipse (or, parallel to its
//!   axis, in two lines). Along the ellipse every condition (within the curved one's
//!   height, within the flat one) is `S sin t + K cos t + C < 0`: an interval of `t`, or
//!   two. They cut when the intervals left share some length.
//! - Curved and curved: on one cylinder, the arcs overlap; on nearly tangent cylinders
//!   with nearly parallel axes, where the circles come closest they are within
//!   [`CUT_SLACK`] of each other (one surface along a strip), within both; with parallel
//!   axes, two circles meet in at most two points, each a line along the axes; else the
//!   curve where the cylinders meet either reaches an edge of one (an edge of one
//!   through the other's surface: a quadratic for a side edge, a quartic for a top or
//!   bottom one), or is closed within both, and then the line of one's surface nearest
//!   the other's axis goes through it.
//!
//! Only quadratics, sinusoids and a quartic on an interval, in `f64`. A sphere and a box
//! round each face first: most pairs are far apart.

use crate::m;
use glam::{DVec3, Vec3};

use super::{CUT_SLACK, FOLD_COS, FOLD_NEAR, Face};

/// Within this (metres) a line or a circle only touches a cylinder: a micrometre, below
/// the last bits of a placement's `f32` a metre away and far below [`CUT_SLACK`].
const TOUCH: f64 = 1e-6;

/// Axes this close (the sine of the angle between them) are parallel.
const PARALLEL: f64 = 1e-6;

/// Two cylinders whose axes are this close (the sine of the angle) and whose circles are
/// within [`CUT_SLACK`] of each other are one surface.
const ONE_SURFACE: f64 = 1e-4;

/// A face in `f64`, made smaller on every side.
#[derive(Debug, Clone, Copy)]
pub(super) struct Body {
    /// The middle of its chord, and its axes.
    o: DVec3,
    x: DVec3,
    y: DVec3,
    z: DVec3,
    /// Half its height.
    hh: f64,
    shape: Shape,
}

#[derive(Debug, Clone, Copy)]
enum Shape {
    /// Half its width.
    Flat { hw: f64 },
    /// A point of the cylinder's axis level with the chord's middle, its radius, and
    /// half the angle the arc spans.
    Arc { axis: DVec3, r: f64, a: f64 },
}

impl Body {
    /// `face` made `by` smaller on every side; none where nothing is left of it.
    pub(super) fn new(face: &Face, by: f64) -> Option<Self> {
        let p = &face.at;
        let q = p.rotation.as_dquat().normalize();
        let (x, y, z) = (q * DVec3::X, q * DVec3::Y, q * DVec3::Z);
        let o = p.position.as_dvec3();
        let hh = f64::from(face.height) / 2.0 - by;
        let half = f64::from(p.width) / 2.0;
        (hh > 0.0 && half > 0.0).then_some(())?;
        let shape = match face.radius {
            None => {
                let hw = half - by;
                (hw > 0.0).then_some(())?;
                Shape::Flat { hw }
            }
            Some(r) => {
                let r = f64::from(r).max(half);
                let c = (r * r - half * half).max(0.0).sqrt();
                let a = m::asin((half / r).min(1.0)) - by / r;
                (a > 0.0).then_some(())?;
                Shape::Arc {
                    axis: o + z * c,
                    r,
                    a: a.min(89f64.to_radians()),
                }
            }
        };
        Some(Self {
            o,
            x,
            y,
            z,
            hh,
            shape,
        })
    }

    /// The box round it: its middle and half its size along its axes.
    fn bounds(&self) -> (DVec3, DVec3) {
        match self.shape {
            Shape::Flat { hw } => (self.o, DVec3::new(hw, self.hh, 0.0)),
            Shape::Arc { axis, r, a } => {
                let (s, c) = m::sin_cos(a);
                (
                    axis - self.z * (r * (1.0 + c) / 2.0),
                    DVec3::new(r * s, self.hh, r * (1.0 - c) / 2.0),
                )
            }
        }
    }
}

/// A box: its middle, its axes, and half its size along them.
type Boxed = (DVec3, [DVec3; 3], DVec3);

/// Whether two boxes are apart along one of the fifteen ways that can tell.
fn boxes_apart(a: Boxed, b: Boxed) -> bool {
    let (ca, ua, ea) = a;
    let (cb, ub, eb) = b;
    let t = cb - ca;
    let reach = |axes: &[DVec3; 3], e: DVec3, l: DVec3| {
        e.x * axes[0].dot(l).abs() + e.y * axes[1].dot(l).abs() + e.z * axes[2].dot(l).abs()
    };
    let apart = |l: DVec3| t.dot(l).abs() > reach(&ua, ea, l) + reach(&ub, eb, l);
    if ua.iter().chain(&ub).any(|&l| apart(l)) {
        return true;
    }
    ua.iter().any(|&p| {
        ub.iter().any(|&q| {
            let l = p.cross(q);
            l.length_squared() > 1e-18 && apart(l)
        })
    })
}

/// The box round a body, as [`boxes_apart`] takes it.
fn boxed(b: &Body) -> Boxed {
    let (c, e) = b.bounds();
    (c, [b.x, b.y, b.z], e)
}

/// Whether `a` and `b`, one of them curved, cut into each other (see [`super::cut`]).
pub(super) fn cut(a: &Face, b: &Face) -> bool {
    // Either way round: each edge is measured from the other's line.
    if folded(a, b) || folded(b, a) {
        return true;
    }
    let (Some(x), Some(y)) = (
        Body::new(a, f64::from(CUT_SLACK)),
        Body::new(b, f64::from(CUT_SLACK)),
    ) else {
        return false;
    };
    meet(&x, &y)
}

/// Whether two bodies share a curve of some length.
pub(super) fn meet(a: &Body, b: &Body) -> bool {
    // A sphere round each box, then the boxes.
    let ((ca, ea), (cb, eb)) = (a.bounds(), b.bounds());
    if ca.distance(cb) > ea.length() + eb.length() {
        return false;
    }
    if boxes_apart(boxed(a), boxed(b)) {
        return false;
    }
    match (a.shape, b.shape) {
        (Shape::Flat { .. }, Shape::Flat { .. }) => flat_flat(a, b),
        (Shape::Arc { .. }, Shape::Flat { .. }) => arc_plane(a, b),
        (Shape::Flat { .. }, Shape::Arc { .. }) => arc_plane(b, a),
        (Shape::Arc { .. }, Shape::Arc { .. }) => arc_arc(a, b),
    }
}

/// Two flat bodies (only for the tests of this module: `cut` takes them to `cuts`):
/// the line their planes meet on runs through both.
fn flat_flat(a: &Body, b: &Body) -> bool {
    let (Shape::Flat { hw: aw }, Shape::Flat { hw: bw }) = (a.shape, b.shape) else {
        return false;
    };
    let way = a.z.cross(b.z);
    if way.length_squared() < 1e-18 {
        return false;
    }
    let (ha, hb) = (a.z.dot(a.o), b.z.dot(b.o));
    let from = (b.z.cross(way) * ha + way.cross(a.z) * hb) / way.length_squared();
    let along = |o: DVec3, x: DVec3, y: DVec3, hw: f64, hh: f64| {
        let d = from - o;
        clip(
            [d.dot(x), d.dot(y)],
            [way.dot(x), way.dot(y)],
            [hw, hh],
            (f64::MIN, f64::MAX),
        )
    };
    match (
        along(a.o, a.x, a.y, aw, a.hh),
        along(b.o, b.x, b.y, bw, b.hh),
    ) {
        (Some((a0, a1)), Some((b0, b1))) => a1.min(b1) - a0.max(b0) > 0.0,
        _ => false,
    }
}

/// The part of the line `from + t dir` within `|x| < half[0]`, `|y| < half[1]`, `t`
/// within `range` (Liang and Barsky); some length of it, or none.
fn clip(from: [f64; 2], dir: [f64; 2], half: [f64; 2], range: (f64, f64)) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = range;
    for i in 0..2 {
        for (p, q) in [(-dir[i], from[i] + half[i]), (dir[i], half[i] - from[i])] {
            if p.abs() < 1e-15 {
                if q <= 0.0 {
                    return None;
                }
                continue;
            }
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t1 - t0 > 1e-12).then_some((t0, t1))
}

/// Up to eight intervals of the angle round a cylinder, on the stack.
#[derive(Debug, Clone, Copy)]
struct Spans {
    at: [(f64, f64); 8],
    n: usize,
}

impl Spans {
    fn one(lo: f64, hi: f64) -> Self {
        let mut s = Self {
            at: [(0.0, 0.0); 8],
            n: 0,
        };
        s.push(lo, hi);
        s
    }

    fn push(&mut self, lo: f64, hi: f64) {
        if hi > lo
            && let Some(slot) = self.at.get_mut(self.n)
        {
            *slot = (lo, hi);
            self.n += 1;
        }
    }

    /// What of these keeps `s sin t + k cos t + c < 0`.
    fn keep(&self, s: f64, k: f64, c: f64) -> Self {
        use std::f64::consts::{PI, TAU};
        let rho = m::hypot(s, k);
        let mut out = Self {
            at: [(0.0, 0.0); 8],
            n: 0,
        };
        if rho < 1e-300 {
            return if c < 0.0 { *self } else { out };
        }
        let q = -c / rho;
        if q >= 1.0 {
            return *self;
        }
        if q <= -1.0 {
            return out;
        }
        // sin(t + psi) < q: t + psi within (pi - asin q, 2 pi + asin q), each turn.
        let psi = m::atan2(k, s);
        let (lo, hi) = (PI - m::asin(q) - psi, TAU + m::asin(q) - psi);
        for &(l, h) in &self.at[..self.n] {
            let first = ((l - hi) / TAU).floor() as i64;
            let last = ((h - lo) / TAU).ceil() as i64;
            for turn in first..=last {
                let shift = turn as f64 * TAU;
                out.push(l.max(lo + shift), h.min(hi + shift));
            }
        }
        out
    }

    fn any(&self) -> bool {
        self.at[..self.n].iter().any(|(lo, hi)| hi - lo > 1e-12)
    }
}

/// `t` moved by whole turns into (-pi, pi].
fn wrap(t: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    PI - (PI - t).rem_euclid(TAU)
}

/// A linear function of a point on curved `a`'s surface, `n . (X - p)`, as
/// `(sin t, cos t, v, 1)` coefficients.
fn linear(a: &Body, n: DVec3, p: DVec3) -> [f64; 4] {
    let Shape::Arc { axis, r, .. } = a.shape else {
        return [0.0; 4];
    };
    [r * n.dot(a.x), -r * n.dot(a.z), n.dot(a.y), n.dot(axis - p)]
}

/// Curved `a` and flat `b`.
fn arc_plane(a: &Body, b: &Body) -> bool {
    let (Shape::Arc { axis, r, a: half }, Shape::Flat { hw }) = (a.shape, b.shape) else {
        return false;
    };
    // Its plane: P sin t + Q cos t + ny v + e = 0.
    let [p, q, ny, e] = linear(a, b.z, b.o);
    if ny.abs() > PARALLEL {
        // v = -(P sin t + Q cos t + e) / ny along the ellipse; each condition
        // `al sin t + be cos t + ga v + ka < 0`, times ny with its sign.
        let m = ny.signum();
        let mut spans = Spans::one(-half, half);
        let ux = linear(a, b.x, b.o);
        let uy = linear(a, b.y, b.o);
        let conditions = [
            [0.0, 0.0, 1.0, -a.hh],
            [0.0, 0.0, -1.0, -a.hh],
            [ux[0], ux[1], ux[2], ux[3] - hw],
            [-ux[0], -ux[1], -ux[2], -ux[3] - hw],
            [uy[0], uy[1], uy[2], uy[3] - b.hh],
            [-uy[0], -uy[1], -uy[2], -uy[3] - b.hh],
        ];
        for [al, be, ga, ka] in conditions {
            spans = spans.keep(
                m * (al * ny - ga * p),
                m * (be * ny - ga * q),
                m * (ka * ny - ga * e),
            );
            if spans.n == 0 {
                return false;
            }
        }
        return spans.any();
    }
    // Parallel to the axis: P sin t + Q cos t + e = 0, a line along the axis for each t.
    let rho = m::hypot(p, q);
    if rho - e.abs() <= TOUCH {
        return false;
    }
    let (psi, s) = (m::atan2(q, p), m::asin(-e / rho));
    [s - psi, std::f64::consts::PI - s - psi]
        .into_iter()
        .any(|t| {
            let t = wrap(t);
            if t.abs() >= half {
                return false;
            }
            let at = axis + a.x * (r * m::sin(t)) - a.z * (r * m::cos(t)) - b.o;
            let from = [at.dot(b.x), at.dot(b.y)];
            let dir = [a.y.dot(b.x), a.y.dot(b.y)];
            clip(from, dir, [hw, b.hh], (-a.hh, a.hh)).is_some()
        })
}

/// The roots of `k v^2 + 2 b v + c` (`k` > 0), where they are two: a line through a
/// cylinder by more than [`TOUCH`] (`k (r^2 - d^2)` is what is under the root, `d` the
/// line's distance from the axis, so the test is on `r - d`).
fn through(k: f64, b: f64, c: f64, r: f64) -> Option<(f64, f64)> {
    let disc = b * b - k * c;
    (disc > 0.0).then_some(())?;
    // r - d > TOUCH, with d^2 = r^2 - disc / k.
    let d2 = r * r - disc / k;
    if d2 > 0.0 && r - d2.sqrt() <= TOUCH {
        return None;
    }
    let q = -(b + b.signum() * disc.sqrt());
    Some((q / k, c / q))
}

/// Curved `a` (axis point, radius) as seen from curved `b`'s axes: the point at angle
/// `t`, height 0, relative to `b`'s axis point.
#[derive(Debug, Clone, Copy)]
struct Seen {
    /// `[x, z, y]` in `b`'s axes: `k sin t + l cos t + m`.
    k: [f64; 3],
    l: [f64; 3],
    m: [f64; 3],
    /// `a`'s axis way in `b`'s axes.
    q: [f64; 3],
}

impl Seen {
    fn new(a: &Body, b: &Body) -> Option<Self> {
        let (
            Shape::Arc {
                axis: pa, r: ra, ..
            },
            Shape::Arc { axis: pb, .. },
        ) = (a.shape, b.shape)
        else {
            return None;
        };
        let d = pa - pb;
        let ways = [b.x, b.z, b.y];
        Some(Self {
            k: ways.map(|w| ra * a.x.dot(w)),
            l: ways.map(|w| -ra * a.z.dot(w)),
            m: ways.map(|w| d.dot(w)),
            q: ways.map(|w| a.y.dot(w)),
        })
    }

    /// `[x, z, y]` at angle `t`, height 0.
    fn at(&self, t: f64) -> [f64; 3] {
        let (s, c) = m::sin_cos(t);
        [0, 1, 2].map(|i| self.k[i] * s + self.l[i] * c + self.m[i])
    }

    /// The square of the sine of the angle between the axes.
    fn kappa(&self) -> f64 {
        self.q[0] * self.q[0] + self.q[1] * self.q[1]
    }
}

/// Whether the point `[x, z, y]` (relative to `b`'s axis point, in its axes) lies within
/// curved `b`, taking it to be on its cylinder.
fn on_arc(b: &Body, p: [f64; 3]) -> bool {
    let Shape::Arc { a, .. } = b.shape else {
        return false;
    };
    p[2].abs() < b.hh && m::atan2(p[0], -p[1]).abs() < a
}

/// Whether the line of curved `a` at angle `t` (within its height) goes through curved
/// `b` (within its edges).
fn line_through(a: &Body, b: &Body, seen: &Seen, t: f64) -> bool {
    let Shape::Arc { r: rb, .. } = b.shape else {
        return false;
    };
    let p = seen.at(t);
    let q = seen.q;
    let k = seen.kappa();
    let beta = p[0] * q[0] + p[1] * q[1];
    let gamma = p[0] * p[0] + p[1] * p[1] - rb * rb;
    let Some((v0, v1)) = through(k, beta, gamma, rb) else {
        return false;
    };
    [v0, v1]
        .into_iter()
        .any(|v| v.abs() < a.hh && on_arc(b, [p[0] + v * q[0], p[1] + v * q[1], p[2] + v * q[2]]))
}

/// Whether the top or bottom edge of curved `a`, at height `v`, goes through curved `b`.
fn arc_through(a: &Body, b: &Body, seen: &Seen, v: f64) -> bool {
    let (
        Shape::Arc {
            axis,
            r: ra,
            a: half,
        },
        Shape::Arc { r: rb, .. },
    ) = (a.shape, b.shape)
    else {
        return false;
    };
    // The box round the edge first.
    let (s, c) = m::sin_cos(half);
    let edge = (
        axis + a.y * v - a.z * (ra * (1.0 + c) / 2.0),
        [a.x, a.y, a.z],
        DVec3::new(ra * s, 0.0, ra * (1.0 - c) / 2.0),
    );
    if boxes_apart(edge, boxed(b)) {
        return false;
    }
    // x and z in b's axes: a sin t + b cos t + c; with u = tan(t / 2), times (1 + u^2):
    // (c - b) u^2 + 2 a u + (b + c).
    let mut f = [0.0; 5];
    for i in 0..2 {
        let (ai, bi, ci) = (seen.k[i], seen.l[i], seen.m[i] + v * seen.q[i]);
        let (uu, w, z) = (ci - bi, 2.0 * ai, bi + ci);
        f[4] += uu * uu;
        f[3] += 2.0 * uu * w;
        f[2] += w * w + 2.0 * uu * z;
        f[1] += 2.0 * w * z;
        f[0] += z * z;
    }
    let rr = rb * rb;
    f[4] -= rr;
    f[2] -= 2.0 * rr;
    f[0] -= rr;
    let end = m::tan(half / 2.0);
    let mut found = false;
    roots(&f, -end, end, &mut |u| {
        if !found {
            let t = 2.0 * m::atan(u);
            let p = seen.at(t);
            found = on_arc(
                b,
                [
                    p[0] + v * seen.q[0],
                    p[1] + v * seen.q[1],
                    p[2] + v * seen.q[2],
                ],
            );
        }
    });
    found
}

/// A polynomial (`c[i]` the coefficient of `u^i`) at `u`.
fn eval(c: &[f64], u: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, &k| acc * u + k)
}

/// Every root of the polynomial `c` (up to the fourth degree) in `(lo, hi)` where it
/// changes sign, each given to `found`: the roots of its derivative split the interval
/// into pieces on which it only rises or only falls, and each such piece holds one
/// root at most.
fn roots(c: &[f64], lo: f64, hi: f64, found: &mut dyn FnMut(f64)) {
    let n = c.len();
    if n < 2 {
        return;
    }
    if n == 2 {
        if c[1] != 0.0 {
            let u = -c[0] / c[1];
            if u > lo && u < hi {
                found(u);
            }
        }
        return;
    }
    let mut d = [0.0; 4];
    for i in 1..n {
        d[i - 1] = c[i] * i as f64;
    }
    let mut cuts = [0.0; 6];
    cuts[0] = lo;
    let mut m = 1;
    roots(&d[..n - 1], lo, hi, &mut |u| {
        if m < cuts.len() - 1 {
            cuts[m] = u;
            m += 1;
        }
    });
    cuts[m] = hi;
    for w in cuts[..=m].windows(2) {
        let (a, b) = (w[0], w[1]);
        let (fa, fb) = (eval(c, a), eval(c, b));
        if (fa < 0.0 && fb > 0.0) || (fa > 0.0 && fb < 0.0) {
            found(monotone_root(c, &d[..n - 1], a, b, fa));
        }
    }
}

/// The root of `c` (derivative `d`) between `lo` and `hi`, where it changes sign
/// (`f_lo` at `lo`): Newton's steps kept within the bracket, else halving it.
fn monotone_root(c: &[f64], d: &[f64], mut lo: f64, mut hi: f64, f_lo: f64) -> f64 {
    let rising = f_lo < 0.0;
    let mut u = (lo + hi) / 2.0;
    for _ in 0..100 {
        let f = eval(c, u);
        if f == 0.0 {
            return u;
        }
        if (f < 0.0) == rising {
            lo = u;
        } else {
            hi = u;
        }
        let slope = eval(d, u);
        let newton = u - f / slope;
        let next = if slope != 0.0 && newton > lo && newton < hi {
            newton
        } else {
            (lo + hi) / 2.0
        };
        if (next - u).abs() < 1e-15 || hi - lo < 1e-15 {
            return next;
        }
        u = next;
    }
    u
}

/// Two curved bodies.
fn arc_arc(a: &Body, b: &Body) -> bool {
    let (
        Shape::Arc {
            axis: pa,
            r: ra,
            a: ha,
        },
        Shape::Arc {
            axis: pb,
            r: rb,
            a: hb,
        },
    ) = (a.shape, b.shape)
    else {
        return false;
    };
    let d = pb - pa;
    let sine = a.y.cross(b.y).length();
    // One surface: as two flat ones in one plane, the angles round the axis and the
    // heights along it overlap.
    if sine < ONE_SURFACE {
        let off = (d - a.y * d.dot(a.y)).length();
        if off + (ra - rb).abs() < f64::from(CUT_SLACK) {
            let mid = m::atan2(-b.z.dot(a.x), b.z.dot(a.z));
            let round = ha.min(mid + hb) - (-ha).max(mid - hb);
            let level = (b.o - pa).dot(a.y);
            let up = a.hh.min(level + b.hh) - (-a.hh).max(level - b.hh);
            return round > 0.0 && up > 0.0;
        }
        if alongside(a, b) {
            return true;
        }
    }
    let (Some(ab), Some(ba)) = (Seen::new(a, b), Seen::new(b, a)) else {
        return false;
    };
    if ab.kappa() < PARALLEL * PARALLEL {
        return parallel(a, b, ra, rb, ha, hb);
    }
    // An edge of one through the other: the side edges, then the curve closed within
    // both (the line of a nearest b's axis), then the top and bottom edges.
    if [-ha, ha].into_iter().any(|t| line_through(a, b, &ab, t))
        || [-hb, hb].into_iter().any(|t| line_through(b, a, &ba, t))
    {
        return true;
    }
    if closed(a, b, &ab, ha) {
        return true;
    }
    [-a.hh, a.hh].into_iter().any(|v| arc_through(a, b, &ab, v))
        || [-b.hh, b.hh].into_iter().any(|v| arc_through(b, a, &ba, v))
}

/// The curve where two cylinders meet, closed within curved `a` (so round a part of it
/// inside `b`'s cylinder): at the deepest point of that part the line of `a` is nearest
/// `b`'s axis, where `L = x q_z - z q_x` (`a`'s line's distance from the axis, times the
/// sine of the angle between the axes) is 0 or least, and both points where that line
/// goes through `b`'s cylinder are on the curve.
fn closed(a: &Body, b: &Body, seen: &Seen, half: f64) -> bool {
    use std::f64::consts::PI;
    let q = seen.q;
    let ls = seen.k[0] * q[1] - seen.k[1] * q[0];
    let lc = seen.l[0] * q[1] - seen.l[1] * q[0];
    let lm = seen.m[0] * q[1] - seen.m[1] * q[0];
    let mut ts = [f64::NAN; 4];
    // L' = 0.
    let top = m::atan2(ls, lc);
    (ts[0], ts[1]) = (top, top + PI);
    // L = 0.
    let rho = m::hypot(ls, lc);
    if rho > 0.0 && lm.abs() <= rho {
        let (psi, s) = (m::atan2(lc, ls), m::asin(-lm / rho));
        (ts[2], ts[3]) = (s - psi, PI - s - psi);
    }
    ts.into_iter()
        .filter(|t| t.is_finite())
        .map(wrap)
        .any(|t| t.abs() < half && line_through(a, b, seen, t))
}

/// Two curved bodies whose axes are within [`ONE_SURFACE`] of parallel, their cylinders
/// nearly tangent: where the two circles of a cut across them come closest (on the line
/// through both axes), they are within [`CUT_SLACK`] of each other, apart or across, and
/// that place is within both arcs and both heights. There the two run alongside, one
/// surface along a strip, as two on one cylinder are. Taken at the middle of the height
/// both share (the axes' tilt moves the circles by less than a tenth of a millimetre
/// along it). Steep contacts are not this, but crossings (see [`parallel`]). Worked out
/// with the two in one order, whichever order they come in.
fn alongside(a: &Body, b: &Body) -> bool {
    let key = |x: &Body| match x.shape {
        Shape::Arc { axis, r, a } => [r, axis.x, axis.y, axis.z, a, x.hh],
        Shape::Flat { .. } => [0.0; 6],
    };
    let (ka, kb) = (key(a), key(b));
    let first = ka
        .iter()
        .zip(&kb)
        .map(|(p, q)| p.total_cmp(q))
        .find(|o| o.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal);
    let (a, b) = if first.is_gt() { (b, a) } else { (a, b) };
    let (
        Shape::Arc {
            axis: pa,
            r: ra,
            a: ha,
        },
        Shape::Arc {
            axis: pb,
            r: rb,
            a: hb,
        },
    ) = (a.shape, b.shape)
    else {
        return false;
    };
    // The height both share, along a's axis.
    let cos = a.y.dot(b.y);
    let (mid, half) = ((pb - pa).dot(a.y), b.hh * cos.abs());
    let (lo, hi) = ((-a.hh).max(mid - half), a.hh.min(mid + half));
    if hi - lo <= 0.0 {
        return false;
    }
    // Both axes where they cross the plane square to a's axis there.
    let at = pa + a.y * ((lo + hi) / 2.0);
    let d = pb + b.y * ((at - pb).dot(a.y) / cos) - at;
    let d = d - a.y * d.dot(a.y);
    let dist = d.length();
    if dist < 1e-12 {
        return false;
    }
    let u = d / dist;
    let slack = f64::from(CUT_SLACK);
    // From each axis, the way to the place they come closest: one circle inside the
    // other (the smaller one's way, away from the larger one's axis, for both), or the
    // two side by side (each towards the other).
    let ways = if (ra.max(rb) - ra.min(rb) - dist).abs() < slack {
        let w = if ra >= rb { u } else { -u };
        (w, w)
    } else if (dist - ra - rb).abs() < slack {
        (u, -u)
    } else {
        return false;
    };
    let within =
        |w: DVec3, x: DVec3, z: DVec3, half: f64| m::atan2(w.dot(x), -w.dot(z)).abs() < half;
    within(ways.0, a.x, a.z, ha) && within(ways.1, b.x, b.z, hb)
}

/// Two curved bodies whose axes are parallel: in a cut across them, two circles, which
/// meet in at most two points; each a line along the axes, within both arcs and sharing
/// some height.
fn parallel(a: &Body, b: &Body, ra: f64, rb: f64, ha: f64, hb: f64) -> bool {
    let (Shape::Arc { axis: pa, .. }, Shape::Arc { axis: pb, .. }) = (a.shape, b.shape) else {
        return false;
    };
    let d = pb - pa;
    let (cx, cz) = (d.dot(a.x), d.dot(a.z));
    let dist = m::hypot(cx, cz);
    if dist < 1e-12 || dist >= ra + rb - TOUCH || dist <= (ra - rb).abs() + TOUCH {
        return false;
    }
    let along = (dist * dist + ra * ra - rb * rb) / (2.0 * dist);
    let off = (ra * ra - along * along).max(0.0).sqrt();
    let (ux, uz) = (cx / dist, cz / dist);
    [1.0, -1.0].into_iter().any(|side| {
        let (px, pz) = (along * ux - side * off * uz, along * uz + side * off * ux);
        if m::atan2(px, -pz).abs() >= ha {
            return false;
        }
        let at = pa + a.x * px + a.z * pz - pb;
        if m::atan2(at.dot(b.x), -at.dot(b.z)).abs() >= hb {
            return false;
        }
        let (level, way) = (at.dot(b.y), a.y.dot(b.y).abs());
        let reach = a.hh * way;
        b.hh.min(level + reach) - (-b.hh).max(level - reach) > 0.0
    })
}

/// Whether `a` and `b`, one of them curved, are hung from one side edge to the same
/// side, the angle between them under 60 degrees: folded one over the other (as
/// `Flat::folded`, but a curved one only by its side edges, the same as its chord's,
/// going into it along the arc).
fn folded(a: &Face, b: &Face) -> bool {
    let (ea, eb) = (edges(a), edges(b));
    ea.iter().flatten().any(|&(from, to, inward)| {
        let length = from.distance(to);
        let Some(way) = (to - from).try_normalize() else {
            return false;
        };
        eb.iter().flatten().any(|&(f, t, other_inward)| {
            let off = |p: Vec3| (p - from).reject_from_normalized(way).length();
            let (s0, s1) = ((f - from).dot(way), (t - from).dot(way));
            let shared = s0.max(s1).min(length) - s0.min(s1).max(0.0);
            off(f) < FOLD_NEAR
                && off(t) < FOLD_NEAR
                && shared > CUT_SLACK
                && inward.dot(other_inward) > FOLD_COS
        })
    })
}

/// A face's straight edges: from, to, and the way into the face from it.
fn edges(f: &Face) -> [Option<(Vec3, Vec3, Vec3)>; 4] {
    let p = &f.at;
    let (x, y) = (p.width / 2.0, f.height / 2.0);
    let c = [(-x, -y), (x, -y), (x, y), (-x, y)]
        .map(|(u, v)| p.position + p.rotation * Vec3::new(u, v, 0.0));
    match f.radius {
        None => [0, 1, 2, 3].map(|i| {
            let (from, to) = (c[i], c[(i + 1) % 4]);
            Some((
                from,
                to,
                (p.position - (from + to) / 2.0).normalize_or_zero(),
            ))
        }),
        Some(r) => {
            let r = r.max(x);
            let a = m::asin((x / r).min(1.0));
            let (s, k) = m::sin_cos(a);
            // Along the arc from a side edge: across and away from the viewer.
            let (right, front) = (p.rotation * Vec3::X, p.rotation * Vec3::Z);
            [
                None,
                Some((c[1], c[2], -right * k - front * s)),
                None,
                Some((c[3], c[0], right * k - front * s)),
            ]
        }
    }
}

#[cfg(test)]
mod tests;
