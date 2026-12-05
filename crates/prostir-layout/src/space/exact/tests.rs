//! The exact test against the brute-force one (`space::reference`) on random pairs,
//! and against what is known on some that stand just so.

use crate::m;
use std::f32::consts::{FRAC_PI_2, PI};

use glam::{Quat, Vec3};

use super::super::{CUT_SLACK, Face, Placement, cut, cuts, facing, reference};
use super::folded;

/// The same random numbers every run.
struct Lcg(u64);

impl Lcg {
    /// 0 to 1.
    fn f(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }

    /// `lo` to `hi`.
    fn within(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.f() * n as f32) as usize).min(n - 1)
    }

    /// A way, any way.
    fn way(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(
                self.within(-1.0, 1.0),
                self.within(-1.0, 1.0),
                self.within(-1.0, 1.0),
            );
            if let Some(v) = v.try_normalize() {
                return v;
            }
        }
    }
}

/// The arrangement's radius the curves are a multiple of (metres).
const R: f32 = 1.1;

/// Height over width: 16:9, 21:9, upright 16:9, 32:9.
const ASPECTS: [f32; 4] = [9.0 / 16.0, 9.0 / 21.0, 16.0 / 9.0, 9.0 / 32.0];

/// A monitor somewhere round the eye (at the origin), flat or curved: 0.6 to 2 m away,
/// 0.3 to 2.6 m wide, turned to the eye and then by up to 0.6 rad; curved on the
/// cylinder of "Gentle" or "Strong", or (three in ten) on one round the eye. Near
/// `near` (up to 0.6 m from it) where given.
fn monitor(rng: &mut Lcg, curved: bool, near: Option<Vec3>) -> Face {
    let width = rng.within(0.3, 2.6);
    let height = width * ASPECTS[rng.below(ASPECTS.len())];
    let position = match near {
        Some(p) => {
            p + Vec3::new(
                rng.within(-0.6, 0.6),
                rng.within(-0.6, 0.6),
                rng.within(-0.6, 0.6),
            )
        }
        None => {
            let (az, el) = (rng.within(-PI, PI), rng.within(-0.5, 0.5));
            Vec3::new(
                m::sin(az) * m::cos(el),
                m::sin(el),
                -m::cos(az) * m::cos(el),
            ) * rng.within(0.6, 2.0)
        }
    };
    if curved && rng.f() < 0.3 {
        // Upright, its axis through the eye.
        let level = Vec3::new(position.x, 0.0, position.z);
        let at = Placement {
            position,
            rotation: facing(level, Vec3::ZERO),
            width,
        };
        return Face::shown(at, height, Some(level.length().max(0.3)));
    }
    let turn = Quat::from_axis_angle(rng.way(), rng.within(0.0, 0.6));
    let at = Placement {
        position,
        rotation: (turn * facing(position, Vec3::ZERO)).normalize(),
        width,
    };
    let curve = [2.0 * R, R][rng.below(2)];
    Face::shown(at, height, curved.then_some(curve))
}

/// How `cut` and the brute-force test differ on random pairs (`curved` of the second
/// too): those not on the edge, and how many pairs cut. Where the two run alongside
/// (see [`closest`]), `cut` says what that says; the brute-force test's lines lying on
/// the other count only there. `cut` is the same both ways round everywhere.
fn differences(cases: usize, seed: u64, curved: bool) -> (Vec<String>, usize) {
    let mut rng = Lcg(seed);
    let (mut out, mut cutting) = (Vec::new(), 0);
    for case in 0..cases {
        let a = monitor(&mut rng, true, None);
        let b = monitor(&mut rng, curved, Some(a.at.position));
        if folded(&a, &b) {
            continue;
        }
        let slack = f64::from(CUT_SLACK);
        let (exact, brute) = (cut(&a, &b), reference::cuts(&a, &b, slack));
        cutting += usize::from(exact);
        if exact != cut(&b, &a) {
            out.push(format!("case {case}: not the same both ways: {a:?} {b:?}"));
        }
        let expected = expected(&a, &b, brute);
        // Not on the edge, and not a piece the lines missed.
        if expected.is_some_and(|e| e != exact)
            && reference::settled(&a, &b, slack, 5e-5)
            && reference::cuts_by_step(&a, &b, slack, reference::STEP / 10.0) != exact
        {
            out.push(format!(
                "case {case}: cut {exact}, brute {brute}: {a:?} {b:?}"
            ));
        }
    }
    (out, cutting)
}

/// Curved and flat, curved and curved: `cut` says what the brute-force test says,
/// wherever that is not on the edge.
#[test]
fn as_the_brute_force_test_says() {
    for curved in [false, true] {
        let (diff, cutting) = differences(1500, 7, curved);
        assert!(
            diff.is_empty(),
            "{} differ:\n{}",
            diff.len(),
            diff.join("\n")
        );
        assert!(cutting > 100, "{cutting} cut");
    }
}

/// The same on 40 000 pairs of each (release: `cargo test --release -p prostir-layout
/// -- --ignored many_pairs`).
#[test]
#[ignore = "long: 80 000 pairs against the brute-force test"]
fn many_pairs_as_the_brute_force_test_says() {
    for curved in [false, true] {
        let (diff, cutting) = differences(40_000, 11, curved);
        println!(
            "curved second {curved}: {} differ, {cutting} cut",
            diff.len()
        );
        assert!(
            diff.is_empty(),
            "{} differ:\n{}",
            diff.len(),
            diff.join("\n")
        );
    }
}

/// A monitor on the cylinder of radius `r` round the eye (at the origin), its middle at
/// azimuth `az` (positive to the right) and height `y`, `width` along the chord.
fn on_circle(r: f32, az: f32, y: f32, width: f32, height: f32) -> Face {
    let half = width / 2.0;
    let d = (r * r - half * half).sqrt();
    let position = Vec3::new(m::sin(az) * d, y, -m::cos(az) * d);
    let at = Placement {
        position,
        rotation: facing(Vec3::new(position.x, 0.0, position.z), Vec3::ZERO),
        width,
    };
    Face::shown(at, height, Some(r))
}

/// The half angle a chord `width` wide spans on a circle of radius `r`.
fn half_angle(r: f32, width: f32) -> f32 {
    m::asin(width / 2.0 / r)
}

/// Neighbours on one cylinder round the eye, from 3 mm over each other to 3 mm apart
/// along the arc: they cut where they overlap by more than the slack at each end.
#[test]
fn neighbours_on_one_cylinder() {
    let mut rng = Lcg(3);
    let mut wrong = Vec::new();
    for case in 0..20_000 {
        let r = rng.within(0.8, 2.2);
        // Within 120 degrees, on the cylinder they are given.
        let most = 1.7 * r;
        let (wa, wb) = (
            rng.within(0.3, 1.5).min(most),
            rng.within(0.3, 1.5).min(most),
        );
        let (ha, hb) = (wa * ASPECTS[rng.below(4)], wb * ASPECTS[rng.below(4)]);
        let gap = rng.within(-0.003, 0.003);
        let (aa, ab) = (half_angle(r, wa), half_angle(r, wb));
        let az = rng.within(-1.0, 1.0);
        let y = rng.within(-0.2, 0.2);
        let a = on_circle(r, az, 0.0, wa, ha);
        let b = on_circle(r, az + aa + ab + gap / r, y, wb, hb);
        // Overlap along the arc and up, less the slack at each end; well clear of the
        // edge.
        let over = -gap - 2.0 * CUT_SLACK;
        let up = (ha / 2.0).min(y + hb / 2.0) - (-ha / 2.0).max(y - hb / 2.0) - 2.0 * CUT_SLACK;
        if over.abs() < 1e-5 || up.abs() < 1e-5 {
            continue;
        }
        let cuts = over > 0.0 && up > 0.0;
        if cut(&a, &b) != cuts || cut(&b, &a) != cuts {
            wrong.push(format!("case {case}: gap {gap}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Face to face with their axes across each other, pressed into each other by up to
/// 2 cm: where they meet, the curve is closed within both, so no edge of either goes
/// through the other; pulled apart, nothing.
#[test]
fn a_curve_closed_within_both() {
    let mut rng = Lcg(5);
    let (mut missed, mut false_cut, mut by_edges) = (0, 0, 0);
    for _ in 0..2000 {
        let r = rng.within(1.0, 2.2);
        let (wa, wb) = (rng.within(1.0, 1.8), rng.within(1.0, 1.8));
        let press = rng.within(-0.02, 0.02);
        // The curves' backs face each other: a looks along +Z, b along -Z and turned a
        // quarter round its normal, so their axes cross.
        let a = Face::shown(
            Placement {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                width: wa,
            },
            wa,
            Some(r),
        );
        let sa = a.sagitta();
        let bf = Face::shown(
            Placement {
                position: Vec3::ZERO,
                rotation: Quat::from_rotation_y(PI) * Quat::from_rotation_z(FRAC_PI_2),
                width: wb,
            },
            wb,
            Some(r),
        );
        let gap = sa + bf.sagitta() - press;
        let b = Face {
            at: Placement {
                position: Vec3::new(0.0, 0.0, -gap),
                ..bf.at
            },
            ..bf
        };
        let exact = cut(&a, &b);
        if press > 1e-4 {
            missed += usize::from(!exact);
            let edges = {
                let x = super::Body::new(&a, f64::from(CUT_SLACK)).expect("a");
                let y = super::Body::new(&b, f64::from(CUT_SLACK)).expect("b");
                let (ab, ba) = (
                    super::Seen::new(&x, &y).expect("ab"),
                    super::Seen::new(&y, &x).expect("ba"),
                );
                let (ha, hb) = (half_of(&x), half_of(&y));
                [-ha, ha]
                    .iter()
                    .any(|&t| super::line_through(&x, &y, &ab, t))
                    || [-hb, hb]
                        .iter()
                        .any(|&t| super::line_through(&y, &x, &ba, t))
                    || [-x.hh, x.hh]
                        .iter()
                        .any(|&v| super::arc_through(&x, &y, &ab, v))
                    || [-y.hh, y.hh]
                        .iter()
                        .any(|&v| super::arc_through(&y, &x, &ba, v))
            };
            by_edges += usize::from(edges);
        } else if press < -1e-4 {
            false_cut += usize::from(exact);
        }
    }
    assert_eq!((missed, false_cut), (0, 0));
    assert_eq!(by_edges, 0, "the curve is closed: no edge goes through");
}

/// Half the angle a curved body spans.
fn half_of(b: &super::Body) -> f64 {
    match b.shape {
        super::Shape::Arc { a, .. } => a,
        super::Shape::Flat { .. } => 0.0,
    }
}

/// Flat ones: `cut` is `cuts`.
#[test]
fn flat_ones_as_before() {
    let mut rng = Lcg(9);
    for _ in 0..20_000 {
        let a = monitor(&mut rng, false, None);
        let b = monitor(&mut rng, false, Some(a.at.position));
        assert_eq!(cut(&a, &b), cuts(&a.at, a.height, &b.at, b.height));
    }
}

/// Some that stand just so.
#[test]
fn ones_that_stand_just_so() {
    let a = on_circle(R, 0.0, 0.0, 1.25, 0.7);
    let s = a.sagitta();
    // As wide as the arc may span, and wider: drawn on a wider cylinder.
    for width in [1.9, 2.5, 4.0] {
        let f = Face::shown(Placement { width, ..a.at }, 0.5, Some(R));
        let arc = 2.0 * m::asin(width / 2.0 / f.radius.unwrap_or(R));
        assert!(arc <= super::super::MOST_ARC + 1e-4, "{width}: {arc}");
    }
    assert!(
        (s - 0.195).abs() < 0.01,
        "the bow of 2560 px on Strong: {s}"
    );
    // A flat one at its back, touching it there, and a hair into it.
    let behind = |by: f32| {
        Face::flat(
            Placement {
                position: a.at.position - a.at.normal() * (s - by),
                ..a.at
            },
            0.7,
        )
    };
    assert!(!cut(&a, &behind(0.0)));
    assert!(!cut(&a, &behind(-0.001)));
    assert!(cut(&a, &behind(0.002)));
    // A window in the pocket between the chord and the arc: in front of the arc.
    let pocket = Face::flat(
        Placement {
            position: a.at.position - a.at.normal() * (s / 2.0),
            width: 0.3,
            ..a.at
        },
        0.2,
    );
    assert!(!cut(&a, &pocket));
    assert!(!cut(&pocket, &a));
    // Larger than the arc at its depth, it goes through it.
    let through = Face {
        at: Placement {
            width: 1.2,
            ..pocket.at
        },
        ..pocket
    };
    assert!(cut(&a, &through));
    // Its own flat chord meets the arc only at its edges, but hangs from them to the
    // same side: folded over it.
    assert!(cut(&a, &Face::flat(a.at, 0.7)));
    assert!(!cut(&a, &pocket));
    // One surface, a neighbour over it by 2 cm, 0.4 mm further out (one) and 0.6 mm
    // (two, apart).
    let aa = half_angle(R, 1.25);
    let out = |by: f32| {
        let n = on_circle(R + by, aa * 2.0 - 0.02 / R, 0.0, 1.25, 0.7);
        Face {
            radius: Some(R + by),
            ..n
        }
    };
    assert!(cut(&a, &out(0.0004)));
    assert!(!cut(&a, &out(0.0006)));
    assert!(!cut(&a, &out(-0.0006)));
    // Glued chords of "Gentle" neighbours: edge to edge, the arcs meet at the edge.
    let gentle = |az: f32| {
        let w = 1.25;
        let d = (R * R - w * w / 4.0).sqrt();
        let position = Vec3::new(m::sin(az) * d, 0.0, -m::cos(az) * d);
        Face::shown(
            Placement {
                position,
                rotation: facing(position, Vec3::ZERO),
                width: w,
            },
            0.7,
            Some(2.0 * R),
        )
    };
    let step = 2.0 * half_angle(R, 1.25);
    assert!(!cut(&gentle(0.0), &gentle(step)));
    assert!(cut(&gentle(0.0), &gentle(step - 0.01)));
    // 5120 px on Strong, its arc 120 degrees at most: a monitor in the row behind it,
    // half way into its bow.
    let wide = Face::shown(
        Placement {
            position: Vec3::new(0.0, 0.0, -1.0),
            rotation: Quat::IDENTITY,
            width: 2.5,
        },
        0.7,
        Some(R),
    );
    let bow = wide.sagitta();
    assert!((bow - 2.5 / 3f32.sqrt() / 2.0).abs() < 1e-3, "{bow}");
    let into = Face::flat(
        Placement {
            position: Vec3::new(0.0, 0.0, -1.0 - bow / 2.0),
            rotation: Quat::IDENTITY,
            width: 2.4,
        },
        0.5,
    );
    assert!(cut(&wide, &into));
    assert!(
        !cuts(&wide.at, 0.7, &into.at, 0.5),
        "its chord alone misses it"
    );
    // A row over it, tilted down to the eye: their axes across each other. Its bottom
    // edge behind the main one's arc, then lifted clear of it.
    let over = |lift: f32| {
        let tilt = Quat::from_rotation_x(0.4);
        Face::shown(
            Placement {
                position: Vec3::new(0.0, 0.35 + lift, -0.95),
                rotation: tilt,
                width: 1.25,
            },
            0.7,
            Some(R),
        )
    };
    let main = Face::shown(
        Placement {
            position: Vec3::new(0.0, 0.0, -1.0),
            rotation: Quat::IDENTITY,
            width: 1.25,
        },
        0.7,
        Some(R),
    );
    assert!(cut(&main, &over(0.0)));
    assert!(!cut(&main, &over(0.5)));
    for lift in [0.0, 0.1, 0.2, 0.3, 0.5] {
        let o = over(lift);
        assert_eq!(
            cut(&main, &o),
            reference::cuts(&main, &o, f64::from(CUT_SLACK)),
            "lift {lift}"
        );
    }
}

/// Pairs just touching: the second moved along the line between their middles to where
/// `cut` says yes on one side and no on the other.
fn near_contact(cases: usize, seed: u64, first: bool, second: bool) -> Vec<(Face, Face)> {
    let mut rng = Lcg(seed);
    let mut out = Vec::new();
    while out.len() < cases {
        let a = monitor(&mut rng, first, None);
        let b = monitor(&mut rng, second, Some(a.at.position));
        let away = (b.at.position - a.at.position).normalize_or(Vec3::X);
        let at = |t: f32| Face {
            at: Placement {
                position: a.at.position + away * t,
                ..b.at
            },
            ..b
        };
        let (mut lo, mut hi) = (0.0, 6.0);
        if !cut(&a, &at(lo)) || cut(&a, &at(hi)) {
            continue;
        }
        for _ in 0..30 {
            let mid = (lo + hi) / 2.0;
            if cut(&a, &at(mid)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        out.push((a, at(hi)));
    }
    out
}

/// How long `cut` takes for a pair (microseconds; the least of 15 runs): flat ones,
/// curved and flat, curved ones, all just touching. Prints, asserts nothing (release:
/// `cargo test --release -p prostir-layout -- --ignored --nocapture time_of_a_cut`).
#[test]
#[ignore = "a measure: run alone, on a machine doing nothing else"]
fn time_of_a_cut() {
    for (name, first, second) in [
        ("flat and flat", false, false),
        ("curved and flat", true, false),
        ("curved and curved", true, true),
    ] {
        let pairs = near_contact(20_000, 21, first, second);
        let mut best = f64::INFINITY;
        for _ in 0..15 {
            let start = std::time::Instant::now();
            let n = pairs
                .iter()
                .filter(|(a, b)| std::hint::black_box(cut(a, b)))
                .count();
            std::hint::black_box(n);
            best = best.min(start.elapsed().as_secs_f64() * 1e6 / pairs.len() as f64);
        }
        println!("{name}: {best:.3} us a pair");
    }
}

/// A curved face `width` by `height` on the cylinder of radius `r` (no wider than its
/// arc allows), the cylinder's axis level with its middle at `axis`, turned by
/// `rotation`.
fn round(axis: Vec3, rotation: Quat, width: f32, height: f32, r: f32) -> Face {
    let c = (r * r - width * width / 4.0).sqrt();
    let at = Placement {
        position: axis - rotation * Vec3::Z * c,
        rotation,
        width,
    };
    Face::shown(at, height, Some(r))
}

/// Where the circles of two curved faces (made [`CUT_SLACK`] smaller) whose axes are
/// within 1e-4 rad of parallel come closest, in the cut across them at the middle of
/// the height both share, found by points round the first one's circle: the nearest and
/// the farthest from the second one's axis. How far apart the circles are there, and
/// whether the place is within both arcs, each `edge` (radians) longer at each end.
/// None for other axes, or no shared height.
fn closest(a: &Face, b: &Face, edge: f64) -> Option<(f64, bool)> {
    use std::f64::consts::PI;
    let slack = f64::from(CUT_SLACK);
    let (x, y) = (super::Body::new(a, slack)?, super::Body::new(b, slack)?);
    let (
        super::Shape::Arc {
            axis: pa,
            r: ra,
            a: ha,
        },
        super::Shape::Arc {
            axis: pb,
            r: rb,
            a: hb,
        },
    ) = (x.shape, y.shape)
    else {
        return None;
    };
    if x.y.cross(y.y).length() >= 1e-4 {
        return None;
    }
    let cos = x.y.dot(y.y);
    let mid = (pb - pa).dot(x.y);
    let (lo, hi) = (
        (-x.hh).max(mid - y.hh * cos.abs()),
        x.hh.min(mid + y.hh * cos.abs()),
    );
    if hi <= lo {
        return None;
    }
    let at = pa + x.y * ((lo + hi) / 2.0);
    let axis_b = pb + y.y * ((at - pb).dot(x.y) / cos);
    let point = |t: f64| at + x.x * (ra * m::sin(t)) - x.z * (ra * m::cos(t));
    let far = |t: f64| point(t).distance(axis_b);
    // The nearest and the farthest: by steps of a thousandth, then narrowed.
    let extreme = |sign: f64| {
        let mut t = (0..6284)
            .map(|i| -PI + f64::from(i) * 0.001)
            .min_by(|&p, &q| (sign * far(p)).total_cmp(&(sign * far(q))))
            .unwrap_or(0.0);
        let mut step = 0.001;
        while step > 1e-12 {
            for next in [t - step, t + step] {
                if sign * far(next) < sign * far(t) {
                    t = next;
                }
            }
            step /= 2.0;
        }
        t
    };
    [extreme(1.0), extreme(-1.0)]
        .into_iter()
        .map(|t| {
            let p = point(t);
            let w = (p - axis_b).normalize();
            let within = t.abs() < ha + edge && m::atan2(w.dot(y.x), -w.dot(y.z)).abs() < hb + edge;
            ((p.distance(axis_b) - rb).abs(), within)
        })
        .min_by(|p, q| p.0.total_cmp(&q.0))
}

/// Whether two curved faces run alongside within `within` of each other (see
/// [`closest`]), each arc `edge` longer at each end.
fn alongside(a: &Face, b: &Face, within: f64, edge: f64) -> bool {
    closest(a, b, edge).is_some_and(|(gap, inside)| gap < within && inside)
}

/// What `cut` should say of `a` and `b`, given what the brute-force test says: where
/// the two run alongside, that (none where that is on the edge, a hundredth of a
/// millimetre or a thousandth of a radian either way); else the brute-force test,
/// except that its lines lying on the other (within 0.05 mm) beyond the end of an arc,
/// the circles coming closest there, are not a cut (none). The brute-force test counts
/// a line lying on the other; `cut` counts only the strip where the two run alongside.
fn expected(a: &Face, b: &Face, brute: bool) -> Option<bool> {
    let slack = f64::from(CUT_SLACK);
    let Some((gap, inside)) = closest(a, b, 0.0) else {
        return Some(brute);
    };
    if gap < slack + 1e-5 {
        let (inner, outer) = (
            alongside(a, b, slack - 1e-5, -0.001),
            alongside(a, b, slack + 1e-5, 0.001),
        );
        if inner != outer {
            return None;
        }
        if inner {
            return Some(true);
        }
        if brute && gap < 0.0001 && !inside {
            return None;
        }
    }
    Some(brute)
}

/// Two curved faces whose cylinders touch along a line within both (one inside the
/// other, as two curves facing the eye): a 2560 px monitor (a millimetre a pixel) on
/// Strong's 1.91 m and a 3840 one drawn on 2.22 m (its arc at 120 degrees), the
/// cylinders `gap` apart where they come closest (across each other where it is less
/// than 0), at `ta` round the wide one's axis and `tb` round the other's; the other's
/// axis turned by `tilt` about the line between the axes.
fn touching(gap: f32, ta: f32, tb: f32, tilt: f32) -> (Face, Face) {
    let (ra, rb) = (2.22, 1.91);
    let turn = facing(Vec3::new(0.3, 0.0, -2.0), Vec3::ZERO);
    let axis = Vec3::new(0.0, 0.0, -0.1);
    let wide = round(axis, turn, 3.84, 2.16, ra);
    let way = turn * Vec3::new(m::sin(ta), 0.0, -m::cos(ta));
    let other = round(
        axis + way * (ra - rb - gap),
        (Quat::from_axis_angle(way, tilt) * turn * Quat::from_rotation_y(tb - ta)).normalize(),
        2.56,
        1.44,
        rb,
    );
    (wide, other)
}

/// Nearly tangent cylinders, the place they come closest within both faces: the two
/// lie within half a millimetre of each other along a strip some 23 cm across, one
/// surface there, a cut, as two on one cylinder (the brute-force test finds them 0.72 m
/// deep, half the smaller one high). Crossing by less than a micrometre or not at all,
/// they used to be let be. The same with the axes off parallel by up to the 1e-4 rad of
/// one surface; past that only a crossing.
#[test]
fn nearly_tangent_cylinders_cut() {
    let slack = f64::from(CUT_SLACK);
    let both = |a: &Face, b: &Face| {
        let c = cut(a, b);
        assert_eq!(c, cut(b, a), "not the same both ways: {a:?} {b:?}");
        c
    };
    for (gap, cuts) in [
        (-0.0004, true),
        (-0.000_000_5, true),
        (0.0, true),
        (0.000_02, true),
        (0.0003, true),
        (0.001, false),
        (0.01, false),
    ] {
        for (ta, tb) in [(0.0, 0.0), (0.4, -0.2), (-0.8, 0.5)] {
            for tilt in [0.0, 1e-7, 1e-6, 2e-6, 1e-5, 5e-5, 9e-5] {
                let (a, b) = touching(gap, ta, tb, tilt);
                assert_eq!(both(&a, &b), cuts, "gap {gap} at {ta}, {tb}, tilt {tilt}");
            }
            let (a, b) = touching(gap, ta, tb, 0.0);
            if gap.abs() < 0.00005 || gap > 0.0005 {
                assert_eq!(
                    reference::cuts(&a, &b, slack),
                    cuts,
                    "brute force: gap {gap} at {ta}, {tb}"
                );
            }
        }
    }
    // Past one surface's tilt: only where they cross.
    for tilt in [2e-4, 1e-3] {
        assert!(!both(
            &touching(0.0003, 0.0, 0.0, tilt).0,
            &touching(0.0003, 0.0, 0.0, tilt).1
        ));
        assert!(both(
            &touching(-0.002, 0.0, 0.0, tilt).0,
            &touching(-0.002, 0.0, 0.0, tilt).1
        ));
    }
    let (a, b) = touching(0.0, 0.0, 0.0, 0.0);
    let deep = reference::depth(&a, &b, slack, reference::STEP);
    assert!((deep - 0.72).abs() < 0.002, "{deep}");
    // Coming closest beyond the end of either arc: nothing.
    for (ta, tb) in [(1.3, 0.0), (0.0, 1.0)] {
        let (a, b) = touching(0.0, ta, tb, 0.0);
        assert!(!both(&a, &b), "{ta}, {tb}");
    }
}

/// A face on the cylinder of radius `r` round an upright axis, `width` by `height`,
/// with one side edge (its right one where `right`) at `at`, going into it the way
/// `into` (level).
fn from_edge(at: Vec3, into: Vec3, right: bool, width: f32, height: f32, r: f32) -> Face {
    let half = m::asin(width / 2.0 / r);
    let e = if right { half } else { -half };
    // Out of it along the arc at that edge, in its own axes: (cos e, sin e) for the
    // right edge, the other way for the left.
    let out = if right { -into } else { into };
    let turn = e - m::atan2(-out.z, -out.x) + PI;
    let rotation = Quat::from_rotation_y(turn);
    let axis = at - rotation * Vec3::new(r * m::sin(e), 0.0, -r * m::cos(e));
    let f = round(axis, rotation, width, height, r);
    let edge = f.at.position + f.at.rotation * Vec3::new(width / 2.0 * e.signum(), 0.0, 0.0);
    assert!(edge.distance(at) < 1e-5 && (f.at.position - at).dot(into) > 0.0);
    f
}

/// Upright curved faces on Strong (parallel axes) meeting at a kink: the side edge of one
/// on the middle of the other (a T, at 60 to 135 degrees), or glued edge to edge at 60
/// to 90 degrees, a little over or apart. `cut` is the same both ways round, and edges
/// that only touch do not cut.
#[test]
fn kinks_the_same_both_ways() {
    let r = 1.91;
    let mut rng = Lcg(23);
    let a = round(Vec3::ZERO, Quat::IDENTITY, 1.2, 0.7, r);
    let ea = m::asin(0.6f32 / r);
    let mut checked = 0;
    for case in 0..2000 {
        let t_junction = rng.f() < 0.5;
        let (t, angle) = if t_junction {
            (rng.within(-0.2, 0.2), rng.within(60.0, 135.0).to_radians())
        } else {
            (ea, rng.within(60.0, 90.0).to_radians())
        };
        let over = rng.within(-0.0006, 0.0006);
        let tangent = Vec3::new(m::cos(t), 0.0, m::sin(t));
        let inward = Vec3::new(-m::sin(t), 0.0, m::cos(t));
        let side = if rng.f() < 0.5 { 1.0 } else { -1.0 };
        // At a T, into the other a little; glued, back along it.
        let (at, into) = if t_junction {
            let into = tangent * m::cos(angle) + inward * side * m::sin(angle);
            (
                Vec3::new(r * m::sin(t), 0.0, -r * m::cos(t)) - into * over,
                into,
            )
        } else {
            let t = t - over / r;
            let into = tangent * m::cos(angle) + inward * side * m::sin(angle);
            (Vec3::new(r * m::sin(t), 0.0, -r * m::cos(t)), into)
        };
        let b = from_edge(at, into, rng.f() < 0.5, 1.2, 0.7, r);
        let (ab, ba) = (cut(&a, &b), cut(&b, &a));
        assert_eq!(ab, ba, "case {case}: not the same both ways: {a:?} {b:?}");
        if over < 0.0 {
            assert!(!ab, "case {case}: only touching: {a:?} {b:?}");
            checked += 1;
        }
    }
    assert!(checked > 500);
}

/// Pairs of curved faces near tangent cylinders: axes parallel (or off by a float's last
/// bits), or off by a few thousandths of a radian, the cylinders from 3 mm apart to 3 mm
/// across each other where they come closest, somewhere along both arcs or past their
/// ends. `cut` is the same both ways round and says what [`expected`] says, wherever that
/// is not on the edge.
#[test]
fn nearly_tangent_cylinders_as_the_brute_force_test_says() {
    let mut rng = Lcg(17);
    let slack = f64::from(CUT_SLACK);
    let (mut wrong, mut cutting, mut alongside_only) = (Vec::new(), 0, 0);
    for case in 0..600 {
        let ra = rng.within(1.0, 3.0);
        let rb = rng.within(0.8, ra - 0.05);
        let wa = rng.within(0.5, 1.0) * ra * 3f32.sqrt();
        let wb = rng.within(0.5, 1.0) * rb * 3f32.sqrt();
        let (ha, hb) = (wa * ASPECTS[rng.below(4)], wb * ASPECTS[rng.below(4)]);
        let turn = facing(
            Vec3::new(rng.within(-1.0, 1.0), rng.within(-0.3, 0.3), -2.0),
            Vec3::ZERO,
        );
        let axis = Vec3::new(rng.within(-0.2, 0.2), rng.within(-0.2, 0.2), -0.1);
        let (ea, eb) = (m::asin(wa / 2.0 / ra), m::asin(wb / 2.0 / rb));
        let (ta, tb) = (rng.within(-1.2, 1.2) * ea, rng.within(-1.2, 1.2) * eb);
        let gap = m::powi(rng.within(-1.0, 1.0), 3) * 0.003;
        let tilt = match rng.below(3) {
            0 => 0.0,
            1 => rng.within(0.0, 1e-7),
            _ => rng.within(0.002, 0.02),
        };
        let way = turn * Vec3::new(m::sin(ta), 0.0, -m::cos(ta));
        let a = round(axis, turn, wa, ha, ra);
        let b = round(
            axis + way * (ra - rb - gap) + turn * Vec3::Y * rng.within(-0.6, 0.6) * hb,
            (turn * Quat::from_rotation_y(tb - ta) * Quat::from_axis_angle(rng.way(), tilt))
                .normalize(),
            wb,
            hb,
            rb,
        );
        let exact = cut(&a, &b);
        if exact != cut(&b, &a) {
            wrong.push(format!("case {case}: not the same both ways: {a:?} {b:?}"));
        }
        cutting += usize::from(exact);
        let brute = reference::cuts(&a, &b, slack);
        alongside_only += usize::from(exact && !brute);
        let expected = expected(&a, &b, brute);
        if expected.is_some_and(|e| e != exact)
            && reference::settled(&a, &b, slack, 5e-5)
            && reference::cuts_by_step(&a, &b, slack, reference::STEP / 10.0) == brute
        {
            wrong.push(format!(
                "case {case}: cut {exact}, brute {brute}, gap {gap}, tilt {tilt}: {a:?} {b:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        cutting > 150 && alongside_only > 20,
        "{cutting} cut, {alongside_only} only alongside"
    );
}

/// 2026-12-04, 200 000 pairs as in [`nearly_tangent_cylinders_as_the_brute_force_test_says`]
/// (axes off by 0.005 to 0.02 rad): on 14, `cut` was not the same both ways round. Two
/// of them: the side edges within a centimetre of one line, the arcs going the same way
/// from it, folded the one way round and not the other (the edge of the one that is
/// measured from is the longer one): either way round a fold.
#[test]
fn a_fold_is_the_same_both_ways() {
    let pairs = [
        (
            Placement {
                position: Vec3::new(-0.180_978_27, -0.183_748_84, -1.148_374_8),
                rotation: Quat::from_xyzw(
                    -0.010_752_466,
                    0.013_824_109,
                    0.000_148_666_06,
                    0.999_846_64,
                ),
                width: 3.253_811,
            },
            5.784_552_6,
            1.935_784_2,
            Placement {
                position: Vec3::new(-1.286_002_6, -0.439_685_55, -1.314_265_7),
                rotation: Quat::from_xyzw(-0.009_153_45, 0.196_019_84, -0.006_501_561, 0.980_535_7),
                width: 1.115_784_5,
            },
            0.478_193_37,
            0.892_343_4,
        ),
        (
            Placement {
                position: Vec3::new(-0.350_970_03, -0.146_593_93, -0.837_925_6),
                rotation: Quat::from_xyzw(
                    -0.011_192_348,
                    0.134_407_67,
                    0.001_518_211_1,
                    0.990_861_8,
                ),
                width: 1.919_557_5,
            },
            0.822_667_5,
            1.227_845,
            Placement {
                position: Vec3::new(-0.745_747_6, -1.455_349_6, -0.911_215_84),
                rotation: Quat::from_xyzw(
                    -0.009_341_515,
                    0.293_522_8,
                    0.000_712_520_1,
                    0.955_906_15,
                ),
                width: 1.249_145_9,
            },
            2.220_703_8,
            1.137_138_4,
        ),
    ];
    for (pa, ha, ra, pb, hb, rb) in pairs {
        let (a, b) = (Face::shown(pa, ha, Some(ra)), Face::shown(pb, hb, Some(rb)));
        assert!(folded(&a, &b) || folded(&b, &a), "folded: {a:?} {b:?}");
        assert!(cut(&a, &b) && cut(&b, &a), "{a:?} {b:?}");
    }
}
