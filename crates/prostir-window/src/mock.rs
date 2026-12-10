//! A service in memory, for tests, pictures and trying the window without Prostir
//! (`prostir window --mock`). It answers the requests the way the service of
//! LOCAL-API.md does now: the answer carries the revision of the state that has the
//! change, monitors asked for while no headset is connected are kept for the next
//! one, and what the service does not do yet (pairing from the window until step
//! 6.8, the volume until 6.6, the microphone's switch ever) is `Unsupported`.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use crate::api::*;

mod samples;
mod service;

pub use samples::sample_scene;

/// How long the pairing window stays open (from step 6.8).
pub const PAIR_SECONDS: u32 = 180;

/// A code that never matches, to try the "wrong code" state.
pub const WRONG_CODE: &str = "000000";

struct Inner {
    state: State,
    revision: u32,
    running: bool,
    sink: Option<Arc<Sink>>,
    /// Real time: the pairing window runs out. Frozen: it stays as made (pictures).
    live: bool,
    /// Pairing from the window as step 6.8 brings it; without, `Unsupported`.
    pairing_steps: bool,
    pairing_since: Option<Instant>,
    calls: Vec<Request>,
    /// The next request is refused with this error.
    refuse: Option<ClientError>,
    /// Asked for the state, it does not answer in time.
    silent: bool,
    /// It owns the name but has not this interface: a Prostir older than the window.
    old: bool,
    /// Monitors added and not placed by the headset yet, as the service has them
    /// (nowhere on the desktop): where the headset puts each, and since when.
    placing: Vec<(u32, DeskRect, Instant)>,
    /// Monitors of the headset's arrangement moved in the headset (by a hand, a profile,
    /// another PC) and the scene number it was at: a placement that went by an earlier
    /// scene is `Stale`.
    moved: Vec<((u8, u32), u32)>,
    /// A `place_around` is not answered while this is on (it waits for the test).
    hold_answers: bool,
}

/// The mock service.
pub struct Mock {
    inner: Arc<Mutex<Inner>>,
    /// Told when `hold_answers` goes off.
    gate: Arc<Condvar>,
}

/// A second handle on the same mock: switch it on and off, read what was asked.
#[derive(Clone)]
pub struct MockHandle {
    inner: Arc<Mutex<Inner>>,
    gate: Arc<Condvar>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_change_the_state_and_answer_its_revision() {
        let m = Mock::connected();
        let a = m
            .call(&Request::AddMonitor {
                w: 1920,
                h: 1080,
                scale: 125,
            })
            .unwrap();
        let id = a.id.unwrap();
        assert_eq!(a.revision, 2);
        let s = m.state();
        let d = s.display(id).unwrap();
        assert_eq!((d.name.as_str(), d.mode.scale), ("Prostir-4", 125));
        assert_eq!(
            (d.desk, d.state),
            (None, DisplayState::Starting),
            "being placed"
        );
        m.handle().place_new();
        let d = m.state().display(id).unwrap().clone();
        assert!(d.desk.is_some() && d.state == DisplayState::Running);
        m.call(&Request::SetPrimary { id }).unwrap();
        let a = m.call(&Request::Place { id, x: -1920, y: 0 }).unwrap();
        assert_eq!(a.revision, 5);
        assert_eq!(m.state().primary, Some(id));
        assert_eq!(m.state().display(id).unwrap().desk.unwrap().x, -1920);
        m.call(&Request::RemoveMonitor { id }).unwrap();
        assert!(m.state().display(id).is_none());
        assert!(matches!(
            m.call(&Request::RemoveMonitor { id: 4 }),
            Err(ClientError::Refused {
                code: ApiError::UnknownDisplay,
                ..
            })
        ));
        assert!(
            m.call(&Request::Volume { level: 3 })
                .unwrap_err()
                .unsupported()
        );
        assert!(
            m.call(&Request::SetMic { on: false })
                .unwrap_err()
                .unsupported()
        );
        assert!(m.call(&Request::PairNewHeadset).unwrap_err().unsupported());
    }

    #[test]
    fn without_a_headset_monitors_are_kept_for_the_next() {
        let m = Mock::waiting();
        let id = m
            .call(&Request::AddMonitor {
                w: 1920,
                h: 1080,
                scale: 100,
            })
            .unwrap()
            .id
            .unwrap();
        let s = m.state();
        let d = s.display(id).unwrap();
        assert_eq!((d.state, d.desk), (DisplayState::Kept, None));
        assert!(
            m.call(&Request::Place { id, x: 0, y: 0 })
                .unwrap_err()
                .unsupported()
        );
    }

    #[test]
    fn pairing_as_step_6_8_takes_a_right_code_and_closes() {
        let m = Mock::connected().pairing();
        m.call(&Request::PairingCode {
            code: WRONG_CODE.into(),
        })
        .unwrap();
        assert_eq!(m.state().pairing.unwrap().last, Some(PairResult::Wrong));
        m.call(&Request::PairingCode {
            code: "482913".into(),
        })
        .unwrap();
        let s = m.state();
        assert!(s.pairing.is_none());
        assert_eq!(s.headsets.last().unwrap().name, "Quest 3S (2)");
    }

    #[test]
    fn not_running_says_so() {
        let m = Mock::not_running();
        assert_eq!(m.get_state(), Err(ClientError::NotRunning));
        assert_eq!(m.call(&Request::StopPairing), Err(ClientError::NotRunning));
    }
}
