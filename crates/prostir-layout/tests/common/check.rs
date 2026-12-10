//! The checker of the invariants of `plans/layout-math.md` for a plan and its rows, and
//! the continuity measure of how the mouse crosses where monitors meet as seen. A check
//! that fails returns a text naming the invariant, so a failing case says what broke.

use prostir_layout::desk::{self, Desk, Size, Spot, View, need};
use prostir_layout::rows::KEEP;
use prostir_layout::space::Side;

use super::generator::Scene;
use super::pipeline::spot;

// ---------------------------------------------------------------- the invariants

/// D1: nothing overlaps.
pub fn no_overlap(plan: &[Spot<u8>]) -> Result<(), String> {
    for (i, a) in plan.iter().enumerate() {
        for b in &plan[i + 1..] {
            if a.overlaps(b) {
                return Err(format!("D1: {a:?} overlaps {b:?}"));
            }
        }
    }
    Ok(())
}

/// D2: every output once, at its size.
pub fn complete(plan: &[Spot<u8>], wanted: &[(u8, Size)]) -> Result<(), String> {
    let mut got: Vec<(u8, Size)> = plan
        .iter()
        .map(|s| (s.id, Size { w: s.w, h: s.h }))
        .collect();
    got.sort_by_key(|g| g.0);
    let mut want = wanted.to_vec();
    want.sort_by_key(|g| g.0);
    want.dedup_by_key(|g| g.0);
    if got != want {
        return Err(format!("D2: placed {got:?}, wanted {want:?}"));
    }
    Ok(())
}

/// D3: the desktop starts at 0,0.
pub fn at_origin(plan: &[Spot<u8>]) -> Result<(), String> {
    let x = plan.iter().map(|s| s.x).min();
    let y = plan.iter().map(|s| s.y).min();
    if plan.is_empty() || (x == Some(0) && y == Some(0)) {
        Ok(())
    } else {
        Err(format!("D3: starts at {x:?},{y:?}"))
    }
}

/// D4 and D5: within each piece of a row (see `desk::pieces_of`), neighbours side by
/// side, left to right, sharing at least `need` of their edge (never a corner-only
/// touch); D11 for the pieces of a row: left to right without overlapping.
pub fn rows_side_by_side(plan: &[Spot<u8>], pieces: &[Vec<Vec<u8>>]) -> Result<(), String> {
    for row in pieces {
        for piece in row {
            for w in piece.windows(2) {
                let (Some(a), Some(b)) = (spot(plan, w[0]), spot(plan, w[1])) else {
                    continue;
                };
                if b.x != a.right() {
                    return Err(format!("D4: {a:?} and {b:?} of a row are not side by side"));
                }
                if a.along(&b) < need(a.h, b.h) {
                    return Err(format!(
                        "D5: {a:?} and {b:?} share {} of an edge",
                        a.along(&b)
                    ));
                }
            }
        }
        for w in row.windows(2) {
            let (Some(a), Some(b)) = (
                w[0].last().and_then(|&k| spot(plan, k)),
                w[1].first().and_then(|&k| spot(plan, k)),
            ) else {
                continue;
            };
            if b.x < a.right() {
                return Err(format!(
                    "D11: pieces {:?} and {:?} of a row overlap across",
                    w[0], w[1]
                ));
            }
        }
    }
    Ok(())
}

/// D7: a row above another is above it where they overlap across.
pub fn rows_in_order(plan: &[Spot<u8>], rows: &[Vec<u8>]) -> Result<(), String> {
    let row_of = |id: u8| rows.iter().position(|r| r.contains(&id));
    for a in plan {
        for b in plan {
            if let (Some(ra), Some(rb)) = (row_of(a.id), row_of(b.id))
                && ra < rb
                && a.across(b) > 0
                && a.bottom() > b.y
            {
                return Err(format!(
                    "D7: {a:?} (row {ra}) is not above {b:?} (row {rb})"
                ));
            }
        }
    }
    Ok(())
}

/// D8: the mouse reaches every output from every other through edges it can cross.
pub fn connected(plan: &[Spot<u8>]) -> Result<(), String> {
    if plan.len() <= 1 {
        return Ok(());
    }
    let mut reached = vec![false; plan.len()];
    reached[0] = true;
    let mut stack = vec![0];
    while let Some(i) = stack.pop() {
        for j in 0..plan.len() {
            if !reached[j] && plan[i].crossing(&plan[j]).is_some() {
                reached[j] = true;
                stack.push(j);
            }
        }
    }
    let lost: Vec<u8> = plan
        .iter()
        .zip(&reached)
        .filter(|(_, r)| !**r)
        .map(|(s, _)| s.id)
        .collect();
    if lost.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "D8: {lost:?} cannot be reached from {}",
            plan[0].id
        ))
    }
}

/// D11: within a row, left to right as listed.
pub fn rows_in_their_order(plan: &[Spot<u8>], rows: &[Vec<u8>]) -> Result<(), String> {
    for row in rows {
        let xs: Vec<i32> = row
            .iter()
            .filter_map(|&id| spot(plan, id))
            .map(|s| s.x)
            .collect();
        if xs.windows(2).any(|w| w[0] >= w[1]) {
            return Err(format!("D11: row {row:?} is out of order: {xs:?}"));
        }
    }
    Ok(())
}

/// D12: planning the plan again (as the PC does from `SetLayout`) gives the same plan.
pub fn idempotent(
    desk: &Desk<u8>,
    plan: &[Spot<u8>],
    size: impl Fn(u8) -> Option<Size>,
) -> Result<(), String> {
    let again = desk::plan(desk, size, &desk::as_boxes(plan));
    let mut a = plan.to_vec();
    let mut b = again;
    a.sort_by_key(|s| s.id);
    b.sort_by_key(|s| s.id);
    if a == b {
        Ok(())
    } else {
        let moved: Vec<String> = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x != y)
            .map(|(x, y)| format!("{} {},{} -> {},{}", x.id, x.x, x.y, y.x, y.y))
            .collect();
        Err(format!("D12: planned again, moved {moved:?}"))
    }
}

/// R1: neighbours in a row share at least `least` of the shorter of their facing edges
/// as seen, the right one seen right of the left one.
pub fn rows_are_rows(view: &impl View<u8>, rows: &[Vec<u8>], least: f64) -> Result<(), String> {
    for row in rows {
        for w in row.windows(2) {
            match view.relate(w[0], w[1], Side::Right) {
                Some(r) if r.seam >= least - 1e-9 => {}
                Some(r) => {
                    return Err(format!(
                        "R1: {} and {} share {:.3} of the shorter edge in row {row:?}",
                        w[0], w[1], r.seam
                    ));
                }
                None => {
                    return Err(format!(
                        "R1: {} is listed left of {} but is not seen left of it",
                        w[0], w[1]
                    ));
                }
            }
        }
    }
    Ok(())
}

/// R2: every monitor in exactly one row.
pub fn rows_partition(ids: &[u8], rows: &[Vec<u8>]) -> Result<(), String> {
    let mut listed: Vec<u8> = rows.iter().flatten().copied().collect();
    listed.sort_unstable();
    let mut want = ids.to_vec();
    want.sort_unstable();
    want.dedup();
    if listed == want {
        Ok(())
    } else {
        Err(format!("R2: rows {rows:?} for {want:?}"))
    }
}

pub const ROW_KEEP: f64 = KEEP;

// ---------------------------------------------------------------- continuity

/// How the mouse crosses where monitors meet as seen.
#[derive(Debug, Clone, Default)]
pub struct Continuity {
    /// Pairs that meet as seen but do not share that edge on the desktop.
    pub lost: Vec<(u8, u8, Side)>,
    /// Points of seams that meet as seen where the mouse is stopped on the desktop.
    pub blocked: usize,
    pub samples: usize,
    /// The largest placement error at the middle of a seam, in pixels of the monitor
    /// entered: between neighbours of a row (side by side), and between rows.
    pub side_error: f64,
    pub stack_error: f64,
    /// The pair with the largest side error.
    pub side_worst: Option<(u8, u8, f64)>,
    /// The largest of these errors over what is lined up there (`desk::step` of the
    /// shorter edge along a seam in a row, `desk::noise` between rows, plus a pixel): at
    /// most 1 where the plan reproduces the seam as seen.
    pub side_ratio: f64,
    pub stack_ratio: f64,
    /// The largest jump anywhere along a seam where the mouse crosses: pixels of the
    /// monitor it enters, degrees as seen, metres on that monitor. Beyond the error at
    /// the middle, this is how differently the two monitors spread their pixels over
    /// the angle they share (the geometry, not the plan).
    pub max_px: f64,
    pub max_deg: f64,
    pub max_m: f64,
    /// The pair with the largest jump, and the jump in pixels.
    pub worst: Option<(u8, u8, Side, f64)>,
}

impl Continuity {
    pub fn add(&mut self, o: &Continuity) {
        self.lost.extend(o.lost.iter().copied());
        self.blocked += o.blocked;
        self.samples += o.samples;
        if o.side_error > self.side_error {
            self.side_error = o.side_error;
            self.side_worst = o.side_worst;
        }
        self.stack_error = self.stack_error.max(o.stack_error);
        self.side_ratio = self.side_ratio.max(o.side_ratio);
        self.stack_ratio = self.stack_ratio.max(o.stack_ratio);
        if o.max_px > self.max_px {
            self.max_px = o.max_px;
            self.worst = o.worst;
        }
        self.max_deg = self.max_deg.max(o.max_deg);
        self.max_m = self.max_m.max(o.max_m);
    }
}

/// For every pair that meets as seen (edges within `gap`, sharing `seam` of the shorter
/// edge, see `Room::touches`): whether the desktop has them meeting on the same side,
/// and where the mouse crosses, how far (in the monitor it enters) from the point seen
/// next to where it left: at the middle of the seam (the plan's placement error) and
/// anywhere along it.
pub fn continuity(scene: &Scene, plan: &[Spot<u8>], gap: f64, seam: f64) -> Continuity {
    let room = scene.room();
    let mut c = Continuity::default();
    for t in room.touches(gap, seam) {
        let (Some(a), Some(b)) = (spot(plan, t.a), spot(plan, t.b)) else {
            continue;
        };
        let meets = match t.side {
            Side::Right => b.x == a.right() && a.along(&b) > 0,
            Side::Left => b.right() == a.x && a.along(&b) > 0,
            Side::Above => b.bottom() == a.y && a.across(&b) > 0,
            Side::Below => b.y == a.bottom() && a.across(&b) > 0,
        };
        if !meets {
            c.lost.push((t.a, t.b, t.side));
            continue;
        }
        let b_side = t.side.opposite();
        let mpp = room.metres_per_pixel(t.b, b_side).unwrap_or(0.0);
        let points = room.seam(t.a, t.b, t.side, 9);
        for (j, (pa, pb)) in points.iter().copied().enumerate() {
            c.samples += 1;
            // Where the cursor goes on the desktop, in `b`'s pixels along its edge.
            let (entered, extent) = match t.side {
                Side::Left | Side::Right => (f64::from(a.y) + pa - f64::from(b.y), f64::from(b.h)),
                Side::Above | Side::Below => (f64::from(a.x) + pa - f64::from(b.x), f64::from(b.w)),
            };
            let px = (entered - pb).abs();
            if j == points.len() / 2 {
                match t.side {
                    Side::Left | Side::Right => {
                        if px > c.side_error {
                            c.side_error = px;
                            c.side_worst = Some((t.a, t.b, px));
                        }
                        let allowed = f64::from(desk::step(a.h.min(b.h)) + 1);
                        c.side_ratio = c.side_ratio.max(px / allowed);
                    }
                    Side::Above | Side::Below => {
                        c.stack_error = c.stack_error.max(px);
                        let allowed = f64::from(desk::noise(a.w.min(b.w)) + 1);
                        c.stack_ratio = c.stack_ratio.max(px / allowed);
                    }
                }
            }
            if entered < 0.0 || entered >= extent {
                c.blocked += 1;
                continue;
            }
            let deg = match (
                room.angle_along(t.b, b_side, entered),
                room.angle_along(t.b, b_side, pb),
            ) {
                (Some(x), Some(y)) => (x - y).abs().to_degrees(),
                _ => 0.0,
            };
            if px > c.max_px {
                c.max_px = px;
                c.worst = Some((t.a, t.b, t.side, px));
            }
            c.max_deg = c.max_deg.max(deg);
            c.max_m = c.max_m.max(px * mpp);
        }
    }
    c
}
