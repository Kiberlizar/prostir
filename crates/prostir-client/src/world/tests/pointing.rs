//! Scenarios of what a ray points at and what is looked at: a monitor is met where it is
//! drawn, and of things as near the one drawn over the others is the one hit. They follow
//! `world/pointing.rs`.

use super::*;

/// Scenario 12. A monitor easing to another place is hit where it is drawn, not where
/// it goes; once it arrived, where it is.
#[test]
fn a_ray_hits_a_monitor_where_it_is_drawn() {
    let mut sim = Sim::at_desk();
    // The first two from the left: swapped, each goes to the other's place, and is
    // drawn on its way.
    let (one, other) = (sim.world.monitors()[0].0, sim.world.monitors()[1].0);
    let (a, b) = (sim.place(one), sim.place(other));
    sim.world.swap(&sim.s, one, 1);
    assert!(near(&sim.place(one), &b) && near(&sim.place(other), &a));
    sim.after(11);
    let drawn = sim.drawn(one);
    assert!(
        drawn.position.distance(a.position) < drawn.position.distance(b.position),
        "on its way"
    );
    let pick = |sim: &Sim, at: Vec3| {
        sim.world
            .pick(towards(at), &sim.s, Pickable::default(), |_| false)
            .map(|t| t.thing)
    };
    assert_eq!(
        pick(&sim, drawn.position),
        Some(Thing::Display(one)),
        "where it is seen"
    );
    assert_eq!(
        pick(&sim, sim.drawn(other).position),
        Some(Thing::Display(other)),
        "where the other is seen"
    );
    // Where it goes, the other one is still seen: that is what is hit.
    assert_eq!(pick(&sim, b.position), Some(Thing::Display(other)));
    // A monitor asked to go is not hit.
    assert_ne!(
        sim.world
            .pick(
                towards(drawn.position),
                &sim.s,
                Pickable::default(),
                |id| id == one
            )
            .map(|t| t.thing),
        Some(Thing::Display(one))
    );
    sim.settled();
    assert_eq!(pick(&sim, b.position), Some(Thing::Display(one)), "arrived");
    assert_eq!(pick(&sim, a.position), Some(Thing::Display(other)));
}

/// What a ray hits first among things as near: the one higher in the compositor's
/// stack (the palm menu, "Attach", the menu, its button, the placeholder, the
/// monitors, the keyboard window). A placeholder in front of a monitor is hit, not
/// the monitor behind.
#[test]
fn of_two_as_near_the_higher_is_hit() {
    let mut sim = Sim::at_desk();
    let button = sim.world.button().expect("under the first monitor");
    let at = |sim: &Sim, can: Pickable| {
        sim.world
            .pick(towards(button.position), &sim.s, can, |_| false)
            .unwrap()
            .thing
    };
    let open = Pickable {
        menu: true,
        attach: None,
    };
    sim.world.menu = Placement {
        width: panel_width(false),
        ..button
    };
    assert_eq!(at(&sim, Pickable::default()), Thing::MenuButton);
    assert_eq!(at(&sim, open), Thing::Menu, "the menu over its button");
    sim.world.set_wrist(Some(button));
    assert_eq!(at(&sim, open), Thing::Wrist, "the palm menu over all");

    // A placeholder right in front of a monitor.
    let mut sim = Sim::at_desk();
    sim.world
        .adding_started(&sim.s, Some(ReqId(9)), QHD, sim.head.1, sim.now);
    let mut adding = *sim.world.adding().unwrap();
    let m = sim.place(k(2));
    adding.place = Placement {
        position: m.position * 0.95,
        ..m
    };
    sim.world.adding = Some(adding);
    let hit = sim
        .world
        .pick(towards(m.position), &sim.s, Pickable::default(), |_| false)
        .unwrap();
    assert_eq!(
        hit.thing,
        Thing::Adding {
            pc: PC,
            req: ReqId(9)
        }
    );
}

/// The keyboard window is drawn over the monitors: where a ray meets it, it is what is
/// hit, even with a monitor nearer on the way; past its edge, the monitor is.
#[test]
fn the_keyboard_window_covers_the_monitors() {
    let mut sim = Sim::at_desk();
    sim.s.keyboard_window = true;
    let m = sim.place(k(2));
    let ahead = m.position.normalize();
    // The window 2 m out along the ray, the monitor at 1 m, both facing the eye.
    sim.world.keyboard = Some(Placement {
        position: ahead * 2.0,
        rotation: layout::facing(ahead * 2.0, Vec3::ZERO),
        width: 0.5,
    });
    let nearer = Placement {
        position: ahead,
        rotation: layout::facing(ahead, Vec3::ZERO),
        ..m
    };
    sim.world.placements.insert(k(2), nearer);
    sim.world.screens.get_mut(&k(2)).unwrap().shown = Some(nearer);
    let pick = |sim: &Sim, ray| {
        sim.world
            .pick(ray, &sim.s, Pickable::default(), |_| false)
            .map(|t| t.thing)
    };
    assert_eq!(pick(&sim, towards(ahead)), Some(Thing::Keyboard));
    // Just past the window's side, still on the monitor.
    let side = nearer.rotation * Vec3::X;
    let past = towards(ahead * 2.0 + side * 0.3);
    assert_eq!(pick(&sim, past), Some(Thing::Display(k(2))));
    sim.s.keyboard_window = false;
    assert_eq!(pick(&sim, towards(ahead)), Some(Thing::Display(k(2))));
}

/// Two monitors overlapping, the one drawn over the other 4 cm further away (a
/// monitor glued over a row stays drawn over it, see `layout::DRAW_HOLD`): where they
/// overlap the person sees the one on top, and that is what the ray and the gaze hit,
/// not the nearer one under it. Window panels, flat, are stacked over curved monitors.
#[test]
fn of_monitors_the_one_on_top_is_hit() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let panel = Display {
        kind: DisplayKind::Window {
            title: String::new(),
        },
        ..monitor(3, (1280, 720))
    };
    sim.list(vec![monitor(1, QHD), monitor(2, QHD), panel]);
    for (n, size) in [(1, QHD), (2, QHD), (3, (1280, 720))] {
        sim.stream(n, size);
    }
    sim.settled();
    let flat = |x: f32, z: f32| Placement {
        position: Vec3::new(x, 0.0, z),
        rotation: Quat::IDENTITY,
        width: 1.25,
    };
    let stand = |sim: &mut Sim, n: u32, p: Placement| {
        sim.world.placements.insert(k(n), p);
        sim.world.screens.get_mut(&k(n)).unwrap().shown = Some(p);
    };
    stand(&mut sim, 1, flat(0.0, -1.0));
    stand(&mut sim, 2, flat(0.5, -1.04));
    stand(&mut sim, 3, flat(1.0, -2.0));
    // Through where 1 and 2 overlap.
    let ray = towards(Vec3::new(0.3, 0.0, -1.0));
    let hit = |sim: &Sim| {
        let picked = sim
            .world
            .pick(ray, &sim.s, Pickable::default(), |_| false)
            .map(|t| t.thing);
        let looked = sim
            .world
            .looked_at(ray, &sim.s, false, |_| false)
            .map(|l| Thing::Display(l.0));
        assert_eq!(picked, looked, "the ray and the gaze agree");
        picked
    };
    sim.world.drawn = vec![k(3), k(1), k(2)];
    assert_eq!(
        hit(&sim),
        Some(Thing::Display(k(2))),
        "on top, though further"
    );
    sim.world.drawn = vec![k(3), k(2), k(1)];
    assert_eq!(hit(&sim), Some(Thing::Display(k(1))));
    // A monitor asked to go is not drawn: the one under it is hit.
    assert_eq!(
        sim.world
            .pick(ray, &sim.s, Pickable::default(), |id| id == k(1))
            .map(|t| t.thing),
        Some(Thing::Display(k(2)))
    );

    // Curved monitors: the window panel, flat, is over them, wherever it is drawn.
    sim.s.curve = crate::settings::Curve::Gentle;
    stand(&mut sim, 3, flat(0.3, -1.1));
    sim.world.drawn = vec![k(3), k(2), k(1)];
    assert_eq!(
        hit(&sim),
        Some(Thing::Display(k(3))),
        "the window, over both"
    );
}

/// Of two monitors as straight ahead, the one in front is the one of the smaller
/// number, every time.
#[test]
fn the_monitor_in_front_of_two_as_ahead() {
    let mut sim = Sim::at_desk();
    let ahead = Placement {
        position: Vec3::new(0.0, 0.0, -1.0),
        rotation: Quat::IDENTITY,
        width: 1.25,
    };
    for n in [3, 1, 2] {
        sim.world.placements.insert(k(n), ahead);
    }
    assert_eq!(sim.world.monitor_in_front(sim.head, |_| false), Some(k(1)));
    assert_eq!(
        sim.world.monitor_in_front(sim.head, |id| id == k(1)),
        Some(k(2))
    );
}
