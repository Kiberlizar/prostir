//! What the hands do with the room: taking, carrying, resizing and letting go of monitors
//! and the groups that go along with one, the magnet, and what a ray points at, by what is
//! drawn.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::ids::{DisplayKey, Target, Thing};
use crate::layout::{Begin, Hit, Placement, Ray, Role, Rule};
use crate::persist::File;
use crate::settings::{Drag, Preset, Settings};
use crate::{layout, ui};
use glam::{Quat, Vec2, Vec3};
use log::info;
use prostir_layout::space::Face;
use prostir_layout::{m, space};
use std::collections::BTreeMap;
use std::time::Instant;

use super::{
    BUTTON_SIZE, FirstCuts, Full, KEYBOARD_ASPECT, Kind, Listed, Owed, Pickable, STEP_WORK, Seen,
    World, anchor_at, attach_height, listed, lying_flat, moved_along, panel_height, shown_at,
    stream, window, wrist_menu_height,
};

/// Two of a piece by their places in it, how deep they cut when first looked at, and
/// how wide the one held was then (see `World::unbent`).
type KnownCut = ((usize, usize), (f32, f32));

/// How far round the eye (radians, 2.3 degrees) a monitor resized in a hand is carried
/// on with no other size asked for, for [`CARRY_FOR`] running, before it moves as any
/// monitor does (see [`World::carry_on`]): well past a hand's drift as the stick rests
/// (a hundredth or two).
const CARRY_TURN: f32 = 0.04;

/// ... and for so long running (seconds): a hand's twitch is no carry.
const CARRY_FOR: f32 = 0.055;

/// How much of a monitor outside a group carried one of the group may hide, or be seen
/// behind, before the group stops (2 %: a seam seen at a slant).
const GROUP_SLIVER: f64 = 0.02;

/// `after`, where a monitor goes from `before`, no larger or smaller than lets every
/// one of `placements` that goes `along` with it, one piece, stay within the size
/// limits (one outside them goes no further out): one scale for all, its own too, or
/// they would go into each other as it alone went on growing.
fn one_scale(
    placements: &BTreeMap<DisplayKey, Placement>,
    along: impl Fn(DisplayKey) -> bool,
    before: &Placement,
    after: Placement,
) -> Placement {
    let width = before.width.max(1e-3);
    let mut scale = after.width / width;
    for (other, p) in placements {
        if along(*other) {
            let w = p.width.max(1e-3);
            scale = scale.clamp(0.2f32.min(w) / w, 8.0f32.max(w) / w);
        }
    }
    // As it was asked to the bit where nothing stops it.
    if scale == after.width / width {
        return after;
    }
    Placement {
        width: width * scale,
        ..after
    }
}

/// Every one of `placements` that goes `along` moves as a monitor went from `before`
/// to `after` (see [`one_scale`]), one piece: moved, turned and scaled with it.
fn carry_along(
    placements: &mut BTreeMap<DisplayKey, Placement>,
    along: impl Fn(DisplayKey) -> bool,
    before: &Placement,
    after: &Placement,
) {
    let scale = after.width / before.width.max(1e-3);
    for (other, p) in placements.iter_mut() {
        if along(*other) {
            *p = moved_along(p, before, after, scale);
        }
    }
}

impl World {
    // ---- Hands ----

    /// Whether the whole arrangement goes along with monitor `id` in a hand, as one
    /// piece ("All together": monitors and the laptop screen, not window panels).
    fn carries_all(&self, s: &Settings, id: DisplayKey) -> bool {
        s.drag == Drag::All && !self.cinema && !self.is_window(id) && self.streams(id)
    }

    /// `after`, where monitor `id` goes from `before` in a hand, at a size what goes
    /// along with it can keep up with (see [`one_scale`]). With "All together" nothing
    /// else is put apart in the frame (see [`World::makes_room`]), so the pairs a frame
    /// may look at closely are all for this; with a group, which the others then make
    /// room for, one step's, owed by the steps that follow (see [`layout::Apart::owe`]):
    /// a frame looks at no more than its steps may. The caller clears what is owed once
    /// they are done. A group of thirty or so nearly all near each other runs out of
    /// pairs before it knows a size clear, and does not get larger or smaller as one.
    fn kept_one_piece(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        before: &Placement,
        after: Placement,
    ) -> Placement {
        let (p, spent) = if self.carries_all(s, id) {
            let along = |other| other != id && !window(&self.screens, other);
            let p = one_scale(&self.placements, along, before, after);
            let mut first = std::mem::take(&mut self.unbent_first);
            let out = self.unbent(s, id, (before, p), along, &mut first, 4 * STEP_WORK);
            self.unbent_first = first;
            out
        } else {
            let Some(slot) = self.slot_of(id) else {
                return after;
            };
            let group = &self.groups[slot];
            let p = one_scale(&self.placements, |k| group.contains(&k), before, after);
            let mut first = std::mem::take(&mut self.unbent_first);
            let along = |k| group.contains(&k);
            let (p, spent) = self.unbent(s, id, (before, p), along, &mut first, STEP_WORK);
            self.unbent_first = first;
            self.apart.owe(spent);
            (p, spent)
        };
        self.apart.counted(spent);
        p
    }

    /// `after`, where monitor `id` goes from `before` with what goes `along` with it, one
    /// piece, at a size where none of them cuts into another as drawn that did not as
    /// they stand: everything grows or shrinks with it, but the cylinder curved ones are
    /// drawn on does not, so their bows may come to cut. Asked for a size where they
    /// would, as near it as they do not (to a millimetre of its width). And how many
    /// pairs it looked at closely: no more than `allowed`. Where that is not enough to
    /// know, it stops as large (or small) as it knows to be clear, as it stands where
    /// it knows nothing: never through a cut. `first`: the cuts first looked at in this
    /// hold (see [`World::unbent_first`]), those looked at now added.
    fn unbent(
        &self,
        s: &Settings,
        id: DisplayKey,
        (before, after): (&Placement, Placement),
        along: impl Fn(DisplayKey) -> bool,
        first: &mut FirstCuts,
        allowed: usize,
    ) -> (Placement, usize) {
        /// Pairs whose balls may come this near are looked at closely too: two faces
        /// folded edge to edge may be a centimetre apart (`space::cut`).
        const BEYOND: f32 = 0.02;
        let curve = self.curve_radius(s);
        if curve.is_none() || after.width == before.width {
            return (after, 0);
        }
        let piece: Vec<(DisplayKey, Placement, f32)> = self
            .sizes
            .iter()
            .filter(|m| m.0 == id || along(m.0))
            .filter_map(|&(k, w, h)| {
                Some((k, *self.placements.get(&k)?, h as f32 / w.max(1) as f32))
            })
            .collect();
        // Each of them with it `width` wide.
        let faces = |width: f32| -> Vec<Face> {
            let to = Placement { width, ..after };
            let scale = width / before.width.max(1e-3);
            piece
                .iter()
                .map(|&(k, p, aspect)| {
                    let p = if k == id {
                        to
                    } else {
                        moved_along(&p, before, &to, scale)
                    };
                    self.face(s, k, &p, p.width * aspect)
                })
                .collect()
        };
        // Only pairs that may come near enough to cut at some size between the two are
        // looked at closely. At `t` times the size, the middles of their chords are `t`
        // times as far apart and their chords `t` times as large, their bows no deeper
        // than at the larger size: the balls round them (see `Face::ball`) stay apart
        // where `small * (apart - reach) > bows`.
        let (now, large) = (faces(before.width), faces(before.width.max(after.width)));
        let small = before.width.min(after.width) / before.width.max(1e-3);
        let reach = |f: &Face| Vec2::new(f.at.width, f.height).length() / 2.0;
        let mut near = Vec::new();
        for i in 0..now.len() {
            for j in i + 1..now.len() {
                let apart = now[i].at.position.distance(now[j].at.position);
                let bows = large[i].sagitta() + large[j].sagitta() + BEYOND;
                if small * (apart - reach(&now[i]) - reach(&now[j])) <= bows {
                    near.push((i, j));
                }
            }
        }
        let spent = std::cell::Cell::new(0);
        // The pairs that cut with it `width` wide, each but those of `known` (with how
        // deep they may) at all, or the first of them; `None` where the pairs allowed
        // ran out before that was known.
        let cutting = |width: f32, known: &[KnownCut], every: bool| {
            let faces = faces(width);
            let mut out = Vec::new();
            for &(i, j) in &near {
                if spent.get() >= allowed {
                    return None;
                }
                spent.set(spent.get() + 1);
                // As deep as at first, scaled as the piece is, and half the slack.
                let may = known.iter().find(|k| k.0 == (i, j)).map_or(0.0, |k| {
                    let (depth, first) = k.1;
                    depth * width / first.max(1e-3) + space::CUT_SLACK / 2.0
                });
                let (a, b) = (faces[i].grown(-may), faces[j].grown(-may));
                if space::cut(&a, &b) {
                    out.push(((i, j), (0.0, width)));
                    if !every {
                        break;
                    }
                }
            }
            Some(out)
        };
        // Rigidly moved, as large as it stands, it cuts as it does now: those that cut
        // may go on so, no deeper than when first looked at in this hold (as a resize
        // lets them, see `layout::Apart`; else each frame a little deeper).
        let Some(mut was) = cutting(before.width, &[], true) else {
            return (
                Placement {
                    width: before.width,
                    ..after
                },
                spent.get(),
            );
        };
        for ((i, j), may) in &mut was {
            let (a, b) = (piece[*i].0, piece[*j].0);
            let key = if a < b { (a, b) } else { (b, a) };
            *may = match first.get(&key) {
                Some(&first) => first,
                None => {
                    // A depth is found by halving: about fourteen looks at the pair.
                    if spent.get() + 14 > allowed {
                        let width = before.width;
                        return (Placement { width, ..after }, spent.get());
                    }
                    spent.set(spent.get() + 14);
                    let at = (space::cut_depth(&now[*i], &now[*j]), before.width);
                    first.insert(key, at);
                    at
                }
            };
        }
        let fine = |width: f32| cutting(width, &was, false).is_some_and(|c| c.is_empty());
        if fine(after.width) {
            return (after, spent.get());
        }
        let (mut ok, mut no) = (before.width, after.width);
        while (no - ok).abs() > 1e-3 && spent.get() < allowed {
            let mid = (ok + no) / 2.0;
            if fine(mid) {
                ok = mid;
            } else {
                no = mid;
            }
        }
        (Placement { width: ok, ..after }, spent.get())
    }

    /// "Move all together": monitor `id` went from `before` to `after` in the user's
    /// hand, and the rest of the arrangement (monitors and the laptop screen, not
    /// window panels) goes along as one piece: moved, turned and scaled with it.
    fn carry_all(&mut self, s: &Settings, id: DisplayKey, before: &Placement, after: &Placement) {
        if !self.carries_all(s, id) {
            return;
        }
        let screens = &self.screens;
        carry_along(
            &mut self.placements,
            |other| other != id && !window(screens, other),
            before,
            after,
        );
    }

    /// The hands hold nothing now, and carry no group.
    pub(super) fn drop_holds(&mut self) {
        self.apart.end();
        (self.full, self.wanted) = (None, None);
        for grab in &mut self.grabs {
            grab.clear();
        }
        self.taken = [None, None];
        self.unbent_first.clear();
        self.sized_at = [None, None];
        (self.carrying, self.carried_for) = ([false; 2], [0.0; 2]);
        self.paused = [false, false];
        for group in self.groups.iter_mut().chain(&mut self.same_size) {
            group.clear();
        }
    }

    /// The hand (0 or 1) that holds monitor `id`.
    pub(super) fn slot_of(&self, id: DisplayKey) -> Option<usize> {
        self.grabs
            .iter()
            .position(|g| g.held == Some(Thing::Display(id)))
    }

    /// The group carried with monitor `id`, its anchor, goes along as it went from
    /// `before` to `after` in a hand: moved, turned and scaled with it, one piece.
    fn carry_group(&mut self, id: DisplayKey, before: &Placement, after: &Placement) {
        let Some(slot) = self.slot_of(id) else {
            return;
        };
        let group = &self.groups[slot];
        carry_along(
            &mut self.placements,
            |other| group.contains(&other),
            before,
            after,
        );
    }

    /// Whether the group carried with monitor `id` stays within the bounds (see
    /// `layout::limit`) as it goes from `before` to `after`, seen from `head` (one that
    /// stood outside them goes no further out), and is seen as it was (none of it hides
    /// more of another, see `layout::seen_as_before`).
    fn group_within(
        &self,
        s: &Settings,
        id: DisplayKey,
        before: &Placement,
        after: &Placement,
        head: Vec3,
    ) -> bool {
        let Some(slot) = self.slot_of(id) else {
            return true;
        };
        let scale = after.width / before.width.max(1e-3);
        let group = &self.groups[slot];
        // Where the group stood when taken (it is one piece with the anchor): how it is
        // seen and what it may hide is as there, not a little more each frame.
        let taken = self.taken[slot].map_or(*before, |t| t.0);
        let back = taken.width / before.width.max(1e-3);
        let member = |i: usize, moved: bool| {
            let (k, at) = match i.checked_sub(1) {
                None => (id, *before),
                Some(j) => {
                    let k = group[j];
                    (k, self.placements.get(&k).copied().unwrap_or(*before))
                }
            };
            let p = match (moved, i) {
                (false, _) => moved_along(&at, before, &taken, back),
                (true, 0) => *after,
                (true, _) => moved_along(&at, before, after, scale),
            };
            (p, p.width * self.aspect_of(k))
        };
        let seen = layout::seen_as_before(
            group.len() + 1,
            |i| member(i, false),
            |i| member(i, true),
            head,
        );
        // Of the group or held: those go along or are the hand's.
        let along = |k: DisplayKey| k == id || group.contains(&k) || self.slot_of(k).is_some();
        let own = self.physical();
        seen && group.iter().all(|f| {
            let Some(was) = self.placements.get(f) else {
                return true;
            };
            let aspect = self.aspect_of(*f);
            let bounds = self.bounds.loosened_for(was, aspect, head);
            let p = moved_along(was, before, after, scale);
            let at_first = moved_along(was, before, &taken, back);
            // The PC's own displays go along as one piece however far away or wide they
            // look, as the hand could take the row back: one of them far out of reach
            // does not keep the row where it is. Not too near, nor too low, nor into
            // another or over one all the same.
            let bounds = if own.iter().any(|o| o.0 == *f) {
                layout::Bounds {
                    far_m: f32::INFINITY,
                    angle: std::f32::consts::PI,
                    ..bounds
                }
            } else {
                bounds
            };
            layout::within(&p, aspect, head, self.floor, &bounds)
                && !self.worse_for(s, *f, (&at_first, &p), aspect, head, along)
        })
    }

    /// Whether monitor `id`, carried from `was` to `p` (`aspect`), goes into a monitor
    /// not `along` it did not go into, or hides one or is hidden by one, seen from
    /// `eye`, more than it did (or than [`GROUP_SLIVER`]). Takes no memory.
    fn worse_for(
        &self,
        s: &Settings,
        id: DisplayKey,
        (was, p): (&Placement, &Placement),
        aspect: f32,
        eye: Vec3,
        along: impl Fn(DisplayKey) -> bool,
    ) -> bool {
        use prostir_layout::space::hidden_by;
        let (h0, h) = (was.width * aspect, p.width * aspect);
        self.sizes.iter().any(|&(other, w, oh)| {
            let Some(q) = self
                .placements
                .get(&other)
                .filter(|_| other != id && !along(other))
            else {
                return false;
            };
            let qh = q.width * oh as f32 / w.max(1) as f32;
            let more = |now: f64, then: f64| now > then.max(GROUP_SLIVER) + 1e-4;
            let cut = |a: &Placement, ah: f32| {
                space::cut(&self.face(s, id, a, ah), &self.face(s, other, q, qh))
            };
            (cut(p, h) && !cut(was, h0))
                || more(hidden_by(p, h, q, qh, eye), hidden_by(was, h0, q, qh, eye))
                || more(hidden_by(q, qh, p, h, eye), hidden_by(q, qh, was, h0, eye))
        })
    }

    /// The monitor of `group` that carries it (its anchor): the main display of the
    /// PC where it is one of them, else the one nearest the middle of the arrangement as
    /// the eye sees it.
    pub(super) fn anchor_of(&self, group: &[DisplayKey]) -> Option<DisplayKey> {
        if let Some(primary) = self.primary().filter(|p| group.contains(p)) {
            return Some(primary);
        }
        let frame = layout::frame(self.center, 0.0);
        group
            .iter()
            .filter_map(|id| {
                let p = self.placements.get(id)?;
                let local = frame.to_local(p.position);
                Some((local.angle_between(Vec3::NEG_Z), *id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    /// Hand `slot` takes monitor `id`. With "Row" the rest of the group glued to it goes
    /// along when it is the group's anchor (see [`World::anchor_of`]); another monitor
    /// of a group goes alone, and what the other hand carries is not of its group. With
    /// "One monitor" it is always alone: the group it is glued to is only worked out for
    /// what the magnet must not do to it (resize it to the size of a neighbour it came
    /// out of the row of), and none of it moves. Groups only with the magnet on, without
    /// "All together", not in cinema.
    fn take_group(&mut self, s: &Settings, id: DisplayKey, slot: usize) {
        let mut group = std::mem::take(&mut self.groups[slot]);
        group.clear();
        let mut same = std::mem::take(&mut self.same_size[slot]);
        same.clear();
        if s.magnet
            && s.drag != Drag::All
            && !self.cinema
            && !self.is_window(id)
            && self.streams(id)
        {
            layout::glued_group(
                &self.placements,
                &self.sizes,
                self.center.0,
                id,
                &mut self.stick,
                &mut group,
            );
            // Glued to it already: the magnet gives it none of their sizes.
            same.extend(group.iter().filter(|f| **f != id));
            let other = 1 - slot;
            let held = self.grabs[other].held.and_then(Thing::display);
            group.retain(|f| {
                Some(*f) != held
                    && !self.groups[other].contains(f)
                    && !window(&self.screens, *f)
                    && self.streams(*f)
            });
            if s.drag == Drag::Row && self.anchor_of(&group) == Some(id) {
                group.retain(|f| *f != id);
                // The PC's own displays go as one piece: one of them glued to the row
                // takes the others along, glued to it or not, and those whose picture
                // is away for now too (they come back where they stand).
                let own = self.physical();
                if group.iter().any(|f| own.iter().any(|p| p.0 == *f)) {
                    for &(p, _) in own {
                        if p != id
                            && !group.contains(&p)
                            && Some(p) != held
                            && !self.groups[other].contains(&p)
                        {
                            group.push(p);
                        }
                    }
                }
            } else {
                group.clear();
            }
        }
        // Nor the sizes of the PC's own displays, which are as the PC makes them.
        same.extend(
            self.screens
                .iter()
                .filter(|(_, sc)| sc.listed.is_some_and(|l| l.kind == Kind::Physical))
                .map(|(k, _)| *k),
        );
        self.groups[slot] = group;
        self.same_size[slot] = same;
    }

    /// Whether the magnet may give monitor `id`, held by hand `slot`, its neighbour's
    /// size: the hand moved it (a centimetre or more) and did not resize it, and it is
    /// a monitor (not one of the PC's own displays).
    fn may_resize(&self, id: DisplayKey, slot: Option<usize>) -> bool {
        let Some((taken, resized)) = slot.and_then(|i| self.taken[i]) else {
            return false;
        };
        !resized
            && listed(&self.screens, id).is_some_and(|l| l.kind == Kind::Monitor)
            && self
                .placements
                .get(&id)
                .is_some_and(|p| p.position.distance(taken.position) >= 0.01)
    }

    /// What moves with the hands now: the held monitors and the groups they carry, and
    /// with "move all together" every monitor that goes along (drawn where it is, not
    /// catching up, or the arrangement would tear apart while it moves).
    pub(super) fn moving_now(&mut self, s: &Settings) {
        self.moving.clear();
        self.moving
            .extend(self.grabs.iter().filter_map(|g| g.held?.display()));
        // A group goes with the hand that holds its anchor (none left over from a
        // hold that ended otherwise).
        let (grabs, groups) = (&self.grabs, &self.groups);
        self.moving.extend(
            groups
                .iter()
                .zip(grabs)
                .filter(|(_, h)| h.held.is_some_and(|t| t.display().is_some()))
                .flat_map(|(g, _)| g.iter().copied()),
        );
        // What makes room for a monitor being resized, or it would be drawn into them.
        if self.in_resize() {
            self.moving.extend(self.apart.moved());
        }
        let carrying = s.drag == Drag::All
            && !self.cinema
            && self
                .moving
                .iter()
                .chain(self.resizing.iter())
                .any(|id| self.streams(*id) && !window(&self.screens, *id));
        if carrying {
            let screens = &self.screens;
            self.moving
                .extend(self.placements.keys().filter(|id| !window(screens, **id)));
        }
    }

    /// The magnet: where monitor `id`, let go now, would stick, with the group it
    /// carries (on a wall in its plane; not for window panels). Takes no memory once
    /// the magnet's is large enough.
    pub fn stick_of(&mut self, s: &Settings, id: DisplayKey) -> Option<layout::Stick<DisplayKey>> {
        let slot = self.slot_of(id);
        self.stick_with(s, id, slot)
    }

    /// [`World::stick_of`] for monitor `id` in hand `slot`: the group it carries goes
    /// along, and it takes its neighbour's size only where [`World::may_resize`] says,
    /// from none it was glued to when taken nor from the PC's own displays.
    fn stick_with(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
    ) -> Option<layout::Stick<DisplayKey>> {
        let resize = self.may_resize(id, slot);
        let Some(i) = slot else {
            return self.stick_among(s, id, &[], None);
        };
        let (group, same) = (
            std::mem::take(&mut self.groups[i]),
            std::mem::take(&mut self.same_size[i]),
        );
        let stick = self.stick_among(s, id, &group, resize.then_some(&same[..]));
        (self.groups[i], self.same_size[i]) = (group, same);
        stick
    }

    /// The magnet for `id` with `followers` going along, its neighbour's size as
    /// `size_from` says (see `layout::stick_group`).
    fn stick_among(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        followers: &[DisplayKey],
        size_from: Option<&[DisplayKey]>,
    ) -> Option<layout::Stick<DisplayKey>> {
        // Lying down the monitors are a tilted band the presets keep exact; window
        // panels float on their own.
        if self.cinema
            || !s.magnet
            || s.drag == Drag::All
            || self.tilt != 0.0
            || self.is_window(id)
            || !self.streams(id)
        {
            return None;
        }
        if s.preset == Preset::Wall {
            layout::stick_group_on_wall(
                &self.placements,
                &self.sizes,
                self.center,
                id,
                followers,
                size_from,
                &mut self.stick,
            )
        } else {
            layout::stick_group(
                &self.placements,
                (&self.sizes, self.curve_radius(s)),
                self.center,
                id,
                followers,
                size_from,
                &mut self.stick,
            )
        }
    }

    /// Where `thing` goes now, for a hand to move it from (the menu, the keyboard
    /// window, a display).
    pub fn place(&self, thing: Thing) -> Option<Placement> {
        match thing {
            Thing::Menu => Some(self.menu),
            Thing::Keyboard => self.keyboard,
            Thing::Display(id) => self.placements.get(&id).copied(),
            Thing::MenuButton | Thing::Wrist | Thing::Attach(_) | Thing::Adding { .. } => None,
        }
    }

    /// A hand takes `thing`, where it is drawn: a monitor still easing towards its
    /// place goes on from there (its place becomes the drawn one), so it does not jump
    /// under the hand. With "move all together" the same goes for every monitor that
    /// goes along with it (see `moving_now`), or they would jump to where they were
    /// going. The anchor of a group takes the group along (see [`World::take_group`]);
    /// a monitor of the group the other hand carries comes out of it. Where it is
    /// taken at; `None` for what cannot be taken, for what a hand holds already, while
    /// both hands hold something, and for a monitor while the arrangement is locked
    /// (`Settings::locked`: the menu and the keyboard window are taken still).
    pub fn hold(&mut self, thing: Thing, s: &Settings) -> Option<Placement> {
        if self.holds(thing) {
            return None;
        }
        let free = self.grabs.iter().position(|g| g.held.is_none())?;
        let at = match thing {
            Thing::Display(_) if s.locked => return None,
            Thing::Display(id) => {
                let carries = self.carries_all(s, id);
                self.placements.get(&id)?;
                for group in &mut self.groups {
                    group.retain(|f| *f != id);
                }
                self.take_group(s, id, free);
                let (screens, group) = (&self.screens, &self.groups[free]);
                for (other, p) in &mut self.placements {
                    if group.contains(other)
                        && let Some(drawn) = shown_at(screens, *other)
                    {
                        *p = *drawn;
                    }
                }
                let target = self.placements.get_mut(&id)?;
                if let Some(drawn) = shown_at(&self.screens, id) {
                    *target = *drawn;
                }
                let at = *target;
                if carries {
                    let screens = &self.screens;
                    for (other, p) in &mut self.placements {
                        if !window(screens, *other)
                            && let Some(drawn) = shown_at(screens, *other)
                        {
                            *p = *drawn;
                        }
                    }
                }
                at
            }
            _ => {
                let at = self.place(thing)?;
                self.groups[free].clear();
                at
            }
        };
        self.taken[free] = thing.display().map(|_| (at, false));
        if !self.holding() {
            self.unbent_first.clear();
        }
        (self.sized_at[free], self.paused[free]) = (None, false);
        (self.carrying[free], self.carried_for[free]) = (false, 0.0);
        self.grabs.get_mut(free)?.held = Some(thing);
        Some(at)
    }

    /// Where a monitor in a hand may stand (from the numbers of how the hands feel).
    pub fn set_bounds(&mut self, bounds: layout::Bounds) {
        self.bounds = bounds;
    }

    /// Whether monitor `id` at `p` (`aspect`: its height over its width) would cut
    /// into another monitor, hide one or be hidden by one from `eye` (more than a
    /// sliver of a seam). Takes no memory.
    fn troubles(
        &self,
        s: &Settings,
        id: DisplayKey,
        p: &Placement,
        aspect: f32,
        eye: Vec3,
    ) -> bool {
        use prostir_layout::space::hidden_by;
        const SLIVER: f64 = 0.03;
        let h = p.width * aspect;
        self.sizes.iter().any(|&(other, w, oh)| {
            let Some(q) = self.placements.get(&other).filter(|_| other != id) else {
                return false;
            };
            let qh = q.width * oh as f32 / w.max(1) as f32;
            space::cut(&self.face(s, id, p, h), &self.face(s, other, q, qh))
                || hidden_by(p, h, q, qh, eye) > SLIVER
                || hidden_by(q, qh, p, h, eye) > SLIVER
        })
    }

    /// The height of display `id`'s picture over its width (none: not known yet).
    fn aspect_of(&self, id: DisplayKey) -> f32 {
        stream(&self.screens, id)
            .or_else(|| self.placed_for.get(&id).copied())
            .map_or(9.0 / 16.0, |(w, h)| h as f32 / w.max(1) as f32)
    }

    /// `thing`, in a hand, is now at `p` (worked out from where it was, see
    /// [`World::place`]): the keyboard window stays flat, a monitor on a wall stays
    /// parallel to it, a monitor stays within the bounds (see `layout::limit`: further
    /// away rather than too near, nearer rather than too far, never too low; one the
    /// app made outside them goes no further out), and with
    /// "move all together" the rest goes along as one piece. `head`: where the head is.
    pub fn drag(&mut self, s: &Settings, thing: Thing, mut p: Placement, head: Vec3) {
        // A display no hand holds any more (let go of by "Line up", "Reset", another
        // layout or cinema while the hand still carried it) stays where that put it:
        // carried on, it would go through the others, and nothing would put it apart
        // as it is let go.
        if thing.display().is_some() && !self.holds(thing) {
            return;
        }
        let wall = s.preset == Preset::Wall && !self.cinema;
        if thing == Thing::Keyboard {
            // It follows the hand but stays flat, like the desk.
            p.rotation = lying_flat(p.position, head);
        } else if wall && thing != Thing::Menu {
            // On a wall, monitors stay parallel to it wherever they go.
            p.rotation = Quat::from_rotation_y(self.center.1);
        }
        // Resized in this hand and now carried on with no other size asked for, far
        // enough round the eye for long enough: a move as any. A frame that asks for
        // another size is where the hand put it as it resized it.
        let hand = p.position;
        if let Some(id) = thing.display()
            && let Some(slot) = self.slot_of(id)
            && let Some(was) = self.placements.get(&id)
            && let Some((at, _)) = &mut self.sized_at[slot]
        {
            let far = (hand - head).angle_between(*at - head) > CARRY_TURN;
            if (was.width - p.width).abs() > 1e-5 || self.resizing == Some(id) {
                *at = hand;
                (self.carrying[slot], self.carried_for[slot]) = (false, 0.0);
            } else if !far {
                (self.carrying[slot], self.carried_for[slot]) = (false, 0.0);
            } else if self.resizes_in(slot) {
                self.carrying[slot] = true;
                if self.carried_for[slot] >= CARRY_FOR {
                    self.carry_on(s, id, slot);
                }
            }
        }
        if let Some(id) = thing.display() {
            let aspect = self.aspect_of(id);
            let was = self.placements.get(&id).copied();
            let bounds = match &was {
                Some(was) => self.bounds_for(id, was, aspect, head),
                None => self.bounds,
            };
            let limited = layout::limit(p, aspect, head, self.floor, &bounds, layout::Keep::Size);
            // The bounds never put it into another monitor or over one: where they
            // would (and where the hand put it would not), it stays where it was. One
            // being resized goes there all the same: the others make room.
            p = match was {
                Some(was)
                    if limited != p
                        && !(self.sizing(id) && self.makes_room(s, id))
                        && self.troubles(s, id, &limited, aspect, head)
                        && !self.troubles(s, id, &p, aspect, head) =>
                {
                    was
                }
                _ => limited,
            };
            if let Some(was) = &was {
                p = self.kept_one_piece(s, id, was, p);
            }
            // A group it carries turns round the eye with it, and stays within them too:
            // where one of it would not, the group stays where it was.
            if let Some(was) = was
                && self.slot_of(id).is_some_and(|i| !self.groups[i].is_empty())
            {
                p = anchor_at(&was, p, head, wall);
                if !self.group_within(s, id, &was, &p, head) {
                    p = was;
                }
            }
        }
        if let Some(id) = thing.display() {
            let Some(before) = self.placements.get(&id).copied() else {
                return;
            };
            let resized = (before.width - p.width).abs() > 1e-5;
            if resized {
                self.resized(id);
            }
            // Resized once, it is moved so until it is let go or carried on with no other
            // size (see `carry_on`): a moment without the stick is no end of it, nor is
            // the hand's drift meanwhile, and as it gets smaller the others come back.
            let slot = self.slot_of(id);
            if self.sizing(id) && self.makes_room(s, id) {
                // `p` is within the bounds at its own size: at another, made smaller
                // where it has to be.
                let (aspect, floor) = (self.aspect_of(id), self.floor);
                let bounds = self.bounds_for(id, &before, aspect, head);
                let bounded = |width, from: Placement| {
                    let p = Placement { width, ..from };
                    layout::limit(p, aspect, head, floor, &bounds, layout::Keep::Place)
                };
                let both = self.resizing == Some(id);
                let wanted = self.wanted.filter(|_| both).unwrap_or(p.width);
                if resized && p.width < before.width && self.shrink_to(s, id, slot, p) {
                    self.full = None;
                } else if self.resize_to(s, id, slot, bounded(before.width, p)) {
                    // Moved, then as large as there is room for.
                    if resized && p.width > before.width {
                        let from = self.placements.get(&id).copied().unwrap_or(before);
                        self.grow(s, id, slot, &from, bounded(p.width, from));
                    }
                } else if wanted != before.width && self.resize_to(s, id, slot, bounded(wanted, p))
                {
                    // There is room there only at the size asked for: with each tried
                    // alone, it could get neither there nor to that size.
                    self.full = None;
                } else if resized && p.width > before.width {
                    // With no room there, it stays where it was.
                    self.grow(s, id, slot, &before, bounded(p.width, before));
                }
                self.apart.owe(0);
                self.dragged |= self.placements.get(&id) != Some(&before);
                if let Some(i) = slot
                    && (resized || self.resizing == Some(id))
                    && let Some(now) = self.placements.get(&id)
                {
                    self.sized_at[i] = Some((hand, *now));
                    (self.carrying[i], self.carried_for[i]) = (false, 0.0);
                    self.paused[i] = false;
                }
                return;
            }
        }
        self.apart.owe(0);
        let target = match thing {
            Thing::Menu => &mut self.menu,
            Thing::Keyboard => match &mut self.keyboard {
                Some(k) => k,
                None => return,
            },
            Thing::Display(id) => match self.placements.get_mut(&id) {
                Some(t) => t,
                None => return,
            },
            Thing::MenuButton | Thing::Wrist | Thing::Attach(_) | Thing::Adding { .. } => return,
        };
        let before = *target;
        *target = p;
        if let Some(id) = thing.display() {
            self.dragged |= before != p;
            self.carry_all(s, id, &before, &p);
            self.carry_group(id, &before, &p);
        }
    }

    /// Whether monitor `id` is being resized, or was in the hand that still holds it.
    fn sizing(&self, id: DisplayKey) -> bool {
        self.resizing == Some(id) || self.slot_of(id).is_some_and(|i| self.resizes_in(i))
    }

    /// The bounds for monitor `id` at `was`, seen from `head`: loosened as far as it
    /// stands outside them, and during a resize as far as it did when that began, so it
    /// can get back.
    fn bounds_for(
        &self,
        id: DisplayKey,
        was: &Placement,
        aspect: f32,
        head: Vec3,
    ) -> layout::Bounds {
        let bounds = self.bounds.loosened_for(was, aspect, head);
        match self.apart.first(id).filter(|_| self.sizing(id)) {
            Some(first) => bounds.loosened_for(&first, aspect, head),
            None => bounds,
        }
    }

    /// A monitor was resized in a hand that still holds it, or is being resized.
    pub(super) fn in_resize(&self) -> bool {
        self.apart.on()
            && (self.resizing.is_some()
                || (0..2).any(|i| {
                    self.grabs[i].held.is_some_and(|h| h.display().is_some())
                        && (self.resizes_in(i) || self.paused[i])
                }))
    }

    /// Whether the monitor hand `slot` holds was resized in it, and is not carried on
    /// since as any monitor is (see [`World::carry_on`]).
    pub(super) fn resizes_in(&self, slot: usize) -> bool {
        self.taken[slot].is_some_and(|t| t.1) && self.sized_at[slot].is_some()
    }

    /// Monitor `id`, resized in hand `slot` (not with both hands now), is carried on in
    /// it with no other size: from here it is moved as any monitor (it passes the others
    /// freely, and they make no room for it), as if let go and taken again where it
    /// stands. The others go back where they made room for it in the last frame that
    /// resized it (the frames before the carry was told from a drift moved it as a
    /// resize), and stay there; it keeps its size, also by the magnet. Their homes are
    /// kept (the resize waits, see `paused`): resized again in that hand, the resize goes
    /// on, and as it gets smaller they come back.
    fn carry_on(&mut self, s: &Settings, id: DisplayKey, slot: usize) {
        if let Some((_, back)) = self.sized_at[slot]
            && self.makes_room(s, id)
        {
            // How far the others stand from their homes, all together.
            let away = |w: &Self| -> f32 {
                w.apart
                    .all()
                    .filter(|a| a.0 != id)
                    .filter_map(|a| Some(w.placements.get(&a.0)?.position.distance(a.2.position)))
                    .sum()
            };
            self.look_round(s, Some(slot));
            let (placed, kept, far) = (self.placements.clone(), self.apart.clone(), away(self));
            self.apart.allow(STEP_WORK);
            // Nearer where they stood as it began as they were for it then, or as they
            // are now (it may have been carried back towards where they were).
            if !self.step(id, Some(slot), back, Rule::NoWorse) || away(self) >= far {
                (self.placements, self.apart) = (placed, kept);
            }
        }
        (self.sized_at[slot], self.paused[slot]) = (None, true);
        (self.carrying[slot], self.carried_for[slot]) = (false, 0.0);
        if let (Some(t), Some(at)) = (&mut self.taken[slot], self.placements.get(&id)) {
            t.0 = *at;
        }
    }

    /// Whether the others make room for monitor `id` as it is resized (see
    /// [`World::resize_to`]): not in cinema, for a window panel, nor where everything
    /// goes along with it.
    fn makes_room(&self, s: &Settings, id: DisplayKey) -> bool {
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
    fn look_round(&mut self, s: &Settings, slot: Option<usize>) {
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
    fn held_by_other(&self, k: DisplayKey, slot: Option<usize>) -> Option<usize> {
        (0..2).filter(|i| Some(*i) != slot).find(|&i| {
            self.grabs[i]
                .held
                .is_some_and(|h| h == Thing::Display(k) || self.groups[i].contains(&k))
        })
    }

    /// One step of `apart`, as it is synced: monitor `id` goes to `to`, with the group
    /// of hand `slot`, and the others make room, each within the bounds a hand keeps to
    /// (or no further out of them than at home). `rule`: see `layout::Rule`.
    /// Whether it fits; where not, nothing moves.
    fn step(&mut self, id: DisplayKey, slot: Option<usize>, to: Placement, rule: Rule) -> bool {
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
        let group = slot.map_or(&[][..], |i| &self.groups[i]);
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
                |home, p, aspect| {
                    let bounds = self.bounds.loosened_for(home, aspect, eye);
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
    fn resize_to(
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
    fn shrink_to(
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
    fn grow(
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
    fn release(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        stick: Option<Placement>,
    ) -> bool {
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

    /// Puts apart those owed (see [`Owed`]) that both show and are in no hand, once no
    /// resize is on: the other makes room, or where it has none the one it is in the way
    /// of. Those for which neither has room.
    pub(super) fn put_apart(&mut self, s: &Settings) -> Vec<DisplayKey> {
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
    pub(super) fn apart_as_curved(&mut self, s: &Settings) {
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

    /// The hands let go of what they resized, unless one still holds such a monitor:
    /// what waited for that is done. With no room for two to be put apart, the one
    /// resized gets smaller.
    pub(super) fn end_resize(&mut self, s: &Settings) {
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
    fn resized(&mut self, id: DisplayKey) {
        let Some(i) = self.slot_of(id) else {
            return;
        };
        if let Some((_, resized)) = self.taken[i].as_mut() {
            *resized = true;
            if self.sized_at[i].is_none()
                && let Some(p) = self.placements.get(&id)
            {
                (self.sized_at[i], self.paused[i]) = (Some((p.position, *p)), false);
                (self.carrying[i], self.carried_for[i]) = (false, 0.0);
            }
        }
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
                        let group = &self.groups[i];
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
                    && let Some((taken, _)) = self.taken[i]
                {
                    moved |= self.clear_dropped(s, id, i, &taken);
                }
                if let Some(i) = slot {
                    self.grabs[i].clear();
                    self.groups[i].clear();
                    self.taken[i] = None;
                    (self.sized_at[i], self.paused[i], self.carrying[i]) = (None, false, false);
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
    pub(super) fn free_hand(&mut self, slot: usize) {
        self.grabs[slot].clear();
        self.groups[slot].clear();
        self.same_size[slot].clear();
        self.taken[slot] = None;
        (self.sized_at[slot], self.paused[slot], self.carrying[slot]) = (None, false, false);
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
        let group = self.groups[slot].clone();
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
        let bounds = self.bounds_for(id, &before, aspect, head);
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
                (self.sized_at[i], self.paused[i]) = (Some((now.position, *now)), false);
                (self.carrying[i], self.carried_for[i]) = (false, 0.0);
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
                && let Some((taken, _)) = self.taken[slot]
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

    // ---- What is seen and pointed at ----

    /// What the ray points at, as drawn. The compositor stacks its layers with no
    /// depth of their own, so of the monitors the one on top is what the person sees
    /// where they overlap, even a little further away (one glued over a row and kept
    /// over it, see `layout::DRAW_HOLD`): the first hit from the top of the stack wins.
    /// Of the rest and that monitor the nearest hit wins, and of two as near the one
    /// higher in the stack: the palm menu, "Attach", the menu, its button, the
    /// placeholder, the keyboard window (over the monitors: where it is met, no
    /// monitor is, however near), the monitors (flat ones over curved ones, each far
    /// to near). A monitor is hit where it is drawn (see
    /// `shown`). `hidden`: monitors not shown (asked to go). Nothing is allocated.
    pub fn pick(
        &self,
        ray: Ray,
        s: &Settings,
        can: Pickable,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<Target> {
        let mut best: Option<Target> = None;
        let mut consider = |thing: Thing, hit: Option<Hit>| {
            if let Some(hit) = hit
                && best.is_none_or(|b| hit.t < b.hit.t)
            {
                best = Some(Target { thing, hit });
            }
        };
        if let Some(w) = &self.wrist {
            consider(
                Thing::Wrist,
                layout::hit_surface(ray, w, wrist_menu_height(), None),
            );
        }
        if let Some(id) = can.attach
            && let Some(b) = self.attach_place(id)
        {
            consider(
                Thing::Attach(id),
                layout::hit_surface(ray, &b, attach_height(), None),
            );
        }
        if can.menu {
            consider(
                Thing::Menu,
                layout::hit_surface(ray, &self.menu, panel_height(s.large_menu), None),
            );
        }
        if let Some(b) = &self.button {
            consider(
                Thing::MenuButton,
                layout::hit_surface(ray, b, BUTTON_SIZE, None),
            );
        }
        if let Some(a) = &self.adding {
            consider(
                a.thing(),
                layout::hit_surface(ray, &a.place, a.height(), None),
            );
        }
        // The keyboard window is drawn over the monitors: where the ray meets it, it
        // covers any of them, even one nearer.
        let keys = (s.keyboard_window && !self.keyboard_tracked)
            .then_some(self.keyboard.as_ref())
            .flatten()
            .and_then(|k| layout::hit_surface(ray, k, k.width * KEYBOARD_ASPECT, None));
        if keys.is_some() {
            consider(Thing::Keyboard, keys);
        } else if let Some(m) = self.top_monitor(ray, s, &hidden) {
            consider(Thing::Display(m.id), Some(m.hit));
        }
        best
    }

    /// The monitor the ray meets highest in the compositor's stack: the flat ones (all
    /// of them, or the window panels when the monitors are curved) over the curved
    /// ones, each drawn far to near (see `order_drawing`), so walked from the last
    /// drawn. As drawn last (see `drawn_at`). Nothing is allocated.
    fn top_monitor(
        &self,
        ray: Ray,
        s: &Settings,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<Seen> {
        let curve = self.curve_radius(s);
        let flat = |id: DisplayKey| curve.is_none() || self.is_window(id);
        [true, false].into_iter().find_map(|quads| {
            self.drawn
                .iter()
                .rev()
                .filter(|id| flat(**id) == quads)
                .find_map(|&id| {
                    let (p, height) = self.drawn_at(id, &hidden)?;
                    let curve = curve.filter(|_| !quads);
                    let hit = layout::hit_surface(ray, p, height, curve)?;
                    Some(Seen {
                        id,
                        hit,
                        place: *p,
                        height,
                        curve,
                    })
                })
        })
    }

    /// Monitor `id` as drawn last, if it still stands (streams, has a place, is not
    /// `hidden`): where, and how high.
    fn drawn_at(
        &self,
        id: DisplayKey,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<(&Placement, f32)> {
        if hidden(id) || !self.placements.contains_key(&id) {
            return None;
        }
        let p = shown_at(&self.screens, id)?;
        Some((p, self.height_at(id, p)?))
    }

    /// The monitor looked at along `ray` (the gaze), as drawn and stacked (see
    /// `top_monitor`), and the point looked at across its image (0..=1 from the top
    /// left); none when the open menu (`menu`) is in front of it. Nothing is
    /// allocated.
    pub fn looked_at(
        &self,
        ray: Ray,
        s: &Settings,
        menu: bool,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<(DisplayKey, Vec2)> {
        let looked = self.top_monitor(ray, s, &hidden);
        // Looking at the menu, not past it.
        let at_menu = menu
            && layout::hit_surface(ray, &self.menu, panel_height(s.large_menu), None)
                .is_some_and(|m| looked.is_none_or(|l| m.t < l.hit.t));
        let m = looked.filter(|_| !at_menu)?;
        Some((
            m.id,
            layout::image_uv(&m.place, m.height, m.curve, m.hit.local),
        ))
    }

    /// The monitor most straight ahead of the head (not a window panel, nor one
    /// `hidden`); of two as straight ahead, the one of the smaller number.
    pub fn monitor_in_front(
        &self,
        (head, forward): (Vec3, Vec3),
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<DisplayKey> {
        self.placements
            .iter()
            .filter(|(id, _)| !self.is_window(**id) && self.streams(**id) && !hidden(**id))
            .max_by(|a, b| {
                let score = |p: &Placement| (p.position - head).normalize_or_zero().dot(forward);
                score(a.1).total_cmp(&score(b.1)).then(b.0.cmp(a.0))
            })
            .map(|(id, _)| *id)
    }

    /// Where the map looks from, and how to turn the room so it looks straight ahead:
    /// the eyes (`eye`, else where the arrangement is centred), facing the
    /// arrangement; lying down, along the band tilted up overhead (seen from below,
    /// right over the head, left and right would make no sense), as the desktop does
    /// it.
    fn map_view(&self, eye: Option<Vec3>) -> (Vec3, Quat) {
        (
            eye.unwrap_or(self.center.0),
            Quat::from_rotation_x(-self.tilt) * Quat::from_rotation_y(-self.center.1),
        )
    }

    /// Where monitor `id` stands as seen from `eye`, for the menu.
    pub fn place_of(&self, id: DisplayKey, eye: Option<Vec3>) -> ui::Place {
        let Some(p) = self.placements.get(&id) else {
            return ui::Place::Unknown;
        };
        let (eye, unturn) = self.map_view(eye);
        let local = unturn * (p.position - eye);
        let side = m::atan2(local.x, -local.z);
        let up = m::atan2(local.y, Vec2::new(local.x, local.z).length());
        if up > 0.35 {
            ui::Place::Above
        } else if up < -0.35 {
            ui::Place::Below
        } else if side < -0.26 {
            ui::Place::Left
        } else if side > 0.26 {
            ui::Place::Right
        } else {
            ui::Place::Center
        }
    }
}
