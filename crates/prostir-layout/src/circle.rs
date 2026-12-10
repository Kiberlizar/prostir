//! The automatic arrangement (only on request: a preset, or the first start): the
//! widening circle. One row around the user at 1.1 m while it fits in [`ARC`]; else the
//! smallest radius that fits; past [`MAX_RADIUS`], two rows, then three, the main row at
//! eye level and the others above it. A row over the main one leaves no monitor out of
//! view ([`in_view`]) where that can be helped: for one alone in it or too wide for the
//! circle it starts from ([`RADIUS`]), one row fewer, on the larger radius that needs;
//! for others, the same rows a little further away (seen lower) or one row fewer,
//! whichever is nearer, up to [`VIEW_RADIUS`]. On a wall the same, its distance for the
//! radius.
//!
//! A flat monitor `w` wide with both vertical edges on a cylinder of radius `R` around
//! the eye takes the angle `a(w, R) = 2 asin(w / 2R)` (needs `R >= w / 2`). A row fits
//! when the sum of its angles is at most [`ARC`]. Every `a` falls as `R` grows, so the
//! smallest radius that fits is unique and found by bisection.

#![expect(
    clippy::single_range_in_vec_init,
    reason = "rows are ranges of the monitors in order, so a single row is a list of one range"
)]

use std::collections::BTreeMap;
use std::ops::Range;

use glam::{Quat, Vec3};

use crate::m;
use crate::size::{Size, Sizes};
use crate::space::{PixelSize, Placement, facing, in_view};

/// Distance from the eye to the monitors' edges by default.
pub const RADIUS: f32 = 1.1;
/// The widest a row may be, around the user: 210°.
pub const ARC: f32 = 7.0 * std::f32::consts::PI / 6.0;
/// Past this radius text gets too small: the monitors go into more rows instead.
pub const MAX_RADIUS: f32 = 1.5;
/// At most this many rows.
pub const MAX_ROWS: usize = 3;
/// The main row sits a little below eye height.
pub const EYE_DROP: f32 = 0.08;
/// How far up the overhead arrangement is tilted, for lying down.
pub const OVERHEAD_PITCH: f32 = 0.95;
/// The laptop screen is shown at most this wide.
pub const MIRROR_MAX_WIDTH: f32 = 1.0;
/// A wall row fits while it is seen at most this far to either side (75°).
pub const WALL_HALF_ANGLE: f32 = 75.0 * std::f32::consts::PI / 180.0;
/// No monitor alone takes more than this (120°): without it a monitor more than twice
/// the radius wide would get the radius of half its width and its flat face would pass
/// through the eye. Below 1.9 m (3840 pixels at the default size) it changes nothing
/// at 1.1 m.
pub const MAX_ONE: f32 = 2.0 * std::f32::consts::PI / 3.0;
/// The rows of ordinary monitors go no further than this from the eye to bring one into
/// view (see `in_view_rows`): text would get too small to read.
pub const VIEW_RADIUS: f32 = 2.0;

/// Which arrangement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Around the user, every monitor facing them.
    Arc,
    /// A flat wall, all monitors in one plane facing the same way.
    Wall,
    /// Around the user and tilted up overhead, for lying down.
    Overhead,
}

/// What an automatic arrangement keeps to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The radius to start from (and the distance of a wall).
    pub radius: f32,
    /// The widest arc of a row.
    pub arc: f32,
    /// Past this radius, more rows.
    pub max_radius: f32,
    /// At most this many rows.
    pub max_rows: usize,
    /// Space between neighbours in a row, metres (as a chord between their edges).
    pub gap: f32,
    /// How large the monitors are made for their pixels, on [`Limits::radius`].
    pub sizes: Sizes,
    /// The radius of the cylinder curved monitors are drawn on (none flat): a new one
    /// goes into none as drawn (see `space::cut`).
    pub curve: Option<f32>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            radius: RADIUS,
            arc: ARC,
            max_radius: MAX_RADIUS,
            max_rows: MAX_ROWS,
            gap: 0.0,
            sizes: Sizes::default(),
            curve: None,
        }
    }
}

/// The angle a flat monitor `width` wide takes with both edges on a cylinder of
/// `radius` around the eye. The same operations as the headset's `angular_width` where
/// that one does not clamp. A monitor wider than the cylinder's diameter is taken where
/// [`on_cylinder`] stands it (see [`standing_radius`]).
pub fn angular_width(width: f32, radius: f32) -> f32 {
    chord_angle(width, standing_radius(width, radius))
}

/// `2 asin(width / 2 radius)`: the angle of a chord `width` long on a circle of
/// `radius`. Needs `radius >= width / 2`.
fn chord_angle(width: f32, radius: f32) -> f32 {
    2.0 * m::asin(width / 2.0 / radius)
}

/// The radius a flat monitor `width` wide stands on when `radius` is asked for: that
/// one, unless the monitor is wider than its diameter. Its edges cannot both be on
/// that cylinder, and `asin` of more than 1 is NaN, whose sign bit is the CPU's (x86
/// gives a negative one, ARM a positive one): the PC and the headset would sort such a
/// monitor into different rows. It stands instead on [`least_radius`], where it takes
/// [`MAX_ONE`], as [`fit_radius`] and `place` stand a monitor too wide for its circle,
/// rather than at the eye or behind it. No arrangement asks for this today: every
/// caller passes at least [`least_radius`] of the width.
///
/// The other branch is taken exactly where `width / 2 / radius` is above 1 (a zero
/// radius included), each such input one that gave NaN before, so every input that
/// gave a number keeps its bits. Not every NaN is caught: a negative width or radius
/// (an argument below -1), and 0 by 0 or a NaN coming in, still give NaN. No caller
/// passes them; the debug check says so.
fn standing_radius(width: f32, radius: f32) -> f32 {
    debug_assert!(
        width.is_finite() && width > 0.0 && radius.is_finite() && radius > 0.0,
        "a monitor {width} m wide on a circle of {radius} m"
    );
    if width / 2.0 / radius > 1.0 {
        least_radius(width)
    } else {
        radius
    }
}

/// The angle a row of `widths` takes at `radius`, with `gap` between neighbours.
pub fn row_arc(widths: &[f32], radius: f32, gap: f32) -> f32 {
    let monitors: f32 = widths.iter().map(|&w| angular_width(w, radius)).sum();
    if gap > 0.0 && widths.len() > 1 {
        monitors + (widths.len() - 1) as f32 * angular_width(gap, radius)
    } else {
        monitors
    }
}

/// The smallest radius at which the widest monitor takes no more than [`MAX_ONE`].
pub fn least_radius(widest: f32) -> f32 {
    let mut r = widest / (2.0 * m::sin(MAX_ONE / 2.0));
    // `r` is past `widest / 2` from the start: the chord's own angle, not
    // `angular_width`, which would come back here for a monitor wider than its circle.
    while widest > 0.0 && chord_angle(widest, r) > MAX_ONE {
        r = r.next_up();
    }
    r
}

/// The smallest radius, at least `limits.radius` and [`least_radius`], at which the
/// row fits in `limits.arc` (in `f32`, as it will be laid out).
pub fn fit_radius(widths: &[f32], limits: &Limits) -> f32 {
    let widest = widths.iter().copied().fold(0.0f32, f32::max);
    let start = limits.radius.max(least_radius(widest));
    if widths.is_empty() || row_arc(widths, start, limits.gap) <= limits.arc {
        return start;
    }
    let arc = f64::from(limits.arc);
    let gap = f64::from(limits.gap);
    let over = |r: f64| {
        let monitors: f64 = widths
            .iter()
            .map(|&w| 2.0 * m::asin((f64::from(w) / 2.0 / r).min(1.0)))
            .sum();
        let gaps =
            (widths.len().saturating_sub(1)) as f64 * 2.0 * m::asin((gap / 2.0 / r).min(1.0));
        monitors + gaps - arc
    };
    // x <= asin x <= πx/2: the answer lies between Σw / arc and π Σw / (2 arc).
    let total: f64 =
        widths.iter().map(|&w| f64::from(w)).sum::<f64>() + gap * (widths.len() - 1) as f64;
    let mut lo = f64::from(start).max(total / arc);
    let mut hi = (std::f64::consts::PI * total / (2.0 * arc)).max(lo);
    while over(hi) > 0.0 {
        hi *= 2.0;
    }
    if over(lo) <= 0.0 {
        hi = lo;
    }
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if mid <= lo || mid >= hi {
            break;
        }
        if over(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let mut r = (hi as f32).max(start);
    while row_arc(widths, r, limits.gap) > limits.arc {
        r = r.next_up();
    }
    r
}

/// Monitors of `widths` (in this order) into rows: one row while it fits within
/// `limits.max_radius`, else the fewest rows (up to `limits.max_rows`) that do, the
/// order kept and the cuts chosen so the largest radius any row needs is the smallest.
/// Every row then stands on that radius. Ties: the row arcs most even, then the
/// earliest cuts. With `max_rows` rows still too wide, those rows on a larger radius.
pub fn split(widths: &[f32], limits: &Limits) -> (Vec<Range<usize>>, f32) {
    let n = widths.len();
    let one = fit_radius(widths, limits);
    if n <= 1 || one <= limits.max_radius {
        return (vec![0..n], one);
    }
    // Two rows at least (one did not fit, and `n` is 2 or more here), however few
    // `max_rows` allows.
    let most = limits.max_rows.clamp(2, n);
    let mut best = cut_into(widths, 2, limits);
    for k in 3..=most {
        if best.1 <= limits.max_radius {
            break;
        }
        best = cut_into(widths, k, limits);
    }
    best
}

/// Monitors of `widths` (in this order) in `k` rows (`1..=widths.len()`), cut so the
/// largest radius any row needs is the smallest (ties: the row arcs most even, then the
/// earliest cuts), and that radius.
fn cut_into(widths: &[f32], k: usize, limits: &Limits) -> (Vec<Range<usize>>, f32) {
    let n = widths.len();
    let mut best: Option<(f32, f32, Vec<Range<usize>>)> = None;
    for cuts in cut_sets(n, k) {
        let rows: Vec<Range<usize>> = std::iter::once(0)
            .chain(cuts.iter().copied())
            .zip(cuts.iter().copied().chain(std::iter::once(n)))
            .map(|(a, b)| a..b)
            .collect();
        let radius = rows
            .iter()
            .map(|r| fit_radius(&widths[r.clone()], limits))
            .fold(0.0f32, f32::max);
        let widest_arc = rows
            .iter()
            .map(|r| row_arc(&widths[r.clone()], radius, limits.gap))
            .fold(0.0f32, f32::max);
        let better = match &best {
            None => true,
            Some((r, a, _)) => radius < *r || (radius == *r && widest_arc < *a),
        };
        if better {
            best = Some((radius, widest_arc, rows));
        }
    }
    let (radius, _, rows) = best.unwrap_or_else(|| (fit_radius(widths, limits), 0.0, vec![0..n]));
    (rows, radius)
}

/// The rows of `sorted` around the user and their radius, as [`split`] cuts them, but
/// with none stacked out of view where that can be helped (see [`in_view_rows`]).
fn rows_in_view<K: Copy + Ord>(
    sorted: &[Item<K>],
    primary: Option<K>,
    y: f32,
    limits: &Limits,
) -> (Vec<Range<usize>>, f32) {
    let widths: Vec<f32> = sorted.iter().map(|m| m.1).collect();
    in_view_rows(
        sorted,
        primary,
        y,
        split(&widths, limits),
        limits,
        |k| cut_into(&widths, k, limits),
        |items, row_y, radius, out| arc_row(items, row_y, radius, limits.gap, out),
    )
}

/// The rows of a wall and its distance, as [`split_wall`] cuts them, but with none
/// stacked out of view where that can be helped (see [`in_view_rows`]).
fn wall_rows_in_view<K: Copy + Ord>(
    sorted: &[Item<K>],
    primary: Option<K>,
    limits: &Limits,
) -> (Vec<Range<usize>>, f32) {
    let widths: Vec<f32> = sorted.iter().map(|m| m.1).collect();
    in_view_rows(
        sorted,
        primary,
        -EYE_DROP,
        split_wall(&widths, limits, wall_fits),
        limits,
        |k| wall_into(&widths, k, limits),
        wall_row,
    )
}

/// How much further the rows go at a time to bring one into view (a centimetre).
const FURTHER: f32 = 0.01;

/// `rows` of `sorted` on `radius` (a wall's distance), stacked from `y` (see
/// [`stack_rows`]; `lay` puts a row in place on a radius), unless a row over the main
/// one has a monitor whose middle is out of view (see [`in_view`]). For a monitor
/// alone in its row, or one too wide for the circle at `limits.radius` (a flat monitor
/// far wider than the others comes close to the eye, and so high), one row fewer
/// (`fewer` cuts the monitors into that many rows) on the larger radius that needs.
/// For rows of others (tall monitors stacked high, wide ones whose middles come close
/// to the eye): the same rows a little further away, where the rows over the main one
/// are seen lower, or one row fewer, whichever is nearer; neither past [`VIEW_RADIUS`],
/// nor any row fewer after such a one (else the rows before it stay). One row is
/// always in view. Only when something is out of view, so rows already in
/// view stay as they are.
fn in_view_rows<K: Copy + Ord>(
    sorted: &[Item<K>],
    primary: Option<K>,
    y: f32,
    (mut rows, mut radius): (Vec<Range<usize>>, f32),
    limits: &Limits,
    fewer: impl Fn(usize) -> (Vec<Range<usize>>, f32),
    lay: impl Fn(&[Item<K>], &dyn Fn(usize) -> f32, f32, &mut BTreeMap<K, Placement>),
) -> (Vec<Range<usize>>, f32) {
    let main = primary
        .and_then(|p| sorted.iter().position(|m| m.0 == p))
        .unwrap_or_else(|| sorted.len().saturating_sub(1) / 2);
    // Every monitor out of view in a row over the main one, on `radius`: whether it is
    // alone in its row or too wide for the circle.
    let unseen = |rows: &[Range<usize>], radius: f32| -> Vec<bool> {
        let mut out = BTreeMap::new();
        let on =
            |items: &[Item<K>], row_y: &dyn Fn(usize) -> f32, out: &mut BTreeMap<K, Placement>| {
                lay(items, row_y, radius, out);
            };
        stack_rows(sorted, rows, primary, y, on, &mut out);
        rows.iter()
            .filter(|r| !r.contains(&main))
            .flat_map(|r| {
                r.clone()
                    .filter(|&i| out.get(&sorted[i].0).is_some_and(|p| !in_view(p)))
                    .map(|i| r.len() == 1 || least_radius(sorted[i].1) > limits.radius)
            })
            .collect()
    };
    // The rows before the first row fewer for ordinary monitors: past it, a row fewer
    // for any monitor goes no further than VIEW_RADIUS either.
    let mut ordinary: Option<(Vec<Range<usize>>, f32)> = None;
    while rows.len() > 1 {
        let out = unseen(&rows, radius);
        if out.is_empty() {
            break;
        }
        let (cut, needs) = fewer(rows.len() - 1);
        if !out.contains(&true) {
            let furthest = needs.min(VIEW_RADIUS);
            let further = (1..)
                .map(|k| radius + k as f32 * FURTHER)
                .take_while(|&r| r <= furthest)
                .find(|&r| unseen(&rows, r).is_empty());
            if let Some(further) = further {
                radius = further;
                break;
            }
            if needs > VIEW_RADIUS {
                break;
            }
            if ordinary.is_none() {
                ordinary = Some((rows.clone(), radius));
            }
        } else if needs > VIEW_RADIUS
            && let Some(before) = ordinary.take()
        {
            return before;
        }
        (rows, radius) = (cut, needs);
    }
    (rows, radius)
}

/// Every way to cut `0..n` into `k` non-empty runs: the `k - 1` cut points, in
/// increasing order.
fn cut_sets(n: usize, k: usize) -> Vec<Vec<usize>> {
    fn go(from: usize, n: usize, left: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if left == 0 {
            out.push(cur.clone());
            return;
        }
        for c in from..=n - left {
            cur.push(c);
            go(c + 1, n, left - 1, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    if k >= 1 && k <= n {
        go(1, n, k - 1, &mut Vec::new(), &mut out);
    }
    out
}

/// Whether a wall row `width` wide fits at `distance`: seen at most
/// [`WALL_HALF_ANGLE`] to either side.
fn wall_fits(width: f32, distance: f32) -> bool {
    width <= 2.0 * distance * m::tan(WALL_HALF_ANGLE)
}

/// The radius [`arrange`] puts `monitors` on for `preset` (a wall's distance), which a
/// curved monitor's cylinder grows with.
/// `primary`: as for [`arrange`].
pub fn radius_of<K: Copy + Ord>(
    preset: Preset,
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    limits: &Limits,
) -> f32 {
    rows(preset, monitors, primary, limits).1
}

/// The rows [`arrange`] puts `monitors` (in this order) in for `preset`, `primary` in
/// the main one, as ranges of them, and the radius (a wall's distance): as [`split`]
/// cuts them around the user (a wall as `split_wall` does), but with none stacked out
/// of view where that can be helped (see `in_view_rows`).
pub fn rows<K: Copy + Ord>(
    preset: Preset,
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    limits: &Limits,
) -> (Vec<Range<usize>>, f32) {
    let (_, rows, radius) = glued_rows(preset, monitors, primary, limits);
    (rows, radius)
}

/// `monitors` as [`arrange`] lays them out for `preset`: as large as [`items`] makes
/// them, every row of more than one glued (see [`glue`]), with their rows and radius
/// (a wall's distance), as [`rows`] gives them. A row glued may cut them into other
/// rows: glued again by those, until the rows stay; where they do not (four times
/// over), every monitor at one scale, glued whatever the rows.
fn glued_rows<K: Copy + Ord>(
    preset: Preset,
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    limits: &Limits,
) -> (Vec<Item<K>>, Vec<Range<usize>>, f32) {
    let cut = |sorted: &[Item<K>]| match preset {
        Preset::Arc | Preset::Overhead => rows_in_view(sorted, primary, row_level(preset), limits),
        Preset::Wall => wall_rows_in_view(sorted, primary, limits),
    };
    let own = items(monitors, primary, limits);
    let (mut rows, mut radius) = cut(&own);
    let mut sorted = own.clone();
    for _ in 0..4 {
        let glued = glue(monitors, primary, &own, &rows, limits);
        if glued == sorted {
            return (sorted, rows, radius);
        }
        (rows, radius) = cut(&glued);
        sorted = glued;
    }
    let all = glue(monitors, primary, &own, &[0..own.len()], limits);
    let (rows, radius) = cut(&all);
    (all, rows, radius)
}

/// The index of the main monitor of `monitors`: `primary`, else the middle one.
fn main_of<K: Copy + PartialEq>(monitors: &[(K, PixelSize)], primary: Option<K>) -> usize {
    primary
        .and_then(|p| monitors.iter().position(|m| m.0 == p))
        .unwrap_or_else(|| monitors.len().saturating_sub(1) / 2)
}

/// `own` (the monitors as [`items`] makes them) with every row of `rows` of more than
/// one monitor of [`Size::Bounded`] glued: its monitors meet edge to edge, and a window
/// or the mouse crossing a seam would change size were they shown at different
/// scales. Where each one's limits (see [`crate::size::bounds`]) leave all at the
/// scale asked for, they stay; else the whole row at one scale within every one's
/// limits, as near the one asked for as they allow; where no scale is within all, the
/// largest of their least ones (so none smaller than the standard size).
fn glue<K: Copy + PartialEq>(
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    own: &[Item<K>],
    rows: &[Range<usize>],
    limits: &Limits,
) -> Vec<Item<K>> {
    let main = main_of(monitors, primary);
    let mut out = own.to_vec();
    for row in rows.iter().filter(|r| r.len() > 1) {
        let asked: Vec<Option<(f32, f32)>> = row
            .clone()
            .map(|i| match limits.sizes.of(i == main) {
                Size::Bounded { ppd, scale } => Some((ppd, scale)),
                _ => None,
            })
            .collect();
        let Some(Some((ppd, scale))) = asked.first().copied() else {
            continue;
        };
        if asked.iter().any(|a| *a != Some((ppd, scale))) {
            continue;
        }
        let limit: Vec<(f32, f32)> = row
            .clone()
            .map(|i| crate::size::bounds(ppd, monitors[i].1.w, limits.radius))
            .collect();
        if limit
            .iter()
            .all(|&(least, most)| least <= scale && scale <= most)
        {
            continue;
        }
        let least = limit.iter().map(|l| l.0).fold(f32::MIN, f32::max);
        let most = limit.iter().map(|l| l.1).fold(f32::MAX, f32::min);
        let scale = scale.min(most).max(least);
        for i in row.clone() {
            let (w, h) = Size::Seen { ppd, scale }.metres(monitors[i].1, limits.radius);
            out[i] = (own[i].0, w, h);
        }
    }
    out
}

/// `monitors` as the arrangement takes them: key, width and height in metres, each as
/// large as `limits.sizes` makes it on `limits.radius` (the main one, `primary` or else
/// the middle one, by its own size).
fn items<K: Copy + PartialEq>(
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    limits: &Limits,
) -> Vec<Item<K>> {
    let main = main_of(monitors, primary);
    monitors
        .iter()
        .enumerate()
        .map(|(i, &(id, px))| {
            let (w, h) = limits.sizes.of(i == main).metres(px, limits.radius);
            (id, w, h)
        })
        .collect()
}

/// The height of the main row's middle around the user: a little below the eye
/// sitting, at the eye lying down (the whole is tilted up then).
fn row_level(preset: Preset) -> f32 {
    if preset == Preset::Arc {
        -EYE_DROP
    } else {
        0.0
    }
}

/// An upright monitor on the cylinder of `radius` around the eye, its edges on the
/// cylinder, centred at azimuth `yaw` (0 straight ahead, positive right) and height
/// `y`. The headset's `on_cylinder` with the radius as a parameter. A monitor wider
/// than the cylinder's diameter stands on a wider one (see [`standing_radius`]).
pub fn on_cylinder(yaw: f32, y: f32, width: f32, radius: f32) -> Placement {
    let radius = standing_radius(width, radius);
    let half = m::asin(width / 2.0 / radius);
    let r = radius * m::cos(half);
    let position = Vec3::new(r * m::sin(yaw), y, -r * m::cos(yaw));
    Placement {
        position,
        rotation: facing(position, Vec3::new(0.0, y, 0.0)),
        width,
    }
}

fn yaw_of(p: &Placement) -> f32 {
    m::atan2(p.position.x, -p.position.z)
}

/// A monitor to arrange: key, width and height in metres.
type Item<K> = (K, f32, f32);

/// Places every monitor for `preset`, in the frame (eye at the origin, -Z ahead).
/// `monitors` go left to right in the order given (as on the desktop), into one row
/// around the user while it fits (see the module's description), else into rows; the
/// laptop screen `mirror` goes under the primary monitor. `curve`: the monitors are
/// drawn curved with a cylinder `curve` times the arrangement's radius (`None` flat);
/// the laptop screen then continues the cylinder of the monitor above it.
///
/// Every set that fits in one row at [`RADIUS`] goes through the same operations as
/// the headset's `arrange_curved` of 0.2.0 (`curve` there being `curve * RADIUS`), so
/// it comes out bit for bit the same.
pub fn arrange<K: Copy + Ord>(
    preset: Preset,
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    mirror: Option<(K, PixelSize)>,
    curve: Option<f32>,
    limits: &Limits,
) -> BTreeMap<K, Placement> {
    let (sorted, rows, radius) = glued_rows(preset, monitors, primary, limits);
    let height_of = |id: K| sorted.iter().find(|m| m.0 == id).map_or(0.0, |m| m.2);

    let mut out = BTreeMap::new();
    match preset {
        Preset::Arc | Preset::Overhead => {
            let y = row_level(preset);
            let lay = |items: &[Item<K>],
                       row_y: &dyn Fn(usize) -> f32,
                       out: &mut BTreeMap<K, Placement>| {
                arc_row(items, row_y, radius, limits.gap, out);
            };
            stack_rows(&sorted, &rows, primary, y, lay, &mut out);
        }
        Preset::Wall => {
            let lay = |items: &[Item<K>],
                       row_y: &dyn Fn(usize) -> f32,
                       out: &mut BTreeMap<K, Placement>| {
                wall_row(items, row_y, radius, out);
            };
            stack_rows(&sorted, &rows, primary, -EYE_DROP, lay, &mut out);
        }
    }

    if let Some((id, px)) = mirror {
        let (mut w, mut h) = limits.sizes.others.metres(px, limits.radius);
        if w > MIRROR_MAX_WIDTH {
            h *= MIRROR_MAX_WIDTH / w;
            w = MIRROR_MAX_WIDTH;
        }
        let anchor = primary
            .and_then(|p| out.get(&p).map(|pl: &Placement| (*pl, height_of(p))))
            .or_else(|| {
                let mid = sorted.get(sorted.len().saturating_sub(1) / 2)?;
                Some((*out.get(&mid.0)?, mid.2))
            });
        let yaw = anchor.map_or(0.0, |(p, _)| yaw_of(&p));
        // Below every monitor it could cover: those whose arc overlaps its own (on a wall,
        // whose span across the wall does).
        let reach = angular_width(w, radius) / 2.0;
        let lid_x = anchor.map_or(0.0, |(p, _)| p.position.x);
        let bottom = sorted
            .iter()
            .filter_map(|m| {
                let p = out.get(&m.0)?;
                let overlaps = if preset == Preset::Wall {
                    (p.position.x - lid_x).abs() < (w + m.1) / 2.0
                } else {
                    (yaw_of(p) - yaw).abs() < reach + angular_width(m.1, radius) / 2.0
                };
                overlaps.then_some(p.position.y - m.2 / 2.0)
            })
            .fold(f32::INFINITY, f32::min);
        let bottom = if bottom.is_finite() {
            bottom
        } else {
            -EYE_DROP
        };
        // Curved: the laptop screen continues the cylinder of the monitor above it (on a
        // cylinder row, and when that monitor fits within its curve, drawn on it; a
        // wall, or a monitor too wide for its curve, gets the flat hinge).
        let curved = curve.zip(anchor).filter(|(factor, (above, _))| {
            let curve = factor * radius;
            preset != Preset::Wall
                && above.width / 2.0 < curve * 0.999
                && crate::space::arc_radius(above.width, curve) <= curve
        });
        if let Some((factor, (above, _))) = curved {
            let curve_radius = factor * radius;
            let normal = above.rotation * Vec3::Z;
            let half_above = (above.width / 2.0).min(curve_radius * 0.999);
            let axis = above.position
                + normal * (curve_radius * curve_radius - half_above * half_above).sqrt();
            let half = (w / 2.0).min(curve_radius * 0.999);
            let mut position = axis - normal * (curve_radius * curve_radius - half * half).sqrt();
            position.y = bottom - h / 2.0;
            out.insert(
                id,
                Placement {
                    position,
                    rotation: above.rotation,
                    width: w,
                },
            );
            return finish(preset, out);
        }
        // Flat: hinged at its top edge to the bottom edge of the monitor above and
        // tilted back towards the eyes like a laptop lid.
        let hinge_at = |bottom: f32| {
            let top = match anchor {
                Some((p, _)) => Vec3::new(p.position.x, bottom, p.position.z),
                None => on_cylinder(yaw, bottom, w, radius).position,
            };
            // Facing the eye; on a wall turned only up towards it, its hinge along the
            // wall's bottom edge.
            let towards = |p: Vec3| {
                if preset == Preset::Wall {
                    Vec3::new(p.x, 0.0, 0.0)
                } else {
                    Vec3::ZERO
                }
            };
            let mut position = top - Vec3::Y * h / 2.0;
            let mut rotation = facing(position, towards(position));
            for _ in 0..4 {
                position = top + rotation * Vec3::new(0.0, -h / 2.0, 0.0);
                rotation = facing(position, towards(position));
            }
            Placement {
                position,
                rotation,
                width: w,
            }
        };
        // Lower, a centimetre at a time, while it is seen covering a monitor (a wide flat
        // neighbour's bottom edge bulges down towards the eye); as before when it does not.
        let mut lid = hinge_at(bottom);
        for step in 1..=60 {
            let covered = sorted.iter().any(|m| {
                out.get(&m.0)
                    .is_some_and(|p| crate::space::covers(&p.corners(m.2), &lid.corners(h), 0.001))
            });
            if !covered {
                break;
            }
            lid = hinge_at(bottom - 0.01 * step as f32);
        }
        out.insert(id, lid);
    }
    finish(preset, out)
}

/// The rows of `sorted` stacked: the one with the primary monitor (else the middle
/// monitor) at `y`, the others above it in their order from the top down. One row:
/// every monitor centred at `y`, as before rows. More: the main row's tops lined up
/// (the primary centred at `y`), every other row standing on the highest top of the
/// row under it, bottoms lined up, so each row is a shelf on the one below and the
/// mouse goes up wherever they meet. `lay` puts a row's monitors in place with their
/// centres at the heights given.
fn stack_rows<K: Copy + Ord>(
    sorted: &[Item<K>],
    rows: &[Range<usize>],
    primary: Option<K>,
    y: f32,
    lay: impl Fn(&[Item<K>], &dyn Fn(usize) -> f32, &mut BTreeMap<K, Placement>),
    out: &mut BTreeMap<K, Placement>,
) {
    if rows.len() <= 1 {
        lay(sorted, &|_| y, out);
        return;
    }
    let main = primary
        .and_then(|p| sorted.iter().position(|m| m.0 == p))
        .unwrap_or_else(|| sorted.len().saturating_sub(1) / 2);
    let main_row = rows.iter().position(|r| r.contains(&main)).unwrap_or(0);
    // The main row: tops lined up with the primary's (the tallest's without one in it).
    let items = &sorted[rows[main_row].clone()];
    let Some(reference) = items
        .iter()
        .find(|m| Some(m.0) == primary)
        .or_else(|| items.iter().max_by(|a, b| a.2.total_cmp(&b.2)))
    else {
        unreachable!("a row has monitors");
    };
    let top = y + reference.2 / 2.0;
    lay(items, &|i| top - items[i].2 / 2.0, out);
    // The others from the bottom up: those after the main row's in reverse, then those
    // before it in reverse, so from the top down they read in their order.
    let mut below: Vec<usize> = vec![main_row];
    let order: Vec<usize> = (0..rows.len()).rev().filter(|&r| r != main_row).collect();
    let order: Vec<usize> = order
        .iter()
        .copied()
        .filter(|&r| r > main_row)
        .chain(order.iter().copied().filter(|&r| r < main_row))
        .collect();
    for r in order {
        let items = &sorted[rows[r].clone()];
        // The shelf: the highest top of the row under it.
        let Some(&under) = below.last() else {
            unreachable!("`below` starts with the main row");
        };
        let shelf = sorted[rows[under].clone()]
            .iter()
            .filter_map(|m| out.get(&m.0).map(|p| p.position.y + m.2 / 2.0))
            .fold(f32::NEG_INFINITY, f32::max);
        lay(items, &|i| shelf + items[i].2 / 2.0, out);
        // Seen, not only in height: up as far as keeps it clear of the rows under it.
        let with_height = |m: &Item<K>| out.get(&m.0).map(|p| (*p, m.2));
        let upper: Vec<(Placement, f32)> = items.iter().filter_map(with_height).collect();
        let lower: Vec<(Placement, f32)> = below
            .iter()
            .flat_map(|&b| sorted[rows[b].clone()].iter())
            .filter_map(with_height)
            .collect();
        if let Some(clear) = clear_of(&upper, &lower)
            && clear > shelf
        {
            lay(items, &|i| clear + items[i].2 / 2.0, out);
        }
        below.push(r);
    }
}

/// The lowest height for the bottom edges of the upright monitors `upper` at which none
/// of them is seen below the top edge of any of `lower` it stands over (each with its
/// height; frame coordinates, eye at the origin). `None` when none stands over another.
///
/// A flat monitor's middle is nearer the eye than its ends: where a wide one is under a
/// narrow one at the same height, its top edge is seen above the narrow one's bottom
/// edge. Seen from the eye, an upright plane at distance `d` from the vertical axis,
/// facing azimuth `t`, is `d / cos(a - t)` away horizontally at azimuth `a`; an edge at
/// height `y` is seen at elevation `atan(y / that)`. So the upper bottom `y_u` clears
/// the lower top `y_p` at `a` when `y_u >= y_p * d_u(a) / d_p(a)`; the largest over the
/// azimuths both cover is the answer. On a wall every plane is the same and this is the
/// lower top itself.
pub fn clear_of(upper: &[(Placement, f32)], lower: &[(Placement, f32)]) -> Option<f32> {
    // (azimuth the plane faces away to, its distance from the axis, the azimuths it
    // covers as seen).
    let plane = |p: &Placement| {
        let away = -p.normal();
        let facing = m::atan2(away.x, -away.z);
        let flat = Vec3::new(away.x, 0.0, away.z).normalize_or(Vec3::NEG_Z);
        let distance = p.position.dot(flat).max(1e-4);
        let right = p.rotation * Vec3::X * (p.width / 2.0);
        let (l, r) = (p.position - right, p.position + right);
        let a = (m::atan2(l.x, -l.z), m::atan2(r.x, -r.z));
        let c = m::atan2(p.position.x, -p.position.z);
        let unwrap = |x: f32| {
            c + (x - c + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI
        };
        let (a0, a1) = (unwrap(a.0), unwrap(a.1));
        (facing, distance, a0.min(a1), a0.max(a1), c)
    };
    let mut best: Option<f32> = None;
    for (u, _) in upper {
        let (tu, du, ul, ur, uc) = plane(u);
        for (p, ph) in lower {
            let (tp, dp, pl, pr, pc) = plane(p);
            // The lower one's span moved by whole turns to lie around the upper one.
            let shift = {
                let d = uc - pc;
                (d + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI
                    - d
            };
            let (pl, pr) = (pl - shift, pr - shift);
            let (lo, hi) = (ul.max(pl), ur.min(pr));
            if hi - lo <= 1e-4 {
                continue;
            }
            let top = p.position.y + ph / 2.0;
            for i in 0..=32 {
                let a = lo + (hi - lo) * i as f32 / 32.0;
                let ratio = (du / m::cos(a - tu)) / (dp / m::cos(a - tp + shift));
                let need = top * ratio;
                best = Some(best.map_or(need, |b: f32| b.max(need)));
            }
        }
    }
    best
}

/// One row around the user on the cylinder of `radius`, side by side, centred straight
/// ahead, monitor `i` centred at height `y(i)`. The headset's `row` with the radius and
/// heights as parameters.
fn arc_row<K: Copy + Ord>(
    items: &[Item<K>],
    y: &dyn Fn(usize) -> f32,
    radius: f32,
    gap: f32,
    out: &mut BTreeMap<K, Placement>,
) {
    let widths: Vec<f32> = items.iter().map(|m| m.1).collect();
    let total = row_arc(&widths, radius, gap);
    let mut yaw = -total / 2.0;
    for (i, &(id, w, _)) in items.iter().enumerate() {
        if i > 0 && gap > 0.0 {
            yaw += angular_width(gap, radius);
        }
        let a = angular_width(w, radius);
        out.insert(id, on_cylinder(yaw + a / 2.0, y(i), w, radius));
        yaw += a;
    }
}

/// One row of a wall at `distance`, side by side, centred straight ahead.
fn wall_row<K: Copy + Ord>(
    items: &[Item<K>],
    y: &dyn Fn(usize) -> f32,
    distance: f32,
    out: &mut BTreeMap<K, Placement>,
) {
    let total: f32 = items.iter().map(|m| m.1).sum();
    let mut x = -total / 2.0;
    for (i, &(id, w, _)) in items.iter().enumerate() {
        out.insert(
            id,
            Placement {
                position: Vec3::new(x + w / 2.0, y(i), -distance),
                rotation: Quat::IDENTITY,
                width: w,
            },
        );
        x += w;
    }
}

/// Rows of a wall: one while it is seen within [`WALL_HALF_ANGLE`] to either side at
/// `limits.radius`, else the fewest rows (up to `limits.max_rows`) that are, cut so the
/// widest row is the narrowest; still too wide, the wall moves further away.
fn split_wall(
    widths: &[f32],
    limits: &Limits,
    fits: impl Fn(f32, f32) -> bool,
) -> (Vec<Range<usize>>, f32) {
    let n = widths.len();
    let total: f32 = widths.iter().sum();
    if n <= 1 || fits(total, limits.radius) {
        let distance = limits.radius.max(total / (2.0 * m::tan(WALL_HALF_ANGLE)));
        return (vec![0..n], if n <= 1 { distance } else { limits.radius });
    }
    // Two rows at least (one did not fit, and `n` is 2 or more here), however few
    // `max_rows` allows.
    let most = limits.max_rows.clamp(2, n);
    let (mut rows, mut widest) = wall_cut(widths, 2);
    for k in 3..=most {
        if fits(widest, limits.radius) {
            break;
        }
        (rows, widest) = wall_cut(widths, k);
    }
    (rows, wall_distance(widest, limits))
}

/// A wall of `widths` (in this order) in `k` rows (`1..=widths.len()`), cut as
/// [`split_wall`] cuts them, and its distance.
fn wall_into(widths: &[f32], k: usize, limits: &Limits) -> (Vec<Range<usize>>, f32) {
    let (rows, widest) = wall_cut(widths, k);
    (rows, wall_distance(widest, limits))
}

/// Monitors of `widths` (in this order) in `k` rows, cut so the widest row is the
/// narrowest (ties: the earliest cuts), and how wide that one is.
fn wall_cut(widths: &[f32], k: usize) -> (Vec<Range<usize>>, f32) {
    let n = widths.len();
    let mut best: Option<(f32, Vec<Range<usize>>)> = None;
    for cuts in cut_sets(n, k) {
        let rows: Vec<Range<usize>> = std::iter::once(0)
            .chain(cuts.iter().copied())
            .zip(cuts.iter().copied().chain(std::iter::once(n)))
            .map(|(a, b)| a..b)
            .collect();
        let widest = rows
            .iter()
            .map(|r| widths[r.clone()].iter().sum::<f32>())
            .fold(0.0f32, f32::max);
        if best.as_ref().is_none_or(|(w, _)| widest < *w) {
            best = Some((widest, rows));
        }
    }
    let (widest, rows) = best.unwrap_or_else(|| (widths.iter().sum(), vec![0..n]));
    (rows, widest)
}

/// How far away a wall whose widest row is `widest` stands: at `limits.radius`, or
/// further, where that row is seen within [`WALL_HALF_ANGLE`] to either side.
fn wall_distance(widest: f32, limits: &Limits) -> f32 {
    limits.radius.max(widest / (2.0 * m::tan(WALL_HALF_ANGLE)))
}

/// The smallest scale [`largest_scale`] tries: below it the monitors would be smaller
/// than the standard size made them on a crowded desk.
pub const MIN_SCALE: f32 = 0.5;

/// The largest scale, from [`MIN_SCALE`] to 1, at which `preset` lays out `monitors`
/// (and the laptop screen `mirror`, `curve` as for [`arrange`]) with the sizes
/// `sized(scale)` gives (see [`crate::size`]) on its own circle: standing on
/// `limits.radius` (a wall at that distance), the circle not grown and none further
/// away to come into view, and every monitor in view ([`in_view`]). The largest one
/// scale for all, so they keep to one another as they would at 1:1 (with
/// [`Size::Bounded`] each within its limits, a row at one scale). `None` where not
/// even [`MIN_SCALE`] does: then the circle grows as it must, at the standard size.
///
/// Found in steps of 0.05 from the top and then to within 0.003 between the first that
/// does and the one before; the scale given always does.
pub fn largest_scale<K: Copy + Ord>(
    preset: Preset,
    monitors: &[(K, PixelSize)],
    primary: Option<K>,
    mirror: Option<(K, PixelSize)>,
    curve: Option<f32>,
    limits: &Limits,
    sized: impl Fn(f32) -> Sizes,
) -> Option<f32> {
    let pitch = if preset == Preset::Overhead {
        OVERHEAD_PITCH
    } else {
        0.0
    };
    let frame = crate::space::Frame::tilted(Vec3::ZERO, 0.0, pitch);
    let fits = |scale: f32| {
        let at = Limits {
            sizes: sized(scale),
            ..*limits
        };
        let (_, radius) = rows(preset, monitors, primary, &at);
        radius <= limits.radius
            && arrange(preset, monitors, primary, mirror, curve, &at)
                .values()
                .all(|p| in_view(&frame.unplace(*p)))
    };
    if monitors.is_empty() || fits(1.0) {
        return Some(1.0);
    }
    let mut failed = 1.0f32;
    let mut scale = 1.0f32;
    loop {
        scale = (scale - 0.05).max(MIN_SCALE);
        if fits(scale) {
            break;
        }
        if scale <= MIN_SCALE {
            return None;
        }
        failed = scale;
    }
    let (mut lo, mut hi) = (scale, failed);
    while hi - lo > 0.003 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

/// Tilts everything up for the overhead preset.
fn finish<K: Ord>(preset: Preset, mut out: BTreeMap<K, Placement>) -> BTreeMap<K, Placement> {
    if preset == Preset::Overhead {
        let tilt = Quat::from_rotation_x(OVERHEAD_PITCH);
        for p in out.values_mut() {
            p.position = tilt * p.position;
            p.rotation = tilt * p.rotation;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::space::METRES_PER_PIXEL;

    fn widths(px: &[u32]) -> Vec<f32> {
        px.iter().map(|&p| p as f32 * METRES_PER_PIXEL).collect()
    }

    /// Common sizes: full HD, QHD, ultrawide, 4K, super ultrawide, a portrait QHD and
    /// a laptop's lid.
    const COMMON: [(u32, u32); 7] = [
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
        (3840, 2160),
        (5120, 1440),
        (1440, 2560),
        (2880, 1800),
    ];

    /// Every desk of `counts` monitors of [`COMMON`] sizes, in every order.
    fn desks(counts: std::ops::RangeInclusive<u32>) -> Vec<Vec<(u32, PixelSize)>> {
        let mut out = Vec::new();
        for n in counts {
            for code in 0..COMMON.len().pow(n) {
                let mut c = code;
                let desk = (0..n)
                    .map(|i| {
                        let (w, h) = COMMON[c % COMMON.len()];
                        c /= COMMON.len();
                        (i, PixelSize::new(w, h))
                    })
                    .collect();
                out.push(desk);
            }
        }
        out
    }

    /// The rows `preset` took before 2026-11-25, kept to check that the rule since
    /// changes nothing already in view: around the user a row over the main one went
    /// only for a monitor out of view in it that was alone there or too wide for the
    /// circle at `limits.radius`, and a wall never took fewer rows.
    fn rows_before(
        preset: Preset,
        sorted: &[Item<u32>],
        primary: Option<u32>,
        limits: &Limits,
    ) -> (Vec<Range<usize>>, f32) {
        let widths: Vec<f32> = sorted.iter().map(|m| m.1).collect();
        if preset == Preset::Wall {
            return split_wall(&widths, limits, wall_fits);
        }
        let main = primary
            .and_then(|p| sorted.iter().position(|m| m.0 == p))
            .unwrap_or_else(|| sorted.len().saturating_sub(1) / 2);
        let (mut rows, mut radius) = split(&widths, limits);
        while rows.len() > 1 {
            let out = laid(preset, sorted, primary, &rows, radius, limits);
            let unseen = rows.iter().filter(|r| !r.contains(&main)).any(|r| {
                r.clone().any(|i| {
                    let wide = least_radius(widths[i]) > limits.radius;
                    (r.len() == 1 || wide) && !in_view(&out[&sorted[i].0])
                })
            });
            if !unseen {
                break;
            }
            (rows, radius) = cut_into(&widths, rows.len() - 1, limits);
        }
        (rows, radius)
    }

    /// `sorted` in `rows` on `radius` (a wall's distance) as `preset` stacks them, not
    /// yet tilted overhead.
    fn laid(
        preset: Preset,
        sorted: &[Item<u32>],
        primary: Option<u32>,
        rows: &[Range<usize>],
        radius: f32,
        limits: &Limits,
    ) -> BTreeMap<u32, Placement> {
        let mut out = BTreeMap::new();
        let lay = |items: &[Item<u32>],
                   row_y: &dyn Fn(usize) -> f32,
                   out: &mut BTreeMap<u32, Placement>| {
            if preset == Preset::Wall {
                wall_row(items, row_y, radius, out);
            } else {
                arc_row(items, row_y, radius, limits.gap, out);
            }
        };
        let y = if preset == Preset::Wall {
            -EYE_DROP
        } else {
            row_level(preset)
        };
        stack_rows(sorted, rows, primary, y, lay, &mut out);
        out
    }

    /// Whether every monitor `preset` places is in view (see [`in_view`]).
    fn all_in_view(preset: Preset, placed: &BTreeMap<u32, Placement>) -> bool {
        let pitch = if preset == Preset::Overhead {
            OVERHEAD_PITCH
        } else {
            0.0
        };
        let frame = crate::space::Frame::tilted(Vec3::ZERO, 0.0, pitch);
        placed.values().all(|p| in_view(&frame.unplace(*p)))
    }

    /// Every one of `desks` with every primary (and none), for each of `presets`: each
    /// monitor the preset places is in view (its middle at most 40 degrees up or down);
    /// where every monitor was in view by the rule before (see [`rows_before`]), the
    /// rows and the radius are what they were; and the circle is no further than
    /// [`VIEW_RADIUS`] unless it was so before.
    fn presets_bring_into_view(presets: &[Preset], desks: &[Vec<(u32, PixelSize)>]) {
        presets_keep_to(presets, desks, true);
    }

    /// [`presets_bring_into_view`]; `seen`: whether every monitor must be in view.
    fn presets_keep_to(presets: &[Preset], desks: &[Vec<(u32, PixelSize)>], seen: bool) {
        let limits = Limits::default();
        let mut failures = Vec::new();
        for &preset in presets {
            for desk in desks {
                for primary in std::iter::once(None).chain((0..desk.len() as u32).map(Some)) {
                    let sorted = items(desk, primary, &limits);
                    let sizes: Vec<(u32, u32)> = desk.iter().map(|m| (m.1.w, m.1.h)).collect();
                    let case = format!("{preset:?} {sizes:?}, primary {primary:?}");
                    let (now, radius) = rows(preset, desk, primary, &limits);
                    let placed = arrange(preset, desk, primary, None, None, &limits);
                    if seen && !all_in_view(preset, &placed) {
                        failures.push(format!("{case}: out of view, radius {radius}"));
                    }
                    let (was, was_radius) = rows_before(preset, &sorted, primary, &limits);
                    let before = laid(preset, &sorted, primary, &was, was_radius, &limits);
                    let same = (&was, was_radius) == (&now, radius);
                    if before.values().all(in_view) && !same {
                        failures.push(format!(
                            "{case}: in view in {was:?} on {was_radius}, now {now:?} on {radius}"
                        ));
                    }
                    if radius > VIEW_RADIUS && !same {
                        failures.push(format!("{case}: {now:?} on {radius}, before {was_radius}"));
                    }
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

    /// One to four monitors of common sizes, in every order, for every preset.
    #[test]
    fn presets_leave_nothing_out_of_view() {
        presets_bring_into_view(
            &[Preset::Arc, Preset::Overhead, Preset::Wall],
            &desks(1..=4),
        );
    }

    /// The owner's cases of 2026-11-25, rows of ordinary monitors stacked out of view by
    /// the rule before: four 3440x1440 (the upper row 41 degrees up), 3840x2160 primary
    /// with two 3440x1440 (59.5) and 5120x1440 primary with 3840x2160 and 1920x1080 (43).
    /// Now in view.
    #[test]
    fn the_owners_rows_come_into_view() {
        let limits = Limits::default();
        for (sizes, primary) in [
            (&[(3440, 1440); 4][..], None),
            (&[(3840, 2160), (3440, 1440), (3440, 1440)][..], Some(0)),
            (&[(5120, 1440), (3840, 2160), (1920, 1080)][..], Some(0)),
        ] {
            let desk: Vec<(u32, PixelSize)> = (0..)
                .zip(sizes)
                .map(|(i, &(w, h))| (i, PixelSize::new(w, h)))
                .collect();
            let sorted = items(&desk, primary, &limits);
            let (was, radius) = rows_before(Preset::Arc, &sorted, primary, &limits);
            let before = laid(Preset::Arc, &sorted, primary, &was, radius, &limits);
            assert!(
                !all_in_view(Preset::Arc, &before),
                "{sizes:?} out of view before"
            );
            let placed = arrange(Preset::Arc, &desk, primary, None, None, &limits);
            assert!(all_in_view(Preset::Arc, &placed), "{sizes:?} in view now");
        }
    }

    /// Five to seven monitors of common sizes (a few thousand desks, the same every run).
    fn five_to_seven() -> Vec<Vec<(u32, PixelSize)>> {
        let mut seed: u64 = 1;
        let mut below = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as usize) % n
        };
        (0..3000)
            .map(|_| {
                let n = 5 + below(3) as u32;
                (0..n)
                    .map(|i| {
                        let (w, h) = COMMON[below(COMMON.len())];
                        (i, PixelSize::new(w, h))
                    })
                    .collect()
            })
            .collect()
    }

    /// Five to seven monitors on a wall: three rows would stand a row out of view, two
    /// do not.
    #[test]
    fn a_wall_of_five_to_seven_leaves_nothing_out_of_view() {
        presets_bring_into_view(&[Preset::Wall], &five_to_seven());
    }

    /// Five to seven monitors around the user: some stay out of view (one row would be
    /// too far away), but none goes further than [`VIEW_RADIUS`] where it did not
    /// before, nor changes where it was in view.
    #[test]
    fn five_to_seven_around_go_no_further_than_before() {
        presets_keep_to(&[Preset::Arc, Preset::Overhead], &five_to_seven(), false);
    }

    #[test]
    fn three_2560_stay_at_1_1_m_in_one_row() {
        let (rows, r) = split(&widths(&[2560, 2560, 2560]), &Limits::default());
        assert_eq!((rows, r), (vec![0..3], RADIUS));
    }

    #[test]
    fn the_six_of_2026_11_19_make_two_rows_at_about_1_35_m() {
        // 3440, 2560, 1440 (portrait), 3440, 2560, 3440 in the saved order.
        let w = widths(&[3440, 2560, 1440, 3440, 2560, 3440]);
        let limits = Limits::default();
        assert!(
            fit_radius(&w, &limits) > 2.2,
            "one row would need {}",
            fit_radius(&w, &limits)
        );
        let (rows, r) = split(&w, &limits);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!((1.3..1.4).contains(&r), "{r}");
        for row in rows {
            assert!(row_arc(&w[row], r, 0.0) <= ARC);
        }
    }

    #[test]
    fn the_radius_is_the_smallest_that_fits() {
        let w = widths(&[2560, 2560, 2560, 2560]);
        let r = fit_radius(&w, &Limits::default());
        assert!(row_arc(&w, r, 0.0) <= ARC);
        assert!(row_arc(&w, r * 0.999, 0.0) > ARC, "{r}");
    }

    /// Sizes seen at `scale` on 25 pixels per degree (a Quest 3).
    fn seen(scale: f32) -> Sizes {
        Sizes::all(Size::Seen { ppd: 25.0, scale })
    }

    /// `n` monitors of `w` by `h`, numbered from 0.
    fn alike(n: u32, w: u32, h: u32) -> Vec<(u32, PixelSize)> {
        (0..n).map(|i| (i, PixelSize::new(w, h))).collect()
    }

    /// The highest middle of `placed`, degrees over eye level.
    fn highest(placed: &BTreeMap<u32, Placement>) -> f32 {
        placed
            .values()
            .map(|p| {
                let along = Vec3::new(p.position.x, 0.0, p.position.z).length();
                m::atan2(p.position.y, along)
            })
            .fold(f32::MIN, f32::max)
            .to_degrees()
    }

    /// Up to three full HD monitors fit at 1:1 in one row on the circle of 1.1 m, each
    /// 68 degrees wide and 41 high, seen one pixel to one of the headset's at its
    /// middle; four go to the largest scale at which they still fit in 210 degrees.
    #[test]
    fn full_hd_at_one_to_one() {
        let base = Limits::default();
        for n in 1..=3 {
            let desk = alike(n, 1920, 1080);
            let scale = largest_scale(Preset::Arc, &desk, None, None, None, &base, seen);
            assert_eq!(scale, Some(1.0), "{n}");
            let limits = Limits {
                sizes: seen(1.0),
                ..base
            };
            let (rows, radius) = rows(Preset::Arc, &desk, None, &limits);
            assert_eq!((rows.len(), radius), (1, RADIUS));
            for p in arrange(Preset::Arc, &desk, None, None, None, &limits).values() {
                let d = Vec3::new(p.position.x, 0.0, p.position.z).length();
                let wide = 2.0 * m::atan(p.width / 2.0 / d).to_degrees();
                let high = 2.0 * m::atan(p.height(desk[0].1) / 2.0 / d).to_degrees();
                assert!(
                    (wide - 68.0).abs() < 1.0 && (high - 41.0).abs() < 1.0,
                    "{wide} {high}"
                );
                let scale = crate::size::shown_scale(p.width, 1920, p.position.length(), 25.0);
                assert!((scale - 1.0).abs() < 0.01, "{scale}");
                assert!(in_view(p));
            }
        }
        let four = alike(4, 1920, 1080);
        let scale =
            largest_scale(Preset::Arc, &four, None, None, None, &base, seen).expect("a scale");
        assert!((0.7..0.85).contains(&scale), "{scale}");
        let limits = Limits {
            sizes: seen(scale),
            ..base
        };
        let (rows, radius) = rows(Preset::Arc, &four, None, &limits);
        assert_eq!((rows.len(), radius), (1, RADIUS));
    }

    /// Two rows: of full HD at 1:1 on the circle of 1.1 m, the row over the main one
    /// within 40 degrees of eye level; of QHD the one over would be out of view there,
    /// and at 1:1 the circle would have to grow, so both rows go to the largest scale
    /// that keeps it (about 0.93).
    #[test]
    fn two_rows_at_the_largest_scale_in_view() {
        let base = Limits::default();
        for (desk, least, most) in [
            (alike(6, 1920, 1080), 1.0, 1.0),
            (alike(4, 2560, 1440), 0.85, 0.97),
        ] {
            let at_one = Limits {
                sizes: seen(1.0),
                ..base
            };
            let (_, further) = rows(Preset::Arc, &desk, Some(1), &at_one);
            let scale = largest_scale(Preset::Arc, &desk, Some(1), None, None, &base, seen)
                .expect("a scale");
            assert!((least..=most).contains(&scale), "{scale}");
            assert_eq!(scale < 1.0, further > RADIUS, "{further}");
            let limits = Limits {
                sizes: seen(scale),
                ..base
            };
            let (rows, radius) = rows(Preset::Arc, &desk, Some(1), &limits);
            assert_eq!((rows.len(), radius), (2, RADIUS), "{rows:?}");
            let placed = arrange(Preset::Arc, &desk, Some(1), None, None, &limits);
            assert!(all_in_view(Preset::Arc, &placed));
            let top = highest(&placed);
            assert!((25.0..=40.0).contains(&top), "{top}");
        }
    }

    /// Every desk of one to three monitors of common sizes, every primary, every preset,
    /// with the laptop's lid and without, all at 1:1, the main one only or all within
    /// their limits: at the scale found, never above 1, the circle is the one it starts
    /// from, every monitor is in view and no row takes more than 210 degrees; where none
    /// is found, not even the smallest scale does.
    #[test]
    fn the_scale_found_keeps_the_circle_and_everything_in_view() {
        let main_only = |scale: f32| Sizes {
            main: Size::Seen { ppd: 20.0, scale },
            others: Size::STANDARD,
        };
        let within = |scale| bounded(20.0, scale);
        let sized: [&dyn Fn(f32) -> Sizes; 3] = [&seen, &main_only, &within];
        let lid = (99, PixelSize::new(2880, 1800));
        let base = Limits::default();
        let mut failures = Vec::new();
        let mut found = 0;
        for preset in [Preset::Arc, Preset::Overhead, Preset::Wall] {
            for desk in desks(1..=3) {
                for primary in std::iter::once(None).chain((0..desk.len() as u32).map(Some)) {
                    for (k, sized) in sized.iter().enumerate() {
                        for mirror in [None, Some(lid)] {
                            let case = format!("{preset:?} {desk:?} {primary:?} {k} {mirror:?}");
                            let Some(scale) =
                                largest_scale(preset, &desk, primary, mirror, None, &base, sized)
                            else {
                                let at = Limits {
                                    sizes: sized(MIN_SCALE),
                                    ..base
                                };
                                let (_, radius) = rows(preset, &desk, primary, &at);
                                let placed = arrange(preset, &desk, primary, mirror, None, &at);
                                if radius <= RADIUS && all_in_view(preset, &placed) {
                                    failures.push(format!("{case}: none, yet the least fits"));
                                }
                                continue;
                            };
                            found += 1;
                            let at = Limits {
                                sizes: sized(scale),
                                ..base
                            };
                            let (rows, radius) = rows(preset, &desk, primary, &at);
                            let placed = arrange(preset, &desk, primary, mirror, None, &at);
                            if !(MIN_SCALE..=1.0).contains(&scale)
                                || radius > RADIUS
                                || !all_in_view(preset, &placed)
                            {
                                failures.push(format!("{case}: {scale} on {radius}"));
                            }
                            if preset != Preset::Wall {
                                let (sorted, ..) = glued_rows(preset, &desk, primary, &at);
                                let w: Vec<f32> = sorted.iter().map(|m| m.1).collect();
                                for row in rows {
                                    if row_arc(&w[row.clone()], radius, 0.0) > ARC + 1e-4 {
                                        failures.push(format!("{case}: {row:?} too wide"));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{}:\n{}",
            failures.len(),
            failures.join("\n")
        );
        assert!(found > 1000, "{found}");
    }

    /// Every monitor within its limits on `ppd` pixels per degree, a scale up to 1
    /// asked for (see [`Size::Bounded`]).
    fn bounded(ppd: f32, scale: f32) -> Sizes {
        Sizes::all(Size::Bounded { ppd, scale })
    }

    /// The scale a monitor `width` metres wide for a stream `px` wide is made at on the
    /// circle of `radius`, its edges on it, on `ppd` pixels per degree.
    fn made_at(width: f32, px: u32, radius: f32, ppd: f32) -> f32 {
        let d = (radius * radius - width * width / 4.0).sqrt();
        crate::size::shown_scale(width, px, d, ppd)
    }

    /// The angle a monitor at `p` takes as seen from the eye, between its vertical edges,
    /// degrees.
    fn seen_wide(p: &Placement) -> f32 {
        let right = p.rotation * Vec3::X * (p.width / 2.0);
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize();
        let (l, r) = (flat(p.position - right), flat(p.position + right));
        m::acos(l.dot(r).clamp(-1.0, 1.0)).to_degrees()
    }

    /// Every desk of one to three monitors of common sizes, every primary, every preset,
    /// with the laptop's lid and without, on a Quest 3 and a Quest 3S, each within its
    /// limits at the largest scale found: none smaller than the standard size makes it
    /// (up to 1:1), none wider than 90 degrees unless another of its row is that large
    /// at the standard size (the row stays at one scale, the larger), and every row of
    /// more than one at one scale.
    #[test]
    fn within_limits_none_smaller_than_standard_none_too_wide_rows_glued() {
        let lid = (99, PixelSize::new(2880, 1800));
        let base = Limits::default();
        let mut failures = Vec::new();
        let (mut found, mut held) = (0, 0);
        for preset in [Preset::Arc, Preset::Overhead, Preset::Wall] {
            for desk in desks(1..=3) {
                for primary in std::iter::once(None).chain((0..desk.len() as u32).map(Some)) {
                    for ppd in [25.0, 20.0] {
                        for mirror in [None, Some(lid)] {
                            let case = format!("{preset:?} {desk:?} {primary:?} {ppd} {mirror:?}");
                            let sized = |scale| bounded(ppd, scale);
                            let Some(scale) =
                                largest_scale(preset, &desk, primary, mirror, None, &base, sized)
                            else {
                                continue;
                            };
                            found += 1;
                            let at = Limits {
                                sizes: sized(scale),
                                ..base
                            };
                            let (sorted, rows, _) = glued_rows(preset, &desk, primary, &at);
                            let made: Vec<f32> = sorted
                                .iter()
                                .zip(&desk)
                                .map(|(m, d)| made_at(m.1, d.1.w, RADIUS, ppd))
                                .collect();
                            let limit: Vec<(f32, f32)> = desk
                                .iter()
                                .map(|d| crate::size::bounds(ppd, d.1.w, RADIUS))
                                .collect();
                            for row in rows {
                                let least = row.clone().map(|i| limit[i].0).fold(0.0, f32::max);
                                for i in row.clone() {
                                    if made[i] < limit[i].0 - 1e-3 || made[i] > 1.0 + 1e-3 {
                                        failures.push(format!("{case}: {i} at {}", made[i]));
                                    }
                                    let wide = angular_width(sorted[i].1, RADIUS).to_degrees();
                                    if made[i] <= limit[i].1 + 1e-3 {
                                        if wide > 90.05 {
                                            failures.push(format!("{case}: {i} {wide} wide"));
                                        }
                                    } else if made[i] > least + 1e-3 {
                                        failures
                                            .push(format!("{case}: {i} past 90 at {}", made[i]));
                                    } else {
                                        held += 1;
                                    }
                                }
                                let first = made[row.start];
                                if row.clone().any(|i| (made[i] - first).abs() > 1e-3) {
                                    failures.push(format!("{case}: {row:?} {made:?} not glued"));
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{}:\n{}",
            failures.len(),
            failures.join("\n")
        );
        assert!(found > 1000 && held > 0, "{found} {held}");
    }

    /// The owner's desk (2026-11-26): two 2560x1440 and a 1440x2560 standing on end,
    /// with the laptop's lid and without, on a Quest 3. One scale for all made the
    /// large ones smaller than the standard size makes them (the lid under the primary
    /// held all at 0.65): within their limits none is smaller than the standard size
    /// shows it, none wider than 90 degrees, every monitor of the row in view, and where
    /// a scale is found the row at it and the lid in view too. Without the lid, as large
    /// as one row fits (0.93). A full HD one alone, 1:1.
    #[test]
    fn the_owners_desk_within_limits() {
        let ppd = 25.0;
        let desk = vec![
            (0, PixelSize::new(2560, 1440)),
            (1, PixelSize::new(2560, 1440)),
            (2, PixelSize::new(1440, 2560)),
        ];
        let lid = (99, PixelSize::new(2880, 1800));
        let base = Limits::default();
        let sized = |scale| bounded(ppd, scale);
        let shown = |p: &Placement, px: PixelSize| {
            crate::size::shown_scale(p.width, px.w, p.position.length(), ppd)
        };
        for primary in [None, Some(0), Some(1), Some(2)] {
            for mirror in [None, Some(lid)] {
                let case = format!("{primary:?} {mirror:?}");
                let scale = largest_scale(Preset::Arc, &desk, primary, mirror, None, &base, sized);
                let at = Limits {
                    sizes: scale.map_or_else(Sizes::default, sized),
                    ..base
                };
                let placed = arrange(Preset::Arc, &desk, primary, mirror, None, &at);
                let standard = arrange(Preset::Arc, &desk, primary, mirror, None, &base);
                let (rows, _) = rows(Preset::Arc, &desk, primary, &at);
                assert_eq!(rows, vec![0..3], "{case}");
                let scales: Vec<f32> = desk
                    .iter()
                    .map(|(id, px)| shown(&placed[id], *px))
                    .collect();
                for (id, px) in &desk {
                    let (now, was) = (shown(&placed[id], *px), shown(&standard[id], *px));
                    assert!(now >= was - 1e-3, "{case}: {id} at {now}, standard {was}");
                    let wide = seen_wide(&placed[id]);
                    assert!(wide <= 90.0, "{case}: {id} {wide} wide");
                    assert!(in_view(&placed[id]), "{case}: {id}");
                }
                if scale.is_some() {
                    assert!(
                        scales.iter().all(|s| (s - scales[0]).abs() < 0.01),
                        "{case}: {scales:?}"
                    );
                    assert!(placed.values().all(in_view), "{case}");
                }
                if mirror.is_none() {
                    assert!((0.9..1.0).contains(&scales[0]), "{case}: {scales:?}");
                }
            }
        }
        let full_hd = [(0, PixelSize::new(1920, 1080))];
        let scale = largest_scale(Preset::Arc, &full_hd, None, None, None, &base, sized);
        assert_eq!(scale, Some(1.0));
        let at = Limits {
            sizes: sized(1.0),
            ..base
        };
        let p = arrange(Preset::Arc, &full_hd, None, None, None, &at)[&0];
        assert!((shown(&p, full_hd[0].1) - 1.0).abs() < 0.01);
        let one = Limits {
            sizes: seen(1.0),
            ..base
        };
        assert_eq!(
            p,
            arrange(Preset::Arc, &full_hd, None, None, None, &one)[&0]
        );
    }

    /// `on_cylinder` as it was before a monitor wider than its circle stood on a wider
    /// one.
    fn on_cylinder_before(yaw: f32, y: f32, width: f32, radius: f32) -> Placement {
        let half = m::asin(width / 2.0 / radius);
        let r = radius * m::cos(half);
        let position = Vec3::new(r * m::sin(yaw), y, -r * m::cos(yaw));
        Placement {
            position,
            rotation: facing(position, Vec3::new(0.0, y, 0.0)),
            width,
        }
    }

    /// The scene that once gave the PC and the headset different rows (issue 702): a
    /// super ultrawide (5120 pixels, 2.5 m) on a circle of 1.2 m, narrower than it. It stands on the least radius, takes 120
    /// degrees there, and no NaN comes of it.
    #[test]
    fn a_monitor_wider_than_its_circle_stands_on_the_least_radius() {
        let w = 5120.0 * METRES_PER_PIXEL;
        let least = least_radius(w);
        for radius in [0.11, 0.5, 1.0, 1.2, w / 2.0 * 0.999] {
            assert!(on_cylinder_before(0.3, -0.08, w, radius).position.is_nan());
            let p = on_cylinder(0.3, -0.08, w, radius);
            assert_eq!(p, on_cylinder(0.3, -0.08, w, least), "{radius}");
            assert!(p.position.is_finite() && p.rotation.is_finite());
            let a = angular_width(w, radius);
            assert_eq!(a, angular_width(w, least), "{radius}");
            assert!(a <= MAX_ONE, "{radius}: {a}");
        }
        let one = row_arc(&[w, w], 1.0, 0.0);
        assert!(one.is_finite() && one <= 2.0 * MAX_ONE, "{one}");
    }

    /// Every monitor whose edges fit on the circle gets the same bits as before, up to
    /// one exactly as wide as its diameter and those whose `width / 2 / radius` rounds
    /// to 1; only the ones that came out NaN move. Widths of 1 to 8192 pixels (the
    /// widest stream the PC makes) at the standard size and three times it, on circles
    /// from the least a saved file allows (0.1 m) to 4 m.
    #[test]
    fn every_monitor_that_fits_its_circle_keeps_its_bits() {
        let mut moved = 0;
        let mut radii: Vec<f32> = (1..=40).map(|i| i as f32 * 0.1).collect();
        radii.push(RADIUS);
        for px in (1..=8192u32)
            .step_by(7)
            .chain([2560, 3840, 5120, 7680, 8192])
        {
            for scale in [1.0, 3.0] {
                let w = px as f32 * METRES_PER_PIXEL * scale;
                let edge = [w / 2.0, (w / 2.0).next_up(), (w / 2.0).next_down()];
                for &radius in radii.iter().chain(edge.iter()) {
                    let before = on_cylinder_before(0.7, 0.1, w, radius);
                    let now = on_cylinder(0.7, 0.1, w, radius);
                    assert!(now.position.is_finite(), "{w} on {radius}");
                    assert!(angular_width(w, radius).is_finite(), "{w} on {radius}");
                    if before.position.is_nan() {
                        moved += 1;
                        assert!(w / 2.0 / radius > 1.0, "{w} on {radius}");
                    } else {
                        let bits = |p: Placement| {
                            let (v, q) = (p.position, p.rotation);
                            [v.x, v.y, v.z, q.x, q.y, q.z, q.w, p.width].map(f32::to_bits)
                        };
                        assert_eq!(bits(before), bits(now), "{w} on {radius}");
                        assert_eq!(
                            angular_width(w, radius).to_bits(),
                            (2.0 * m::asin(w / 2.0 / radius)).to_bits(),
                            "{w} on {radius}"
                        );
                    }
                }
            }
        }
        assert!(moved > 0);
    }
}
