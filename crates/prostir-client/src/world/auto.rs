//! What "Auto" of the PC's monitor scales reads of the room (see `crate::autoscale`),
//! besides how large each monitor is shown (`World::shown_scale`): which ones are
//! glued edge to edge, and whether something is being moved. Nothing a frame asks
//! allocates.

use glam::Vec3;
use prostir_proto::state::DisplayId;

use super::World;
use crate::clarity;
use crate::ids::DisplayKey;
use crate::layout::{self, Placement};
use crate::settings::Settings;

/// Two monitors whose edges are this close where they go (metres) are glued: the
/// magnet leaves them edge to edge (`layout::stick`), a hand's tremor apart at most.
const GLUED_WITHIN: f32 = 0.03;

/// How many times as far as the other one of two monitors seen edge to edge may be: one
/// far behind another, its edge seen along it by chance, is not of its row.
const DEPTHS: std::ops::RangeInclusive<f32> = 0.5..=2.0;

/// A monitor not added yet: how it would be shown, and what it would be glued to (see
/// [`World::if_added`]).
#[derive(Debug, Clone, PartialEq)]
pub struct IfAdded {
    /// How many headset pixels a pixel of it would take.
    pub p: f32,
    /// The monitors it would stand edge to edge with.
    pub glued: Vec<DisplayKey>,
    /// The same as `p` of each monitor there is: to bring a new one into view, all may go
    /// further away.
    pub others: Vec<(DisplayKey, f32)>,
}

impl World {
    /// How a monitor of `size` pixels added now (the user looking along `gaze`) would
    /// be shown: where it goes once its picture comes, in the main row too, whose
    /// monitors then make room (its placeholder waits further away), all of them further
    /// away where that brings them into view. Tried and put back. None where the
    /// headset's pixels per degree are not known, or in cinema (new monitors are not
    /// placed there).
    pub fn if_added(&mut self, size: (u32, u32), gaze: Vec3, s: &Settings) -> Option<IfAdded> {
        let ppd = self.ppd.filter(|_| !self.cinema)?;
        // A number no display has: it is not there yet.
        let new = DisplayKey::new(self.pc()?, DisplayId(u32::MAX));
        let (place, into_row) = self.place_for_new(s, size, gaze);
        let (placements, sizes) = (self.placements.clone(), self.sizes.clone());
        let radius = self.radius;
        self.placements.insert(new, place);
        self.sizes.push((new, size.0, size.1));
        if into_row {
            self.make_room_for(s, new);
            self.further_into_view(s, &[]);
        }
        let (eye, curve) = (self.center.0, self.curve_radius(s));
        let at = |k: DisplayKey, w: u32, h: u32| {
            let p = self.placements.get(&k)?;
            let height = p.width * h as f32 / w.max(1) as f32;
            Some((p, height, clarity::shown(p, w, eye, curve, ppd)))
        };
        let added = at(new, size.0, size.1).map(|(place, height, p)| {
            let mut added = IfAdded {
                p,
                glued: Vec::new(),
                others: Vec::new(),
            };
            for &(k, w, h) in &self.lineup {
                if let Some((there, high, p)) = at(k, w, h) {
                    added.others.push((k, p));
                    if meet((place, height), (there, high), eye) {
                        added.glued.push(k);
                    }
                }
            }
            added
        });
        (self.placements, self.sizes, self.radius) = (placements, sizes, radius);
        added
    }

    /// A monitor is in a hand or being resized, or a profile is being switched to:
    /// nothing is settled.
    pub fn moving(&self) -> bool {
        self.carried() || self.switching()
    }

    /// Whether monitors `a` and `b` stand edge to edge where they go, side by side or
    /// one over the other (see [`meet`]).
    pub fn glued(&self, a: DisplayKey, b: DisplayKey) -> bool {
        let (Some(pa), Some(pb)) = (self.placements.get(&a), self.placements.get(&b)) else {
            return false;
        };
        let (ha, hb) = (self.height_of(a), self.height_of(b));
        meet((pa, ha), (pb, hb), self.center.0)
    }
}

/// Whether `a` and `b` (place, height) stand edge to edge: in the room, a corner of one
/// on an edge of the other; or as seen from `eye`, where a window goes over the seam.
/// The edges of a monitor made larger where it stands, or of a wide flat one, are
/// further from the eye than its neighbours' they are seen to meet.
fn meet(a: (&Placement, f32), b: (&Placement, f32), eye: Vec3) -> bool {
    if a.1 <= 0.0 || b.1 <= 0.0 {
        return false;
    }
    let (ca, cb) = (corners(a.0, a.1), corners(b.0, b.1));
    near_edges(&ca, &cb)
        || near_edges(&cb, &ca)
        || (DEPTHS.contains(&(a.0.position.distance(eye) / b.0.position.distance(eye).max(0.05)))
            && layout::seen_edge_to_edge(a, b, eye))
}

/// The corners of flat monitor `p`, `h` metres high, in order round it.
fn corners(p: &Placement, h: f32) -> [Vec3; 4] {
    let (x, y) = (p.width / 2.0, h / 2.0);
    [(-x, -y), (x, -y), (x, y), (-x, y)]
        .map(|(a, b)| p.position + p.rotation * Vec3::new(a, b, 0.0))
}

/// Whether a corner of `of` lies on an edge of `to`, within [`GLUED_WITHIN`].
fn near_edges(of: &[Vec3; 4], to: &[Vec3; 4]) -> bool {
    of.iter()
        .any(|&c| (0..4).any(|i| to_segment(c, to[i], to[(i + 1) % 4]) <= GLUED_WITHIN))
}

/// The distance from `p` to the segment from `a` to `b`.
fn to_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len = ab.length_squared();
    let t = if len > 0.0 {
        ((p - a).dot(ab) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    fn flat(x: f32, y: f32, width: f32) -> Placement {
        Placement {
            position: Vec3::new(x, y, -1.0),
            rotation: Quat::IDENTITY,
            width,
        }
    }

    /// Side by side, one over two, a gap: glued only edge to edge.
    #[test]
    fn edges_that_touch_are_glued() {
        let h = 0.36;
        let left = corners(&flat(-0.32, 0.0, 0.64), h);
        let right = corners(&flat(0.32, 0.0, 0.64), h);
        assert!(near_edges(&left, &right) || near_edges(&right, &left));
        let over = corners(&flat(0.0, 0.36, 0.64), h);
        assert!(near_edges(&left, &over) || near_edges(&over, &left));
        let apart = corners(&flat(1.2, 0.0, 0.64), h);
        assert!(!near_edges(&left, &apart) && !near_edges(&apart, &left));
    }
}
