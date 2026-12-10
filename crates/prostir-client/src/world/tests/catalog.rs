//! Scenarios of what the room keeps of the PCs and their streams: sessions beginning and
//! ending, the lists of displays, and the desktop each PC is told. They follow
//! `world/catalog.rs`.

use super::*;

/// Scenario 1. Three monitors of a PC come to the places `layout.txt` has for them, and
/// the PC hears of their rows once they have stood for 0.8 s; never while a monitor is
/// in a hand.
#[test]
fn connecting_puts_monitors_where_the_file_says() {
    // A desk kept by hand: the right monitor raised a little.
    let mut was = Desk::default();
    let mut laid = layout::arrange(
        Preset::Arc,
        &[(k(1), 2560, 1440), (k(2), 2560, 1440), (k(3), 2560, 1440)],
        None,
        &[],
        None,
    );
    laid.get_mut(&k(3)).unwrap().position.y += 0.05;
    let sizes = laid.keys().map(|k| (*k, QHD)).collect();
    was.keep(
        laid.clone(),
        &sizes,
        ((Vec3::ZERO, 0.0), layout::RADIUS, 0.0),
        false,
    );
    let mut text = String::new();
    was.write_text(&mut text);

    let mut sim = Sim::new(Some(&text));
    // Let go anywhere, a monitor stays there (the magnet has scenarios of its own).
    sim.s.magnet = false;
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
        // Nothing told while they arrive one by one.
        sim.after(100);
    }
    assert!(same_places(&sim.places(), &laid), "as the file says");
    assert!(
        sim.arranged.is_empty(),
        "not before they stood for a moment"
    );
    sim.after(500);
    assert!(sim.arranged.is_empty());
    sim.after(400);
    assert_eq!(sim.arranged.len(), 1, "told once they stood");
    let ids: Vec<u32> = sim.arranged[0]
        .iter()
        .flat_map(Row::ids)
        .map(|id| id.0)
        .collect();
    assert_eq!(ids, [1, 2, 3]);

    // In a hand, a monitor goes up and down for two seconds: nothing is told.
    sim.arranged.clear();
    let start = sim.world.hold_any(Thing::Display(k(2)), &sim.s).unwrap();
    for i in 0..200 {
        let mut p = sim.world.place(Thing::Display(k(2))).unwrap();
        p.position.y = start.position.y + 0.6 * m::sin((i as f32) * 0.05);
        sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
        sim.after(11);
    }
    assert!(sim.arranged.is_empty(), "never while it is held");
    // Let go well above the others: told once it stood.
    let mut p = sim.world.place(Thing::Display(k(2))).unwrap();
    p.position.y = start.position.y + 0.9;
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
    sim.after(700);
    assert!(sim.arranged.is_empty());
    sim.after(200);
    assert_eq!(sim.arranged.len(), 1);
    assert_eq!(sim.arranged[0].len(), 2, "it is a row of its own now");
}

/// Scenario 5. The PC goes away and comes back: the places stay, and the same
/// numbers come back to them. In a session, a monitor gone from the list loses its
/// place; a display of the PC itself keeps it.
#[test]
fn a_disconnect_keeps_the_places() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let mut list = three();
    list.push(laptop(9));
    sim.list(list.clone());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.stream(9, (2880, 1800));
    sim.settled();
    assert!(
        sim.world.placement(k(9)).is_some(),
        "the laptop screen is placed"
    );
    let before = sim.places();

    sim.world.disconnected(sim.pc);
    for n in [1, 2, 3, 9] {
        sim.world.stream_ended(k(n));
    }
    sim.settled();
    assert!(same_places(&sim.places(), &before), "kept while away");

    sim.connect(PC);
    sim.list(list);
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.stream(9, (2880, 1800));
    sim.settled();
    assert!(same_places(&sim.places(), &before), "the same places again");

    // Monitor 2 removed, the laptop screen gone from the list too.
    let gone = sim.list(vec![monitor(1, QHD), monitor(3, QHD)]);
    assert_eq!(gone, [k(2)], "a display of the PC itself is not gone");
    assert!(sim.world.placement(k(2)).is_none());
    assert!(
        !sim.world
            .desk()
            .arrangement()
            .placements
            .contains_key(&k(2))
    );
    assert!(near(&sim.place(k(9)), &before[&k(9)]), "it keeps its place");
    assert!(near(&sim.place(k(1)), &before[&k(1)]));
}

/// Scenario 13. Two PCs with a display of the same number: two displays, each with a
/// place of its own, and moving one leaves the other.
#[test]
fn two_pcs_with_one_number_have_two_places() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    let first = sim.place(k(1));
    sim.world.disconnected(sim.pc);
    sim.world.stream_ended(k(1));

    let theirs = DisplayKey::new(OTHER_PC, DisplayId(1));
    sim.connect(OTHER_PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    assert!(sim.world.placement(theirs).is_some());
    assert!(near(&sim.place(k(1)), &first), "the first PC's kept");
    let mut p = sim.place(theirs);
    p.position.x += 0.8;
    sim.world.hold_any(Thing::Display(theirs), &sim.s);
    sim.world
        .drag(&sim.s, Thing::Display(theirs), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(theirs), &sim.s, sim.now);
    assert!(near(&sim.place(theirs), &p));
    assert!(near(&sim.place(k(1)), &first), "not moved with it");
    let kept = &sim.world.desk().arrangement().placements;
    assert!(
        kept.contains_key(&k(1)) && kept.contains_key(&theirs),
        "both kept"
    );
}

/// Scenario 14 (step 7 note, 10.1), the world's part: two PCs in a session at once each
/// have their own list and are told the rows of their own displays only; one ending
/// leaves the other's list as it is.
#[test]
fn two_pcs_at_once_keep_their_own_desktops() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.connect(OTHER_PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    assert_eq!(
        sim.world.pc(),
        Some(PC),
        "the first PC in a session is the main one"
    );
    let mut told = sim.told.clone();
    told.sort();
    told.dedup();
    assert_eq!(told, [PC, OTHER_PC], "each PC told its desktop");
    let theirs = DisplayKey::new(OTHER_PC, DisplayId(1));
    // Each PC's monitors in its own order (the desktop it was told), by PC.
    let all: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();
    assert_eq!(all.len(), 3);
    assert!(
        all[..2].contains(&k(1)) && all[..2].contains(&k(2)),
        "{all:?}"
    );
    assert_eq!(all[2], theirs);
    // The second ends: the first's displays stay listed and placed.
    sim.world.disconnected(OTHER_PC);
    sim.world.stream_ended(theirs);
    assert_eq!(sim.world.pc(), Some(PC));
    sim.pc = PC;
    let gone = sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    assert!(gone.is_empty(), "{gone:?}");
    assert!(sim.world.placement(theirs).is_some(), "its place kept");
    let all: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();
    assert!(all.len() == 2 && all.iter().all(|m| m.pc == PC), "{all:?}");
}

/// Scenario 16 (step 7 note, 10.1), the world's part: the desktop's arrangement is told
/// once it stood, also with no frame drawn (the headset off the head): the passes of
/// the main loop without frames settle it.
#[test]
fn the_desktop_is_told_without_frames() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    let mut told = None;
    for _ in 0..20 {
        sim.now += Duration::from_millis(100);
        sim.world.settle(&sim.s, sim.now);
        if let Some(t) = sim.world.take_arrange() {
            told = Some(t);
            break;
        }
    }
    let (pc, _, rows) = told.expect("told without a frame");
    assert_eq!(pc, PC);
    assert_eq!(rows.iter().map(|r| r.entries.len()).sum::<usize>(), 3);
}

/// A PC forgotten: the places of its displays go, from the desk arrangement too, and
/// so does cinema's pick of one of them; another PC's stay.
#[test]
fn forgetting_a_pc_forgets_its_places() {
    let mut sim = Sim::at_desk();
    let theirs = DisplayKey::new(OTHER_PC, DisplayId(1));
    let p = sim.place(k(1));
    sim.world.placements.insert(theirs, p);
    sim.world.save_layout();
    sim.world.pick_cinema(k(2), &sim.s, sim.now);
    sim.world.take_saves();
    sim.world.forget_pc(PC);
    assert!(sim.world.take_saves().has(File::Desk));
    assert_eq!(
        sim.world.placements.keys().copied().collect::<Vec<_>>(),
        [theirs]
    );
    let desk = sim.world.desk();
    assert_eq!(
        desk.arrangement()
            .placements
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [theirs]
    );
    assert_eq!(desk.cinema(), None);
}

/// A monitor that could not start and never had a place (it stays in the list,
/// failed) does not hold the desktop up: a monitor moved by hand is still told.
#[test]
fn a_failed_monitor_never_placed_does_not_hold_the_desktop_up() {
    let mut sim = Sim::new(None);
    sim.s.magnet = false;
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    sim.list(vec![
        monitor(1, QHD),
        monitor(2, QHD),
        failed(monitor(3, QHD)),
    ]);
    sim.settled();
    sim.arranged.clear();
    // Monitor 2 put well above monitor 1, by hand.
    let mut p = sim.place(k(1));
    p.position.y += 1.0;
    sim.world.hold_any(Thing::Display(k(2)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
    sim.settled();
    assert!(sim.world.placement(k(3)).is_none(), "never placed");
    let told = sim.arranged.last().map(|r| row_ids(r));
    assert_eq!(told, Some(vec![vec![2], vec![1]]), "the PC is told");
}

/// A monitor the PC paused (its lock screen) keeps its place and stream, and says
/// why until the PC lists it running again.
#[test]
fn a_paused_monitor_keeps_its_place_and_says_why() {
    use prostir_proto::state::ErrorCode;
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    let before = sim.place(k(2));
    let paused = Display {
        state: DisplayState::Paused {
            error: ErrorCode::LOCKED,
        },
        ..monitor(2, QHD)
    };
    assert!(
        sim.list(vec![monitor(1, QHD), paused]).is_empty(),
        "none gone"
    );
    sim.settled();
    assert_eq!(sim.world.paused(k(2)), Some(ErrorCode::LOCKED));
    assert_eq!(sim.world.paused(k(1)), None);
    assert_eq!(sim.place(k(2)).position, before.position, "in its place");
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    assert_eq!(sim.world.paused(k(2)), None);
}

/// Two monitors side by side, the right one raised by hand, a step at a time, until it
/// shares only a third of its height with the other: still one row, as the PC has it
/// (a monitor leaves its row only once clearly moved out of it). The rows the PC was
/// told, top to bottom.
fn raised_beside() -> (Sim, Vec<Vec<u32>>) {
    let mut sim = Sim::new(None);
    sim.s.magnet = false;
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    let h = sim.world.height_of(k(2));
    for _ in 0..13 {
        let mut p = sim.place(k(2));
        p.position.y += h * 0.05;
        sim.world.hold_any(Thing::Display(k(2)), &sim.s);
        sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
        sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
        sim.settled();
    }
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows.len(), 1, "one row: {rows:?}");
    (sim, rows)
}

/// The link drops and comes back with nothing moved: the PC is told its desktop again,
/// the same rows (they are kept, as those it had, through the reconnect).
#[test]
fn a_reconnect_keeps_the_rows() {
    let (mut sim, rows) = raised_beside();
    let places = sim.places();
    sim.world.disconnected(PC);
    sim.world.stream_ended(k(1));
    sim.world.stream_ended(k(2));
    sim.arranged.clear();
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    assert!(same_places(&sim.places(), &places), "nothing moved");
    let told = sim.arranged.last().map(|r| row_ids(r));
    assert_eq!(told, Some(rows), "told again, the same rows");
}

/// The app starts again with what `layout.txt` keeps: the PC is told the rows it had.
#[test]
fn a_restart_keeps_the_rows() {
    let (sim, rows) = raised_beside();
    let mut text = String::new();
    sim.world.desk().write_text(&mut text);
    let mut again = Sim::new(Some(&text));
    again.connect(PC);
    again.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    again.stream(1, QHD);
    again.stream(2, QHD);
    again.settled();
    assert!(
        same_places(&again.places(), &sim.places()),
        "where they were"
    );
    let told = again.arranged.last().map(|r| row_ids(r));
    assert_eq!(told, Some(rows), "the same rows");
}

/// Display `d` at `x, y` on the PC's desktop, its own size there.
fn on_desk(d: Display, x: i32, y: i32, (w, h): (u32, u32)) -> Display {
    Display {
        desk: Some(prostir_proto::state::DeskRect { x, y, w, h }),
        ..d
    }
}

/// The three of [`at_desk`](Sim::at_desk) as a PC that laid them out its own way says
/// they are: 3 left of 1 and 2, at 150 % (1707x960 logical pixels each).
fn three_on_desk() -> Vec<Display> {
    let size = (1707, 960);
    vec![
        on_desk(monitor(1, QHD), 1707, 0, size),
        on_desk(monitor(2, QHD), 3414, 0, size),
        on_desk(monitor(3, QHD), 0, 0, size),
    ]
}

/// Where monitor `n` is on the map in the menu.
fn on_the_map(sim: &Sim, n: u32) -> Option<[f32; 4]> {
    sim.world.map_spots().and_then(|m| m.spot(k(n)))
}

/// The PC alone says where the monitors are on its desktop: the map in the menu shows
/// its `desk`s once they answer the newest `Arrange` sent to it, also where the PC laid
/// them out otherwise than the headset's plan (it once showed the headset's own plan
/// always, which the PC was only trusted to make the same). The headset's plan shows
/// only as a preview: before the answer, and while a changed arrangement waits to be
/// sent.
#[test]
fn the_map_shows_the_pcs_desktop_once_it_answers() {
    let mut sim = Sim::at_desk();
    assert_eq!(sim.seqs, [1], "the arrangement told once");
    let preview = on_the_map(&sim, 3).expect("on the map");
    // The PC's desktop, answering an older `Arrange`: the preview stays.
    sim.list_answering(three_on_desk(), 0);
    assert_eq!(on_the_map(&sim, 3), Some(preview));
    // Answering this one: the PC's desktop, in its own pixels, up positive.
    sim.list_answering(three_on_desk(), 1);
    assert_eq!(on_the_map(&sim, 3), Some([853.5, -480.0, 853.5, 480.0]));
    assert_eq!(on_the_map(&sim, 1), Some([2560.5, -480.0, 853.5, 480.0]));
    // Monitor 3 raised on purpose: its plan shows as soon as it stands, before it is
    // sent...
    sim.s.magnet = false;
    let thing = Thing::Display(k(3));
    let mut p = sim.world.hold_any(thing, &sim.s).expect("taken");
    p.position.y += 0.25;
    sim.world.drag(&sim.s, thing, p, sim.head.0);
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.after(100);
    assert!(sim.seqs.len() == 1, "not told yet");
    let raised = on_the_map(&sim, 3).expect("on the map");
    let above = |sim: &Sim| {
        on_the_map(sim, 3).expect("on the map")[1] - on_the_map(sim, 1).expect("on the map")[1]
    };
    assert!(above(&sim) > 400.0, "raised: {}", above(&sim));
    // ...and once sent, until the PC answers it.
    sim.after(2000);
    assert_eq!(sim.seqs, [1, 2]);
    assert_eq!(on_the_map(&sim, 3), Some(raised));
    sim.list_answering(three_on_desk(), 2);
    assert_eq!(on_the_map(&sim, 3), Some([853.5, -480.0, 853.5, 480.0]));
    // An answer with none of them on the desktop (a PC whose desktop has not laid them
    // out): the preview.
    sim.list_answering(three(), 2);
    assert_eq!(on_the_map(&sim, 3), Some(raised));
    // A new session counts its `Arrange`s from 1 again.
    sim.world.disconnected(PC);
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.settled();
    assert_eq!(sim.seqs.last(), Some(&1));
}

/// The headset sends its plan as made from what is seen, every time it changes: a
/// hand's tremor is the PC's to ignore, where the desktop is laid out (it once kept its
/// own last plan through a nudge and sent nothing, so the two sides each decided).
#[test]
fn a_nudge_is_sent_as_the_plan_made_afresh() {
    let mut sim = Sim::at_desk();
    sim.s.magnet = false;
    // Monitor 3 a quarter of a metre higher than its neighbours, on purpose.
    lifted_by_hand(&mut sim, k(3), 0.25);
    assert_eq!(sim.seqs, [1, 2]);
    // How far 3 stands under 1, as sent.
    let middle = |rows: &[Row]| {
        let of = |n| {
            rows.iter()
                .flat_map(|r| &r.entries)
                .find(|e| e.id == DisplayId(n))
                .and_then(|e| e.middle)
                .expect("placed")
        };
        of(3) - of(1)
    };
    let before = middle(&sim.arranged[1]);
    // A centimetre more.
    lifted_by_hand(&mut sim, k(3), 0.01);
    assert_eq!(sim.seqs, [1, 2, 3], "the nudge is told");
    let after = middle(&sim.arranged[2]);
    assert!(after < before, "higher: {after} against {before}");
}

/// While a changed arrangement is held back (a monitor the PC listed has no place
/// yet), the map shows it as the user moved it, not the PC's desktop of the one before.
#[test]
fn the_map_shows_an_arrangement_held_back() {
    let mut sim = Sim::at_desk();
    sim.list_answering(three_on_desk(), 1);
    let pc = [853.5, -480.0, 853.5, 480.0];
    assert_eq!(on_the_map(&sim, 3), Some(pc));
    // A fourth monitor listed, not streaming yet: nothing is sent until it has a place.
    let mut four = three_on_desk();
    four.push(monitor(4, QHD));
    sim.list_answering(four, 1);
    sim.s.magnet = false;
    lifted_by_hand(&mut sim, k(3), 0.25);
    assert_eq!(sim.seqs, [1], "held back");
    let shown = on_the_map(&sim, 3).expect("on the map");
    assert_ne!(shown, pc, "the PC's desktop of the arrangement before");
    assert!(
        shown[1] > on_the_map(&sim, 1).expect("on the map")[1],
        "raised: {shown:?}"
    );
}

/// A monitor that comes back (its PC's session begins again) is drawn at its place from
/// the first frame, also where that place changed while it was away. Before, the spot
/// where it was drawn was kept while it was away and eased toward its place unseen, so
/// one back soon after its place changed eased in from that stale spot, and one back
/// later did not.
#[test]
fn a_monitor_that_comes_back_is_drawn_at_its_place() {
    for away_a_while in [false, true] {
        let mut sim = Sim::at_desk();
        sim.world.disconnected(PC);
        let mut p = sim.place(k(1));
        p.position += Vec3::new(0.0, 0.3, 0.0);
        sim.world.placements.insert(k(1), p);
        if away_a_while {
            sim.after(1000);
        }
        sim.connect(PC);
        sim.list(three());
        sim.stream(1, QHD);
        assert!(
            near(&sim.drawn(k(1)), &sim.place(k(1))),
            "away a while: {away_a_while}"
        );
    }
}
