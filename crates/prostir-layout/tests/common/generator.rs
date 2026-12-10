//! Makers of the scenes the layout tests run on. A seeded random generator drives them
//! all, so the same failing case comes back from the same seed. The scenes are the
//! presets of the widening circle, rows built by hand on a cylinder, a hand's mischief
//! on top of those, mirror-symmetric arrangements and random desks, together with the
//! placement turns they are built from.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use glam::{Quat, Vec3};
use prostir_layout::circle::{self, Limits, OVERHEAD_PITCH, Preset, on_cylinder};
use prostir_layout::desk::{self, Boxes, Desk, Size};
use prostir_layout::m;
use prostir_layout::space::{Frame, METRES_PER_PIXEL, Monitor, PixelSize, Placement, Seen, see};
use prostir_layout::view::Room;

/// splitmix64.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// `lo..hi`.
    pub fn float(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// How many cases a property test runs, of the `full` count `plans/layout-math.md`
/// measures with: all of them with `PROSTIR_LAYOUT_FULL=1` in the environment, else a
/// fifth, so `cargo test --workspace` stays quick. The seeds are the same either way: a
/// quick run checks the first cases of a full one.
///
/// The full run: `PROSTIR_LAYOUT_FULL=1 cargo test --release -p prostir-layout -- --nocapture`
/// (`--nocapture` prints the measures).
pub fn cases(full: usize) -> usize {
    if std::env::var_os("PROSTIR_LAYOUT_FULL").is_some_and(|v| v == "1") {
        full
    } else {
        full.div_ceil(5)
    }
}

/// The stream sizes of the tests.
pub const PIXELS: [(u32, u32); 6] = [
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
    (5120, 1440),
    (1440, 2560),
];
/// The laptop screen's key.
pub const MIRROR: u8 = 100;

pub fn random_px(rng: &mut Rng) -> PixelSize {
    let (w, h) = rng.pick(&PIXELS);
    PixelSize::new(w, h)
}

/// Monitors in the room seen from a frame, and the primary.
#[derive(Debug, Clone)]
pub struct Scene {
    pub monitors: Vec<Monitor<u8>>,
    pub frame: Frame,
    pub main: Option<u8>,
}

impl Scene {
    pub fn seen(&self) -> Vec<Seen<u8>> {
        see(&self.frame, &self.monitors)
    }

    pub fn room(&self) -> Room<u8> {
        Room::new(&self.frame, &self.monitors)
    }

    /// Stream pixels: the headset's plan is in them.
    pub fn size(&self, k: u8) -> Option<Size> {
        self.monitors.iter().find(|m| m.id == k).map(|m| Size {
            w: m.px.w as i32,
            h: m.px.h as i32,
        })
    }

    pub fn get(&self, k: u8) -> Option<&Monitor<u8>> {
        self.monitors.iter().find(|m| m.id == k)
    }

    pub fn get_mut(&mut self, k: u8) -> Option<&mut Monitor<u8>> {
        self.monitors.iter_mut().find(|m| m.id == k)
    }

    /// The scene moved and turned as a whole (the frame too).
    pub fn moved(&self, turn: Quat, shift: Vec3) -> Scene {
        let around = self.frame.eye;
        let mv = |p: Vec3| around + shift + turn * (p - around);
        Scene {
            monitors: self
                .monitors
                .iter()
                .map(|m| Monitor {
                    placement: Placement {
                        position: mv(m.placement.position),
                        rotation: turn * m.placement.rotation,
                        width: m.placement.width,
                    },
                    ..*m
                })
                .collect(),
            frame: Frame {
                eye: around + shift,
                turn: turn * self.frame.turn,
            },
            main: self.main,
        }
    }

    /// Short text for a failing case.
    pub fn describe(&self) -> String {
        let mut s = String::new();
        let (yaw, pitch, _) = self.frame.turn.to_euler(glam::EulerRot::YXZ);
        let _ = writeln!(
            s,
            "frame eye {:.3?} yaw {:.1}° pitch {:.1}°, main {:?}",
            self.frame.eye,
            yaw.to_degrees(),
            pitch.to_degrees(),
            self.main
        );
        for m in &self.monitors {
            let l = self.frame.unplace(m.placement);
            let n = l.normal();
            let u = l.rotation * Vec3::Y;
            let _ = writeln!(
                s,
                "  {:>3} {}x{} at ({:.3}, {:.3}, {:.3}) m, facing ({:.3}, {:.3}, {:.3}), up ({:.3}, {:.3}, {:.3}), {:.3} m wide",
                m.id,
                m.px.w,
                m.px.h,
                l.position.x,
                l.position.y,
                l.position.z,
                n.x,
                n.y,
                n.z,
                u.x,
                u.y,
                u.z,
                l.width
            );
        }
        s
    }
}

/// A preset arrangement (the widening circle): 1 to 14 monitors, any sizes, Arc, Wall
/// or Overhead, a random primary, maybe the laptop screen, maybe curved, the whole
/// thing turned and moved anywhere in the room.
pub fn preset_scene(rng: &mut Rng) -> (Scene, Preset) {
    let (scene, preset, _) = preset_scene_curved(rng);
    (scene, preset)
}

/// [`preset_scene`] and the curve it was laid out with (a multiple of the radius).
pub fn preset_scene_curved(rng: &mut Rng) -> (Scene, Preset, Option<f32>) {
    let n = if rng.chance(70) {
        1 + rng.below(6)
    } else {
        1 + rng.below(14)
    };
    let sizes: Vec<(u8, PixelSize)> = (0..n as u8).map(|i| (i, random_px(rng))).collect();
    let preset = match rng.below(10) {
        0..6 => Preset::Arc,
        6..8 => Preset::Wall,
        _ => Preset::Overhead,
    };
    let primary = (!rng.chance(10)).then(|| rng.below(n) as u8);
    let mirror = rng.chance(40).then(|| {
        (
            MIRROR,
            rng.pick(&[
                PixelSize::new(1920, 1080),
                PixelSize::new(2880, 1800),
                PixelSize::new(2560, 1600),
            ]),
        )
    });
    let curve = match rng.below(3) {
        0 => None,
        1 => Some(2.0),
        _ => Some(1.0),
    };
    let placed = circle::arrange(preset, &sizes, primary, mirror, curve, &Limits::default());
    let mut monitors: Vec<Monitor<u8>> = sizes
        .iter()
        .chain(mirror.iter())
        .filter_map(|&(id, px)| {
            Some(Monitor {
                id,
                px,
                placement: *placed.get(&id)?,
            })
        })
        .collect();
    monitors.sort_by_key(|m| m.id);
    let frame = match preset {
        Preset::Overhead => Frame::tilted(Vec3::ZERO, 0.0, OVERHEAD_PITCH),
        _ => Frame::upright(Vec3::ZERO, 0.0),
    };
    let scene = Scene {
        monitors,
        frame,
        main: primary,
    };
    let turn = Quat::from_rotation_y(rng.float(-3.1, 3.1));
    let shift = Vec3::new(
        rng.float(-2.0, 2.0),
        rng.float(-0.5, 0.5),
        rng.float(-2.0, 2.0),
    );
    (scene.moved(turn, shift), preset, curve)
}

/// Rows built by hand on a cylinder around the eye: 1 to 3 rows of 1 to 5 monitors,
/// side by side, each offset from its neighbour by lining up (tops, middles, bottoms)
/// or on purpose (a sixth to two fifths of the shorter height, `deliberate`), every row
/// above resting on what is under it; then `noise` metres of a hand's noise on every
/// monitor. The first row made is the main one; with `below`, one more row hangs under
/// it.
pub fn rows_scene(rng: &mut Rng, deliberate: bool, noise: f32, below: bool) -> Scene {
    let k = 1 + rng.below(3);
    rows_scene_of(rng, k, None, deliberate, noise, below, false)
}

/// [`rows_scene_of`] with every row starting where the main one starts (in columns,
/// when the monitors are of one size).
pub fn rows_in_columns(rng: &mut Rng, k: usize, only: PixelSize) -> Scene {
    rows_scene_of(rng, k, Some(only), false, 0.0, false, true)
}

/// [`rows_scene`] with `k` rows (and one more under the main one with `below`), every
/// monitor of size `only` when given; with `columns`, every row starts at the same
/// azimuth as the main one. All it depends on comes in: tests running at once never
/// see each other's scenes.
pub fn rows_scene_of(
    rng: &mut Rng,
    k: usize,
    only: Option<PixelSize>,
    deliberate: bool,
    noise: f32,
    below: bool,
    columns: bool,
) -> Scene {
    let mut radius = rng.float(0.9, 1.6);
    let mut rows: Vec<Vec<(u8, PixelSize)>> = Vec::new();
    let mut id = 0u8;
    for _ in 0..k + usize::from(below) {
        let n = 1 + rng.below(5);
        rows.push(
            (0..n)
                .map(|_| {
                    id += 1;
                    (id - 1, only.unwrap_or_else(|| random_px(rng)))
                })
                .collect(),
        );
    }
    let m = METRES_PER_PIXEL;
    // Wide enough for the widest row to stay within 300°.
    for row in &rows {
        let widths: Vec<f32> = row.iter().map(|r| r.1.w as f32 * m).collect();
        let limits = Limits {
            radius,
            arc: 300f32.to_radians(),
            ..Limits::default()
        };
        radius = radius.max(circle::fit_radius(&widths, &limits));
    }
    let mut placed: BTreeMap<u8, Placement> = BTreeMap::new();
    let tops_of = |row: &[(u8, PixelSize)], rng: &mut Rng| -> Vec<f32> {
        let mut tops = vec![0.0f32];
        for i in 1..row.len() {
            let (ha, hb) = (row[i - 1].1.h as f32 * m, row[i].1.h as f32 * m);
            let shorter = ha.min(hb);
            let prev = tops[i - 1];
            let top = if deliberate && rng.chance(35) {
                let sign = if rng.chance(50) { 1.0 } else { -1.0 };
                let off = sign * rng.float(1.0 / 6.0, 0.4) * shorter;
                // Middles offset by `off`.
                prev - ha / 2.0 + hb / 2.0 + off
            } else {
                match rng.below(3) {
                    0 => prev,
                    1 => prev - ha / 2.0 + hb / 2.0,
                    _ => prev - ha + hb,
                }
            };
            tops.push(top);
        }
        tops
    };
    let lay = |row: &[(u8, PixelSize)],
               tops: &[f32],
               center: f32,
               lift: f32,
               out: &mut BTreeMap<u8, Placement>| {
        let total: f32 = row
            .iter()
            .map(|r| circle::angular_width(r.1.w as f32 * m, radius))
            .sum();
        let mut az = center - total / 2.0;
        for (i, &(id, px)) in row.iter().enumerate() {
            let (w, h) = (px.w as f32 * m, px.h as f32 * m);
            let a = circle::angular_width(w, radius);
            out.insert(
                id,
                on_cylinder(az + a / 2.0, tops[i] + lift - h / 2.0, w, radius),
            );
            az += a;
        }
    };
    // The main row, its first monitor's top at eye level.
    let main_row = rows[0].clone();
    let tops = tops_of(&main_row, rng);
    lay(&main_row, &tops, 0.0, 0.0, &mut placed);
    let azimuth = |p: &Placement| m::atan2(p.position.x, -p.position.z);
    let span = |id: u8, px: PixelSize, at: &BTreeMap<u8, Placement>| {
        let a = circle::angular_width(px.w as f32 * m, radius) / 2.0;
        let c = azimuth(&at[&id]);
        (c - a, c + a)
    };
    let mut below_ids: Vec<(u8, PixelSize)> = main_row.clone();
    let others: Vec<(Vec<(u8, PixelSize)>, f32)> = rows[1..k]
        .iter()
        .map(|r| (r.clone(), 1.0))
        .chain(below.then(|| (rows[k].clone(), -1.0)))
        .collect();
    for (row, up) in others {
        let tops = tops_of(&row, rng);
        let main_span = {
            let l = main_row
                .iter()
                .map(|&(id, px)| span(id, px, &placed).0)
                .fold(f32::INFINITY, f32::min);
            let r = main_row
                .iter()
                .map(|&(id, px)| span(id, px, &placed).1)
                .fold(f32::NEG_INFINITY, f32::max);
            (l, r)
        };
        let center = if columns {
            // Starting where the main row starts.
            let total: f32 = row
                .iter()
                .map(|r| circle::angular_width(r.1.w as f32 * m, radius))
                .sum();
            main_span.0 + total / 2.0
        } else {
            rng.float(main_span.0 * 0.6, main_span.1 * 0.6)
        };
        let mut trial = BTreeMap::new();
        lay(&row, &tops, center, 0.0, &mut trial);
        // Rest on (hang under) what it is over (under), as seen: each monitor as far as
        // it needs to be seen clear of what is under (over) it, the row by the most.
        let support: Vec<(u8, PixelSize)> = if up > 0.0 {
            below_ids.clone()
        } else {
            main_row.clone()
        };
        let flip = |p: Placement| Placement {
            position: Vec3::new(p.position.x, -p.position.y, p.position.z),
            ..p
        };
        let lower: Vec<(Placement, f32)> = support
            .iter()
            .map(|&(p, ppx)| {
                (
                    if up > 0.0 {
                        placed[&p]
                    } else {
                        flip(placed[&p])
                    },
                    ppx.h as f32 * m,
                )
            })
            .collect();
        let mut lift: Option<f32> = None;
        for &(u, upx) in &row {
            let uh = upx.h as f32 * m;
            let p = if up > 0.0 { trial[&u] } else { flip(trial[&u]) };
            if let Some(clear) = circle::clear_of(&[(p, uh)], &lower) {
                let need_lift = clear - (p.position.y - uh / 2.0);
                lift = Some(lift.map_or(need_lift, |l| l.max(need_lift)));
            }
        }
        let lift = lift.unwrap_or(0.0) * up;
        let _ = span;
        lay(&row, &tops, center, lift, &mut placed);
        if up > 0.0 {
            below_ids.extend(row.iter().copied());
        }
    }
    // A hand's noise.
    if noise > 0.0 {
        for p in placed.values_mut() {
            let r = Vec3::new(p.position.x, 0.0, p.position.z).length();
            let turn = Quat::from_rotation_y(rng.float(-noise, noise) / r);
            p.position = turn * p.position + Vec3::Y * rng.float(-noise, noise);
            p.rotation = turn * p.rotation;
        }
    }
    let monitors: Vec<Monitor<u8>> = rows
        .iter()
        .flatten()
        .map(|&(id, px)| Monitor {
            id,
            px,
            placement: placed[&id],
        })
        .collect();
    let main = Some(rows[0][rng.below(rows[0].len())].0);
    Scene {
        monitors,
        frame: Frame::upright(Vec3::ZERO, 0.0),
        main,
    }
}

/// A scene with the hand's mischief on top: nudges, a monitor hung lower or higher on
/// purpose, tilted, resized, pushed into a neighbour, sent far away, lifted into the
/// next row; the whole thing maybe lying down.
pub fn hand_scene(rng: &mut Rng) -> Scene {
    let mut scene = if rng.chance(50) {
        preset_scene(rng).0
    } else {
        let (deliberate, below) = (rng.chance(50), rng.chance(20));
        rows_scene(rng, deliberate, 0.0, below)
    };
    let n = scene.monitors.len();
    for _ in 0..1 + rng.below(3) {
        let i = rng.below(n);
        let frame = scene.frame;
        let h = scene.monitors[i].height();
        let mut p = frame.unplace(scene.monitors[i].placement);
        match rng.below(8) {
            0 => {
                p.position += Vec3::new(
                    rng.float(-0.03, 0.03),
                    rng.float(-0.03, 0.03),
                    rng.float(-0.03, 0.03),
                );
            }
            1 => p.position.y += h * rng.pick(&[0.25, -0.25, 0.33, -0.33]),
            2 => p.rotation = Quat::from_axis_angle(p.normal(), rng.float(-0.1, 0.1)) * p.rotation,
            3 => p.width *= rng.float(0.8, 1.25),
            4 => {
                let j = rng.below(n);
                let q = frame.unplace(scene.monitors[j].placement);
                p.position = p.position.lerp(q.position, 0.3);
            }
            5 => p.position *= rng.float(1.5, 2.5),
            6 => p.position.y += h,
            _ => {
                let turn = Quat::from_rotation_y(rng.float(-0.4, 0.4));
                p.position = turn * p.position;
                p.rotation = turn * p.rotation;
            }
        }
        scene.monitors[i].placement = frame.place(p);
    }
    if rng.chance(15) {
        // Lying down: everything and the frame tilted up.
        let tilt = Quat::from_rotation_x(rng.float(0.5, 1.2));
        scene = scene.moved(tilt, Vec3::ZERO);
    }
    scene
}

/// A desk of random boxes (anything, nonsense too) for the plan alone: up to 10
/// monitors in up to 4 rows at random scales, maybe a laptop screen, other displays and
/// window panels.
pub fn random_desk(rng: &mut Rng) -> (Desk<u8>, Boxes<u8>, BTreeMap<u8, Size>) {
    let n = 1 + rng.below(10);
    let mut sizes = BTreeMap::new();
    let mut rows: Vec<Vec<u8>> = vec![Vec::new(); 1 + rng.below(n.min(4))];
    let mut boxes = Vec::new();
    let logical = |rng: &mut Rng, px: PixelSize| {
        let scale = rng.pick(&[1.0f64, 1.25, 1.5, 2.0]);
        Size {
            w: (f64::from(px.w) / scale).round() as i32,
            h: (f64::from(px.h) / scale).round() as i32,
        }
    };
    for id in 0..n as u8 {
        let px = random_px(rng);
        sizes.insert(id, logical(rng, px));
        let r = rng.below(rows.len());
        rows[r].push(id);
        if !rng.chance(15) {
            let far = rng.chance(10);
            let (sx, sy) = if far {
                (100_000.0, 100_000.0)
            } else {
                (8000.0, 3000.0)
            };
            boxes.push((
                id,
                desk::SeenBox {
                    x: f64::from(rng.float(-sx, sx)),
                    y: f64::from(rng.float(-sy, sy)),
                    w: f64::from(px.w),
                    h: f64::from(px.h),
                },
                sizes[&id],
            ));
        }
    }
    let mut desk = Desk {
        rows,
        main: rng.chance(85).then(|| rng.below(n) as u8),
        ..Desk::default()
    };
    if rng.chance(50) {
        let px = rng.pick(&[PixelSize::new(1920, 1080), PixelSize::new(2880, 1800)]);
        sizes.insert(MIRROR, logical(rng, px));
        desk.under_main = Some(MIRROR);
    }
    for id in 101..101 + rng.below(3) as u8 {
        let px = random_px(rng);
        sizes.insert(id, logical(rng, px));
        desk.bottom.push(id);
    }
    for id in 10..10 + rng.below(3) as u8 {
        sizes.insert(
            id,
            Size {
                w: 320 + rng.below(1200) as i32,
                h: 200 + rng.below(900) as i32,
            },
        );
        desk.column.push(id);
    }
    (desk, Boxes::new(boxes), sizes)
}

pub fn sizes_list(sizes: &BTreeMap<u8, Size>) -> Vec<(u8, Size)> {
    sizes.iter().map(|(k, v)| (*k, *v)).collect()
}

/// `p` turned about `eye` by `turn`.
pub fn turn_about(p: &Placement, eye: Vec3, turn: Quat) -> Placement {
    Placement {
        position: eye + turn * (p.position - eye),
        rotation: (turn * p.rotation).normalize(),
        width: p.width,
    }
}

/// The mirror image of `p` about the plane x = 0 (in the coordinates it is given in):
/// its left and right swap, so its right edge points the mirrored way back.
pub fn mirror(p: &Placement) -> Placement {
    let m = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
    let right = -m(p.rotation * Vec3::X);
    let up = m(p.rotation * Vec3::Y);
    let face = m(p.rotation * Vec3::Z);
    Placement {
        position: m(p.position),
        rotation: Quat::from_mat3(&glam::Mat3::from_cols(right, up, face)).normalize(),
        width: p.width,
    }
}

/// A mirror-symmetric arrangement about a vertical plane through the eye, and its
/// mirror pairs (a monitor on the plane is its own): a row side by side on a circle
/// around the eye with sizes mirrored about the middle (a monitor on the plane or
/// none), maybe one more on the plane over it, the primary on the plane or none; each
/// monitor of the right half nudged, turned and tilted by hand and its partner the
/// mirror image; then the whole turned by any yaw about the eye. The plane is the
/// frame's x = 0 turned by the returned yaw.
pub fn symmetric_scene(rng: &mut Rng) -> (Scene, Vec<(u8, u8)>, f32) {
    let radius = rng.float(1.0, 1.6);
    let middle = rng.chance(60);
    let angle =
        |px: PixelSize| 2.0 * m::asin((px.w as f32 * METRES_PER_PIXEL / 2.0 / radius).min(0.95));
    let centre = random_px(rng);
    // The right half, out from the middle while it stays within 150°.
    let mut right_half: Vec<PixelSize> = Vec::new();
    let mut at = if middle { angle(centre) / 2.0 } else { 0.0 };
    for _ in 0..1 + rng.below(3) {
        let px = random_px(rng);
        if at + angle(px) > 150f32.to_radians() {
            break;
        }
        at += angle(px);
        right_half.push(px);
    }
    if right_half.is_empty() {
        right_half.push(PixelSize::new(1920, 1080));
    }
    let half = right_half.len();
    let mut px: Vec<PixelSize> = right_half.iter().rev().copied().collect();
    if middle {
        px.push(centre);
    }
    px.extend(right_half.iter().copied());
    let n = px.len();
    // The circle wide enough for its widest monitor (half of it within 0.95 of the
    // radius, as `angle` takes it): a monitor wider than the circle's diameter has no
    // place on it, and `on_cylinder` would give it a NaN position, whose sign differs
    // from one CPU to another. The radius drawn above stays for every choice that draws
    // from `rng`, so the scenes that fit already are the same as before.
    let drawn = radius;
    let widest = px.iter().map(|p| p.w).max().unwrap_or(0) as f32 * METRES_PER_PIXEL;
    let radius = radius.max(widest / 2.0 / 0.95);
    let angle =
        |px: PixelSize| 2.0 * m::asin((px.w as f32 * METRES_PER_PIXEL / 2.0 / radius).min(0.95));
    let mut monitors: Vec<(u8, PixelSize)> =
        px.iter().enumerate().map(|(i, &p)| (i as u8, p)).collect();
    let y = -0.08;
    let mut local: BTreeMap<u8, Placement> = BTreeMap::new();
    let mut yaw = if middle { angle(centre) / 2.0 } else { 0.0 };
    if middle {
        local.insert(
            half as u8,
            on_cylinder(0.0, y, centre.w as f32 * METRES_PER_PIXEL, radius),
        );
    }
    for (i, &p) in right_half.iter().enumerate() {
        let id = (n - half + i) as u8;
        let a = angle(p);
        local.insert(
            id,
            on_cylinder(yaw + a / 2.0, y, p.w as f32 * METRES_PER_PIXEL, radius),
        );
        yaw += a;
    }
    let mut pairs = Vec::new();
    let over_px = random_px(rng);
    if middle && rng.chance(40) && (over_px.w as f32 * METRES_PER_PIXEL) < drawn {
        // One more over the middle one, on the plane.
        let px = over_px;
        let w = px.w as f32 * METRES_PER_PIXEL;
        let over = y
            + centre.h as f32 * METRES_PER_PIXEL / 2.0
            + w * px.aspect() / 2.0
            + rng.float(0.0, 0.1);
        let id = n as u8;
        monitors.push((id, px));
        local.insert(id, on_cylinder(0.0, over, w, radius));
        pairs.push((id, id));
    }
    let primary = middle.then_some(half as u8);
    for i in 0..n / 2 {
        let (left, right) = (i as u8, (n - 1 - i) as u8);
        pairs.push((left, right));
        let mut p = local[&right];
        if rng.chance(70) {
            p.position += Vec3::new(
                rng.float(-0.03, 0.03),
                rng.float(-0.03, 0.03),
                rng.float(-0.03, 0.03),
            );
        }
        if rng.chance(50) {
            let turn = Quat::from_euler(
                glam::EulerRot::YXZ,
                rng.float(-0.05, 0.05),
                rng.float(-0.05, 0.05),
                rng.float(-0.05, 0.05),
            );
            p.rotation = (p.rotation * turn).normalize();
        }
        local.insert(right, p);
        local.insert(left, mirror(&p));
    }
    if middle {
        pairs.push((half as u8, half as u8));
    }
    let yaw = rng.float(-3.0, 3.0);
    let frame = Frame::upright(
        Vec3::new(rng.float(-1.0, 1.0), 1.2, rng.float(-1.0, 1.0)),
        0.0,
    );
    let turn = Quat::from_rotation_y(yaw);
    let scene = Scene {
        monitors: monitors
            .iter()
            .map(|&(id, px)| Monitor {
                id,
                px,
                placement: frame.place(turn_about(&local[&id], Vec3::ZERO, turn)),
            })
            .collect(),
        frame,
        main: primary,
    };
    (scene, pairs, yaw)
}

/// One row of the arc preset (three to six monitors of any sizes, a random primary; two
/// rows when they do not fit one), in an upright frame anywhere in the room: tidy as it
/// stands.
pub fn tidy_row(rng: &mut Rng) -> Scene {
    let n = 3 + rng.below(4);
    let px: Vec<(u8, PixelSize)> = (0..n).map(|i| (i as u8, random_px(rng))).collect();
    let primary = Some(rng.below(n) as u8);
    let placed = circle::arrange(Preset::Arc, &px, primary, None, None, &Limits::default());
    let frame = Frame::upright(
        Vec3::new(rng.float(-1.0, 1.0), 1.2, rng.float(-1.0, 1.0)),
        rng.float(-3.0, 3.0),
    );
    Scene {
        monitors: px
            .iter()
            .map(|&(id, px)| Monitor {
                id,
                px,
                placement: frame.place(placed[&id]),
            })
            .collect(),
        frame,
        main: primary,
    }
}
