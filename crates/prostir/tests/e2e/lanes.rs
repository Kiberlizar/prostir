//! The PC app over a connection whose lanes arrive in an order of their own, both
//! ways, each lane's order kept: as a transport with a stream for each lane may
//! deliver them (`prostir_proto::link::shuffle`). Nothing may rely on an order
//! between lanes, so the main scenarios go as over TCP. The seed is printed on
//! failure; `PROSTIR_SHUFFLE_SEED` repeats its choices.

use prostir_proto::link::shuffle;
use prostir_proto::request::{Outcome, Request};
use prostir_proto::state::{Mode, UpKind};
use prostir_testkit::{FakeHeadset, View};

use crate::pc::{Options, Pc, TestDir};
use crate::{SOON, START, TWO_MONITORS};

/// Connects with the lanes shuffled, and waits for every monitor to show.
fn connect(pc: &Pc, keys: &mut prostir_testkit::Keys, seed: u64) -> FakeHeadset {
    let mut headset = FakeHeadset::connect_shuffled(pc.addr, keys, seed)
        .unwrap_or_else(|e| panic!("connecting: {e}"));
    headset
        .wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    headset
}

/// Each stream as its display is listed: the same size, its name.
fn streams_match_the_list(view: &View) {
    for d in view.displays().iter().filter(|d| d.is_virtual()) {
        let s = &view.streams[&d.id];
        assert_eq!((s.width, s.height), (d.mode.w, d.mode.h), "{}", d.name);
        assert_eq!(s.name, d.name);
    }
}

/// Connect, the state, the streams, a monitor added and removed, the microphone, and
/// a second connection after the first.
#[test]
fn a_session_needs_no_order_between_lanes() {
    let seed = shuffle::seed();
    let _say = shuffle::SeedOnFailure(seed);
    let dir = TestDir::new("lanes");
    dir.save_monitors(TWO_MONITORS);
    let mut keys = dir.pair();
    let mut pc = Pc::start(&dir, &Options::default());

    let mut headset = connect(&pc, &mut keys, seed);
    assert_eq!(headset.view().order().len(), 2);
    streams_match_the_list(headset.view());

    let added = match headset.ask(Request::AddDisplay {
        mode: Mode::new(800, 450),
    }) {
        Ok(Outcome::Added { id }) => id,
        other => panic!("a new monitor, not {other:?}"),
    };
    headset
        .wait(SOON, "a third monitor showing", |v| {
            v.order().len() == 3 && v.all_monitors_show()
        })
        .unwrap();
    streams_match_the_list(headset.view());
    assert_eq!(
        headset.ask(Request::RemoveDisplay { id: added }).unwrap(),
        Outcome::Done
    );
    headset
        .wait(SOON, "its stream ended and the list lost it", |v| {
            v.ended.contains(&added) && !v.order().contains(&added)
        })
        .unwrap();

    pc.desktop("record on");
    headset
        .wait(SOON, "the microphone wanted", |v| {
            v.pc.up_wanted.get(&UpKind::Mic).is_some_and(|u| u.on)
        })
        .unwrap();
    headset.send_mic(150).unwrap();
    pc.wait_log(SOON, "fake desktop: the microphone got");
    pc.wait_log(SOON, "the headset's microphone stopped");
    pc.desktop("record off");
    assert!(
        headset.view().broken.is_empty(),
        "{:?}",
        headset.view().broken
    );
    headset.disconnect();

    let again = connect(&pc, &mut keys, seed.wrapping_add(1));
    assert_eq!(again.view().order().len(), 2);
    streams_match_the_list(again.view());
    assert!(again.view().broken.is_empty(), "{:?}", again.view().broken);
}
