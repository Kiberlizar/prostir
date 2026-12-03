//! The budget's rule on lists made by hand: what goes first when not all fit, and
//! that the rest keep their order. The plan of a real model (the order, a drag drawn
//! in the same frame, the person told) is in `app`'s tests.

use glam::{Quat, Vec3};
use prostir_proto::state::DisplayId;

use super::*;
use crate::ids::PcId;

fn k(n: u32) -> DisplayKey {
    DisplayKey::new(PcId([7; 8]), DisplayId(n))
}

fn quad() -> Quad {
    Quad {
        at: Placement {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            width: 1.0,
        },
        height: 0.5,
    }
}

fn monitor(n: u32) -> Layer {
    Layer::Monitor(Monitor {
        id: k(n),
        quad: quad(),
        curve: None,
        bright: 1.0,
        alpha: 1.0,
        quality: Quality::BOTH,
    })
}

/// The layers of a frame into `p`: the background, monitors 1 to 4 far to near (in the
/// draw list's order), the button and the hands; with `more`, also recovering words over monitor 2,
/// the menu and the toast.
fn fill(p: &mut Plan, more: bool) {
    p.push(Layer::Background, Rank::Room(1));
    for n in 1..=4 {
        p.push(monitor(n), Rank::Monitor(nearness(n as usize)));
    }
    if more {
        p.push(
            Layer::Trouble {
                id: k(2),
                quad: quad(),
            },
            Rank::Over(nearness(2)),
        );
    }
    p.push(Layer::MenuButton(quad()), Rank::Own(1));
    if more {
        p.push(Layer::Menu(quad()), Rank::Own(3));
        p.push(Layer::Toast(quad()), Rank::TOAST);
    }
    p.push(Layer::Hands, Rank::Own(4));
}

/// The frame of [`fill`] with all of it.
fn frame() -> Plan {
    let mut p = Plan::new();
    fill(&mut p, true);
    p
}

/// The frame of [`fill`] without the words, the menu and the toast.
fn plain() -> Plan {
    let mut p = Plan::new();
    fill(&mut p, false);
    p
}

/// What the layers are, in order, by a short name each.
fn names(p: &Plan) -> Vec<String> {
    p.layers()
        .iter()
        .map(|l| match l {
            Layer::Background => "bg".into(),
            Layer::KeyboardWindow => "keys".into(),
            Layer::Monitor(m) => format!("m{}", m.id.id.0),
            Layer::Trouble { id, .. } => format!("t{}", id.id.0),
            Layer::Placeholder(_) => "adding".into(),
            #[cfg(feature = "preview")]
            Layer::Metrics(_) => "metrics".into(),
            Layer::MenuButton(_) => "button".into(),
            Layer::Menu(_) => "menu".into(),
            Layer::Toast(_) => "toast".into(),
            Layer::Attach(_) => "attach".into(),
            Layer::Palm(_) => "palm".into(),
            Layer::Hands => "hands".into(),
            Layer::Cursor(_) => "dot".into(),
            Layer::PcCursor { .. } => "pointer".into(),
        })
        .collect()
}

#[test]
fn all_fit_as_they_are() {
    let mut p = frame();
    p.budget(16);
    assert_eq!(p.wanted(), 10);
    assert_eq!(p.hidden(), 0);
    assert_eq!(
        names(&p),
        [
            "bg", "m1", "m2", "m3", "m4", "t2", "button", "menu", "toast", "hands"
        ]
    );
    assert_eq!(p.news(), None, "nothing hidden, nothing to say");
}

/// One short: the words over a monitor that still shows go first.
#[test]
fn the_words_over_a_picture_go_first() {
    let mut p = frame();
    p.budget(9);
    assert_eq!(p.hidden(), 0);
    assert_eq!(
        names(&p),
        [
            "bg", "m1", "m2", "m3", "m4", "button", "menu", "toast", "hands"
        ]
    );
}

/// Then the monitors, the farthest first, and each one hidden is counted.
#[test]
fn the_farthest_monitors_go_next() {
    let mut p = plain();
    p.budget(5);
    assert_eq!(names(&p), ["bg", "m3", "m4", "button", "hands"]);
    assert_eq!(p.hidden(), 2);
    assert_eq!(p.hidden_ids(), [k(1), k(2)]);
    assert_eq!(p.news(), Some(2));
    assert_eq!(p.news(), None, "said once");
}

/// The toast takes a place when it shows, but the monitors hidden are counted without
/// it: the toast that says so never makes it say more.
#[test]
fn the_toast_is_not_counted() {
    let mut p = frame();
    p.budget(8);
    assert_eq!(
        names(&p),
        ["bg", "m2", "m3", "m4", "button", "menu", "toast", "hands"]
    );
    assert_eq!(p.hidden(), 0, "without the toast all fit");
    assert_eq!(p.hidden_ids(), [k(1)], "but the one left out is listed");
    let mut p = frame();
    p.budget(5);
    assert_eq!(names(&p), ["bg", "button", "menu", "toast", "hands"]);
    assert_eq!(p.hidden(), 3, "without it one monitor fits, of four");
    // The toast alone, over a frame one short: still the one monitor.
    let mut p = plain();
    p.push(Layer::Toast(quad()), Rank::TOAST);
    p.budget(6);
    assert_eq!(names(&p), ["bg", "m3", "m4", "button", "hands", "toast"]);
    assert_eq!(p.hidden(), 1);
    let mut without = plain();
    without.budget(6);
    assert_eq!(without.hidden(), 1);
}

/// With no room for a monitor at all, the toast goes before the background; the
/// person's own (the button, the menu, the hands with the dots) stay to the last.
#[test]
fn the_persons_own_stay_to_the_last() {
    let mut p = frame();
    p.budget(4);
    assert_eq!(names(&p), ["bg", "button", "menu", "hands"]);
    let mut p = frame();
    p.budget(3);
    assert_eq!(names(&p), ["button", "menu", "hands"]);
    let mut p = frame();
    p.budget(2);
    assert_eq!(names(&p), ["menu", "hands"]);
}

/// The 16 layers every compositor takes, with all the app keeps for itself (the
/// background, the menu, its button, the hands with the dots, the toast, a PC's pointer
/// over its monitor) and as many monitors as the PC is told it may stream: two things
/// that come and go (the palm menu, the keyboard's window) hide no monitor; a third
/// ("Attach") hides the farthest.
#[test]
fn two_things_that_come_and_go_hide_no_monitor() {
    let max = usize::from(crate::caps::LAYERS_AT_LEAST);
    let monitors = max - usize::from(crate::caps::RESERVED_LAYERS);
    let frame = |attach: bool| {
        let mut p = Plan::new();
        p.push(Layer::Background, Rank::Room(1));
        for n in 1..=monitors as u32 {
            p.push(monitor(n), Rank::Monitor(nearness(n as usize)));
        }
        let pointer = Layer::PcCursor {
            pc: PcId([7; 8]),
            shape: 1,
            quad: quad(),
            bright: 1.0,
            alpha: 1.0,
        };
        p.push(pointer, Rank::POINTER);
        p.push(Layer::KeyboardWindow, Rank::Room(0));
        p.push(Layer::MenuButton(quad()), Rank::Own(1));
        p.push(Layer::Menu(quad()), Rank::Own(3));
        p.push(Layer::Toast(quad()), Rank::TOAST);
        if attach {
            p.push(Layer::Attach(quad()), Rank::Said(1));
        }
        p.push(Layer::Palm(quad()), Rank::Own(2));
        p.push(Layer::Hands, Rank::Own(4));
        p
    };
    let mut p = frame(false);
    p.budget(max);
    assert_eq!(p.wanted(), max);
    assert_eq!(p.layers().len(), max, "all of it");
    let mut p = frame(true);
    p.budget(max);
    assert_eq!(p.wanted(), max + 1);
    let names = names(&p);
    assert!(!names.contains(&"m1".to_owned()), "{names:?}");
    assert!(names.contains(&"attach".to_owned()), "{names:?}");
    assert_eq!(names.len(), max);
    assert_eq!(p.hidden_ids(), [k(1)]);
}

/// A small sign (the placeholder, "Attach", the toast) goes before the room and the
/// window onto the keyboard.
#[test]
fn signs_go_before_the_room() {
    let mut p = Plan::new();
    p.push(Layer::Background, Rank::Room(1));
    p.push(Layer::KeyboardWindow, Rank::Room(0));
    p.push(monitor(1), Rank::Monitor(nearness(0)));
    p.push(Layer::Placeholder(quad()), Rank::Said(0));
    p.push(Layer::Toast(quad()), Rank::TOAST);
    p.push(Layer::Attach(quad()), Rank::Said(1));
    p.push(Layer::Hands, Rank::Own(4));
    p.budget(5);
    assert_eq!(names(&p), ["bg", "keys", "toast", "attach", "hands"]);
    p.clear();
    p.push(Layer::Background, Rank::Room(1));
    p.push(Layer::KeyboardWindow, Rank::Room(0));
    p.push(Layer::Toast(quad()), Rank::TOAST);
    p.push(Layer::Hands, Rank::Own(4));
    p.budget(3);
    assert_eq!(names(&p), ["bg", "keys", "hands"]);
}

/// The reason in the place of a monitor that cannot be shown counts as that monitor:
/// by its place in the draw list, among the monitors.
#[test]
fn a_reason_in_a_monitors_place_counts_as_a_monitor() {
    let mut p = Plan::new();
    p.push(monitor(1), Rank::Monitor(nearness(0)));
    p.push(
        Layer::Trouble {
            id: k(2),
            quad: quad(),
        },
        Rank::Monitor(nearness(2)),
    );
    p.push(monitor(3), Rank::Monitor(nearness(1)));
    p.push(Layer::Hands, Rank::Own(4));
    p.budget(3);
    assert_eq!(names(&p), ["t2", "m3", "hands"]);
    assert_eq!(p.hidden(), 1);
    assert_eq!(p.hidden_ids(), [k(1)]);
}

/// The monitor in a hand (last in the draw list) is the nearest of all.
#[test]
fn the_monitor_in_a_hand_stays() {
    let mut p = Plan::new();
    p.push(monitor(1), Rank::Monitor(nearness(0)));
    p.push(monitor(2), Rank::Monitor(nearness(1)));
    p.budget(1);
    assert_eq!(names(&p), ["m2"]);
}

/// The next frame starts afresh, and says when the number changes, also back to none.
#[test]
fn each_frame_is_planned_anew() {
    let mut p = plain();
    p.budget(5);
    assert_eq!(p.news(), Some(2));
    p.clear();
    fill(&mut p, false);
    p.budget(4);
    assert_eq!(p.news(), Some(3), "one more");
    assert_eq!(p.hidden_ids(), [k(1), k(2), k(3)]);
    p.clear();
    fill(&mut p, false);
    p.budget(16);
    assert_eq!(p.layers().len(), 7);
    assert_eq!(p.news(), Some(0), "every monitor shows again");
    assert!(p.hidden_ids().is_empty());
    assert_eq!(p.news(), None);
}

/// The frame of [`fill`] (plain) with a PC's pointer right over monitor `on`.
fn with_pointer(on: u32) -> Plan {
    let mut p = Plan::new();
    p.push(Layer::Background, Rank::Room(1));
    for n in 1..=4 {
        p.push(monitor(n), Rank::Monitor(nearness(n as usize)));
        if n == on {
            let pointer = Layer::PcCursor {
                pc: PcId([7; 8]),
                shape: 1,
                quad: quad(),
                bright: 1.0,
                alpha: 1.0,
            };
            p.push(pointer, Rank::POINTER);
        }
    }
    p.push(Layer::MenuButton(quad()), Rank::Own(1));
    p.push(Layer::Hands, Rank::Own(4));
    p
}

/// A PC's pointer stays over its monitor, uncounted; over a monitor left out
/// it goes too, and its place goes to the next monitor: it takes no place over nothing.
#[test]
fn a_pointer_goes_with_its_monitor() {
    let mut p = with_pointer(4);
    p.budget(16);
    assert_eq!(
        names(&p),
        ["bg", "m1", "m2", "m3", "m4", "pointer", "button", "hands"]
    );
    let mut p = with_pointer(4);
    p.budget(6);
    assert_eq!(names(&p), ["bg", "m3", "m4", "pointer", "button", "hands"]);
    assert_eq!(p.hidden(), 1, "counted as if there were no pointer");
    // Over the farthest, which does not fit: as without it.
    let mut p = with_pointer(1);
    p.budget(6);
    let mut plain = plain();
    plain.budget(6);
    assert_eq!(names(&p), names(&plain));
    assert_eq!(names(&p), ["bg", "m2", "m3", "m4", "button", "hands"]);
}
