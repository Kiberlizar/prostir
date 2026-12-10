//! The arrangement the fake headset shows the PC's editor, and how it answers the
//! commands that change it.

use std::collections::BTreeMap;

use prostir_proto::request::{Command, Outcome};
use prostir_proto::state::{DisplayId, ErrorCode, ReqId, Scene, Spot, scene};

/// The arrangement a fake headset keeps for the PC's editor, and how it answers the
/// commands that change it: the rules a real headset has (its limits, `BUSY`, `STALE`)
/// in their plainest form, so a test sees what the PC does with each answer. It puts
/// a monitor where it is asked (within the limits) and nowhere else: no magnet, no
/// neighbours making room.
pub(super) struct Arrangement {
    pub(super) scene: Scene,
    /// The `seq` of the `Scene` that showed the last change made in the headset itself
    /// (not by a command of the PC) to each monitor, by its PC (0: the PC the headset
    /// is connected to) and number: what a `Place`'s `seen` is compared with.
    pub(super) moved: BTreeMap<(u8, u32), u32>,
}

impl Arrangement {
    pub(super) fn new(scene: Scene) -> Self {
        Self {
            scene,
            moved: BTreeMap::new(),
        }
    }

    fn flag(&self, bit: u8) -> bool {
        self.scene.flags & bit != 0
    }

    pub(super) fn set_flag(&mut self, bit: u8, on: bool) {
        if on {
            self.scene.flags |= bit;
        } else {
            self.scene.flags &= !bit;
        }
    }

    pub(super) fn spot_mut(&mut self, pc: u8, id: DisplayId) -> Option<&mut Spot> {
        if pc == 0 {
            self.scene.spots.iter_mut().find(|s| s.id == id)
        } else {
            self.scene
                .others
                .iter_mut()
                .find(|o| o.pc == pc && o.spot.id == id)
                .map(|o| &mut o.spot)
        }
    }

    /// Every monitor, of this PC and the others'.
    fn all(&self) -> impl Iterator<Item = &Spot> {
        self.scene
            .spots
            .iter()
            .chain(self.scene.others.iter().map(|o| &o.spot))
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Spot> {
        self.scene
            .spots
            .iter_mut()
            .chain(self.scene.others.iter_mut().map(|o| &mut o.spot))
    }

    pub(super) fn held(&self) -> bool {
        self.all().any(|s| s.flags & scene::spot::HELD != 0)
    }

    /// The next `Scene`, saying it answers command `ask`.
    pub(super) fn next(&mut self, ask: u32) -> Scene {
        self.scene.seq += 1;
        self.scene.ask = ask;
        self.scene.clone()
    }

    /// What a command does here: its outcome, and the `Scene` to say before the reply
    /// when it changed anything. `None` for a command that is not about the arrangement.
    pub(super) fn command(
        &mut self,
        req: ReqId,
        command: &Command,
    ) -> Option<(Outcome, Option<Scene>)> {
        let failed = |code| Some((Outcome::failed(code, "the fake headset"), None));
        let changed = |this: &mut Self| Some((Outcome::Done, Some(this.next(req.0))));
        match command {
            Command::Place {
                pc,
                id,
                seen,
                at,
                distance,
                width,
                ..
            } => {
                let (near, far) = (self.scene.near, self.scene.far);
                let (min, max) = (self.scene.width_min, self.scene.width_max);
                let newest = self.scene.seq;
                let cinema = self.flag(scene::flags::CINEMA);
                let moved = self.moved.get(&(*pc, id.0)).copied().unwrap_or(0);
                let Some(spot) = self.spot_mut(*pc, *id) else {
                    return failed(ErrorCode::UNKNOWN_DISPLAY);
                };
                if *seen > newest
                    || at.is_some_and(|a| !a.in_range())
                    || *distance == Some(0)
                    || *width == Some(0)
                {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                if at.is_none() && distance.is_none() && width.is_none() {
                    return Some((Outcome::Done, None));
                }
                if spot.flags & scene::spot::HELD != 0 || cinema {
                    return failed(ErrorCode::BUSY);
                }
                if moved > *seen {
                    return failed(ErrorCode::STALE);
                }
                if let Some(a) = at {
                    spot.yaw = a.yaw;
                    spot.pitch = a.pitch;
                }
                // The distance alone: the size it looks stays, so its size grows with it.
                if let (Some(d), None) = (distance, width) {
                    let d = (*d).clamp(near, far);
                    let grow = f64::from(d) / f64::from(spot.distance);
                    spot.width = ((f64::from(spot.width) * grow).round() as u32).clamp(min, max);
                    spot.height = ((f64::from(spot.height) * grow).round() as u32).max(1);
                    spot.distance = d;
                } else if let Some(d) = distance {
                    spot.distance = (*d).clamp(near, far);
                }
                if let Some(w) = width {
                    let w = (*w).clamp(min, max);
                    let ratio = f64::from(spot.height) / f64::from(spot.width);
                    spot.height = ((f64::from(w) * ratio).round() as u32).max(1);
                    spot.width = w;
                }
                changed(self)
            }
            Command::Curve { curve } => {
                if *curve > scene::curve::STRONG {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                if !self.flag(scene::flags::CURVES) {
                    return failed(ErrorCode::UNSUPPORTED);
                }
                self.scene.curve = *curve;
                changed(self)
            }
            Command::Radius { radius } => {
                let (near, far) = (self.scene.near, self.scene.far);
                if *radius == 0 || *radius < near || *radius > far {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                if self.flag(scene::flags::CINEMA) || self.held() {
                    return failed(ErrorCode::BUSY);
                }
                // Everything about the eye, cut short where a monitor would leave its
                // limits.
                let (min, max) = (self.scene.width_min, self.scene.width_max);
                let (mut lowest, mut highest) = (0.0f64, f64::INFINITY);
                for spot in self.all() {
                    let (d, w) = (f64::from(spot.distance), f64::from(spot.width));
                    lowest = lowest.max(f64::from(near) / d).max(f64::from(min) / w);
                    highest = highest.min(f64::from(far) / d).min(f64::from(max) / w);
                }
                let wanted = f64::from(*radius) / f64::from(self.scene.radius);
                let grow = wanted.clamp(lowest, highest.max(lowest));
                let scaled = |n: u32| ((f64::from(n) * grow).round() as u32).max(1);
                for spot in self.all_mut() {
                    spot.distance = scaled(spot.distance);
                    spot.width = scaled(spot.width);
                    spot.height = scaled(spot.height);
                }
                self.scene.radius = scaled(self.scene.radius);
                changed(self)
            }
            Command::Preset { preset } => {
                if *preset > scene::mode::LYING {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                self.scene.mode = *preset;
                changed(self)
            }
            Command::Follow { on } => {
                self.set_flag(scene::flags::FOLLOW, *on);
                changed(self)
            }
            Command::Cinema { on } => {
                self.set_flag(scene::flags::CINEMA, *on);
                changed(self)
            }
            Command::Lock { on } => {
                self.set_flag(scene::flags::LOCKED, *on);
                changed(self)
            }
            _ => None,
        }
    }
}
