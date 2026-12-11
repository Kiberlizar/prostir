//! Resizing: how a monitor resized in a hand (with both hands or a controller's stick)
//! grows or shrinks while the others make room for it, and what is settled once the
//! resize ends.
//!
//! These are methods of [`World`], whose fields are in the `world` module.

use super::super::{Full, Kind, Listed, Owed, STEP_WORK, World, listed, moved_along};
use crate::ids::{DisplayKey, Thing};
use crate::layout;
use crate::layout::{Begin, Placement, Role, Rule};
use crate::settings::{Preset, Settings};
use glam::Vec3;

impl World {
    /// Whether monitor `id` is being resized, or was in the hand that still holds it.
    pub(super) fn sizing(&self, id: DisplayKey) -> bool {
        self.resizing == Some(id) || self.slot_of(id).is_some_and(|i| self.resizes_in(i))
    }

    /// The bounds for monitor `id` as it is drawn (curved or flat), with nothing
    /// loosened.
    pub(super) fn shaped_bounds(&self, s: &Settings, id: DisplayKey) -> layout::Bounds {
        let curved = self.curve_radius(s).is_some() && !self.is_window(id);
        self.bounds.shaped(curved)
    }

    /// The bounds for monitor `id` at `was`, seen from `head`: loosened as far as it
    /// stands outside them, and during a resize as far as it stood outside them when the
    /// room last saw it at rest (where the hand took it), so it can get back.
    pub(super) fn bounds_for(
        &self,
        s: &Settings,
        id: DisplayKey,
        was: &Placement,
        aspect: f32,
        head: Vec3,
    ) -> layout::Bounds {
        let bounds = self.shaped_bounds(s, id).loosened_for(was, aspect, head);
        match self.apart.first(id).filter(|_| self.sizing(id)) {
            Some(first) => bounds.loosened_for(&first, aspect, head),
            None => bounds,
        }
    }

    /// A monitor was resized in a hand that still holds it, or is being resized.
    pub(in super::super) fn in_resize(&self) -> bool {
        self.apart.on()
            && (self.resizing.is_some()
                || (0..2).any(|i| {
                    self.grabs[i].held.is_some_and(|h| h.display().is_some())
                        && (self.resizes_in(i) || self.grabs[i].paused)
                }))
    }

    /// Whether the monitor hand `slot` holds was resized in it, and is not carried on
    /// since as any monitor is (see [`World::carry_on`]).
    pub(in super::super) fn resizes_in(&self, slot: usize) -> bool {
        self.grabs[slot].taken.is_some_and(|t| t.1) && self.grabs[slot].sized_at.is_some()
    }

    /// Whether the others make room for monitor `id` as it is resized (see
    /// [`World::resize_to`]): not in cinema, for a window panel, nor where everything
    /// goes along with it.
    pub(super) fn makes_room(&self, s: &Settings, id: DisplayKey) -> bool {
        !self.cinema
            && !self.carries_all(s, id)
            && self.standing().any(|m| m.0 == id)
            && self.placements.contains_key(&id)
    }

    /// The monitors and the main PC's own displays that show (as `sizes`), and those
    /// whose picture is away for now: the list has them, and they come back where they
    /// stand. Not one that could not start.
    fn standing(&self) -> impl Iterator<Item = (DisplayKey, u32, u32)> + '_ {
        let shown = |k: &DisplayKey, l: &Listed| match l.kind {
            Kind::Monitor => !l.failed,
            Kind::Physical => self.physical().iter().any(|p| p.0 == *k),
            Kind::Window => false,
        };
        let away = self
            .screens
            .iter()
            .filter(|(_, sc)| sc.stream.is_none())
            .filter_map(|(k, sc)| Some((k, sc.listed?)))
            .filter(move |(k, l)| shown(k, l))
            .map(|(k, l)| {
                let (w, h) = self.placed_for.get(k).copied().unwrap_or(l.size);
                (*k, w, h)
            });
        self.sizes.iter().copied().chain(away)
    }

    /// The room is as everything stands now, for a step of a resize: from where it stood
    /// when the resize began, if one is on. What a hand other than `slot` holds, and the
    /// group it carries, is that hand's.
    pub(super) fn look_round(&mut self, s: &Settings, slot: Option<usize>) {
        let mut apart = std::mem::take(&mut self.apart);
        let seen = (
            layout::frame(self.center, self.tilt),
            s.preset == Preset::Wall,
        );
        let own = |k| self.physical().iter().any(|p| p.0 == k);
        let held = |k| self.held_by_other(k, slot).is_some();
        let radius = self.curve_radius(s);
        let curve = |k| radius.filter(|_| !self.is_window(k));
        if apart.sync(&self.placements, self.standing(), seen, own, held, curve) {
            self.full = None;
        }
        self.apart = apart;
    }

    /// The hand other than `slot` that holds `k`, or carries it along.
    pub(super) fn held_by_other(&self, k: DisplayKey, slot: Option<usize>) -> Option<usize> {
        (0..2).filter(|i| Some(*i) != slot).find(|&i| {
            let g = &self.grabs[i];
            g.held
                .is_some_and(|h| h == Thing::Display(k) || g.group.contains(&k))
        })
    }

    /// One step of `apart`, as it is synced: monitor `id` goes to `to`, with the group
    /// of hand `slot`, and the others make room, each within the bounds a hand keeps to
    /// (or no further out of them than at home). `rule`: see `layout::Rule`.
    /// Whether it fits; where not, nothing moves.
    pub(super) fn step(
        &mut self,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
        rule: Rule,
    ) -> bool {
        self.step_from(id, slot, to, rule, Begin::Home)
    }

    /// [`World::step`], the others beginning where `begin` says.
    fn step_from(
        &mut self,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
        rule: Rule,
        begin: Begin,
    ) -> bool {
        let mut apart = std::mem::take(&mut self.apart);
        let group = slot.map_or(&[][..], |i| &self.grabs[i].group[..]);
        let eye = self.center.0;
        let fits = apart.home(id).is_some_and(|from| {
            let scale = to.width / from.width.max(1e-3);
            apart.step(
                rule,
                |k, home| {
                    if k == id {
                        Role::Goes(to)
                    } else if group.contains(&k) {
                        Role::Goes(moved_along(home, &from, &to, scale))
                    } else if let Some(i) = self.held_by_other(k, slot) {
                        let sized = self.resizes_in(i);
                        Role::Held { sized }
                    } else {
                        Role::Free
                    }
                },
                |home, p, aspect, curved| {
                    let bounds = self.bounds.shaped(curved).loosened_for(home, aspect, eye);
                    layout::within(p, aspect, eye, self.floor, &bounds)
                },
                begin,
            )
        });
        if fits {
            for (k, _, _, p) in apart.all() {
                if let Some(at) = self.placements.get_mut(&k) {
                    *at = p;
                }
            }
        }
        self.apart = apart;
        fits
    }

    /// Monitor `id`, resized and not let go yet, goes to `to`, with the group hand
    /// `slot` carries with it, and the others make room as far as it takes, from where
    /// they stood when the resize began: none is cut into, nor seen deeper into another
    /// than it was (see `layout::Apart`). What the other hand holds stays where that
    /// hand has it. Whether there is room; where there is not, nothing moves. Takes no
    /// memory once its own is large enough.
    pub(super) fn resize_to(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
    ) -> bool {
        self.look_round(s, slot);
        self.apart.allow(STEP_WORK);
        self.step(id, slot, to, Rule::NoWorse)
    }

    /// [`World::resize_to`] `to`, smaller than it stands. Where the others find no way
    /// to that from their homes (one pushed both ways by two), they begin where they
    /// stand and go as far back home as they can: a monitor made smaller is never kept
    /// as large, and the others get no further from home. Two steps at most.
    pub(super) fn shrink_to(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
    ) -> bool {
        if self.resize_to(s, id, slot, to) {
            return true;
        }
        self.apart.allow(STEP_WORK);
        self.step_from(id, slot, to, Rule::NoWorse, Begin::Now)
    }

    /// [`World::resize_to`] `to`, larger than `from` where it stands; where there is no
    /// room for all of it, half the way from there to the size there was no room for,
    /// and so on in the next frames, until it is as large as there is room for. At a
    /// place where that is known nothing is tried, until it is moved or something else
    /// is; two steps at most. Smaller than `from`, it is tried every time, as
    /// [`World::shrink_to`] does: what had no room once may have it as it gets smaller.
    pub(super) fn grow(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        from: &Placement,
        to: Placement,
    ) {
        /// A place this near is the same (the last bits of a float: edge to edge, a
        /// millimetre away there may be room), a size this near as large as it gets.
        const NEAR: f32 = 1e-5;
        const CLOSE: f32 = 0.0005;
        self.look_round(s, slot);
        if to.width < from.width {
            if self.shrink_to(s, id, slot, to) {
                self.full = None;
            }
            return;
        }
        let other = (0..2).any(|i| Some(i) != slot && self.grabs[i].held.is_some());
        let known = self.full.filter(|f| {
            !other
                && f.at.distance(from.position) < NEAR
                && (f.width - from.width) * (to.width - f.width) >= 0.0
        });
        if known.is_none() {
            if self.resize_to(s, id, slot, to) {
                self.full = None;
                return;
            }
            self.full = Some(Full {
                at: from.position,
                width: to.width,
            });
        }
        let Some(full) = self.full else {
            return;
        };
        let wide = to.width - from.width;
        if (full.width - from.width).abs() < CLOSE || wide == 0.0 {
            return;
        }
        let width = (from.width + full.width) / 2.0;
        let half = Placement {
            position: from.position.lerp(to.position, (width - from.width) / wide),
            width,
            ..to
        };
        if !self.resize_to(s, id, slot, half) {
            self.full = Some(Full { width, ..full });
        }
    }

    /// Monitor `id`, resized in hand `slot`, is let go, where it stands or where the
    /// magnet puts it (`stick`): the others stay where they made room for it. The hand
    /// may have put it into another since the last step (a tremor is enough, edge to
    /// edge): that one makes room; where it has none left, `id` gets as large as there
    /// is room for. Whether the magnet has it.
    pub(super) fn release(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: usize,
        stick: Option<Placement>,
    ) -> bool {
        let slot = Some(slot);
        self.look_round(s, slot);
        self.apart.settle();
        let Some(at) = self.placements.get(&id).copied() else {
            return false;
        };
        self.apart.allow(STEP_WORK);
        // The magnet's own rules say what may be seen over what at its seams.
        let stuck = stick.is_some_and(|to| self.step(id, slot, to, Rule::Magnet));
        if !stuck {
            self.as_large_as_fits(id, slot, at);
        }
        self.apart.settle();
        self.owe(id, slot);
        stuck
    }

    /// Monitor `id` at `at`, or where there is no room for it as large as there is.
    fn as_large_as_fits(&mut self, id: DisplayKey, slot: Option<usize>, at: Placement) {
        // Two that cut into each other since before the resize and cannot be put apart
        // stay so: it does not get smaller for that.
        for rule in [Rule::NoneCut, Rule::NoWorse] {
            self.apart.allow(STEP_WORK);
            if self.step(id, slot, at, rule) {
                return;
            }
        }
        let (mut lo, mut hi) = (self.bounds.width_min_m.min(at.width), at.width);
        for _ in 0..12 {
            let width = (lo + hi) / 2.0;
            self.apart.allow(STEP_WORK);
            if self.step(id, slot, Placement { width, ..at }, Rule::NoneCut) {
                lo = width;
            } else {
                hi = width;
            }
        }
    }

    /// Notes what could not be put apart as monitor `id`, resized in hand `slot`, was
    /// let go (see [`Owed`]): what the other hand holds, which it may still put into
    /// `id`, and what does not show and is now where a monitor of the resize stands.
    fn owe(&mut self, id: DisplayKey, slot: Option<usize>) {
        let eye = self.center.0;
        let find = |k| self.apart.all().find(|a| a.0 == k);
        let mut owed = Vec::new();
        if let Some((_, px, first, _)) = find(id) {
            for (other, opx, ofirst, _) in self.apart.all() {
                if other != id && self.held_by_other(other, slot).is_some() {
                    let mine = (&first, first.height(px));
                    let depth = layout::seen_depth(mine, (&ofirst, ofirst.height(opx)), eye);
                    owed.push((id, other, depth));
                }
            }
        }
        for (other, p) in &self.placements {
            if self.is_window(*other) || find(*other).is_some() {
                continue;
            }
            let as_listed = || listed(&self.screens, *other).map(|l| l.size);
            let (w, h) = self
                .placed_for
                .get(other)
                .copied()
                .or_else(as_listed)
                .unwrap_or((16, 9));
            let there = (p, p.width * h as f32 / w.max(1) as f32);
            for (mine, px, first, now) in self.apart.all().filter(|a| a.2 != a.3) {
                let depth = |m: &Placement| layout::seen_depth((m, m.height(px)), there, eye);
                let was = depth(&first).max(0.0);
                if depth(&now) > was + layout::SEEN_SLACK {
                    owed.push((mine, *other, was));
                }
            }
        }
        // The same every time, whatever the order of the map.
        owed.sort_unstable_by_key(|o| (o.0, o.1));
        for (mine, other, depth) in owed {
            let known = |o: &Owed| (o.mine, o.other) == (mine, other);
            if !self.owed.iter().any(known) {
                let depth = depth.max(0.0);
                self.owed.push(Owed { mine, other, depth });
            }
        }
    }

    /// The hands let go of what they resized, unless one still holds such a monitor:
    /// what waited for that is done. With no room for two to be put apart, the one
    /// resized gets smaller.
    pub(in super::super) fn end_resize(&mut self, s: &Settings) {
        if self.in_resize() {
            return;
        }
        self.apart.end();
        (self.full, self.wanted) = (None, None);
        for id in std::mem::take(&mut self.grown) {
            self.make_room_for(s, id);
        }
        self.pc_clear_due = true;
        let owed = self.owed.clone();
        for other in self.put_apart(s) {
            let Some(o) = owed.iter().find(|o| o.other == other) else {
                continue;
            };
            let Some(at) = self.placements.get(&o.mine).copied() else {
                continue;
            };
            self.look_round(s, None);
            self.apart.keep_apart(o.mine, o.other, o.depth);
            self.as_large_as_fits(o.mine, None, at);
            self.apart.end();
        }
        if self.unsaved {
            self.save_layout();
        }
    }

    /// Monitor `id` was resized in a hand (both hands, a controller's stick): the
    /// magnet keeps its size when it is let go.
    pub(super) fn resized(&mut self, id: DisplayKey) {
        let Some(i) = self.slot_of(id) else {
            return;
        };
        if let Some((_, resized)) = self.grabs[i].taken.as_mut() {
            *resized = true;
            if self.grabs[i].sized_at.is_none()
                && let Some(p) = self.placements.get(&id)
            {
                (self.grabs[i].sized_at, self.grabs[i].paused) = (Some((p.position, *p)), false);
                (self.grabs[i].carrying, self.grabs[i].carried_for) = (false, 0.0);
            }
        }
    }

    /// The other hand took hold of monitor `id` too: both resize it. Its width then.
    pub fn resize_start(&mut self, id: DisplayKey) -> Option<f32> {
        let width = self.placements.get(&id)?.width;
        self.resizing = Some(id);
        self.resized(id);
        Some(width)
    }

    /// The monitor resized with both hands is `width` wide now, as wide as the bounds
    /// let it be where it stands, seen from `head` (the rest goes along with "move all
    /// together"). The others make room for it (see [`World::resize_to`]); where they
    /// cannot, it is as large as they can.
    pub fn resize(&mut self, s: &Settings, width: f32, head: Vec3) {
        let Some(id) = self.resizing else {
            return;
        };
        let (aspect, floor) = (self.aspect_of(id), self.floor);
        let Some(before) = self.placements.get(&id).copied() else {
            return;
        };
        self.wanted = Some(width);
        let bounds = self.bounds_for(s, id, &before, aspect, head);
        let after = Placement { width, ..before };
        let after = layout::limit(after, aspect, head, floor, &bounds, layout::Keep::Place);
        let after = self.kept_one_piece(s, id, &before, after);
        if self.makes_room(s, id) {
            let slot = self.slot_of(id);
            if after != before {
                self.grow(s, id, slot, &before, after);
            }
            // The hands put it where it stands (a carry is told from there on).
            if let Some(i) = slot
                && let Some(now) = self.placements.get(&id)
            {
                (self.grabs[i].sized_at, self.grabs[i].paused) =
                    (Some((now.position, *now)), false);
                (self.grabs[i].carrying, self.grabs[i].carried_for) = (false, 0.0);
            }
            self.apart.owe(0);
            self.dragged |= self.placements.get(&id) != Some(&before);
            return;
        }
        self.apart.owe(0);
        self.placements.insert(id, after);
        self.dragged |= before != after;
        self.carry_all(s, id, &before, &after);
        self.carry_group(id, &before, &after);
    }

    /// The second hand let go: resizing ends, and the arrangement is kept once the
    /// first one lets go too (until then the others may still come back).
    pub fn resize_end(&mut self) {
        self.resizing = None;
        self.wanted = None;
        self.rearranged |= std::mem::take(&mut self.dragged);
        self.save_layout();
    }
}
