//! Scenarios of what the hands do with the room: taking, carrying, resizing and letting
//! go of monitors and the groups that go along with one. The three sections follow
//! `world/grabs/hold.rs`, `resize.rs` and `release.rs`; a scenario that spans topics is
//! in the one it mainly checks.

use super::*;

// ---- Holding and carrying ----

/// Scenario 17. A monitor moved by a hand is drawn at its new place in the same pass
/// (no frame behind the hand), over the others; and one taken on its way goes on from
/// where it is drawn, not from where it was going.
#[test]
fn a_drag_is_drawn_in_the_same_pass() {
    let mut sim = Sim::at_desk();
    sim.world.hold_any(Thing::Display(k(2)), &sim.s);
    let mut p = sim.place(k(2));
    p.position += Vec3::new(0.0, 0.25, 0.1);
    p.rotation = layout::facing(p.position, sim.head.0);
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
    sim.world.animate(&sim.s, 0.011);
    assert!(
        near(&sim.drawn(k(2)), &p),
        "drawn where the hand put it, this pass"
    );
    let order = sim.world.order_drawing(sim.head.0, |_| false);
    assert_eq!(order.last().map(|o| o.1), Some(k(2)), "over the others");
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);

    // Swapped, and taken on the way.
    sim.settled();
    sim.world.swap(&sim.s, k(1), 1);
    sim.after(30);
    let drawn = sim.drawn(k(1));
    assert!(!near(&drawn, &sim.place(k(1))), "still on its way");
    let at = sim.world.hold_any(Thing::Display(k(1)), &sim.s).unwrap();
    assert!(near(&at, &drawn), "taken where it is drawn");
    assert!(near(&sim.place(k(1)), &drawn), "and goes on from there");
    sim.after(11);
    assert!(near(&sim.drawn(k(1)), &drawn), "it does not jump");
}

/// With "All together", a monitor taken on its way takes the others along from
/// where they are drawn too: none of them jumps to where it was going.
#[test]
fn moving_all_from_the_way_nothing_jumps() {
    let mut sim = Sim::at_desk();
    sim.s.drag = Drag::All;
    let (one, other) = (sim.world.monitors()[0].0, sim.world.monitors()[1].0);
    sim.world.swap(&sim.s, one, 1);
    sim.after(30);
    let drawn: BTreeMap<DisplayKey, Placement> = sim
        .world
        .monitors()
        .iter()
        .map(|m| (m.0, sim.drawn(m.0)))
        .collect();
    assert!(!near(&drawn[&other], &sim.place(other)), "on its way too");
    sim.world.hold_any(Thing::Display(one), &sim.s);
    for (k, p) in &drawn {
        assert!(
            near(&sim.place(*k), p),
            "{k}: goes on from where it is drawn"
        );
    }
    // Moved a little: all go along, from where they were seen.
    let mut p = sim.place(one);
    p.position.y += 0.1;
    sim.world.drag(&sim.s, Thing::Display(one), p, sim.head.0);
    sim.world.animate(&sim.s, 0.011);
    for (k, was) in &drawn {
        let now = sim.drawn(*k);
        assert!(
            (now.position - was.position - Vec3::new(0.0, 0.1, 0.0)).length() < 1e-4,
            "{k} moved with it, and only that"
        );
    }
}

/// The monitors glued to `id` (step 8.5), `id` first.
fn group_of(sim: &mut Sim, id: DisplayKey) -> Vec<DisplayKey> {
    let mut out = Vec::new();
    let w = &mut sim.world;
    layout::glued_group(
        &w.placements,
        &w.sizes,
        w.center.0,
        id,
        &mut w.stick,
        &mut out,
    );
    out
}

/// A row laid out is one group (step 8.5). Its anchor, the PC's main display, carries
/// it: turned round the eye, every one of it goes along as the eye saw it, and let go
/// the row is one group still. Another monitor of the row goes alone, out of the group,
/// and let go back next to it, it sticks to it again.
#[test]
fn the_anchor_carries_its_group() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    assert_eq!(all.len(), 3, "the row is one group: {all:?}");
    let was = sim.places();
    // The main display, else the one nearest the middle.
    let primary = sim.world.anchor_of(&all).expect("an anchor");
    sim.world
        .hold_any(Thing::Display(primary), &sim.s)
        .expect("taken");
    for step in 1..=10 {
        let to = turned(&was[&primary], eye, 0.03 * step as f32);
        sim.world.drag(&sim.s, Thing::Display(primary), to, eye);
    }
    sim.world
        .let_go_of(Thing::Display(primary), &sim.s, sim.now);
    for (id, p) in &was {
        let want = turned(p, eye, 0.3);
        let now = sim.place(*id);
        assert!(
            now.position.distance(want.position) < 1e-3,
            "{id:?} went along: {now:?}, not {want:?}"
        );
    }
    assert_eq!(group_of(&mut sim, k(1)).len(), 3, "glued still");

    // Another monitor of the row goes alone.
    let other = *all.iter().find(|id| **id != primary).unwrap();
    let before = sim.places();
    sim.world
        .hold_any(Thing::Display(other), &sim.s)
        .expect("taken");
    let mut away = before[&other];
    away.position.y += 1.2;
    sim.world.drag(&sim.s, Thing::Display(other), away, eye);
    for (id, p) in &before {
        if *id != other {
            assert!(near(&sim.place(*id), p), "{id:?} stays");
        }
    }
    sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now);
    assert!(
        !group_of(&mut sim, primary).contains(&other),
        "out of the group"
    );
    // Back almost where it was: it sticks again.
    sim.world
        .hold_any(Thing::Display(other), &sim.s)
        .expect("taken");
    let mut back = before[&other];
    back.position += back.rotation * Vec3::new(0.03, 0.01, 0.0);
    sim.world.drag(&sim.s, Thing::Display(other), back, eye);
    assert!(sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now));
    assert!(group_of(&mut sim, primary).contains(&other), "glued again");
}

/// The other hand takes a monitor of the group the first one carries: it comes out of
/// the group and stays in that hand; with "move all together" or the magnet off, a
/// monitor carries no group (the first all, the second only itself).
#[test]
fn the_other_hand_pulls_one_out_of_the_group() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    let primary = sim.world.anchor_of(&all).unwrap();
    let was = sim.places();
    sim.world.hold_any(Thing::Display(primary), &sim.s).unwrap();
    let other = *was.keys().find(|id| **id != primary).unwrap();
    sim.world.hold_any(Thing::Display(other), &sim.s).unwrap();
    let to = turned(&was[&primary], eye, 0.2);
    sim.world.drag(&sim.s, Thing::Display(primary), to, eye);
    assert!(near(&sim.place(other), &was[&other]), "in the other hand");
    let third = *was
        .keys()
        .find(|id| **id != primary && **id != other)
        .unwrap();
    assert!(
        sim.place(third).position.distance(was[&third].position) > 0.1,
        "the rest went along"
    );
    sim.world.cancel_holds(&sim.s);

    // No group is carried with the magnet off, with all together, or with one monitor.
    for (drag, magnet) in [
        (Drag::Row, false),
        (Drag::All, true),
        (Drag::One, true),
        (Drag::One, false),
    ] {
        let mut sim = Sim::at_desk();
        sim.s.drag = drag;
        sim.s.magnet = magnet;
        sim.world.hold_any(Thing::Display(primary), &sim.s).unwrap();
        assert!(sim.world.grabs.iter().all(|g| g.group.is_empty()));
    }
}

/// A group carried never takes one of it into a monitor outside it: where one would
/// go through it, the group stays where it was (step 8.5).
#[test]
fn a_group_carried_goes_into_no_other_monitor() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    let anchor = sim.world.anchor_of(&all).unwrap();
    let others: Vec<DisplayKey> = all.iter().copied().filter(|id| *id != anchor).collect();
    let (out, under) = (others[0], others[1]);
    // One of the row taken out of it, a metre over another of it: where that one goes
    // when the row is carried up.
    let mut lifted = sim.place(under);
    lifted.position.y += 1.0;
    sim.world.placements.insert(out, lifted);
    sim.settled();
    let was = sim.places();
    sim.world.hold_any(Thing::Display(anchor), &sim.s).unwrap();
    let carried: Vec<DisplayKey> = sim
        .world
        .grabs
        .iter()
        .flat_map(|g| &g.group)
        .copied()
        .collect();
    assert!(carried.contains(&under) && !carried.contains(&out));
    let mut p = was[&anchor];
    for _ in 0..20 {
        p.position.y += 0.05;
        sim.world.drag(&sim.s, Thing::Display(anchor), p, eye);
    }
    sim.world.let_go_of(Thing::Display(anchor), &sim.s, sim.now);
    let o = sim.place(out);
    let h = |p: &Placement| p.width * 1440.0 / 2560.0;
    for f in &carried {
        let q = sim.place(*f);
        assert!(!flat_cuts(&q, h(&q), &o, h(&o)), "{f:?} went into {out:?}");
    }
}

/// Locked (step 8.5): no monitor is taken by a hand, the menu and the keyboard window
/// are, and "Line up" from the menu moves monitors still.
#[test]
fn locked_takes_no_monitor() {
    let mut sim = Sim::at_desk();
    sim.s.locked = true;
    for n in 1..=3 {
        assert_eq!(sim.world.hold_any(Thing::Display(k(n)), &sim.s), None);
    }
    assert!(!sim.world.holding());
    assert!(sim.world.hold_any(Thing::Menu, &sim.s).is_some());
    sim.world.let_go_of(Thing::Menu, &sim.s, sim.now);
    sim.world.keyboard_here(sim.head);
    assert!(sim.world.hold_any(Thing::Keyboard, &sim.s).is_some());
    sim.world.let_go_of(Thing::Keyboard, &sim.s, sim.now);
    let mut p = sim.place(k(2));
    p.position.y += 0.2;
    sim.world.placements.insert(k(2), p);
    sim.world.tidy_up(&sim.s, sim.now);
    assert!(
        sim.place(k(2)).position.distance(p.position) > 0.1,
        "lined up"
    );
}

/// The keyboard window lies flat wherever a hand takes it; on a wall a monitor stays
/// parallel to it; with "move all together" the rest goes along.
#[test]
fn dragging_keeps_the_rules() {
    let mut sim = Sim::at_desk();
    let head = sim.head.0;
    let keyboard = sim.world.keyboard_here(sim.head);
    sim.world.hold_any(Thing::Keyboard, &sim.s);
    let mut p = keyboard;
    p.position += Vec3::new(0.2, 0.1, 0.0);
    p.rotation = Quat::IDENTITY;
    sim.world.drag(&sim.s, Thing::Keyboard, p, head);
    let now = sim.world.keyboard().unwrap();
    assert!(now.rotation.dot(lying_flat(now.position, head)).abs() > 1.0 - 1e-6);
    sim.world.take_saves();
    sim.world.let_go_of(Thing::Keyboard, &sim.s, sim.now);
    assert!(sim.world.take_saves().has(File::Keyboard));

    sim.s.drag = Drag::All;
    let others = (sim.place(k(1)), sim.place(k(3)));
    let mut p = sim.place(k(2));
    p.position.y += 0.3;
    sim.world.hold_any(Thing::Display(k(2)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, head);
    assert!((sim.place(k(1)).position.y - others.0.position.y - 0.3).abs() < 1e-5);
    assert!((sim.place(k(3)).position.y - others.1.position.y - 0.3).abs() < 1e-5);
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
}

/// However wide both hands pull a monitor, it stops where it looks 90 degrees wide
/// when flat and 120 degrees when curved: the one limit of `Feel` for its shape, the
/// same that bounds how far a curved monitor's arc spans.
#[test]
fn a_resize_stops_at_the_widest_for_the_shape() {
    for (curve, most) in [
        (crate::settings::Curve::Flat, 90.0),
        (crate::settings::Curve::Gentle, 120.0),
        (crate::settings::Curve::Strong, 120.0),
    ] {
        let mut sim = Sim::new(None);
        sim.s.curve = curve;
        sim.connect(PC);
        sim.list(vec![monitor(1, QHD)]);
        sim.stream(1, QHD);
        sim.settled();
        let head = sim.head.0;
        sim.world.hold_any(Thing::Display(k(1)), &sim.s).unwrap();
        sim.world.resize_start(k(1)).unwrap();
        sim.world.resize(&sim.s, 20.0, head);
        let p = sim.place(k(1));
        let edge = |x: f32| p.position + p.rotation * Vec3::new(x, 0.0, 0.0) - head;
        let seen = edge(-p.width / 2.0).angle_between(edge(p.width / 2.0));
        let seen = seen.to_degrees();
        assert!((seen - most).abs() < 0.5, "{curve:?}: {seen} degrees");
        sim.world.resize_end();
    }
}

/// Step 8.3: whatever a hand does to a monitor (anywhere, any size, a few hundred
/// random drags, the same every run), it stands within the bounds after (or, laid out
/// outside them by the app, no further out than it was), or where it was if the
/// bounds would have put it into another; a resize with both hands keeps it within
/// them where it stands.
#[test]
fn a_hand_keeps_monitors_within_the_bounds() {
    keeps_within_the_bounds(crate::settings::Curve::Flat, false);
}

/// As [`a_hand_keeps_monitors_within_the_bounds`], with the monitors curved: the
/// widest they may look is the curved one, their height keeps the flat one.
#[test]
fn a_hand_keeps_curved_monitors_within_the_bounds() {
    keeps_within_the_bounds(crate::settings::Curve::Gentle, true);
}

fn keeps_within_the_bounds(curve: crate::settings::Curve, curved: bool) {
    let mut sim = Sim::at_desk();
    sim.s.curve = curve;
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let head = sim.head.0;
    let bounds = layout::Bounds::default().shaped(curved);
    let aspect = 1440.0 / 2560.0;
    let mut rng = crate::test_rng::Rng(11);
    let mut f = move || rng.unit();
    let mut kept = 0;
    for step in 0..300 {
        let id = k(1 + (f() * 3.0) as u32 % 3);
        let thing = Thing::Display(id);
        if sim.world.hold_any(thing, &sim.s).is_none() {
            continue;
        }
        let was = sim.place(id);
        let to = Vec3::new(f() * 16.0 - 8.0, f() * 8.0 - 4.0, f() * 16.0 - 8.0);
        let p = Placement {
            position: head + to,
            rotation: layout::facing(head + to, head),
            width: f() * 10.0,
        };
        sim.world.drag(&sim.s, thing, p, head);
        let now = sim.place(id);
        let loose = bounds.loosened_for(&was, aspect, head);
        kept += usize::from(now == was);
        assert!(
            now == was || layout::within(&now, aspect, head, None, &loose),
            "step {step}: {p:?} came to {now:?} from {was:?}"
        );
        if f() < 0.3 && sim.world.resize_start(id).is_some() {
            // The other hand on it too: wider than the bounds let it be.
            sim.world.resize(&sim.s, 20.0, head);
            let resized = sim.place(id);
            // As far as it stands outside them, or stood when this hand took it.
            let loose = bounds
                .loosened_for(&now, aspect, head)
                .loosened_for(&was, aspect, head);
            assert!(layout::within(&resized, aspect, head, None, &loose));
            assert_eq!(resized.position, now.position, "where it stood");
            sim.world.resize_end();
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.after(20);
    }
    assert!(kept < 150, "mostly moved: {kept} kept");
}

/// A monitor carried in front of another (hiding it, as the hand put it) and pulled
/// nearer than the bounds let it be stops at the bound, rather than staying where it
/// was a frame ago: only trouble the bounds themselves would make keeps it there.
#[test]
fn carried_in_front_of_another_it_stops_at_the_bound() {
    let mut sim = Sim::at_desk();
    let head = sim.head.0;
    let thing = Thing::Display(k(2));
    sim.world.hold_any(thing, &sim.s).expect("taken");
    let one = sim.place(k(1));
    let toward = (one.position - head).normalize();
    let at = |d: f32| Placement {
        position: head + toward * d,
        rotation: layout::facing(head + toward * d, head),
        width: 0.6,
    };
    sim.world.drag(&sim.s, thing, at(0.7), head);
    let before = sim.place(k(2));
    assert!(
        before.position.distance(at(0.7).position) < 1e-4,
        "in front of 1"
    );
    sim.world.drag(&sim.s, thing, at(0.2), head);
    let d = sim.place(k(2)).position.distance(head);
    assert!((d - 0.35).abs() < 2e-3, "stopped at the bound: {d}");
}

/// The usual three, the first of them the PC's main display (an end of the row).
fn desk_with_the_first_as_primary() -> Sim {
    let mut sim = Sim::at_desk();
    let displays = Displays {
        displays: three(),
        primary: Some(DisplayId(1)),
        arranged: 0,
    };
    sim.world
        .listed(sim.pc, &displays, &sim.s, sim.head, sim.now);
    sim.settled();
    sim
}

/// 2026-12-02, the owner: "One monitor" moved everything when the main monitor was
/// taken. Each way a hand moves monitors, the PC's main monitor (one end of a row of
/// three stuck together) taken and lifted: "One monitor" moves it alone, the rest of
/// the row stays exactly where it is; "Row" takes the row with it, as it did; "All
/// together" the whole arrangement; "Locked" takes nothing. Whichever, nothing cuts
/// into anything after, and taking a monitor of the row that is not its main one goes
/// alone in each.
#[test]
fn each_way_of_dragging_moves_what_it_says() {
    let sizes: Sized = (1..=3).map(|n| (n, QHD)).collect();
    for (drag, locked) in [
        (Drag::One, false),
        (Drag::Row, false),
        (Drag::All, false),
        (Drag::Row, true),
    ] {
        let mut sim = desk_with_the_first_as_primary();
        sim.s.drag = drag;
        sim.s.locked = locked;
        let was = sim.places();
        let moved = |sim: &Sim, n: u32| !near(&sim.place(k(n)), &was[&k(n)]);
        if locked {
            assert!(sim.world.hold_any(Thing::Display(k(1)), &sim.s).is_none());
            assert!(sim.places() == was, "nothing moved");
            continue;
        }
        lifted_by_hand(&mut sim, k(1), 0.2);
        assert!(moved(&sim, 1), "{drag:?}: it was lifted");
        match drag {
            Drag::One => {
                assert!(!moved(&sim, 2) && !moved(&sim, 3), "alone");
                assert!(
                    near(&sim.place(k(2)), &was[&k(2)]) && near(&sim.place(k(3)), &was[&k(3)]),
                    "the rest of the row stays"
                );
            }
            Drag::Row | Drag::All => {
                assert!(moved(&sim, 2) && moved(&sim, 3), "{drag:?}: they go along");
            }
        }
        none_cut(&sim, &sizes);

        // Another monitor of the row, not its main one: alone in each way.
        let mut sim = desk_with_the_first_as_primary();
        sim.s.drag = drag;
        let was = sim.places();
        lifted_by_hand(&mut sim, k(3), 0.2);
        let moved = |sim: &Sim, n: u32| !near(&sim.place(k(n)), &was[&k(n)]);
        assert!(moved(&sim, 3));
        if drag != Drag::All {
            assert!(!moved(&sim, 1) && !moved(&sim, 2), "{drag:?}: alone");
        }
        none_cut(&sim, &sizes);
    }
}

/// 2026-12-02, review: with "Row" the anchor took the one of the PC's own displays glued
/// to its row and left the others. Whichever monitor is taken, the PC's own displays go
/// along all together or not at all, and lifted they stay as they stood to each other.
#[test]
fn a_row_carries_all_the_pcs_displays_or_none() {
    let pcs = [101, 102, 103];
    let mut along = 0;
    for m in 1..=3 {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.s.drag = Drag::Row;
        sim.s.magnet = true;
        let was = sim.places();
        let thing = Thing::Display(k(m));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        let group = sim
            .world
            .grabs
            .iter()
            .flat_map(|g| &g.group)
            .copied()
            .collect::<Vec<_>>();
        let taken = pcs.iter().filter(|n| group.contains(&k(**n))).count();
        assert!(taken == 0 || taken == 3, "{m}: {group:?}");
        along += usize::from(taken == 3);
        for step in 1..=10 {
            let mut p = was[&k(m)];
            p.position.y += 0.02 * step as f32;
            sim.world.drag(&sim.s, thing, p, sim.head.0);
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        // Each as it stood to 101, in 101's own frame.
        let to_first = |places: &BTreeMap<DisplayKey, Placement>, n: u32| {
            let first = places[&k(101)];
            first.rotation.inverse() * (places[&k(n)].position - first.position)
        };
        let now = sim.places();
        for n in pcs {
            let (then, now) = (to_first(&was, n), to_first(&now, n));
            assert!(
                then.distance(now) < 1e-3,
                "{m}: {n} stood {then:?}, now {now:?}"
            );
        }
        none_cut(&sim, &sizes);
    }
    assert!(along > 0, "the row glued to them carries them");
}

/// The same with one of the PC's own displays out of reach (7 m away, past the bounds)
/// or its picture away for now: the row still goes where the hand takes it, and that
/// display with the others, as it stood to them.
#[test]
fn a_row_takes_the_pcs_displays_out_of_reach_or_away() {
    for away in [false, true] {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.s.drag = Drag::Row;
        sim.s.magnet = true;
        if away {
            sim.world.stream_ended(k(103));
        } else {
            let p = sim.world.placements.get_mut(&k(103)).expect("placed");
            p.position = sim.head.0 + (p.position - sim.head.0).normalize() * 7.0;
        }
        sim.settled();
        let was = sim.places();
        // The monitor whose row the PC's displays are glued to.
        let m = (1..=3)
            .find(|m| {
                let thing = Thing::Display(k(*m));
                sim.world.hold_any(thing, &sim.s).expect("taken");
                let carries = sim
                    .world
                    .grabs
                    .iter()
                    .flat_map(|g| &g.group)
                    .any(|f| *f == k(101));
                sim.world.cancel_holds(&sim.s);
                carries
            })
            .expect("one carries them");
        assert!(sim.places() == was, "{away}: nothing moved yet");
        let thing = Thing::Display(k(m));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        for step in 1..=10 {
            let mut p = was[&k(m)];
            p.position.y += 0.02 * step as f32;
            sim.world.drag(&sim.s, thing, p, sim.head.0);
        }
        let lifted = sim.place(k(m)).position.y - was[&k(m)].position.y;
        assert!((lifted - 0.2).abs() < 1e-3, "{away}: lifted {lifted}");
        sim.world.let_go_of(thing, &sim.s, sim.now);
        if away {
            sim.stream(103, (1920, 1080));
        }
        sim.settled();
        let to_first = |places: &BTreeMap<DisplayKey, Placement>, n: u32| {
            let first = places[&k(101)];
            first.rotation.inverse() * (places[&k(n)].position - first.position)
        };
        let now = sim.places();
        for n in [102, 103] {
            let (then, now) = (to_first(&was, n), to_first(&now, n));
            assert!(
                then.distance(now) < 1e-3,
                "{away}: {n} stood {then:?}, now {now:?}"
            );
        }
        none_cut(&sim, &sizes);
    }
}

/// A monitor taken out of the middle of a row with "One monitor" comes out cleanly:
/// the rest of the row stays exactly where it is, with the magnet on or off, none cuts
/// into another, and put back where it was it sticks there again as it did, at its
/// own size.
#[test]
fn a_monitor_taken_out_of_a_row_leaves_the_rest_in_place() {
    let sizes: Sized = (1..=3).map(|n| (n, QHD)).collect();
    for magnet in [true, false] {
        let mut sim = desk_with_the_first_as_primary();
        sim.s.drag = Drag::One;
        sim.s.magnet = magnet;
        let was = sim.places();
        let thing = Thing::Display(k(2));
        let from = sim.world.hold_any(thing, &sim.s).expect("taken");
        assert!(sim.world.grabs.iter().all(|g| g.group.is_empty()), "alone");
        // Up and away from the row.
        let mut away = from;
        away.position.y += 0.9;
        sim.world.drag(&sim.s, thing, away, sim.head.0);
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        for n in [1, 3] {
            assert!(
                near(&sim.place(k(n)), &was[&k(n)]),
                "{n} stays, magnet {magnet}"
            );
        }
        assert!(!near(&sim.place(k(2)), &was[&k(2)]), "it is out");
        none_cut(&sim, &sizes);
        // Put back: it is in the row again, as wide as it was.
        let again = sim.world.hold_any(thing, &sim.s).expect("taken");
        let mut home = again;
        home.position = was[&k(2)].position;
        home.rotation = was[&k(2)].rotation;
        sim.world.drag(&sim.s, thing, home, sim.head.0);
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        assert!(
            (sim.place(k(2)).width - was[&k(2)].width).abs() < 1e-5,
            "its own size"
        );
        assert!(
            sim.place(k(2)).position.distance(was[&k(2)].position) < 0.02,
            "back in the row, magnet {magnet}"
        );
        for n in [1, 3] {
            assert!(near(&sim.place(k(n)), &was[&k(n)]), "{n} still stays");
        }
        none_cut(&sim, &sizes);
    }
}

/// The PC's own displays hang under the main monitor with the monitors: taken alone
/// with "One monitor", the main monitor leaves them (and the others) where they are;
/// a display of the PC taken moves alone too.
#[test]
fn one_monitor_leaves_the_pcs_displays_where_they_are() {
    let (mut sim, sizes) = with_three_pc_displays();
    sim.s.drag = Drag::One;
    let was = sim.places();
    let primary = sim.world.monitors()[1].0;
    lifted_by_hand(&mut sim, primary, 0.25);
    for (key, p) in &was {
        if *key != primary {
            assert!(near(&sim.place(*key), p), "{key:?} stays");
        }
    }
    assert!(!near(&sim.place(primary), &was[&primary]));
    none_cut(&sim, &sizes);
    // A display of the PC alone, too.
    let was = sim.places();
    lifted_by_hand(&mut sim, k(102), -0.1);
    for (key, p) in &was {
        if key.id.0 != 102 {
            assert!(near(&sim.place(*key), p), "{key:?} stays");
        }
    }
    none_cut(&sim, &sizes);
}

/// Review: the PC's own displays carried with the row go out of reach and as wide as
/// they look, but not lower than a monitor may be nor nearer: carried far down, the
/// row stops where one of them would.
#[test]
fn a_row_takes_the_pcs_displays_no_lower_than_the_bounds() {
    let (mut sim, sizes) = with_three_pc_displays();
    sim.s.drag = Drag::Row;
    sim.s.magnet = true;
    let (eye, was) = (sim.head.0, sim.places());
    let m = (1..=3)
        .find(|m| {
            let thing = Thing::Display(k(*m));
            sim.world.hold_any(thing, &sim.s).expect("taken");
            let carries = sim
                .world
                .grabs
                .iter()
                .flat_map(|g| &g.group)
                .any(|f| *f == k(101));
            sim.world.cancel_holds(&sim.s);
            carries
        })
        .expect("one carries them");
    let thing = Thing::Display(k(m));
    sim.world.hold_any(thing, &sim.s).expect("taken");
    for step in 1..=30 {
        let mut p = was[&k(m)];
        p.position.y -= 0.05 * step as f32;
        sim.world.drag(&sim.s, thing, p, eye);
        for (n, size) in [
            (101, (1920, 1080)),
            (102, (2560, 1440)),
            (103, (1920, 1080)),
        ] {
            let aspect = size.1 as f32 / size.0 as f32;
            let bounds = layout::Bounds {
                far_m: f32::INFINITY,
                angle: std::f32::consts::PI,
                arc: std::f32::consts::PI,
                tall: std::f32::consts::PI,
                ..sim.world.bounds.loosened_for(&was[&k(n)], aspect, eye)
            };
            let p = sim.place(k(n));
            assert!(
                layout::within(&p, aspect, eye, sim.world.floor, &bounds),
                "step {step}: {n} at {p:?}"
            );
        }
    }
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.settled();
    none_cut(&sim, &sizes);
}

// ---- Resizing ----

/// The magnet gives a monitor its neighbour's size (step 8.5) only when the hand moved
/// it there: taken and let go where it stands, or resized with both hands, it keeps
/// its own, and a row never creeps to the size of one of it.
#[test]
fn the_magnet_resizes_only_a_monitor_moved_to_its_neighbour() {
    let mut sim = Sim::at_desk();
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    let anchor = sim.world.anchor_of(&all).unwrap();
    let id = *all.iter().find(|id| **id != anchor).unwrap();
    let standard = sim.place(id).width;
    // Resized with both hands, 8 % wider (its neighbours' size is within 15 %).
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    sim.world.resize_start(id).unwrap();
    sim.world.resize(&sim.s, standard * 1.08, eye);
    sim.world.resize_end();
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    sim.settled();
    let wider = sim.place(id).width;
    assert!((wider - standard * 1.08).abs() < 1e-4, "kept: {wider}");
    // Taken and let go where it stands, again and again: as it is.
    for _ in 0..3 {
        sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
        sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
        sim.settled();
        assert!((sim.place(id).width - wider).abs() < 1e-4, "in place");
    }
    for other in all.iter().filter(|o| **o != id) {
        assert!(
            (sim.place(*other).width - standard).abs() < 1e-4,
            "the row as it was"
        );
    }
    // Moved along the row it is glued to: its own size still.
    let home = sim.place(id);
    let mut p = home;
    p.position.y += 0.03;
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    sim.world.drag(&sim.s, Thing::Display(id), p, eye);
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    sim.settled();
    assert!((sim.place(id).width - wider).abs() < 1e-4, "glued already");
    // Taken away from the row, then back next to it: their size.
    p.position.y += 1.2;
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    sim.world.drag(&sim.s, Thing::Display(id), p, eye);
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    sim.settled();
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    p.position.y = home.position.y + 0.02;
    sim.world.drag(&sim.s, Thing::Display(id), p, eye);
    assert!(sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now));
    assert!(
        (sim.place(id).width - standard).abs() < 1e-3,
        "their size: {}",
        sim.place(id).width
    );
}

// ---- Letting go ----

/// Scenario 4. The system menu over the app in the middle of a drag: the monitor is let
/// go where it is, and the desk is written once.
#[test]
fn the_system_menu_lets_a_drag_go() {
    let mut sim = Sim::at_desk();
    sim.world.take_saves();
    sim.world.hold_any(Thing::Display(k(1)), &sim.s);
    for _ in 0..10 {
        let mut p = sim.place(k(1));
        p.position.y += 0.01;
        sim.world.drag(&sim.s, Thing::Display(k(1)), p, sim.head.0);
        sim.after(11);
    }
    assert!(
        sim.world.take_saves().is_empty(),
        "nothing kept while it moves"
    );
    let there = sim.place(k(1));
    sim.world.cancel_holds(&sim.s);
    assert!(!sim.world.holding() && !sim.world.holds(Thing::Display(k(1))));
    let mut saves = sim.world.take_saves();
    assert_eq!(
        saves.take().collect::<Vec<_>>(),
        [File::Desk],
        "the desk, once"
    );
    assert!(near(&sim.place(k(1)), &there), "let go where it was");
    sim.settled();
    assert!(near(&sim.place(k(1)), &there), "and it stays");
}

/// Let go almost against a neighbour, a monitor sticks to it, edge to edge where it
/// was (true: the hand feels it); with the magnet off it stays where it was let go.
#[test]
fn the_magnet_on_letting_go() {
    for magnet in [true, false] {
        let mut sim = Sim::at_desk();
        sim.s.magnet = magnet;
        let id = sim.world.monitors().last().unwrap().0;
        let was = sim.place(id);
        let mut p = was;
        p.position += p.rotation * Vec3::new(0.04, 0.0, 0.0);
        sim.world.hold_any(Thing::Display(id), &sim.s);
        sim.world.drag(&sim.s, Thing::Display(id), p, sim.head.0);
        let stuck = sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
        assert_eq!(stuck, magnet);
        let now = sim.place(id);
        if magnet {
            assert!(
                now.position.distance(was.position) < 1e-3,
                "back against it"
            );
        } else {
            assert!(near(&now, &p), "where it was let go");
        }
    }
}

/// Both hands let go, or the hands are no longer the app's (`cancel_holds`): neither
/// keeps anything of its hold, not the group it carried, where it took its monitor, a
/// resize or a carry on after it. One hand holds a row's anchor and carries the row,
/// the other takes one of the row out, makes it wider and carries it on round the eye.
#[test]
fn hands_that_let_go_keep_nothing_of_the_hold() {
    for cancel in [false, true] {
        let mut sim = Sim::at_desk();
        sim.s.drag = Drag::Row;
        let eye = sim.head.0;
        let all = group_of(&mut sim, k(1));
        let anchor = sim.world.anchor_of(&all).unwrap();
        let other = *all.iter().find(|id| **id != anchor).unwrap();
        sim.world.hold_any(Thing::Display(anchor), &sim.s).unwrap();
        let from = sim.world.hold_any(Thing::Display(other), &sim.s).unwrap();
        let wider = Placement {
            width: from.width * 1.2,
            ..from
        };
        sim.world.drag(&sim.s, Thing::Display(other), wider, eye);
        for i in 1..=10 {
            let p = turned(&sim.place(other), eye, 0.02 * i as f32);
            sim.world.drag(&sim.s, Thing::Display(other), p, eye);
            sim.frame(0.011);
        }
        let g = &sim.world.grabs;
        assert!(
            !g[0].group.is_empty() && !g[0].same_size.is_empty(),
            "the row"
        );
        assert!(g[1].taken.is_some_and(|t| t.1), "resized");
        assert!(g[1].sized_at.is_some() || g[1].paused, "carried on");
        // Carried on far enough for a few frames: counted, or long enough that the
        // resize waits.
        assert!(g[1].paused || g[1].carried_for > 0.0, "counted");
        if cancel {
            sim.world.cancel_holds(&sim.s);
        } else {
            sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now);
            sim.world.let_go_of(Thing::Display(anchor), &sim.s, sim.now);
        }
        for grab in &sim.world.grabs {
            assert_eq!(*grab, HandGrab::default(), "cancel {cancel}");
        }
    }
}

/// 2026-12-02, review: monitor 3 carried by hand round the eye into monitor 1, the
/// magnet on, and let go: the two were left cut into each other (the magnet had
/// nowhere for it). With "One monitor" or "Row", however far into it, it is pushed
/// clear once it is let go, and the others stay where they are.
#[test]
fn carried_into_a_neighbour_and_let_go_it_cuts_into_nothing() {
    for drag in [Drag::One, Drag::Row] {
        for into in [0.1, 0.2, 0.3, 0.4] {
            let (mut sim, sizes) = with_three_pc_displays();
            sim.s.drag = drag;
            sim.s.magnet = true;
            let (eye, was) = (sim.head.0, sim.places());
            let thing = Thing::Display(k(3));
            sim.world.hold_any(thing, &sim.s).expect("taken");
            for step in 1..=10 {
                let to = turned(&was[&k(3)], eye, into * step as f32 / 10.0);
                sim.world.drag(&sim.s, thing, to, eye);
            }
            sim.world.let_go_of(thing, &sim.s, sim.now);
            sim.settled();
            none_cut(&sim, &sizes);
            // The others where they were.
            for n in [1, 2, 101, 102, 103] {
                assert!(
                    near(&sim.place(k(n)), &was[&k(n)]),
                    "{drag:?} {into}: {n} moved"
                );
            }
        }
    }
}

/// Review of the above: where pushed clear it would go out of the bounds or into
/// another (monitor 3 carried far over monitor 1), the others made room, up to 0.7 m
/// even with "One monitor". It goes back where it was taken instead: none cuts into
/// another, and the others stay where they are.
#[test]
fn let_go_deep_in_another_it_goes_back_rather_than_move_the_others() {
    for into in [0.6, 0.8, 1.0, 1.2, 1.4] {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.s.drag = Drag::One;
        sim.s.magnet = true;
        let (eye, was) = (sim.head.0, sim.places());
        let thing = Thing::Display(k(3));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        for step in 1..=10 {
            let to = turned(&was[&k(3)], eye, into * step as f32 / 10.0);
            sim.world.drag(&sim.s, thing, to, eye);
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        none_cut(&sim, &sizes);
        for n in [1, 2, 101, 102, 103] {
            assert!(near(&sim.place(k(n)), &was[&k(n)]), "{into}: {n} moved");
        }
    }
}

/// Review: a row carried by its anchor and let go into a monitor outside it (above it,
/// not glued to it) was left cut into it where the magnet had nowhere for the row (7
/// of these 25). However far into it, and turned round the eye, nothing cuts into
/// anything once it is let go.
#[test]
fn a_row_let_go_into_another_cuts_into_nothing() {
    let sizes: Sized = (1..=4).map(|n| (n, QHD)).collect();
    for (up, yaw) in [0.3f32, 0.5, 0.7, 0.9, 1.1]
        .into_iter()
        .flat_map(|up| [-0.4f32, -0.2, 0.0, 0.2, 0.4].map(|yaw| (up, yaw)))
    {
        let mut sim = Sim::new(None);
        sim.connect(PC);
        let displays = Displays {
            displays: (1..=4).map(|n| monitor(n, QHD)).collect(),
            primary: Some(DisplayId(1)),
            arranged: 0,
        };
        sim.world
            .listed(sim.pc, &displays, &sim.s, sim.head, sim.now);
        for n in 1..=4 {
            sim.stream(n, QHD);
        }
        sim.settled();
        // Monitor 4 over the middle of the row, apart from it.
        let mut over = sim.place(k(2));
        over.position.y += 0.95;
        sim.world.placements.insert(k(4), over);
        sim.settled();
        sim.s.drag = Drag::Row;
        sim.s.magnet = true;
        let anchor = (1..=3)
            .find(|m| {
                let thing = Thing::Display(k(*m));
                sim.world.hold_any(thing, &sim.s).expect("taken");
                let carries = sim.world.grabs.iter().flat_map(|g| &g.group).count() >= 2;
                sim.world.cancel_holds(&sim.s);
                carries
            })
            .expect("the row's anchor");
        let was = sim.places();
        let thing = Thing::Display(k(anchor));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            let mut p = turned(&was[&k(anchor)], sim.head.0, yaw * t);
            p.position.y += up * t;
            sim.world.drag(&sim.s, thing, p, sim.head.0);
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        none_cut(&sim, &sizes);
    }
}
