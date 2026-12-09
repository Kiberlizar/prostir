//! The layout editor from the PC: the headset's `Scene` in the local API's state, and
//! `place_around`, `curve` and `distance` (`prostir ctl place`, `curve`, `distance`)
//! as commands of the headset, answered `Done`, `Busy`, `Stale`, `Unsupported`,
//! `NotAllowed` or `Disconnected`. The fake headset keeps an arrangement and answers as
//! a headset with feature 80 does: its `Scene` before each reply. Skipped, saying so,
//! where there is no `dbus-daemon` for the local API.

use std::time::Instant;

use prostir_api::{Scene as ApiScene, SceneCurve, SceneMode};
use prostir_proto::request::{Angles, Asked, Command};
use prostir_proto::state::{DisplayId, Scene, scene};
use prostir_testkit::{FakeHeadset, Keys, View, sample_scene};
use zbus::blocking::Connection;

use crate::api::{calls_in_order, get_state};
use crate::pc::{Ctl, Options, Pc, TestDir};
use crate::{SOON, START, TWO_MONITORS, connect};

/// A headset with `keys` that shows `scene` to the PC, connected and showing every
/// monitor.
fn connect_with(pc: &Pc, keys: &mut Keys, scene: Scene) -> FakeHeadset {
    let state = FakeHeadset::state_with_scene(scene);
    let mut headset = FakeHeadset::connect_saying(pc.addr, keys, &state)
        .unwrap_or_else(|e| panic!("connecting: {e}"));
    headset
        .wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    headset
}

/// A started PC app and a headset it trusts that shows `scene` to it, connected and
/// showing every monitor.
fn editor(name: &str, scene: Scene) -> (TestDir, Pc, Keys, FakeHeadset) {
    let dir = TestDir::new(name);
    dir.save_monitors(TWO_MONITORS);
    let mut keys = dir.pair();
    let pc = Pc::start(&dir, &Options::default());
    let headset = connect_with(&pc, &mut keys, scene);
    (dir, pc, keys, headset)
}

/// The PC's session bus, where it has one.
fn bus_of(pc: &Pc) -> Option<Connection> {
    pc.bus.as_ref().map(crate::pc::Bus::connect)
}

/// The scene in the state, once `done` holds for it.
fn wait_scene(bus: &Connection, what: &str, done: impl Fn(&ApiScene) -> bool) -> ApiScene {
    let started = Instant::now();
    loop {
        let (_, state) = get_state(bus);
        if let Some(scene) = state.scene.filter(&done) {
            return scene;
        }
        assert!(started.elapsed() < SOON, "no {what} in the state");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// `prostir ctl` with `--json`; what went wrong by its name.
fn ctl_json(pc: &Pc, line: &str) -> Ctl {
    let mut args: Vec<&str> = line.split_whitespace().collect();
    args.push("--json");
    pc.ctl(&args).expect("a session bus")
}

fn refused(ctl: &Ctl, error: &str) {
    assert_eq!(ctl.code, 1, "{ctl:?}");
    assert_eq!(ctl.json()["error"], error, "{ctl:?}");
}

fn done(ctl: &Ctl) {
    assert_eq!(ctl.code, 0, "{ctl:?}");
}

/// The scene is in the state as the headset said it, in degrees and metres, with the
/// edges each monitor is seen at; and a placement from the PC reaches the headset as a
/// `Place`, and its `Scene` is in the state before the answer.
#[test]
fn a_placement_shows_in_the_state_before_it_is_answered() {
    let (_dir, pc, _keys, mut headset) = editor("editor-place", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    let scene = wait_scene(&bus, "the headset's arrangement", |_| true);
    assert!(scene.live);
    assert_eq!(
        (scene.seq, scene.mode, scene.curve),
        (0, SceneMode::Around, SceneCurve::Flat)
    );
    assert!(scene.follow && scene.curves && !scene.cinema && !scene.locked && !scene.moving);
    assert_eq!(
        (scene.distance_m, scene.near_m, scene.far_m),
        (1.4, 0.35, 6.0)
    );
    assert_eq!((scene.width_min_m, scene.width_max_m), (0.2, 8.0));
    assert_eq!(scene.monitors.len(), 2);
    let first = &scene.monitors[0];
    assert_eq!((first.id, first.yaw, first.pitch), (1, -15.0, 0.0));
    assert_eq!(
        (first.distance_m, first.width_m, first.height_m),
        (1.4, 1.0, 0.56)
    );
    assert!(first.shown && !first.held);
    // The edges the eye sees it at: 19.65 degrees either side of its centre across, 10.67
    // up and down.
    let near = |a: f64, b: f64| (a - b).abs() < 0.05;
    let edges = first.seen;
    assert!(
        near(edges.left, -34.65) && near(edges.right, 4.65),
        "{edges:?}"
    );
    assert!(
        near(edges.bottom, -10.67) && near(edges.top, 10.67),
        "{edges:?}"
    );
    assert_eq!(scene.pcs.len(), 1);
    assert_eq!((scene.pcs[0].pc, scene.pcs[0].name.as_str()), (1, "Laptop"));
    assert_eq!((scene.others[0].pc, scene.others[0].monitor.id), (1, 1));
    assert_eq!(scene.others[0].monitor.yaw, 45.0);

    // Moved 30.5 degrees left, 5 up, to 1.8 m: its width grows with the distance.
    let request =
        r#"{"request":"place_around","id":1,"yaw":-30.5,"pitch":5,"distance_m":1.8}"#.to_owned();
    let (answer, before) = calls_in_order(&bus, &[request]).remove(0);
    let (revision, state) = before.last().expect("a state before the answer");
    assert_eq!(u64::from(*revision), answer["revision"].as_u64().unwrap());
    let scene = state.scene.as_ref().expect("a scene in the state");
    assert_eq!(scene.seq, 1, "the state before the answer has the change");
    let moved = &scene.monitors[0];
    assert_eq!(
        (moved.yaw, moved.pitch, moved.distance_m),
        (-30.5, 5.0, 1.8)
    );
    assert_eq!(moved.width_m, 1.286);
    assert_eq!(scene.monitors[1].yaw, 15.0, "the other monitor stays");
    headset
        .wait(SOON, "the command", |v| !v.commands.is_empty())
        .unwrap();
    assert_eq!(
        headset.view().commands,
        [Asked::Known(Command::Place {
            pc: 0,
            id: DisplayId(1),
            seen: 0,
            at: Some(Angles {
                yaw: -3050,
                pitch: 500
            }),
            distance: Some(1800),
            width: None,
            preview: false,
        })]
    );
    // What the headset kept is what the state shows.
    let kept = headset.scene().unwrap();
    assert_eq!((kept.seq, kept.ask), (1, 1), "its Scene answered command 1");
    assert_eq!(kept.spots[0].distance, 1800);
}

/// A placement goes by the scene it saw: one that went by an older scene than the last
/// move of that monitor in the headset is `Stale`; the PC's own placements do not make
/// each other stale; a scene left out is the newest, one the headset never sent is
/// refused by it.
#[test]
fn a_placement_goes_by_the_scene_it_saw() {
    let (_dir, pc, _keys, mut headset) = editor("editor-stale", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    headset.move_in_headset(0, DisplayId(1), 2_000, 0).unwrap();
    let scene = wait_scene(&bus, "the move in the headset", |s| s.seq == 1);
    assert_eq!(scene.monitors[0].yaw, 20.0);
    refused(&ctl_json(&pc, "place 1 10 0 seen 0"), "Stale");
    // The other monitor was not moved: the older scene is as good for it, also twice.
    done(&ctl_json(&pc, "place 2 10 0 seen 0"));
    done(&ctl_json(&pc, "place 2 12 0 seen 0"));
    done(&ctl_json(&pc, "place 1 10 0 seen 1"));
    done(&ctl_json(&pc, "place 1 11 0"));
    refused(&ctl_json(&pc, "place 1 10 0 seen 99"), "BadArgument");
    refused(&ctl_json(&pc, "place 9 10 0"), "UnknownDisplay");
    let scene = wait_scene(&bus, "the placements", |s| s.seq == 5);
    assert_eq!(scene.monitors[0].yaw, 11.0);
    assert_eq!(scene.monitors[1].yaw, 12.0);
}

/// A monitor in a hand, or cinema mode, is `Busy`; the headset lets go, and it is done.
#[test]
fn a_monitor_in_a_hand_is_busy() {
    let (_dir, pc, _keys, mut headset) = editor("editor-busy", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    headset.hold(0, DisplayId(1), true).unwrap();
    let scene = wait_scene(&bus, "the monitor in a hand", |s| s.monitors[0].held);
    assert!(scene.moving && !scene.monitors[1].held);
    refused(&ctl_json(&pc, "place 1 10 0"), "Busy");
    done(&ctl_json(&pc, "place 2 10 0"));
    // The whole arrangement waits for the hand too.
    refused(&ctl_json(&pc, "distance 2"), "Busy");
    headset.hold(0, DisplayId(1), false).unwrap();
    let scene = wait_scene(&bus, "the hand let go", |s| {
        !s.monitors[0].held && !s.moving
    });
    // Let go, and the monitor moved in the headset after the scene the PC saw first.
    refused(&ctl_json(&pc, "place 1 10 0 seen 0"), "Stale");
    done(&ctl_json(&pc, "place 1 10 0"));
    assert!(!scene.cinema);
    done(&ctl_json(&pc, "cinema on"));
    wait_scene(&bus, "cinema mode", |s| s.cinema);
    refused(&ctl_json(&pc, "place 1 20 0"), "Busy");
    refused(&ctl_json(&pc, "distance 2"), "Busy");
    done(&ctl_json(&pc, "cinema off"));
    wait_scene(&bus, "cinema mode off", |s| !s.cinema);
    done(&ctl_json(&pc, "place 1 20 0"));
}

/// The curve, the distance of everything, the mode and the switches change the scene
/// before the answer; a distance outside the headset's limits is its `BadArgument`.
#[test]
fn the_whole_arrangement_from_the_pc() {
    let (_dir, pc, _keys, _headset) = editor("editor-whole", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    done(&ctl_json(&pc, "curve gentle"));
    wait_scene(&bus, "the gentle curve", |s| s.curve == SceneCurve::Gentle);
    done(&ctl_json(&pc, "curve strong"));
    wait_scene(&bus, "the strong curve", |s| s.curve == SceneCurve::Strong);
    done(&ctl_json(&pc, "distance 2.1"));
    let scene = wait_scene(&bus, "the distance", |s| s.distance_m == 2.1);
    // Everything about the eye: each monitor 1.5 times as far and as large.
    assert_eq!(scene.monitors[0].distance_m, 2.1);
    assert_eq!(scene.monitors[0].width_m, 1.5);
    assert_eq!(scene.others[0].monitor.distance_m, 2.1);
    refused(&ctl_json(&pc, "distance 9"), "BadArgument");
    done(&ctl_json(&pc, "preset 1"));
    wait_scene(&bus, "the wall", |s| s.mode == SceneMode::Wall);
    done(&ctl_json(&pc, "follow off"));
    done(&ctl_json(&pc, "lock on"));
    let scene = wait_scene(&bus, "locked", |s| s.locked);
    assert!(!scene.follow);
    refused(&ctl_json(&pc, "preset 9"), "BadArgument");
    // A headset that shows no curved monitors says so.
    let flat = Scene {
        flags: scene::flags::FOLLOW,
        ..sample_scene()
    };
    let (_dir, pc, _keys, _headset) = editor("editor-flat", flat);
    refused(&ctl_json(&pc, "curve gentle"), "Unsupported");
}

/// A monitor of another PC is placed the same way: by its PC's number in the headset.
#[test]
fn a_monitor_of_another_pc_is_placed_too() {
    let (_dir, pc, _keys, _headset) = editor("editor-other", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    done(&ctl_json(&pc, "place 1 30 5 pc 1"));
    let scene = wait_scene(&bus, "the other PC's monitor moved", |s| {
        s.others[0].monitor.yaw == 30.0
    });
    assert_eq!(scene.others[0].monitor.pitch, 5.0);
    assert_eq!(scene.monitors[0].yaw, -15.0, "this PC's monitor 1 stays");
    refused(&ctl_json(&pc, "place 1 30 5 pc 7"), "UnknownDisplay");
}

/// The headset leaves before it answers: `Disconnected`, and the state keeps the last
/// arrangement it said, not live, until the headset comes back with its own.
#[test]
fn a_headset_that_leaves_before_it_answers() {
    let (_dir, pc, mut keys, mut headset) = editor("editor-left", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    done(&ctl_json(&pc, "place 1 -25 0"));
    wait_scene(&bus, "the placement", |s| s.seq == 1);
    headset.stop_answering();
    let result = std::thread::scope(|s| {
        let asked = s.spawn(|| ctl_json(&pc, "place 1 -35 0"));
        headset
            .wait(SOON, "the unanswered command", |v| v.commands.len() == 2)
            .unwrap();
        headset.disconnect();
        asked.join().unwrap()
    });
    refused(&result, "Disconnected");
    let scene = wait_scene(&bus, "the last arrangement, not live", |s| !s.live);
    assert_eq!(scene.seq, 1, "what it said last");
    assert_eq!(scene.monitors[0].yaw, -25.0);
    // Without a headset the editor's requests have nowhere to go (exit code 2, as for
    // any command for the headset).
    let none = ctl_json(&pc, "place 1 -35 0");
    assert_eq!(none.code, 2, "{none:?}");
    assert_eq!(none.json()["error"], "NotConnected");
    // The headset comes back with its own: live again. Its numbers start again at 0, but
    // the PC's go on above the last it showed, so a client's `seen` is never taken for
    // another scene.
    let _back = connect_with(&pc, &mut keys, sample_scene());
    let scene = wait_scene(&bus, "the headset's own arrangement", |s| s.live);
    assert_eq!((scene.seq, scene.monitors[0].yaw), (2, -15.0));
    refused(&ctl_json(&pc, "place 1 10 0 seen 1"), "Stale");
    refused(&ctl_json(&pc, "place 1 10 0 seen 0"), "Stale");
    done(&ctl_json(&pc, "place 1 10 0 seen 2"));
    let scene = wait_scene(&bus, "the placement", |s| s.seq == 3);
    assert_eq!(scene.monitors[0].yaw, 10.0);
    // A number the headset never said is its own refusal.
    refused(&ctl_json(&pc, "place 1 10 0 seen 99"), "BadArgument");
}

/// Another headset becoming the main one is numbered above the one before, and what a
/// client saw of the first is `Stale`; a guest's scene is not shown meanwhile.
#[test]
fn a_scene_number_never_goes_back() {
    let dir = TestDir::new("editor-numbers");
    dir.save_monitors(TWO_MONITORS);
    let mut first_keys = dir.pair();
    let mut second_keys = dir.pair_headset("second-headset");
    let options = Options {
        headsets: 2,
        ..Options::default()
    };
    let pc = Pc::start(&dir, &options);
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    let mut second_scene = sample_scene();
    second_scene.spots[0].yaw = 2_500;
    let first = connect_with(&pc, &mut first_keys, sample_scene());
    let second = connect_with(&pc, &mut second_keys, second_scene.clone());
    done(&ctl_json(&pc, "place 1 -20 0"));
    done(&ctl_json(&pc, "place 1 -21 0"));
    let scene = wait_scene(&bus, "two placements", |s| s.seq == 2);
    assert_eq!(
        scene.monitors[0].yaw, -21.0,
        "the main headset's, not the guest's"
    );
    // The main headset leaves: the guest is the main one now, its own arrangement above
    // the first's last (2).
    first.disconnect();
    let scene = wait_scene(&bus, "the second headset's arrangement", |s| {
        s.live && s.monitors[0].yaw == 25.0
    });
    assert_eq!(scene.seq, 3, "above the first's last, 2");
    refused(&ctl_json(&pc, "place 1 10 0 seen 2"), "Stale");
    refused(&ctl_json(&pc, "place 1 10 0 seen 0"), "Stale");
    done(&ctl_json(&pc, "place 1 10 0 seen 3"));
    wait_scene(&bus, "the placement", |s| s.seq == 4);
    // It goes and comes back: above again.
    second.disconnect();
    let scene = wait_scene(&bus, "the last arrangement", |s| !s.live);
    assert_eq!((scene.seq, scene.monitors[0].yaw), (4, 10.0));
    let _back = connect_with(&pc, &mut second_keys, second_scene);
    let scene = wait_scene(&bus, "the arrangement of the headset back", |s| s.live);
    assert_eq!(scene.seq, 5);
    refused(&ctl_json(&pc, "place 1 12 0 seen 4"), "Stale");
    done(&ctl_json(&pc, "place 1 12 0 seen 5"));
}

/// A main headset that shows no arrangement has none in the state while it is there,
/// and leaving does not wipe the last one an earlier headset said.
#[test]
fn a_headset_without_a_scene_leaves_the_last_one_kept() {
    let (_dir, pc, mut keys, headset) = editor("editor-kept", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    done(&ctl_json(&pc, "place 1 -25 0"));
    wait_scene(&bus, "the placement", |s| s.seq == 1);
    headset.disconnect();
    wait_scene(&bus, "the last arrangement, not live", |s| !s.live);
    // One that tells nothing of its arrangement takes its place, and goes.
    let mut plain = connect(&pc, &mut keys);
    plain
        .wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    assert_eq!(get_state(&bus).1.scene, None, "nothing of its own to show");
    plain.disconnect();
    let scene = wait_scene(&bus, "the arrangement kept", |_| true);
    assert_eq!(
        (scene.live, scene.seq, scene.monitors[0].yaw),
        (false, 1, -25.0)
    );
}

/// A guest headset is someone else's: its arrangement is not shown and the editor's
/// requests are refused; a headset that does not show its arrangement to the PC gets no
/// command, and the state has no scene.
#[test]
fn only_the_main_headset_that_shows_its_arrangement() {
    let dir = TestDir::new("editor-guest");
    dir.save_monitors(TWO_MONITORS);
    let mut keys = dir.pair();
    let key = prostir_proto::secure::to_hex(&keys.identity.public);
    dir.save_settings("");
    dir.add_to_headsets(&format!("access {key} guest input\n"));
    let pc = Pc::start(&dir, &Options::default());
    let state = FakeHeadset::state_with_scene(sample_scene());
    let mut guest = FakeHeadset::connect_saying(pc.addr, &mut keys, &state).unwrap();
    guest
        .wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    refused(&ctl_json(&pc, "place 1 10 0"), "NotAllowed");
    refused(&ctl_json(&pc, "curve flat"), "NotAllowed");
    refused(&ctl_json(&pc, "distance 2"), "NotAllowed");
    guest
        .take_for(std::time::Duration::from_millis(300))
        .unwrap();
    assert!(guest.view().commands.is_empty(), "no command reached it");
    assert_eq!(
        get_state(&bus).1.scene,
        None,
        "a guest's arrangement is not shown"
    );
    guest.disconnect();

    // The main headset, one that tells nothing of its arrangement.
    let dir = TestDir::new("editor-unsupported");
    dir.save_monitors(TWO_MONITORS);
    let mut keys = dir.pair();
    let pc = Pc::start(&dir, &Options::default());
    let mut headset = connect(&pc, &mut keys);
    headset
        .wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    for line in [
        "place 1 10 0",
        "place 1 distance 1.2",
        "curve flat",
        "distance 2",
    ] {
        refused(&ctl_json(&pc, line), "Unsupported");
    }
    // Arguments that are wrong are said so first.
    refused(&ctl_json(&pc, "place 1 200 0"), "BadArgument");
    headset
        .take_for(std::time::Duration::from_millis(300))
        .unwrap();
    assert!(headset.view().commands.is_empty(), "nothing was sent to it");
    let bus = bus_of(&pc).unwrap();
    assert_eq!(get_state(&bus).1.scene, None);
}

/// What the PC refuses itself, before anything goes to the headset: an angle out of
/// range, one angle alone, a length that is no length; and what a script may leave out.
#[test]
fn what_is_wrong_is_refused_at_the_pc() {
    let (_dir, pc, _keys, mut headset) = editor("editor-bad", sample_scene());
    let Some(bus) = bus_of(&pc) else {
        return;
    };
    refused(&ctl_json(&pc, "place 1 181 0"), "BadArgument");
    refused(&ctl_json(&pc, "place 1 0 -91"), "BadArgument");
    refused(&ctl_json(&pc, "place 1 10 0 distance 0"), "BadArgument");
    refused(&ctl_json(&pc, "distance 0"), "BadArgument");
    refused(&ctl_json(&pc, "distance 100000"), "BadArgument");
    // The headset's own limits (0.35 to 6 m) are the PC's too: it does not ask for more.
    refused(&ctl_json(&pc, "distance 0.3"), "BadArgument");
    refused(&ctl_json(&pc, "distance 6.5"), "BadArgument");
    // A placement that changes nothing is no placement.
    let nothing = r#"{"request":"place_around","id":1}"#;
    let answer = crate::api::call(&bus, "Call", &(nothing,)).unwrap_err();
    assert_eq!(crate::api::error_name(&answer), "BadArgument");
    // `prostir ctl` needs both angles; the API says it as well.
    let one = r#"{"request":"place_around","id":1,"yaw":10}"#;
    let (_, state) = get_state(&bus);
    assert!(state.scene.is_some());
    let answer = crate::api::call(&bus, "Call", &(one,)).unwrap_err();
    assert_eq!(crate::api::error_name(&answer), "BadArgument");
    let wrong = r#"{"request":"curve","curve":"wavy"}"#;
    let answer = crate::api::call(&bus, "Call", &(wrong,)).unwrap_err();
    assert_eq!(crate::api::error_name(&answer), "BadArgument");
    headset
        .take_for(std::time::Duration::from_millis(300))
        .unwrap();
    assert!(headset.view().commands.is_empty(), "nothing was sent");
    // The edges of what it takes go through.
    done(&ctl_json(&pc, "place 1 180 90"));
    done(&ctl_json(&pc, "place 1 -180 -90"));
}

/// Each `ctl` command is one command of the headset, and the commands there were before
/// are the same as ever.
#[test]
fn ctl_commands_are_the_same_commands() {
    let (_dir, pc, _keys, mut headset) = editor("editor-ctl", sample_scene());
    let Some(_bus) = bus_of(&pc) else {
        return;
    };
    for line in [
        "recenter",
        "lineup",
        "reset",
        "preset 1",
        "cinema off",
        "follow off",
        "lock on",
        "curve flat",
        "distance 1.4",
        "place 1 -20 5 pc 1 seen 0 distance 1.5 width 1.2",
        "place 2 distance 1.2",
        "place 2 width 0.9",
    ] {
        done(&ctl_json(&pc, line));
    }
    headset
        .wait(SOON, "the commands", |v| v.commands.len() == 12)
        .unwrap();
    let place = |pc, id, seen, at: Option<(i32, i32)>, distance, width| {
        Asked::Known(Command::Place {
            pc,
            id: DisplayId(id),
            seen,
            at: at.map(|(yaw, pitch)| Angles { yaw, pitch }),
            distance,
            width,
            preview: false,
        })
    };
    assert_eq!(
        headset.view().commands,
        [
            Asked::Known(Command::Recenter),
            Asked::Known(Command::LineUp),
            Asked::Known(Command::ResetArrangement),
            Asked::Known(Command::Preset { preset: 1 }),
            Asked::Known(Command::Cinema { on: false }),
            Asked::Known(Command::Follow { on: false }),
            Asked::Known(Command::Lock { on: true }),
            Asked::Known(Command::Curve { curve: 0 }),
            Asked::Known(Command::Radius { radius: 1400 }),
            place(1, 1, 0, Some((-2000, 500)), Some(1500), Some(1200)),
            // With no scene named, the newest the PC had: the headset said one for each
            // of the six changes before, and one for this one.
            place(0, 2, 7, None, Some(1200), None),
            place(0, 2, 8, None, None, Some(900)),
        ]
    );
}
