//! Room made for a monitor while it is resized: the others out of its way, at every
//! step and as little as it takes, so no two ever cut into each other.
//!
//! Each step is worked out from where everything stood when the resize began, not from
//! the step before: the others stand where they stood until the resized one reaches
//! them, and go back as it gets smaller again, with no drift. (`make_room` is for one
//! change at once: a monitor put into a row. It moves by whole rules, over or under a
//! row and further away, which would jump as a hand resizes.)

#![forbid(unsafe_code)]

use std::collections::HashMap;

use prostir_layout::space::{
    CUT_SLACK, Frame, PixelSize, Seen, azimuth, cuts, seen_corners, seen_over, unwrap,
};

use super::arrange::{along_row, lifted};
use super::{Key, Placement};

/// How much more of a monitor's face another may come to be seen over or behind: half a
/// millimetre along an edge a metre and a half long (two in all but one plane, a hair
/// turned, do not cut into each other there).
const SEEN_SLACK: f64 = 0.0003;

/// How close to the least it takes a monitor is pushed (metres on a wall or up and
/// down, radians round the eye).
const NEAR: f32 = 5e-5;

/// The furthest one push may go up, down or along a wall (metres).
const FAR: f32 = 20.0;

/// How many pushes from the resized monitor one is that was not pushed.
const STANDS: u32 = u32::MAX;

/// A monitor of the arrangement.
#[derive(Debug, Clone, Copy)]
struct Part<K> {
    id: K,
    px: PixelSize,
    /// Where it stood when the resize began, and as seen there.
    was: Placement,
    seen: Seen<()>,
    /// Where the last step that fitted left it.
    now: Placement,
    /// Where the step being worked out puts it.
    at: Placement,
    /// How many pushes from the resized monitor it is (0: that one, and what goes along
    /// with it; [`STANDS`]: not pushed). The one further on gives way.
    depth: u32,
    /// How far round the eye it went from where it stood (radians, positive to the
    /// right).
    turned: f64,
    /// One of those moved as one piece (the PC's own displays).
    piece: bool,
    /// It moved in this step: what it reaches into is to be looked at.
    look: bool,
    /// A step moved it since the resize began.
    moved: bool,
}

impl<K> Part<K> {
    fn height(&self, p: &Placement) -> f32 {
        p.height(self.px)
    }
}

/// The way a monitor pushes another out of its way, as the two stood: round the eye (on
/// a wall along it) to the right or the left, or up or down.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Across(f32),
    Up(f32),
}

/// The arrangement as a resize began, and as its steps leave it. Takes no memory once
/// large enough.
#[derive(Debug)]
pub struct Apart<K> {
    parts: Vec<Part<K>>,
    frame: Frame,
    wall: bool,
}

impl<K> Default for Apart<K> {
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            frame: Frame::upright(glam::Vec3::ZERO, 0.0),
            wall: false,
        }
    }
}

impl<K: Key> Apart<K> {
    /// A resize begins: the placed ones of `monitors` (id, pixel size) but those to
    /// `skip` stand where `placements` says, seen from `frame`, on a wall or round the
    /// eye. Those `piece` says move as one.
    pub fn begin(
        &mut self,
        placements: &HashMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        (frame, wall): (Frame, bool),
        piece: impl Fn(K) -> bool,
        skip: impl Fn(K) -> bool,
    ) {
        self.frame = frame;
        self.wall = wall;
        self.parts.clear();
        for &(id, w, h) in monitors {
            let Some(&p) = placements.get(&id).filter(|_| !skip(id)) else {
                continue;
            };
            let px = PixelSize::new(w, h);
            let local = frame.unplace(p);
            let corners = local.corners(local.height(px)).map(|c| c.as_dvec3());
            self.parts.push(Part {
                id,
                px,
                was: p,
                seen: seen_corners((), corners, azimuth(local.position.as_dvec3())),
                now: p,
                at: p,
                depth: STANDS,
                turned: 0.0,
                piece: piece(id),
                look: false,
                moved: false,
            });
        }
    }

    /// Whether the arrangement still is what the last step made of the one the resize
    /// began with, so the next may go on from that one: the same monitors (but those to
    /// `skip`), seen the same way, where that step left them. Else something else moved
    /// one, and the resize is to begin anew.
    pub fn stands(
        &self,
        placements: &HashMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        (frame, wall): (Frame, bool),
        skip: impl Fn(K) -> bool,
    ) -> bool {
        let mut parts = self.parts.iter();
        self.frame == frame
            && self.wall == wall
            && monitors
                .iter()
                .filter_map(|m| Some((m, placements.get(&m.0).filter(|_| !skip(m.0))?)))
                .all(|(&(id, w, h), p)| {
                    parts
                        .next()
                        .is_some_and(|a| a.id == id && a.px == PixelSize::new(w, h) && a.now == *p)
                })
            && parts.next().is_none()
    }

    /// Where monitor `id` stood when the resize began.
    pub fn was(&self, id: K) -> Option<Placement> {
        self.parts.iter().find(|a| a.id == id).map(|a| a.was)
    }

    /// The monitors a step moved since the resize began, also where the last one put
    /// them back.
    pub fn moved(&self) -> impl Iterator<Item = K> + '_ {
        self.parts.iter().filter(|a| a.moved).map(|a| a.id)
    }

    /// Where the last step that fitted left each monitor.
    pub fn now(&self) -> impl Iterator<Item = (K, Placement)> + '_ {
        self.parts.iter().map(|a| (a.id, a.now))
    }

    /// One step: the resized monitor, and what goes along with it, go where `to` says
    /// (from where they stood; none for the others), and each of the others that one
    /// moved cuts into, or is seen over or behind where it was not, is pushed just
    /// clear of it, and so on for what that one then reaches. Beside it, along the row
    /// (it stays edge to edge); over or under it, up or down. Those moved as one piece
    /// go together, but when one of them is resized itself. Whether all that fits, each
    /// one pushed where `fits` (where it stood, where it goes, its height over its
    /// width) lets it stand; where not, nothing changed.
    pub fn step(
        &mut self,
        to: impl Fn(K, &Placement) -> Option<Placement>,
        fits: impl Fn(&Placement, &Placement, f32) -> bool,
    ) -> bool {
        let mut pieces = true;
        for i in 0..self.parts.len() {
            let a = &mut self.parts[i];
            let goes = to(a.id, &a.was);
            a.at = goes.unwrap_or(a.was);
            a.depth = if goes.is_some() { 0 } else { STANDS };
            a.look = goes.is_some();
            pieces &= !(goes.is_some() && a.piece);
            let az = azimuth(self.frame.to_local(a.at.position).as_dvec3());
            let az_was = azimuth(self.frame.to_local(a.was.position).as_dvec3());
            a.turned = if goes.is_some() {
                unwrap(az - az_was, 0.0)
            } else {
                0.0
            };
        }
        let n = self.parts.len();
        // Each push goes further away from the resized one: a bound against two that
        // would keep pushing each other.
        let mut left = 8 * n;
        // Nearest to the resized one first.
        while let Some(m) = (0..n)
            .filter(|&i| self.parts[i].look)
            .min_by_key(|&i| self.parts[i].depth)
        {
            self.parts[m].look = false;
            for o in 0..n {
                if o == m || self.together(m, o, pieces) || !self.trouble(m, o, 0.0) {
                    continue;
                }
                if left == 0 {
                    return false;
                }
                left -= 1;
                let (by, gives) = if self.parts[m].depth > self.parts[o].depth {
                    (o, m)
                } else {
                    (m, o)
                };
                if !self.push(by, gives, pieces, &fits) {
                    return false;
                }
                if self.parts[m].look {
                    break;
                }
            }
        }
        for a in &mut self.parts {
            a.now = a.at;
            a.moved |= a.now != a.was;
        }
        true
    }

    /// Whether `a` and `b` move as one: both as the resize takes them, or of one piece.
    fn together(&self, a: usize, b: usize, pieces: bool) -> bool {
        let (a, b) = (&self.parts[a], &self.parts[b]);
        (a.depth == 0 && b.depth == 0) || (pieces && a.piece && b.piece)
    }

    /// Whether two monitors, as they stand in this step, each `more` larger on every
    /// side, cut into each other, or one is seen over the other more than it was.
    fn trouble(&self, a: usize, b: usize, more: f32) -> bool {
        let (a, b) = (&self.parts[a], &self.parts[b]);
        let eye = self.frame.eye;
        let over = |p: &Placement, q: &Placement| {
            let (ph, qh) = (a.height(p), b.height(q));
            seen_over(p, ph, q, qh, eye).max(seen_over(q, qh, p, ph, eye))
        };
        let larger = |part: &Part<K>| {
            let width = part.at.width + 2.0 * more;
            let height = part.height(&part.at) + 2.0 * more;
            (Placement { width, ..part.at }, height)
        };
        let ((p, ph), (q, qh)) = (larger(a), larger(b));
        if cuts(&p, ph, &q, qh) {
            return true;
        }
        let now = over(&a.at, &b.at);
        now > SEEN_SLACK && now > over(&a.was, &b.was) + SEEN_SLACK
    }

    /// The way `by` pushes `o`, as the two stood: across where they stood no less apart
    /// sideways than up and down (as for rows, see `prostir_layout::rows`).
    fn way(&self, by: usize, o: usize) -> Way {
        let (a, b) = (&self.parts[by].seen, &self.parts[o].seen);
        let mid = unwrap(b.center_x(), a.center_x()) - a.center_x();
        let aside = mid.abs() - (a.width() + b.width()) / 2.0;
        let over = (a.bottom - b.top).max(b.bottom - a.top);
        if aside >= over {
            Way::Across(if mid < 0.0 { -1.0 } else { 1.0 })
        } else {
            Way::Up(if b.center_y() < a.center_y() {
                -1.0
            } else {
                1.0
            })
        }
    }

    /// `p` pushed `t` further the way `way`.
    fn pushed(&self, p: Placement, way: Way, t: f32) -> Placement {
        match way {
            Way::Across(side) => along_row(p, &self.frame, self.wall, side * t, side * t),
            Way::Up(up) => lifted(p, &self.frame, up * t),
        }
    }

    /// `gives`, and the piece it is of, pushed just clear of `by`. Whether that fits.
    fn push(
        &mut self,
        by: usize,
        gives: usize,
        pieces: bool,
        fits: &impl Fn(&Placement, &Placement, f32) -> bool,
    ) -> bool {
        let way = self.way(by, gives);
        let round = matches!(way, Way::Across(_)) && !self.wall;
        if let Way::Across(side) = way
            && round
        {
            // Past the point behind the user it would come round to the other side.
            let (a, b) = (&self.parts[by], &self.parts[gives]);
            let stood = unwrap(b.seen.center_x(), a.seen.center_x()) - a.seen.center_x();
            let apart = f64::from(side) * (stood + b.turned - a.turned);
            if apart > std::f64::consts::PI {
                return false;
            }
        }
        let n = self.parts.len();
        let moves = |s: &Self, i: usize| i == gives || (i != by && s.together(gives, i, pieces));
        let blocked = |s: &mut Self, t: f32| {
            for i in 0..n {
                if !moves(s, i) {
                    continue;
                }
                let from = s.parts[i].at;
                s.parts[i].at = s.pushed(from, way, t);
                // Clear by the slack too: edge to edge, not into it by that much (a
                // group made larger as one piece would make that larger).
                let hit = s.trouble(by, i, CUT_SLACK);
                s.parts[i].at = from;
                if hit {
                    return true;
                }
            }
            false
        };
        let most = if round { std::f32::consts::PI } else { FAR };
        let (mut lo, mut hi) = (0.0, 0.001);
        while blocked(self, hi) {
            lo = hi;
            hi *= 2.0;
            if hi > most {
                return false;
            }
        }
        while hi - lo > NEAR {
            let mid = (lo + hi) / 2.0;
            if blocked(self, mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let depth = self.parts[by].depth.saturating_add(1);
        for i in 0..n {
            if !moves(self, i) {
                continue;
            }
            let at = self.pushed(self.parts[i].at, way, hi);
            let a = &mut self.parts[i];
            a.at = at;
            if let Way::Across(side) = way
                && round
            {
                a.turned += f64::from(side * hi);
            }
            // Those not pushed yet, and one that gave way to one as far on.
            if a.depth == STANDS || a.depth < depth {
                a.depth = depth;
            }
            a.look = true;
            if !fits(&a.was, &a.at, a.px.aspect()) {
                return false;
            }
        }
        true
    }
}
