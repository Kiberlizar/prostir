//! Where the monitors stand: laying them out by the presets and the magnet, the desk and
//! cinema arrangements, profiles, the monitor being added, and the choices of "For
//! development" that set the size of new monitors.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::clarity::Dev;
use crate::ids::{DisplayKey, PcId};
use crate::layout::{PixelSize, Placement};
use crate::pending::{Made, ProfileSwitch};
use crate::persist::File;
use crate::profiles::Profile;
use crate::settings::{Preset, Settings};
use crate::{clarity, layout, profiles};
#[cfg(feature = "preview")]
use glam::Vec2;
use glam::Vec3;
use log::info;
use prostir_proto::state::{Mode, ReqId};
use std::collections::BTreeMap;
use std::time::Instant;

#[cfg(feature = "preview")]
use super::BeforeDev;
use super::{Adding, Kind, PLACEHOLDER_FOR, World, window};

impl World {
    // ---- Laying out ----

    /// Layouts are worked out around the origin facing -Z; this moves them to where
    /// the user sat and looked when they last asked to bring everything in front.
    fn around_user(
        &self,
        mut placements: BTreeMap<DisplayKey, Placement>,
    ) -> BTreeMap<DisplayKey, Placement> {
        for p in placements.values_mut() {
            *p = layout::carried(p, (Vec3::ZERO, 0.0), self.center);
        }
        placements
    }

    /// Puts the PC's own displays shown back under the primary monitor as one group
    /// (see `layout::arrange`), leaving the rest alone: all of them, as they stand to
    /// each other on the PC's desktop (one more of them shown changes the group).
    fn place_physical(&mut self, s: &Settings) {
        let laid = self.physical_laid(s);
        self.placements.extend(laid);
        self.drop_waiting_places();
        // Laid out anew: what was allowed where it stood is not.
        self.pc_clear_due = true;
        self.pc_base.clear();
        self.pc_by_hand = false;
    }

    /// Those of the PC's own displays shown whose streams do not show yet have no place:
    /// they take theirs in the group as it stands once they do.
    fn drop_waiting_places(&mut self) {
        let waiting: Vec<DisplayKey> = self.physical_waiting().collect();
        for id in waiting {
            self.placements.remove(&id);
        }
    }

    /// The PC's own displays shown, laid out as one group under the primary monitor
    /// (see `layout::arrange`): those whose streams do not show yet too, so the group is
    /// the same whichever came first.
    fn physical_laid(&self, s: &Settings) -> Vec<(DisplayKey, Placement)> {
        let physical = self.physical_shown();
        let laid = self.around_user(layout::arrange_sized(
            s.preset,
            &self.lineup,
            self.primary(),
            &physical,
            self.curve_factor(s),
            self.sized,
        ));
        physical
            .iter()
            .filter_map(|(id, ..)| Some((*id, *laid.get(id)?)))
            .collect()
    }

    /// Where each of the PC's own displays shown stands in the group, with its height:
    /// where it is placed, else where the group puts it next to one placed already,
    /// wherever the person moved that one, at its scale (see `layout::kept_to`: the
    /// group is laid out with every display shown, so one whose stream comes later is
    /// as large as it is in the group); where none is placed, as the preset lays the
    /// group out (see [`Self::physical_laid`]). The one the others stand by first.
    fn group_places(&self, s: &Settings) -> Vec<(DisplayKey, Placement, f32)> {
        let laid = self.physical_laid(s);
        // One that shows first: one without a stream may stand where it stood long ago.
        let anchor = laid
            .iter()
            .filter(|(id, _)| self.streams.contains_key(id))
            .chain(laid.iter())
            .find_map(|(id, at)| Some((*id, *at, *self.placements.get(id)?)));
        let mut out: Vec<(DisplayKey, Placement, f32)> = laid
            .iter()
            .map(|&(id, at)| {
                let p = match (self.placements.get(&id), anchor) {
                    (Some(p), _) => *p,
                    (None, Some((_, from, to))) => layout::kept_to(at, from, to),
                    (None, None) => at,
                };
                let (w, h) = self
                    .streams
                    .get(&id)
                    .copied()
                    .or_else(|| self.listed.get(&id).map(|l| l.size))
                    .unwrap_or((16, 9));
                (id, p, p.width * h as f32 / w.max(1) as f32)
            })
            .collect();
        if let Some(i) = anchor.and_then(|a| out.iter().position(|o| o.0 == a.0)) {
            out.swap(0, i);
        }
        out
    }

    /// The PC's own displays that show and have no place yet get one in the group (see
    /// [`Self::group_places`]); those placed stay where they are. Then the group is put
    /// clear of the monitors (see [`Self::clear_pc_group`]).
    fn place_new_physical(&mut self, s: &Settings) {
        let mut new = Vec::new();
        for (id, p, _) in self.group_places(s) {
            if !self.placements.contains_key(&id) && self.streams.contains_key(&id) {
                self.placements.insert(id, p);
                new.push(id);
            }
        }
        if self.pc_by_hand {
            // Where a hand put the group, the one shown now stays with it.
            let depths = self.pc_depths_now(s);
            self.pc_base
                .extend(depths.into_iter().filter(|d| new.contains(&d.0)));
        }
        self.pc_clear_due = true;
    }

    /// The PC's own displays turned down round the eye (or up), as one piece, out of
    /// the way of the monitors as the eye sees them, or made smaller where they must
    /// (see `layout::clear_group`, plans/pc-display-placement.md): once something may
    /// have covered them, when nothing is in a hand. Where there is no room, the least
    /// bad place, and how deep the group is seen into the monitors there is allowed
    /// from then on (said in the log).
    pub(super) fn clear_pc_group(&mut self, s: &Settings) {
        let group = self.group_places(s);
        if !group.iter().any(|g| self.placements.contains_key(&g.0)) {
            return;
        }
        let others = self.pc_obstacles();
        let clear = layout::Clear {
            group: &group,
            others: &others,
            base: &self.pc_base,
            frame: layout::frame(self.center, self.tilt),
            floor: self.floor,
            bounds: self.bounds,
            limits: self.pc_limits,
            curve: self.curve_radius(s),
        };
        let mut work = 0;
        let cleared = layout::clear_group(&clear, &mut work);
        let turn = match cleared {
            layout::Cleared::Stays => return,
            layout::Cleared::Moved(t) => {
                self.pc_by_hand = false;
                Some(t)
            }
            layout::Cleared::Least(t, depths) => {
                log::warn!(
                    "no room for the PC's displays clear of the monitors ({work} looks): \
                     {} pairs seen into each other",
                    depths.len()
                );
                self.pc_base = depths;
                t
            }
        };
        if let Some(t) = turn {
            for (id, ..) in &group {
                if let Some(p) = self.placements.get_mut(id) {
                    *p = layout::turned(p, &t);
                }
            }
            self.save_layout();
        }
    }

    /// What the PC's own displays are put clear of: every monitor placed whose height
    /// is known, those of the main PC that will stream soon too (placed, not failed:
    /// after a switch). Not window panels, the menu nor the keyboard.
    fn pc_obstacles(&self) -> Vec<(DisplayKey, Placement, f32)> {
        let mut out: Vec<(DisplayKey, Placement, f32)> = self
            .lineup
            .iter()
            .filter_map(|m| {
                let p = *self.placements.get(&m.0)?;
                Some((m.0, p, p.width * m.2 as f32 / m.1.max(1) as f32))
            })
            .collect();
        let main = self.pc();
        for (id, l) in &self.listed {
            if Some(id.pc) == main
                && l.kind == Kind::Monitor
                && !l.failed
                && !self.streams.contains_key(id)
                && let Some(p) = self.placements.get(id)
            {
                out.push((*id, *p, p.width * l.size.1 as f32 / l.size.0.max(1) as f32));
            }
        }
        out.sort_unstable_by_key(|o| o.0);
        out
    }

    /// The pairs of the PC's own displays and monitors seen into each other as they
    /// stand: a group a hand put so may stay so (no deeper), until it is moved again or
    /// the arrangement is made anew.
    pub(super) fn pc_depths_now(&self, s: &Settings) -> Vec<layout::Allowed<DisplayKey>> {
        let group = self.group_places(s);
        let others = self.pc_obstacles();
        layout::seen_depths(&layout::Clear {
            group: &group,
            others: &others,
            base: &[],
            frame: layout::frame(self.center, self.tilt),
            floor: self.floor,
            bounds: self.bounds,
            limits: self.pc_limits,
            curve: self.curve_radius(s),
        })
    }

    /// The main PC's own displays that show and have a place: the group they stand in,
    /// moved as one piece (see `layout::make_room`).
    pub(super) fn placed_group(&self) -> Vec<DisplayKey> {
        self.physical()
            .iter()
            .map(|p| p.0)
            .filter(|id| self.streams.contains_key(id) && self.placements.contains_key(id))
            .collect()
    }

    /// Where each of `monitors` that has a place stands, and how high it is.
    pub(super) fn placed_heights(
        &self,
        monitors: &[(DisplayKey, u32, u32)],
    ) -> Vec<(Placement, f32)> {
        monitors
            .iter()
            .filter_map(|m| {
                let p = *self.placements.get(&m.0)?;
                Some((p, self.height_at(m.0, &p)?))
            })
            .collect()
    }

    /// Lays the monitors of this session's PC (and its own display shown) out by the
    /// chosen preset, or in cinema its one screen. Only the places it lays out change:
    /// window panels, another PC's displays and a display of this PC that shows
    /// nothing now (a closed laptop's panel) stay where they are. With nothing to lay
    /// out (no PC yet, or no monitor of it streams) nothing changes and nothing is
    /// saved, so the arrangement waiting for its PC is not lost. What the hands held
    /// is let go.
    pub fn arrange_all(&mut self, s: &Settings, now: Instant) {
        if self.cinema {
            // The view takes the place of the monitors here, which it does not show (the
            // desk keeps theirs).
            let view = self.around_user(layout::cinema(&self.lineup, self.desk.cinema()));
            let (listed, pc) = (&self.listed, self.pc());
            self.placements
                .retain(|k, _| window(listed, *k) || pc.is_some_and(|pc| pc != k.pc));
            self.placements.extend(view);
            self.drop_holds();
            return;
        }
        if self.lineup.is_empty() {
            return;
        }
        let physical = self.physical_shown();
        let (primary, curve) = (self.primary(), self.curve_factor(s));
        self.sized = clarity::preset_sizes(self.ppd, self.dev.size, |sized| {
            layout::largest_scale(s.preset, &self.lineup, primary, &physical, curve, sized)
        });
        self.radius = layout::preset_radius_sized(s.preset, &self.lineup, primary, self.sized);
        self.tilt = layout::tilt(s.preset);
        let laid = self.around_user(layout::arrange_sized(
            s.preset,
            &self.lineup,
            primary,
            &physical,
            curve,
            self.sized,
        ));
        self.placements.extend(laid);
        self.drop_waiting_places();
        self.pc_clear_due = true;
        self.pc_base.clear();
        self.pc_by_hand = false;
        self.drop_holds();
        self.save_layout();
        self.send_layout(now);
    }

    /// Another preset was chosen (`s` says which): the arrangement's tilt is its, and
    /// everything is laid out by it.
    pub fn preset_chosen(&mut self, s: &Settings, now: Instant) {
        self.rearranged = true;
        self.tilt = layout::tilt(s.preset);
        self.arrange_all(s, now);
    }

    /// Another curve was chosen: flat, the PC's own displays hang tilted, curved they
    /// continue the cylinder.
    pub fn curve_chosen(&mut self, s: &Settings) {
        if !self.cinema {
            self.place_physical(s);
        }
    }

    /// Monitors without a place get one: all by the preset when none has any (the
    /// first start), else each next to the others (see `layout::place_new`), which
    /// stay where they are. The laptop screen goes under the primary monitor. `gaze`:
    /// where the head looks.
    pub(super) fn place_missing(&mut self, s: &Settings, gaze: Vec3, now: Instant) {
        if self.cinema || self.switching() {
            return;
        }
        if self.lineup.is_empty() {
            return;
        }
        if !self
            .lineup
            .iter()
            .any(|m| self.placements.contains_key(&m.0))
        {
            self.arrange_all(s, now);
            return;
        }
        let mut placed = false;
        for i in 0..self.lineup.len() {
            let Some(&m) = self.lineup.get(i) else {
                break;
            };
            if self.placements.contains_key(&m.0) {
                continue;
            }
            // Where its placeholder stood, for the monitor being added, while nothing
            // took that place meanwhile.
            let (at, push) = match &self.adding {
                Some(a)
                    if a.id == Some(m.0)
                        && !a.into_row
                        && !layout::covers_any(
                            &self.placements,
                            &self.sizes,
                            m.0,
                            (m.1, m.2),
                            &a.place,
                            ((self.center, self.tilt), self.curve_radius(s)),
                        ) =>
                {
                    (a.place, false)
                }
                _ => self.place_for_new(s, (m.1, m.2), gaze),
            };
            info!("monitor {} placed next to the others", m.0);
            self.placements.insert(m.0, at);
            if push {
                // Into the main row: its neighbours there make room along it. What
                // that lifts out of its way out of view (a row over them, out from
                // behind it), the whole further away brings back.
                self.make_room_for(s, m.0);
                self.further_into_view(s, &[]);
            }
            placed = true;
            // A placeholder still waiting (another monitor asked for meanwhile) moves
            // to where its monitor goes now, out of the way of this one.
            if let Some(a) = self.adding.filter(|a| a.id != Some(m.0)) {
                let (place, into_row) = self.waiting_place(s, a.size, a.gaze);
                if let Some(a) = &mut self.adding {
                    a.place = place;
                    a.into_row = into_row;
                }
            }
        }
        if self
            .physical()
            .iter()
            .any(|(id, _)| self.streams.contains_key(id) && !self.placements.contains_key(id))
        {
            self.place_new_physical(s);
            placed = true;
        }
        if placed {
            self.pc_clear_due = true;
            self.save_layout();
        }
    }

    /// Where a new monitor of `size` pixels goes next to the others (it has no place
    /// yet), near where the head looks (`gaze`), in view; `true` when that is in the
    /// main row and its neighbours there are to make room (see `layout::place_in_view`):
    /// any monitor, as over a row it may be out of view.
    pub(super) fn place_for_new(
        &self,
        s: &Settings,
        size: (u32, u32),
        gaze: Vec3,
    ) -> (Placement, bool) {
        self.place_in_view(s, size, gaze, true)
    }

    /// Where the placeholder of a new monitor of `size` pixels waits for its picture:
    /// where the monitor goes (see [`Self::place_for_new`]); but where that is in the
    /// main row, whose monitors make room only once it comes, where it covers nothing
    /// (see `layout::place_waiting`), and then `true`.
    fn waiting_place(&self, s: &Settings, size: (u32, u32), gaze: Vec3) -> (Placement, bool) {
        let (place, into_row) = self.place_for_new(s, size, gaze);
        if !into_row {
            return (place, false);
        }
        let waits = layout::place_waiting(
            &self.placements,
            &self.sizes,
            size,
            self.center,
            self.tilt,
            gaze,
            self.sent_rows(),
            self.circle(s),
            place,
        );
        (waits, true)
    }

    /// [`Self::place_for_new`]; `any`: any monitor may go into the main row, not only
    /// one too wide for its circle.
    pub(super) fn place_in_view(
        &self,
        s: &Settings,
        size: (u32, u32),
        gaze: Vec3,
        any: bool,
    ) -> (Placement, bool) {
        layout::place_in_view(
            &self.placements,
            &self.sizes,
            size,
            self.center,
            self.tilt,
            gaze,
            self.sent_rows(),
            self.circle(s),
            any,
        )
    }

    /// The circle new monitors go on, how large they are made, and the cylinder they
    /// are drawn on.
    fn circle(&self, s: &Settings) -> layout::Circle {
        layout::Circle {
            radius: self.radius,
            sizes: self.sized,
            curve: self.curve_radius(s),
        }
    }

    /// The monitors beside `id` in its row that it covers are pushed aside along the
    /// row, the PC's own displays as one piece, and those over or under the row that
    /// then go through one of them or are seen behind one are lifted clear (see
    /// `layout::make_room`).
    pub(super) fn make_room_for(&mut self, s: &Settings, id: DisplayKey) {
        self.pc_clear_due = true;
        let group = self.placed_group();
        let curve = self.curve_radius(s);
        layout::make_room(
            &mut self.placements,
            &self.sizes,
            (self.center, self.tilt),
            s.preset == Preset::Wall,
            &group,
            id,
            curve,
        );
    }

    /// A new window panel: in front of the user, a little closer than the monitors and
    /// below eye level, beside panels already there. Flat, at the monitors' sharpness.
    pub(super) fn place_window_panel(&mut self, id: DisplayKey, (head, forward): (Vec3, Vec3)) {
        let Some(&(width_px, _)) = self.streams.get(&id) else {
            return;
        };
        const DISTANCE: f32 = 0.8;
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let right = Vec3::new(-flat.z, 0.0, flat.x);
        let others = self
            .placements
            .keys()
            .filter(|k| self.is_window(**k) && **k != id)
            .count();
        let per_pixel = self.sized.others.metres_per_pixel(width_px, self.radius);
        let width = (width_px as f32 * per_pixel * DISTANCE / self.radius).clamp(0.2, 1.2);
        let position = head + flat * DISTANCE - Vec3::Y * 0.12 + right * (0.15 * others as f32);
        self.placements.insert(
            id,
            Placement {
                position,
                rotation: layout::facing(position, Vec3::new(head.x, position.y, head.z)),
                width,
            },
        );
    }

    // ---- The desk and cinema ----

    /// Keeps the arrangement as the desk layout, and `layout.txt` is saved after this
    /// pass. In cinema mode `placements` is the cinema view, which is not kept: the
    /// desk layout stays as the user left it. Window panels are placed afresh when
    /// they appear, so they are not kept.
    pub fn save_layout(&mut self) {
        // The others may stand out of the way of a monitor being resized only for now:
        // kept once it is let go.
        if self.in_resize() {
            self.unsaved = true;
            return;
        }
        self.unsaved = false;
        let listed = &self.listed;
        let kept = self.desk.keep(
            self.placements
                .iter()
                .filter(|(id, _)| !window(listed, **id))
                .map(|(id, p)| (*id, *p)),
            &self.placed_for,
            (self.center, self.radius, self.tilt),
            self.cinema,
        );
        if kept {
            self.saves.mark(File::Desk);
        }
    }

    /// Takes `saved` as the desk arrangement. Window panels stay where they are; a
    /// monitor whose stream changed size since keeps the size of its pixels; layouts
    /// keep facing the way this one was laid out (from a file that does not say, the
    /// way its monitors face).
    pub(super) fn adopt_desk(&mut self, saved: layout::Arrangement) {
        let listed = &self.listed;
        self.placements.retain(|id, _| window(listed, *id));
        self.placements.extend(saved.placements);
        self.placed_for = saved.sizes;
        self.radius = saved.radius.unwrap_or(layout::RADIUS);
        // A desk never kept (none saved yet) keeps the tilt of the preset.
        if saved.center.is_some() {
            self.tilt = saved.tilt;
        }
        for (&id, &size) in &self.streams {
            if !window(&self.listed, id) {
                if let (Some(p), Some(&was)) =
                    (self.placements.get_mut(&id), self.placed_for.get(&id))
                {
                    *p = layout::refit(*p, was, size);
                }
                self.placed_for.insert(id, size);
            }
        }
        self.center = saved.center.unwrap_or_else(|| {
            let desk: BTreeMap<DisplayKey, Placement> = self
                .placements
                .iter()
                .filter(|(id, _)| !self.is_window(**id))
                .map(|(id, p)| (*id, *p))
                .collect();
            (
                Vec3::ZERO,
                layout::facing_yaw(&desk, Vec3::ZERO).unwrap_or(0.0),
            )
        });
        self.sized = self.sized_from_places();
    }

    /// How large new monitors are made beside an arrangement that came from elsewhere
    /// (the file, a profile): the standard size where every monitor standing has it
    /// (or the headset's pixels are not known, or the standard size is chosen); else
    /// seen at the scale the middle one of them (by scale) is shown at, for all. With
    /// nothing standing, as at the start (1:1).
    fn sized_from_places(&self) -> layout::Sizes {
        let Some(ppd) = self
            .ppd
            .filter(|_| self.dev.size != clarity::MonitorSize::Standard)
        else {
            return layout::Sizes::default();
        };
        let eye = self.center.0;
        let standing: Vec<(f32, f32)> = self
            .placements
            .iter()
            .filter(|(id, _)| !self.is_window(**id))
            .filter_map(|(id, p)| {
                let (w, _) = self
                    .streams
                    .get(id)
                    .or_else(|| self.placed_for.get(id))
                    .copied()?;
                let per_pixel = p.width / w.max(1) as f32;
                Some((per_pixel, clarity::shown(p, w, eye, None, ppd)))
            })
            .collect();
        if standing.is_empty() {
            return clarity::start_sizes(self.ppd, self.dev.size);
        }
        let standard = layout::METRES_PER_PIXEL;
        if standing
            .iter()
            .all(|(m, _)| (m / standard - 1.0).abs() < 0.005)
        {
            return layout::Sizes::default();
        }
        let mut scales: Vec<f32> = standing.iter().map(|(_, s)| *s).collect();
        scales.sort_by(f32::total_cmp);
        layout::Sizes::all(layout::Size::Seen {
            ppd,
            scale: scales[scales.len() / 2],
        })
    }

    /// The desk placement of monitor `id` follows its stream, now `size` pixels: the
    /// same size of a pixel as before (see `layout::refit`). Whether its size changed.
    pub(super) fn fit_to_stream(&mut self, id: DisplayKey, size: PixelSize) -> bool {
        let mut changed = false;
        if let (Some(p), Some(&was)) = (self.placements.get_mut(&id), self.placed_for.get(&id)) {
            let now = layout::refit(*p, was, size);
            changed = now != *p;
            *p = now;
        }
        self.placed_for.insert(id, size);
        self.pc_clear_due |= changed;
        changed
    }

    /// Turns cinema mode on or off (`s`: the settings, for the preset it lays out
    /// with). The one place that switches it: the
    /// desk layout is kept before the cinema view replaces it (follow mode may have
    /// moved it), and comes back after from memory (not from its file, which may not
    /// be written yet), window panels staying where they are.
    pub fn set_cinema(&mut self, s: &Settings, on: bool, gaze: Vec3, now: Instant) {
        if on == self.cinema {
            return;
        }
        if on {
            // What the hands held is let go: kept as it stands.
            self.drop_holds();
            self.save_layout();
            self.cinema = true;
            self.arrange_all(s, now);
            return;
        }
        self.cinema = false;
        let saved = self.desk.arrangement().clone();
        self.adopt_desk(saved);
        // Shown first in cinema, or covered meanwhile: cleared now.
        self.pc_clear_due = true;
        self.place_missing(s, gaze, now);
    }

    /// Cinema shows its one screen, the desk arrangement waiting under it.
    pub fn cinema(&self) -> bool {
        self.cinema
    }

    /// Cinema shows `screen` from now on (and now, in cinema).
    pub fn pick_cinema(&mut self, screen: DisplayKey, s: &Settings, now: Instant) {
        if self.desk.pick_cinema(Some(screen)) {
            self.saves.mark(File::Desk);
        }
        if self.cinema {
            self.arrange_all(s, now);
        }
    }

    /// Cinema mode with no view yet (started in cinema, or switched to a PC in it):
    /// built once every monitor the PC has is here, so the chosen screen is among
    /// them. A view that exists, moved by hand perhaps, is left alone.
    pub(super) fn build_cinema_view_if_due(&mut self, s: &Settings, now: Instant) {
        let order = self.main().map_or(&[][..], |v| &v.order);
        let due = self.cinema
            && !order.is_empty()
            && order.iter().all(|id| self.streams.contains_key(id))
            && !order.iter().any(|id| self.placements.contains_key(id));
        if due {
            self.arrange_all(s, now);
        }
    }

    /// PC `pc` was forgotten: the places of its displays go (from the arrangement, and
    /// from the desk arrangement kept aside in cinema), so does the cinema's pick of
    /// one. Paired again later, its displays are laid out afresh.
    pub fn forget_pc(&mut self, pc: PcId) {
        let of_pc = |k: &DisplayKey| k.pc == pc;
        self.placements.retain(|k, _| !of_pc(k));
        self.placed_for.retain(|k, _| !of_pc(k));
        self.pcs.remove(&pc);
        if self.last == Some(pc) {
            self.last = None;
        }
        let gone: Vec<DisplayKey> = self
            .desk
            .arrangement()
            .placements
            .keys()
            .copied()
            .chain(self.desk.cinema())
            .chain(self.desk.rows(pc).iter().flatten().copied())
            .filter(of_pc)
            .collect();
        if self.desk.forget(&gone) {
            self.saves.mark(File::Desk);
        }
    }

    // ---- Profiles ----

    /// The setup as it is now (see `Profile::of`): the monitors left to right with
    /// their scales (`scale` of each, as the PC says), the primary, the PC's own
    /// displays `shown`, and where they stand (in cinema, the desk arrangement as kept
    /// before it).
    pub fn profile(&self, shown: Vec<DisplayKey>, scale: impl Fn(DisplayKey) -> u16) -> Profile {
        let live = layout::Arrangement {
            placements: self.placements.clone(),
            sizes: BTreeMap::new(),
            center: Some(self.center),
            radius: Some(self.radius),
            tilt: self.tilt,
        };
        let monitors: Vec<(DisplayKey, Mode)> = self
            .lineup
            .iter()
            .map(|&(k, w, h)| {
                (
                    k,
                    Mode {
                        w,
                        h,
                        scale: scale(k),
                    },
                )
            })
            .collect();
        let desk = self.cinema.then(|| self.desk.arrangement());
        // The PC's own displays stand in the same arrangement as the monitors.
        let kept = desk.unwrap_or(&live);
        let shown = shown
            .into_iter()
            .map(|k| (k, kept.placements.get(&k).copied()))
            .collect();
        Profile::of(
            &monitors,
            self.primary(),
            shown,
            &live,
            desk,
            self.sent_rows(),
        )
    }

    /// A profile is being switched to (`None`: none any more): the monitors are not
    /// laid out one by one, nor the desktop's arrangement sent, until it stands.
    /// `switch`: the PC asked, and how it stands.
    pub fn switch_to(&mut self, switch: Option<(PcId, ProfileSwitch)>) {
        let (pc, switch) = switch.unzip();
        self.switch = switch;
        self.switch_pc = pc;
    }

    /// The PC's own displays a profile put in their places (`shown`, as saved around its
    /// `frame`) that PC `pc` lists as its own now, around the center `at`. A display it
    /// does not have (unplugged for good, forgotten by the PC) is skipped: the profile
    /// keeps its place, the arrangement has none for it.
    fn displays_standing(
        &self,
        pc: Option<PcId>,
        shown: &[(DisplayKey, Placement)],
        frame: Option<profiles::ProfileFrame>,
        at: (Vec3, f32),
    ) -> Vec<(DisplayKey, Placement)> {
        shown
            .iter()
            .filter(|(k, _)| {
                Some(k.pc) == pc && self.listed.get(k).is_some_and(|l| l.kind == Kind::Physical)
            })
            .map(|&(k, p)| (k, profiles::stand(p, frame, at)))
            .collect()
    }

    /// A profile is being switched to.
    pub fn switching(&self) -> bool {
        self.switch.is_some()
    }

    /// The profile being switched to is the one of request `req` to PC `pc` (two
    /// PCs number their requests each on their own).
    pub fn switching_with(&self, pc: PcId, req: ReqId) -> bool {
        self.switch_pc == Some(pc) && self.switch.as_ref().is_some_and(|s| s.req == req)
    }

    /// The PC made a profile's monitors (`ids`, in the order of its monitors): they
    /// take the profile's places, and with them the PC's own displays the profile
    /// shows, at the places it kept for them (a display it did not keep one for stays
    /// where it is, and a display it has no place for any more is skipped). A profile
    /// without places gets the layout of the preset once all monitors stream. In
    /// cinema the profile's places become the desk arrangement under the cinema view,
    /// shown once cinema ends.
    pub fn profile_made(&mut self, ids: Vec<DisplayKey>, s: &Settings, gaze: Vec3, now: Instant) {
        let pc = self.switch_pc;
        let Some(switch) = &mut self.switch else {
            return;
        };
        let (frame, rows) = (switch.frame, switch.rows.clone());
        let shown = std::mem::take(&mut switch.shown_places);
        let radius = frame.map_or(layout::RADIUS, |f| f.radius);
        match switch.made(ids, now) {
            Made::Places(made) if self.cinema => {
                self.switch = None;
                let mut desk = self.desk.arrangement().clone();
                let at = desk.center.unwrap_or(self.center);
                let (placed, rows) = profiles::standing(&made, frame, &rows, at);
                for (id, p) in placed {
                    desk.placements.insert(id, p);
                    desk.sizes.remove(&id);
                }
                for (id, p) in self.displays_standing(pc, &shown, frame, at) {
                    desk.placements.insert(id, p);
                }
                let tilt = frame.map_or(desk.tilt, |f| f.tilt);
                self.desk
                    .keep(desk.placements, &desk.sizes, (at, radius, tilt), false);
                self.saves.mark(File::Desk);
                self.rows_from(rows);
            }
            Made::Places(made) => {
                // Seen from the user's eye now as they were from the eye they were
                // saved around. Worked out here, once the monitors are made: following
                // the head meanwhile moves the center.
                let (placed, rows) = profiles::standing(&made, frame, &rows, self.center);
                for (id, p) in placed {
                    self.placements.insert(id, p);
                    self.placed_for.remove(&id);
                }
                // The PC's own displays too, by the same center: one snapshot with the
                // monitors. One shown only now (its stream not started) takes its place
                // in the group once it does, where one of the group streams; where none
                // does, each keeps the profile's place until its stream starts.
                let standing = self.displays_standing(pc, &shown, frame, self.center);
                let streams = |id: &DisplayKey| self.streams.contains_key(id);
                let any_streams = standing.iter().any(|(id, _)| streams(id));
                let waiting: Vec<DisplayKey> = self.physical_waiting().collect();
                for (id, p) in standing {
                    if !any_streams || self.streams.contains_key(&id) {
                        self.placements.insert(id, p);
                    }
                }
                if any_streams {
                    for id in waiting {
                        self.placements.remove(&id);
                    }
                }
                self.pc_clear_due = true;
                self.pc_base.clear();
                self.pc_by_hand = false;
                self.radius = radius;
                // The profile's arrangement is seen as it was, whatever the preset.
                if let Some(f) = frame {
                    self.tilt = f.tilt;
                }
                self.sized = self.sized_from_places();
                self.switch = None;
                self.rows_from(rows);
                self.save_layout();
                self.place_missing(s, gaze, now);
            }
            Made::Wait => self.profile_streams(s, now),
        }
    }

    /// The request of the profile being switched to went without an answer: it is not
    /// switched to.
    pub fn switch_given_up(&mut self, pc: PcId, req: ReqId) {
        if self.switching_with(pc, req) {
            self.switch = None;
        }
    }

    /// A profile whose monitors the PC made, laid out by its preset once they stand
    /// (see `profile_streams`), also when no stream comes.
    pub fn switch_due(&mut self, s: &Settings, now: Instant) {
        if self.switch.as_ref().is_some_and(|s| s.ids.is_some()) {
            self.profile_streams(s, now);
        }
    }

    /// A profile laid out by its preset, once every monitor it made streams (or could
    /// not start: it keeps its place in the list), or once it waited long enough
    /// (`pending::PROFILE_STANDS_WITHIN`), with what streams then.
    pub(super) fn profile_streams(&mut self, s: &Settings, now: Instant) {
        let settled = |k: DisplayKey| {
            self.streams.contains_key(&k)
                || (self.has_list(k.pc) && self.listed.get(&k).is_none_or(|l| l.failed))
        };
        let stands = self
            .switch
            .as_ref()
            .is_some_and(|sw| sw.stands(now, settled));
        if stands {
            self.switch = None;
            self.rows_from(Vec::new());
            self.arrange_all(s, now);
        }
    }

    // ---- A monitor being added ----

    /// Monitor `size` was asked for with request `req` (none: not asked): shown at once
    /// as a placeholder where it will appear, near where the head looks (`gaze`), and
    /// the monitor takes that place once its picture comes (not in cinema, where new
    /// monitors are not placed). One that goes into the main row, whose monitors make
    /// room for it only then, waits where it covers none of them.
    pub fn adding_started(
        &mut self,
        s: &Settings,
        req: Option<ReqId>,
        size: (u32, u32),
        gaze: Vec3,
        now: Instant,
    ) {
        self.adding = req.filter(|_| !self.cinema).and_then(|req| {
            let (place, into_row) = self.waiting_place(s, size, gaze);
            Some(Adding {
                req,
                pc: self.pc()?,
                place,
                size,
                id: None,
                into_row,
                since: now,
                gaze,
            })
        });
    }

    /// PC `pc` made the monitor of its request `req`: display `id`.
    pub fn adding_made(&mut self, pc: PcId, req: ReqId, id: Option<DisplayKey>) {
        if let Some(a) = &mut self.adding
            && a.pc == pc
            && a.req == req
        {
            a.id = id;
        }
    }

    /// The placeholder of a monitor being added goes once its picture is there, it
    /// failed, the connection ended, its request is not waited for (`waits`), or it
    /// waited too long.
    pub fn adding_due(&mut self, now: Instant, waits: bool) {
        let Some(a) = &self.adding else {
            return;
        };
        let failed = a
            .id
            .is_some_and(|k| self.has_list(k.pc) && self.listed.get(&k).is_none_or(|l| l.failed));
        let shown = a.id.is_some_and(|id| self.streams.contains_key(&id));
        let asked = waits || a.id.is_some();
        if shown
            || failed
            || !asked
            || !self.pcs.get(&a.pc).is_some_and(|v| v.connected)
            || now.saturating_duration_since(a.since) >= PLACEHOLDER_FOR
        {
            self.adding = None;
        }
    }

    // ---- For development ----

    /// Whether a display other than `except`, as drawn, stands where a rectangle of
    /// `size` would, centred at `at` in the plane of `p` (x right, y up from its middle),
    /// seen square to that plane. Nothing is allocated.
    #[cfg(feature = "preview")]
    pub fn stands_at(&self, p: &Placement, at: Vec2, size: Vec2, except: DisplayKey) -> bool {
        let turn = p.rotation.inverse();
        let (lo, hi) = (at - size / 2.0, at + size / 2.0);
        self.streams
            .iter()
            .filter(|(id, _)| **id != except)
            .any(|(id, &(w, h))| {
                let Some(q) = self.shown.get(id) else {
                    return false;
                };
                let corners = q.corners(q.width * h as f32 / w.max(1) as f32);
                let (mut qlo, mut qhi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
                for c in corners {
                    let l = (turn * (c - p.position)).truncate();
                    qlo = qlo.min(l);
                    qhi = qhi.max(l);
                }
                qlo.x < hi.x && lo.x < qhi.x && qlo.y < hi.y && lo.y < qhi.y
            })
    }

    /// The choices of "For development".
    pub fn dev(&self) -> &Dev {
        &self.dev
    }

    /// The headset's pixels per degree, where its model is known.
    pub fn pixels_per_degree(&self) -> Option<f32> {
        self.ppd
    }

    /// The choices of "For development" are `dev` from now on. Another size of the
    /// monitors lays them out again by the preset at once (as choosing a preset does);
    /// the arrangement before the first such change is kept for "Reset" (see
    /// [`Self::reset_size`]). The filters take effect with the next frame.
    #[cfg(feature = "preview")]
    pub fn set_dev(&mut self, s: &Settings, dev: Dev, now: Instant) {
        let resized = dev.size != self.dev.size;
        self.dev = dev;
        if !resized {
            return;
        }
        if self.cinema || self.lineup.is_empty() {
            self.sized = clarity::start_sizes(self.ppd, dev.size);
            return;
        }
        if self.before_dev.is_none() {
            self.before_dev = Some(BeforeDev {
                placements: self.placements.clone(),
                sizes: self.placed_for.clone(),
                radius: self.radius,
                tilt: self.tilt,
                sized: self.sized,
            });
        }
        self.rearranged = true;
        self.arrange_all(s, now);
    }

    /// Whether "Reset" of the monitors' size has something to put back.
    #[cfg(feature = "preview")]
    pub fn can_reset_size(&self) -> bool {
        self.before_dev.is_some() || self.dev.size != clarity::MonitorSize::default()
    }

    /// "Reset": the size of new monitors as by default, and the monitors back where
    /// they stood before the first size of "For development" laid them out again: those
    /// still here (one with another resolution since, at the size of its pixels then,
    /// its neighbours making room). A display added in between stays where it was put,
    /// unless one put back would go into it or be seen over it: then it is placed again
    /// as a new one. Nothing else moves. `gaze`: where the head looks.
    #[cfg(feature = "preview")]
    pub fn reset_size(&mut self, s: &Settings, gaze: Vec3, now: Instant) {
        self.dev.size = clarity::MonitorSize::default();
        // Cinema shows its own view: the desk arrangement is not the one to put back.
        let Some(before) = self.before_dev.take().filter(|_| !self.cinema) else {
            self.sized = clarity::start_sizes(self.ppd, self.dev.size);
            return;
        };
        let mut larger = Vec::new();
        for (&id, &p) in &before.placements {
            let Some(at) = self.placements.get_mut(&id) else {
                continue;
            };
            *at = p;
            if let (Some(&was), Some(&now)) = (before.sizes.get(&id), self.placed_for.get(&id)) {
                *at = layout::refit(p, was, now);
                if was != now {
                    larger.push(id);
                }
            }
        }
        self.radius = before.radius;
        self.tilt = before.tilt;
        self.sized = before.sized;
        self.drop_holds();
        // Those back first, then those added since, out of their way. In order, so the
        // same every time.
        let (back, added): (Vec<_>, Vec<_>) = self
            .sizes
            .iter()
            .filter(|m| self.placements.contains_key(&m.0))
            .copied()
            .partition(|m| before.placements.contains_key(&m.0));
        larger.sort_unstable();
        let group = self.placed_group();
        let at = (self.center, self.tilt);
        let (wall, curve) = (s.preset == Preset::Wall, self.curve_radius(s));
        for id in larger {
            layout::make_room(&mut self.placements, &back, at, wall, &group, id, curve);
        }
        let in_the_way: Vec<DisplayKey> = added
            .iter()
            .filter(|&&(id, w, h)| {
                self.placements.get(&id).is_some_and(|p| {
                    layout::covers_any(&self.placements, &back, id, (w, h), p, (at, curve))
                })
            })
            .map(|m| m.0)
            .collect();
        for id in &in_the_way {
            self.placements.remove(id);
        }
        if !in_the_way.is_empty() {
            self.place_missing(s, gaze, now);
        }
        self.pc_clear_due = true;
        self.rearranged = true;
        self.save_layout();
        self.send_layout(now);
    }
}
