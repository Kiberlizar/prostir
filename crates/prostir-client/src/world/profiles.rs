//! Profiles: reading the setup as a profile to save, and standing a profile's monitors in
//! their places once the PC has made them. The PC makes them after the switch is asked
//! for, so the room keeps the places until the monitors exist.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::ids::{DisplayKey, PcId};
use crate::layout::Placement;
use crate::pending::{Made, ProfileSwitch};
use crate::persist::File;
use crate::profiles::Profile;
use crate::settings::Settings;
use crate::{layout, profiles};
use glam::Vec3;
use prostir_proto::state::{Mode, ReqId};
use std::collections::BTreeMap;
use std::time::Instant;

use super::{Kind, World, listed};

impl World {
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
                Some(k.pc) == pc
                    && listed(&self.screens, *k).is_some_and(|l| l.kind == Kind::Physical)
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
                let streams = |id: &DisplayKey| self.streams(*id);
                let any_streams = standing.iter().any(|(id, _)| streams(id));
                let waiting: Vec<DisplayKey> = self.physical_waiting().collect();
                for (id, p) in standing {
                    if !any_streams || self.streams(id) {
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
            self.streams(k)
                || (self.has_list(k.pc) && listed(&self.screens, k).is_none_or(|l| l.failed))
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
}
