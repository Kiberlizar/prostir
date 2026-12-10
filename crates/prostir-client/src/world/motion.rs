//! How the arrangement moves as a whole: following the head, bringing the monitors into
//! view, lining them up and swapping them, and what a frame does: easing the drawn places
//! towards where the monitors go, fading them in, how sharp each layer is, the order they
//! are drawn in and their brightness.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::clarity::Quality;
use crate::ids::{DisplayKey, Thing};
use crate::layout::Placement;
use crate::settings::{Preset, Settings};
use crate::{clarity, layout};
use glam::Vec3;
use log::info;
use prostir_layout::m;
use std::collections::BTreeMap;
use std::time::Instant;

use super::{Clear, HIDDEN, World, shown_at, stream, streams, window};

/// Focus mode: how bright a monitor without the mouse is.
const DIMMED: f32 = 0.4;

impl World {
    // ---- Moving it all ----

    /// Follow mode: once the head has turned (or moved) well away from where the
    /// monitors face, the whole arrangement glides after it until it is in front again.
    /// Small head movements leave it still, so reading is not disturbed.
    pub fn follow_head(&mut self, s: &Settings, dt: f32, (head, forward): (Vec3, Vec3)) {
        const START_TURN: f32 = 0.35; // about 20°
        const START_MOVE: f32 = 0.25; // metres
        if !s.follow || self.placements.is_empty() || self.holding() {
            self.following = false;
            return;
        }
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let yaw = m::atan2(-flat.x, -flat.z);
        let (pos, center_yaw) = self.center;
        let mut turn = yaw - center_yaw;
        turn =
            (turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let shift = Vec3::new(head.x - pos.x, 0.0, head.z - pos.z);
        if self.follow_hold {
            if turn.abs() < START_TURN && shift.length() < START_MOVE {
                self.follow_hold = false;
            }
            return;
        }
        if !self.following && (turn.abs() > START_TURN || shift.length() > START_MOVE) {
            self.following = true;
        }
        if !self.following {
            return;
        }
        // Ease towards the head: about a third of a second to catch up.
        let k = (dt * 3.0).min(1.0);
        let step_turn = turn * k;
        let step_shift = shift * k;
        let new_pos = pos + step_shift;
        for p in self.placements.values_mut() {
            // Its rotation unit after every step (see `layout::carried`): thousands of
            // steps of following must not leave one that the last bits of a float have
            // made other than a turn, nor a seam "Line up" closed no longer seen closed.
            *p = layout::carried(p, (pos, 0.0), (new_pos, step_turn));
        }
        self.center = (new_pos, center_yaw + step_turn);
        if turn.abs() < 0.02 && shift.length() < 0.02 {
            self.following = false;
            self.save_layout();
        }
    }

    /// Follow mode was switched (`s` says how): it starts without waiting, and the
    /// arrangement where following left it is kept.
    pub fn follow_chosen(&mut self, s: &Settings) {
        self.follow_hold = false;
        if !s.follow {
            self.save_layout();
        }
    }

    /// Turns the whole arrangement around the user so the primary monitor is straight
    /// ahead, keeping how the monitors stand to each other. In cinema, or with nothing
    /// placed, lays it all out in front.
    pub fn recenter(&mut self, s: &Settings, (head, forward): (Vec3, Vec3), now: Instant) {
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let yaw = m::atan2(-flat.x, -flat.z);
        if self.cinema || self.placements.is_empty() {
            self.center = (head, yaw);
            self.arrange_all(s, now);
            return;
        }
        let (old_pos, _) = self.center;
        // Straight ahead goes the primary monitor (else the middle of the monitors).
        let ids: Vec<DisplayKey> = self.lineup.iter().map(|m| m.0).collect();
        let ahead =
            layout::ahead(&self.placements, &ids, self.primary(), old_pos).unwrap_or(self.center.1);
        for p in self.placements.values_mut() {
            *p = layout::carried(p, (old_pos, ahead), (head, yaw));
        }
        self.center = (head, yaw);
        self.save_layout();
        self.send_layout(now);
    }

    /// "Reset": the monitors as the chosen layout makes them, in front of the user
    /// where they look now (`head`, `forward`), at their standard size, and the
    /// layout's tilt; cinema makes its view anew. Window panels, another PC's
    /// displays and what the hands held stay out of it (what they held is let go).
    pub fn reset_arrangement(&mut self, s: &Settings, (head, forward): (Vec3, Vec3), now: Instant) {
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        self.center = (head, m::atan2(-flat.x, -flat.z));
        self.preset_chosen(s, now);
    }

    /// The A button: lines up what the user arranged by hand, row by row (see
    /// `layout::line_up`), instead of replacing it with the preset: every row keeps its
    /// place and the way it stands, tilted back or overhead too; but a monitor out of
    /// view is brought into view (see [`Self::bring_into_view`] and
    /// [`Self::further_into_view`]). Cinema rebuilds its own view. What the hands held
    /// is let go.
    pub fn tidy_up(&mut self, s: &Settings, now: Instant) {
        if self.cinema || self.placements.is_empty() {
            self.arrange_all(s, now);
            return;
        }
        let lined = self.line_up_rows(s);
        let glued = if self.bring_into_view(s) {
            self.line_up_rows(s)
        } else {
            lined
        };
        self.further_into_view(s, &glued);
        self.pc_clear_due = true;
        self.pc_base.clear();
        self.pc_by_hand = false;
        self.rearranged = true;
        self.drop_holds();
        self.save_layout();
        self.send_layout(now);
    }

    /// Every monitor alone in a row whose middle is out of view (right over the head,
    /// say) placed again as a new one would be, near where it was around the user: by
    /// another row, or into the main row with its neighbours making room (see
    /// `layout::place_in_view`). The PC's own displays stay with their group. Whether
    /// any moved.
    fn bring_into_view(&mut self, s: &Settings) -> bool {
        let group: Vec<DisplayKey> = self.physical().iter().map(|p| p.0).collect();
        let monitors: Vec<(DisplayKey, u32, u32)> = self
            .sizes
            .iter()
            .filter(|m| !group.contains(&m.0))
            .copied()
            .collect();
        let at = (self.center, self.tilt);
        let out = layout::alone_out_of_view(&self.placements, &monitors, at, self.sent_rows());
        let mut moved = false;
        for id in out {
            let (Some(was), Some(&(_, w, h))) = (
                self.placements.remove(&id),
                monitors.iter().find(|m| m.0 == id),
            ) else {
                continue;
            };
            let gaze = layout::level_towards(&was, at);
            let (p, push) = self.place_in_view(s, (w, h), gaze, true);
            // Only for a place in view: else it stays where the person left it.
            if !push && !layout::in_view(&p, at) {
                self.placements.insert(id, was);
                continue;
            }
            info!("monitor {id} out of view, placed again");
            self.placements.insert(id, p);
            if push {
                self.make_room_for(s, id);
            }
            moved = true;
        }
        moved
    }

    /// A monitor still out of view (rows of ordinary monitors stacked high, say): the
    /// whole arrangement further away, as a preset takes it (see
    /// `prostir_layout::circle`), each monitor where it was around the user and so seen
    /// nearer eye level (see `layout::further`), and lined up again, the rows glued as
    /// it stood kept glued (their seams, opened in the room by the carry, close again);
    /// the PC's own displays carried as one piece, window panels left where they are.
    /// At the least radius at which everything carried is in view (found by halving:
    /// carrying is cheap) and 2 cm more, for rows lining up pushes apart, lined up
    /// once: there if every monitor is in view, nothing goes through anything, none is
    /// seen behind another where it was not (but for a seam kept closed) and no seam
    /// seen closed before (to within a few pixels) is open; no further than
    /// `layout::VIEW_RADIUS`. Else everything stays as it was. `glued`: the pairs
    /// lining up kept glued as it stands now (see [`Self::line_up_rows`]), kept glued
    /// too.
    pub(super) fn further_into_view(&mut self, s: &Settings, glued: &[(DisplayKey, DisplayKey)]) {
        /// Past the least radius in view as carried, how much further it is lined up
        /// again (lined up, rows pushed apart may come a little out of view again);
        /// once, as a lining up costs some milliseconds on the headset.
        const MORE: f32 = 0.02;
        /// How much a seam closed as seen may open, as seen (radians: half a millimetre
        /// a metre away).
        const OPEN: f32 = 5e-4;
        /// A seam seen closed to within this is kept closed (radians: about three pixels
        /// a metre away).
        const MEETING: f32 = 1.5e-3;
        let group = self.placed_group();
        let at = (self.center, self.tilt);
        let laid: Vec<(DisplayKey, u32, u32)> = self
            .sizes
            .iter()
            .filter(|m| self.placements.contains_key(&m.0))
            .copied()
            .collect();
        let unseen = |placements: &BTreeMap<DisplayKey, Placement>| {
            laid.iter().filter(|m| !group.contains(&m.0)).any(|m| {
                placements
                    .get(&m.0)
                    .is_some_and(|p| !layout::in_view(p, at))
            })
        };
        if !unseen(&self.placements) || self.radius <= 0.0 || self.radius >= layout::VIEW_RADIUS {
            return;
        }
        let frame = layout::frame(self.center, self.tilt);
        let wall = s.preset == Preset::Wall;
        let (was, was_radius) = (self.placements.clone(), self.radius);
        let lead = group.first().and_then(|id| was.get(id)).copied();
        // Every monitor of `was` carried as if its circle were `radius` (see above).
        let carry = |radius: f32, to: &mut BTreeMap<DisplayKey, Placement>| {
            let k = radius / was_radius;
            let lead_by = lead.map_or(Vec3::ZERO, |p| {
                layout::further(p, &frame, k, wall).position - p.position
            });
            for m in &laid {
                let (Some(from), Some(to)) = (was.get(&m.0), to.get_mut(&m.0)) else {
                    continue;
                };
                *to = if group.contains(&m.0) {
                    Placement {
                        position: from.position + lead_by,
                        ..*from
                    }
                } else {
                    layout::further(*from, &frame, k, wall)
                };
            }
        };
        // The least radius in view as carried, halved down to 5 mm: carried
        // further, every monitor is seen nearer eye level.
        let mut next = was.clone();
        carry(layout::VIEW_RADIUS, &mut next);
        if unseen(&next) {
            return;
        }
        let (mut lo, mut hi) = (was_radius, layout::VIEW_RADIUS);
        while hi - lo > 0.005 {
            let mid = (lo + hi) / 2.0;
            carry(mid, &mut next);
            if unseen(&next) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        // The seams to keep closed: those lining up keeps glued, and every other one
        // seen closed as it stands (a monitor over another that lining up does not take
        // for glued, a row resting on a row of other widths).
        let mut pairs = layout::meeting_pairs(&was, &laid, at, MEETING);
        for g in glued {
            if !pairs.contains(g) {
                pairs.push(*g);
            }
        }
        let gaps_was = layout::seam_gaps(&was, &laid, at, &pairs);
        let radius = (hi + MORE).min(layout::VIEW_RADIUS);
        carry(radius, &mut self.placements);
        self.line_up_keeping(s, &pairs);
        let gaps = layout::seam_gaps(&self.placements, &laid, at, &pairs);
        // Open, or no longer one over the other.
        let opened = gaps
            .iter()
            .zip(&gaps_was)
            .any(|(now, was)| match (now, was) {
                (Some(now), Some(was)) => now - was > OPEN,
                (None, Some(_)) => true,
                _ => false,
            });
        // Seen over or behind another where it was not, but for a seam kept closed (a
        // row glued over a row may overlap it a little, as "Line up" leaves it).
        let hidden_was = layout::hidden_pairs(&was, &laid, self.center.0, HIDDEN);
        let hides = layout::hidden_pairs(&self.placements, &laid, self.center.0, HIDDEN)
            .into_iter()
            .any(|(a, b)| {
                !hidden_was.contains(&(a, b))
                    && !pairs.contains(&(a, b))
                    && !pairs.contains(&(b, a))
            });
        if !opened
            && !hides
            && !unseen(&self.placements)
            && !layout::cut_any(&self.placements, &laid, self.curve_radius(s))
        {
            info!("out of view: the arrangement taken {radius:.2} m away");
            self.radius = radius;
            return;
        }
        self.placements = was;
    }

    /// The pairs of monitors "Line up" keeps glued as they stand (see
    /// `layout::glued_pairs`), with what it lines up (see [`Self::line_up_rows`]).
    #[cfg(test)]
    pub(super) fn glued_now(&self) -> Vec<(DisplayKey, DisplayKey)> {
        let (lid, sizes) = self.lined_up_ones();
        layout::glued_pairs(
            &self.placements,
            &sizes,
            (self.center, self.tilt),
            self.primary(),
            self.sent_rows(),
            lid,
        )
    }

    /// What "Line up" lines up: the first display of the PC itself that shows, as a
    /// laptop's screen (see [`Self::line_up_rows`]), and the sizes of it and the
    /// monitors.
    fn lined_up_ones(&self) -> (Option<DisplayKey>, Vec<(DisplayKey, u32, u32)>) {
        let lid = self
            .physical()
            .iter()
            .map(|p| p.0)
            .find(|id| self.streams(*id) && self.placements.contains_key(id));
        let sizes = self
            .sizes
            .iter()
            .filter(|m| Some(m.0) == lid || !self.physical().iter().any(|p| p.0 == m.0))
            .copied()
            .collect();
        (lid, sizes)
    }

    /// Every row of the desk arrangement lined up (see `layout::line_up`), the PC's own
    /// displays with the first of them.
    pub(super) fn line_up_rows(&mut self, s: &Settings) -> Vec<(DisplayKey, DisplayKey)> {
        self.line_up_keeping(s, &[])
    }

    /// [`Self::line_up_rows`], each of `glued` kept glued as well (see
    /// `layout::line_up_keeping`). The pairs it kept glued.
    fn line_up_keeping(
        &mut self,
        s: &Settings,
        glued: &[(DisplayKey, DisplayKey)],
    ) -> Vec<(DisplayKey, DisplayKey)> {
        let mut kept = Vec::new();
        let curve = self.curve_radius(s);
        // The first display of the PC itself that shows is lined up as a laptop's
        // screen; the others go with it, standing to it as they stood (they are not
        // lined up, and so cover no monitor the first one does not).
        let (lid, sizes) = self.lined_up_ones();
        let others: Vec<DisplayKey> = self
            .physical()
            .iter()
            .map(|p| p.0)
            .filter(|id| Some(*id) != lid)
            .collect();
        let lid_was = lid.and_then(|id| self.placements.get(&id).copied());
        let lined = layout::line_up_keeping(
            &self.placements,
            &sizes,
            self.center,
            self.tilt,
            self.primary(),
            self.sent_rows(),
            lid,
            glued,
            Some(&mut kept),
            curve,
        );
        // Window panels (and anything not laid out) stay as they are.
        self.placements.extend(lined);
        if let (Some(from), Some(to)) = (lid_was, lid.and_then(|id| self.placements.get(&id))) {
            let to = *to;
            for id in &others {
                if let Some(p) = self.placements.get_mut(id) {
                    *p = layout::kept_to(*p, from, to);
                }
            }
        }
        // Where one of them then goes through a monitor lined up next to it (a wide one
        // beside the group), the whole group goes down out of its way, as one piece.
        let group: Vec<DisplayKey> = lid.into_iter().chain(others).collect();
        let rest: Vec<(DisplayKey, u32, u32)> = self
            .sizes
            .iter()
            .filter(|m| !group.contains(&m.0))
            .copied()
            .collect();
        let rest = self.placed_heights(&rest);
        let frame = layout::frame(self.center, self.tilt);
        let down = group
            .iter()
            .filter_map(|id| {
                let p = *self.placements.get(id)?;
                let h = self.height_at(*id, &p)?;
                Some(layout::clear_along_up(p, h, (&rest, curve), &frame, -1.0))
            })
            .fold(0.0f32, f32::max);
        if down > 0.0 {
            for id in &group {
                if let Some(p) = self.placements.get_mut(id) {
                    *p = layout::lifted(*p, &frame, -down);
                }
            }
        }
        kept
    }

    /// Swaps the places of monitor `id` and its neighbour `delta` along in the order.
    /// Each takes the other's place at the size of its own pixels, the two edge to edge
    /// where the pair stood (the one going left from the left edge of the pair, the
    /// other from its right edge); neighbours either reaches into are pushed clear along
    /// the row (see `layout::make_room`), the others stay.
    pub fn swap(&mut self, s: &Settings, id: DisplayKey, delta: i32) {
        let Some(i) = self.lineup.iter().position(|m| m.0 == id) else {
            return;
        };
        let j = (i as i32 + delta).clamp(0, self.lineup.len() as i32 - 1) as usize;
        let (Some(&(_, aw, ah)), Some(&(other, bw, bh))) = (self.lineup.get(i), self.lineup.get(j))
        else {
            return;
        };
        if let (Some(a), Some(b)) = (
            self.placements.get(&id).copied(),
            self.placements.get(&other).copied(),
        ) {
            let (sa, sb) = ((aw, ah), (bw, bh));
            let frame = layout::frame(self.center, self.tilt);
            let wall = s.preset == Preset::Wall;
            // Into `b`'s place goes `id`, into `a`'s the other, each from the pair's
            // outer edge on its side.
            let side = if layout::left_of(&a, &b, &frame) {
                1.0
            } else {
                -1.0
            };
            let to_b = layout::edge_to(layout::refit(b, sb, sa), &b, side, &frame, wall);
            let to_a = layout::edge_to(layout::refit(a, sa, sb), &a, -side, &frame, wall);
            self.placements.insert(id, to_b);
            self.placements.insert(other, to_a);
            self.rearranged = true;
            let (group, curve) = (self.placed_group(), self.curve_radius(s));
            for moved in [other, id] {
                layout::make_room(
                    &mut self.placements,
                    &self.sizes,
                    (self.center, self.tilt),
                    wall,
                    &group,
                    moved,
                    curve,
                );
            }
            self.pc_clear_due = true;
            self.save_layout();
        }
    }

    // ---- A frame ----

    /// Moves the drawn monitors towards their places (held ones, and with "move all
    /// together" the ones going along, follow at once) and fades new ones in.
    pub fn animate(&mut self, s: &Settings, dt: f32) {
        for (time, on) in self.carried_for.iter_mut().zip(self.carrying) {
            if on {
                *time += dt;
            }
        }
        self.moving_now(s);
        // About a quarter of a second to settle.
        let k = 1.0 - m::exp(-dt * 12.0);
        for (id, target) in &self.placements {
            // Only what is here is drawn: one that comes back starts where it goes.
            let Some(screen) = self.screens.get_mut(id) else {
                continue;
            };
            match &mut screen.shown {
                Some(drawn) if !self.moving.contains(id) => {
                    drawn.position = drawn.position.lerp(target.position, k);
                    drawn.rotation = drawn.rotation.slerp(target.rotation, k);
                    drawn.width += (target.width - drawn.width) * k;
                    if drawn.position.distance(target.position) < 0.0005 {
                        *drawn = *target;
                    }
                }
                Some(drawn) => *drawn = *target,
                None => screen.shown = Some(*target),
            }
        }
        for (id, screen) in &mut self.screens {
            if !self.placements.contains_key(id) {
                screen.shown = None;
            }
        }
        // Faded in from when its stream shows, again each time it starts.
        for screen in self.screens.values_mut() {
            screen.appear = screen
                .stream
                .map(|_| (screen.appear.unwrap_or(0.0) + dt / 0.3).min(1.0));
        }
        self.clarify(s);
    }

    /// How sharp each monitor's layer is shown, worked out again for those whose place
    /// (where it goes, not where it is drawn on its way), stream width, curve, the eye
    /// or the choices of "For development" changed since (see [`Clear`]). Nothing is
    /// allocated once each monitor has its entry.
    fn clarify(&mut self, s: &Settings) {
        let curve = self.curve_radius(s);
        let (eye, ppd, dev) = (self.center.0, self.ppd, self.dev);
        let Self {
            placements,
            screens,
            clear,
            ..
        } = self;
        for (id, at) in placements.iter() {
            let Some((width, _)) = stream(screens, *id) else {
                continue;
            };
            let curve = curve.filter(|_| !window(screens, *id));
            let made_for = (*at, width, eye, curve, dev);
            if clear.get(id).is_some_and(|c| c.made_for == made_for) {
                continue;
            }
            let scale = ppd.map(|ppd| clarity::shown(at, width, eye, curve, ppd));
            // Supersampled before by the scale, or not: it changes only well past the
            // line (see `clarity::quality`).
            let was = clear
                .get(id)
                .filter(|c| c.made_for.4.super_sampling == clarity::Filter::Auto)
                .map(|c| c.quality.super_sampling);
            let c = Clear {
                made_for,
                scale,
                quality: clarity::quality(scale, &dev, was),
            };
            match clear.get_mut(id) {
                Some(kept) => *kept = c,
                None => {
                    clear.insert(*id, c);
                }
            }
        }
        clear.retain(|id, _| placements.contains_key(id) && stream(screens, *id).is_some());
    }

    /// The compositor's filters for monitor `id`'s layer, by the scale it is shown at
    /// (see `clarity::quality`); as for a scale not known until its place is known.
    pub fn layer_quality(&self, id: DisplayKey) -> Quality {
        self.clear
            .get(&id)
            .map_or_else(|| clarity::quality(None, &self.dev, None), |c| c.quality)
    }

    /// How many of the headset's pixels a pixel of monitor `id`'s stream takes at its
    /// middle, where it goes, seen from the arrangement's eye (where the head was when
    /// it was laid out or brought in front, not where it is now); `None`: not known.
    pub fn shown_scale(&self, id: DisplayKey) -> Option<f32> {
        self.clear.get(&id).and_then(|c| c.scale)
    }

    /// The monitors in the order to draw them, far from `head` to near, two at about
    /// one distance (a monitor glued over a row and that row) in the order they had,
    /// so where they overlap never flickers; one in a hand last. `hidden`: not drawn
    /// (asked to go). Kept in memory from frame to frame.
    pub fn order_drawing(
        &mut self,
        head: Vec3,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> &[(f32, DisplayKey)] {
        let mut order = std::mem::take(&mut self.draw_order);
        order.clear();
        let held = self.held;
        order.extend(
            streams(&self.screens)
                .map(|(id, _)| id)
                // Gone from view as soon as asked to go; back if the PC does not remove it.
                .filter(|id| !hidden(*id))
                .filter_map(|id| {
                    let d = shown_at(&self.screens, id)?.position.distance(head);
                    let in_hand = held.contains(&Some(Thing::Display(id)));
                    Some((if in_hand { -1.0 } else { d }, id))
                }),
        );
        layout::draw_order(&mut order, &self.drawn);
        self.drawn.clear();
        self.drawn.extend(order.iter().map(|o| o.1));
        self.draw_order = order;
        &self.draw_order
    }

    /// Focus mode: monitors without the mouse (on `focus`, as the PC says) fade to a
    /// dim level, the one in a hand never.
    pub fn brighten(&mut self, s: &Settings, dt: f32, focus: Option<DisplayKey>) {
        for (id, _) in streams(&self.screens) {
            let in_hand = self.held.contains(&Some(Thing::Display(id)));
            let target = match focus {
                Some(f) if s.focus && f != id && !in_hand => DIMMED,
                _ => 1.0,
            };
            let b = self.brightness.entry(id).or_insert(1.0);
            let step = dt * 5.0;
            *b = if *b < target {
                (*b + step).min(target)
            } else {
                (*b - step).max(target)
            };
        }
        // As `appear`: a monitor whose stream ended is not drawn, and a removed one
        // never again.
        let screens = &self.screens;
        self.brightness
            .retain(|id, _| stream(screens, *id).is_some());
    }
}
