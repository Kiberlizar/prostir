//! The headset's `Scene` as the local API shows it: degrees and metres, and the edges
//! each monitor is seen at, worked out here so that every client draws the same
//! rectangles (the headset's rules are not repeated: only what it said is shown).

use glam::DVec3;
use prostir_layout::space::seen_corners;
use prostir_proto::state::scene::{curve, flags, mode, spot};
use prostir_proto::state::{Scene, Spot};

use crate::api;

/// Hundredths of a degree as degrees.
fn degrees(hundredths: i32) -> f64 {
    f64::from(hundredths) / 100.0
}

/// Millimetres as metres.
fn metres(mm: u32) -> f64 {
    f64::from(mm) / 1000.0
}

/// An angle in degrees to hundredths, never `-0.0` (which JSON would show as such).
fn hundredths(degrees: f64) -> f64 {
    (degrees * 100.0).round() / 100.0 + 0.0
}

/// The corners of `s` in the frame of the arrangement (x right, y up, z towards the
/// back), metres, as `PROTOCOL.md` gives them: its centre `distance` from the eye in
/// the direction of its `yaw` and `pitch`, a face that looks as one facing the eye from
/// `yaw - turn`, `pitch - lean` would, never rolled.
fn corners(s: &Spot) -> [DVec3; 4] {
    let rad = |h: i32| f64::from(h).to_radians() / 100.0;
    let (yaw, pitch) = (rad(s.yaw), rad(s.pitch));
    let d = metres(s.distance);
    let centre = DVec3::new(
        d * yaw.sin() * pitch.cos(),
        d * pitch.sin(),
        -d * yaw.cos() * pitch.cos(),
    );
    let (h, e) = (rad(s.yaw - s.turn), rad(s.pitch - s.lean));
    let right = DVec3::new(h.cos(), 0.0, h.sin());
    let up = DVec3::new(-h.sin() * e.sin(), e.cos(), h.cos() * e.sin());
    let (w, t) = (metres(s.width) / 2.0, metres(s.height) / 2.0);
    [(-w, t), (w, t), (w, -t), (-w, -t)].map(|(x, y)| centre + right * x + up * y)
}

/// The rectangle `s` covers as the eye sees it, degrees; its azimuths lie around its
/// own centre, so a monitor behind the user has edges past 180.
fn edges(s: &Spot) -> api::Edges {
    let around = f64::from(s.yaw).to_radians() / 100.0;
    let seen = seen_corners((), corners(s), around);
    api::Edges {
        left: hundredths(seen.left.to_degrees()),
        right: hundredths(seen.right.to_degrees()),
        bottom: hundredths(seen.bottom.to_degrees()),
        top: hundredths(seen.top.to_degrees()),
    }
}

fn monitor(s: &Spot) -> api::SceneMonitor {
    api::SceneMonitor {
        id: s.id.0,
        yaw: degrees(s.yaw),
        pitch: degrees(s.pitch),
        distance_m: metres(s.distance),
        width_m: metres(s.width),
        height_m: metres(s.height),
        turn: degrees(s.turn),
        lean: degrees(s.lean),
        bend_m: metres(s.bend),
        held: s.flags & spot::HELD != 0,
        shown: s.flags & spot::HIDDEN == 0,
        seen: edges(s),
    }
}

/// `scene` for the local API, its `seq` counted from `base` (the headset's own numbers
/// start again with each session, the local API's never go back); `live`: its headset
/// is connected.
pub fn api_scene(scene: &Scene, base: u32, live: bool) -> api::Scene {
    api::Scene {
        seq: base.saturating_add(scene.seq),
        live,
        mode: match scene.mode {
            mode::AROUND => api::SceneMode::Around,
            mode::WALL => api::SceneMode::Wall,
            mode::LYING => api::SceneMode::Lying,
            _ => api::SceneMode::Other,
        },
        curve: match scene.curve {
            curve::FLAT => api::SceneCurve::Flat,
            curve::GENTLE => api::SceneCurve::Gentle,
            curve::STRONG => api::SceneCurve::Strong,
            _ => api::SceneCurve::Other,
        },
        follow: scene.flags & flags::FOLLOW != 0,
        cinema: scene.flags & flags::CINEMA != 0,
        locked: scene.flags & flags::LOCKED != 0,
        moving: scene.flags & flags::MOVING != 0,
        curves: scene.flags & flags::CURVES != 0,
        distance_m: metres(scene.radius),
        tilt_deg: degrees(scene.tilt),
        near_m: metres(scene.near),
        far_m: metres(scene.far),
        width_min_m: metres(scene.width_min),
        width_max_m: metres(scene.width_max),
        monitors: scene.spots.iter().map(monitor).collect(),
        pcs: scene
            .pcs
            .iter()
            .map(|p| api::ScenePc {
                pc: p.pc,
                name: p.name.clone(),
            })
            .collect(),
        others: scene
            .others
            .iter()
            .map(|o| api::OtherMonitor {
                pc: o.pc,
                monitor: monitor(&o.spot),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use prostir_proto::state::{DisplayId, OtherSpot, ScenePc};

    use super::*;

    fn spot(id: u32) -> Spot {
        Spot {
            id: DisplayId(id),
            yaw: 0,
            pitch: 0,
            distance: 2_000,
            width: 1_000,
            height: 500,
            turn: 0,
            lean: 0,
            bend: 0,
            flags: 0,
        }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    /// A monitor straight ahead is seen as the corners of its flat face are: the
    /// edges are the angles of its corners, level with the eye.
    #[test]
    fn a_monitor_ahead_is_seen_across_its_corners() {
        let e = edges(&spot(1));
        // atan(0.5 / 2) and atan(0.25 / hypot(0.5, 2)).
        assert!(near(e.left, -14.04) && near(e.right, 14.04), "{e:?}");
        assert!(near(e.bottom, -6.91) && near(e.top, 6.91), "{e:?}");
    }

    /// Off to the right, up and behind: the edges follow the monitor and are never
    /// wrapped into a jump.
    #[test]
    fn edges_follow_the_monitor_around_the_user() {
        let right = edges(&Spot {
            yaw: 9_000,
            ..spot(1)
        });
        assert!(
            near(right.left, 75.96) && near(right.right, 104.04),
            "{right:?}"
        );
        let behind = edges(&Spot {
            yaw: 18_000,
            ..spot(1)
        });
        assert!(
            near(behind.left, 165.96) && near(behind.right, 194.04),
            "{behind:?}"
        );
        let left_behind = edges(&Spot {
            yaw: -17_000,
            ..spot(1)
        });
        assert!(left_behind.left < -170.0 && left_behind.right > left_behind.left);
        let up = edges(&Spot {
            pitch: 3_000,
            ..spot(1)
        });
        assert!(up.bottom > 20.0 && up.top > up.bottom, "{up:?}");
        // Turned away from the eye, its face is narrower than one that faces it.
        let turned = edges(&Spot {
            turn: 6_000,
            ..spot(1)
        });
        let facing = edges(&spot(1));
        assert!(turned.right - turned.left < facing.right - facing.left);
    }

    /// An angle that rounds to nothing is 0, never `-0.0`, which JSON would show as it is.
    #[test]
    fn a_zero_is_never_negative() {
        assert_eq!(hundredths(-0.001), 0.0);
        assert!(hundredths(-0.001).is_sign_positive());
        assert_eq!(hundredths(14.0449), 14.04);
        assert_eq!(hundredths(-14.0451), -14.05);
    }

    /// Every field of the headset's scene, in the local API's units.
    #[test]
    fn a_scene_in_degrees_and_metres() {
        let scene = Scene {
            seq: 4,
            ask: 2,
            mode: mode::WALL,
            curve: curve::STRONG,
            flags: flags::FOLLOW | flags::MOVING | flags::CURVES | 0x80,
            radius: 1_400,
            tilt: 1_500,
            near: 350,
            far: 6_000,
            width_min: 200,
            width_max: 8_000,
            spots: vec![
                Spot {
                    yaw: -1_500,
                    pitch: 250,
                    turn: -1_500,
                    lean: 250,
                    bend: 2_800,
                    flags: spot::HELD,
                    ..spot(2)
                },
                Spot {
                    flags: spot::HIDDEN,
                    ..spot(3)
                },
            ],
            pcs: vec![ScenePc {
                pc: 3,
                name: "Laptop".into(),
            }],
            others: vec![OtherSpot {
                pc: 3,
                spot: spot(1),
            }],
        };
        let shown = api_scene(&scene, 0, true);
        assert_eq!((shown.seq, shown.live), (4, true));
        assert_eq!(shown.mode, api::SceneMode::Wall);
        assert_eq!(shown.curve, api::SceneCurve::Strong);
        assert!(shown.follow && shown.curves && shown.moving);
        assert!(!shown.cinema && !shown.locked, "a bit not known is let be");
        assert_eq!(
            (shown.distance_m, shown.tilt_deg, shown.near_m, shown.far_m),
            (1.4, 15.0, 0.35, 6.0)
        );
        assert_eq!((shown.width_min_m, shown.width_max_m), (0.2, 8.0));
        let first = &shown.monitors[0];
        assert_eq!(
            (first.id, first.yaw, first.pitch, first.turn, first.lean),
            (2, -15.0, 2.5, -15.0, 2.5)
        );
        assert_eq!(
            (
                first.distance_m,
                first.width_m,
                first.height_m,
                first.bend_m
            ),
            (2.0, 1.0, 0.5, 2.8)
        );
        assert!(first.held && first.shown);
        assert!(!shown.monitors[1].held && !shown.monitors[1].shown);
        assert_eq!(shown.pcs[0].name, "Laptop");
        assert_eq!((shown.others[0].pc, shown.others[0].monitor.id), (3, 1));
        // The scene of a headset that left.
        assert!(!api_scene(&scene, 0, false).live);
        // Numbered from where the local API says this headset's own 0 is.
        assert_eq!(api_scene(&scene, 10, true).seq, 14);
        assert_eq!(api_scene(&scene, u32::MAX, true).seq, u32::MAX);
        // A mode and a curve this build does not know.
        let newer = Scene {
            mode: 9,
            curve: 7,
            ..scene
        };
        let shown = api_scene(&newer, 0, true);
        assert_eq!(shown.mode, api::SceneMode::Other);
        assert_eq!(shown.curve, api::SceneCurve::Other);
    }
}
