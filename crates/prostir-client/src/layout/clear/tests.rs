//! The search for room for the PC's displays, on desks made by hand: a group left where
//! nothing covers it, moved down the least, not past a monitor under it, within the
//! floor and 60° below the eyes, smaller where it must, up when it stands over the
//! monitors, the least bad place where there is no room, and no more work than allowed.

use glam::{Quat, Vec3};
use prostir_layout::m;
use prostir_layout::space::{Frame, elevation, facing};

use super::*;

/// The eye at the origin, the arrangement ahead (-Z).
fn frame() -> Frame {
    Frame::upright(Vec3::ZERO, 0.0)
}

/// A monitor `id` at `at`, `width` by `height`, facing the eye squarely across (its
/// plane upright).
fn monitor(id: u32, at: Vec3, width: f32, height: f32) -> Face<u32> {
    let rotation = Quat::from_rotation_y(m::atan2(-at.x, -at.z));
    (
        id,
        Placement {
            position: at,
            rotation,
            width,
        },
        height,
    )
}

/// A display of the PC, `id`, at `at`, `width` by `height`, facing the eye.
fn display(id: u32, at: Vec3, width: f32, height: f32) -> Face<u32> {
    (
        id,
        Placement {
            position: at,
            rotation: facing(at, Vec3::ZERO),
            width,
        },
        height,
    )
}

fn clear<'a>(
    group: &'a [Face<u32>],
    others: &'a [Face<u32>],
    floor: Option<f32>,
) -> Clear<'a, u32> {
    Clear {
        group,
        others,
        base: &[],
        frame: frame(),
        floor,
        bounds: Bounds::default(),
        limits: Limits::default(),
        curve: None,
    }
}

/// The group moved as `c` says.
fn moved(group: &[Face<u32>], c: &Cleared<u32>) -> Vec<Face<u32>> {
    let t = match c {
        Cleared::Moved(t) | Cleared::Least(Some(t), _) => *t,
        _ => return group.to_vec(),
    };
    group
        .iter()
        .map(|g| (g.0, turned(&g.1, &t), g.2 * t.scale))
        .collect()
}

/// How deep each of `group` and each of `others` are seen into each other from `eye`,
/// the most.
fn deepest(group: &[Face<u32>], others: &[Face<u32>], eye: Vec3) -> f64 {
    let mut most = f64::MIN;
    for g in group {
        for o in others {
            most = most.max(super::super::seen_depth((&g.1, g.2), (&o.1, o.2), eye));
        }
    }
    most
}

fn up(p: &Placement) -> f64 {
    elevation(p.position.as_dvec3())
}

/// The usual monitor: 60 cm wide, 34 high, 90 cm ahead at eye level.
fn ahead() -> Face<u32> {
    monitor(1, Vec3::new(0.0, 0.0, -0.9), 0.6, 0.34)
}

#[test]
fn a_group_nothing_covers_stays() {
    let group = [display(101, Vec3::new(0.0, -0.45, -0.8), 0.4, 0.225)];
    let others = [ahead()];
    let mut work = 0;
    assert_eq!(
        clear_group(&clear(&group, &others, None), &mut work),
        Cleared::Stays
    );
}

#[test]
fn a_group_seen_under_a_monitor_goes_down_the_least_and_then_stays() {
    // Its top 9 cm under eye level, in front of the monitor's bottom edge.
    let group = [
        display(101, Vec3::new(-0.2, -0.2, -0.8), 0.4, 0.225),
        display(102, Vec3::new(0.2, -0.2, -0.8), 0.4, 0.225),
    ];
    let others = [ahead()];
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, None), &mut work);
    let Cleared::Moved(t) = c else {
        panic!("moved: {c:?}");
    };
    assert!(t.angle < 0.0 && t.scale == 1.0, "down, as large: {t:?}");
    let after = moved(&group, &c);
    for (a, b) in group.iter().zip(&after) {
        assert!(b.1.position.y < a.1.position.y, "lower");
        // Round the eye: as far from it.
        assert!((a.1.position.length() - b.1.position.length()).abs() < 1e-4);
    }
    let d = deepest(&after, &others, Vec3::ZERO);
    assert!(d <= -GAP + 1e-4, "apart from the eye: {d}");
    // A degree less would not do: the least.
    let less = Turn {
        angle: t.angle + STEP,
        ..t
    };
    let short: Vec<Face<u32>> = group
        .iter()
        .map(|g| (g.0, turned(&g.1, &less), g.2))
        .collect();
    assert!(
        deepest(&short, &others, Vec3::ZERO) > -GAP,
        "no further than it takes"
    );
    // Asked again where it went: it stays.
    let mut work = 0;
    assert_eq!(
        clear_group(&clear(&after, &others, None), &mut work),
        Cleared::Stays
    );
}

#[test]
fn the_group_goes_to_the_first_room_not_past_a_monitor_under_it() {
    let group = [display(101, Vec3::new(0.0, -0.2, -0.8), 0.4, 0.225)];
    // Another monitor under the first, with room between them for the group.
    let below = monitor(2, Vec3::new(0.0, -0.72, -0.9), 0.6, 0.34);
    let others = [ahead(), below];
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, Some(-1.6)), &mut work);
    assert!(matches!(c, Cleared::Moved(_)), "{c:?}");
    let after = moved(&group, &c);
    let top_below = up(&Placement {
        position: below.1.position + Vec3::Y * below.2 / 2.0,
        ..below.1
    });
    assert!(
        up(&after[0].1) > top_below,
        "over the monitor under it: {after:?}"
    );
    for e in eyes(&frame()) {
        assert!(
            deepest(&after, &others, e) <= SEEN_SLACK,
            "seen whole from {e}"
        );
    }
}

#[test]
fn with_the_floor_near_the_group_is_made_smaller() {
    // A tall monitor down to 40 cm under the eyes, the floor 62 cm under them.
    let tall = monitor(1, Vec3::new(0.0, -0.05, -0.9), 0.6, 0.7);
    let group = [display(101, Vec3::new(0.0, -0.3, -0.8), 0.53, 0.3)];
    let others = [tall];
    let floor = Some(-0.62);
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, floor), &mut work);
    let Cleared::Moved(t) = c else {
        panic!("moved: {c:?}");
    };
    assert!(t.scale < 1.0 && t.scale >= 0.6, "smaller: {t:?}");
    let after = moved(&group, &c);
    let lowest = after[0]
        .1
        .corners(after[0].2)
        .iter()
        .map(|v| v.y)
        .fold(f32::MAX, f32::min);
    assert!(lowest >= -0.62 + 0.05 - 1e-3, "over the floor: {lowest}");
}

#[test]
fn without_the_floor_the_group_goes_no_lower_than_60_degrees_nor_a_metre_and_a_half() {
    // Monitors from eye level far down.
    let others = [
        ahead(),
        monitor(2, Vec3::new(0.0, -0.36, -0.9), 0.6, 0.34),
        monitor(3, Vec3::new(0.0, -0.72, -0.9), 0.6, 0.34),
    ];
    let group = [display(101, Vec3::new(0.0, -0.2, -0.8), 0.4, 0.225)];
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, None), &mut work);
    for g in moved(&group, &c) {
        assert!(up(&g.1) >= -f64::from(LOW) - 1e-4, "{c:?}");
        let lowest =
            g.1.corners(g.2)
                .iter()
                .map(|v| v.y)
                .fold(f32::MAX, f32::min);
        assert!(lowest >= -FLOOR_GUESS - 1e-3, "{c:?}");
    }
}

#[test]
fn a_group_over_the_monitors_goes_up() {
    // Its bottom edge in front of the monitor's top edge.
    let group = [display(101, Vec3::new(0.0, 0.25, -0.8), 0.4, 0.225)];
    let others = [ahead()];
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, None), &mut work);
    let Cleared::Moved(t) = c else {
        panic!("moved: {c:?}");
    };
    assert!(t.angle > 0.0, "up: {t:?}");
    assert!(deepest(&moved(&group, &c), &others, Vec3::ZERO) <= -GAP + 1e-4);
}

#[test]
fn a_group_allowed_its_depth_stays() {
    let group = [display(101, Vec3::new(0.0, -0.2, -0.8), 0.4, 0.225)];
    let others = [ahead()];
    let base: Vec<Allowed<u32>> = vec![(101, 1, 0.2, 0.2)];
    let c = Clear {
        base: &base,
        ..clear(&group, &others, None)
    };
    let mut work = 0;
    assert_eq!(clear_group(&c, &mut work), Cleared::Stays);
}

#[test]
fn with_no_room_the_least_bad_place_no_worse() {
    // Monitors all over, eye level to the floor, close together.
    let others: Vec<Face<u32>> = (0..6)
        .map(|i| monitor(i, Vec3::new(0.0, 0.2 - 0.3 * i as f32, -0.9), 1.2, 0.32))
        .collect();
    let group = [display(101, Vec3::new(0.0, -0.3, -0.8), 0.4, 0.225)];
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, None), &mut work);
    let Cleared::Least(_, depths) = &c else {
        panic!("least: {c:?}");
    };
    assert!(!depths.is_empty(), "what it is seen into stays allowed");
    let before = deepest(&group, &others, Vec3::ZERO);
    let after = deepest(&moved(&group, &c), &others, Vec3::ZERO);
    assert!(after <= before + 1e-9, "no worse: {after} {before}");
    // Asked again: it stays, its depths allowed.
    let again = moved(&group, &c);
    let c2 = Clear {
        base: depths,
        ..clear(&again, &others, None)
    };
    let mut work = 0;
    assert_eq!(clear_group(&c2, &mut work), Cleared::Stays);
}

#[test]
fn the_search_does_no_more_work_than_allowed() {
    // Ten monitors round the eye in two rows, four displays of the PC under them.
    let mut others = Vec::new();
    for i in 0..10 {
        let yaw = (i % 5) as f32 * 0.5 - 1.0;
        let y = if i < 5 { 0.0 } else { -0.36 };
        others.push(monitor(
            i,
            Vec3::new(-0.9 * m::sin(yaw), y, -0.9 * m::cos(yaw)),
            0.6,
            0.34,
        ));
    }
    let group: Vec<Face<u32>> = (0..4)
        .map(|i| {
            display(
                101 + i,
                Vec3::new(-0.45 + 0.3 * i as f32, -0.3, -0.7),
                0.29,
                0.16,
            )
        })
        .collect();
    let mut work = 0;
    let _ = clear_group(&clear(&group, &others, None), &mut work);
    assert!(work <= CLEAR_WORK, "{work}");
}

#[test]
fn what_a_lean_allows_is_not_allowed_from_the_eye() {
    // Seen into the monitor from the eye; allowed a little from the eye, much leaning.
    let group = [display(101, Vec3::new(0.0, -0.2, -0.8), 0.4, 0.225)];
    let others = [ahead()];
    let d = deepest(&group, &others, Vec3::ZERO);
    assert!(d > 0.02, "{d}");
    let base: Vec<Allowed<u32>> = vec![(101, 1, d / 2.0, 0.5)];
    let c = Clear {
        base: &base,
        ..clear(&group, &others, None)
    };
    let mut work = 0;
    assert_ne!(
        clear_group(&c, &mut work),
        Cleared::Stays,
        "deeper from the eye"
    );
}

#[test]
fn out_of_a_cut_the_group_goes_no_lower_than_the_floor_guessed_nor_turns_too_far() {
    // A monitor through the group, far wider and taller than it, near the eye: every
    // place within the bounds cuts.
    let group = [display(101, Vec3::new(0.0, -0.5, -0.5), 0.5, 0.28)];
    let others = [(
        1,
        Placement {
            position: Vec3::new(0.0, -0.5, -0.5),
            rotation: Quat::from_rotation_y(0.6),
            width: 3.0,
        },
        2.5,
    )];
    let mut work = 0;
    let c = clear_group(&clear(&group, &others, None), &mut work);
    if let Cleared::Moved(t) | Cleared::Least(Some(t), _) = c {
        assert!(
            t.angle.abs() <= (OUT_TURN as f32 + 0.5).to_radians(),
            "{t:?}"
        );
    }
    for g in moved(&group, &c) {
        let lowest =
            g.1.corners(g.2)
                .iter()
                .map(|v| v.y)
                .fold(f32::MAX, f32::min);
        assert!(lowest >= -FLOOR_GUESS - 1e-3, "{c:?}");
    }
}
