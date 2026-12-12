//! Taking and carrying: a hand takes a monitor and carries it, with the group that goes
//! along with it (or the whole arrangement, with "All together"), and the magnet says
//! where it would stick.
//!
//! These are methods of [`World`], whose fields are in the `world` module.

use super::super::{
    FirstCuts, Kind, STEP_WORK, World, anchor_at, listed, lying_flat, moved_along, shown_at,
    stream, window,
};
use crate::ids::{DisplayKey, Thing};
use crate::layout;
use crate::layout::{Placement, Rule};
use crate::settings::{Drag, Preset, Settings};
use glam::{Quat, Vec2, Vec3};
use prostir_layout::space;
use prostir_layout::space::Face;
use std::collections::BTreeMap;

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
pub(super) fn carry_along(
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
    /// Whether the whole arrangement goes along with monitor `id` in a hand, as one
    /// piece ("All together": monitors and the laptop screen, not window panels).
    pub(super) fn carries_all(&self, s: &Settings, id: DisplayKey) -> bool {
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
    pub(super) fn kept_one_piece(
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
            let group = &self.grabs[slot].group;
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
    pub(super) fn carry_all(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        before: &Placement,
        after: &Placement,
    ) {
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
    pub(in super::super) fn drop_holds(&mut self) {
        self.apart.end();
        (self.full, self.wanted) = (None, None);
        for grab in &mut self.grabs {
            grab.clear();
        }
        self.unbent_first.clear();
    }

    /// The hand (0 or 1) that holds monitor `id`.
    pub(in super::super) fn slot_of(&self, id: DisplayKey) -> Option<usize> {
        self.grabs
            .iter()
            .position(|g| g.held == Some(Thing::Display(id)))
    }

    /// The group carried with monitor `id`, its anchor, goes along as it went from
    /// `before` to `after` in a hand: moved, turned and scaled with it, one piece.
    pub(super) fn carry_group(&mut self, id: DisplayKey, before: &Placement, after: &Placement) {
        let Some(slot) = self.slot_of(id) else {
            return;
        };
        let group = &self.grabs[slot].group;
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
        let group = &self.grabs[slot].group;
        // Where the group stood when taken (it is one piece with the anchor): how it is
        // seen and what it may hide is as there, not a little more each frame.
        let taken = self.grabs[slot].taken.map_or(*before, |t| t.0);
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
            let bounds = self.shaped_bounds(s, *f).loosened_for(was, aspect, head);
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
                    arc: std::f32::consts::PI,
                    tall: std::f32::consts::PI,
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
    pub(in super::super) fn anchor_of(&self, group: &[DisplayKey]) -> Option<DisplayKey> {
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
        let mut group = std::mem::take(&mut self.grabs[slot].group);
        group.clear();
        let mut same = std::mem::take(&mut self.grabs[slot].same_size);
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
                    && !self.grabs[other].group.contains(f)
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
                            && !self.grabs[other].group.contains(&p)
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
        self.grabs[slot].group = group;
        self.grabs[slot].same_size = same;
    }

    /// Whether the magnet may give monitor `id`, held by hand `slot`, its neighbour's
    /// size: the hand moved it (a centimetre or more) and did not resize it, and it is
    /// a monitor (not one of the PC's own displays).
    fn may_resize(&self, id: DisplayKey, slot: Option<usize>) -> bool {
        let Some((taken, resized)) = slot.and_then(|i| self.grabs[i].taken) else {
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
    pub(in super::super) fn moving_now(&mut self, s: &Settings) {
        self.moving.clear();
        self.moving
            .extend(self.grabs.iter().filter_map(|g| g.held?.display()));
        // A group goes with the hand that holds its anchor (none left over from a
        // hold that ended otherwise).
        self.moving.extend(
            self.grabs
                .iter()
                .filter(|g| g.held.is_some_and(|t| t.display().is_some()))
                .flat_map(|g| g.group.iter().copied()),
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
    pub(super) fn stick_with(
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
            std::mem::take(&mut self.grabs[i].group),
            std::mem::take(&mut self.grabs[i].same_size),
        );
        let stick = self.stick_among(s, id, &group, resize.then_some(&same[..]));
        (self.grabs[i].group, self.grabs[i].same_size) = (group, same);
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

    /// Hand `hand` (0 the left, 1 the right) takes `thing`, where it is drawn, and its
    /// record says so: a monitor still easing towards its place goes on from there (its
    /// place becomes the drawn one), so it does not jump under the hand. With "move all
    /// together" the same goes for every monitor that goes along with it (see
    /// `moving_now`), or they would jump to where they were going. The anchor of a
    /// group takes the group along (see [`World::take_group`]); a monitor of the group
    /// the other hand carries comes out of it. Where it is taken at; `None` for what
    /// cannot be taken, for what a hand holds already, while that hand holds something,
    /// and for a monitor while the arrangement is locked (`Settings::locked`: the menu
    /// and the keyboard window are taken still).
    pub fn hold(&mut self, hand: usize, thing: Thing, s: &Settings) -> Option<Placement> {
        if self.holds(thing) || self.grabs.get(hand)?.held.is_some() {
            return None;
        }
        let at = match thing {
            Thing::Display(_) if s.locked => return None,
            Thing::Display(id) => {
                let carries = self.carries_all(s, id);
                self.placements.get(&id)?;
                for grab in &mut self.grabs {
                    grab.group.retain(|f| *f != id);
                }
                self.take_group(s, id, hand);
                let (screens, group) = (&self.screens, &self.grabs[hand].group);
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
                self.grabs[hand].group.clear();
                at
            }
        };
        self.grabs[hand].taken = thing.display().map(|_| (at, false));
        if !self.holding() {
            self.unbent_first.clear();
        }
        (self.grabs[hand].sized_at, self.grabs[hand].paused) = (None, false);
        (self.grabs[hand].carrying, self.grabs[hand].carried_for) = (false, 0.0);
        self.grabs.get_mut(hand)?.held = Some(thing);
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
    pub(super) fn aspect_of(&self, id: DisplayKey) -> f32 {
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
            && let Some((at, _)) = &mut self.grabs[slot].sized_at
        {
            let far = (hand - head).angle_between(*at - head) > CARRY_TURN;
            if (was.width - p.width).abs() > 1e-5 || self.resizing == Some(id) {
                *at = hand;
                (self.grabs[slot].carrying, self.grabs[slot].carried_for) = (false, 0.0);
            } else if !far {
                (self.grabs[slot].carrying, self.grabs[slot].carried_for) = (false, 0.0);
            } else if self.resizes_in(slot) {
                self.grabs[slot].carrying = true;
                if self.grabs[slot].carried_for >= CARRY_FOR {
                    self.carry_on(s, id, slot);
                }
            }
        }
        if let Some(id) = thing.display() {
            let aspect = self.aspect_of(id);
            let was = self.placements.get(&id).copied();
            let bounds = match &was {
                Some(was) => self.bounds_for(s, id, was, aspect, head),
                None => self.shaped_bounds(s, id),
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
                && self
                    .slot_of(id)
                    .is_some_and(|i| !self.grabs[i].group.is_empty())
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
                let bounds = self.bounds_for(s, id, &before, aspect, head);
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
                    self.grabs[i].sized_at = Some((hand, *now));
                    (self.grabs[i].carrying, self.grabs[i].carried_for) = (false, 0.0);
                    self.grabs[i].paused = false;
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

    /// Monitor `id`, resized in hand `slot` (not with both hands now), is carried on in
    /// it with no other size: from here it is moved as any monitor (it passes the others
    /// freely, and they make no room for it), as if let go and taken again where it
    /// stands. The others go back where they made room for it in the last frame that
    /// resized it (the frames before the carry was told from a drift moved it as a
    /// resize), and stay there; it keeps its size, also by the magnet. Their homes are
    /// kept (the resize waits, see `paused`): resized again in that hand, the resize goes
    /// on, and as it gets smaller they come back.
    fn carry_on(&mut self, s: &Settings, id: DisplayKey, slot: usize) {
        if let Some((_, back)) = self.grabs[slot].sized_at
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
        (self.grabs[slot].sized_at, self.grabs[slot].paused) = (None, true);
        (self.grabs[slot].carrying, self.grabs[slot].carried_for) = (false, 0.0);
        if let (Some(t), Some(at)) = (&mut self.grabs[slot].taken, self.placements.get(&id)) {
            t.0 = *at;
        }
    }
}
