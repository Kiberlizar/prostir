//! Letting go: what a hand's letting go of a monitor, the menu or the keyboard window
//! does, how a monitor dropped into another is put clear, and the pairs put apart
//! afterwards, also when the curve changes.
//!
//! These are methods of [`World`], whose fields are in the `world` module.

use super::super::{Owed, STEP_WORK, World, moved_along};
use super::hold::carry_along;
use crate::ids::{DisplayKey, Thing};
use crate::layout;
use crate::layout::{Begin, Placement, Role, Rule};
use crate::persist::File;
use crate::settings::Settings;
use log::info;
use prostir_layout::space;
use std::time::Instant;

impl World {
    /// Puts apart those owed (see [`Owed`]) that both show and are in no hand, once no
    /// resize is on: the other makes room, or where it has none the one it is in the way
    /// of. Those for which neither has room.
    pub(in super::super) fn put_apart(&mut self, s: &Settings) -> Vec<DisplayKey> {
        let mut stuck = Vec::new();
        if self.cinema || self.in_resize() || self.owed.is_empty() {
            return stuck;
        }
        self.apart.end();
        let owed = std::mem::take(&mut self.owed);
        for o in owed {
            let placed = |k| self.placements.get(&k).copied();
            let (Some(mine), Some(other)) = (placed(o.mine), placed(o.other)) else {
                continue;
            };
            let here = |k| self.streams(k) && self.held_by_other(k, None).is_none();
            if !here(o.mine) || !here(o.other) {
                self.owed.push(o);
                continue;
            }
            self.look_round(s, None);
            self.apart.keep_apart(o.mine, o.other, o.depth);
            self.apart.allow(4 * STEP_WORK);
            if !self.step(o.mine, None, mine, Rule::NoneCut) {
                self.apart.allow(4 * STEP_WORK);
                if !self.step(o.other, None, other, Rule::NoneCut) {
                    stuck.push(o.other);
                }
            }
            self.apart.end();
        }
        self.save_layout();
        stuck
    }

    /// The curve was turned on or off, or the cylinder it is drawn on changed: the bow
    /// behind each chord may now go into a monitor that stood clear of it, and a chord
    /// into one its arc missed. Or displays came, curved, that may have been laid out
    /// flat (or before this was checked). Each pair of the monitors and the PC's own
    /// displays that cuts into each other as drawn is put apart once, as after a resize
    /// (see [`World::put_apart`]): the narrower one (of two as wide, the later) makes
    /// room, as little as it takes, no deeper into anything as seen than it was. Window
    /// panels are not among them, as they are not in a resize: flat, they float nearer
    /// than the monitors, and a bow goes away from them, behind its chord.
    pub(in super::super) fn apart_as_curved(&mut self, s: &Settings) {
        let eye = self.center.0;
        let shown: Vec<(DisplayKey, Placement, f32)> = self
            .sizes
            .iter()
            .filter_map(|&(id, w, h)| {
                let p = *self.placements.get(&id)?;
                Some((id, p, p.width * h as f32 / w.max(1) as f32))
            })
            .collect();
        let mut owed = Vec::new();
        for (i, a) in shown.iter().enumerate() {
            for b in &shown[i + 1..] {
                if !space::cut(&self.face(s, a.0, &a.1, a.2), &self.face(s, b.0, &b.1, b.2)) {
                    continue;
                }
                let (mine, other) = if b.1.width > a.1.width {
                    (b.0, a.0)
                } else {
                    (a.0, b.0)
                };
                let depth = layout::seen_depth((&a.1, a.2), (&b.1, b.2), eye).max(0.0);
                owed.push(Owed { mine, other, depth });
            }
        }
        if owed.is_empty() {
            return;
        }
        info!(
            "curve {:?}: {} pairs cut into each other, put apart",
            self.curve_radius(s),
            owed.len()
        );
        self.owed.extend(owed);
        self.put_apart(s);
        self.pc_clear_due = true;
    }

    /// A hand let go of `thing`. A monitor put somewhere new stays there until the
    /// head comes back near where it was (the menu and the keyboard do not count);
    /// let go next to another monitor, it sticks to it, edge to edge (true then), and
    /// the desktop's arrangement follows what the eyes see. Resizing ends too. In
    /// cinema nothing is kept. The group it carries sticks with it, one piece.
    pub fn let_go(&mut self, thing: Thing, s: &Settings, now: Instant) -> bool {
        let slot = self.grabs.iter().position(|g| g.held == Some(thing));
        let resized = slot.is_some_and(|i| self.resizes_in(i));
        if self.apart.on() {
            // What the other hand resizes goes by where this one stood last.
            self.look_round(s, None);
        }
        for g in &mut self.grabs {
            if g.held == Some(thing) {
                g.held = None;
            }
        }
        self.follow_hold = s.follow
            && thing
                .display()
                .is_some_and(|id| self.placements.contains_key(&id));
        self.resizing = None;
        let mut stuck = false;
        match thing {
            Thing::Keyboard => {
                if self.keyboard.is_some() {
                    self.saves.mark(File::Keyboard);
                }
            }
            Thing::Menu if !self.cinema => self.save_layout(),
            Thing::Display(id) if !self.cinema => {
                let mut moved = std::mem::take(&mut self.dragged);
                let stick = self.stick_with(s, id, slot);
                if resized && self.makes_room(s, id) {
                    moved = true;
                    stuck = self.release(s, id, slot, stick.map(|st| st.placement));
                } else if let Some(st) = stick {
                    // Stuck where it stood already (taken and let go): no change.
                    let was = self.placements.insert(id, st.placement);
                    moved |= was.is_none_or(|w| {
                        w.position.distance(st.placement.position) > 1e-4
                            || w.rotation.angle_between(st.placement.rotation) > 1e-4
                            || (w.width - st.placement.width).abs() > 1e-4
                    });
                    if let (Some(was), Some(i)) = (was, slot) {
                        let group = &self.grabs[i].group;
                        carry_along(
                            &mut self.placements,
                            |other| group.contains(&other),
                            &was,
                            &st.placement,
                        );
                    }
                    stuck = true;
                }
                if let Some(i) = slot
                    && !resized
                    && !self.carries_all(s, id)
                    && !self.in_resize()
                    && let Some((taken, _)) = self.grabs[i].taken
                {
                    moved |= self.clear_dropped(s, id, i, &taken);
                }
                if let Some(i) = slot {
                    self.grabs[i].clear();
                }
                self.end_resize(s);
                if self.physical().iter().any(|p| p.0 == id) {
                    // The person put the group there: it stays, and what it is seen
                    // into may stay so (no deeper) until it is moved again.
                    self.pc_clear_due = false;
                    self.pc_base = self.pc_depths_now(s);
                    self.pc_by_hand = true;
                } else {
                    self.pc_clear_due = true;
                }
                self.rearranged |= moved;
                self.save_layout();
                self.send_layout(now);
            }
            Thing::Menu
            | Thing::Display(_)
            | Thing::MenuButton
            | Thing::Wrist
            | Thing::Attach(_)
            | Thing::Adding { .. } => {}
        }
        if let Some(i) = slot {
            self.free_hand(i);
        }
        stuck
    }

    /// Hand `slot` let go of what it held: what it carried along, where it took it, and
    /// how it resized and carried it on go with it.
    pub(in super::super) fn free_hand(&mut self, slot: usize) {
        self.grabs[slot].clear();
        if !self.holding() {
            // The cuts first looked at in the hold are of the hold that ended.
            self.unbent_first.clear();
        }
    }

    /// Monitor `id`, let go by hand `slot` (taken at `taken`) with the group it carries,
    /// where one of them cuts into a display not of it that it did not cut into there,
    /// the magnet having nowhere for it: monitors never cut into each other. Alone, it
    /// is pushed just clear of what it is in, the others staying where they are; else
    /// it goes back where it was taken, with its group, where nothing is in the way
    /// there; else the others make room for it, as for one resized. Whether it moved;
    /// where none of that can be, it stays cut (said in the log).
    fn clear_dropped(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: usize,
        taken: &Placement,
    ) -> bool {
        let Some(now) = self.placements.get(&id).copied() else {
            return false;
        };
        let group = self.grabs[slot].group.clone();
        // Where one of it stands, and how high, with `id` at `at`.
        let member = |w: &Self, m: DisplayKey, at: &Placement| {
            let p = if m == id {
                *at
            } else {
                let scale = at.width / now.width.max(1e-3);
                moved_along(w.placements.get(&m)?, &now, at, scale)
            };
            Some((p, p.width * w.aspect_of(m)))
        };
        // Whether, with `id` at `at`, one of it cuts into a display not of it (with
        // `new`, one it did not cut into where taken).
        let cutting = |w: &Self, at: &Placement, new: bool| {
            w.sizes.iter().any(|&(other, pw, ph)| {
                let Some(q) = w.placements.get(&other) else {
                    return false;
                };
                if other == id || group.contains(&other) {
                    return false;
                }
                let qh = q.width * ph as f32 / pw.max(1) as f32;
                std::iter::once(id).chain(group.iter().copied()).any(|m| {
                    let (Some((p, h)), Some((t, th))) = (member(w, m, at), member(w, m, taken))
                    else {
                        return false;
                    };
                    let cut = |a: &Placement, ah: f32| {
                        space::cut(&w.face(s, m, a, ah), &w.face(s, other, q, qh))
                    };
                    cut(&p, h) && !(new && cut(&t, th))
                })
            })
        };
        if !cutting(self, &now, true) {
            return false;
        }
        self.apart.end();
        if group.is_empty() && self.pushed_clear(s, id) {
            return true;
        }
        if !cutting(self, taken, false) {
            for m in &group {
                if let Some((p, _)) = member(self, *m, taken) {
                    self.placements.insert(*m, p);
                }
            }
            self.placements.insert(id, *taken);
            return true;
        }
        self.look_round(s, Some(slot));
        self.apart.allow(4 * STEP_WORK);
        let room = self.step(id, Some(slot), now, Rule::NoneCut);
        self.apart.end();
        if !room {
            log::warn!("{id:?} let go cutting into another, with no room to put it apart");
        }
        room
    }

    /// Monitor `id` pushed just clear of what it cuts into, the others staying where
    /// they are (see [`World::clear_dropped`]). Whether it could be.
    fn pushed_clear(&mut self, s: &Settings, id: DisplayKey) -> bool {
        self.look_round(s, None);
        self.apart.allow(4 * STEP_WORK);
        let mut apart = std::mem::take(&mut self.apart);
        let eye = self.center.0;
        let clear = apart.step(
            Rule::NoneCut,
            |k, home| {
                if k == id {
                    Role::Free
                } else {
                    Role::Goes(*home)
                }
            },
            |home, p, aspect| {
                let bounds = self.bounds.loosened_for(home, aspect, eye);
                layout::within(p, aspect, eye, self.floor, &bounds)
            },
            Begin::Home,
        );
        if clear {
            for (k, _, _, p) in apart.all() {
                if let Some(at) = self.placements.get_mut(&k) {
                    *at = p;
                }
            }
        }
        apart.end();
        self.apart = apart;
        clear
    }

    /// Every monitor the hands hold is let go (see [`World::let_go`]): the hands then
    /// hold none, as when locked.
    pub fn let_go_monitors(&mut self, s: &Settings, now: Instant) {
        for thing in self.grabs.each_ref().map(|g| g.held) {
            if let Some(thing @ Thing::Display(_)) = thing {
                self.let_go(thing, s, now);
            }
        }
    }

    /// The hands are not the app's any more (the system menu over it): what they held
    /// is let go, and the arrangement is kept.
    pub fn cancel_holds(&mut self, s: &Settings) {
        // Saved only if something was held: nothing moved otherwise.
        let held = self.holding() || self.resizing.is_some();
        if self.apart.on() {
            self.look_round(s, None);
        }
        // Both hands let go at once: neither's is in the other's way for good. One
        // carried as any monitor (also on after a resize) is put clear of what it was
        // carried into, as when a hand lets go of it.
        let things = self.grabs.each_mut().map(|g| g.held.take());
        for (slot, thing) in things.into_iter().enumerate() {
            let Some(Thing::Display(id)) = thing else {
                continue;
            };
            if self.resizes_in(slot) {
                if self.makes_room(s, id) {
                    self.release(s, id, Some(slot), None);
                }
            } else if !self.carries_all(s, id)
                && !self.in_resize()
                && let Some((taken, _)) = self.grabs[slot].taken
            {
                self.clear_dropped(s, id, slot, &taken);
            }
        }
        self.drop_holds();
        self.resizing = None;
        self.end_resize(s);
        if held {
            self.save_layout();
        }
    }
}
