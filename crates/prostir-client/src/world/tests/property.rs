//! The arrangement's hard rule over everything that changes it, on a few hundred
//! random desks (the same ones every run): no two displays ever cut into each other in
//! the room, and the PC's own displays glued on its desktop stand two of its pixels
//! apart; and as laid out, after monitors arrive and after the magnet, no monitor
//! hides another from the eye (rays from the eye to a grid on each). Each desk is laid
//! out as its monitors' pictures come, one by one, then goes through random steps: a
//! monitor dropped next to another with the magnet on, a monitor carried round the eye
//! (the anchor of a group with its group, which keeps its seams), one or two monitors
//! added (the second asked before the first one's picture comes), two swapped, a stream
//! coming
//! back at another resolution, "Line up", and the PC's own displays shown as one group. With monitors far wider than the circle
//! (5120x1440) among them, every such monitor added is also in view, and after "Line
//! up" no monitor is alone in a row out of view; after a preset nothing is out of view,
//! and after "Line up" then neither. The same on a headset whose model is known, its
//! monitors made "1:1" (`clarity`).

use super::*;
use crate::settings::Curve;
use crate::world::auto::IfAdded;
use prostir_layout::m;

mod curved;
mod removed;
mod resize;

use crate::test_rng::Rng as Lcg;

/// What these tests draw from the shared generator, which gives the same random
/// numbers every run.
trait Draw {
    /// 0 to 1.
    fn f(&mut self) -> f32;

    /// 0 to `n - 1`.
    fn below(&mut self, n: usize) -> usize;
}

impl Draw for Lcg {
    fn f(&mut self) -> f32 {
        self.unit()
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.f() * n as f32) as usize).min(n - 1)
    }
}

const SIZES: [(u32, u32); 5] = [
    (2560, 1440),
    (1920, 1080),
    (3440, 1440),
    (1440, 2560),
    (3840, 2160),
];

/// Sizes with monitors far wider than the circle they stand on among them.
const WIDE: [(u32, u32); 4] = [(2560, 1440), (5120, 1440), (1920, 1080), (3840, 2160)];

/// How far a display may reach into another before it counts (a millimetre): edges
/// that meet do not, and neither do the last bits of a float.
const SHRINK: f32 = 0.001;

/// Whether two flat rectangles (place, height) cut into each other in the room, each
/// made `SHRINK` smaller on every side first. Worked out apart from the code under
/// test: points along every edge of one inside the other.
fn cut(a: &Placement, ah: f32, b: &Placement, bh: f32) -> bool {
    cut_by(SHRINK, a, ah, b, bh)
}

/// [`cut`], each made `shrink` smaller on every side.
fn cut_by(shrink: f32, a: &Placement, ah: f32, b: &Placement, bh: f32) -> bool {
    let inside = |r: &Placement, rh: f32, p: Vec3| {
        let l = r.rotation.inverse() * (p - r.position);
        l.x.abs() < r.width / 2.0 - shrink && l.y.abs() < rh / 2.0 - shrink
    };
    let edges = |r: &Placement, rh: f32| {
        let (x, y) = (r.width / 2.0 - shrink, rh / 2.0 - shrink);
        let c = [(-x, -y), (x, -y), (x, y), (-x, y)]
            .map(|(u, v)| r.position + r.rotation * Vec3::new(u, v, 0.0));
        [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])]
    };
    let crosses = |r: &Placement, rh: f32, o: &Placement, oh: f32| {
        let n = r.rotation * Vec3::Z;
        edges(o, oh).into_iter().any(|(p, q)| {
            let (dp, dq) = ((p - r.position).dot(n), (q - r.position).dot(n));
            // In its plane (to a tenth of a millimetre): points along it.
            if dp.abs() < 1e-4 && dq.abs() < 1e-4 {
                return (0..=40).any(|i| inside(r, rh, p.lerp(q, i as f32 / 40.0)));
            }
            dp * dq < 0.0 && inside(r, rh, p.lerp(q, dp / (dp - dq)))
        })
    };
    crosses(a, ah, b, bh) || crosses(b, bh, a, ah)
}

/// How much of a display another may hide from the eye before it counts (3 %): a
/// glued seam seen at a slant hides a sliver.
const HIDDEN: f32 = 0.03;

/// How much of a monitor dropped over the seam between two glued ones those two may
/// hide (10 %): where their row curves round the eye they reach in front of it. The
/// magnet turns it as "Line up" would, to hide no more than 3 % of it, and where it
/// cannot leaves it hanging with no more than 8 % hidden (`stick::SEAM_HUNG`); the
/// grid here measures to a couple of percent.
const SEAM_HIDDEN: f32 = 0.10;

/// The points of a 32 by 32 grid over a flat rectangle (place, height), each in the
/// middle of its cell.
pub(super) fn grid(p: &Placement, h: f32) -> impl Iterator<Item = Vec3> + '_ {
    const N: usize = 32;
    (0..N * N).map(move |i| {
        let (u, v) = (
            ((i % N) as f32 + 0.5) / N as f32 - 0.5,
            ((i / N) as f32 + 0.5) / N as f32 - 0.5,
        );
        p.position + p.rotation * Vec3::new(u * p.width, v * h, 0.0)
    })
}

/// How much of `a` (place, height) `b` hides from `eye`: the share of a grid of points
/// on `a` whose line of sight goes through `b` first. Worked out apart from the code
/// under test: rays against flat rectangles.
pub(super) fn hidden_by(eye: Vec3, a: (&Placement, f32), b: (&Placement, f32)) -> f32 {
    let (bp, bh) = b;
    let n = bp.rotation * Vec3::Z;
    let mut count = 0;
    let mut hidden = 0;
    for p in grid(a.0, a.1) {
        count += 1;
        let d = p - eye;
        let denom = d.dot(n);
        if denom.abs() < 1e-9 {
            continue;
        }
        let t = (bp.position - eye).dot(n) / denom;
        // In front of the point by more than a millimetre.
        if t <= 0.0 || t * d.length() >= d.length() - 0.001 {
            continue;
        }
        let l = bp.rotation.inverse() * (eye + d * t - bp.position);
        if l.x.abs() < bp.width / 2.0 && l.y.abs() < bh / 2.0 {
            hidden += 1;
        }
    }
    hidden as f32 / count.max(1) as f32
}

/// How two displays meet in the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Meeting {
    /// An edge of each along one line (within 5 mm) over a centimetre at least: hung
    /// from one hinge, or glued.
    Edge,
    /// Only a corner of one on an edge of the other (within a centimetre): a monitor
    /// hung over the seam between two glued ones meets the second so.
    Corner,
    Apart,
}

/// How `a` and `b` (place, height) meet.
fn meeting(a: (&Placement, f32), b: (&Placement, f32)) -> Meeting {
    let edges = |(p, h): (&Placement, f32)| {
        let (x, y) = (p.width / 2.0, h / 2.0);
        let c = [(-x, -y), (x, -y), (x, y), (-x, y)]
            .map(|(u, v)| p.position + p.rotation * Vec3::new(u, v, 0.0));
        [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])]
    };
    let along = edges(a).into_iter().any(|(p, q)| {
        let dir = (q - p).normalize();
        edges(b).into_iter().any(|(r, s)| {
            let off = |x: Vec3| (x - p).reject_from_normalized(dir).length();
            let (t0, t1) = ((r - p).dot(dir), (s - p).dot(dir));
            let overlap = t0.max(t1).min((q - p).length()) - t0.min(t1).max(0.0);
            off(r) < 0.005 && off(s) < 0.005 && overlap > 0.01
        })
    });
    if along {
        return Meeting::Edge;
    }
    let on_edge = |c: Vec3, (p, q): (Vec3, Vec3)| {
        let t = ((c - p).dot(q - p) / (q - p).length_squared()).clamp(0.0, 1.0);
        c.distance(p.lerp(q, t)) < 0.01
    };
    let corner_on = |x: (&Placement, f32), y: (&Placement, f32)| {
        edges(x)
            .into_iter()
            .any(|(c, _)| edges(y).into_iter().any(|e| on_edge(c, e)))
    };
    if corner_on(a, b) || corner_on(b, a) {
        Meeting::Corner
    } else {
        Meeting::Apart
    }
}

/// A desk being tried: the PC's list, and the PC's own displays on its desktop.
struct Trial {
    sim: Sim,
    list: Vec<Display>,
    /// The number the next monitor added gets, and the last request's.
    next: u32,
    req: u32,
    /// The PC's own displays shown, with where each is on its desktop.
    pcs: Vec<(u32, (u32, u32), [i32; 4])>,
    /// The sizes monitors added and refitted get.
    sizes: &'static [(u32, u32)],
    /// The monitors dropped last (one, or the group its anchor carried).
    dropped: Vec<u32>,
    /// Monitors of a group carried that came apart from its anchor: the anchor, the
    /// one, how far (metres or radians).
    torn: Vec<(u32, u32, f32)>,
    /// What went wrong as one was resized, and whether one of the PC's own was.
    resized: Vec<String>,
    one_resized: bool,
    /// How many times as large everything was made as one piece: so is what two of it
    /// may reach into each other.
    larger: f32,
    /// The PC's own displays shown whose streams come only later (see
    /// [`Trial::show_pc_displays_varied`]), and those hidden now (see [`Trial::toggle`]).
    later: Vec<(u32, (u32, u32))>,
    off: Vec<u32>,
    /// Curved displays taken as drawn (see [`Trial::cutting`]), and the deepest cut
    /// found so, with the pair.
    exact: bool,
    deepest: std::cell::Cell<(f32, (u32, u32))>,
    /// The monitors the PC removed (see [`Trial::remove`]).
    removed: Vec<u32>,
}

/// Bounds that let a monitor look as wide as 140 degrees, flat or curved, for the
/// scenarios that grow one far past a hand's width limit to see what the others do:
/// the limit is not what they check (`a_resize_stops_at_the_widest_for_the_shape`
/// does).
fn wide_bounds() -> layout::Bounds {
    let wide = 140f32.to_radians();
    layout::Bounds {
        angle: wide,
        arc: wide,
        tall: wide,
        ..layout::Bounds::default()
    }
}

impl Trial {
    fn new(sizes: &[(u32, u32)]) -> Self {
        Self::of(sizes, &SIZES)
    }

    /// Laid out with `sizes`, monitors added and refitted later getting one of `later`.
    fn of(sizes: &[(u32, u32)], later: &'static [(u32, u32)]) -> Self {
        Self::of_on(sizes, later, None)
    }

    /// [`Trial::of`] on a headset of `ppd` pixels per degree.
    fn of_on(sizes: &[(u32, u32)], later: &'static [(u32, u32)], ppd: Option<f32>) -> Self {
        Self::laid_out(Sim::on(None, ppd), sizes, later)
    }

    /// [`Trial::of_on`] on `sim`.
    fn laid_out(mut sim: Sim, sizes: &[(u32, u32)], later: &'static [(u32, u32)]) -> Self {
        sim.connect(PC);
        let list: Vec<Display> = sizes
            .iter()
            .enumerate()
            .map(|(i, &s)| monitor(i as u32 + 1, s))
            .collect();
        sim.list(list.clone());
        for (i, &s) in sizes.iter().enumerate() {
            sim.stream(i as u32 + 1, s);
        }
        sim.after(1000);
        Self {
            sim,
            list,
            next: sizes.len() as u32 + 1,
            req: 0,
            pcs: Vec::new(),
            sizes: later,
            dropped: Vec::new(),
            torn: Vec::new(),
            resized: Vec::new(),
            one_resized: false,
            larger: 1.0,
            later: Vec::new(),
            off: Vec::new(),
            exact: false,
            deepest: std::cell::Cell::new((0.0, (0, 0))),
            removed: Vec::new(),
        }
    }

    /// [`Trial::of_on`] with monitors curved as `curve` says from the first, curved
    /// displays taken as drawn.
    fn curved(
        sizes: &[(u32, u32)],
        later: &'static [(u32, u32)],
        ppd: Option<f32>,
        curve: Curve,
    ) -> Self {
        let mut sim = Sim::on(None, ppd);
        sim.s.curve = curve;
        let mut desk = Self::laid_out(sim, sizes, later);
        desk.exact = true;
        desk
    }

    fn size_of(&self, n: u32) -> (u32, u32) {
        let d = self.list.iter().find(|d| d.id.0 == n).expect("listed");
        (d.mode.w, d.mode.h)
    }

    /// The monitors, by number.
    fn monitors(&self) -> Vec<u32> {
        self.list
            .iter()
            .filter(|d| d.is_virtual())
            .map(|d| d.id.0)
            .collect()
    }

    fn height(&self, n: u32, p: &Placement) -> f32 {
        let (w, h) = self.size_of(n);
        p.width * h as f32 / w as f32
    }

    /// Every pair of displays cutting into each other. With `exact`, or curved, as
    /// drawn, by the brute-force test (`space::reference`), the deepest noted.
    fn cutting(&self) -> Vec<(u32, u32)> {
        if self.exact || self.sim.world.curve_radius(&self.sim.s).is_some() {
            return self.cutting_as_drawn();
        }
        // Further apart than both reach: they cannot.
        let reach = |d: &(u32, Placement, f32)| m::hypot(d.1.width, d.2) / 2.0;
        let near = |a: &(u32, Placement, f32), b: &(u32, Placement, f32)| {
            a.1.position.distance(b.1.position) <= reach(a) + reach(b)
        };
        let all = self.shown_displays();
        let mut out = Vec::new();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                if near(a, b) && cut_by(SHRINK * self.larger, &a.1, a.2, &b.1, b.2) {
                    out.push((a.0, b.0));
                }
            }
        }
        out
    }

    /// [`Trial::cutting`] with curved displays as drawn: each made `SHRINK` (times
    /// `larger`) smaller on every side, along its arc, by lines a millimetre apart. The
    /// deepest cut (deeper than a tenth of a millimetre) is noted.
    fn cutting_as_drawn(&self) -> Vec<(u32, u32)> {
        use prostir_layout::space::{Face, reference};
        const STEP: f64 = 0.001;
        let world = &self.sim.world;
        let curve = world.curve_radius(&self.sim.s);
        let all: Vec<(u32, Face)> = self
            .shown_displays()
            .into_iter()
            .map(|(n, p, h)| {
                let curve = curve.filter(|_| !world.is_window(k(n)));
                (n, Face::shown(p, h, curve))
            })
            .collect();
        // Deeper than a tenth of a millimetre: how deep, noted.
        const NOTED: f64 = 0.0001;
        let shrink = f64::from(SHRINK * self.larger);
        let mut out = Vec::new();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                if !reference::cuts_by_step(&a.1, &b.1, NOTED, STEP) {
                    continue;
                }
                let depth = reference::depth(&a.1, &b.1, NOTED, STEP) as f32;
                if depth > self.deepest.get().0 {
                    self.deepest.set((depth, (a.0, b.0)));
                }
                if reference::cuts_by_step(&a.1, &b.1, shrink, STEP) {
                    out.push((a.0, b.0));
                }
            }
        }
        out
    }

    /// Every display placed and streaming: number, place, height.
    fn shown_displays(&self) -> Vec<(u32, Placement, f32)> {
        self.list
            .iter()
            .filter_map(|d| {
                let p = *self.sim.world.placement(k(d.id.0))?;
                self.sim.world.streams(k(d.id.0)).then_some(())?;
                Some((d.id.0, p, self.height(d.id.0, &p)))
            })
            .collect()
    }

    /// Every display that hides more than [`HIDDEN`] of another from the eye: the one
    /// hidden, the one in front, how much is hidden, and how the two meet.
    fn hiding(&self) -> Vec<(u32, u32, f32, Meeting)> {
        let eye = self.sim.world.center.0;
        let all = self.shown_displays();
        let mut out = Vec::new();
        for a in &all {
            for b in &all {
                if a.0 == b.0 {
                    continue;
                }
                let share = hidden_by(eye, (&a.1, a.2), (&b.1, b.2));
                if share > HIDDEN {
                    out.push((a.0, b.0, share, meeting((&a.1, a.2), (&b.1, b.2))));
                }
            }
        }
        out
    }

    /// The PC's displays side by side on its desktop that stand less than two of its
    /// pixels apart in the room, or more than four (each keeps the shape of its picture
    /// within its share of the group, so a little more than two is a display a hair
    /// smaller than its share): the pair and the gap, in its pixels.
    fn unglued(&self) -> Vec<(u32, u32, f32)> {
        let mut out = Vec::new();
        for &(a, _, ra) in &self.pcs {
            for &(b, _, rb) in &self.pcs {
                if ra[0] + ra[2] != rb[0] || ra[1] != rb[1] {
                    continue;
                }
                let (Some(pa), Some(pb)) = (
                    self.sim.world.placement(k(a)),
                    self.sim.world.placement(k(b)),
                ) else {
                    continue;
                };
                let side = pa.rotation * Vec3::X;
                let gap = ((pb.position - pb.rotation * Vec3::X * pb.width / 2.0)
                    - (pa.position + side * pa.width / 2.0))
                    .dot(side);
                // A desktop pixel of the group, in metres: their middles are half of
                // each apart.
                let px = (pb.position - pa.position).dot(side) / ((ra[2] + rb[2]) as f32 / 2.0);
                let gap = gap / px;
                if !(1.95..=4.0).contains(&gap) {
                    out.push((a, b, gap));
                }
            }
        }
        out
    }

    /// A random monitor dropped by hand next to another with the magnet on, where it
    /// cuts into nothing as dropped: what it came to. The anchor of a group carries the
    /// group (step 8.5): then the group as dropped cuts into nothing, and the monitor
    /// it is dropped by is not of it.
    fn drop_near(&mut self, rng: &mut Lcg, drag: Drag) -> Option<String> {
        let ms = self.monitors();
        if ms.len() < 2 {
            return None;
        }
        let m = ms[rng.below(ms.len())];
        let mut o = ms[rng.below(ms.len())];
        if o == m {
            o = ms[(ms.iter().position(|x| *x == o)? + 1) % ms.len()];
        }
        let op = *self.sim.world.placement(k(o))?;
        let mp = *self.sim.world.placement(k(m))?;
        let (oh, mh) = (self.height(o, &op), self.height(m, &mp));
        let dist = Vec3::new(op.position.x, 0.0, op.position.z).length();
        let side = rng.below(4);
        let gap = 0.002 + rng.f() * 0.08;
        let along = (rng.f() - 0.5) * 1.6;
        let (yaw, dy) = if side < 2 {
            let s = if side == 0 { 1.0 } else { -1.0 };
            (
                s * ((op.width + mp.width) / 2.0 + gap) / dist,
                along * (oh + mh) / 2.0,
            )
        } else {
            let s = if side == 2 { 1.0 } else { -1.0 };
            (
                along * (op.width + mp.width) / 2.0 / dist,
                s * ((oh + mh) / 2.0 + gap),
            )
        };
        let turn = Quat::from_rotation_y(-yaw);
        let p = Placement {
            position: turn * op.position + Vec3::Y * dy,
            rotation: (turn * op.rotation).normalize(),
            width: mp.width,
        };
        let before = self.sim.world.placements.clone();
        let sim = &mut self.sim;
        sim.s.magnet = true;
        sim.s.drag = drag;
        sim.world.hold_any(Thing::Display(k(m)), &sim.s)?;
        let group: Vec<u32> = sim
            .world
            .grabs
            .iter()
            .flat_map(|g| &g.group)
            .map(|f| f.id.0)
            .collect();
        if drag == Drag::One {
            assert!(group.is_empty(), "taken alone, with {group:?}");
        }
        // Carrying a group, it turns round the eye as it goes.
        let p = if group.is_empty() {
            p
        } else {
            anchor_at(&mp, p, sim.head.0, false)
        };
        // Only a drop that cuts into nothing as dropped, hides nothing and is hidden by
        // nothing: what the magnet makes of it is what is checked.
        let moved: Vec<(Placement, f32)> = std::iter::once((p, mh))
            .chain(group.iter().filter_map(|&f| {
                let q = *self.sim.world.placement(k(f))?;
                let q = moved_along(&q, &mp, &p, 1.0);
                Some((q, self.height(f, &q)))
            }))
            .collect();
        let others: Vec<(Placement, f32)> = self
            .list
            .iter()
            .filter(|d| d.id.0 != m && !group.contains(&d.id.0))
            .filter_map(|d| {
                let q = *self.sim.world.placement(k(d.id.0))?;
                Some((q, self.height(d.id.0, &q)))
            })
            .collect();
        let eye = self.sim.world.center.0;
        // The anchor as the hand drops it: the rest of the group goes where the room lets it.
        let troubles = moved.iter().take(1).any(|(p, ph)| {
            others.iter().any(|(q, qh)| {
                cut(p, *ph, q, *qh)
                    || hidden_by(eye, (p, *ph), (q, *qh)) > HIDDEN
                    || hidden_by(eye, (q, *qh), (p, *ph)) > HIDDEN
            })
        });
        if troubles || group.contains(&o) {
            self.sim.world.cancel_holds(&self.sim.s);
            return None;
        }
        self.dropped = std::iter::once(m).chain(group.iter().copied()).collect();
        let sim = &mut self.sim;
        sim.world.drag(&sim.s, Thing::Display(k(m)), p, sim.head.0);
        let stuck = sim.world.let_go_of(Thing::Display(k(m)), &sim.s, sim.now);
        if drag == Drag::One {
            self.others_stayed(m, &before);
        }
        Some(format!(
            "drop {m} by {o} with {group:?} (side {side}, along {along:.2}, gap {gap:.3}, \
             stuck {stuck})"
        ))
    }

    /// Monitor `m` was carried alone (one monitor): none of the others moved from where
    /// they were (`before`), the rest of its row included. What moved goes into `torn`.
    fn others_stayed(&mut self, m: u32, before: &BTreeMap<DisplayKey, Placement>) {
        for (key, was) in before {
            let Some(now) = self.sim.world.placement(*key).filter(|_| key.id.0 != m) else {
                continue;
            };
            // The turn as how far its sides went (acos of a dot near 1 is all noise).
            let turned = (now.rotation * Vec3::X)
                .distance(was.rotation * Vec3::X)
                .max((now.rotation * Vec3::Y).distance(was.rotation * Vec3::Y));
            let apart = now
                .position
                .distance(was.position)
                .max(turned)
                .max((now.width - was.width).abs());
            if apart > 1e-4 {
                self.torn.push((m, key.id.0, apart));
            }
        }
    }

    /// Monitors added: `twice`, a second asked before the first one's picture comes.
    fn add(&mut self, rng: &mut Lcg, twice: bool) -> Option<String> {
        let room = 6usize.saturating_sub(self.monitors().len());
        let count = if twice { 2 } else { 1 };
        if room < count {
            return None;
        }
        let sizes: Vec<(u32, u32)> = (0..count)
            .map(|_| self.sizes[rng.below(self.sizes.len())])
            .collect();
        let mut made = Vec::new();
        for &size in &sizes {
            self.req += 1;
            let req = ReqId(self.req);
            let sim = &mut self.sim;
            sim.world
                .adding_started(&sim.s, Some(req), size, sim.head.1, sim.now);
            made.push((req, self.next, size));
            self.next += 1;
        }
        for &(req, n, size) in &made {
            self.sim.world.adding_made(PC, req, Some(k(n)));
            self.list.push(monitor(n, size));
            self.sim.list(self.list.clone());
            self.sim.stream(n, size);
        }
        Some(format!("add {sizes:?}"))
    }

    fn swap(&mut self, rng: &mut Lcg) -> Option<String> {
        let line: Vec<DisplayKey> = self.sim.world.monitors().iter().map(|m| m.0).collect();
        if line.len() < 2 {
            return None;
        }
        let id = line[rng.below(line.len())];
        let delta = if rng.f() < 0.5 { -1 } else { 1 };
        self.sim.world.swap(&self.sim.s, id, delta);
        Some(format!("swap {} {delta}", id.id.0))
    }

    /// A monitor's stream comes back at another resolution, under the same number.
    fn refit(&mut self, rng: &mut Lcg) -> Option<String> {
        let ms = self.monitors();
        let n = ms[rng.below(ms.len())];
        let size = self.sizes[rng.below(self.sizes.len())];
        self.sim.world.stream_ended(k(n));
        for d in &mut self.list {
            if d.id.0 == n {
                d.mode = Mode::new(size.0, size.1);
            }
        }
        self.sim.list(self.list.clone());
        self.sim.stream(n, size);
        Some(format!("refit {n} to {size:?}"))
    }

    /// The monitors whose middle is out of view: every one, or with `alone` only those
    /// alone in a row.
    fn out_of_view(&self, alone: bool) -> Vec<u32> {
        let world = &self.sim.world;
        let at = (world.center, world.tilt);
        let monitors: Vec<(DisplayKey, u32, u32)> = self
            .monitors()
            .into_iter()
            .map(|n| {
                let (w, h) = self.size_of(n);
                (k(n), w, h)
            })
            .collect();
        if alone {
            return layout::alone_out_of_view(&world.placements, &monitors, at, world.sent_rows())
                .iter()
                .map(|k| k.id.0)
                .collect();
        }
        monitors
            .iter()
            .map(|m| m.0)
            .filter(|n| world.placement(*n).is_some_and(|p| !layout::in_view(p, at)))
            .map(|n| n.id.0)
            .collect()
    }

    fn line_up(&mut self) -> Option<String> {
        let sim = &mut self.sim;
        sim.world.tidy_up(&sim.s, sim.now);
        Some("line up".into())
    }

    /// Laid out by `preset` (once: chosen again, it is the same).
    fn preset(&mut self, preset: Preset) -> Option<String> {
        let sim = &mut self.sim;
        if sim.s.preset == preset {
            return None;
        }
        sim.s.preset = preset;
        sim.world.preset_chosen(&sim.s, sim.now);
        Some(format!("{preset:?}"))
    }

    /// A random monitor carried by hand round the eye, nearer or further, in small
    /// steps, then let go with the magnet on (step 8.5): the anchor of a group carries
    /// it, each of it standing to the anchor as it stood, through the drag and the
    /// magnet (its seams kept; what is not kept goes into `torn`). A carry whose anchor
    /// cuts into or hides another as dragged is put back: where a hand puts it is its own.
    fn carry(&mut self, rng: &mut Lcg, drag: Drag) -> Option<String> {
        let ms = self.monitors();
        let m = ms[rng.below(ms.len())];
        let before = self.sim.world.placements.clone();
        let sim = &mut self.sim;
        sim.s.magnet = true;
        sim.s.drag = drag;
        let from = sim.world.hold_any(Thing::Display(k(m)), &sim.s)?;
        // As taken (a monitor still easing goes on from where it is drawn).
        let held_at = sim.world.placements.clone();
        let group: Vec<u32> = sim
            .world
            .grabs
            .iter()
            .flat_map(|g| &g.group)
            .map(|f| f.id.0)
            .collect();
        if drag == Drag::One {
            assert!(group.is_empty(), "taken alone, with {group:?}");
        }
        let eye = sim.head.0;
        let (yaw, pitch) = ((rng.f() - 0.5) * 1.2, (rng.f() - 0.5) * 0.5);
        let reach = 1.0 + (rng.f() - 0.5) * 0.3;
        let d = from.position - eye;
        let r = d.length();
        let (y0, p0) = (m::atan2(-d.x, -d.z), m::asin((d.y / r).clamp(-1.0, 1.0)));
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let (y, p) = (y0 + yaw * t, p0 + pitch * t);
            let way = Vec3::new(-m::sin(y) * m::cos(p), m::sin(p), -m::cos(y) * m::cos(p));
            let at = eye + way * r * (1.0 + (reach - 1.0) * t);
            let p = Placement {
                position: at,
                rotation: layout::facing(at, eye),
                width: from.width,
            };
            sim.world.drag(&sim.s, Thing::Display(k(m)), p, eye);
        }
        let moved: Vec<u32> = std::iter::once(m).chain(group.iter().copied()).collect();
        let shown = |n: u32, w: &World| {
            let q = *w.placement(k(n))?;
            Some((q, self.height(n, &q)))
        };
        // Only where the hand put the anchor: what it carries along is the app's.
        // (With all together, the rest goes along: nothing stays to be in its way.)
        let troubles = drag != Drag::All
            && moved
                .iter()
                .take(1)
                .filter_map(|&a| shown(a, &self.sim.world))
                .any(|(p, ph)| {
                    self.list
                        .iter()
                        .filter(|d| !moved.contains(&d.id.0))
                        .filter_map(|d| shown(d.id.0, &self.sim.world))
                        .any(|(q, qh)| {
                            cut(&p, ph, &q, qh)
                                || hidden_by(eye, (&p, ph), (&q, qh)) > HIDDEN
                                || hidden_by(eye, (&q, qh), (&p, ph)) > HIDDEN
                        })
                });
        if troubles {
            self.sim.world.placements = before;
            self.sim.world.cancel_holds(&self.sim.s);
            return None;
        }
        self.dropped = moved;
        let sim = &mut self.sim;
        let stuck = sim.world.let_go_of(Thing::Display(k(m)), &sim.s, sim.now);
        if drag == Drag::One {
            self.others_stayed(m, &before);
        }
        // Each of the group as it stood to the anchor, in the anchor's own terms.
        let to_anchor = |a: &Placement, f: &Placement| {
            let inv = a.rotation.inverse();
            (inv * (f.position - a.position), inv * f.rotation)
        };
        let (a0, a1) = (from, *self.sim.world.placement(k(m))?);
        for &f in &group {
            let (Some(f0), Some(f1)) = (held_at.get(&k(f)), self.sim.world.placement(k(f))) else {
                continue;
            };
            let ((o0, t0), (o1, t1)) = (to_anchor(&a0, f0), to_anchor(&a1, f1));
            // The turn as how far its sides went (acos of a dot near 1 is all noise).
            let turned = (t0 * Vec3::X)
                .distance(t1 * Vec3::X)
                .max((t0 * Vec3::Y).distance(t1 * Vec3::Y));
            let apart = o0.distance(o1).max(turned);
            if apart > 1e-3 {
                self.torn.push((m, f, apart));
            }
        }
        Some(format!(
            "carry {m} with {group:?} (yaw {yaw:.2}, pitch {pitch:.2}, reach {reach:.2}, stuck \
             {stuck})"
        ))
    }

    /// A random display (the PC's own too) resized by hand, larger and smaller in small
    /// steps, the hand that holds it turning it round the eye a little: with both hands
    /// (or a controller's stick), the magnet or "move all together" on or off; then a
    /// tremor of the one hand, and let go. At every step nothing cuts into anything,
    /// and nothing is hidden that was not as the resize ends (what is goes into
    /// `resized`).
    fn resize(&mut self, rng: &mut Lcg) -> Option<String> {
        let all = self.shown_displays();
        let m = all[rng.below(all.len())].0;
        let (mut cut_before, before) = (self.cutting(), self.shown_displays());
        // Two with one in front of the other already may go on so.
        let eye = self.sim.world.center.0;
        let over = |a: u32, b: u32| {
            let of = |n: u32| before.iter().find(|d| d.0 == n);
            of(a).zip(of(b)).is_some_and(|(a, b)| {
                let over = |p: &(u32, Placement, f32), q: &(u32, Placement, f32)| {
                    space::seen_over(&p.1, p.2, &q.1, q.2, eye)
                };
                over(a, b).max(over(b, a)) > f64::from(HIDDEN)
            })
        };
        let hid = |d: &Self| -> Vec<(u32, u32, f32)> {
            d.hiding()
                .into_iter()
                // A seam seen at a slant may have been just under the line before.
                .filter(|h| h.2 > HIDDEN + 0.02)
                .filter(|h| !over(h.0, h.1))
                .map(|h| (h.0, h.1, h.2))
                .collect()
        };
        let both = rng.f() < 0.7;
        self.sim.s.magnet = rng.f() < 0.5;
        // All together now and then; else a row carried or one monitor alone.
        self.sim.s.drag = match rng.f() {
            f if f < 0.1 => Drag::All,
            f if f < 0.5 => Drag::One,
            _ => Drag::Row,
        };
        let (eye, thing) = (self.sim.head.0, Thing::Display(k(m)));
        let from = self.sim.world.hold_any(thing, &self.sim.s)?;
        let group: Vec<u32> = self
            .sim
            .world
            .grabs
            .iter()
            .flat_map(|g| &g.group)
            .map(|f| f.id.0)
            .collect();
        if both {
            self.sim.world.resize_start(k(m))?;
        }
        let (mut at, mut width) = ((0.0, 0.0), from.width);
        // Where the hand last put it.
        let mut hand = from;
        let mut done = Vec::new();
        // Until it is first resized, the stick's hand only carries it, and where a hand
        // puts it is its own.
        let (mut begun, mut carried, mut resizing) = (both, false, false);
        let was_larger = self.larger;
        self.one_resized |= m > 100 || group.iter().any(|f| *f > 100);
        let whole = self.sim.s.drag == Drag::All || !group.is_empty();
        let mut seen_before = resize::depths(self);
        let mut targets: Vec<(f32, (f32, f32))> = (0..3)
            .map(|_| {
                let to = from.width * (0.4 + rng.f() * rng.f() * 2.6);
                (to, ((rng.f() - 0.5) * 0.4, (rng.f() - 0.5) * 0.2))
            })
            .collect();
        // Then back to where and as large as it was taken, and to the last again.
        let last = targets[2];
        targets.extend([(from.width, (0.0, 0.0)), last]);
        for (n, &(to, turn)) in targets.iter().enumerate() {
            let (at0, w0) = (at, width);
            // Back where it was taken, as long as it takes to be as large as then.
            let more = if n == 3 { 12 } else { 0 };
            let each = if n < 3 { 1 } else { 4 };
            let steps = (each..=8).step_by(each);
            for (frame, i) in steps.chain(std::iter::repeat_n(8, more)).enumerate() {
                if n == 3 && frame >= 2 && self.sim.world.place(thing)?.width == from.width {
                    break;
                }
                let t = i as f32 / 8.0;
                width = if i == 8 { to } else { w0 + (to - w0) * t };
                at = (at0.0 + (turn.0 - at0.0) * t, at0.1 + (turn.1 - at0.1) * t);
                if i == 8 {
                    at = turn;
                }
                if !begun {
                    // As the hand has put it before the resize begins is its own.
                    seen_before = resize::depths(self);
                }
                let sim = &mut self.sim;
                if both {
                    sim.world.resize(&sim.s, width, eye);
                    let now = sim.world.place(thing)?.width;
                    if whole {
                        self.larger = was_larger * (now / from.width).max(1.0);
                    }
                    if !self.new_cuts(&cut_before, &format!("{i} to {to}")) {
                        break;
                    }
                }
                let sim = &mut self.sim;
                let mut p = sim.world.place(thing)?;
                let d = from.position - eye;
                let level = Vec3::new(d.x, 0.0, d.z).normalize_or(Vec3::NEG_Z);
                let side = level.cross(Vec3::Y);
                p.position =
                    eye + Quat::from_rotation_y(-at.0) * Quat::from_axis_angle(side, at.1) * d;
                p.rotation = layout::facing(p.position, eye);
                if at == (0.0, 0.0) {
                    (p.position, p.rotation) = (from.position, from.rotation);
                }
                if !both {
                    p.width = width;
                }
                hand = p;
                sim.world.drag(&sim.s, thing, p, eye);
                // A frame of the app between (the world settles in each).
                sim.after(11);
                let now = sim.world.place(thing)?.width;
                // Also where there was no room for another size: the others made room.
                begun |= sim.world.apart.on();
                if !both && i % 3 == 0 {
                    // A moment in the stick's dead zone: no other size.
                    p.width = now;
                    sim.world.drag(&sim.s, thing, p, eye);
                    // A frame of the app between (the world settles in each).
                    sim.after(11);
                }
                if whole {
                    self.larger = was_larger * (now / from.width).max(1.0);
                }
                if !begun {
                    carried = true;
                    continue;
                }
                if carried && !resizing {
                    // Where the hand carried it before it was resized is its own: what
                    // it cut into then may stay so.
                    cut_before = self.cutting();
                }
                resizing = true;
                self.new_cuts(&cut_before, &format!("{i} to {to}, dragged"));
                if !whole {
                    // The PC's own displays go as one piece, as they stand to each
                    // other in the room, but one resized on its own.
                    let piece = |(a, b): (u32, u32)| m <= 100 && a > 100 && b > 100;
                    let (pair, deep) = resize::deeper(self, &seen_before);
                    if deep > resize::SEEN_DEEPER && !piece(pair) {
                        let deeper = format!("{i} to {to}: {pair:?} seen {deep:.2} deeper");
                        self.resized.push(deeper);
                    }
                }
                if !self.resized.is_empty() {
                    break;
                }
            }
            // Where the hand and the size are as when it was taken, so is all else.
            // (On a wall one is turned square to it as it is held, so one tilted is
            // not.)
            let same = |p: Placement| {
                p.position.distance(from.position) < 1e-4
                    && p.rotation.dot(from.rotation).abs() > 1.0 - 1e-6
                    && (p.width - from.width).abs() < 1e-4
            };
            let back = self.sim.world.place(thing).is_some_and(same);
            let turned = self.sim.s.preset == Preset::Wall;
            if n == 3 && !whole && begun && !back && !turned && self.resized.is_empty() {
                self.resized.push("it does not get back itself".into());
            }
            if n == 3 && !whole && begun && back && self.resized.is_empty() {
                let (one, off) = resize::furthest(self, &before, m);
                if off > 0.001 {
                    self.resized.push(format!("back, {one} is {off:.3} m off"));
                }
            }
            done.push((to / from.width, turn));
        }
        if both {
            self.sim.world.resize_end();
        }
        if !self.resized.is_empty() {
            return Some(format!(
                "resize {m} (both {both}, drag {:?}, group {group:?}): {done:?}",
                self.sim.s.drag
            ));
        }
        let hidden = hid(self);
        // Made larger as one piece, it stays as it was in the room, not as seen.
        if !hidden.is_empty() && begun && !carried && !whole {
            self.resized.push(format!("hidden as it ended {hidden:?}"));
        }
        // Now and then carried on in the hand that resized it, a quarter of a radian round
        // the eye: told from a drift within a few frames, it then moves as any monitor,
        // and the others stay where they are.
        let carried_on = rng.f() < 0.3 && begun && !whole;
        if carried_on {
            let width = self.sim.place(k(m)).width;
            let slot = self.sim.world.slot_of(k(m));
            let (mut still, mut told): (Option<Vec<_>>, bool) = (None, false);
            for f in 1..=12 {
                let turn = Quat::from_rotation_y(-0.02 * f as f32);
                let at = eye + turn * (hand.position - eye);
                let p = Placement {
                    position: at,
                    rotation: layout::facing(at, eye),
                    width,
                };
                let sim = &mut self.sim;
                sim.world.drag(&sim.s, thing, p, eye);
                // A frame of the app between (the world settles in each).
                sim.after(11);
                if let Some(still) = &still {
                    let (one, went) = resize::furthest(self, still, m);
                    if went > 1e-4 && !told {
                        told = true;
                        let said = format!("carried on, frame {f}: {one} went {went:.3} m");
                        self.resized.push(said);
                    }
                } else if slot.is_some_and(|i| !self.sim.world.resizes_in(i)) {
                    still = Some(self.every_display());
                }
                if f == 12 {
                    hand = p;
                }
            }
            if still.is_none() && slot.is_some() {
                self.resized
                    .push("carried on 0.24 rad, still a resize".into());
            } else if !self.sim.world.in_resize() {
                // The resize waits as it is carried, the others' homes kept.
                self.resized.push("carried on, the resize ended".into());
            }
        }
        let sim = &mut self.sim;
        // From where the hand was, at the size it is.
        let mut p = Placement {
            width: sim.world.place(thing)?.width,
            ..hand
        };
        p.position += Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 0.01;
        p.rotation = layout::facing(p.position, eye);
        sim.world.drag(&sim.s, thing, p, eye);
        // How deep each two are seen into each other as it is let go, and what the magnet
        // will stick it to.
        let seen_held = resize::depths(self);
        let stuck_to = {
            let sim = &mut self.sim;
            let s = sim.s;
            sim.world.stick_of(&s, k(m)).map(|st| st.neighbour.id.0)
        };
        let sim = &mut self.sim;
        // Now and then by the system menu opening over the app.
        let stuck = if rng.f() < 0.2 {
            sim.world.cancel_holds(&sim.s);
            false
        } else {
            sim.world.let_go_of(thing, &sim.s, sim.now)
        };
        self.new_cuts(&cut_before, "let go");
        if stuck
            && group.is_empty()
            && let Some(by) = stuck_to
        {
            self.corner_seen_into(m, by, &seen_held);
        }
        let sim = &self.sim;
        Some(format!(
            "resize {m} (both {both}, group {group:?}, magnet {}, drag {:?}, stuck {stuck}, \
             carried on {carried_on}): {done:?}",
            sim.s.magnet, sim.s.drag
        ))
    }

    /// Notes in `resized` what cuts now and did not (`before`). Whether nothing does.
    fn new_cuts(&mut self, before: &[(u32, u32)], when: &str) -> bool {
        let mut cutting = self.cutting();
        cutting.retain(|c| !before.contains(c));
        let none = cutting.is_empty();
        if !none {
            self.resized.push(format!("{when}: cut {cutting:?}"));
        }
        none
    }

    /// One to three of the PC's own displays shown, side by side on its desktop.
    fn show_pc_displays(&mut self, rng: &mut Lcg) -> Option<String> {
        if !self.pcs.is_empty() {
            return None;
        }
        let count = 1 + rng.below(3);
        let mut x = 0;
        for i in 0..count {
            let (w, h) = [(1920, 1080), (2560, 1440), (2880, 1800)][rng.below(3)];
            let n = 101 + i as u32;
            let rect = [x, 0, w as i32, h as i32];
            x += w as i32;
            self.pcs.push((n, (w, h), rect));
            self.list.push(pc_display(n, (w, h), rect));
        }
        self.sim.list(self.list.clone());
        for &(n, size, _) in &self.pcs.clone() {
            self.sim.stream(n, size);
        }
        Some(format!("show {count} of the PC's displays"))
    }

    /// One to four of the PC's own displays shown: side by side with their tops at
    /// random heights (as one 360 pixels lower), or one over another (a monitor over the
    /// laptop); their streams in a random order, some of them only after later steps.
    fn show_pc_displays_varied(&mut self, rng: &mut Lcg) -> Option<String> {
        if !self.pcs.is_empty() {
            return None;
        }
        let count = 1 + rng.below(4);
        let stacked = count > 1 && rng.f() < 0.3;
        let mut x = 0;
        for i in 0..count {
            let (w, h) = [(1920, 1080), (2560, 1440), (2880, 1800)][rng.below(3)];
            let n = 101 + i as u32;
            let rect = if stacked && i == 1 {
                // Over the first, their left edges lined up.
                [0, -(h as i32), w as i32, h as i32]
            } else {
                let y = [0, 0, 360, -200][rng.below(4)];
                let r = [x, y, w as i32, h as i32];
                x += w as i32;
                r
            };
            self.pcs.push((n, (w, h), rect));
            self.list.push(pc_display(n, (w, h), rect));
        }
        self.sim.list(self.list.clone());
        let mut order: Vec<(u32, (u32, u32))> = self.pcs.iter().map(|p| (p.0, p.1)).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        let mut late = Vec::new();
        for (i, (n, size)) in order.into_iter().enumerate() {
            if i > 0 && rng.f() < 0.3 {
                late.push(n);
                self.later.push((n, size));
            } else {
                self.sim.stream(n, size);
            }
        }
        let how = if stacked {
            "one over another"
        } else {
            "side by side"
        };
        Some(format!(
            "show {count} of the PC's displays, {how}: {:?}, later {late:?}",
            self.pcs
        ))
    }

    /// The streams of the PC's displays that come only later: each now or after another
    /// step.
    fn late_streams(&mut self, rng: &mut Lcg) -> Option<String> {
        let mut came = Vec::new();
        let mut i = 0;
        while i < self.later.len() {
            if rng.f() < 0.5 {
                let (n, size) = self.later.remove(i);
                self.sim.stream(n, size);
                came.push(n);
            } else {
                i += 1;
            }
        }
        (!came.is_empty()).then(|| format!("streams of {came:?} came"))
    }

    /// The list as the PC says it now: its own displays shown but those in `off`.
    fn relist(&mut self) {
        let list: Vec<Display> = self
            .list
            .iter()
            .map(|d| {
                if self.off.contains(&d.id.0) {
                    hidden(d.clone())
                } else {
                    d.clone()
                }
            })
            .collect();
        self.sim.list(list);
    }

    /// One of the PC's own displays hidden, or shown again.
    fn toggle(&mut self, rng: &mut Lcg) -> Option<String> {
        if self.pcs.is_empty() {
            return None;
        }
        let (n, size, _) = self.pcs[rng.below(self.pcs.len())];
        if let Some(i) = self.off.iter().position(|o| *o == n) {
            self.off.remove(i);
            self.relist();
            self.sim.stream(n, size);
            Some(format!("show {n} again"))
        } else {
            self.off.push(n);
            self.later.retain(|l| l.0 != n);
            self.sim.world.stream_ended(k(n));
            self.relist();
            Some(format!("hide {n}"))
        }
    }

    /// Cinema on and off, one of the PC's displays shown or hidden meanwhile (half the
    /// time).
    fn cinema_and_back(&mut self, rng: &mut Lcg) -> Option<String> {
        cinema(&mut self.sim, true);
        self.sim.after(200);
        let meanwhile = if rng.f() < 0.5 {
            self.toggle(rng)
        } else {
            None
        };
        self.sim.after(200);
        cinema(&mut self.sim, false);
        Some(format!("cinema and back ({meanwhile:?})"))
    }

    /// Another curve chosen.
    fn curve(&mut self, rng: &mut Lcg) -> Option<String> {
        let curve = [Curve::Flat, Curve::Gentle, Curve::Strong][rng.below(3)];
        let sim = &mut self.sim;
        if sim.s.curve == curve {
            return None;
        }
        sim.s.curve = curve;
        sim.world.curve_chosen(&sim.s);
        Some(format!("curve {curve:?}"))
    }

    /// The floor found 1 to 1.7 m under the eyes, or not known.
    fn floor(&mut self, rng: &mut Lcg) -> Option<String> {
        let floor = (rng.f() < 0.7).then(|| -1.0 - 0.7 * rng.f());
        self.sim.world.set_floor(floor);
        Some(format!("floor {floor:?}"))
    }

    /// The eyes the PC's displays are looked at from: the one the arrangement is laid
    /// out around, and as the head leans from it 10 cm each way.
    fn eyes(&self) -> [Vec3; 7] {
        let world = &self.sim.world;
        let frame = layout::frame(world.center, world.tilt);
        let e = frame.eye;
        let off = |v: Vec3| e + frame.turn * (v * 0.10);
        [
            e,
            off(Vec3::X),
            off(-Vec3::X),
            off(Vec3::Y),
            off(-Vec3::Y),
            off(Vec3::Z),
            off(-Vec3::Z),
        ]
    }

    /// Whether the world allows one of the PC's displays to be seen into a monitor:
    /// where there was no room for them, or a hand put them so (see
    /// `World::clear_pc_group`).
    fn allowed(&self, h: &Hid) -> bool {
        let base = &self.sim.world.pc_base;
        base.iter().any(|b| b.0 == k(h.0) && b.1 == k(h.1))
    }

    /// How the monitors hide the PC's own displays: those hidden from the eye at all
    /// (by a point of the grid), and those hidden by more than [`HIDDEN`] from an eye
    /// leaning 10 cm away (a display hung from a monitor's edge, which no lean shows
    /// otherwise, is looked at from the eye only). Each: the display, the monitor, the
    /// share.
    fn pc_hidden(&self) -> (Vec<Hid>, Vec<Hid>) {
        let eyes = self.eyes();
        let all = self.shown_displays();
        let ms = self.monitors();
        let (mut center, mut leaning) = (Vec::new(), Vec::new());
        for a in all.iter().filter(|d| self.pcs.iter().any(|p| p.0 == d.0)) {
            for b in all.iter().filter(|d| ms.contains(&d.0)) {
                let share = hidden_by(eyes[0], (&a.1, a.2), (&b.1, b.2));
                if share > 0.0 {
                    center.push((a.0, b.0, share));
                }
                if meeting((&a.1, a.2), (&b.1, b.2)) == Meeting::Edge {
                    continue;
                }
                let most = eyes[1..]
                    .iter()
                    .map(|e| hidden_by(*e, (&a.1, a.2), (&b.1, b.2)))
                    .fold(0.0, f32::max);
                if most > HIDDEN {
                    leaning.push((a.0, b.0, most));
                }
            }
        }
        (center, leaning)
    }
}

/// One of the PC's displays a monitor hides: the display, the monitor, the share.
type Hid = (u32, u32, f32);

impl Trial {
    /// A step of `kind`: what it was, or none where it could not be taken.
    fn take(&mut self, kind: Step, rng: &mut Lcg) -> Option<String> {
        match kind {
            Step::Drop => self.drop_near(rng, Drag::Row),
            Step::DropOne => self.drop_near(rng, Drag::One),
            Step::Add => self.add(rng, false),
            Step::AddTwice => self.add(rng, true),
            Step::Swap => self.swap(rng),
            Step::Refit => self.refit(rng),
            Step::LineUp => self.line_up(),
            Step::PcDisplays => self.show_pc_displays(rng),
            Step::Carry => self.carry(rng, Drag::Row),
            Step::CarryOne => self.carry(rng, Drag::One),
            Step::CarryAll => self.carry(rng, Drag::All),
            Step::Resize => self.resize(rng),
            Step::Wall => self.preset(Preset::Wall),
            Step::Overhead => self.preset(Preset::Overhead),
            Step::PcShown => self.show_pc_displays_varied(rng),
            Step::Toggle => self.toggle(rng),
            Step::Cinema => self.cinema_and_back(rng),
            Step::Curve => self.curve(rng),
            Step::Floor => self.floor(rng),
            Step::Remove => self.remove(rng),
            Step::Profile => self.profile(),
            Step::CinemaSwitch => self.cinema_switch(),
        }
    }
}

/// A step of an arrangement the desks go through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Drop,
    /// The same with "One monitor": the monitor alone, even the anchor of a row.
    DropOne,
    Add,
    AddTwice,
    Swap,
    Refit,
    LineUp,
    PcDisplays,
    Carry,
    CarryOne,
    /// The same with "All together": the whole arrangement goes with the monitor.
    CarryAll,
    Resize,
    /// Laid out on a wall, or lying down (overhead).
    Wall,
    Overhead,
    /// The PC's own displays shown in many ways (see
    /// [`Trial::show_pc_displays_varied`]).
    PcShown,
    /// One of them hidden or shown again.
    Toggle,
    /// Cinema on and off.
    Cinema,
    /// Another curve.
    Curve,
    /// The floor found somewhere, or not known.
    Floor,
    /// A monitor removed by the PC.
    Remove,
    /// A profile saved now switched to: its monitors made anew, the old ones removed.
    Profile,
    /// Cinema on, or off when it is on: the steps after it until the next one in cinema.
    CinemaSwitch,
}

/// `cases` random desks of two to four monitors (the same every run), each through six
/// random steps of `steps`: the rule holds after every one.
fn holds_through(steps: &[Step], cases: usize) {
    holds_through_with(&SIZES, steps, cases);
}

/// [`holds_through`] with monitors of `sizes`.
fn holds_through_with(sizes: &'static [(u32, u32)], steps: &[Step], cases: usize) {
    holds_through_on(None, sizes, steps, cases);
}

/// [`holds_through_with`] on a headset of `ppd` pixels per degree.
fn holds_through_on(ppd: Option<f32>, sizes: &'static [(u32, u32)], steps: &[Step], cases: usize) {
    let mut rng = Lcg(42);
    let mut failures = Vec::new();
    for case in 0..cases {
        let n = 2 + rng.below(3);
        let first: Vec<(u32, u32)> = (0..n).map(|_| sizes[rng.below(sizes.len())]).collect();
        let mut desk = Trial::of_on(&first, sizes, ppd);
        let mut done = vec!["laid out".to_owned()];
        let (at_first, hid_first) = (desk.cutting(), desk.hiding());
        if !at_first.is_empty() || !hid_first.is_empty() {
            failures.push(format!(
                "{ppd:?} case {case} {first:?}: laid out: cut {at_first:?}, hidden (by, share, \
                 meeting) {hid_first:?}"
            ));
            continue;
        }
        for _ in 0..6 {
            let kind = steps[rng.below(steps.len())];
            let dropped = matches!(
                kind,
                Step::Drop | Step::DropOne | Step::Carry | Step::CarryOne
            );
            let looked = matches!(
                kind,
                Step::Drop
                    | Step::DropOne
                    | Step::Add
                    | Step::AddTwice
                    | Step::Carry
                    | Step::CarryOne
            );
            let hidden_before = if looked { desk.hiding() } else { Vec::new() };
            let Some(step) = desk.take(kind, &mut rng) else {
                continue;
            };
            desk.sim.after(1000);
            done.push(step);
            let (cutting, unglued) = (desk.cutting(), desk.unglued());
            // After the magnet or monitors arriving, nothing hides another that did not
            // already; only the monitor dropped, over two glued ones, may be hidden a
            // little.
            let hiding: Vec<_> = if looked {
                let was = |a: u32, b: u32| hidden_before.iter().any(|h| (h.0, h.1) == (a, b));
                let may_hide = |hidden: u32| {
                    if dropped && desk.dropped.contains(&hidden) {
                        SEAM_HIDDEN
                    } else {
                        HIDDEN
                    }
                };
                desk.hiding()
                    .into_iter()
                    .filter(|h| !was(h.0, h.1) && h.2 > may_hide(h.0))
                    .collect()
            } else {
                Vec::new()
            };
            // The PC's displays shown: no monitor hides them, from the eye nor leaning,
            // but where there is no room for them.
            let pc_hidden: Vec<Hid> = if kind == Step::PcDisplays {
                let (c, l) = desk.pc_hidden();
                c.into_iter()
                    .chain(l)
                    .filter(|h| !desk.allowed(h))
                    .collect()
            } else {
                Vec::new()
            };
            let torn = std::mem::take(&mut desk.torn);
            let resized = std::mem::take(&mut desk.resized);
            // One of the PC's own displays resized on its own stands as the hand made it.
            let unglued = if desk.one_resized {
                Vec::new()
            } else {
                unglued
            };
            // What the other steps make of sizes a hand left is not what is tried here:
            // a desk they cut on goes no further.
            if kind != Step::Resize && steps.contains(&Step::Resize) {
                if cutting.is_empty() {
                    continue;
                }
                break;
            }
            if !cutting.is_empty()
                || !unglued.is_empty()
                || !hiding.is_empty()
                || !torn.is_empty()
                || !resized.is_empty()
                || !pc_hidden.is_empty()
            {
                failures.push(format!(
                    "{ppd:?} case {case} {first:?}: {done:?}: cut {cutting:?}, glued apart \
                     {unglued:?}, hidden (by, share, meeting) {hiding:?}, torn {torn:?}, \
                     resized {resized:?}, the PC's hidden {pc_hidden:?}"
                ));
                if std::env::var_os("PROSTIR_CUT_DEBUG").is_some() {
                    for (n, p) in &desk.sim.world.placements {
                        eprintln!("{n} {p:?} h {}", desk.height(n.id.0, p));
                    }
                }
                break;
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The magnet never joins a monitor to its neighbour through a third one, nor in front
/// of or behind one.
#[test]
fn the_magnet_cuts_into_nothing() {
    holds_through(&[Step::Drop], 300);
}

/// Groups carried by their anchors and single monitors carried out of them, round the
/// eye, nearer and further, let go with the magnet, and monitors dropped next to others
/// (step 8.5), on many desks, with wide monitors, and at 25 and 20 pixels a degree: none
/// cuts into another, none hides another it did not, and every group keeps its seams.
#[test]
fn groups_carried_keep_their_seams_on_many_desks() {
    for ppd in [None, Some(25.0), Some(20.0)] {
        holds_through_on(ppd, &SIZES, &[Step::Carry, Step::Drop], 500);
        holds_through_on(ppd, &WIDE, &[Step::Carry, Step::Drop], 200);
    }
    // On a wall, and lying down (overhead), groups carried the same.
    for preset in [Step::Wall, Step::Overhead] {
        holds_through(&[preset, Step::Carry, Step::Carry], 200);
    }
}

/// "One monitor" takes the monitor alone, the anchor of a row (the main monitor) too:
/// carried round the eye and let go with the magnet, or dropped next to another, on many
/// desks (rows, stacks, wide monitors, the PC's own displays shown, a wall, lying
/// down, and a headset of 25 pixels a degree), no other monitor moves at all, the rest of
/// its row stays, and none cuts into another or hides one it did not.
#[test]
fn one_monitor_taken_alone_moves_nothing_else_on_many_desks() {
    for ppd in [None, Some(25.0)] {
        holds_through_on(ppd, &SIZES, &[Step::CarryOne, Step::DropOne], 500);
        holds_through_on(ppd, &WIDE, &[Step::CarryOne, Step::DropOne], 200);
    }
    holds_through(&[Step::PcDisplays, Step::CarryOne, Step::DropOne], 300);
    // Mixed with the row's way: the one takes none of the other's choices along.
    holds_through(
        &[Step::Carry, Step::CarryOne, Step::Drop, Step::DropOne],
        300,
    );
    for preset in [Step::Wall, Step::Overhead] {
        holds_through(&[preset, Step::CarryOne, Step::CarryOne], 200);
    }
}

/// "All together" carries the whole arrangement as one piece, so nothing in it cuts into
/// another: monitors and the PC's own displays, on many desks, round the eye, nearer and
/// further, as the others are not touched by anything else.
#[test]
fn all_together_cuts_into_nothing_on_many_desks() {
    holds_through(&[Step::CarryAll], 300);
    holds_through(&[Step::CarryAll, Step::PcDisplays], 200);
}

/// Monitors arriving one by one each go next to the others, and none goes through
/// another: here an ultrawide under a small one, which would reach into the one turned
/// beside it (seen just apart, but nearer the eye).
#[test]
fn a_new_monitor_never_goes_through_another() {
    let trial = Trial::new(&[(1920, 1080), (2560, 1440), (3440, 1440)]);
    assert_eq!(trial.cutting(), []);
}

/// Two 3840x2160 and a 5120x1440 arriving one by one: the wide one is seen behind
/// neither. Before, near the eye their corners were too far round it to be projected
/// together, and the angular rectangles of their corners missed the middles of their
/// edges, seen further out: each hid 12 % of it.
#[test]
fn a_wide_monitor_arriving_near_the_eye_hides_nothing() {
    let trial = Trial::of(&[(3840, 2160), (3840, 2160), (5120, 1440)], &WIDE);
    assert_eq!(trial.cutting(), []);
    assert_eq!(trial.hiding(), []);
}

/// Each step on its own, from desks laid out as their pictures come.
#[test]
fn each_arrangement_step_cuts_into_nothing() {
    for step in [
        Step::Add,
        Step::AddTwice,
        Step::Swap,
        Step::Refit,
        Step::LineUp,
        Step::PcDisplays,
    ] {
        holds_through(&[step], 300);
    }
}

/// [`each_arrangement_step_cuts_into_nothing`] and with wide monitors, on a headset of
/// 25 pixels a degree: the monitors made 1:1 or as large as fits, new ones beside them
/// at their own size.
#[test]
fn each_step_at_one_to_one_cuts_into_nothing() {
    for step in [
        Step::Drop,
        Step::Add,
        Step::AddTwice,
        Step::Swap,
        Step::Refit,
        Step::LineUp,
        Step::PcDisplays,
    ] {
        holds_through_on(Some(25.0), &SIZES, &[step], 150);
        holds_through_on(Some(25.0), &WIDE, &[step], 100);
    }
}

/// The magnet on many more desks, of the standard size and made 1:1 on headsets of 25
/// and 20 pixels a degree: never a monitor folded over another (two hung from one edge
/// to the same side), nor through one, nor seen over or behind one.
#[test]
fn the_magnet_cuts_into_nothing_on_many_desks() {
    for ppd in [None, Some(25.0), Some(20.0)] {
        holds_through_on(ppd, &SIZES, &[Step::Drop], 1500);
        holds_through_on(ppd, &WIDE, &[Step::Drop], 600);
    }
}

/// The magnet on a wall, with the PC's own displays hanging tilted under the monitors
/// (one monitor taken alone, or the row). Not yet: on one desk of 300 a monitor carried
/// earlier half a metre in front of the wall and over one of the PC's displays (which a
/// hand had moved, so it stays), let go with no neighbour near enough to stick to,
/// hides 55 % of it.
#[test]
#[ignore = "known: a monitor let go well off the wall, over one of the PC's displays a hand put"]
fn the_magnet_on_a_wall_with_the_pcs_displays_cuts_into_nothing() {
    holds_through(
        &[Step::Wall, Step::PcDisplays, Step::Drop, Step::DropOne],
        300,
    );
}

/// A monitor swapped or grown next to the PC's own displays: they move as one group,
/// still glued, and nothing cuts.
#[test]
fn the_pcs_displays_move_as_one_group() {
    holds_through(&[Step::Swap, Step::Refit, Step::PcDisplays], 300);
}

/// Everything that changes the arrangement, in any order. No cuts any more on these
/// desks (step 8.5: "Line up" on the cone, and no seam closed through the row before).
#[test]
fn no_arrangement_step_cuts_one_display_into_another() {
    holds_through(
        &[
            Step::Drop,
            Step::Add,
            Step::AddTwice,
            Step::Swap,
            Step::Refit,
            Step::LineUp,
            Step::PcDisplays,
        ],
        300,
    );
}

/// The desk CI found (25 pixels a degree: 1920x1080, two 5120x1440 and a 2560x1440
/// laid out "1:1"): "Line up" put the first two into each other. It straightens a row
/// on its cone now, and never closes a seam with a row through the one before it
/// (`prostir_layout::tidy`).
#[test]
fn line_up_of_two_wide_ones_at_one_to_one_cuts_nothing() {
    let mut desk = Trial::of_on(
        &[(1920, 1080), (5120, 1440), (2560, 1440), (5120, 1440)],
        &SIZES,
        Some(25.0),
    );
    assert_eq!(desk.cutting(), [], "laid out");
    desk.line_up();
    desk.sim.after(1000);
    assert_eq!(desk.cutting(), [], "lined up");
    desk.line_up();
    desk.sim.after(1000);
    assert_eq!(desk.cutting(), [], "lined up again");
}

/// The same desk as laid out with another machine's libm (Ubuntu 24.04's glibc: the
/// last bits of a sine differ, and the 2560x1440 and the second 5120x1440 go into rows
/// above): "Line up" put the row of the first two behind the user, facing away, and the
/// 2560x1440 brought into view into them. A row's directions round the axis follow its
/// order now (`prostir_layout::tidy`), so it stays in front.
#[test]
fn line_up_of_a_wide_pair_keeps_it_in_front() {
    let mut desk = Trial::of_on(
        &[(1920, 1080), (5120, 1440), (2560, 1440), (5120, 1440)],
        &SIZES,
        Some(25.0),
    );
    let laid: [([f32; 3], [f32; 4]); 4] = [
        (
            [0.79133916, -0.08, -0.45687988],
            [0.0, -0.5, 0.0, 0.8660254],
        ),
        (
            [-0.24443188, -0.08, 0.49741372],
            [0.0, 0.97403574, 0.0, 0.2263943],
        ),
        ([0.0, 1.8562664, -0.8202252], [0.0, 0.0, 0.0, 1.0]),
        (
            [-0.30855715, 0.45951003, -0.46039137],
            [0.0, 0.29095465, 0.0, 0.95673686],
        ),
    ];
    for (n, p) in &mut desk.sim.world.placements {
        let (position, rotation) = laid[n.id.0 as usize - 1];
        p.position = Vec3::from_array(position);
        p.rotation = Quat::from_array(rotation);
    }
    assert_eq!(desk.cutting(), [], "laid out");
    for again in [false, true] {
        desk.line_up();
        desk.sim.after(1000);
        assert_eq!(desk.cutting(), [], "lined up (again: {again})");
        for (n, p) in &desk.sim.world.placements {
            assert!(p.normal().dot(-p.position) > 0.0, "{n} faces away: {p:?}");
        }
    }
}

/// Each step on its own with monitors far wider than the circle (5120x1440) among
/// them: nothing cuts, and the PC's own displays stay glued.
#[test]
fn each_step_with_wide_monitors_cuts_into_nothing() {
    for step in [
        Step::Add,
        Step::AddTwice,
        Step::Swap,
        Step::Refit,
        Step::LineUp,
        Step::PcDisplays,
    ] {
        holds_through_with(&WIDE, &[step], 300);
    }
}

/// A 5120x1440 monitor added to two or three 1920x1080 and 2560x1440 ones (the PC's own
/// displays shown under them on some desks): it goes into the row, in view, and so does
/// every other; "Line up" leaves none out of view, and so does the preset. Nothing cuts
/// and the PC's own displays stay glued all the while.
#[test]
fn a_wide_monitor_added_is_in_view() {
    const SMALL: [(u32, u32); 2] = [(1920, 1080), (2560, 1440)];
    let mut rng = Lcg(7);
    let mut failures = Vec::new();
    for case in 0..200 {
        let n = 2 + rng.below(2);
        let first: Vec<(u32, u32)> = (0..n).map(|_| SMALL[rng.below(SMALL.len())]).collect();
        let mut desk = Trial::of(&first, &[(5120, 1440)]);
        let mut done = vec!["laid out".to_owned()];
        if rng.below(3) == 0 {
            done.extend(desk.show_pc_displays(&mut rng));
            desk.sim.after(1000);
        }
        let mut check = |desk: &mut Trial, step: Option<String>, alone: bool| {
            done.extend(step);
            desk.sim.after(1000);
            let (cutting, unglued, unseen) =
                (desk.cutting(), desk.unglued(), desk.out_of_view(alone));
            let fine = cutting.is_empty() && unglued.is_empty() && unseen.is_empty();
            if !fine {
                failures.push(format!(
                    "case {case} {first:?}: {done:?}: cut {cutting:?}, glued apart {unglued:?}, \
                     out of view {unseen:?}"
                ));
            }
            fine
        };
        let step = desk.add(&mut rng, false);
        if !check(&mut desk, step, false) {
            continue;
        }
        let step = desk.line_up();
        if !check(&mut desk, step, true) {
            continue;
        }
        let sim = &mut desk.sim;
        sim.world.preset_chosen(&sim.s, sim.now);
        check(&mut desk, Some("preset".into()), false);
    }
    assert!(
        failures.is_empty(),
        "{} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Common sizes: full HD, QHD, ultrawide, 4K, super ultrawide, a portrait QHD and a
/// laptop's 2880x1800 lid.
const COMMON: [(u32, u32); 7] = [
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
    (5120, 1440),
    (1440, 2560),
    (2880, 1800),
];

/// Desks of one to four monitors of common sizes (the same every run), the laptop's
/// 2880x1800 lid among them, laid out by each preset: every monitor is in view, and so
/// after "Line up" then, and nothing cuts.
#[test]
fn presets_and_line_up_leave_nothing_out_of_view() {
    presets_and_line_up_on(None);
}

/// [`presets_and_line_up_leave_nothing_out_of_view`] on headsets of 25 and 20 pixels a
/// degree, the
/// monitors made 1:1 or as large as fits.
#[test]
fn presets_at_one_to_one_and_line_up_leave_nothing_out_of_view() {
    presets_and_line_up_on(Some(25.0));
    presets_and_line_up_on(Some(20.0));
}

/// The desks of [`presets_and_line_up_leave_nothing_out_of_view`] on a headset of `ppd`
/// pixels per degree.
fn presets_and_line_up_on(ppd: Option<f32>) {
    let mut rng = Lcg(11);
    let mut failures = Vec::new();
    for preset in [Preset::Arc, Preset::Overhead, Preset::Wall] {
        for case in 0..150 {
            let n = 1 + rng.below(4);
            let first: Vec<(u32, u32)> = (0..n).map(|_| COMMON[rng.below(COMMON.len())]).collect();
            let mut desk = Trial::of_on(&first, &COMMON, ppd);
            let mut check = |desk: &mut Trial, what: &str| {
                desk.sim.after(1000);
                let (cutting, unseen) = (desk.cutting(), desk.out_of_view(false));
                if !cutting.is_empty() || !unseen.is_empty() {
                    failures.push(format!(
                        "{ppd:?} {preset:?} case {case} {first:?}: {what}: cut {cutting:?}, out \
                         of view {unseen:?}"
                    ));
                }
            };
            let sim = &mut desk.sim;
            sim.s.preset = preset;
            sim.world.preset_chosen(&sim.s, sim.now);
            check(&mut desk, "preset");
            desk.line_up();
            check(&mut desk, "line up");
        }
    }
    assert!(
        failures.is_empty(),
        "{} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Desks of five to seven monitors of common sizes (the same every run) laid out by each
/// preset, then a monitor added: a monitor in view stays in view (one pushed aside along
/// the row lifts nothing out of view for long: the whole goes further away), and
/// nothing cuts.
#[test]
fn an_add_lifts_nothing_out_of_view() {
    an_add_on(None);
}

/// [`an_add_lifts_nothing_out_of_view`] on a headset of 25 pixels a degree, the
/// monitors made 1:1 or as large
/// as fits, the new one at its own 1:1 size beside them.
#[test]
fn an_add_at_one_to_one_lifts_nothing_out_of_view() {
    an_add_on(Some(25.0));
}

/// The desks of [`an_add_lifts_nothing_out_of_view`] on a headset of `ppd` pixels per
/// degree.
fn an_add_on(ppd: Option<f32>) {
    let mut rng = Lcg(17);
    let mut failures = Vec::new();
    for preset in [Preset::Arc, Preset::Overhead, Preset::Wall] {
        for case in 0..60 {
            let n = 5 + rng.below(3);
            let first: Vec<(u32, u32)> = (0..n).map(|_| COMMON[rng.below(COMMON.len())]).collect();
            let mut desk = Trial::of_on(&first, &COMMON, ppd);
            let sim = &mut desk.sim;
            sim.s.preset = preset;
            sim.world.preset_chosen(&sim.s, sim.now);
            desk.sim.after(1000);
            let out = desk.out_of_view(false);
            let before: Vec<u32> = desk
                .monitors()
                .into_iter()
                .filter(|n| !out.contains(n))
                .collect();
            let added = desk.add(&mut rng, false);
            desk.sim.after(1000);
            let now = desk.out_of_view(false);
            let lost: Vec<u32> = before.into_iter().filter(|n| now.contains(n)).collect();
            let cutting = desk.cutting();
            if !lost.is_empty() || !cutting.is_empty() {
                failures.push(format!(
                    "{preset:?} case {case} {first:?}, {added:?}: out of view now {lost:?}, cut \
                     {cutting:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Desks of four to seven monitors of common sizes (the same every run) laid out by
/// each preset, then brought nearer (a fifth of the radius: rows over the main one come
/// out of view) and lined up: taken further away again to bring them into view, every
/// seam seen closed (to a few pixels) stays closed, and nothing cuts that did not.
#[test]
fn further_into_view_opens_no_seam() {
    const MEETING: f32 = 1.5e-3;
    const OPEN: f32 = 5e-4;
    let mut rng = Lcg(23);
    let mut failures = Vec::new();
    let mut moved = 0;
    for preset in [Preset::Arc, Preset::Overhead, Preset::Wall] {
        for case in 0..200 {
            let n = 4 + rng.below(4);
            let first: Vec<(u32, u32)> = (0..n).map(|_| COMMON[rng.below(COMMON.len())]).collect();
            let mut desk = Trial::of(&first, &COMMON);
            let sim = &mut desk.sim;
            sim.s.preset = preset;
            sim.world.preset_chosen(&sim.s, sim.now);
            let world = &mut sim.world;
            let frame = layout::frame(world.center, world.tilt);
            for p in world.placements.values_mut() {
                *p = layout::further(*p, &frame, 0.8, preset == Preset::Wall);
            }
            world.radius *= 0.8;
            let glued = world.line_up_rows(&sim.s);
            let at = (world.center, world.tilt);
            let laid = world.sizes.clone();
            let meeting = layout::meeting_pairs(&world.placements, &laid, at, MEETING);
            let was = layout::seam_gaps(&world.placements, &laid, at, &meeting);
            let radius = world.radius;
            let cut_before = desk.cutting();
            let sim = &mut desk.sim;
            let world = &mut sim.world;
            world.further_into_view(&sim.s, &glued);
            if world.radius != radius {
                moved += 1;
            }
            let now = layout::seam_gaps(&world.placements, &laid, at, &meeting);
            let opened: Vec<(u32, u32, f32)> = meeting
                .iter()
                .zip(was.iter().zip(&now))
                .filter_map(|(pair, gaps)| match gaps {
                    (Some(was), Some(now)) if now - was > OPEN => {
                        Some((pair.0.id.0, pair.1.id.0, now - was))
                    }
                    (Some(_), None) => Some((pair.0.id.0, pair.1.id.0, f32::NAN)),
                    _ => None,
                })
                .collect();
            desk.sim.after(1000);
            let cutting: Vec<(u32, u32)> = desk
                .cutting()
                .into_iter()
                .filter(|c| !cut_before.contains(c))
                .collect();
            if !opened.is_empty() || !cutting.is_empty() {
                failures.push(format!(
                    "{preset:?} case {case} {first:?}: opened {opened:?}, cut {cutting:?}"
                ));
            }
        }
    }
    assert!(moved > 20, "taken further away on {moved} desks only");
    assert!(
        failures.is_empty(),
        "{} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// One of the owner's desks of 2026-11-25: 3440x1440, 3440x1440, 2560x1440 and
/// 1920x1080 on an arc, a 3840x2160 added. It goes into the row, which makes room; that
/// lifted the row over it out of view. Now the whole goes a little further away: every
/// monitor in view, nothing cuts.
#[test]
fn an_add_into_the_row_leaves_the_row_over_it_in_view() {
    let mut desk = Trial::of(
        &[(3440, 1440), (3440, 1440), (2560, 1440), (1920, 1080)],
        &[(3840, 2160)],
    );
    let sim = &mut desk.sim;
    sim.world.preset_chosen(&sim.s, sim.now);
    desk.sim.after(1000);
    assert_eq!(
        desk.out_of_view(false),
        Vec::<u32>::new(),
        "in view as laid out"
    );
    desk.add(&mut Lcg(1), false);
    desk.sim.after(1000);
    assert_eq!(
        desk.out_of_view(false),
        Vec::<u32>::new(),
        "in view with it"
    );
    assert_eq!(desk.cutting(), []);
}

/// The owner's desk of 2026-12 (build 3c046fd): a portrait monitor in the middle of a
/// row goes, which leaves two equal ones side by side (with or without "Line up") over
/// the picture of one of the PC's own displays; one of the two is enlarged with both
/// hands, held by its middle or so that it goes along with the hand a little. Nothing
/// cuts into anything at any step, nor once let go, with the magnet on and off; and it
/// does grow.
#[test]
fn enlarged_after_the_middle_one_is_gone_it_cuts_into_nothing() {
    for (lined, magnet, drift) in [
        (true, false, 0.0),
        (false, false, 0.0),
        (true, true, 0.0),
        (true, true, 0.1),
        (false, true, 0.1),
    ] {
        for id in [1, 3] {
            let case = format!("{id}, lined up {lined}, magnet {magnet}, drift {drift}");
            let mut desk = Trial::new(&[(2560, 1440), (1440, 2560), (2560, 1440)]);
            desk.sim.world.set_bounds(wide_bounds());
            let rect = [0, 0, 1920, 1080];
            desk.list.push(pc_display(101, (1920, 1080), rect));
            desk.sim.list(desk.list.clone());
            desk.sim.stream(101, (1920, 1080));
            desk.sim.after(1000);
            desk.sim.world.stream_ended(k(2));
            desk.list.retain(|d| d.id.0 != 2);
            desk.sim.list(desk.list.clone());
            if lined {
                desk.line_up();
            }
            desk.sim.after(1000);
            assert_eq!(desk.cutting(), [], "{case}: before");
            desk.sim.s.magnet = magnet;
            let eye = desk.sim.head.0;
            let thing = Thing::Display(k(id));
            let from = desk.sim.world.hold_any(thing, &desk.sim.s).expect("taken");
            let start = desk.sim.world.resize_start(k(id)).expect("resized");
            for i in 1..=20 {
                let t = i as f32 / 20.0;
                let sim = &mut desk.sim;
                sim.world.resize(&sim.s, start * (1.0 + 0.8 * t), eye);
                // The first hand still holds it, and turns it round the eye to face it.
                let turn = Quat::from_rotation_y(-drift * t);
                let mut p = sim.world.place(thing).expect("placed");
                p.position = turn * (from.position - eye) + eye;
                p.rotation = layout::facing(p.position, eye);
                sim.world.drag(&sim.s, thing, p, eye);
                assert_eq!(desk.cutting(), [], "{case}: step {i}");
            }
            desk.sim.world.resize_end();
            assert_eq!(desk.cutting(), [], "{case}: ended");
            desk.sim.world.let_go_of(thing, &desk.sim.s, desk.sim.now);
            desk.sim.after(1000);
            assert_eq!(desk.cutting(), [], "{case}: let go");
            let now = desk.sim.place(k(id)).width;
            assert!((now / start - 1.8).abs() < 0.01, "{case}: {now} of {start}");
        }
    }
}

/// A monitor resized by hand, larger and smaller, on many desks (a few rows, portrait
/// and wide monitors, around the user, on a wall and lying down, the PC's own displays
/// under them, some monitors dropped or carried by hand before): whatever is resized,
/// at every step and once let go nothing cuts into anything.
#[test]
fn a_resize_cuts_into_nothing_on_many_desks() {
    use Step::{Carry, Drop, LineUp, Overhead, PcDisplays, Resize, Wall};
    for ppd in [None, Some(25.0)] {
        holds_through_on(ppd, &SIZES, &[Resize], 150);
        holds_through_on(ppd, &SIZES, &[Resize, PcDisplays, LineUp], 150);
        holds_through_on(ppd, &WIDE, &[Resize, PcDisplays], 100);
    }
    for preset in [Wall, Overhead] {
        holds_through(&[preset, Resize, Resize, PcDisplays], 100);
    }
    holds_through(&[Resize, Drop, Carry], 150);
}

/// A monitor in a glued row of three over the picture of one of the PC's displays,
/// resized by both hands in small steps, around the user, on a wall and lying down:
/// its neighbours and the picture move as it does, with no jump; the seams of the row
/// stay closed as it grows; and back at its size everything is where it was.
#[test]
fn a_resized_monitor_pushes_its_row_and_lets_it_back() {
    for preset in [Preset::Arc, Preset::Wall, Preset::Overhead] {
        for id in 1..=3 {
            let case = format!("{preset:?}, {id}");
            let mut desk = Trial::new(&[(2560, 1440), (2560, 1440), (2560, 1440)]);
            desk.sim.world.set_bounds(wide_bounds());
            desk.list
                .push(pc_display(101, (1920, 1080), [0, 0, 1920, 1080]));
            desk.sim.list(desk.list.clone());
            desk.sim.stream(101, (1920, 1080));
            desk.sim.s.preset = preset;
            desk.sim.s.magnet = false;
            desk.sim.world.preset_chosen(&desk.sim.s, desk.sim.now);
            desk.sim.settled();
            let sim = &mut desk.sim;
            let (eye, was) = (sim.head.0, sim.places());
            sim.world
                .hold_any(Thing::Display(k(id)), &sim.s)
                .expect("taken");
            let start = sim.world.resize_start(k(id)).expect("resized");
            let steps = 100;
            let mut last = was.clone();
            for i in (0..=steps).chain((0..steps).rev()) {
                let sim = &mut desk.sim;
                let width = start * (1.0 + i as f32 / steps as f32);
                sim.world.resize(&sim.s, width, eye);
                let now = sim.places();
                assert!((now[&k(id)].width - width).abs() < 1e-5, "{case}: step {i}");
                for (other, p) in &now {
                    let moved = p.position.distance(last[other].position);
                    assert!(moved < 0.06, "{case}: step {i}: {other} jumps {moved}");
                }
                // Drawn where it goes at once: no monitor is drawn into another.
                sim.frame(0.011);
                for other in now.keys() {
                    assert!(
                        near(&sim.drawn(*other), &now[other]),
                        "{case}: step {i}: {other} drawn {:?}, goes {:?}",
                        sim.drawn(*other),
                        now[other]
                    );
                }
                assert_eq!(desk.cutting(), [], "{case}: step {i}");
                let world = &desk.sim.world;
                let frame = layout::frame(world.center, world.tilt);
                let edge = |n: u32, side: f32| {
                    let p = now[&k(n)];
                    let at =
                        frame.to_local(p.position + p.rotation * Vec3::X * side * p.width / 2.0);
                    if preset == Preset::Wall {
                        at.x
                    } else {
                        m::atan2(at.x, -at.z)
                    }
                };
                for (left, right) in [(1, 2), (2, 3)] {
                    // Still one row for Auto's scale too, however much further from
                    // the eye its edges are than its neighbours'.
                    assert!(
                        desk.sim.world.glued(k(left), k(right)),
                        "{case}: step {i}: {left} and {right} glued"
                    );
                    let gap = edge(right, -1.0) - edge(left, 1.0);
                    assert!(
                        gap.abs() < 0.004,
                        "{case}: step {i}: {left} and {right}: {gap}"
                    );
                }
                last = now;
            }
            desk.sim.world.resize_end();
            assert!(same_places(&last, &was), "{case}: back as it was");
        }
    }
}

/// "Reset" of the monitors' size puts those still here back where they stood before,
/// larger than they are now, where a monitor added since, resized by hand or come back
/// at another resolution may stand: nothing cuts into anything, at 25 pixels a degree.
#[cfg(feature = "preview")]
#[test]
fn reset_size_cuts_into_nothing_on_many_desks() {
    use crate::clarity::{Dev, MonitorSize};
    let mut rng = Lcg(5);
    let mut failures = Vec::new();
    for case in 0..200 {
        let n = 2 + rng.below(3);
        let first: Vec<(u32, u32)> = (0..n).map(|_| SIZES[rng.below(SIZES.len())]).collect();
        let mut desk = Trial::of_on(&first, &SIZES, Some(25.0));
        let mut done = Vec::new();
        if rng.below(2) == 0 {
            done.extend(desk.show_pc_displays(&mut rng));
            desk.sim.after(1000);
        }
        let sim = &mut desk.sim;
        let size = [MonitorSize::Scale85, MonitorSize::Standard][rng.below(2)];
        let dev = Dev {
            size,
            ..*sim.world.dev()
        };
        sim.world.set_dev(&sim.s, dev, sim.now);
        desk.sim.after(1000);
        // One gone (as the owner's middle one), and changes to the rest.
        let gone = desk.monitors()[rng.below(n)];
        desk.sim.world.stream_ended(k(gone));
        desk.list.retain(|d| d.id.0 != gone);
        desk.sim.list(desk.list.clone());
        for _ in 0..3 {
            done.extend(match rng.below(4) {
                0 | 1 => desk.add(&mut rng, false),
                2 => desk.resize(&mut rng),
                _ => desk.refit(&mut rng),
            });
            desk.sim.s.drag = Drag::Row;
            desk.sim.after(1000);
        }
        let sim = &mut desk.sim;
        sim.world.reset_size(&sim.s, sim.head.1, sim.now);
        desk.sim.after(1000);
        let (cutting, placed) = (desk.cutting(), desk.shown_displays().len());
        if !cutting.is_empty() || placed != desk.list.len() {
            failures.push(format!(
                "case {case} {first:?} {size:?}, {gone} gone, {done:?}: cut {cutting:?}, {placed} \
                 placed"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// What a monitor not added yet would be shown at and glued to is what it is once added
/// (Auto makes it at the scale of that row), and so for the monitors there are: on many
/// desks, at the end of a row, in the middle of one that makes room, over one, the whole
/// arrangement taken further away to be in view. Asking changes nothing.
#[test]
fn a_monitor_not_added_yet_is_known_as_it_will_be() {
    let mut rng = Lcg(3);
    let (mut beside, mut wrong) = (0, Vec::new());
    for case in 0..200 {
        let sizes = [&SIZES[..], &WIDE[..]][rng.below(2)];
        let n = 1 + rng.below(3);
        let first: Vec<(u32, u32)> = (0..n).map(|_| sizes[rng.below(sizes.len())]).collect();
        let mut desk = Trial::of_on(&first, &SIZES, Some(25.0));
        let size = sizes[rng.below(sizes.len())];
        let sim = &mut desk.sim;
        let before = (sim.places(), sim.world.radius, sim.world.sizes.clone());
        let known = sim
            .world
            .if_added(size, sim.head.1, &sim.s)
            .expect("the headset's pixels are known");
        assert!(before == (sim.places(), sim.world.radius, sim.world.sizes.clone()));
        // The PC lists its monitors in the rows it was told, the new one last.
        let line: Vec<u32> = sim.world.monitors().iter().map(|m| m.0.id.0).collect();
        desk.list
            .sort_by_key(|d| line.iter().position(|n| *n == d.id.0));
        desk.list.push(monitor(9, size));
        desk.sim.list(desk.list.clone());
        desk.sim.stream(9, size);
        desk.sim.settled();
        let world = &desk.sim.world;
        let is = IfAdded {
            p: world.shown_scale(k(9)).expect("shown"),
            others: world
                .monitors()
                .iter()
                .filter(|m| m.0 != k(9))
                .map(|m| (m.0, world.shown_scale(m.0).expect("shown")))
                .collect(),
            glued: world
                .monitors()
                .iter()
                .map(|m| m.0)
                .filter(|o| *o != k(9) && world.glued(*o, k(9)))
                .collect(),
        };
        beside += usize::from(!is.glued.is_empty());
        let alike = |a: f32, b: f32| (a - b).abs() < 1e-3;
        // As the list has them, whose order may be another with the new one in it.
        let mut now = (known.glued.clone(), is.glued.clone());
        now.0.sort_unstable();
        now.1.sort_unstable();
        let others = known.others.iter().all(|(k, p)| {
            let there = is.others.iter().find(|o| o.0 == *k);
            there.is_some_and(|o| alike(o.1, *p))
        });
        let count = known.others.len() == is.others.len();
        if now.0 != now.1 || !alike(known.p, is.p) || !others || !count {
            wrong.push(format!(
                "case {case} {first:?}, {size:?}: {known:?}, is {is:?}"
            ));
        }
    }
    assert!(beside > 50, "glued on {beside} desks only");
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// What [`pcs_seen_whole`] found: how many desks, and on which the monitors hid one of
/// the PC's own displays from the eye, and by more than [`HIDDEN`] from an eye leaning
/// 10 cm away, each with the most of one hidden on it (from the eye; with no room for
/// them too: a desk with no room is a desk where they are hidden).
struct SeenWhole {
    desks: usize,
    center: Vec<(f32, String)>,
    leaning: Vec<String>,
    /// Desks whose monitors alone, as first laid out, reach round more than 100° (150°),
    /// or come nearer the eye than 0.6 m.
    wide: usize,
    wider: usize,
    near: usize,
}

impl SeenWhole {
    /// The desks hidden from the eye, the median of the most hidden on each, how many
    /// more than half, how many wholly.
    fn shares(&self) -> Vec<f32> {
        let mut shares: Vec<f32> = self.center.iter().map(|c| c.0).collect();
        shares.sort_by(f32::total_cmp);
        shares
    }

    /// The median of the most hidden on each desk hidden from the eye.
    fn median(&self) -> f32 {
        let shares = self.shares();
        shares.get(shares.len() / 2).copied().unwrap_or(0.0)
    }

    fn summary(&self) -> String {
        let shares = self.shares();
        let median = self.median();
        format!(
            "hidden from the eye on {} of {} desks (median {:.0} %, over half on {}, \
             wholly on {}), over 3 % leaning on {}",
            shares.len(),
            self.desks,
            median * 100.0,
            shares.iter().filter(|s| **s > 0.5).count(),
            shares.iter().filter(|s| **s >= 0.999).count(),
            self.leaning.len()
        )
    }
}

/// How far round the monitors of `desk` reach as seen from the eye (radians), and how
/// near the eye the nearest comes (metres).
fn monitors_reach(desk: &Trial) -> (f32, f32) {
    let world = &desk.sim.world;
    let frame = layout::frame(world.center, world.tilt);
    let (mut lo, mut hi, mut nearest) = (f32::MAX, f32::MIN, f32::MAX);
    for n in desk.monitors() {
        let Some(p) = world.placement(k(n)) else {
            continue;
        };
        let h = desk.height(n, p);
        for c in p.corners(h) {
            let l = frame.to_local(c);
            let yaw = m::atan2(l.x, -l.z);
            (lo, hi) = (lo.min(yaw), hi.max(yaw));
        }
        nearest = nearest.min(layout::nearest(p, h, frame.eye));
    }
    (hi - lo, nearest)
}

/// `cases` random desks (the same every run), the PC's own displays shown on each in
/// many ways first, then six random steps of `steps`, the streams that come later
/// coming in between: after each, whether the monitors hide them (see
/// [`Trial::pc_hidden`]). The search for room takes `limits`.
fn pcs_seen_whole(steps: &[Step], cases: usize, limits: layout::Limits) -> SeenWhole {
    let mut rng = Lcg(7);
    let mut out = SeenWhole {
        desks: cases,
        center: Vec::new(),
        leaning: Vec::new(),
        wide: 0,
        wider: 0,
        near: 0,
    };
    for case in 0..cases {
        let n = 2 + rng.below(3);
        let first: Vec<(u32, u32)> = (0..n).map(|_| SIZES[rng.below(SIZES.len())]).collect();
        let mut desk = Trial::new(&first);
        desk.sim.world.pc_limits = limits;
        let (reach, nearest) = monitors_reach(&desk);
        out.wide += usize::from(reach > 100f32.to_radians());
        out.wider += usize::from(reach > 150f32.to_radians());
        out.near += usize::from(nearest < 0.6);
        let mut done = Vec::new();
        let (mut center, mut leaning) = (None::<(f32, String)>, false);
        for i in 0..7 {
            let kind = if i == 0 {
                Step::PcShown
            } else {
                steps[rng.below(steps.len())]
            };
            if i > 0
                && let Some(late) = desk.late_streams(&mut rng)
            {
                desk.sim.after(300);
                done.push(late);
            }
            let step = match kind {
                Step::PcShown => desk.show_pc_displays_varied(&mut rng),
                Step::Toggle => desk.toggle(&mut rng),
                Step::Cinema => desk.cinema_and_back(&mut rng),
                Step::Curve => desk.curve(&mut rng),
                Step::Floor => desk.floor(&mut rng),
                Step::Add => desk.add(&mut rng, false),
                Step::Swap => desk.swap(&mut rng),
                Step::Refit => desk.refit(&mut rng),
                Step::LineUp => desk.line_up(),
                Step::Carry => desk.carry(&mut rng, Drag::Row),
                Step::Wall => desk.preset(Preset::Wall),
                Step::Overhead => desk.preset(Preset::Overhead),
                other => unreachable!("not a step here: {other:?}"),
            };
            let Some(step) = step else { continue };
            desk.sim.after(1000);
            done.push(step);
            let (c, l) = desk.pc_hidden();
            if let Some(most) = c.iter().map(|h| h.2).reduce(f32::max)
                && center.as_ref().is_none_or(|c| most > c.0)
            {
                center = Some((
                    most,
                    format!("case {case} {first:?}: {done:?}: hidden {c:?}"),
                ));
            }
            if !l.is_empty() && !leaning {
                leaning = true;
                out.leaning
                    .push(format!("case {case} {first:?}: {done:?}: hidden {l:?}"));
            }
        }
        out.center.extend(center);
    }
    out
}

/// The steps the PC's displays are seen whole through.
const SEEN_STEPS: [Step; 11] = [
    Step::Toggle,
    Step::Cinema,
    Step::Curve,
    Step::Floor,
    Step::Add,
    Step::Swap,
    Step::Refit,
    Step::LineUp,
    Step::Carry,
    Step::Wall,
    Step::Overhead,
];

/// The PC's own displays are seen whole on many desks, shown in many ways and through
/// what changes the arrangement: no monitor hides any bit of one from the eye, nor more
/// than 3 % from an eye leaning 10 cm away (plans/pc-display-placement.md), but on the
/// desks with no room for them within 60° and 1.5 m under the eyes, counted: no more
/// of those than now (35 of 200, 37 leaning, the most hidden on each 14 % in the
/// median), mostly desks whose monitors reach round further than the eye sees.
#[test]
fn the_pcs_displays_are_seen_whole_on_many_desks() {
    let seen = pcs_seen_whole(&SEEN_STEPS, 200, layout::Limits::default());
    eprintln!("{}", seen.summary());
    let all = |v: &[String]| v.join("\n");
    let center: Vec<String> = seen.center.iter().map(|c| c.1.clone()).collect();
    assert!(
        seen.center.len() <= 35 && seen.leaning.len() <= 37 && seen.median() <= 0.15,
        "{}:\n{}\nleaning:\n{}",
        seen.summary(),
        all(&center),
        all(&seen.leaning)
    );
}

/// What other rules would leave of it, measured for the owner to choose (run by hand:
/// `cargo test -p prostir-client --lib what_other_limits_leave -- --ignored --nocapture`).
#[test]
#[ignore = "a measure, not a check"]
fn what_other_limits_leave() {
    let rule = layout::Limits::default();
    let deg = |d: f32| d.to_radians();
    let options = [
        ("the rule: 60°, 1.5 m, 60 %", rule),
        (
            "45°, 1 m (before 2026-12-03)",
            layout::Limits {
                low: deg(45.0),
                floor_guess: 1.0,
                ..rule
            },
        ),
        (
            "55°, 1.2 m",
            layout::Limits {
                low: deg(55.0),
                floor_guess: 1.2,
                ..rule
            },
        ),
        (
            "60°, 1.5 m",
            layout::Limits {
                low: deg(60.0),
                floor_guess: 1.5,
                ..rule
            },
        ),
        (
            "70°, 2 m",
            layout::Limits {
                low: deg(70.0),
                floor_guess: 2.0,
                ..rule
            },
        ),
        (
            "smaller to 40 %",
            layout::Limits {
                smallest: 0.4,
                ..rule
            },
        ),
        (
            "sideways, beside the row",
            layout::Limits {
                sideways: true,
                ..rule
            },
        ),
        (
            "up, over the row",
            layout::Limits {
                any_up: true,
                ..rule
            },
        ),
        (
            "60°, 1.5 m, 40 %, up",
            layout::Limits {
                low: deg(60.0),
                floor_guess: 1.5,
                smallest: 0.4,
                any_up: true,
                ..rule
            },
        ),
    ];
    for (name, limits) in options {
        let seen = pcs_seen_whole(&SEEN_STEPS, 200, limits);
        eprintln!("{name}: {}", seen.summary());
        if name.starts_with("the rule") {
            eprintln!(
                "desks whose monitors reach round over 100°: {}, over 150°: {}, nearer the \
                 eye than 0.6 m: {}",
                seen.wide, seen.wider, seen.near
            );
        }
    }
}
