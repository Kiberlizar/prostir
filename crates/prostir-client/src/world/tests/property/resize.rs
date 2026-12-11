//! A monitor resized by hand, judged apart from the code under test (in f64, sharing
//! none of it): how deep two are seen into each other, how far the others jump from one
//! small step to the next, and whether they come back as it gets smaller again.

use glam::DVec3;
use prostir_layout::m;

use super::*;

/// On an edge counts as inside it: of two level side by side the corners of one are on
/// the edges of the other, and none is inside it, however deep they are in each other.
const ON: f64 = 1e-9;

/// A flat face as seen from the eye: the ways to its corners, in order round it, and
/// the planes through the eye and each edge (their normals point into the face), all of
/// length 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Face {
    corners: [DVec3; 4],
    edges: [DVec3; 4],
}

impl Face {
    fn new(eye: Vec3, (p, height): (&Placement, f32)) -> Self {
        let (turn, eye) = (p.rotation.as_dquat().normalize(), eye.as_dvec3());
        let middle = p.position.as_dvec3() - eye;
        let (x, y) = (f64::from(p.width) / 2.0, f64::from(height) / 2.0);
        let corners = [(-x, -y), (x, -y), (x, y), (-x, y)]
            .map(|(u, v)| (middle + turn * DVec3::new(u, v, 0.0)).normalize());
        let edges = [0, 1, 2, 3].map(|i| {
            let n = corners[i].cross(corners[(i + 1) % 4]).normalize();
            n * n.dot(middle).signum()
        });
        Self { corners, edges }
    }

    /// Whether the way `to` goes through it.
    fn has(&self, to: DVec3) -> bool {
        self.edges.iter().all(|n| n.dot(to) >= -ON)
    }

    /// How far past an edge of one the furthest corner of the other is, at the edge
    /// where that is least (thousandths of a radian; 0: that edge is between them). For
    /// one well in front of another: what is seen of both is then as wide as the
    /// smaller one, and gets wider with it, while this need not.
    fn past_an_edge(&self, other: &Self) -> f64 {
        let past = |of: &Self, to: &Self| {
            of.edges
                .iter()
                .map(|n| {
                    to.corners
                        .iter()
                        .map(|c| n.dot(*c))
                        .fold(f64::MIN, f64::max)
                })
                .fold(f64::MAX, f64::min)
        };
        past(self, other).min(past(other, self)).max(0.0) * 1000.0
    }

    /// The way to a point in what is seen of both, if anything is: the middle of its
    /// corners, those of one seen through the other and where their edges are seen to
    /// cross.
    fn and(&self, other: &Self) -> Option<DVec3> {
        let mut sum = DVec3::ZERO;
        for (of, to) in [(self, other), (other, self)] {
            for c in of.corners.iter().filter(|c| to.has(**c)) {
                sum += *c;
            }
        }
        for n in &self.edges {
            for m in &other.edges {
                let at = n.cross(*m).normalize_or_zero();
                for at in [at, -at] {
                    if at != DVec3::ZERO && self.has(at) && other.has(at) {
                        sum += at;
                    }
                }
            }
        }
        (sum != DVec3::ZERO).then(|| sum.normalize())
    }

    /// How deep the two are seen into each other (thousandths of a radian, as
    /// millimetres a metre away; 0: apart): the radius of the largest circle in what is
    /// seen of both, so a corner over a corner counts by its depth, however small its
    /// area. As seen, not on the faces: the same seam takes more millimetres of a larger
    /// one, whose edges are further away and seen more at a slant. Searched for uphill
    /// from a point in it, each way and along the ridge between the two nearest edges,
    /// where no other way goes up.
    fn depth(&self, other: &Self) -> f64 {
        // An edge between them: apart.
        if self.past_an_edge(other) <= 0.0 {
            return 0.0;
        }
        let Some(mut at) = self.and(other) else {
            return 0.0;
        };
        let edges = [self.edges, other.edges];
        let edges = edges.as_flattened();
        let inside = |x: DVec3| edges.iter().map(|n| n.dot(x)).fold(f64::INFINITY, f64::min);
        let (mut best, mut step, mut turn) = (inside(at), 0.2, 0.0f64);
        // To a fiftieth of what is judged (`SEEN_DEEPER`).
        while step > 1e-5 {
            let (u, v) = at.any_orthonormal_pair();
            let (mut first, mut second) = ((f64::MAX, DVec3::X), (f64::MAX, DVec3::X));
            for n in edges {
                let far = n.dot(at);
                if far < first.0 {
                    (first, second) = ((far, *n), first);
                } else if far < second.0 {
                    second = (far, *n);
                }
            }
            let ridge = (first.1 - second.1).cross(at).normalize_or_zero();
            let next = (0..8)
                .map(|i| {
                    let t = turn + f64::from(i) * std::f64::consts::TAU / 8.0;
                    u * m::cos(t) + v * m::sin(t)
                })
                .chain([ridge, -ridge])
                .map(|way| (at + way * step).normalize())
                .map(|x| (inside(x), x))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            turn += 0.1;
            match next {
                // Worth the step: else it would go to and fro along a ridge.
                Some((more, x)) if more > best + step * 0.0001 => (best, at) = (more, x),
                _ => step *= 0.65,
            }
        }
        best.max(0.0) * 1000.0
    }
}

/// [`Face::depth`] of two monitors (place, height) seen from `eye`.
fn seen_depth(eye: Vec3, a: (&Placement, f32), b: (&Placement, f32)) -> f64 {
    Face::new(eye, a).depth(&Face::new(eye, b))
}

/// How deep two may come to be seen into each other more than they were (thousandths of
/// a radian): less than a pixel of the headset (0.7 at 25 pixels a degree).
pub(super) const SEEN_DEEPER: f64 = 0.5;

/// Two displays, how deep they are seen into each other, how far past an edge, and how
/// each was seen.
pub(super) type Deep = ((u32, u32), f64, f64, [Face; 2]);

/// Two no further past an edge than this met at an edge or a corner (thousandths of a
/// radian, three degrees); else one was put in front of the other.
const IN_FRONT: f64 = 50.0;

/// Every display as the eye sees it.
fn faces(desk: &Trial) -> Vec<(u32, Face)> {
    let eye = desk.sim.world.center.0;
    desk.every_display()
        .iter()
        .map(|d| (d.0, Face::new(eye, (&d.1, d.2))))
        .collect()
}

/// Every two displays so.
pub(super) fn depths(desk: &Trial) -> Vec<Deep> {
    let all = faces(desk);
    let mut out = Vec::new();
    for (i, (a, fa)) in all.iter().enumerate() {
        for (b, fb) in &all[i + 1..] {
            let past = fa.past_an_edge(fb);
            // One in front of another goes by how far past an edge it is.
            let deep = if past > IN_FRONT { 0.0 } else { fa.depth(fb) };
            out.push(((*a, *b), deep, past, [*fa, *fb]));
        }
    }
    out
}

/// The two seen deepest into each other past what they were (`before`), and how much;
/// those of which one was in front of the other by how far past an edge.
pub(super) fn deeper(desk: &Trial, before: &[Deep]) -> ((u32, u32), f64) {
    deeper_of(desk, before, |_| true)
}

/// [`deeper`] of the pairs `of` says.
fn deeper_of(desk: &Trial, before: &[Deep], of: impl Fn((u32, u32)) -> bool) -> ((u32, u32), f64) {
    let all = faces(desk);
    let mut most = ((0, 0), 0.0);
    for (i, (a, fa)) in all.iter().enumerate() {
        for (b, fb) in &all[i + 1..] {
            let pair = (*a, *b);
            if !of(pair) {
                continue;
            }
            let was = before.iter().find(|d| d.0 == pair);
            // Seen as they were: no deeper.
            if was.is_some_and(|d| d.3 == [*fa, *fb]) {
                continue;
            }
            let (deep, edge) = was.map_or((0.0, 0.0), |d| (d.1, d.2));
            let past = fa.past_an_edge(fb);
            let more = if edge > IN_FRONT {
                past - edge
            } else if past / 2.0 <= deep + most.1 {
                // A circle no further past that edge than this is no wider than half
                // of it: not the deepest.
                continue;
            } else {
                fa.depth(fb) - deep
            };
            if more > most.1 {
                most = (pair, more);
            }
        }
    }
    most
}

/// How far each display but `but` stands from where it stood in `from`, the furthest.
pub(super) fn furthest(desk: &Trial, from: &[(u32, Placement, f32)], but: u32) -> (u32, f32) {
    desk.every_display()
        .iter()
        .filter(|d| d.0 != but)
        .filter_map(|d| {
            let was = from.iter().find(|f| f.0 == d.0)?;
            Some((d.0, d.1.position.distance(was.1.position)))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0))
}

impl Trial {
    /// Monitor `m`, resized, just let go and stuck by the magnet to `by` alone: notes in
    /// `resized` a display it is now seen deeper into than as it was let go (`before`)
    /// by a corner, a share of neither's face hidden: but `by`, and those glued to `by`
    /// or seen beside it (hung over the seam between them, it may reach over one: the
    /// magnet's own rule, `stick::SEAM_HUNG`).
    pub(super) fn corner_seen_into(&mut self, m: u32, by: u32, before: &[Deep]) {
        let eye = self.sim.world.center.0;
        let all = self.every_display();
        let of = |n: u32| all.iter().find(|d| d.0 == n).map(|d| (&d.1, d.2));
        let corner = |(a, b): (u32, u32)| {
            let other = if a == m { b } else { a };
            // One glued to `by`, or seen beside it within a hundredth of a radian: hung
            // over the seam, `m` may reach over it.
            let seam = of(by).zip(of(other)).is_some_and(|(n, o)| {
                layout::seen_edge_to_edge(n, o, eye) || layout::seen_depth(n, o, eye) > -0.01
            });
            (a == m || b == m)
                && other != by
                && !seam
                && of(a).zip(of(b)).is_some_and(|(a, b)| {
                    hidden_by(eye, a, b) <= 0.001 && hidden_by(eye, b, a) <= 0.001
                })
        };
        let (pair, deep) = deeper_of(self, before, corner);
        if deep > SEEN_DEEPER {
            let said = format!("let go, stuck to {by}: {pair:?} seen {deep:.2} deeper");
            self.resized.push(said);
        }
    }

    /// Every display placed, streaming now or not.
    pub(super) fn every_display(&self) -> Vec<(u32, Placement, f32)> {
        self.list
            .iter()
            .filter_map(|d| {
                let p = *self.sim.world.placement(k(d.id.0))?;
                Some((d.id.0, p, self.height(d.id.0, &p)))
            })
            .collect()
    }

    /// `n` of the PC's own 1920x1080 displays shown side by side.
    pub(super) fn with_pc_displays(mut self, n: u32) -> Self {
        for i in 0..n {
            let rect = [1920 * i as i32, 0, 1920, 1080];
            self.pcs.push((101 + i, (1920, 1080), rect));
            self.list.push(pc_display(101 + i, (1920, 1080), rect));
        }
        self.sim.list(self.list.clone());
        for i in 0..n {
            self.sim.stream(101 + i, (1920, 1080));
        }
        self
    }
}

const FHD: (u32, u32) = (1920, 1080);
const UHD: (u32, u32) = (3840, 2160);
const TALL: (u32, u32) = (1440, 2560);

/// Plain desks as a preset lays them out, around the user, on a wall and lying down, at
/// the standard size and 1:1, over none to three of the PC's own displays: each with
/// each of its monitors (what `each` is given), the magnet off.
fn plain_desks(mut each: impl FnMut(&str, Trial, u32)) -> usize {
    let rows: [&[(u32, u32)]; 5] = [
        &[QHD, QHD],
        &[QHD, QHD, QHD],
        &[QHD, FHD, QHD],
        &[FHD, UHD, QHD],
        &[QHD, TALL, QHD],
    ];
    let mut count = 0;
    for preset in [Preset::Arc, Preset::Wall, Preset::Overhead] {
        for ppd in [None, Some(25.0)] {
            for row in rows {
                for pcs in 0..4 {
                    for id in 1..=row.len() as u32 {
                        let desk = plain_desk(preset, ppd, row, pcs);
                        let case = format!("{preset:?} {ppd:?} {row:?}, {pcs} of the PC's: {id}");
                        each(&case, desk, id);
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

/// One of [`plain_desks`].
fn plain_desk(preset: Preset, ppd: Option<f32>, row: &[(u32, u32)], pcs: u32) -> Trial {
    plain_desk_on(preset, ppd, row, pcs, Curve::Flat)
}

/// [`plain_desk`] curved as `curve` says.
fn plain_desk_on(
    preset: Preset,
    ppd: Option<f32>,
    row: &[(u32, u32)],
    pcs: u32,
    curve: Curve,
) -> Trial {
    let desk = if curve == Curve::Flat {
        Trial::of_on(row, &SIZES, ppd)
    } else {
        Trial::curved(row, &SIZES, ppd, curve)
    };
    let mut desk = desk.with_pc_displays(pcs);
    desk.sim.s.preset = preset;
    desk.sim.s.magnet = false;
    desk.sim.world.preset_chosen(&desk.sim.s, desk.sim.now);
    desk.sim.settled();
    desk
}

/// What went wrong on how many desks, the first few said; none may.
fn none_wrong(what: &str, desks: usize, wrong: &[String]) {
    eprintln!("{what}: {} of {desks}", wrong.len());
    let first: Vec<&str> = wrong.iter().take(6).map(String::as_str).collect();
    assert!(
        wrong.is_empty(),
        "{what}, {} of {desks}:\n{}",
        wrong.len(),
        first.join("\n")
    );
}

/// A controller's stick: held at `thing`, carried to where `turn` (round the eye, up)
/// from where it was taken says, `width` wide.
fn stick(desk: &mut Trial, from: &Placement, id: u32, turn: (f32, f32), width: f32) {
    let eye = desk.sim.head.0;
    let d = from.position - eye;
    let level = Vec3::new(d.x, 0.0, d.z).normalize_or(Vec3::NEG_Z);
    let up = Quat::from_axis_angle(level.cross(Vec3::Y), turn.1);
    let position = eye + Quat::from_rotation_y(-turn.0) * up * d;
    let rotation = if turn == (0.0, 0.0) {
        from.rotation
    } else {
        layout::facing(position, eye)
    };
    let p = Placement {
        position,
        rotation,
        width,
    };
    let sim = &mut desk.sim;
    sim.world.drag(&sim.s, Thing::Display(k(id)), p, eye);
    // A frame of the app (the world settles in each).
    sim.after(11);
}

/// Item 1. Made larger by the stick, the stick let into its dead zone now and then (a
/// frame that changes no width; the hand drifts meanwhile, as a hand does), and made
/// smaller again to its size: the others are back where they were. Also past the least
/// and the most it may be, carried about meanwhile and back, and let go only then.
/// (2026-12-05, review: a pause with the hand drifting by a centimetre at the monitor
/// was taken for a carry, the resize ended, and the others stayed up to 0.26 m away.)
#[test]
fn the_stick_lets_the_others_back_after_a_pause() {
    for (what, most, carried) in [
        ("after a pause", 1.8, false),
        ("after a pause, carried about", 1.6, true),
        ("past the limits", 12.0, false),
    ] {
        let mut wrong = Vec::new();
        let desks = plain_desks(|case, mut desk, id| {
            let before = desk.every_display();
            let thing = Thing::Display(k(id));
            let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
            let steps = 30;
            // Up, down past its size, and back to it.
            let widths = (0..=steps)
                .map(|i| 1.0 + (most - 1.0) * i as f32 / steps as f32)
                .chain(
                    (0..=steps)
                        .rev()
                        .map(|i| 0.1 + (most - 0.1) * i as f32 / steps as f32),
                )
                .chain([0.3, 0.6, 0.8, 1.0]);
            for (i, wide) in widths.enumerate() {
                let t = m::sin(i as f32 * 0.2);
                let turn = if carried {
                    (0.15 * t, 0.06 * t)
                } else {
                    (0.0, 0.0)
                };
                stick(&mut desk, &from, id, turn, from.width * wide);
                if i % 3 == 0 {
                    // Neither way, as the dead zone leaves it, for four frames, the
                    // hand drifting meanwhile by up to a hundredth and a half of a
                    // radian round the eye (no carry: the resize goes on).
                    let width = desk.sim.place(k(id)).width;
                    for j in 1..=4 {
                        let drift = 0.004 * j as f32;
                        let turn = (turn.0 + drift, turn.1 - drift / 2.0);
                        stick(&mut desk, &from, id, turn, width);
                    }
                }
            }
            stick(&mut desk, &from, id, (0.0, 0.0), from.width);
            let off = furthest(&desk, &before, id);
            if off.1 > 0.001 {
                wrong.push(format!("{case}: {} is {:.3} m off", off.0, off.1));
            }
        });
        none_wrong(what, desks, &wrong);
    }
}

/// The owner, 2026-12-04: a monitor resized and then carried on in the same hold (the
/// other hand let go, or the stick left alone) moves as any monitor does. Before, a
/// resize went on until it was let go, and the row made room for it all the way, up to
/// 0.87 m round the user and 1.5 m on a wall; one touch of the stick was enough. The
/// middle one of three made 1.4 times as large, with both hands and by the stick, then
/// carried 0.5 rad to the right, over the third: the others stay where they made room
/// for it, and let go it cuts into nothing.
#[test]
fn carried_on_after_a_resize_it_moves_as_any() {
    for preset in [Preset::Arc, Preset::Wall] {
        for stick_only in [false, true] {
            let mut desk = plain_desk(preset, None, &[QHD, QHD, QHD], 0);
            let before = desk.every_display();
            let thing = Thing::Display(k(2));
            let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
            let eye = desk.sim.head.0;
            if !stick_only {
                desk.sim.world.resize_start(k(2)).expect("resized");
            }
            for i in 1..=10 {
                let width = from.width * (1.0 + 0.04 * i as f32);
                if stick_only {
                    stick(&mut desk, &from, 2, (0.0, 0.0), width);
                } else {
                    let sim = &mut desk.sim;
                    sim.world.resize(&sim.s, width, eye);
                }
            }
            if !stick_only {
                desk.sim.world.resize_end();
            }
            let width = desk.sim.place(k(2)).width;
            assert!(width > from.width * 1.3, "{preset:?} {stick_only}: {width}");
            let made_room = desk.every_display();
            for i in 1..=20 {
                stick(&mut desk, &from, 2, (0.025 * i as f32, 0.0), width);
                // Told from a drift past 0.04 rad for 55 ms running (a frame of 11 ms
                // each, from the second); then the others are back where they made room
                // for it.
                if i >= 8 {
                    let (one, went) = furthest(&desk, &made_room, 2);
                    assert!(
                        went < 1e-4,
                        "{preset:?} stick only {stick_only}: frame {i}: {one} went {went} m"
                    );
                }
            }
            assert_eq!(desk.sim.place(k(2)).width, width);
            // Frames of the app on (the world settles in each): the resize waits, the
            // others' homes where they stood as it began.
            desk.sim.after(200);
            assert!(
                desk.sim.world.in_resize(),
                "{preset:?} {stick_only}: it waits"
            );
            for (id, p, _) in before.iter().filter(|d| d.0 != 2) {
                let home = desk.sim.world.apart.home(k(*id));
                assert_eq!(home, Some(*p), "{preset:?} {stick_only}: home of {id}");
            }
            let sim = &mut desk.sim;
            sim.world.let_go_of(thing, &sim.s, sim.now);
            sim.after(1000);
            assert_eq!(desk.cutting(), [], "{preset:?} stick only {stick_only}");
        }
    }
}

/// 2026-12-04, resizes broken off on random desks: "Reset" of the size (the
/// preview's), "Line up", another layout or cinema let go of what the hands hold, but
/// the hand still carries it on. It went wherever the hand took it, through the others,
/// and let go by a hand that no longer held it, nothing put it apart: 7 of 100 resizes
/// broken off by "Reset" cut into another, two of them still after the let go. Now it
/// stays where that put it. Here "Line up" as one is resized by the stick, then the hand
/// carries it over its neighbour.
#[test]
fn a_monitor_let_go_of_by_line_up_stays_where_that_put_it() {
    for preset in [Preset::Arc, Preset::Wall] {
        let mut desk = plain_desk(preset, None, &[QHD, QHD, QHD], 0);
        let thing = Thing::Display(k(2));
        let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
        for i in 1..=4 {
            stick(
                &mut desk,
                &from,
                2,
                (0.0, 0.0),
                from.width * (1.0 + 0.05 * i as f32),
            );
        }
        let sim = &mut desk.sim;
        sim.world.tidy_up(&sim.s, sim.now);
        let lined = desk.sim.place(k(2));
        for i in 1..=20 {
            stick(&mut desk, &from, 2, (0.03 * i as f32, 0.0), lined.width);
        }
        assert_eq!(desk.sim.place(k(2)), lined, "{preset:?}");
        let sim = &mut desk.sim;
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.after(1000);
        assert_eq!(desk.cutting(), [], "{preset:?}");
    }
}

/// 2026-12-05, review: carried on after a resize, in the same hold, then made as small
/// as it was again: the resize goes on, from where the others stood when it began, and
/// they come home. Three 2560x1440, the middle one made 1.4 times as large by the stick,
/// carried up out of the row (0.25 rad), made smaller again there.
#[test]
fn resized_again_after_a_carry_the_others_come_home() {
    for preset in [Preset::Arc, Preset::Wall] {
        let mut desk = plain_desk(preset, None, &[QHD, QHD, QHD], 0);
        let before = desk.every_display();
        let thing = Thing::Display(k(2));
        let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
        for i in 1..=10 {
            stick(
                &mut desk,
                &from,
                2,
                (0.0, 0.0),
                from.width * (1.0 + 0.04 * i as f32),
            );
        }
        let width = desk.sim.place(k(2)).width;
        let (_, made_room) = furthest(&desk, &before, 2);
        assert!(
            made_room > 0.05,
            "{preset:?}: they made room, {made_room} m"
        );
        for i in 1..=20 {
            stick(&mut desk, &from, 2, (0.0, 0.0125 * i as f32), width);
        }
        for i in 1..=10 {
            let w = width + (from.width - width) * i as f32 / 10.0;
            stick(&mut desk, &from, 2, (0.0, 0.25), w);
        }
        let (one, off) = furthest(&desk, &before, 2);
        assert!(off < 0.001, "{preset:?}: {one} is {off} m off");
    }
}

/// Item 2. Resized with both hands by one percent a step, up to two and a half times as
/// large and back: from one step to the next no other display jumps.
#[test]
fn nothing_jumps_as_one_is_resized_by_small_steps() {
    const JUMP: f32 = 0.15;
    let mut wrong = Vec::new();
    let mut most = 0.0f32;
    let desks = plain_desks(|case, mut desk, id| {
        let thing = Thing::Display(k(id));
        let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
        desk.sim.world.resize_start(k(id)).expect("resized");
        let eye = desk.sim.head.0;
        let mut last = desk.every_display();
        for i in (0..=92).chain((0..92).rev()) {
            let sim = &mut desk.sim;
            sim.world
                .resize(&sim.s, from.width * m::powi(1.01f32, i), eye);
            let jump = furthest(&desk, &last, id);
            most = most.max(jump.1);
            if jump.1 > JUMP {
                wrong.push(format!(
                    "{case}: step {i}: {} jumps {:.3} m",
                    jump.0, jump.1
                ));
                return;
            }
            last = desk.every_display();
        }
    });
    eprintln!("the furthest in a step: {most:.3} m");
    none_wrong("jumps", desks, &wrong);
}

/// Item 7. Resized with both hands by a few percent a step: no two come to be seen
/// deeper into each other, however small the corner they share, nor cut in the room.
#[test]
fn no_corner_is_seen_into_another() {
    let mut wrong = Vec::new();
    let mut most = 0.0f64;
    let desks = plain_desks(|case, mut desk, id| {
        let before = depths(&desk);
        let cut_before = desk.cutting();
        let thing = Thing::Display(k(id));
        let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
        desk.sim.world.resize_start(k(id)).expect("resized");
        let eye = desk.sim.head.0;
        let mut said = false;
        for i in 1..=24 {
            let sim = &mut desk.sim;
            sim.world
                .resize(&sim.s, from.width * m::powi(1.04f32, i), eye);
            let deep = deeper(&desk, &before);
            most = most.max(deep.1);
            if deep.1 > SEEN_DEEPER && !said {
                said = true;
                wrong.push(format!("{case}: step {i}: {:?} by {:.1}", deep.0, deep.1));
            }
        }
        let mut cutting = desk.cutting();
        cutting.retain(|c| !cut_before.contains(c));
        if !cutting.is_empty() {
            wrong.push(format!("{case}: cut {cutting:?}"));
        }
    });
    eprintln!("the deepest: {most:.2} thousandths of a radian");
    none_wrong("corners seen deeper", desks, &wrong);
}

/// Item 3. A neighbour in the other hand, as one is made larger by the stick, stays in
/// that hand, and neither is put into the other, in whichever order the two are let go;
/// nor where that hand moves its own into the other after.
#[test]
fn a_neighbour_in_the_other_hand_is_not_gone_into() {
    let mut wrong = Vec::new();
    let mut desks = 0;
    for preset in [Preset::Arc, Preset::Wall] {
        for (resized_first, moved) in [(true, false), (false, false), (true, true)] {
            for (id, other) in [(1, 2), (2, 1), (2, 3), (3, 2)] {
                desks += 1;
                let case = format!(
                    "{preset:?}: {id}, {other} held, the resized one first {resized_first}, \
                     moved {moved}"
                );
                let mut desk = plain_desk(preset, None, &[QHD, QHD, QHD], 0);
                // By where they stand, not by number.
                let line: Vec<u32> = desk.sim.world.monitors().iter().map(|m| m.0.id.0).collect();
                let (id, other) = (line[id - 1], line[other - 1]);
                let before = depths(&desk);
                let (mine, held) = (Thing::Display(k(id)), Thing::Display(k(other)));
                let from = desk.sim.world.hold_any(mine, &desk.sim.s).expect("taken");
                let at = desk.sim.world.hold_any(held, &desk.sim.s).expect("taken");
                for i in 1..=25 {
                    let wide = from.width * (1.0 + 0.02 * i as f32);
                    stick(&mut desk, &from, id, (0.0, 0.0), wide);
                    stick(&mut desk, &at, other, (0.0, 0.0), at.width);
                    if desk.sim.place(k(other)) != at {
                        wrong.push(format!("{case}: taken out of the hand"));
                    }
                }
                let sim = &mut desk.sim;
                let order = if resized_first {
                    [mine, held]
                } else {
                    [held, mine]
                };
                sim.world.let_go_of(order[0], &sim.s, sim.now);
                if moved {
                    // 10 cm towards the other, edge to edge with it.
                    let mut p = sim.place(k(other));
                    let to = sim.place(k(id)).position - p.position;
                    p.position += to.normalize() * 0.1;
                    sim.world.drag(&sim.s, held, p, sim.head.0);
                }
                sim.world.let_go_of(order[1], &sim.s, sim.now);
                let deep = deeper(&desk, &before);
                if deep.1 > SEEN_DEEPER || !desk.cutting().is_empty() {
                    let cut = desk.cutting();
                    wrong.push(format!(
                        "{case}: {:?} by {:.1}, cut {cut:?}",
                        deep.0, deep.1
                    ));
                }
            }
        }
    }
    none_wrong("gone into the one in the other hand", desks, &wrong);
}

/// Item 4. A neighbour whose stream starts over as one is made larger, its picture back
/// during the resize or after it was let go: neither stands in the other. Back at its
/// size before it is let go, the neighbour is where it was, and what is saved meanwhile
/// is the desk as it was.
#[test]
fn a_neighbour_whose_stream_starts_over_is_not_gone_into() {
    let mut wrong = Vec::new();
    let mut desks = 0;
    for preset in [Preset::Arc, Preset::Wall] {
        for during in [true, false] {
            for back in [true, false] {
                desks += 1;
                let case = format!("{preset:?}, during {during}, smaller again {back}");
                let mut desk = plain_desk(preset, None, &[QHD, QHD, QHD], 0);
                let line: Vec<u32> = desk.sim.world.monitors().iter().map(|m| m.0.id.0).collect();
                let (id, away) = (line[1], line[2]);
                let (before, places) = (depths(&desk), desk.every_display());
                let saved = desk.sim.world.desk().arrangement().placements.clone();
                let thing = Thing::Display(k(id));
                let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
                desk.sim.world.resize_start(k(id)).expect("resized");
                let eye = desk.sim.head.0;
                desk.sim.world.stream_ended(k(away));
                for i in (1..=15).chain(if back { (0..15).rev() } else { (15..15).rev() }) {
                    let sim = &mut desk.sim;
                    let wide = from.width * (1.0 + 0.02 * i as f32);
                    sim.world.resize(&sim.s, wide, eye);
                    if during && i == 8 && !sim.world.streams(k(away)) {
                        sim.stream(away, QHD);
                    }
                    // The PC's list comes again meanwhile, and all it saves.
                    sim.world.save_layout();
                    if desk.sim.world.desk().arrangement().placements != saved {
                        wrong.push(format!("{case}: {i}: saved as it stood for a moment"));
                        break;
                    }
                }
                if back {
                    let off = furthest(&desk, &places, id);
                    if off.1 > 0.001 {
                        wrong.push(format!("{case}: {} is {:.3} m off", off.0, off.1));
                    }
                }
                let sim = &mut desk.sim;
                sim.world.resize_end();
                sim.world.let_go_of(thing, &sim.s, sim.now);
                if !during {
                    sim.stream(away, QHD);
                }
                let deep = deeper(&desk, &before);
                if deep.1 > SEEN_DEEPER || !desk.cutting().is_empty() {
                    let cut = desk.cutting();
                    wrong.push(format!(
                        "{case}: {:?} by {:.1}, cut {cut:?}",
                        deep.0, deep.1
                    ));
                }
            }
        }
    }
    none_wrong("gone into the one that was away", desks, &wrong);
}

/// Desks of eight displays where one resized soon has no room: their size, and the
/// preset; curved as `curve` says.
fn crowded_on(curve: Curve) -> Vec<(String, Trial, u32)> {
    let rows: [&[(u32, u32)]; 4] = [
        &[QHD, UHD, TALL, QHD, FHD],
        &[(5120, 1440), QHD, UHD, (3440, 1440), QHD],
        &[QHD, QHD, QHD, QHD, QHD],
        &[TALL, TALL, UHD, (5120, 1440), TALL],
    ];
    let mut out = Vec::new();
    for preset in [Preset::Arc, Preset::Wall, Preset::Overhead] {
        for ppd in [None, Some(25.0)] {
            for row in rows {
                for id in [1, 3, 5, 102] {
                    let case = format!("{curve:?} {preset:?} {ppd:?} {row:?}: {id}");
                    out.push((case, plain_desk_on(preset, ppd, row, 3, curve), id));
                }
            }
        }
    }
    out
}

/// A measurement, not a check: the longest frame of a resize with both hands on
/// [`crowded_on`] desks, asked for far more than there is room for, the hand that holds it
/// trembling (run it in a release build, with nothing else building); flat, and curved
/// ("Strong").
#[test]
#[ignore = "a measurement: cargo test --release -- --ignored longest_frame --nocapture"]
fn longest_frame_of_a_resize() {
    for curve in [Curve::Flat, Curve::Strong] {
        longest_frame_on(curve);
    }
}

/// [`longest_frame_of_a_resize`] on desks curved as `curve` says.
#[expect(
    clippy::disallowed_methods,
    reason = "what is measured is the real time"
)]
fn longest_frame_on(curve: Curve) {
    let mut frames = Vec::new();
    for (case, mut desk, id) in crowded_on(curve) {
        let thing = Thing::Display(k(id));
        let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
        desk.sim.world.resize_start(k(id)).expect("resized");
        let eye = desk.sim.head.0;
        for i in 0..120 {
            let began = Instant::now();
            let sim = &mut desk.sim;
            let wide = from.width * (1.0 + i as f32 * 0.05);
            sim.world.resize(&sim.s, wide, eye);
            let mut p = sim.world.place(thing).expect("held");
            p.position += Vec3::new(1.0, 0.5, 0.0) * m::sin(i as f32) * 0.001;
            sim.world.drag(&sim.s, thing, p, eye);
            frames.push((began.elapsed(), format!("{case}: frame {i}")));
        }
    }
    frames.sort();
    let over = |ms| {
        frames
            .iter()
            .filter(|f| f.0 > Duration::from_millis(ms))
            .count()
    };
    let mean = frames.iter().map(|f| f.0).sum::<Duration>() / frames.len().max(1) as u32;
    eprintln!(
        "{curve:?}: {} frames, over 1 ms {}, 4 ms {}, 8 ms {}; mean {mean:?}, middle {:?}; \
         longest {:?}",
        frames.len(),
        over(1),
        over(4),
        over(8),
        frames[frames.len() / 2].0,
        frames.last().expect("frames")
    );
}

/// The measure itself: apart and edge to edge, nothing; side by side over each other by
/// a strip, half its width; a corner over a corner, the circle in that square; one in
/// the middle of another, half the smaller one's height; whatever the order.
#[test]
fn the_depth_seen_is_measured_right() {
    let flat = |x: f32, y: f32, z: f32, width: f32| Placement {
        position: Vec3::new(x, y, -z),
        rotation: Quat::IDENTITY,
        width,
    };
    let a = flat(0.0, 0.0, 1.0, 0.2);
    for (b, width, what) in [
        (flat(0.3, 0.0, 1.0, 0.2), 0.0, "apart"),
        (flat(0.201, 0.0, 1.0, 0.2), 0.0, "edge to edge"),
        (flat(0.19, 0.0, 1.0, 0.2), 10.0, "a strip"),
        (flat(0.18, 0.08, 1.0, 0.2), 20.0, "a corner"),
        (flat(0.0, 0.0, 0.5, 0.02), 20.0, "a small one in front"),
    ] {
        let height = |p: &Placement| p.width / 2.0;
        let (pa, pb) = ((&a, height(&a)), (&b, height(&b)));
        let got = seen_depth(Vec3::ZERO, pa, pb);
        assert!(
            (got - seen_depth(Vec3::ZERO, pb, pa)).abs() < 0.02,
            "{what}"
        );
        assert!(
            (got - width / 2.0).abs() < 0.2,
            "{what}: {got}, not {}",
            width / 2.0
        );
    }
}

/// Item 5. On desks of eight displays, asked for far more than there is room for, no
/// frame of a resize looks at more pairs of monitors than four steps may, the hand that
/// holds it trembling; and once it is as large as there is room for, held still, the
/// size asked for again takes none at all.
#[test]
fn a_resize_with_no_room_takes_little_work() {
    a_resize_with_no_room_on(Curve::Flat);
}

/// [`a_resize_with_no_room_takes_little_work`] on curved desks ("Strong"): a curved pair
/// is one piece of work, as a flat one.
#[test]
fn a_curved_resize_with_no_room_takes_little_work() {
    a_resize_with_no_room_on(Curve::Strong);
}

/// [`a_resize_with_no_room_takes_little_work`] on desks curved as `curve` says.
fn a_resize_with_no_room_on(curve: Curve) {
    let (mut most, mut stopped) = (0, 0);
    let desks = crowded_on(curve);
    let count = desks.len();
    for (case, mut desk, id) in desks {
        desk.sim.world.set_bounds(wide_bounds());
        let thing = Thing::Display(k(id));
        let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
        desk.sim.world.resize_start(k(id)).expect("resized");
        let eye = desk.sim.head.0;
        for i in 0..60 {
            let sim = &mut desk.sim;
            let before = sim.world.apart.work();
            let wide = from.width * (1.0 + i as f32 * 0.1);
            sim.world.resize(&sim.s, wide, eye);
            let mut p = sim.world.place(thing).expect("held");
            p.position += Vec3::new(1.0, 0.5, 0.0) * m::sin(i as f32) * 0.001;
            sim.world.drag(&sim.s, thing, p, eye);
            let work = sim.world.apart.work() - before;
            assert!(work <= 4 * STEP_WORK, "{case}: frame {i}: {work}");
            most = most.max(work);
        }
        // Held still now: after as many frames as it takes to halve the way to the size
        // there is no room for, nothing more is tried.
        let sim = &mut desk.sim;
        for _ in 0..20 {
            sim.world.resize(&sim.s, from.width * 7.0, eye);
        }
        let (before, width) = (sim.world.apart.work(), sim.place(k(id)).width);
        for _ in 0..20 {
            sim.world.resize(&sim.s, from.width * 7.0, eye);
        }
        assert_eq!(sim.world.apart.work(), before, "{case}: still");
        assert_eq!(sim.place(k(id)).width, width, "{case}: still");
        stopped += usize::from(sim.world.full.is_some());
    }
    eprintln!("{curve:?}: the most in a frame: {most} pairs; no more room on {stopped} of {count}");
    // Most come to as wide as one may look first.
    assert!(stopped >= 10, "no more room on {stopped} of {count} only");
}

/// The solver's own measure of how wide what is seen of two monitors is and the one
/// here, which shares none of it, agree on random pairs near each other: large and
/// small, near the eye and far, turned any way that faces it.
#[test]
fn both_measures_of_what_is_seen_of_two_agree() {
    let mut rng = Lcg(77);
    let (mut over, mut worst) = (0, (0.0f64, String::new()));
    for _ in 0..1000 {
        let mut one = |near: Option<Vec3>| {
            let at = near.unwrap_or(Vec3::ZERO)
                + Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5)
                    * if near.is_some() { 1.2 } else { 3.0 };
            let at = if at.length() < 0.5 { Vec3::NEG_Z } else { at };
            let tilt = Quat::from_rotation_y((rng.f() - 0.5) * 0.8)
                * Quat::from_rotation_x((rng.f() - 0.5) * 0.8);
            let p = Placement {
                position: at,
                rotation: (layout::facing(at, Vec3::ZERO) * tilt).normalize(),
                width: 0.2 + rng.f() * 1.8,
            };
            (p, p.width * (0.5 + rng.f()))
        };
        let a = one(None);
        let b = one(Some(a.0.position));
        let (pa, pb) = ((&a.0, a.1), (&b.0, b.1));
        let here = seen_depth(Vec3::ZERO, pa, pb);
        let there = layout::seen_shared(pa, pb, Vec3::ZERO).max(0.0) * 1000.0;
        over += usize::from(here > 0.0);
        // Within a tenth of the slack, or a hundredth of a large one.
        let off = (here - there).abs() - here * 0.01;
        if off > worst.0 {
            worst = (
                off,
                format!("{here:.3} here, {there:.3} there: {a:?} {b:?}"),
            );
        }
    }
    assert!(over > 250, "seen over each other: {over}");
    assert!(worst.0 < SEEN_DEEPER / 10.0, "{}: {}", worst.0, worst.1);
}

/// Item 4. One of the PC's own displays hidden as the monitor over it is made larger,
/// down over where it stands (in no one's way: it does not show), and shown again after:
/// the two are put apart, the display out of the way. Not resized, or smaller again
/// before it is let go, the display comes back just where it was.
#[test]
fn a_display_hidden_meanwhile_comes_back_out_of_the_way() {
    let mut wrong = Vec::new();
    let mut desks = 0;
    for preset in [Preset::Arc, Preset::Wall, Preset::Overhead] {
        for wide in [1.0, 1.7] {
            for back in [true, false] {
                desks += 1;
                let case = format!("{preset:?}, {wide} times, smaller again {back}");
                let mut desk = plain_desk(preset, None, &[QHD, QHD, QHD], 1);
                let over = *desk
                    .every_display()
                    .iter()
                    .filter(|d| d.0 < 100)
                    .min_by(|a, b| {
                        let at = desk.sim.place(k(101)).position;
                        let far = |d: &(u32, Placement, f32)| d.1.position.distance(at);
                        far(a).total_cmp(&far(b))
                    })
                    .expect("monitors");
                let (before, id) = (depths(&desk), over.0);
                let stood = desk.sim.place(k(101));
                // Hidden: not shown in the list, its stream gone, its place kept.
                let shown = desk.list.clone();
                for d in &mut desk.list {
                    if let DisplayKind::Physical { shown, .. } = &mut d.kind {
                        *shown = false;
                    }
                }
                desk.sim.list(desk.list.clone());
                desk.sim.world.stream_ended(k(101));
                let thing = Thing::Display(k(id));
                let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
                let eye = desk.sim.head.0;
                desk.sim.world.resize_start(k(id)).expect("resized");
                let up = (1..=20).map(|i| 1.0 + (wide - 1.0) * i as f32 / 20.0);
                let down = up.clone().rev().chain([1.0]).filter(|_| back);
                for w in up.chain(down) {
                    let sim = &mut desk.sim;
                    sim.world.resize(&sim.s, from.width * w, eye);
                }
                let sim = &mut desk.sim;
                sim.world.resize_end();
                sim.world.let_go_of(thing, &sim.s, sim.now);
                assert_eq!(sim.place(k(101)), stood, "{case}: hidden, it stays");
                desk.list = shown;
                desk.sim.list(desk.list.clone());
                desk.sim.stream(101, (1920, 1080));
                desk.sim.settled();
                let deep = deeper(&desk, &before);
                if deep.1 > SEEN_DEEPER || !desk.cutting().is_empty() {
                    let cut = desk.cutting();
                    wrong.push(format!(
                        "{case}: {:?} by {:.1}, cut {cut:?}",
                        deep.0, deep.1
                    ));
                }
                if (back || wide == 1.0) && desk.sim.place(k(101)) != stood {
                    wrong.push(format!("{case}: it moved, with nothing in its way"));
                }
            }
        }
    }
    none_wrong("gone into the one that was hidden", desks, &wrong);
}

/// One random resize of [`come_home`]: what is resized, how and how far, on what.
#[derive(Debug, Clone)]
struct Trip {
    preset: Preset,
    ppd: Option<f32>,
    row: Vec<(u32, u32)>,
    pcs: u32,
    /// The display resized: its place among them (the monitors, then the PC's own).
    which: usize,
    stick: bool,
    most: f32,
    /// Frames each way, and how far round the eye and up it is carried meanwhile.
    steps: usize,
    turn: (f32, f32),
    /// Laid out as monitors arrive and the PC's own displays shown later, of random
    /// sizes, by this seed (none: as a preset lays out [`plain_desk`]).
    arrived: Option<u64>,
}

/// The desk of `trip`.
fn trip_desk(trip: &Trip) -> Trial {
    let Some(seed) = trip.arrived else {
        return plain_desk(trip.preset, trip.ppd, &trip.row, trip.pcs);
    };
    let mut desk = Trial::of_on(&trip.row, &WIDE, trip.ppd);
    if trip.pcs > 0 {
        desk.show_pc_displays(&mut Lcg(seed));
        desk.sim.after(1000);
    }
    if trip.preset != Preset::Arc {
        desk.preset(trip.preset);
    }
    desk.sim.s.magnet = false;
    desk.sim.settled();
    desk
}

/// How the others went in a [`Trip`]: the one furthest from where it stood once the
/// resized one is as large as it was again, and how far (infinite: that one is not as
/// large); the one that went furthest from one frame to the next, and how far.
struct Went {
    off: (u32, f32),
    jump: (u32, f32),
    /// Two that cut into each other at the end that did not as it was taken.
    cut: Vec<(u32, u32)>,
}

/// Display `id`, just taken at `from`, as the hand first moves it (see `layout::grab`):
/// facing the eye, upright, as any move (the others make no room for it). One that hangs
/// tilted (lying down, or one of the PC's own) turns so before it is resized; where it
/// stands then.
fn face_the_eye(desk: &mut Trial, id: u32, from: &Placement) -> Placement {
    let eye = desk.sim.head.0;
    let p = Placement {
        rotation: layout::facing(from.position, eye),
        ..*from
    };
    let sim = &mut desk.sim;
    sim.world.drag(&sim.s, Thing::Display(k(id)), p, eye);
    sim.place(k(id))
}

/// The displays but the one resized `trip` says: whether they are back where they stood
/// once it is as large as it was again, and how far one jumps in a frame meanwhile.
fn come_home(trip: &Trip) -> Option<Went> {
    come_home_from(trip, true)
}

/// [`come_home`], the monitor turned upright first as the hand does (`upright`), or in
/// the first frame of the resize (a controller's stick pushed as it is taken).
fn come_home_from(trip: &Trip, upright: bool) -> Option<Went> {
    let mut desk = trip_desk(trip);
    let all = desk.every_display();
    let id = all[trip.which % all.len()].0;
    let thing = Thing::Display(k(id));
    let cut_before = desk.cutting();
    let from = desk.sim.world.hold_any(thing, &desk.sim.s)?;
    let from = if upright {
        face_the_eye(&mut desk, id, &from)
    } else {
        from
    };
    let eye = desk.sim.head.0;
    let steps = trip.steps;
    let up = (0..=steps).map(|i| i as f32 / steps as f32);
    // Held there a moment at the end (a fifth of a second).
    // (At the top no frame with the same size: carried on with no other size, it would
    // move as any monitor.)
    let along: Vec<f32> = up
        .clone()
        .chain(up.rev().skip(1))
        .chain([0.0; 20])
        .collect();
    let wide = |t: f32| from.width * (1.0 + (trip.most - 1.0) * t);
    let turn = |t: f32| (trip.turn.0 * t, trip.turn.1 * t);
    if !trip.stick {
        desk.sim.world.resize_start(k(id))?;
    }
    // As the first frame leaves them: on a wall one of the PC's own displays, which
    // hangs tilted, is turned square to it as it is held, and pushes its neighbour.
    let (mut before, mut last, mut jump) = (Vec::new(), desk.every_display(), (0, 0.0));
    for (i, t) in along.into_iter().enumerate() {
        if trip.stick {
            stick(&mut desk, &from, id, turn(t), wide(t));
            if i % 3 == 0 {
                let width = desk.sim.place(k(id)).width;
                stick(&mut desk, &from, id, turn(t), width);
            }
        } else {
            let sim = &mut desk.sim;
            sim.world.resize(&sim.s, wide(t), eye);
            let width = sim.place(k(id)).width;
            stick(&mut desk, &from, id, turn(t), width);
        }
        if i == 0 {
            before = desk.every_display();
        } else {
            let went = furthest(&desk, &last, id);
            if went.1 > jump.1 {
                jump = went;
            }
        }
        last = desk.every_display();
    }
    let now = desk.sim.place(k(id));
    let off = if (now.width - from.width).abs() > 1e-4 {
        (id, f32::INFINITY)
    } else {
        furthest(&desk, &before, id)
    };
    let mut cut = desk.cutting();
    cut.retain(|c| !cut_before.contains(c));
    Some(Went { off, jump, cut })
}

/// Random desks of two to six monitors over none to three of the PC's own displays,
/// around the user, on a wall and lying down, each with one display made up to three
/// times as large, with both hands or the stick, and as large as it was again: [`Trip`].
fn trips(cases: usize) -> Vec<Trip> {
    let sizes = [QHD, FHD, UHD, TALL, (3440, 1440), (5120, 1440)];
    let mut rng = Lcg(0x0005_eed5);
    (0..cases)
        .map(|_| {
            let n = 2 + rng.below(5);
            Trip {
                preset: [Preset::Arc, Preset::Wall, Preset::Overhead][rng.below(3)],
                ppd: [None, Some(25.0)][rng.below(2)],
                row: (0..n).map(|_| sizes[rng.below(sizes.len())]).collect(),
                pcs: rng.below(4) as u32,
                which: rng.below(9),
                stick: rng.f() < 0.5,
                most: 1.2 + 2.0 * rng.f(),
                steps: [3, 8, 30][rng.below(3)],
                turn: if rng.f() < 0.5 {
                    (0.0, 0.0)
                } else {
                    ((rng.f() - 0.5) * 0.4, (rng.f() - 0.5) * 0.2)
                },
                arrived: (rng.f() < 0.5).then(|| u64::from(rng.0 as u32)),
            }
        })
        .collect()
}

/// A measurement: on how many of [`trips`] (`PROSTIR_TRIPS` of them, 3840 if not said)
/// one display does not come back home (run it in a release build).
#[test]
#[ignore = "a measurement: cargo test --release -- --ignored come_home_on_random --nocapture"]
fn come_home_on_random_desks() {
    let cases = std::env::var("PROSTIR_TRIPS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(3840);
    let (mut wrong, mut jumps) = (Vec::new(), 0);
    for (case, trip) in trips(cases).iter().enumerate() {
        let Some(went) = come_home(trip) else {
            continue;
        };
        let (one, off) = went.off;
        if off > 0.001 {
            wrong.push(format!("{case} {trip:?}: {one} is {off:.3} m off"));
        }
        // By small steps (a thirtieth of the way a frame), one that goes further jumps.
        if trip.steps == 30 && went.jump.1 > 0.15 {
            jumps += 1;
            eprintln!("{case}: {} jumps {:.3} m", went.jump.0, went.jump.1);
        }
    }
    eprintln!("jumps over 0.15 m by small steps: {jumps}");
    for w in &wrong {
        eprintln!("{w}");
    }
    eprintln!("not home: {} of {cases}", wrong.len());
}

/// 2026-12-05, review: lying down, a 5120x1440 that hangs tilted taken with the stick
/// already pushed: the first frame turns it upright (as a hand does as it first moves
/// it) and makes it larger at once, which makes the others go a row away in that frame
/// (1.49 m). Made larger and smaller again, turned back as it was taken: nothing cuts,
/// and all are home. With both hands too.
#[test]
fn taken_tilted_with_the_stick_pushed_all_come_home() {
    for stick in [true, false] {
        let trip = Trip {
            preset: Preset::Overhead,
            ppd: None,
            row: vec![UHD, QHD, (5120, 1440), (3440, 1440), (3440, 1440), QHD],
            pcs: 2,
            which: 2,
            stick,
            most: 2.178_860_4,
            steps: 30,
            turn: (-0.088_164_69, -0.075_518_23),
            arrived: None,
        };
        let went = come_home_from(&trip, false).expect("resized");
        let (one, off) = went.off;
        assert!(off < 0.001, "stick {stick}: {one} is {off} m off");
        assert_eq!(went.cut, [], "stick {stick}");
    }
}

/// 2026-12-05: lying down, a 5120x1440 as wide as it may be, the stick asking for more
/// as the hand carries it 0.18 rad away and back in three frames each way: the others
/// make room, and back where it was taken the stick asks for its own size, so the hand
/// is a carry from where it last asked for another one. Told five frames later, the
/// others went back where they were for it there, 0.1 m from home though it had come
/// back. They stay as near home as they are.
#[test]
fn carried_back_where_it_was_taken_the_others_stay_home() {
    let trip = Trip {
        preset: Preset::Overhead,
        ppd: None,
        row: vec![(3440, 1440), UHD, TALL, (5120, 1440), FHD],
        pcs: 1,
        which: 3,
        stick: true,
        most: 1.411_081_7,
        steps: 3,
        turn: (0.150_601_01, 0.093_592_92),
        arrived: Some(965_062_165),
    };
    let went = come_home(&trip).expect("resized");
    let (one, off) = went.off;
    assert!(off < 0.001, "{one} is {off} m off");
}

/// 2026-12-05, re-review: on a wall the magnet kept a monitor off the PC's displays
/// (which hang tilted under it) only as seen, and no spot by them was: a lone monitor
/// let go next to two or three of them often did not stick, and let go a little into
/// them it stayed so (up to 55 mrad seen into one). Now a spot is moved a little further
/// from the neighbour until it is clear as seen (the neighbour too), and the next
/// neighbours are tried. One monitor over one to three of them, let go beside the group,
/// under it and over itself, a centimetre to ten off: it sticks every time, seen into
/// none, and stays on the wall (stuck to one of them it took that one's depth, up to
/// 15 cm off the wall towards the user).
#[test]
fn by_the_pcs_displays_on_a_wall_the_magnet_sticks_clear_of_them() {
    let (mut runs, mut stuck, mut deepest, mut bad) = (0, 0, 0.0f64, 0);
    let mut off_wall = 0;
    for pcs in [1u32, 2, 3] {
        for (place, dy) in [
            (0, 0.0f32),
            (0, -0.03),
            (0, 0.03),
            (1, 0.0),
            (1, -0.03),
            (1, 0.03),
            (2, 0.0),
            (2, -0.03),
            (2, 0.03),
            (3, 0.0),
        ] {
            for gap in [0.01f32, 0.03, 0.06, 0.1] {
                let mut desk = plain_desk(Preset::Wall, None, &[QHD], pcs);
                desk.sim.s.magnet = true;
                desk.sim.s.drag = Drag::One;
                let eye = desk.sim.head.0;
                let first = desk.sim.place(k(101));
                let last = desk.sim.place(k(100 + pcs));
                let m = desk.sim.place(k(1));
                let mh = m.width * 1440.0 / 2560.0;
                let ph = first.width * 1080.0 / 1920.0;
                let y = first.position.y;
                let position = match place {
                    0 => Vec3::new(
                        first.position.x - first.width / 2.0 - m.width / 2.0 - gap,
                        y + dy,
                        m.position.z,
                    ),
                    1 => Vec3::new(
                        last.position.x + last.width / 2.0 + m.width / 2.0 + gap,
                        y + dy,
                        m.position.z,
                    ),
                    2 => Vec3::new(dy * 3.0, y - ph / 2.0 - mh / 2.0 - gap, m.position.z),
                    _ => Vec3::new(0.0, m.position.y + gap, m.position.z),
                };
                let to = Placement { position, ..m };
                let thing = Thing::Display(k(1));
                desk.sim.world.hold_any(thing, &desk.sim.s).unwrap();
                let sim = &mut desk.sim;
                sim.world.drag(&sim.s, thing, to, eye);
                let s1 = sim.world.let_go_of(thing, &sim.s, sim.now);
                runs += 1;
                stuck += usize::from(s1);
                let now = desk.sim.place(k(1));
                let off = (now.position - m.position).dot(m.rotation * Vec3::Z);
                if off.abs() > 0.001 {
                    off_wall += 1;
                    eprintln!("pcs {pcs} place {place} dy {dy} gap {gap}: {off:.3} m off the wall");
                }
                let mut worst = 0.0f64;
                for p in 101..101 + pcs {
                    let q = desk.sim.place(k(p));
                    let d = layout::seen_depth((&now, mh), (&q, q.width * 1080.0 / 1920.0), eye);
                    worst = worst.max(d);
                }
                deepest = deepest.max(worst);
                if worst > 0.0005 || !s1 {
                    bad += usize::from(worst > 0.0005);
                    eprintln!(
                        "pcs {pcs} place {place} dy {dy} gap {gap}: stuck {s1}, seen {:.1} mrad",
                        worst * 1000.0
                    );
                }
            }
        }
    }
    eprintln!(
        "runs {runs}, stuck {stuck}, seen into a PC display {bad}, deepest {:.1} mrad, off \
         the wall {off_wall}",
        deepest * 1000.0
    );
    assert_eq!((stuck, bad, off_wall), (runs, 0, 0));
}

/// 2026-12-02, review: made three times as large with both hands and smaller again, on
/// a desk with the PC's own displays shown after the monitors came: one step on the way
/// down found no way (one of the PC's displays pushed both ways), the size it had no
/// room at was kept, and nothing smaller was tried while the hands held it there. It
/// stayed 1.91 m wide, not 1 m, the others up to 0.7 m from home. By the stick too.
#[test]
fn made_smaller_it_gets_smaller_and_the_others_come_home() {
    for stick in [false, true] {
        let trip = Trip {
            preset: Preset::Arc,
            ppd: Some(25.0),
            row: vec![(3440, 1440), (1440, 2560), (3440, 1440)],
            pcs: 3,
            which: 3,
            stick,
            most: 3.052_015,
            steps: 30,
            turn: (0.0, 0.0),
            arrived: Some(1_187_314_600),
        };
        let (one, off) = come_home(&trip).expect("resized").off;
        assert!(off < 0.001, "stick {stick}: {one} is {off} m off");
    }
}

/// 2026-12-02, review of the above: made 1.6 times as large with both hands and smaller
/// again. On the way down the steps from the homes find no way, and the others wait
/// where they stand (before the fix above the monitor stayed large and they never came
/// back). Back at its size, all are home. One of the PC's displays (102) comes back by
/// 0.44 m in a frame: on its way back it would be seen deeper into 103 than at first,
/// and 103 cannot come down first for being seen deeper into 102, so no way back by
/// steps keeps the rule. No larger than that.
#[test]
fn back_from_where_they_stood_all_come_home() {
    let trip = Trip {
        preset: Preset::Arc,
        ppd: Some(25.0),
        row: vec![(3840, 2160), (1440, 2560)],
        pcs: 3,
        which: 7,
        stick: false,
        most: 1.624_603_4,
        steps: 30,
        turn: (0.0, 0.0),
        arrived: Some(1_448_452_424),
    };
    let went = come_home(&trip).expect("resized");
    let ((one, off), (jumped, jump)) = (went.off, went.jump);
    eprintln!("furthest in a frame: {jumped} by {jump:.3} m");
    assert!(off < 0.001, "{one} is {off} m off");
    assert!(jump < 0.45, "{jumped} jumps {jump} m");
}

/// 2026-12-02, second review of the resize: around the user, six monitors over three of
/// the PC's own displays, one made 2.86 times as large and smaller again. Before the
/// fix above (on dev at a61e411) a step down found no way, the size it had no room at
/// was kept, and these four stayed larger than they were, the others away from home.
/// With both hands, and by the stick too: each is as large as it was, all are home.
#[test]
fn six_round_the_user_over_three_of_the_pcs_all_come_home() {
    const WIDE_ONE: (u32, u32) = (3440, 1440);
    const LONG: (u32, u32) = (5120, 1440);
    let desks = [
        (
            vec![WIDE_ONE, TALL, WIDE_ONE, LONG, UHD, FHD],
            5,
            8,
            439_338_951,
        ),
        (
            vec![LONG, WIDE_ONE, TALL, WIDE_ONE, QHD, TALL],
            2,
            30,
            207_442_055,
        ),
        (
            vec![WIDE_ONE, TALL, QHD, WIDE_ONE, WIDE_ONE, LONG],
            2,
            8,
            3_874_304_967,
        ),
        (vec![QHD, UHD, FHD, QHD, LONG, LONG], 2, 3, 1_513_682_119),
    ];
    for (row, which, steps, seed) in desks {
        for stick in [false, true] {
            let trip = Trip {
                preset: Preset::Arc,
                ppd: Some(25.0),
                row: row.clone(),
                pcs: 3,
                which,
                stick,
                most: 2.86,
                steps,
                turn: (0.0, 0.0),
                arrived: Some(seed),
            };
            let (one, off) = come_home(&trip).expect("resized").off;
            assert!(off < 0.001, "{row:?} stick {stick}: {one} is {off} m off");
        }
    }
}

/// 2026-12-04, review of the resize: let go with the magnet on, a resized monitor was
/// stuck where a corner of it is seen into another than the one it is stuck to by up to
/// 3.7 thousandths of a radian (19 of 6400 random resizes, 10 of them so): the magnet
/// took only the share of a face seen over another (0.1 %), and a corner over a corner
/// is a small share however deep. On 200 desks of each, the standard size and 1:1:
/// stuck alone, none is seen into another that way.
#[test]
fn the_magnet_sticks_a_resized_one_with_no_corner_seen_into_another() {
    let mut wrong = Vec::new();
    let mut stuck = 0;
    for ppd in [None, Some(25.0)] {
        let mut rng = Lcg(42);
        for case in 0..200 {
            let n = 2 + rng.below(3);
            let first: Vec<(u32, u32)> = (0..n).map(|_| SIZES[rng.below(SIZES.len())]).collect();
            let mut desk = Trial::of_on(&first, &SIZES, ppd);
            if rng.f() < 0.4 {
                desk.show_pc_displays(&mut rng);
                desk.sim.after(1000);
            }
            for _ in 0..4 {
                let Some(done) = desk.take(Step::Resize, &mut rng) else {
                    continue;
                };
                stuck += usize::from(done.contains("stuck true"));
                let said: Vec<_> = desk
                    .resized
                    .drain(..)
                    .filter(|r| r.contains("stuck to"))
                    .collect();
                if !said.is_empty() {
                    wrong.push(format!("{ppd:?} case {case} {first:?}: {done}: {said:?}"));
                }
                desk.resized.clear();
                desk.sim.after(1000);
            }
        }
    }
    assert!(stuck > 100, "stuck {stuck}");
    none_wrong("a corner seen into another", 800, &wrong);
}
