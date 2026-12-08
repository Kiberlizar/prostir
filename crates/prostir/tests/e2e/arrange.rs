//! The desktop's layout from the headset's `Arrange`: the PC alone lays the desktop
//! out, and says where each display went (`desk`) in the `Displays` that answers the
//! `Arrange` (`arranged`).

use std::time::{Duration, Instant};

use prostir_proto::state::{DeskRect, DisplayId, Displays, Placed, Row};
use prostir_proto::{ClientMsg, HostMsg};
use prostir_testkit::FakeHeadset;

use crate::pc::Options;
use crate::{SOON, session};

/// The first `Displays` that answers `Arrange` `seq`.
fn answer(headset: &mut FakeHeadset, seq: u32) -> Displays {
    let until = Instant::now() + SOON;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "no answer to arrangement {seq}");
        if let Some(HostMsg::Displays { part }) = headset.recv(left).unwrap()
            && part.arranged >= seq
        {
            return part;
        }
    }
}

/// Where `b` is on the desktop from `a`, as `displays` says.
fn apart(displays: &Displays, a: DisplayId, b: DisplayId) -> (i32, i32) {
    let desk = |id| -> DeskRect {
        displays
            .get(id)
            .and_then(|d| d.desk)
            .unwrap_or_else(|| panic!("{id:?} on the desktop: {displays:?}"))
    };
    let (a, b) = (desk(a), desk(b));
    (b.x - a.x, b.y - a.y)
}

/// Every `Arrange` is answered by the `Displays` with the layout made after it, and
/// the layout is the PC's: a step made on purpose is kept, a hand's tremor more moves
/// nothing (the PC once took any plan of the headset as it came), and lining up moves
/// the monitor.
#[test]
fn the_desktop_answers_each_arrangement_with_its_own_layout() {
    let (_dir, _pc, _keys, mut headset) = session("arrange-answers", &Options::default());
    headset.take_for(Duration::from_secs(1)).unwrap();
    let order = headset.view().order();
    let (a, b) = (order[0], order[1]);
    let size = |id| {
        let mode = headset.view().display(id).expect("listed").mode;
        (
            i32::try_from(mode.w).unwrap(),
            i32::try_from(mode.h).unwrap(),
        )
    };
    let ((aw, ah), (bw, bh)) = (size(a), size(b));
    // `b` right of `a`, its top `step` lower, as the headset plans it.
    let arrange = |seq, step: i32| ClientMsg::Arrange {
        seq,
        rows: vec![Row {
            entries: vec![
                Placed {
                    id: a,
                    center: Some(aw / 2),
                    middle: Some(ah / 2),
                },
                Placed {
                    id: b,
                    center: Some(aw + bw / 2),
                    middle: Some(step + bh / 2),
                },
            ],
        }],
    };
    // Lower by more than a hand leaves (and than the middles lined up): kept.
    let step = (ah - bh) / 2 + 100;
    headset.send(&arrange(1, step)).unwrap();
    let answer_1 = answer(&mut headset, 1);
    assert_eq!(answer_1.arranged, 1);
    assert_eq!(apart(&answer_1, a, b), (aw, step), "laid out with it");
    // 10 px more: a hand's tremor.
    headset.send(&arrange(2, step + 10)).unwrap();
    let answer_2 = answer(&mut headset, 2);
    assert_eq!(
        apart(&answer_2, a, b),
        (aw, step),
        "a nudge moved the desktop"
    );
    // Middles lined up: moved.
    headset.send(&arrange(3, (ah - bh) / 2)).unwrap();
    let answer_3 = answer(&mut headset, 3);
    assert_eq!(apart(&answer_3, a, b), (aw, (ah - bh) / 2));
}
