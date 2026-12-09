//! Asking the headset to place monitors, from the editor of the window: one request is in
//! flight at a time, a newer ask for a monitor replaces what waits for it, and what was
//! asked stays on the map as a ghost until the state that has its answer is in. Only
//! bookkeeping: the pages say what they want, [`crate::app::App`] sends what this lets
//! through and tells it what came back.

use crate::api::{ApiError, ClientError, Request, Scene};

/// A monitor of the arrangement: its PC (0: this one) and its number there.
pub type Key = (u8, u32);

/// Why the headset refused something of the editor, said under the map until the next
/// ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditNote {
    /// The monitor was moved in the headset after the view the person went by.
    Stale,
    /// A monitor is in a hand, or cinema is on.
    Busy,
}

impl EditNote {
    /// What a refusal says to the editor, if it is something it explains itself.
    pub fn of(e: &ClientError) -> Option<Self> {
        match e {
            ClientError::Refused {
                code: ApiError::Stale,
                ..
            } => Some(Self::Stale),
            ClientError::Refused {
                code: ApiError::Busy,
                ..
            } => Some(Self::Busy),
            _ => None,
        }
    }
}

/// The requests of the editor that need a headset that shows its arrangement.
pub const NEED_A_SCENE: [&str; 3] = ["place_around", "curve", "distance"];

/// What of the headset the editor's requests depend on: a refusal as "not done" holds
/// until this is not so any more (another scene, another headset, one that can now draw
/// curves), not for as long as the window lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    seq: Option<u32>,
    live: bool,
    curves: bool,
}

impl Capability {
    /// As `scene` says it now (none: no headset shows one).
    pub fn of(scene: Option<&Scene>) -> Self {
        Self {
            seq: scene.map(|s| s.seq),
            live: scene.is_some_and(|s| s.live),
            curves: scene.is_some_and(|s| s.curves),
        }
    }
}

/// A slider of the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tuning {
    /// A monitor's distance.
    Distance(Key),
    /// A monitor's size.
    Size(Key),
    /// The distance of the whole arrangement.
    Whole,
}

/// What is asked of one monitor and not shown by the scene yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub key: Key,
    pub yaw: Option<f64>,
    pub pitch: Option<f64>,
    pub distance_m: Option<f64>,
    pub width_m: Option<f64>,
    /// The revision of the first state that has the answer's effect; none while the
    /// answer is awaited (or a newer ask is on its way).
    until: Option<u32>,
}

/// The monitor a `place_around` is for.
pub fn key_of(r: &Request) -> Option<Key> {
    match r {
        Request::PlaceAround { pc, id, .. } => Some((*pc, *id)),
        _ => None,
    }
}

/// The newer `place_around` over the older one for the same monitor: what the newer
/// asks for wins, what only the older asks for stays.
fn merge(old: &mut Request, new: Request) {
    let (
        Request::PlaceAround {
            seen,
            yaw,
            pitch,
            distance_m,
            width_m,
            ..
        },
        Request::PlaceAround {
            seen: new_seen,
            yaw: new_yaw,
            pitch: new_pitch,
            distance_m: new_distance,
            width_m: new_width,
            ..
        },
    ) = (old, new)
    else {
        return;
    };
    *seen = new_seen;
    if new_yaw.is_some() {
        // The angles go together.
        *yaw = new_yaw;
        *pitch = new_pitch;
    }
    if new_distance.is_some() {
        *distance_m = new_distance;
    }
    if new_width.is_some() {
        *width_m = new_width;
    }
}

#[derive(Debug, Default)]
pub struct Placements {
    asked: Vec<Asked>,
    /// The request the service has now, and since when (the window's time).
    in_flight: Option<(Key, f64)>,
    /// What waits for the one in flight: one request for each monitor, in the order
    /// they were asked.
    queued: Vec<Request>,
}

impl Placements {
    /// Something asks for `r` (a `place_around`): the request to send now, or none while
    /// another is in flight (this one waits, and a newer one for the same monitor
    /// replaces it).
    pub fn ask(&mut self, r: Request, now: f64) -> Option<Request> {
        let key = key_of(&r)?;
        let Request::PlaceAround {
            yaw,
            pitch,
            distance_m,
            width_m,
            ..
        } = &r
        else {
            return None;
        };
        let at = match self.asked.iter().position(|a| a.key == key) {
            Some(at) => at,
            None => {
                self.asked.push(Asked {
                    key,
                    yaw: None,
                    pitch: None,
                    distance_m: None,
                    width_m: None,
                    until: None,
                });
                self.asked.len() - 1
            }
        };
        let asked = &mut self.asked[at];
        asked.until = None;
        if yaw.is_some() {
            asked.yaw = *yaw;
            asked.pitch = *pitch;
        }
        if distance_m.is_some() {
            asked.distance_m = *distance_m;
        }
        if width_m.is_some() {
            asked.width_m = *width_m;
        }
        if self.in_flight.is_none() {
            self.in_flight = Some((key, now));
            return Some(r);
        }
        match self.queued.iter_mut().find(|q| key_of(q) == Some(key)) {
            Some(q) => merge(q, r),
            None => self.queued.push(r),
        }
        None
    }

    /// The one in flight was answered: with the answer's revision, or `None` for a
    /// refusal; `state` is the revision of the state shown now. The next request to
    /// send, if one waited.
    pub fn replied(
        &mut self,
        r: &Request,
        answer: Option<u32>,
        state: u32,
        now: f64,
    ) -> Option<Request> {
        let key = key_of(r)?;
        self.in_flight = None;
        // A newer ask for the monitor still waits: its ghost stays.
        if !self.queued.iter().any(|q| key_of(q) == Some(key)) {
            match answer {
                Some(rev) if state < rev => {
                    if let Some(a) = self.asked.iter_mut().find(|a| a.key == key) {
                        a.until = Some(rev);
                    }
                }
                _ => self.asked.retain(|a| a.key != key),
            }
        }
        if self.queued.is_empty() {
            return None;
        }
        let next = self.queued.remove(0);
        self.in_flight = key_of(&next).map(|k| (k, now));
        Some(next)
    }

    /// A state of this revision is in: what it has the answers of is not a ghost any
    /// more.
    pub fn state(&mut self, revision: u32) {
        self.asked.retain(|a| a.until.is_none_or(|u| u > revision));
    }

    /// The headset is gone: nothing asked of it is shown any more, nothing waiting is
    /// sent (the one in flight is still answered).
    pub fn lost(&mut self) {
        self.asked.clear();
        self.queued.clear();
    }

    /// What is asked of the monitor and not shown by the scene yet.
    pub fn asked(&self, key: Key) -> Option<&Asked> {
        self.asked.iter().find(|a| a.key == key)
    }

    /// Since when a request waits for the headset's answer (the window's time).
    pub fn waiting_since(&self) -> Option<f64> {
        self.in_flight.map(|(_, since)| since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pc: u8, id: u32, yaw: f64, pitch: f64) -> Request {
        Request::PlaceAround {
            pc,
            id,
            seen: Some(1),
            yaw: Some(yaw),
            pitch: Some(pitch),
            distance_m: None,
            width_m: None,
        }
    }

    fn farther(pc: u8, id: u32, metres: f64) -> Request {
        Request::PlaceAround {
            pc,
            id,
            seen: Some(2),
            yaw: None,
            pitch: None,
            distance_m: Some(metres),
            width_m: None,
        }
    }

    #[test]
    fn the_first_ask_goes_and_the_next_waits() {
        let mut p = Placements::default();
        assert_eq!(p.ask(at(0, 1, 5.0, 0.0), 1.0), Some(at(0, 1, 5.0, 0.0)));
        assert_eq!(p.waiting_since(), Some(1.0));
        assert_eq!(p.ask(at(0, 1, 6.0, 0.0), 2.0), None);
        assert_eq!(
            p.asked((0, 1)).unwrap().yaw,
            Some(6.0),
            "the ghost is at the newest"
        );
        // The answer lets the newest through, and nothing is left behind it.
        let next = p.replied(&at(0, 1, 5.0, 0.0), Some(3), 2, 3.0);
        assert_eq!(next, Some(at(0, 1, 6.0, 0.0)));
        assert_eq!(p.waiting_since(), Some(3.0));
        assert_eq!(p.replied(&at(0, 1, 6.0, 0.0), Some(4), 4, 4.0), None);
        assert_eq!(p.waiting_since(), None);
        assert_eq!(p.asked((0, 1)), None);
    }

    #[test]
    fn a_newer_ask_replaces_the_one_that_waits() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 1.0, 0.0), 0.0);
        for yaw in [2.0, 3.0, 4.0] {
            assert_eq!(p.ask(at(0, 1, yaw, 0.0), 0.0), None);
        }
        // One request waits, the newest.
        let next = p.replied(&at(0, 1, 1.0, 0.0), Some(2), 2, 0.0);
        assert_eq!(next, Some(at(0, 1, 4.0, 0.0)));
        assert_eq!(p.replied(&at(0, 1, 4.0, 0.0), Some(3), 3, 0.0), None);
    }

    /// The angles of one ask and the distance of another are both kept; each pair of
    /// angles moves as one.
    #[test]
    fn what_only_the_older_ask_wants_stays() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 1.0, 1.0), 0.0);
        p.ask(at(0, 1, 2.0, 2.0), 0.0);
        p.ask(farther(0, 1, 2.5), 0.0);
        p.ask(at(0, 1, 3.0, 3.0), 0.0);
        let next = p.replied(&at(0, 1, 1.0, 1.0), Some(2), 2, 0.0).unwrap();
        assert_eq!(
            next,
            Request::PlaceAround {
                pc: 0,
                id: 1,
                seen: Some(1),
                yaw: Some(3.0),
                pitch: Some(3.0),
                distance_m: Some(2.5),
                width_m: None,
            }
        );
    }

    #[test]
    fn monitors_wait_their_turn_each_with_its_own_ask() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 1.0, 0.0), 0.0);
        assert_eq!(p.ask(at(0, 2, 2.0, 0.0), 0.0), None);
        assert_eq!(
            p.ask(at(1, 2, 3.0, 0.0), 0.0),
            None,
            "another PC's monitor 2"
        );
        assert_eq!(p.ask(at(0, 2, 4.0, 0.0), 0.0), None);
        let next = p.replied(&at(0, 1, 1.0, 0.0), Some(2), 2, 0.0);
        assert_eq!(next, Some(at(0, 2, 4.0, 0.0)));
        let next = p.replied(&at(0, 2, 4.0, 0.0), Some(3), 3, 0.0);
        assert_eq!(next, Some(at(1, 2, 3.0, 0.0)));
    }

    /// An answer that comes before the state that has its effect keeps the ghost until
    /// that state is in.
    #[test]
    fn the_ghost_stays_until_the_state_with_the_answer() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 5.0, 0.0), 0.0);
        assert_eq!(p.replied(&at(0, 1, 5.0, 0.0), Some(7), 6, 0.0), None);
        assert!(p.asked((0, 1)).is_some());
        p.state(6);
        assert!(p.asked((0, 1)).is_some());
        p.state(7);
        assert!(p.asked((0, 1)).is_none());
    }

    /// A newer ask made while the ghost waits for the state is a ghost of its own.
    #[test]
    fn a_new_ask_after_the_answer_is_not_dropped_by_the_old_state() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 5.0, 0.0), 0.0);
        p.replied(&at(0, 1, 5.0, 0.0), Some(7), 6, 0.0);
        assert!(p.ask(at(0, 1, 6.0, 0.0), 0.0).is_some());
        p.state(7);
        assert_eq!(p.asked((0, 1)).unwrap().yaw, Some(6.0));
    }

    #[test]
    fn a_refusal_takes_the_ghost_away() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 5.0, 0.0), 0.0);
        assert_eq!(p.replied(&at(0, 1, 5.0, 0.0), None, 2, 0.0), None);
        assert!(p.asked((0, 1)).is_none());
        assert_eq!(p.waiting_since(), None);
    }

    #[test]
    fn a_refusal_leaves_the_newer_ask_of_the_monitor() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 5.0, 0.0), 0.0);
        p.ask(at(0, 1, 6.0, 0.0), 0.0);
        let next = p.replied(&at(0, 1, 5.0, 0.0), None, 2, 0.0);
        assert_eq!(next, Some(at(0, 1, 6.0, 0.0)));
        assert_eq!(p.asked((0, 1)).unwrap().yaw, Some(6.0));
    }

    #[test]
    fn a_lost_headset_leaves_no_ghost_and_sends_nothing_more() {
        let mut p = Placements::default();
        p.ask(at(0, 1, 5.0, 0.0), 0.0);
        p.ask(at(0, 2, 5.0, 0.0), 0.0);
        p.lost();
        assert!(p.asked((0, 1)).is_none() && p.asked((0, 2)).is_none());
        assert_eq!(p.replied(&at(0, 1, 5.0, 0.0), None, 2, 0.0), None);
    }

    #[test]
    fn other_requests_are_not_its_business() {
        let mut p = Placements::default();
        assert_eq!(p.ask(Request::Recenter, 0.0), None);
        assert_eq!(p.waiting_since(), None);
    }
}
